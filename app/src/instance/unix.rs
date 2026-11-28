//! Le transport Unix de l'instance unique : une socket `app.sock` dans le
//! dossier privé du point de rendez-vous, une ligne par ordre et par réponse.

use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::protocol::{Answer, Order};
use super::{answer_of, read_line, remaining, reply_to, Endpoint};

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
    let line = read_line(Deadline {
        stream,
        deadline: Instant::now() + SERVER_IO,
    })?;
    let reply = reply_to(line, sink);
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
        answer_of(read_line(Deadline {
            stream: &stream,
            deadline,
        })?)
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
        let line = read_line(Deadline {
            stream: &client,
            deadline: Instant::now() + Duration::from_secs(1),
        })
        .unwrap();
        assert_eq!(line.as_deref(), Some(&b"ok"[..]));
    }
}
