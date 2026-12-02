//! L'instance unique de l'app : une seule app tourne par utilisateur, et les
//! lancements suivants lui passent leurs ordres au lieu de s'ouvrir.
//!
//! L'élection, la même sur chaque système : le dossier du point de
//! rendez-vous est créé (privé sous Unix), puis `app.lock` est verrouillé
//! sans attendre. Le verrou obtenu, cette instance est la principale ; refusé,
//! une instance vit et celle-ci est seconde. Le noyau libère le verrou à la
//! mort du processus : une socket orpheline ne bloque donc jamais.

pub mod protocol;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::io;
#[cfg(any(unix, windows))]
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;
#[cfg(any(unix, windows))]
use std::time::Instant;

use protocol::{Answer, Order};

/// L'attente de la seconde instance : se connecter, écrire, lire la réponse.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(3);

/// L'attente de GPUI par le fil d'écoute, pour un ordre.
pub const ANSWER_WAIT: Duration = Duration::from_secs(2);

/// Le temps qu'une connexion acceptée par la principale peut prendre pour
/// envoyer sa ligne, puis pour recevoir la réponse : une connexion lente ou
/// muette ne bloque pas les suivantes plus longtemps. Le même sous Unix et
/// sous Windows.
#[cfg(any(unix, windows))]
const SERVER_IO: Duration = Duration::from_secs(2);

/// L'intervalle entre deux essais de connexion du client.
#[cfg(any(unix, windows))]
const RETRY: Duration = Duration::from_millis(50);

/// Le point de rendez-vous des instances : un dossier propre à l'utilisateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    dir: PathBuf,
}

impl Endpoint {
    pub fn in_dir(dir: PathBuf) -> Endpoint {
        Endpoint { dir }
    }

    /// Le point de rendez-vous de l'utilisateur ; `None` sans dossier possible.
    pub fn for_user() -> Option<Endpoint> {
        user_dir(|k| std::env::var_os(k), dysflow::paths::cache_dir()).map(Endpoint::in_dir)
    }

    pub fn lock_path(&self) -> PathBuf {
        self.dir.join("app.lock")
    }

    pub fn socket_path(&self) -> PathBuf {
        self.dir.join("app.sock")
    }

    /// Le nom du tube nommé de l'utilisateur courant (son SID, tiré du jeton
    /// du processus).
    #[cfg(windows)]
    pub fn pipe_name(&self) -> io::Result<String> {
        Ok(pipe_name(&self.dir, &windows::current_sid()?))
    }
}

/// `$XDG_RUNTIME_DIR/dysflow` si la variable est un chemin absolu, sinon
/// `<cache>/instance`, où `cache` est déjà le dossier de Dysflow
/// (`~/.cache/dysflow` sous Linux, `%LOCALAPPDATA%\dysflow` sous Windows).
/// Ce dossier-là est à l'instance seule : `claim` le rend privé sans toucher
/// aux droits du cache, qui appartient au cœur.
pub fn user_dir(env: impl Fn(&str) -> Option<OsString>, cache: Option<PathBuf>) -> Option<PathBuf> {
    match env("XDG_RUNTIME_DIR").map(PathBuf::from) {
        Some(runtime) if runtime.is_absolute() => Some(runtime.join("dysflow")),
        _ => cache.map(|dir| dir.join("instance")),
    }
}

/// Le nom du tube nommé Windows : `\\.\pipe\dysflow-app-`, le SID de
/// l'utilisateur en texte (`S-1-5-21-…`), `-`, puis le FNV-1a 64 bits, en 16
/// chiffres hexadécimaux, du dossier en minuscules. Le SID le rend propre à
/// chaque compte, sans dépendre du nom d'utilisateur contenu dans le dossier,
/// l'empreinte à chaque dossier. Le SID n'est pas un secret (un autre compte
/// du poste peut le retrouver) : la protection vient de la DACL du tube et de
/// la vérification du SID de chaque pair (`windows.rs`).
pub fn pipe_name(dir: &Path, sid: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in dir.to_string_lossy().to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!(r"\\.\pipe\dysflow-app-{sid}-{hash:016x}")
}

