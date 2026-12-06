//! Les sources de « Lire la sélection » sous Linux.
//!
//! - X11 : la sélection primaire, lue par GPUI (`cx.read_from_primary()`)
//!   sur le fil de l'interface, avant la chaîne (`AppShell::set_primary_first`).
//! - Wayland avec data-control (Hyprland, Sway, KDE) : la primaire par la
//!   connexion de `dictation::wayland`, sans focus (`DataControlPrimary`) ;
//!   le presse-papiers ensuite par le même protocole (`clipboard_text`).
//! - Wayland sans data-control (GNOME) : rien ne se lit sans focus. Le
//!   lecteur s'affiche d'abord, puis lit la primaire une fois devant
//!   (`AppShell::set_after_focus`).
//!
//! Les décisions (`primary_outcome`, `linux_capture`) s'essaient sur tous
//! les systèmes ; la connexion est sous `cfg(target_os = "linux")`.

use std::sync::Arc;

use crate::capture::{CaptureChain, CaptureOutcome, TextSource};

/// La réponse d'une lecture de la primaire : texte non blanc → `Text` ;
/// vide ou illisible → `Unsupported` (la suite : le presse-papiers).
pub fn primary_outcome(text: Option<String>) -> CaptureOutcome {
    match text {
        Some(text) if !text.trim().is_empty() => CaptureOutcome::Text(text),
        _ => CaptureOutcome::Unsupported,
    }
}

/// Comment cette session lit la sélection.
pub enum LinuxCapture {
    /// Sans attendre le focus, par cette chaîne (vide sous X11 : la primaire
    /// y est lue par GPUI, avant elle).
    Direct(CaptureChain),
    /// Une fois le lecteur devant (GNOME).
    AfterFocus,
}

/// `x11` : la session est X11 (`hotkey::service::x11_session`) ;
/// `data_control` : le compositeur Wayland offre data-control.
pub fn linux_capture(x11: bool, data_control: bool) -> LinuxCapture {
    if x11 {
        LinuxCapture::Direct(CaptureChain::new(vec![]))
    } else if data_control {
        LinuxCapture::Direct(CaptureChain::new(vec![Arc::new(DataControlPrimary)]))
    } else {
        LinuxCapture::AfterFocus
    }
}

/// La primaire par data-control, sans focus. Sans data-control, ou sans
/// primaire (`zwlr-data-control` version 1) : `Unsupported`.
pub struct DataControlPrimary;

impl TextSource for DataControlPrimary {
    fn name(&self) -> &'static str {
        "primaire (data-control)"
    }

    fn outcome(&self) -> CaptureOutcome {
        #[cfg(target_os = "linux")]
        {
            use crate::dictation::wayland::clipboard::Selection;
            match system::data_control() {
                Some(link) if link.has_primary() => {
                    primary_outcome(link.read_text(Selection::Primary))
                }
                _ => CaptureOutcome::Unsupported,
            }
        }
        #[cfg(not(target_os = "linux"))]
        CaptureOutcome::Unsupported
    }
}

#[cfg(target_os = "linux")]
pub use system::{clipboard_text, data_control};

#[cfg(target_os = "linux")]
mod system {
    use crate::dictation::wayland::clipboard::{Clipboard, Selection};
    use std::sync::{Arc, Mutex, PoisonError};

    /// La connexion data-control de la capture (la saisie a la sienne).
    enum Link {
        /// Pas encore essayée.
        Unknown,
        /// Pas de data-control ici : jamais réessayée.
        Absent,
        Present(Arc<Clipboard>),
    }

    static LINK: Mutex<Link> = Mutex::new(Link::Unknown);

    /// La connexion, ouverte au premier appel et rouverte si elle est
    /// tombée ; `None` sans data-control. Bloquant (un aller-retour avec le
    /// compositeur au premier appel) : jamais sur le fil de l'interface.
    pub fn data_control() -> Option<Arc<Clipboard>> {
        let mut link = LINK.lock().unwrap_or_else(PoisonError::into_inner);
        match &*link {
            Link::Absent => return None,
            Link::Present(clipboard) if clipboard.alive() => return Some(Arc::clone(clipboard)),
            _ => {}
        }
        let connected = Clipboard::connect().map(Arc::new);
        *link = match &connected {
            Some(clipboard) => Link::Present(Arc::clone(clipboard)),
            None => Link::Absent,
        };
        connected
    }

    /// Le texte du presse-papiers par data-control ; `None` sans
    /// data-control, sans texte, ou blanc. Bloquant.
    pub fn clipboard_text() -> Option<String> {
        data_control()?
            .read_text(Selection::Clipboard)
            .filter(|text| !text.trim().is_empty())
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
}
