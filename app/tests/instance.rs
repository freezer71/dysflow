//! L'instance unique de bout en bout : le verrou, l'élection et le transport
//! du système, dans un dossier temporaire propre à chaque test (jamais le vrai
//! `$XDG_RUNTIME_DIR` ni le vrai cache).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use dysflow_app::instance::protocol::{Answer, Order};
use dysflow_app::instance::{claim, Claim, Endpoint, SEND_TIMEOUT};

/// Un dossier temporaire propre au test, créé vide et retiré à la fin. Le
/// préfixe est court : le chemin de la socket doit tenir dans `sun_path`
/// (104 octets sur macOS).
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("dfi-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dossier temporaire");
        Scratch(dir)
    }

    fn endpoint(&self) -> Endpoint {
        Endpoint::in_dir(self.0.clone())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_first_claim_serves_and_the_second_sends() {
    let scratch = Scratch::new("serve");
    let ep = scratch.endpoint();
    let Claim::Primary(primary) = claim(&ep).unwrap() else {
        panic!("première : principale")
    };
    let (tx, rx) = std::sync::mpsc::channel();
    primary
        .serve(move |order| {
            tx.send(order).unwrap();
            Answer::Ok
        })
        .unwrap();
    let Claim::Secondary(second) = claim(&ep).unwrap() else {
        panic!("seconde : secondaire")
    };
    assert_eq!(second.send(&Order::Show, SEND_TIMEOUT).unwrap(), Answer::Ok);
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Order::Show
    );
    let file = std::env::temp_dir().join("un dossier/é 100%.pdf");
    assert_eq!(
        second
            .send(&Order::Open(file.clone()), SEND_TIMEOUT)
            .unwrap(),
        Answer::Ok
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        Order::Open(file)
    );
}

#[test]
fn the_answer_of_the_primary_comes_back() {
    let scratch = Scratch::new("answer");
    let ep = scratch.endpoint();
    let Claim::Primary(primary) = claim(&ep).unwrap() else {
        panic!("première : principale")
    };
    primary.serve(|_| Answer::Unavailable).unwrap();
    let Claim::Secondary(second) = claim(&ep).unwrap() else {
        panic!("seconde : secondaire")
    };
    assert_eq!(
        second.send(&Order::Dictate, SEND_TIMEOUT).unwrap(),
        Answer::Unavailable
    );
}

#[test]
fn a_dropped_primary_frees_the_place() {
    let scratch = Scratch::new("drop");
    let ep = scratch.endpoint();
    let first = claim(&ep).unwrap();
    assert!(matches!(first, Claim::Primary(_)));
    drop(first);
    assert!(matches!(claim(&ep).unwrap(), Claim::Primary(_)));
}

#[cfg(unix)]
#[test]
fn a_socket_left_by_a_dead_instance_does_not_block() {
    let scratch = Scratch::new("orphan");
    let ep = scratch.endpoint();
    std::fs::create_dir_all(ep.socket_path().parent().unwrap()).unwrap();
    drop(std::os::unix::net::UnixListener::bind(ep.socket_path()).unwrap());
    assert!(ep.socket_path().exists(), "la socket orpheline est là");
    let Claim::Primary(primary) = claim(&ep).unwrap() else {
        panic!("l'orpheline ne bloque pas")
    };
    primary.serve(|_| Answer::Ok).unwrap();
    let Claim::Secondary(second) = claim(&ep).unwrap() else {
        panic!("seconde : secondaire")
    };
    assert_eq!(second.send(&Order::Show, SEND_TIMEOUT).unwrap(), Answer::Ok);
}

