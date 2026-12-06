//! Les sources de « Lire la sélection » sous Linux.
//!
//! - X11 : la sélection primaire par une connexion X11 à soi (`X11Primary`),
//!   sur l'exécuteur de fond comme toute la chaîne.
//! - Wayland avec data-control (Hyprland, Sway, KDE) : la primaire par la
//!   connexion de `dictation::wayland`, sans focus (`DataControlPrimary`) ;
//!   le presse-papiers ensuite par le même protocole (`clipboard_text`).
//! - Wayland sans data-control (GNOME) : rien ne se lit sans focus. Le
//!   lecteur s'affiche d'abord, puis lit la primaire une fois devant
//!   (`AppShell::set_after_focus`).
//!
//! Chaque lecture ouvre sa connexion et la ferme : aucun fil ne reste, et
//! rien ne s'éveille entre deux appuis.
//!
//! Les décisions (`primary_outcome`, `linux_capture`, `x11_text`) s'essaient
//! sur tous les systèmes ; les connexions sont sous `cfg(target_os = "linux")`.

use std::sync::Arc;
use std::time::Duration;

use crate::capture::{CaptureChain, CaptureOutcome, TextSource};
use crate::dictation::wayland::rules::SECRET_HINT;

/// La réponse d'une lecture de la primaire : texte non blanc → `Text` ;
/// vide ou illisible → `Unsupported` (la suite : le presse-papiers).
pub fn primary_outcome(text: Option<String>) -> CaptureOutcome {
    match text {
        Some(text) if !text.trim().is_empty() => CaptureOutcome::Text(text),
        _ => CaptureOutcome::Unsupported,
    }
}

/// Le presse-papiers Wayland est-il marqué secret ? `hint` : la valeur de
/// `x-kde-passwordManagerHint` offerte (KeePassXC, KDE), lue si offerte.
pub fn wayland_secret(hint: Option<&[u8]>) -> bool {
    hint.is_some_and(|value| value.trim_ascii() == SECRET_HINT.1)
}

/// Comment cette session lit la sélection.
pub enum LinuxCapture {
    /// Sans attendre le focus, par cette chaîne.
    Direct(CaptureChain),
    /// Une fois le lecteur devant (GNOME).
    AfterFocus,
}

/// `x11` : la session est X11 (`hotkey::service::x11_session`) ;
/// `data_control` : le compositeur Wayland offre data-control.
pub fn linux_capture(x11: bool, data_control: bool) -> LinuxCapture {
    if x11 {
        LinuxCapture::Direct(CaptureChain::new(vec![Arc::new(X11Primary)]))
    } else if data_control {
        LinuxCapture::Direct(CaptureChain::new(vec![Arc::new(DataControlPrimary)]))
    } else {
        LinuxCapture::AfterFocus
    }
}

/// La primaire par data-control, sans focus : une connexion ouverte pour
/// l'appui, puis fermée. Sans data-control, ou sans primaire
/// (`zwlr-data-control` version 1) : `Unsupported`.
pub struct DataControlPrimary;

impl TextSource for DataControlPrimary {
    fn name(&self) -> &'static str {
        "primaire (data-control)"
    }

    fn outcome(&self) -> CaptureOutcome {
        #[cfg(target_os = "linux")]
        {
            primary_outcome(wayland::read_primary())
        }
        #[cfg(not(target_os = "linux"))]
        CaptureOutcome::Unsupported
    }
}

/// Les cibles demandées au propriétaire de la primaire X11, dans l'ordre.
pub const X11_TARGETS: [&str; 2] = ["UTF8_STRING", "STRING"];
/// L'attente au plus de la réponse du propriétaire (`SelectionNotify`), pour
/// toutes les cibles : un propriétaire qui ne répond pas ne retient pas la
/// capture.
pub const X11_WAIT: Duration = Duration::from_millis(250);
/// La taille au plus de ce qui se lit (celle de Windows et de Wayland).
pub const X11_LIMIT: usize = crate::dictation::wayland::rules::SAVE_LIMIT;

/// Ce que le propriétaire a mis dans notre propriété.
#[derive(Clone, PartialEq, Debug)]
pub enum Converted {
    /// Il ne sait pas convertir vers cette cible.
    Refused,
    /// Un transfert incrémental (`INCR`), pour les gros textes : pas lu.
    Incr,
    /// Plus long que `X11_LIMIT` : pas lu, jamais tronqué.
    Partial,
    Bytes(Vec<u8>),
}

