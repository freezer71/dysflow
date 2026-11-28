//! Le lancement à la connexion sous Linux (`autostart::xdg`), dans des
//! dossiers temporaires à chaque essai : jamais le vrai `~/.config/autostart`.

use std::path::{Path, PathBuf};

use dysflow_app::autostart::xdg::{desktop_entry, exec_value, XdgAutostart, FILE_NAME};
use dysflow_app::autostart::LoginItem;

/// Un dossier neuf, retiré au `Drop`.
struct Scratch(PathBuf);

impl Scratch {
    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!("dysflow-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

#[test]
fn turning_on_writes_the_entry_and_off_removes_it() {
    let dir = scratch("xdg-on-off");
    let exe = PathBuf::from("/opt/dysflow/dysflow-app");
    let item = XdgAutostart::new(dir.join("autostart"), exe.clone());
    assert_eq!(item.is_on(), Ok(false), "rien d'écrit");
    item.set(true).unwrap();
    let written = std::fs::read_to_string(dir.join("autostart").join(FILE_NAME)).unwrap();
    assert_eq!(written, desktop_entry(&exe).unwrap());
    assert_eq!(item.is_on(), Ok(true));
    item.set(false).unwrap();
    assert_eq!(item.is_on(), Ok(false));
    item.set(false).unwrap(); // deux fois : pas d'erreur
}

#[test]
fn turning_on_repairs_a_foreign_entry() {
    let dir = scratch("xdg-foreign");
    let autostart = dir.join("autostart");
    std::fs::create_dir_all(&autostart).unwrap();
    let file = autostart.join(FILE_NAME);
    let other = Path::new("/autre/copie/dysflow-app");
    std::fs::write(&file, desktop_entry(other).unwrap()).unwrap();

    let exe = PathBuf::from("/opt/dysflow/dysflow-app");
    let item = XdgAutostart::new(autostart, exe.clone());
    assert_eq!(item.is_on(), Ok(false), "l'entrée vise une autre copie");

    item.set(true).unwrap();
    assert_eq!(item.is_on(), Ok(true));
    let written = std::fs::read_to_string(&file).unwrap();
    let expected = format!("Exec={}\n", exec_value(&exe).unwrap());
    assert!(written.contains(&expected), "{written}");
    assert!(!written.contains("/autre/copie"), "{written}");
}
