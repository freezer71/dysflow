//! Le menu de la zone de notification : le modèle pur, sans hôte système.
//! Les hôtes (StatusNotifierItem sous Linux, `Shell_NotifyIcon` sous Windows)
//! s'y branchent et n'ont qu'à le dessiner et à renvoyer l'id de la ligne
//! choisie.

pub mod dbusmenu;
pub mod icon;
#[cfg(target_os = "linux")]
mod sni;
#[cfg(windows)]
mod windows;

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

/// Ce qu'une ligne du menu demande à l'app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowReader,
    Dictate,
    CopyLastDictation,
    Settings,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayItem {
    Action {
        action: TrayAction,
        label: &'static str,
        enabled: bool,
    },
    Separator,
}

/// Le menu, dans l'ordre de celui du Mac. Les textes suivent la langue de
/// l'interface au moment de l'appel.
pub fn menu(can_dictate: bool, has_last_dictation: bool) -> Vec<TrayItem> {
    let action = |action, label, enabled| TrayItem::Action {
        action,
        label,
        enabled,
    };
    vec![
        action(
            TrayAction::ShowReader,
            dysflow::tr!("Show Reader", "Afficher le lecteur"),
            true,
        ),
        action(
            TrayAction::Dictate,
            dysflow::tr!("Dictate", "Dicter"),
            can_dictate,
        ),
        action(
            TrayAction::CopyLastDictation,
            dysflow::tr!("Copy Last Dictation", "Copier la dernière dictée"),
            has_last_dictation,
        ),
        TrayItem::Separator,
        action(
            TrayAction::Settings,
            dysflow::tr!("Settings…", "Réglages…"),
            true,
        ),
        action(
            TrayAction::Quit,
            dysflow::tr!("Quit Dysflow", "Quitter Dysflow"),
            true,
        ),
    ]
}

/// L'id d'une ligne : son rang à partir de 1 (0 est la racine de dbusmenu et
/// ne désigne aucune ligne).
pub fn item_id(index: usize) -> i32 {
    index as i32 + 1
}

/// L'action d'un id : `None` pour un séparateur, une ligne grisée ou un id
/// inconnu, de sorte qu'un clic tardif sur une ligne devenue grisée ne fait
/// rien.
pub fn action_for(items: &[TrayItem], id: i32) -> Option<TrayAction> {
    let index = usize::try_from(id.checked_sub(1)?).ok()?;
    match items.get(index)? {
        TrayItem::Action {
            action,
            enabled: true,
            ..
        } => Some(*action),
        _ => None,
    }
}

/// Un texte de menu Windows : `&` y marque un raccourci, `&&` est un `&`.
pub fn windows_label(text: &str) -> String {
    text.replace('&', "&&")
}

/// Le point que porte le `wParam` du rappel de l'icône Windows en version 4
/// (`GET_X_LPARAM`, `GET_Y_LPARAM`) : x dans le mot bas, y dans le mot haut,
/// signés (un écran à gauche ou au-dessus du principal est en négatif).
pub fn windows_anchor(wparam: usize) -> (i32, i32) {
    let x = (wparam & 0xFFFF) as u16 as i16;
    let y = ((wparam >> 16) & 0xFFFF) as u16 as i16;
    (i32::from(x), i32::from(y))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    /// L'hôte démarre, l'icône n'est pas encore là.
    Starting,
    /// L'icône est affichée.
    Shown,
    /// L'icône a disparu (hôte absent ou redémarré).
    Gone,
    /// Aucun hôte sur ce système.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    Action(TrayAction),
    Status(TrayStatus),
}

/// Appelé depuis les fils des hôtes.
pub type TrayEvents = Arc<dyn Fn(TrayEvent) + Send + Sync>;

pub trait TrayHandle {
    fn set_menu(&self, items: Vec<TrayItem>);
    /// Demande au fil de l'hôte de retirer l'icône ; `Removed` permet
    /// d'attendre qu'elle soit partie (avant de quitter, sans quoi Windows
    /// garde une icône fantôme jusqu'au survol). À n'appeler qu'une fois :
    /// un second appel rend `Removed(None)`, qui n'attend rien.
    fn remove(&self) -> Removed;
}

/// L'accusé de `TrayHandle::remove` : le fil de l'hôte lâche l'émetteur une
/// fois l'icône retirée (après `NIM_DELETE` sous Windows, après la fermeture
/// de la connexion D-Bus sous Linux). `None` : rien à attendre.
pub struct Removed(Option<Receiver<()>>);

impl Removed {
    /// Rien à attendre : une icône sans fil d'hôte (les essais), ou déjà
    /// retirée.
    pub fn none() -> Self {
        Removed(None)
    }

    /// Vrai si l'icône est partie, ou s'il n'y a rien à attendre ; faux si
    /// `limit` passe avant.
    pub fn wait(self, limit: Duration) -> bool {
        match self.0 {
            None => true,
            Some(gone) => !matches!(gone.recv_timeout(limit), Err(RecvTimeoutError::Timeout)),
        }
    }
}

