//! L'entrée d'application de Dysflow pour le portail du bureau :
//! `org.koumalabs.Dysflow.desktop` dans un dossier `applications` des données
//! XDG, et son icône dans le thème `hicolor` de l'utilisateur. Le frontal
//! xdg-desktop-portal (GNOME, KDE, Hyprland) n'accepte `Registry.Register`
//! d'une app hôte qu'avec ce fichier, et `GlobalShortcuts` refuse toute app
//! sans identifiant ; les lanceurs (touche Super) y lisent le nom, la
//! commande et l'icône. Du texte et des fichiers, sans `cfg` : essayé sur
//! tous les systèmes ; seuls le vrai portail (`portal::Ashpd`, sous Linux)
//! et `dysflow-app --entree-bureau` (install.sh) appellent
//! `install_for_user`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::portal::APP_ID;
use crate::autostart::xdg::quoted_program;

/// Le nom du fichier : l'identifiant de l'app, que le portail cherche.
pub fn file_name() -> String {
    format!("{APP_ID}.desktop")
}

/// Le dossier des données de l'utilisateur : `$XDG_DATA_HOME` si la
/// variable est un chemin absolu (la spécification XDG ignore un chemin
/// relatif), sinon `<home>/.local/share`.
fn data_dir(env: impl Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    match env("XDG_DATA_HOME").map(PathBuf::from) {
        Some(data) if data.is_absolute() => Some(data),
        _ => home.map(|home| home.join(".local").join("share")),
    }
}

/// Le dossier `applications` de l'utilisateur (voir `data_dir`).
pub fn applications_dir(
    env: impl Fn(&str) -> Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    data_dir(env, home).map(|data| data.join("applications"))
}

/// Le dossier `icons` de l'utilisateur, à côté de `applications`.
pub fn icons_dir(env: impl Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    data_dir(env, home).map(|data| data.join("icons"))
}

/// Les icônes de l'app dans le thème `hicolor`, au nom de l'identifiant
/// (`Icon=` de l'entrée) : le dessin vectoriel, et 512 pixels pour les
/// lanceurs qui ne lisent pas le SVG (`assets/logo/README.md`).
pub fn icon_files() -> [(PathBuf, &'static [u8]); 2] {
    [
        (
            Path::new("hicolor/scalable/apps").join(format!("{APP_ID}.svg")),
            include_bytes!("../../../assets/logo/dysflow-app.svg"),
        ),
        (
            Path::new("hicolor/512x512/apps").join(format!("{APP_ID}.png")),
            include_bytes!("../../../assets/logo/dysflow.png"),
        ),
    ]
}

/// Le texte exact du fichier pour l'exécutable `exe`. `Icon` nomme les
/// icônes d'`icon_files` ; `StartupWMClass` est l'app_id que posent les
/// fenêtres (`frame::window_options`) : le lanceur et la barre des tâches
/// relient la fenêtre à l'entrée, donc à l'icône.
pub fn app_entry(exe: &Path) -> Result<String, String> {
    let exec = quoted_program(exe)?;
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Dysflow\n\
         Exec={exec}\n\
         Icon={APP_ID}\n\
         StartupWMClass={APP_ID}\n\
         Categories=Accessibility;Utility;\n"
    ))
}

/// La valeur de `key` dans le groupe `[Desktop Entry]`, s'il y en a une.
fn value_of<'a>(contents: &'a str, wanted: &str) -> Option<&'a str> {
    let mut in_group = false;
    let mut exec = None;
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == "[Desktop Entry]";
            continue;
        }
        if !in_group {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == wanted {
                exec = Some(value.trim());
            }
        }
    }
    exec
}

/// Faut-il écrire le fichier ? Oui s'il manque (`None`), si son `Exec`,
/// dans le groupe `[Desktop Entry]`, n'est pas celui de `exe`, ou s'il n'a
/// pas d'`Icon` (une entrée de la 0.7.0, d'avant l'icône).
pub fn needs_writing(existing: Option<&str>, exe: &Path) -> bool {
    let Some(existing) = existing else {
        return true;
    };
    if value_of(existing, "Icon").is_none() {
        return true;
    }
    match quoted_program(exe) {
        Ok(wanted) => value_of(existing, "Exec") != Some(wanted.as_str()),
        // Un chemin qu'on ne sait pas écrire : `install` dira l'erreur.
        Err(_) => true,
    }
}

