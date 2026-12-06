//! La source de repli de « Lire la sélection » sous Windows : Ctrl+C simulé,
//! quand UI Automation ne sait pas lire. L'ancien contenu du presse-papiers
//! est gardé avant, puis remis avec les marques transitoires de
//! `windows_paste` (hors de l'historique et du nuage), si personne d'autre
//! n'a écrit depuis la copie. Une copie arrivée après `COPY_WAIT` n'est pas
//! lue : l'attente se poursuit jusqu'à `LATE_WAIT`, sur le même appel, pour
//! remettre l'ancien contenu si elle arrive.
//!
//! Les règles s'essaient sur tous les systèmes ; le reste est sous
//! `cfg(windows)`.

// Hors de Windows, les règles ne servent qu'aux essais.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::capture::CaptureOutcome;
use crate::dictation::windows_paste::Restore;
use std::time::Duration;

/// L'attente au plus que l'app au premier plan réponde à Ctrl+C.
pub const COPY_WAIT: Duration = Duration::from_millis(250);
/// Le pas de cette attente.
pub const COPY_POLL: Duration = Duration::from_millis(10);
/// L'attente au plus d'une copie tardive, depuis Ctrl+C : arrivée entre
/// `COPY_WAIT` et elle, la copie n'est pas lue, mais l'ancien contenu est
/// remis. Au-delà, plus personne ne regarde.
pub const LATE_WAIT: Duration = Duration::from_millis(1500);

/// Ce que fait la copie, d'après le compteur du presse-papiers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AfterWait {
    /// La copie est venue à temps : elle se lit, puis l'ancien contenu
    /// revient.
    Read,
    /// Venue en retard : pas lue (elle n'est peut-être pas la sélection),
    /// l'ancien contenu revient ; la source ne sait pas.
    PutBackLate,
    /// Jamais venue : rien à remettre ; la source ne sait pas.
    Nothing,
}

/// `seen_at_deadline` : le compteur a changé avant `COPY_WAIT` ;
/// `late_seen` : il a changé ensuite, avant `LATE_WAIT`.
pub fn after_wait(seen_at_deadline: bool, late_seen: bool) -> AfterWait {
    match (seen_at_deadline, late_seen) {
        (true, _) => AfterWait::Read,
        (false, true) => AfterWait::PutBackLate,
        (false, false) => AfterWait::Nothing,
    }
}

/// Ce que le presse-papiers a montré après Ctrl+C.
#[derive(Clone, PartialEq, Debug)]
pub enum Seen {
    /// Il n'a pas changé : l'app n'a pas copié.
    Unchanged,
    /// Il a changé ; son texte, s'il en a un.
    Copied(Option<String>),
}

pub fn copy_outcome(seen: Seen) -> CaptureOutcome {
    match seen {
        Seen::Unchanged => CaptureOutcome::Unsupported,
        Seen::Copied(Some(text)) if !text.trim().is_empty() => CaptureOutcome::Text(text),
        Seen::Copied(_) => CaptureOutcome::NoSelection,
    }
}

/// L'ancien contenu ne revient que si le presse-papiers est encore celui
/// de la copie lue : `sequence_at_copy`, son compteur à la lecture ;
/// `sequence_now`, au moment de remettre.
pub fn restore_after_copy(sequence_at_copy: u32, sequence_now: u32) -> bool {
    sequence_at_copy == sequence_now
}

/// Ctrl+C ne part que si l'ancien contenu a pu être gardé en entier : un
/// contenu illisible (`Leave`) serait perdu sous la copie.
pub fn may_copy(saved: &Restore) -> bool {
    !matches!(saved, Restore::Leave)
}

/// Le presse-papiers est-il marqué secret (un gestionnaire de mots de
/// passe) ? `excluded` : « ne pas surveiller »
/// (`ExcludeClipboardContentFromMonitorProcessing`) est posé ; `history` :
/// les octets de `CanIncludeInClipboardHistory`, s'il est posé (un DWORD à 0
/// le tient hors de l'historique). `own` : la marque de Dysflow est là, ces
/// marques sont les siennes (une remise, un texte transitoire), pas celles
/// d'un secret.
pub fn windows_secret(own: bool, excluded: bool, history: Option<&[u8]>) -> bool {
    let kept_out = history
        .and_then(|bytes| bytes.first_chunk::<4>())
        .is_some_and(|dword| u32::from_le_bytes(*dword) == 0);
    !own && (excluded || kept_out)
}

/// Le texte de `CF_UNICODETEXT` : de l'UTF-16 jusqu'au premier NUL.
pub fn utf16_text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(windows)]
pub use system::{clipboard_is_secret, CtrlC};

