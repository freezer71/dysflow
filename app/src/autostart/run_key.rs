//! Le lancement à la connexion sous Windows : la valeur `Dysflow` de la clé
//! `Run` de l'utilisateur, et son pendant `StartupApproved` (l'interrupteur du
//! Gestionnaire des tâches). La logique passe par `UserKeys`, sans `cfg` :
//! testée sur tous les systèmes avec `MemoryKeys`.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::LoginItem;

pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const APPROVED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const VALUE: &str = "Dysflow";

/// Les valeurs du registre de l'utilisateur (`HKCU`), clé par clé. Une valeur
/// absente rend `Ok(None)`, et retirer une valeur absente rend `Ok(())`.
pub trait UserKeys: Send + Sync {
    /// Une valeur texte (`REG_SZ`).
    fn string(&self, key: &str, name: &str) -> io::Result<Option<String>>;
    /// Une valeur binaire (`REG_BINARY`).
    fn binary(&self, key: &str, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// Écrit une valeur texte ; la clé est créée si elle manque.
    fn set_string(&self, key: &str, name: &str, value: &str) -> io::Result<()>;
    /// Retire une valeur.
    fn remove(&self, key: &str, name: &str) -> io::Result<()>;
}

enum Stored {
    String(String),
    Binary(Vec<u8>),
}

/// Un registre en mémoire, pour les essais : jamais le vrai `HKCU`.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryKeys(Mutex<HashMap<(String, String), Stored>>);

impl MemoryKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pose une valeur binaire, comme le ferait le Gestionnaire des tâches.
    pub fn put_binary(&self, key: &str, name: &str, bytes: &[u8]) {
        self.lock()
            .insert(Self::id(key, name), Stored::Binary(bytes.to_vec()));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Stored>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn id(key: &str, name: &str) -> (String, String) {
        (key.to_owned(), name.to_owned())
    }

    /// Comme `RegGetValueW` restreint à un type : une valeur d'un autre type
    /// est une erreur, pas une absence.
    fn wrong_type(key: &str, name: &str) -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(r"{key}\{name} n'a pas le type demandé"),
        )
    }
}

impl UserKeys for MemoryKeys {
    fn string(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        match self.lock().get(&Self::id(key, name)) {
            None => Ok(None),
            Some(Stored::String(s)) => Ok(Some(s.clone())),
            Some(Stored::Binary(_)) => Err(Self::wrong_type(key, name)),
        }
    }

    fn binary(&self, key: &str, name: &str) -> io::Result<Option<Vec<u8>>> {
        match self.lock().get(&Self::id(key, name)) {
            None => Ok(None),
            Some(Stored::Binary(b)) => Ok(Some(b.clone())),
            Some(Stored::String(_)) => Err(Self::wrong_type(key, name)),
        }
    }

    fn set_string(&self, key: &str, name: &str, value: &str) -> io::Result<()> {
        self.lock()
            .insert(Self::id(key, name), Stored::String(value.to_owned()));
        Ok(())
    }

    fn remove(&self, key: &str, name: &str) -> io::Result<()> {
        self.lock().remove(&Self::id(key, name));
        Ok(())
    }
}

/// La commande que Windows lance à la connexion : le programme entre
/// guillemets (le chemin peut contenir des espaces), puis ` --en-fond`.
pub fn run_command(exe: &Path) -> String {
    format!("\"{}\" --en-fond", exe.display())
}

/// La valeur de `StartupApproved` dit-elle « désactivé » ? Le premier octet
/// est impair quand l'utilisateur l'a coupé dans le Gestionnaire des tâches
/// (`03`, `07`), pair sinon (`02`, `06`).
pub fn approved_disabled(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|b| b % 2 == 1)
}

/// La valeur `Run` de l'utilisateur pour la copie `exe` de l'app.
pub struct RunKey<K: UserKeys> {
    keys: K,
    exe: PathBuf,
}

impl<K: UserKeys> RunKey<K> {
    pub fn new(keys: K, exe: PathBuf) -> Self {
        Self { keys, exe }
    }
}

/// Ce qui a échoué sur une valeur du registre.
#[derive(Clone, Copy)]
enum Step {
    Read,
    Write,
    Remove,
}

/// Le message d'un échec, dans la langue de l'interface : il s'affiche dans
/// les réglages.
fn failed(step: Step, key: &str, e: io::Error) -> String {
    let value = format!(r"HKCU\{key}\{VALUE}");
    match step {
        Step::Read => dysflow::tr!(
            en = "cannot read {}: {}",
            fr = "lecture de {} : {}",
            value,
            e
        ),
        Step::Write => dysflow::tr!(
            en = "cannot write {}: {}",
            fr = "écriture de {} : {}",
            value,
            e
        ),
        Step::Remove => dysflow::tr!(
            en = "cannot remove {}: {}",
            fr = "suppression de {} : {}",
            value,
            e
        ),
    }
}

impl<K: UserKeys> LoginItem for RunKey<K> {
    fn is_on(&self) -> Result<bool, String> {
        let command = self
            .keys
            .string(RUN, VALUE)
            .map_err(|e| failed(Step::Read, RUN, e))?;
        // Windows ne distingue pas la casse des chemins.
        let ours = command.is_some_and(|c| c.eq_ignore_ascii_case(&run_command(&self.exe)));
        if !ours {
            return Ok(false);
        }
        let approved = self
            .keys
            .binary(APPROVED, VALUE)
            .map_err(|e| failed(Step::Read, APPROVED, e))?;
        Ok(!approved.is_some_and(|bytes| approved_disabled(&bytes)))
    }

    fn set(&self, on: bool) -> Result<(), String> {
        if on {
            self.keys
                .set_string(RUN, VALUE, &run_command(&self.exe))
                .map_err(|e| failed(Step::Write, RUN, e))?;
        } else {
            self.keys
                .remove(RUN, VALUE)
                .map_err(|e| failed(Step::Remove, RUN, e))?;
        }
        // Sans valeur `StartupApproved`, Windows considère l'entrée activée
        // (et la refait « activée » à la connexion).
        self.keys
            .remove(APPROVED, VALUE)
            .map_err(|e| failed(Step::Remove, APPROVED, e))
    }
}
