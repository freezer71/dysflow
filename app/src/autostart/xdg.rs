//! Le lancement à la connexion sous Linux : un fichier `.desktop` dans
//! `autostart` (spécification XDG). Du texte et des fichiers, sans `cfg` :
//! testé sur tous les systèmes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::LoginItem;

pub const FILE_NAME: &str = "dysflow-app.desktop";

/// Le dossier `autostart` de l'utilisateur : `$XDG_CONFIG_HOME/autostart` si
/// la variable est un chemin absolu (la spécification XDG ignore un chemin
/// relatif), sinon `<home>/.config/autostart`.
pub fn autostart_dir(
    env: impl Fn(&str) -> Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    match env("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(config) if config.is_absolute() => Some(config.join("autostart")),
        _ => home.map(|home| home.join(".config").join("autostart")),
    }
}

/// La valeur de `Exec` : le programme entre guillemets (`quoted_program`),
/// puis ` --en-fond`.
pub fn exec_value(exe: &Path) -> Result<String, String> {
    Ok(format!("{} --en-fond", quoted_program(exe)?))
}

/// Le programme `exe` entre guillemets, pour `Exec`. Les règles de la
/// spécification Desktop Entry : dans les guillemets, `"`, `` ` ``, `$` et
/// `\` prennent une barre oblique inverse ; puis l'échappement des chaînes
/// double chaque `\` ; puis `%` devient `%%`. Juste selon la
/// spécification, mais GLib vérifie le programme avant de défaire les `%%` :
/// un `%` dans le chemin lui fait rejeter l'entrée (`hotkey::entry` n'écrit
/// alors rien).
pub fn quoted_program(exe: &Path) -> Result<String, String> {
    let path = exe.to_str().ok_or_else(|| {
        dysflow::tr!(
            en = "path is not UTF-8: {}",
            fr = "chemin qui n'est pas de l'UTF-8 : {}",
            exe.display()
        )
    })?;
    if path.contains(['\n', '\r']) {
        return Err(dysflow::tr!(
            en = "path with a line break: {:?}",
            fr = "chemin avec un retour à la ligne : {:?}",
            path
        ));
    }
    // Trois passes, dans l'ordre de la spécification.
    let mut quoted = String::with_capacity(path.len() + 2);
    for c in path.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    let quoted = quoted.replace('\\', "\\\\").replace('%', "%%");
    Ok(format!("\"{quoted}\""))
}

/// Le texte exact du fichier `.desktop`.
pub fn desktop_entry(exe: &Path) -> Result<String, String> {
    let exec = exec_value(exe)?;
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Dysflow\n\
         Comment=Dysflow in the background, ready to read\n\
         Comment[fr]=Dysflow en fond, prêt à lire\n\
         Exec={exec}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    ))
}

/// Le fichier ouvre-t-il bien `exe` à la connexion ? Dans le groupe
/// `[Desktop Entry]`, `Exec` vaut exactement `exec_value(exe)`, sans
/// `Hidden=true` ni `X-GNOME-Autostart-enabled=false`.
pub fn entry_is_on(contents: &str, exe: &Path) -> bool {
    let Ok(wanted) = exec_value(exe) else {
        return false;
    };
    let mut in_group = false;
    let mut exec_matches = false;
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == "[Desktop Entry]";
            continue;
        }
        if !in_group {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "Exec" => exec_matches = value == wanted,
            "Hidden" if value == "true" => return false,
            "X-GNOME-Autostart-enabled" if value == "false" => return false,
            _ => {}
        }
    }
    exec_matches
}

/// Le fichier d'autostart de l'utilisateur pour la copie `exe` de l'app.
pub struct XdgAutostart {
    dir: PathBuf,
    exe: PathBuf,
}

impl XdgAutostart {
    pub fn new(dir: PathBuf, exe: PathBuf) -> Self {
        Self { dir, exe }
    }

    /// Le dossier de l'utilisateur et l'exécutable en cours. Seule l'app
    /// réelle l'appelle : jamais un essai.
    pub fn for_user() -> Option<Self> {
        let dir = autostart_dir(|k| std::env::var_os(k), std::env::home_dir())?;
        let exe = std::env::current_exe().ok()?;
        Some(Self::new(dir, exe))
    }

    fn file(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }
}

impl LoginItem for XdgAutostart {
    fn is_on(&self) -> Result<bool, String> {
        match std::fs::read_to_string(self.file()) {
            Ok(contents) => Ok(entry_is_on(&contents, &self.exe)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(dysflow::tr!(
                en = "cannot read {}: {}",
                fr = "lecture de {} : {}",
                self.file().display(),
                e
            )),
        }
    }

    fn set(&self, on: bool) -> Result<(), String> {
        let file = self.file();
        if on {
            let text = desktop_entry(&self.exe)?;
            dysflow::paths::write_atomic(&file, text.as_bytes()).map_err(|e| {
                dysflow::tr!(
                    en = "cannot write {}: {}",
                    fr = "écriture de {} : {}",
                    file.display(),
                    e
                )
            })
        } else {
            match std::fs::remove_file(&file) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(dysflow::tr!(
                    en = "cannot remove {}: {}",
                    fr = "suppression de {} : {}",
                    file.display(),
                    e
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_quotes_by_the_desktop_entry_rules() {
        assert_eq!(
            exec_value(Path::new("/opt/dysflow/dysflow-app")).unwrap(),
            r#""/opt/dysflow/dysflow-app" --en-fond"#
        );
        assert_eq!(
            exec_value(Path::new(r#"/home/a b/$x/"q"/100%/c\d/dysflow-app"#)).unwrap(),
            r#""/home/a b/\\$x/\\"q\\"/100%%/c\\\\d/dysflow-app" --en-fond"#
        );
        assert!(exec_value(Path::new("/a\nb")).is_err());
    }

    // Chemins Unix dans les essais : sous Windows, « /x/cfg » n'est pas absolu,
    // et ce code XDG ne sert que sous Linux.
    #[cfg(unix)]
    #[test]
    fn autostart_dir_follows_xdg() {
        let env = |v: Option<&'static str>| {
            move |k: &str| {
                (k == "XDG_CONFIG_HOME")
                    .then(|| v.map(OsString::from))
                    .flatten()
            }
        };
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(
            autostart_dir(env(Some("/x/cfg")), home.clone()),
            Some("/x/cfg/autostart".into())
        );
        assert_eq!(
            autostart_dir(env(Some("cfg")), home.clone()),
            Some("/home/u/.config/autostart".into())
        );
        assert_eq!(autostart_dir(env(None), None), None);
    }

    #[test]
    fn a_disabled_or_foreign_entry_reads_off() {
        let exe = Path::new("/opt/dysflow/dysflow-app");
        let ours = desktop_entry(exe).unwrap();
        assert!(entry_is_on(&ours, exe));
        assert!(!entry_is_on(&format!("{ours}Hidden=true\n"), exe));
        assert!(!entry_is_on(
            &ours.replace("Autostart-enabled=true", "Autostart-enabled=false"),
            exe
        ));
        assert!(!entry_is_on(&ours, Path::new("/autre/copie/dysflow-app")));
    }
}