/// Le résultat de l'élection.
#[derive(Debug)]
pub enum Claim {
    /// Aucune autre instance : celle-ci reçoit les ordres.
    Primary(Primary),
    /// Une instance vit : celle-ci lui passe ses ordres.
    Secondary(Secondary),
}

/// L'instance principale : elle tient le verrou et le transport ouvert.
#[derive(Debug)]
pub struct Primary {
    lock: File,
    server: Server,
}

/// La seconde instance : elle sait joindre la principale.
#[derive(Debug)]
pub struct Secondary(Client);

#[cfg(unix)]
use unix::{Client, Server};

#[cfg(windows)]
use windows::{Client, Server};

#[cfg(not(any(unix, windows)))]
use unsupported::{Client, Server};

/// L'élection : le dossier, puis le verrou de `app.lock`. Sous Unix,
/// `ErrorKind::InvalidInput` si le chemin de la socket ne tient pas dans
/// `sun_path` ; sous Windows, `ErrorKind::AddrInUse` si un autre processus
/// tient déjà le tube ; sans transport pour ce système,
/// `ErrorKind::Unsupported`.
pub fn claim(endpoint: &Endpoint) -> io::Result<Claim> {
    #[cfg(unix)]
    unix::check(endpoint)?;
    #[cfg(not(any(unix, windows)))]
    unsupported::check(endpoint)?;

    create_dir(&endpoint.dir)?;
    let lock = open_lock(&endpoint.lock_path())?;
    match lock.try_lock() {
        Ok(()) => {
            let server = Server::bind(endpoint)?;
            Ok(Claim::Primary(Primary { lock, server }))
        }
        Err(TryLockError::WouldBlock) => Ok(Claim::Secondary(Secondary(Client::new(endpoint)?))),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

impl Primary {
    /// Lance le fil `dysflow-instance`, qui répond aux ordres par `sink` et
    /// garde le verrou jusqu'à la fin du processus.
    pub fn serve(self, sink: impl Fn(Order) -> Answer + Send + 'static) -> io::Result<()> {
        let Primary { lock, server } = self;
        std::thread::Builder::new()
            .name("dysflow-instance".into())
            .spawn(move || {
                let _lock = lock;
                server.run(sink)
            })
            .map(drop)
    }
}

impl Secondary {
    /// Passe l'ordre à la principale et rend sa réponse, en `timeout` au plus.
    pub fn send(&self, order: &Order, timeout: Duration) -> io::Result<Answer> {
        let line = protocol::encode_order(order)
            .map_err(|text| io::Error::new(io::ErrorKind::InvalidInput, text))?;
        self.0.send(&line, timeout)
    }
}

#[cfg(unix)]
fn create_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    // Les parents (le cache du cœur) gardent les droits ordinaires : seul le
    // dossier de l'instance est privé.
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    // Un dossier de l'instance déjà là, trop ouvert, redevient privé.
    let mode = std::fs::metadata(dir)?.permissions().mode();
    if mode & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn create_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)
}

fn open_lock(path: &Path) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Le temps restant avant `deadline` ; `TimedOut` s'il n'en reste plus.
#[cfg(any(unix, windows))]
fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(io::Error::from(io::ErrorKind::TimedOut))
    } else {
        Ok(left)
    }
}

/// Lit une ligne de `reader` (que le transport borne à son échéance), sans
/// jamais garder plus de `MAX_LINE + 1` octets en mémoire. `Ok(None)` si la
/// ligne dépasse `MAX_LINE` ; une ligne vide (connexion fermée sans rien
/// envoyer) est `UnexpectedEof`.
#[cfg(any(unix, windows))]
fn read_line(reader: impl Read) -> io::Result<Option<Vec<u8>>> {
    let reader = reader.take(protocol::MAX_LINE as u64 + 1);
    let mut line = Vec::new();
    BufReader::new(reader).read_until(b'\n', &mut line)?;
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    } else if line.len() > protocol::MAX_LINE {
        return Ok(None);
    } else if line.is_empty() {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(Some(line))
}