#[cfg(windows)]
mod system {
    use super::*;
    use crate::capture::{TextSource, Veto};
    use crate::dictation::system::foreground_is_own;
    use crate::dictation::windows_paste::system::{
        key_down, own_mark, send_keys, wait_for_release, Board, Open,
    };
    use crate::dictation::windows_paste::{ctrl_chord, CF_UNICODETEXT, VK_C, VK_CONTROL};
    use windows_sys::core::w;
    use windows_sys::Win32::System::DataExchange::{
        GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW,
    };

    /// Le presse-papiers porte-t-il les marques d'un gestionnaire de mots
    /// de passe (`windows_secret`) ? Les formats se voient sans l'ouvrir ;
    /// il n'est ouvert que pour lire `CanIncludeInClipboardHistory`.
    pub fn clipboard_is_secret() -> bool {
        let available = |format: u32| {
            // SAFETY : aucun pointeur ; un format inconnu rend 0.
            format != 0 && unsafe { IsClipboardFormatAvailable(format) } != 0
        };
        let (excluded, history) = marks();
        let own = available(own_mark());
        let excluded = available(excluded);
        if own || excluded || !available(history) {
            return windows_secret(own, excluded, None);
        }
        let bytes = Board::new().and_then(|board| board.open().and_then(|open| open.read(history)));
        windows_secret(own, excluded, bytes.as_deref())
    }

    /// Les formats « ne pas surveiller » et « pas dans l'historique » (0 si
    /// Windows refuse de les enregistrer).
    fn marks() -> (u32, u32) {
        // SAFETY : des noms terminés par un NUL.
        unsafe {
            (
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            )
        }
    }

    /// L'ancien contenu gardé portait-il les marques d'un secret ? Remis, il
    /// les garde, sans la marque de Dysflow.
    fn saved_is_secret(formats: &[(u32, Vec<u8>)]) -> bool {
        let (excluded, history) = marks();
        let find = |format: u32| {
            formats
                .iter()
                .find(|(saved, _)| format != 0 && *saved == format)
                .map(|(_, bytes)| bytes.as_slice())
        };
        windows_secret(
            find(own_mark()).is_some(),
            find(excluded).is_some(),
            find(history),
        )
    }

    /// Ctrl+C simulé, sur le fil de l'appel (bloquant, comme le veut
    /// `TextSource`).
    #[derive(Clone, Copy, Default)]
    pub struct CtrlC;

    impl TextSource for CtrlC {
        fn name(&self) -> &'static str {
            "Ctrl+C"
        }