/// Démarre l'icône. Sous Linux, un StatusNotifierItem sur le bus de session :
/// `Starting`, puis l'état de l'hôte arrive par `events`.
#[cfg(target_os = "linux")]
pub fn start(
    items: Vec<TrayItem>,
    events: TrayEvents,
) -> (Option<Box<dyn TrayHandle>>, TrayStatus) {
    sni::start(items, events)
}

/// Démarre l'icône. Sous Windows, `Shell_NotifyIconW` sur le fil
/// `dysflow-tray`, qui a sa propre fenêtre cachée : `Starting`, puis
/// l'état de l'icône arrive par `events`.
#[cfg(windows)]
pub fn start(
    items: Vec<TrayItem>,
    events: TrayEvents,
) -> (Option<Box<dyn TrayHandle>>, TrayStatus) {
    windows::start(items, events)
}

/// Démarre l'icône. Aucun hôte n'est branché ici : `Unsupported`.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn start(
    _items: Vec<TrayItem>,
    _events: TrayEvents,
) -> (Option<Box<dyn TrayHandle>>, TrayStatus) {
    (None, TrayStatus::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dysflow::i18n::{with_ui_lang, UiLang};

    fn labels(items: &[TrayItem]) -> Vec<(&'static str, bool)> {
        items
            .iter()
            .map(|i| match i {
                TrayItem::Action { label, enabled, .. } => (*label, *enabled),
                TrayItem::Separator => ("—", false),
            })
            .collect()
    }

    #[test]
    fn the_menu_has_the_mac_texts_and_greys_dictation() {
        let fr = with_ui_lang(UiLang::Fr, || labels(&menu(false, false)));
        assert_eq!(
            fr,
            [
                ("Afficher le lecteur", true),
                ("Dicter", false),
                ("Copier la dernière dictée", false),
                ("—", false),
                ("Réglages…", true),
                ("Quitter Dysflow", true)
            ]
        );
        let en = with_ui_lang(UiLang::En, || labels(&menu(true, true)));
        assert_eq!(
            en,
            [
                ("Show Reader", true),
                ("Dictate", true),
                ("Copy Last Dictation", true),
                ("—", false),
                ("Settings…", true),
                ("Quit Dysflow", true)
            ]
        );
    }

    #[test]
    fn ids_lead_to_enabled_actions_only() {
        let items = menu(false, false);
        assert_eq!(action_for(&items, item_id(0)), Some(TrayAction::ShowReader));
        assert_eq!(action_for(&items, item_id(1)), None, "Dicter est grisé");
        assert_eq!(action_for(&items, item_id(3)), None, "séparateur");
        assert_eq!(action_for(&items, item_id(5)), Some(TrayAction::Quit));
        assert_eq!(action_for(&items, 99), None);
        assert_eq!(action_for(&items, 0), None, "la racine");
        assert_eq!(action_for(&items, -3), None);
        assert_eq!(windows_label("Copier & coller"), "Copier && coller");
    }

    #[test]
    fn the_windows_anchor_is_signed_in_each_word() {
        assert_eq!(windows_anchor(0), (0, 0));
        assert_eq!(windows_anchor(0x0258_0320), (800, 600));
        // x = -10, y = -1 : un écran à gauche et au-dessus du principal.
        assert_eq!(windows_anchor(0xFFFF_FFF6), (-10, -1));
        // Le haut d'un `WPARAM` de 64 bits ne compte pas.
        assert_eq!(windows_anchor(0x1234_0000_0001_0002), (2, 1));
    }

    #[test]
    fn removed_waits_for_the_host_to_let_go() {
        assert!(Removed::none().wait(Duration::ZERO), "rien à attendre");

        let (gone, waited) = std::sync::mpsc::channel::<()>();
        drop(gone);
        assert!(Removed(Some(waited)).wait(Duration::ZERO), "émetteur lâché");

        let (kept, waited) = std::sync::mpsc::channel::<()>();
        let start = std::time::Instant::now();
        assert!(
            !Removed(Some(waited)).wait(Duration::from_millis(20)),
            "émetteur gardé : l'échéance passe"
        );
        assert!(start.elapsed() >= Duration::from_millis(20));
        drop(kept);

        // Lâché pendant l'attente : l'attente finit avant l'échéance.
        let (late, waited) = std::sync::mpsc::channel::<()>();
        let host = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            drop(late);
        });
        assert!(Removed(Some(waited)).wait(Duration::from_secs(5)));
        host.join().unwrap();
    }

    // Sous Linux, `start` se connecte au bus de session ; sous Windows, il
    // ajoute une icône à l'Explorateur : aucun test ne le fait.
    #[cfg(not(any(target_os = "linux", windows)))]
    #[test]
    fn nothing_is_hosted_yet() {
        let (handle, status) = start(menu(true, true), Arc::new(|_| {}));
        assert!(handle.is_none());
        assert_eq!(status, TrayStatus::Unsupported);
    }
}
