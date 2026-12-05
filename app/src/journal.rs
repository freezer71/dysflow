//! Le journal de l'app de bureau sous Windows. L'app livrée s'ouvre sans
//! console (`windows_subsystem`) : sans ce journal, ses messages (`eprintln!`,
//! paniques) ne vont nulle part, et une panne de la dictée ne laisse aucune
//! trace. Quand le processus n'a pas de sortie d'erreur (lancé d'un double
//! clic, du menu Démarrer ou de l'ouverture de session), `stderr` devient
//! `%LOCALAPPDATA%\dysflow\dysflow-app.log`, ouvert en ajout : une seconde
//! instance n'efface jamais la session de la première. Au-delà de
//! `LIMIT` octets, l'ancien journal devient `dysflow-app.log.1`.
//!
//! Lancée d'un terminal ou d'un script qui lit sa sortie d'erreur, l'app y
//! écrit comme avant. Ailleurs (Linux, Mac), rien ne change.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// La taille au-delà de laquelle le journal passe en `.1` à l'ouverture.
pub const LIMIT: u64 = 1024 * 1024;

/// L'emplacement du journal : le dossier des données de Dysflow.
pub fn path() -> Option<PathBuf> {
    dysflow::paths::data_dir().map(|d| d.join("dysflow-app.log"))
}

/// Si `path` dépasse `limit` octets, il devient `<path>.1` (l'ancien `.1`
/// est remplacé). Rien s'il n'existe pas.
pub fn rotate_if_large(path: &Path, limit: u64) -> std::io::Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > limit => {
            let mut old = path.as_os_str().to_owned();
            old.push(".1");
            let old = PathBuf::from(old);
            // Windows refuse de renommer par-dessus un fichier existant.
            let _ = std::fs::remove_file(&old);
            std::fs::rename(path, old)
        }
        _ => Ok(()),
    }
}

/// La date UTC d'un instant, `AAAA-MM-JJ HH:MM:SS` (le calendrier civil
/// d'Howard Hinnant, `civil_from_days`).
pub fn utc_stamp(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// La ligne qui ouvre une session dans le journal.
pub fn session_line(at: SystemTime, pid: u32) -> String {
    format!(
        "--- {} UTC · dysflow-app {} · processus {pid} ---",
        utc_stamp(at),
        env!("CARGO_PKG_VERSION")
    )
}

/// Sous Windows, sans sortie d'erreur : `stderr` va au journal. À appeler
/// une fois, tôt, dans l'instance qui garde l'app (pas dans celle qui ne
/// fait que passer un ordre).
#[cfg(windows)]
pub fn install() {
    use std::io::Write;
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE};

    // SAFETY : lit la poignée d'erreur standard du processus.
    let current = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    if !current.is_null() && current != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return;
    }
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = rotate_if_large(&path, LIMIT);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    let _ = writeln!(
        file,
        "{}",
        session_line(SystemTime::now(), std::process::id())
    );
    // La poignée vit jusqu'à la fin du processus : `stderr` de Rust relit
    // la poignée standard à chaque écriture.
    let handle = file.into_raw_handle();
    // SAFETY : une poignée de fichier ouverte, jamais refermée.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, handle as _) };
}

/// Hors Windows : la sortie d'erreur reste celle du lancement.
#[cfg(not(windows))]
pub fn install() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_stamp_is_the_utc_calendar_date() {
        assert_eq!(utc_stamp(UNIX_EPOCH), "1970-01-01 00:00:00");
        // 2000-02-29 (bissextile, siècle divisible par 400) 12:34:56.
        let leap = UNIX_EPOCH + Duration::from_secs(951_827_696);
        assert_eq!(utc_stamp(leap), "2000-02-29 12:34:56");
        // 2026-12-05 03:28:02, l'heure d'une CI de cette branche.
        let ci = UNIX_EPOCH + Duration::from_secs(1_796_441_282);
        assert_eq!(utc_stamp(ci), "2026-12-05 03:28:02");
    }

    #[test]
    fn a_session_opens_with_its_date_version_and_process() {
        let line = session_line(UNIX_EPOCH, 42);
        assert!(line.starts_with("--- 1970-01-01 00:00:00 UTC · dysflow-app "));
        assert!(line.ends_with(" · processus 42 ---"));
    }

    #[test]
    fn a_large_journal_moves_aside_and_a_small_one_stays() {
        let dir = std::env::temp_dir().join(format!("dysflow-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("dysflow-app.log");
        let old = dir.join("dysflow-app.log.1");
        rotate_if_large(&log, 10).expect("absent : rien à faire");
        std::fs::write(&log, b"court").unwrap();
        rotate_if_large(&log, 10).unwrap();
        assert!(log.exists() && !old.exists());
        std::fs::write(&old, b"ancien").unwrap();
        std::fs::write(&log, b"bien plus de dix octets").unwrap();
        rotate_if_large(&log, 10).unwrap();
        assert!(!log.exists());
        assert_eq!(std::fs::read(&old).unwrap(), b"bien plus de dix octets");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