/// Le texte d'une conversion vers `target` : UTF-8 pour `UTF8_STRING`,
/// Latin-1 pour `STRING`. `None` si rien n'est lisible.
pub fn x11_text(target: &str, converted: Converted) -> Option<String> {
    let Converted::Bytes(bytes) = converted else {
        return None;
    };
    Some(match target {
        "STRING" => bytes.iter().map(|&b| char::from(b)).collect(),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// La primaire de X11, lue hors du fil de l'interface par une connexion à
/// soi : `ConvertSelection` vers une petite fenêtre jamais affichée.
pub struct X11Primary;

impl TextSource for X11Primary {
    fn name(&self) -> &'static str {
        "primaire (X11)"
    }

    fn outcome(&self) -> CaptureOutcome {
        #[cfg(target_os = "linux")]
        {
            primary_outcome(x11::read_primary())
        }
        #[cfg(not(target_os = "linux"))]
        CaptureOutcome::Unsupported
    }
}

#[cfg(target_os = "linux")]
pub use wayland::{clipboard_is_secret, clipboard_text, probe_data_control};

#[cfg(target_os = "linux")]
mod wayland {
    use crate::dictation::wayland::clipboard::{Clipboard, Selection};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Le compositeur offrait data-control au lancement (`probe_data_control`).
    static DATA_CONTROL: AtomicBool = AtomicBool::new(false);

    /// Au lancement : data-control est-il là ? La connexion d'essai est
    /// refermée aussitôt. Bloquant (un aller-retour) : jamais sur le fil de
    /// l'interface.
    pub fn probe_data_control() -> bool {
        let found = match Clipboard::open() {
            Ok(_) => true,
            Err(why) => {
                eprintln!("dysflow: lire : pas de data-control ({why}) : la sélection se lit une fois le lecteur devant");
                false
            }
        };
        DATA_CONTROL.store(found, Ordering::SeqCst);
        found
    }

    /// Le texte de `selection`, par une connexion ouverte pour l'occasion
    /// (son aller-retour livre la sélection courante), puis fermée.
    fn read(selection: Selection) -> Option<String> {
        if !DATA_CONTROL.load(Ordering::SeqCst) {
            return None;
        }
        let clipboard = Clipboard::open().ok()?;
        if selection == Selection::Primary && !clipboard.has_primary() {
            return None;
        }
        clipboard.read_text(selection)
    }

    pub fn read_primary() -> Option<String> {
        read(Selection::Primary)
    }

    /// Le texte du presse-papiers par data-control ; `None` sans
    /// data-control, sans texte, ou blanc. Bloquant.
    pub fn clipboard_text() -> Option<String> {
        read(Selection::Clipboard).filter(|text| !text.trim().is_empty())
    }

    /// Le presse-papiers est-il marqué secret (`wayland_secret`) ? Par une
    /// connexion ouverte pour l'occasion, puis fermée ; faux sans
    /// data-control (X11, GNOME), où aucune marque ne se lit. Bloquant.
    pub fn clipboard_is_secret() -> bool {
        if !DATA_CONTROL.load(Ordering::SeqCst) {
            return false;
        }
        let Ok(clipboard) = Clipboard::open() else {
            return false;
        };
        super::wayland_secret(clipboard.secret_hint().as_deref())
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    use super::{x11_text, Converted, X11_LIMIT, X11_TARGETS, X11_WAIT};
    use rustix::event::{poll, PollFd, PollFlags, Timespec};
    use rustix::io::Errno;
    use std::time::Instant;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ConnectionExt as _, CreateWindowAux, SelectionNotifyEvent, Window, WindowClass,
    };
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;

    /// La propriété de notre fenêtre où le propriétaire écrit.
    const PROPERTY: &str = "DYSFLOW_SELECTION";

    /// La primaire, par une connexion ouverte pour l'appui et fermée en
    /// sortant (la fenêtre part avec elle). `None` : pas de serveur, pas de
    /// propriétaire, rien de lisible, ou pas de réponse en `X11_WAIT`.
    pub fn read_primary() -> Option<String> {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let window = conn.generate_id().ok()?;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .ok()?
        .check()
        .ok()?;
        let atom = |name: &str| -> Option<u32> {
            Some(
                conn.intern_atom(false, name.as_bytes())
                    .ok()?
                    .reply()
                    .ok()?
                    .atom,
            )
        };
        let property = atom(PROPERTY)?;
        let incr = atom("INCR")?;
        let end = Instant::now() + X11_WAIT;
        for name in X11_TARGETS {
            let target = atom(name)?;
            conn.convert_selection(
                window,
                AtomEnum::PRIMARY.into(),
                target,
                property,
                x11rb::CURRENT_TIME,
            )
            .ok()?;
            conn.flush().ok()?;
            let notify = wait_notify(&conn, window, end)?;
            if notify.property == x11rb::NONE {
                continue;
            }
            let length = u32::try_from(X11_LIMIT / 4).unwrap_or(u32::MAX);
            let reply = conn
                .get_property(true, window, property, AtomEnum::ANY, 0, length)
                .ok()?
                .reply()
                .ok()?;
            let converted = if reply.type_ == incr {
                Converted::Incr
            } else if reply.bytes_after > 0 {
                Converted::Partial
            } else {
                Converted::Bytes(reply.value)
            };
            return x11_text(name, converted);
        }
        None
    }

    /// Attend le `SelectionNotify` de `window` jusqu'à `end` ; `None` à
    /// l'échéance ou si la connexion tombe.
    fn wait_notify(
        conn: &RustConnection,
        window: Window,
        end: Instant,
    ) -> Option<SelectionNotifyEvent> {
        loop {
            while let Some(event) = conn.poll_for_event().ok()? {
                if let Event::SelectionNotify(notify) = event {
                    if notify.requestor == window {
                        return Some(notify);
                    }
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            let timeout = Timespec::try_from(left).ok()?;
            let mut fds = [PollFd::new(conn.stream(), PollFlags::IN)];
            match poll(&mut fds, Some(&timeout)) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(_) => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_primary_selection_reads_or_falls_through() {
        assert_eq!(
            primary_outcome(Some("Bonjour".into())),
            CaptureOutcome::Text("Bonjour".into())
        );
        assert_eq!(
            primary_outcome(Some(" \n".into())),
            CaptureOutcome::Unsupported
        );
        assert_eq!(primary_outcome(None), CaptureOutcome::Unsupported);
    }

    #[test]
    fn each_linux_session_gets_its_way_of_reading() {
        assert!(matches!(
            linux_capture(true, false),
            LinuxCapture::Direct(_)
        ));
        assert!(matches!(
            linux_capture(false, true),
            LinuxCapture::Direct(_)
        ));
        assert!(matches!(
            linux_capture(false, false),
            LinuxCapture::AfterFocus
        ));
    }

    #[test]
    fn a_password_manager_hint_is_a_secret() {
        assert!(wayland_secret(Some(b"secret")));
        assert!(wayland_secret(Some(b"secret\n")));
        assert!(!wayland_secret(Some(b"")));
        assert!(!wayland_secret(None));
    }

    #[test]
    fn x11_asks_utf8_first_then_latin1() {
        assert_eq!(X11_TARGETS, ["UTF8_STRING", "STRING"]);
        assert_eq!(X11_WAIT, std::time::Duration::from_millis(250));
    }

    #[test]
    fn an_x11_conversion_decodes_by_its_target() {
        let utf8 = "Bonjour à tous".as_bytes().to_vec();
        assert_eq!(
            x11_text("UTF8_STRING", Converted::Bytes(utf8)),
            Some("Bonjour à tous".into())
        );
        // STRING : du Latin-1.
        assert_eq!(
            x11_text("STRING", Converted::Bytes(b"caf\xe9".to_vec())),
            Some("café".into())
        );
    }

    #[test]
    fn an_incremental_or_cut_conversion_is_not_read() {
        assert_eq!(x11_text("UTF8_STRING", Converted::Incr), None);
        assert_eq!(x11_text("UTF8_STRING", Converted::Partial), None);
        assert_eq!(x11_text("UTF8_STRING", Converted::Refused), None);
    }

    #[test]
    fn the_x11_chain_reads_the_primary_off_the_interface_thread() {
        let LinuxCapture::Direct(chain) = linux_capture(true, false) else {
            panic!("X11 lit sans focus");
        };
        assert_eq!(chain.names(), vec!["primaire (X11)"]);
        let LinuxCapture::Direct(chain) = linux_capture(false, true) else {
            panic!("data-control lit sans focus");
        };
        assert_eq!(chain.names(), vec!["primaire (data-control)"]);
    }
}