#[test]
fn simultaneous_claims_make_one_primary() {
    const N: usize = 8;
    let scratch = Scratch::new("race");
    let dir = scratch.0.clone();
    let start = Arc::new(Barrier::new(N));
    let counted = Arc::new(Barrier::new(N));
    let primaries = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..N)
        .map(|_| {
            let (dir, start, counted, primaries) = (
                dir.clone(),
                start.clone(),
                counted.clone(),
                primaries.clone(),
            );
            std::thread::spawn(move || {
                let ep = Endpoint::in_dir(dir);
                start.wait();
                let held = claim(&ep).unwrap();
                if matches!(held, Claim::Primary(_)) {
                    primaries.fetch_add(1, Ordering::SeqCst);
                }
                // Chacun garde son `Claim` jusqu'à ce que tous aient compté.
                counted.wait();
                drop(held);
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(primaries.load(Ordering::SeqCst), 1);
}

#[test]
fn a_primary_that_never_answers_times_out() {
    let scratch = Scratch::new("mute");
    let ep = scratch.endpoint();
    let _primary = claim(&ep).unwrap(); // jamais `serve`
    let Claim::Secondary(second) = claim(&ep).unwrap() else {
        panic!("seconde : secondaire")
    };
    let start = Instant::now();
    assert!(second
        .send(&Order::Show, Duration::from_millis(300))
        .is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[cfg(unix)]
#[test]
fn the_endpoint_dir_is_private_and_long_paths_are_refused() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("mode");
    let ep = scratch.endpoint();
    let held = claim(&ep).unwrap();
    assert!(matches!(held, Claim::Primary(_)));
    let mode = std::fs::metadata(&scratch.0).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o700,
        "le dossier n'est lisible que par son utilisateur"
    );

    let long = Scratch::new(&"l".repeat(120));
    let err = claim(&long.endpoint()).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}

/// Un dossier qui n'existe pas encore est créé privé (pas seulement remis en
/// 0o700 après coup), et le dossier parent (le cache du cœur) garde ses droits.
#[cfg(unix)]
#[test]
fn a_new_endpoint_dir_is_created_private() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("new");
    std::fs::set_permissions(&scratch.0, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dir = scratch.0.join("instance");
    assert!(!dir.exists());
    let held = claim(&Endpoint::in_dir(dir.clone())).unwrap();
    assert!(matches!(held, Claim::Primary(_)));
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    let parent = std::fs::metadata(&scratch.0).unwrap().permissions().mode();
    assert_eq!(parent & 0o777, 0o755, "le parent n'est pas touché");
}

/// Une connexion brute au transport, sans passer par `Secondary` : la
/// principale peut être occupée par le client précédent (tube Windows à une
/// seule instance), d'où les essais jusqu'à `SEND_TIMEOUT`.
#[cfg(unix)]
fn raw_connect(ep: &Endpoint) -> std::os::unix::net::UnixStream {
    retry(|| std::os::unix::net::UnixStream::connect(ep.socket_path()))
}

#[cfg(windows)]
fn raw_connect(ep: &Endpoint) -> std::fs::File {
    retry(|| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(ep.pipe_name().unwrap())
    })
}

fn retry<T>(mut connect: impl FnMut() -> std::io::Result<T>) -> T {
    let deadline = Instant::now() + SEND_TIMEOUT;
    loop {
        match connect() {
            Ok(conn) => return conn,
            Err(e) if Instant::now() >= deadline => panic!("connexion : {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// Une connexion muette (qui n'écrit rien) ou une ligne trop longue ne
/// bloquent pas la principale au-delà de `SEND_TIMEOUT`.
#[test]
fn a_mute_or_oversized_client_does_not_block_the_primary() {
    use dysflow_app::instance::protocol::MAX_LINE;
    use std::io::{BufRead, BufReader, Write};

    let scratch = Scratch::new("slow");
    let ep = scratch.endpoint();
    let Claim::Primary(primary) = claim(&ep).unwrap() else {
        panic!("première : principale")
    };
    primary.serve(|_| Answer::Ok).unwrap();

    // Une ligne trop longue : une réponse d'erreur, sans passer par le puits.
    // L'échange tourne dans un fil borné dans le temps : les lectures et
    // écritures brutes d'un tube Windows n'ont pas de délai, le test échoue au
    // lieu de bloquer.
    let (tx, rx) = std::sync::mpsc::channel();
    let big_ep = ep.clone();
    std::thread::spawn(move || {
        let mut big = raw_connect(&big_ep);
        let line = format!("dysflow-app 1 ouvrir /{}\n", "a".repeat(MAX_LINE + 10));
        // La principale peut fermer avant d'avoir tout lu : l'écriture peut
        // échouer.
        let _ = big.write_all(line.as_bytes());
        let mut reply = String::new();
        let read = BufReader::new(&big).read_line(&mut reply).map(|_| reply);
        let _ = tx.send(read.map_err(|e| e.to_string()));
    });
    let reply = rx
        .recv_timeout(SEND_TIMEOUT * 2)
        .expect("la ligne trop longue reçoit une réponse à temps")
        .unwrap();
    assert!(reply.starts_with("erreur"), "{reply:?}");

    // Une connexion muette, gardée ouverte pendant l'ordre suivant.
    let mute = raw_connect(&ep);
    let Claim::Secondary(second) = claim(&ep).unwrap() else {
        panic!("seconde : secondaire")
    };
    let start = Instant::now();
    assert_eq!(second.send(&Order::Show, SEND_TIMEOUT).unwrap(), Answer::Ok);
    assert!(start.elapsed() < SEND_TIMEOUT);
    drop(mute);
}
