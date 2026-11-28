//! Le lancement à la connexion : sous Linux (`autostart::xdg`), dans des
//! dossiers temporaires à chaque essai, jamais le vrai `~/.config/autostart` ;
//! sous Windows (`autostart::run_key`), dans un registre en mémoire, jamais le
//! vrai `HKCU`.

use std::path::{Path, PathBuf};

use dysflow_app::autostart::run_key::{
    approved_disabled, run_command, MemoryKeys, RunKey, UserKeys, APPROVED, RUN, VALUE,
};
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

const EXE: &str = r"C:\Program Files\Dysflow\dysflow-app.exe";

#[test]
fn the_run_value_is_written_and_removed() {
    let item = RunKey::new(MemoryKeys::new(), PathBuf::from(EXE));
    assert_eq!(item.is_on(), Ok(false));
    item.set(true).unwrap();
    assert_eq!(run_command(Path::new(EXE)), format!("\"{EXE}\" --en-fond"));
    assert_eq!(item.is_on(), Ok(true));
    item.set(false).unwrap();
    assert_eq!(item.is_on(), Ok(false));
}

#[test]
fn disabled_in_task_manager_reads_off_and_on_repairs() {
    let keys = MemoryKeys::new();
    keys.set_string(RUN, VALUE, &run_command(Path::new(EXE)))
        .unwrap();
    keys.put_binary(APPROVED, VALUE, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let item = RunKey::new(keys, PathBuf::from(EXE));
    assert_eq!(item.is_on(), Ok(false), "désactivé par Windows");
    item.set(true).unwrap();
    assert_eq!(item.is_on(), Ok(true));
    assert!(approved_disabled(&[7]) && !approved_disabled(&[2]) && !approved_disabled(&[6]));
}

#[test]
fn another_copy_reads_off() {
    let other = run_command(Path::new(r"D:\vieux\dysflow-app.exe"));
    let keys = MemoryKeys::new();
    keys.set_string(RUN, VALUE, &other).unwrap();
    let item = RunKey::new(keys, PathBuf::from(EXE));
    assert_eq!(item.is_on(), Ok(false), "la valeur vise une autre copie");

    let keys = MemoryKeys::new();
    let upper = run_command(Path::new(EXE)).to_ascii_uppercase();
    keys.set_string(RUN, VALUE, &upper).unwrap();
    let item = RunKey::new(keys, PathBuf::from(EXE));
    assert_eq!(
        item.is_on(),
        Ok(true),
        "la casse ASCII ne compte pas : {upper}"
    );

    // Rallumer réécrit la valeur pour cette copie, et l'autre disparaît.
    let keys = MemoryKeys::new();
    keys.set_string(RUN, VALUE, &other).unwrap();
    let item = RunKey::new(keys, PathBuf::from(EXE));
    item.set(true).unwrap();
    assert_eq!(item.is_on(), Ok(true));
}

/// Les erreurs s'affichent dans les réglages : elles suivent la langue de
/// l'interface (surcharge propre au fil, jamais la langue globale).
#[test]
fn errors_follow_the_interface_language() {
    use dysflow::i18n::{with_ui_lang, UiLang};

    // Linux : un dossier là où le fichier `.desktop` devrait être, que ni
    // la lecture ni la suppression ne peuvent prendre.
    let dir = scratch("xdg-errors");
    let autostart = dir.join("autostart");
    std::fs::create_dir_all(autostart.join(FILE_NAME)).unwrap();
    let item = XdgAutostart::new(autostart, PathBuf::from("/opt/dysflow/dysflow-app"));
    let read = |lang| with_ui_lang(lang, || item.is_on()).unwrap_err();
    assert!(
        read(UiLang::En).starts_with("cannot read "),
        "{}",
        read(UiLang::En)
    );
    assert!(
        read(UiLang::Fr).starts_with("lecture de "),
        "{}",
        read(UiLang::Fr)
    );
    let remove = |lang| with_ui_lang(lang, || item.set(false)).unwrap_err();
    assert!(
        remove(UiLang::En).starts_with("cannot remove "),
        "{}",
        remove(UiLang::En)
    );
    assert!(
        remove(UiLang::Fr).starts_with("suppression de "),
        "{}",
        remove(UiLang::Fr)
    );
    let line_break = |lang| with_ui_lang(lang, || exec_value(Path::new("/a\nb"))).unwrap_err();
    assert!(line_break(UiLang::En).starts_with("path with a line break: "));
    assert!(line_break(UiLang::Fr).starts_with("chemin avec un retour à la ligne : "));

    // Windows : une valeur `Run` du mauvais type ne se lit pas.
    let keys = MemoryKeys::new();
    keys.put_binary(RUN, VALUE, &[2]);
    let item = RunKey::new(keys, PathBuf::from(EXE));
    let read = |lang| with_ui_lang(lang, || item.is_on()).unwrap_err();
    let value = format!(r"HKCU\{RUN}\{VALUE}");
    assert!(
        read(UiLang::En).starts_with(&format!("cannot read {value}: ")),
        "{}",
        read(UiLang::En)
    );
    assert!(
        read(UiLang::Fr).starts_with(&format!("lecture de {value} : ")),
        "{}",
        read(UiLang::Fr)
    );
}
