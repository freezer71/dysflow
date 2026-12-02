//! La prise directe du raccourci sous X11 : `GrabKey` sur la fenêtre racine,
//! une connexion à soi par prise, et un fil `dysflow-raccourci` qui dort
//! dans `wait_for_event` jusqu'à un appui ou à sa fin (un `ClientMessage`
//! que le `Drop` envoie à une petite fenêtre jamais affichée). Aucun réveil
//! à vide.

use super::combo::{is_auto_repeat, keycode_for, lock_variants, matches};
use super::{Grab, GrabError, Grabber, Hotkey};
use std::sync::Arc;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, GrabMode, Keycode, ModMask,
    Window, WindowClass,
};
use x11rb::protocol::{ErrorKind, Event};
use x11rb::rust_connection::RustConnection;

/// Les prises de X11, chacune sur sa connexion et son fil.
#[derive(Clone, Copy)]
pub struct SystemGrabber {
    _private: (),
}

impl SystemGrabber {
    /// `None` sans `DISPLAY` ou sans serveur X joignable (Wayland seul) :
    /// la connexion d'essai est refermée aussitôt.
    pub fn connect() -> Option<SystemGrabber> {
        std::env::var_os("DISPLAY")?;
        RustConnection::connect(None).ok()?;
        Some(SystemGrabber { _private: () })
    }
}

fn failed(e: impl std::fmt::Display) -> GrabError {
    GrabError::Failed(e.to_string())
}

/// Ce que la prise tient sur le serveur.
struct Held {
    conn: Arc<RustConnection>,
    root: Window,
    /// La fenêtre du réveil, jamais affichée.
    wake: Window,
    keycode: Keycode,
    mask: u16,
}

impl Held {
    /// Relâche les variantes `masks` (sans attendre de réponse).
    fn ungrab(&self, masks: &[u16]) {
        for &m in masks {
            let _ = self
                .conn
                .ungrab_key(self.keycode, self.root, ModMask::from(m));
        }
        let _ = self.conn.flush();
    }
}

impl Grabber for SystemGrabber {
    fn grab(
        &self,
        combo: Hotkey,
        pressed: async_channel::Sender<Hotkey>,
    ) -> Result<Box<dyn Grab>, GrabError> {
        let (conn, screen) = RustConnection::connect(None).map_err(failed)?;
        let conn = Arc::new(conn);
        let setup = conn.setup();
        let root = setup
            .roots
            .get(screen)
            .ok_or_else(|| failed("no X11 screen"))?
            .root;
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let (mask, keysym) = combo.x11();
        // Le protocole garantit 8 <= min <= max <= 255 : le compte tient
        // dans un `u8`.
        let mapping = conn
            .get_keyboard_mapping(min, max - min + 1)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        // Le keycode est figé ici, à la prise : `MappingNotify` n'est pas
        // suivi, et un changement de disposition garde l'ancienne touche
        // physique jusqu'à la prise suivante (nouveau raccourci, reprise
        // après l'enregistreur, relance de l'app).
        let keycode = keycode_for(min, mapping.keysyms_per_keycode, &mapping.keysyms, keysym)
            .ok_or_else(|| failed(format!("no key for keysym {keysym:#x}")))?;
        let wake = conn.generate_id().map_err(failed)?;
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            wake,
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
        .map_err(failed)?
        .check()
        .map_err(failed)?;
        let held = Held {
            conn,
            root,
            wake,
            keycode,
            mask,
        };
        let variants = lock_variants(mask);
        for (i, &m) in variants.iter().enumerate() {
            let checked = held
                .conn
                .grab_key(
                    false,
                    root,
                    ModMask::from(m),
                    keycode,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .map_err(ReplyError::from)
                .and_then(|cookie| cookie.check());
            if let Err(e) = checked {
                held.ungrab(&variants[..i]);
                return Err(match e {
                    ReplyError::X11Error(x) if x.error_kind == ErrorKind::Access => {
                        GrabError::Taken
                    }
                    e => failed(e),
                });
            }
        }
        let grab = SystemGrab {
            conn: held.conn.clone(),
            wake: held.wake,
        };
        // Si le fil ne naît pas, `held` et `grab` tombent ici (le message de
        // `grab` ne réveille personne) : la connexion se ferme, et le
        // serveur relâche alors les quatre variantes et détruit la fenêtre
        // de lui-même.
        std::thread::Builder::new()
            .name("dysflow-raccourci".into())
            .spawn(move || hold(held, combo, pressed))
            .map_err(failed)?;
        Ok(Box::new(grab))
    }
}

/// La vie du fil : les appuis jusqu'au `ClientMessage` du `Drop`.
fn hold(held: Held, combo: Hotkey, pressed: async_channel::Sender<Hotkey>) {
    let mut last_release = None;
    loop {
        match held.conn.wait_for_event() {
            Ok(Event::KeyPress(e)) => {
                if e.detail == held.keycode
                    && matches(u16::from(e.state), held.mask)
                    && !is_auto_repeat(last_release, e.detail, e.time)
                {
                    // Canal non borné : l'envoi ne bloque pas. Un récepteur
                    // parti est ignoré : seul le `Drop` finit le fil.
                    let _ = pressed.send_blocking(combo);
                }
            }
            Ok(Event::KeyRelease(e)) => last_release = Some((e.detail, e.time)),
            Ok(Event::ClientMessage(e)) if e.window == held.wake => break,
            Ok(_) => {}
            // La connexion est tombée (serveur X parti) : la prise est
            // morte avec lui, plus rien n'arrivera ; le fil finit.
            Err(_) => return,
        }
    }
    held.ungrab(&lock_variants(held.mask));
    let _ = held.conn.destroy_window(held.wake);
    let _ = held.conn.flush();
}

/// Une prise vivante : son `Drop` réveille le fil, sans l'attendre.
struct SystemGrab {
    conn: Arc<RustConnection>,
    wake: Window,
}

impl Grab for SystemGrab {}

impl Drop for SystemGrab {
    fn drop(&mut self) {
        // Sans masque d'événements, le serveur remet le message au client
        // qui a créé la fenêtre : notre connexion, donc le fil de la prise.
        // Si la connexion est tombée, le fil a déjà fini : rien à faire.
        let event = ClientMessageEvent::new(32, self.wake, 0u32, [0u32; 5]);
        let _ = self
            .conn
            .send_event(false, self.wake, EventMask::NO_EVENT, event);
        let _ = self.conn.flush();
    }
}