/// Écrit l'entrée de `exe` dans `dir` si elle manque ou si son `Exec`
/// diffère (écriture atomique : un temporaire, puis un renommage). Rend
/// vrai si le fichier a été écrit.
pub fn install(dir: &Path, exe: &Path) -> Result<bool, String> {
    let file = dir.join(file_name());
    let existing = match std::fs::read_to_string(&file) {
        Ok(contents) => Some(contents),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        // Illisible (droits, pas de l'UTF-8) : réécrit.
        Err(_) => None,
    };
    if !needs_writing(existing.as_deref(), exe) {
        return Ok(false);
    }
    // GLib vérifie le programme d'`Exec` avant de défaire les `%%` : avec
    // un `%` dans le chemin, il rejetterait l'entrée.
    if exe.to_string_lossy().contains('%') {
        return Err(dysflow::tr!(
            en = "the app's path contains a % that GLib refuses in Exec: {}",
            fr = "le chemin de l'app contient un % que GLib refuse dans Exec : {}",
            exe.display()
        ));
    }
    let text = app_entry(exe)?;
    dysflow::paths::write_atomic(&file, text.as_bytes())
        .map(|()| true)
        .map_err(|e| {
            dysflow::tr!(
                en = "cannot write {}: {}",
                fr = "écriture de {} : {}",
                file.display(),
                e
            )
        })
}

/// Écrit dans `dir` (un dossier `icons`) chaque icône d'`icon_files` qui
/// manque ou diffère. Rend vrai si une icône a été écrite.
pub fn install_icons(dir: &Path) -> Result<bool, String> {
    let mut written = false;
    for (relative, bytes) in icon_files() {
        let file = dir.join(&relative);
        if std::fs::read(&file).ok().as_deref() == Some(bytes) {
            continue;
        }
        dysflow::paths::write_atomic(&file, bytes).map_err(|e| {
            dysflow::tr!(
                en = "cannot write {}: {}",
                fr = "écriture de {} : {}",
                file.display(),
                e
            )
        })?;
        written = true;
    }
    Ok(written)
}