/// La réponse de la principale à une ligne lue par `read_line`, encodée et
/// sans `\n` : `sink` n'est appelé que pour un ordre valide.
#[cfg(any(unix, windows))]
fn reply_to(line: Option<Vec<u8>>, sink: impl FnOnce(Order) -> Answer) -> String {
    match line {
        Some(bytes) => match String::from_utf8(bytes) {
            Ok(text) => protocol::respond(&text, sink),
            Err(_) => protocol::encode_answer(&Answer::Error(
                dysflow::tr!("Unreadable order", "Ordre illisible").into(),
            )),
        },
        None => protocol::encode_answer(&Answer::Error(
            dysflow::tr!("Line too long", "Ligne trop longue").into(),
        )),
    }
}

/// La réponse lue par la seconde instance ; `InvalidData` si elle dépasse
/// `MAX_LINE`.
#[cfg(any(unix, windows))]
fn answer_of(line: Option<Vec<u8>>) -> io::Result<Answer> {
    match line {
        Some(bytes) => Ok(protocol::decode_answer(&String::from_utf8_lossy(&bytes))),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            dysflow::tr!(
                "The answer line is too long",
                "La ligne de réponse est trop longue"
            ),
        )),
    }
}

/// Un système sans transport : `check` refuse avant toute élection, et les
/// types n'ont aucune valeur.
#[cfg(not(any(unix, windows)))]
mod unsupported {
    use std::io;
    use std::time::Duration;

    use super::protocol::{Answer, Order};
    use super::Endpoint;

    pub fn check(_: &Endpoint) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    #[derive(Debug)]
    pub enum Server {}

    impl Server {
        pub fn bind(_: &Endpoint) -> io::Result<Server> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }

        pub fn run(self, _: impl Fn(Order) -> Answer) {
            match self {}
        }
    }

    #[derive(Debug)]
    pub enum Client {}

    impl Client {
        pub fn new(_: &Endpoint) -> io::Result<Client> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }

        pub fn send(&self, _: &str, _: Duration) -> io::Result<Answer> {
            match *self {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    /// Un dossier d'exécution absolu pour le système qui exécute le test.
    #[cfg(windows)]
    const RUNTIME: &str = r"C:\run\user\1000";
    #[cfg(not(windows))]
    const RUNTIME: &str = "/run/user/1000";

    #[test]
    fn user_dir_prefers_an_absolute_runtime_dir() {
        let env = |v: Option<&'static str>| {
            move |k: &str| {
                (k == "XDG_RUNTIME_DIR")
                    .then(|| v.map(OsString::from))
                    .flatten()
            }
        };
        let cache = Some(PathBuf::from("/home/u/.cache/dysflow"));
        assert_eq!(
            user_dir(env(Some(RUNTIME)), cache.clone()),
            Some(Path::new(RUNTIME).join("dysflow"))
        );
        // Sans dossier d'exécution, un sous-dossier à nous dans le cache.
        let ours = Some(PathBuf::from("/home/u/.cache/dysflow/instance"));
        assert_eq!(user_dir(env(Some("relatif")), cache.clone()), ours);
        assert_eq!(user_dir(env(None), cache.clone()), ours);
        assert_eq!(user_dir(env(None), None), None);
    }

    #[test]
    fn pipe_names_are_stable_and_distinct() {
        const ANA: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";
        const BEA: &str = "S-1-5-21-1004336348-1177238915-682003330-1002";
        let dir = Path::new(r"C:\Users\Ana\AppData\Local\dysflow");
        let a = pipe_name(dir, ANA);
        let prefix = format!(r"\\.\pipe\dysflow-app-{ANA}-");
        assert!(
            a.starts_with(&prefix) && a.len() == prefix.len() + 16,
            "{a}"
        );
        assert!(a[prefix.len()..].bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(
            a,
            pipe_name(Path::new(r"c:\users\ana\appdata\local\dysflow"), ANA)
        );
        // Un autre dossier, ou le même dossier pour un autre compte.
        assert_ne!(
            a,
            pipe_name(Path::new(r"C:\Users\Bea\AppData\Local\dysflow"), ANA)
        );
        assert_ne!(a, pipe_name(dir, BEA));
    }
}