        fn outcome(&self) -> CaptureOutcome {
            if foreground_is_own() == Some(true) {
                return CaptureOutcome::Veto(Veto::OwnApp);
            }
            copy()
        }
    }

    fn copy() -> CaptureOutcome {
        let Some(board) = Board::new() else {
            return CaptureOutcome::Unsupported;
        };
        // Maj, Alt ou Windows encore tenu (le raccourci de la lecture) :
        // Ctrl+C deviendrait un autre raccourci.
        if !wait_for_release() {
            return CaptureOutcome::Unsupported;
        }
        let saved = match board.open() {
            Some(open) => open.save(),
            None => return CaptureOutcome::Unsupported,
        };
        if !may_copy(&saved) {
            return CaptureOutcome::Unsupported;
        }
        // Dysflow a pu passer devant pendant l'attente des touches.
        if foreground_is_own() == Some(true) {
            return CaptureOutcome::Veto(Veto::OwnApp);
        }
        // SAFETY : aucun argument ; lit le compteur du presse-papiers.
        let before = unsafe { GetClipboardSequenceNumber() };
        if let Err(why) = send_keys(&ctrl_chord(VK_C, key_down(VK_CONTROL))) {
            eprintln!("dysflow: lire : le raccourci de copie n'a pas pu partir ({why})");
            return CaptureOutcome::Unsupported;
        }
        let seen = changed_since(before, COPY_WAIT);
        // Pas à temps : la copie peut encore venir et prendre la place de
        // l'ancien contenu ; elle est guettée jusqu'à `LATE_WAIT`.
        let late = !seen && changed_since(before, LATE_WAIT - COPY_WAIT);
        match after_wait(seen, late) {
            AfterWait::Read => {}
            AfterWait::Nothing => return copy_outcome(Seen::Unchanged),
            AfterWait::PutBackLate => {
                let Some(open) = open_patiently(&board) else {
                    eprintln!("dysflow: lire : Ctrl+C : copie tardive, presse-papiers non remis");
                    return copy_outcome(Seen::Unchanged);
                };
                // SAFETY : aucun argument.
                let at_copy = unsafe { GetClipboardSequenceNumber() };
                drop(open);
                if put_back(&board, at_copy, &saved) {
                    eprintln!("dysflow: lire : Ctrl+C : copie tardive, presse-papiers remis");
                }
                return copy_outcome(Seen::Unchanged);
            }
        }
        let Some(open) = open_patiently(&board) else {
            eprintln!("dysflow: lire : Ctrl+C : presse-papiers non remis");
            return CaptureOutcome::Unsupported;
        };
        let text = open.read(CF_UNICODETEXT).map(|bytes| utf16_text(&bytes));
        // SAFETY : aucun argument.
        let at_copy = unsafe { GetClipboardSequenceNumber() };
        drop(open);
        put_back(&board, at_copy, &saved);
        copy_outcome(Seen::Copied(text))
    }

    /// Le presse-papiers ouvert, après la copie : l'app qui vient d'écrire
    /// peut le tenir encore ; les essais de `Board::open`, puis une série de
    /// plus, pour ne pas laisser la copie à la place de l'ancien contenu.
    fn open_patiently(board: &Board) -> Option<Open> {
        board.open().or_else(|| board.open())
    }

    /// Attend, `wait` au plus, que le compteur du presse-papiers quitte
    /// `before`.
    fn changed_since(before: u32, wait: Duration) -> bool {
        let deadline = std::time::Instant::now() + wait;
        loop {
            // SAFETY : aucun argument.
            if unsafe { GetClipboardSequenceNumber() } != before {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(COPY_POLL);
        }
    }

    /// Remet l'ancien contenu, marqué transitoire, si personne n'a écrit
    /// depuis la copie lue (`at_copy`). Le compteur est relu presse-papiers
    /// ouvert : rien ne peut s'écrire entre la vérification et la remise.
    /// Vrai si l'ancien contenu est remis.
    fn put_back(board: &Board, at_copy: u32, saved: &Restore) -> bool {
        let formats = match saved {
            // Écarté avant Ctrl+C (`may_copy`).
            Restore::Leave => return false,
            Restore::Nothing => &[][..],
            Restore::Formats(formats) => &formats[..],
        };
        let Some(open) = open_patiently(board) else {
            eprintln!("dysflow: lire : Ctrl+C : presse-papiers non remis");
            return false;
        };
        // SAFETY : aucun argument.
        if !restore_after_copy(at_copy, unsafe { GetClipboardSequenceNumber() }) {
            return false;
        }
        if open.empty().is_err() {
            return false;
        }
        for (format, bytes) in formats {
            let _ = open.set(*format, bytes);
        }
        if !formats.is_empty() {
            open.mark_transient(!saved_is_secret(formats));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::CaptureOutcome;

    #[test]
    fn an_unreadable_clipboard_is_never_overwritten() {
        assert!(!may_copy(&Restore::Leave));
        assert!(may_copy(&Restore::Nothing));
        assert!(may_copy(&Restore::Formats(vec![(13, vec![0, 0])])));
    }

    #[test]
    fn a_copy_that_never_came_is_not_an_answer() {
        assert_eq!(copy_outcome(Seen::Unchanged), CaptureOutcome::Unsupported);
        assert_eq!(
            copy_outcome(Seen::Copied(None)),
            CaptureOutcome::NoSelection
        );
        assert_eq!(
            copy_outcome(Seen::Copied(Some("Salut".into()))),
            CaptureOutcome::Text("Salut".into())
        );
    }

    #[test]
    fn a_late_copy_is_put_back_never_read() {
        assert_eq!(after_wait(true, false), AfterWait::Read);
        assert_eq!(after_wait(false, true), AfterWait::PutBackLate);
        assert_eq!(after_wait(false, false), AfterWait::Nothing);
        // L'attente tardive suit l'attente de la copie, sur le même appel.
        assert!(LATE_WAIT > COPY_WAIT);
        assert_eq!(LATE_WAIT, Duration::from_millis(1500));
    }

    #[test]
    fn the_clipboard_comes_back_only_if_nobody_wrote_after_the_copy() {
        assert!(restore_after_copy(41, 41));
        assert!(!restore_after_copy(41, 42));
    }

    #[test]
    fn a_password_manager_mark_is_a_secret_but_ours_is_not() {
        assert!(windows_secret(false, true, None));
        assert!(windows_secret(false, false, Some(&0u32.to_le_bytes())));
        assert!(!windows_secret(false, false, Some(&1u32.to_le_bytes())));
        assert!(!windows_secret(false, false, None));
        // Un DWORD tronqué ne dit rien.
        assert!(!windows_secret(false, false, Some(&[0, 0])));
        // Nos marques transitoires (une remise après Ctrl+C) : pas un secret.
        assert!(!windows_secret(true, true, Some(&0u32.to_le_bytes())));
    }

    #[test]
    fn the_copied_text_stops_at_its_nul() {
        let bytes: Vec<u8> = [0x53u16, 0xE9, 0, 0x78]
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(utf16_text(&bytes), "Sé");
        assert_eq!(utf16_text(&[]), "");
    }
}
