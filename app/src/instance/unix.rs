//! Le transport Unix de l'instance unique : une socket `app.sock` dans le
//! dossier privé du point de rendez-vous, une ligne par ordre et par réponse.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::protocol::{self, Answer, Order, MAX_LINE};
use super::Endpoint;

/// La plus longue socket acceptée, en octets (`sun_path` : 104 sur macOS,
/// 108 sous Linux, avec le zéro final).
const MAX_SOCKET_PATH: usize = 100;

/// Le temps qu'une connexion acceptée peut prendre pour envoyer sa ligne, puis
/// pour recevoir la réponse : une connexion lente ou muette ne bloque pas les
/// suivantes plus longtemps.
const SERVER_IO: Duration = Duration::from_secs(2);

/// L'intervalle entre deux essais de connexion du client.
const RETRY: Duration = Duration::from_millis(50);

/// Refuse un point de rendez-vous dont la socket ne tiendrait pas dans
/// `sun_path`.
pub fn check(endpoint: &Endpoint) -> io::Result<()> {
    let path = endpoint.socket_path();
    if path.as_os_str().len() > MAX_SOCKET_PATH {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            dysflow::tr!(
                en = "The socket path is too long: {}",
                fr = "Le chemin de la socket est trop long : {}",
                path.display()
            ),
        ));
    }
    Ok(())
}

/// La socket d'écoute de la principale.
#[derive(Debug)]
pub struct Server {
    listener: UnixListener,
}

impl Server {
    /// Retire une socket restante (le verrou prouve qu'aucune instance n'y
    /// écoute), puis écoute.
    pub fn bind(endpoint: &Endpoint) -> io::Result<Server> {
        let path = endpoint.socket_path();
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        Ok(Server {
            listener: UnixListener::bind(&path)?,
        })
    }

    /// Traite les connexions une à une, sans fin.
    pub fn run(self, sink: impl Fn(Order) -> Answer) {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // Une connexion ratée (fermée, trop lente) ne concerne
                    // qu'elle.
                    let _ = serve_one(&stream, &sink);
                }
                // Par exemple trop de fichiers ouverts : ne pas tourner à vide.
                Err(_) => std::thread::sleep(RETRY),
            }
        }
    }
}

fn serve_one(stream: &UnixStream, sink: &impl Fn(Order) -> Answer) -> io::Result<()> {
    let line = read_line(stream, Instant::now() + SERVER_IO);
    let reply = match line {
        Ok(Some(bytes)) => match String::from_utf8(bytes) {
            Ok(text) => protocol::respond(&text, sink),
            Err(_) => protocol::encode_answer(&Answer::Error(
                dysflow::tr!("Unreadable order", "Ordre illisible").into(),
            )),
        },
        Ok(None) => protocol::encode_answer(&Answer::Error(
            dysflow::tr!("Line too long", "Ligne trop longue").into(),
        )),
        Err(e) => return Err(e),
    };
    stream.set_write_timeout(Some(SERVER_IO))?;
    let mut writer = stream;
    writer.write_all(format!("{reply}\n").as_bytes())?;
    writer.flush()
}

/// Le client de la seconde instance.
#[derive(Debug)]
pub struct Client {
    path: PathBuf,
}

impl Client {
    pub fn new(endpoint: &Endpoint) -> io::Result<Client> {
        Ok(Client {
            path: endpoint.socket_path(),
        })
    }

    /// Se connecte (la principale peut être entre le verrou et `bind`), écrit
    /// la ligne et lit la réponse, le tout en `timeout` au plus.
    pub fn send(&self, line: &str, timeout: Duration) -> io::Result<Answer> {
        let deadline = Instant::now() + timeout;
        let stream = connect(&self.path, deadline)?;
        stream.set_write_timeout(Some(remaining(deadline)?))?;
        let mut writer = &stream;
        writer.write_all(format!("{line}\n").as_bytes())?;
        writer.flush()?;
        match read_line(&stream, deadline)? {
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
}

fn connect(path: &Path, deadline: Instant) -> io::Result<UnixStream> {
    loop {
        match UnixStream::connect(path) {
            Ok(stream) => return Ok(stream),
            Err(e) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(e);
                }
                std::thread::sleep(left.min(RETRY));
            }
        }
    }
}

/// Le temps restant avant `deadline` ; `TimedOut` s'il n'en reste plus.
fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(io::Error::from(io::ErrorKind::TimedOut))
    } else {
        Ok(left)
    }
}

/// Lit une ligne avant `deadline`, sans jamais garder plus de `MAX_LINE + 1`
/// octets en mémoire. `Ok(None)` si la ligne dépasse `MAX_LINE` ; une ligne
/// vide (connexion fermée sans rien envoyer) est `UnexpectedEof`.
fn read_line(stream: &UnixStream, deadline: Instant) -> io::Result<Option<Vec<u8>>> {
    let reader = Deadline { stream, deadline }.take(MAX_LINE as u64 + 1);
    let mut line = Vec::new();
    BufReader::new(reader).read_until(b'\n', &mut line)?;
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    } else if line.len() > MAX_LINE {
        return Ok(None);
    } else if line.is_empty() {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(Some(line))
}

/// Un flux dont chaque lecture s'arrête à `deadline` : un envoi goutte à
/// goutte ne repousse pas l'échéance.
struct Deadline<'a> {
    stream: &'a UnixStream,
    deadline: Instant,
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self
            .stream
            .set_read_timeout(Some(remaining(self.deadline)?))
        {
            Ok(()) => {}
            // macOS refuse de régler le délai quand le pair a déjà fermé : la
            // lecture ne peut alors plus bloquer, et rend ce qui reste reçu.
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => {}
            Err(e) => return Err(e),
        }
        let mut stream = self.stream;
        stream.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La principale répond puis ferme avant que le client ne lise : la
    /// réponse déjà reçue se lit quand même (macOS refuse alors de régler le
    /// délai de lecture, `EINVAL`).
    #[test]
    fn an_answer_sent_before_the_peer_closed_is_still_read() {
        let (mut server, client) = UnixStream::pair().unwrap();
        server.write_all(b"ok\n").unwrap();
        drop(server);
        let line = read_line(&client, Instant::now() + Duration::from_secs(1)).unwrap();
        assert_eq!(line.as_deref(), Some(&b"ok"[..]));
    }
}
