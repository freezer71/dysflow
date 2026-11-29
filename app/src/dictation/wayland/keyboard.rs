//! Le clavier virtuel de la saisie (`zwp_virtual_keyboard_v1`, généré par
//! wayland-scanner depuis `app/protocols/virtual-keyboard-unstable-v1.xml`),
//! sur la connexion, le siège et le fil du `Clipboard`. Il n'envoie que
//! Ctrl+V ou Ctrl+Maj+V (`rules::steps`), avec son propre keymap de trois
//! touches (`rules::keymap`) : le vrai clavier garde le sien.

use super::clipboard::{Clipboard, LoopState};
use super::rules::{keymap, KeyStep};
use rustix::fs::{memfd_create, MemfdFlags};
use rustix::time::{clock_gettime, ClockId};
use std::os::fd::AsFd;
use wayland_client::{Connection, Dispatch, QueueHandle};

/// Le protocole, tel que wayland-scanner le génère (comme les crates
/// wayland-protocols).
#[allow(dead_code, non_camel_case_types, unused_unsafe, unused_variables)]
#[allow(non_upper_case_globals, non_snake_case, unused_imports)]
#[allow(missing_docs, clippy::all)]
pub mod protocol {
    use wayland_client;
    // Le code généré nomme `wayland_backend`, que wayland-client réexporte
    // (pas de dépendance directe de plus).
    use wayland_client::backend as wayland_backend;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("./protocols/virtual-keyboard-unstable-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("./protocols/virtual-keyboard-unstable-v1.xml");
}

use protocol::zwp_virtual_keyboard_manager_v1::{self, ZwpVirtualKeyboardManagerV1};
use protocol::zwp_virtual_keyboard_v1::{self, ZwpVirtualKeyboardV1};

/// Le format du keymap : `keymap_format.xkb_v1` de `wl_keyboard`.
const XKB_V1: u32 = 1;

/// Le clavier virtuel, créé une fois par connexion (son keymap envoyé une
/// fois). `Send + Sync` : ses requêtes partent du fil de l'appelant.
pub struct VirtualKeyboard {
    keyboard: ZwpVirtualKeyboardV1,
    conn: Connection,
}

/// Pourquoi le clavier virtuel manque.
#[derive(Debug)]
pub enum Missing {
    /// Le compositeur ne l'annonce pas (KDE, GNOME…) : la connexion reste bonne.
    NotOffered,
    /// Le compositeur l'a refusé : l'erreur de protocole a fermé la connexion.
    Refused(String),
    /// Autre échec (memfd, fil qui ne répond pas).
    Failed(String),
}

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Missing::NotOffered => write!(f, "zwp_virtual_keyboard_manager_v1 non annoncé"),
            Missing::Refused(why) => write!(f, "refusé par le compositeur : {why}"),
            Missing::Failed(why) => write!(f, "{why}"),
        }
    }
}

impl VirtualKeyboard {
    /// Crée le clavier virtuel sur le siège du `Clipboard` et lui envoie son
    /// keymap. Bloquant (un aller-retour, qui dit aussitôt un refus du
    /// compositeur) : jamais sur le fil de l'interface.
    pub fn create(clipboard: &Clipboard) -> Result<VirtualKeyboard, Missing> {
        clipboard
            .run(|state: &mut LoopState| {
                let qh = state.queue_handle();
                let manager = state
                    .globals()
                    .bind::<ZwpVirtualKeyboardManagerV1, _, _>(qh, 1..=1, ())
                    .map_err(|_| Missing::NotOffered)?;
                let keyboard = manager.create_virtual_keyboard(state.seat(), qh, ());
                let sent = send_keymap(&keyboard);
                if let Err(why) = sent {
                    keyboard.destroy();
                    return Err(Missing::Failed(why));
                }
                // Un compositeur qui refuse le clavier envoie une erreur de
                // protocole : l'aller-retour la reçoit ici.
                if let Err(e) = state.connection().roundtrip() {
                    return Err(Missing::Refused(e.to_string()));
                }
                Ok(VirtualKeyboard {
                    keyboard,
                    conn: state.connection().clone(),
                })
            })
            .unwrap_or_else(|| {
                Err(Missing::Failed(
                    "le fil dysflow-saisie ne répond pas".into(),
                ))
            })
    }

    /// Envoie les pas, tous d'un bloc (horodatés en millisecondes du temps
    /// monotone), puis attend que le compositeur les ait traités. Les requêtes
    /// partent ensemble dans le même envoi : aucune touche ne reste enfoncée
    /// faute d'un pas. Bloquant.
    pub fn send(&self, steps: &[KeyStep]) -> Result<(), String> {
        for step in steps {
            if let Some(depressed) = step.modifiers {
                self.keyboard.modifiers(depressed, 0, 0, 0);
            }
            if let Some((key, down)) = step.key {
                self.keyboard.key(now_ms(), key, u32::from(down));
            }
        }
        self.conn
            .roundtrip()
            .map(|_| ())
            .map_err(|e| format!("envoi des touches au compositeur : {e}"))
    }
}

impl Drop for VirtualKeyboard {
    fn drop(&mut self) {
        self.keyboard.destroy();
        let _ = self.conn.flush();
    }
}

const _: fn() = || {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<VirtualKeyboard>();
};

/// Le temps monotone en millisecondes (la base du protocole est libre, la
/// même horloge pour toutes les requêtes du clavier).
fn now_ms() -> u32 {
    let t = clock_gettime(ClockId::Monotonic);
    // Le protocole compte sur 32 bits : la valeur fait le tour, comme celles
    // des vrais claviers.
    (t.tv_sec as u64)
        .wrapping_mul(1000)
        .wrapping_add(t.tv_nsec as u64 / 1_000_000) as u32
}

/// Le keymap dans un memfd (terminé par un NUL, compté dans la taille),
/// au format XKB v1.
fn send_keymap(keyboard: &ZwpVirtualKeyboardV1) -> Result<(), String> {
    let mut bytes = keymap().as_bytes().to_vec();
    bytes.push(0);
    let fd = memfd_create("dysflow-keymap", MemfdFlags::CLOEXEC)
        .map_err(|e| format!("memfd du keymap : {e}"))?;
    let mut written = 0;
    while written < bytes.len() {
        match rustix::io::write(&fd, &bytes[written..]) {
            Ok(0) => return Err("memfd du keymap : écriture nulle".to_string()),
            Ok(n) => written += n,
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(format!("memfd du keymap : {e}")),
        }
    }
    let size = u32::try_from(bytes.len()).map_err(|_| "keymap trop grand".to_string())?;
    // La requête copie le descripteur : le nôtre se ferme à la sortie.
    keyboard.keymap(XKB_V1, fd.as_fd(), size);
    Ok(())
}

impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for LoopState {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardManagerV1,
        _: zwp_virtual_keyboard_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpVirtualKeyboardV1, ()> for LoopState {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardV1,
        _: zwp_virtual_keyboard_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