/// L'entrée de l'exécutable en cours et ses icônes, dans les dossiers de
/// l'utilisateur. Une erreur : une ligne sur la sortie d'erreur, rien
/// d'autre ne s'arrête. Rend vrai si l'entrée vient d'être écrite (le
/// portail reprend alors l'enregistrement, le temps que GIO la voie). Seuls
/// le vrai portail, hors du fil de l'interface, et `--entree-bureau`
/// l'appellent : jamais un essai.
pub fn install_for_user() -> bool {
    let env = |k: &str| std::env::var_os(k);
    let home = std::env::home_dir();
    let no_home = || dysflow::tr!("no home folder", "aucun dossier personnel").to_string();
    if let Err(err) = icons_dir(env, home.clone())
        .ok_or_else(no_home)
        .and_then(|dir| install_icons(&dir))
    {
        eprintln!(
            "{}",
            dysflow::tr!(
                en = "dysflow: the app icon wasn't installed ({})",
                fr = "dysflow : l'icône de l'app n'a pas été installée ({})",
                err
            )
        );
    }
    let outcome = applications_dir(env, home)
        .ok_or_else(no_home)
        .and_then(|dir| {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            install(&dir, &exe)
        });
    match outcome {
        Ok(written) => written,
        Err(err) => {
            eprintln!(
                "{}",
                dysflow::tr!(
                    en = "dysflow: the app entry for the desktop portal wasn't installed ({})",
                    fr = "dysflow : l'entrée de l'app pour le portail du bureau n'a pas été installée ({})",
                    err
                )
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "/opt/dysflow/dysflow-app";

    /// Un dossier temporaire propre à l'essai, retiré à la fin, même si
    /// l'essai échoue.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("dysflow-entry-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_entry_is_named_after_the_app_id() {
        assert_eq!(file_name(), "org.koumalabs.Dysflow.desktop");
    }

    #[test]
    fn the_entry_text_is_exact() {
        assert_eq!(
            app_entry(Path::new(EXE)).unwrap(),
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Dysflow\n\
             Exec=\"/opt/dysflow/dysflow-app\"\n\
             Icon=org.koumalabs.Dysflow\n\
             StartupWMClass=org.koumalabs.Dysflow\n\
             Categories=Accessibility;Utility;\n"
        );
        // Les règles d'échappement de l'autostart, sans `--en-fond`.
        assert!(app_entry(Path::new(r#"/home/a b/$x/100%/dysflow-app"#))
            .unwrap()
            .contains("Exec=\"/home/a b/\\\\$x/100%%/dysflow-app\"\n"));
        assert!(app_entry(Path::new("/a\nb")).is_err());
    }

    // Chemins Unix dans les essais : sous Windows, « /x/cfg » n'est pas absolu,
    // et ce code XDG ne sert que sous Linux.
    #[cfg(unix)]
    #[test]
    fn the_dir_follows_xdg_data_home() {
        let env = |v: Option<&'static str>| {
            move |k: &str| {
                (k == "XDG_DATA_HOME")
                    .then(|| v.map(OsString::from))
                    .flatten()
            }
        };
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(
            applications_dir(env(Some("/x/data")), home.clone()),
            Some("/x/data/applications".into())
        );
        // Relatif : ignoré, comme le veut la spécification.
        assert_eq!(
            applications_dir(env(Some("data")), home.clone()),
            Some("/home/u/.local/share/applications".into())
        );
        assert_eq!(
            applications_dir(env(None), home),
            Some("/home/u/.local/share/applications".into())
        );
        assert_eq!(applications_dir(env(None), None), None);
        assert_eq!(
            icons_dir(env(Some("/x/data")), Some(PathBuf::from("/home/u"))),
            Some("/x/data/icons".into())
        );
        assert_eq!(
            icons_dir(env(None), Some(PathBuf::from("/home/u"))),
            Some("/home/u/.local/share/icons".into())
        );
    }

    #[test]
    fn only_a_missing_or_other_exec_is_written() {
        let exe = Path::new(EXE);
        let ours = app_entry(exe).unwrap();
        assert!(needs_writing(None, exe));
        assert!(!needs_writing(Some(&ours), exe));
        // Une autre copie de l'app (paquet déplacé, mis à jour ailleurs).
        assert!(needs_writing(Some(&ours), Path::new("/autre/dysflow-app")));
        // Un fichier sans `Exec`, ou un `Exec` hors du bon groupe.
        assert!(needs_writing(Some("[Desktop Entry]\nName=Dysflow\n"), exe));
        assert!(needs_writing(
            Some("[Desktop Action x]\nExec=\"/opt/dysflow/dysflow-app\"\n"),
            exe
        ));
        // Le reste du fichier (une clé ajoutée à la main) ne compte pas.
        assert!(!needs_writing(
            Some(&format!("{ours}Keywords=lire;\n")),
            exe
        ));
        // Une entrée de la 0.7.0, sans icône : réécrite.
        let without_icon = "[Desktop Entry]\nType=Application\nName=Dysflow\n\
                            Exec=\"/opt/dysflow/dysflow-app\"\n\
                            Categories=Accessibility;Utility;\n";
        assert!(needs_writing(Some(without_icon), exe));
    }

    #[test]
    fn the_icons_are_named_after_the_app_id_in_hicolor() {
        let files = icon_files();
        assert_eq!(
            files[0].0,
            Path::new("hicolor/scalable/apps/org.koumalabs.Dysflow.svg")
        );
        assert!(files[0].1.starts_with(b"<svg"), "un SVG");
        assert_eq!(
            files[1].0,
            Path::new("hicolor/512x512/apps/org.koumalabs.Dysflow.png")
        );
        assert!(files[1].1.starts_with(b"\x89PNG"), "un PNG");
    }

    #[test]
    fn install_icons_writes_what_is_missing_or_different() {
        let scratch = Scratch::new("icons");
        let dir = scratch.0.join("icons");
        assert_eq!(install_icons(&dir), Ok(true));
        for (relative, bytes) in icon_files() {
            assert_eq!(std::fs::read(dir.join(&relative)).unwrap(), bytes);
        }
        assert_eq!(install_icons(&dir), Ok(false));
        let (svg, _) = &icon_files()[0];
        std::fs::write(dir.join(svg), "ancien").unwrap();
        assert_eq!(install_icons(&dir), Ok(true));
    }

    #[test]
    fn install_writes_once_then_follows_the_exe() {
        let scratch = Scratch::new("install");
        let dir = scratch.0.join("applications");
        let exe = Path::new(EXE);
        let file = dir.join(file_name());
        // Le dossier manque : créé, le fichier écrit.
        assert_eq!(install(&dir, exe), Ok(true));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            app_entry(exe).unwrap()
        );
        // Déjà juste : rien n'est réécrit (une retouche reste).
        let touched = format!("{}Keywords=lire;\n", app_entry(exe).unwrap());
        std::fs::write(&file, &touched).unwrap();
        assert_eq!(install(&dir, exe), Ok(false));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), touched);
        // Une autre copie de l'app : réécrit.
        let other = Path::new("/autre/dysflow-app");
        assert_eq!(install(&dir, other), Ok(true));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            app_entry(other).unwrap()
        );
        // Aucun temporaire ne reste à côté.
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![OsString::from(file_name())]);
    }

    #[test]
    fn install_reports_an_unwritable_dir() {
        let scratch = Scratch::new("unwritable");
        let root = &scratch.0;
        // Un fichier à la place du dossier : l'écriture échoue, le texte le
        // dit.
        let dir = root.join("applications");
        std::fs::write(&dir, "").unwrap();
        let err = install(&dir, Path::new(EXE)).unwrap_err();
        assert!(err.contains("applications"), "{err}");
    }

    /// GLib vérifie le programme d'`Exec` avant de défaire les `%%` : un
    /// `%` dans le chemin lui fait rejeter l'entrée. Rien n'est écrit, et
    /// le texte dit pourquoi.
    #[test]
    fn a_percent_in_the_path_writes_nothing() {
        let scratch = Scratch::new("percent");
        let dir = scratch.0.join("applications");
        let err = install(&dir, Path::new("/opt/100%/dysflow-app")).unwrap_err();
        assert!(err.contains('%'), "{err}");
        assert!(!dir.join(file_name()).exists());
    }
}
