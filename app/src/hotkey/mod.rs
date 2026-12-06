//! Le raccourci global de la dictée : la combinaison de touches et ce qui
//! la prend auprès du système (`Grabber`). `FakeGrabber` est la doublure
//! publique des essais ; les vrais moyens (`windows`, `x11`) ne compilent
//! que sur leur système. Sous Wayland, le bureau garde le raccourci :
//! `portal` (le trait `ShortcutPortal`, sa doublure `FakePortal`, et le
//! vrai portail `Ashpd` sous Linux). `service` choisit le moyen, prend la
//! combinaison des réglages et bascule la dictée à chaque appui. `entry`
//! installe l'entrée d'application que le portail exige ; `hyprland` écrit
//! la liaison que Hyprland demande dans sa config.

pub mod action;
pub mod combo;
pub mod entry;
pub mod hyprland;
pub mod portal;
pub mod service;
#[cfg(windows)]
pub mod windows;
#[cfg(target_os = "linux")]
pub mod x11;

pub use action::Action;
pub use combo::{Hotkey, Key};

use std::sync::{Arc, Mutex, MutexGuard};

/// Ce qui prend une combinaison auprès du système.
pub trait Grabber: Send + Sync {
    /// Prend `combo` : chaque appui part sur `pressed`, tant que la boîte
    /// rendue vit. `pressed` vient d'`async_channel::unbounded` : un fil de
    /// prise ne bloque jamais sur l'envoi.
    fn grab(
        &self,
        combo: Hotkey,
        pressed: async_channel::Sender<Hotkey>,
    ) -> Result<Box<dyn Grab>, GrabError>;
}

/// Une prise vivante : la lâcher relâche la combinaison.
pub trait Grab: Send {}

/// Pourquoi une prise a échoué.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GrabError {
    /// Une autre app tient déjà la combinaison.
    Taken,
    /// Toute autre panne ; le texte vient du système.
    Failed(String),
}

impl GrabError {
    /// Le texte à montrer, qui dit quoi faire.
    pub fn message(&self) -> String {
        match self {
            GrabError::Taken => taken_text().to_string(),
            GrabError::Failed(reason) => dysflow::tr!(
                en = "The shortcut couldn't be set: {}",
                fr = "Le raccourci n'a pas pu être pris : {}",
                reason
            ),
        }
    }
}

/// Le texte d'une combinaison déjà prise par une autre app.
pub fn taken_text() -> &'static str {
    dysflow::tr!(
        "This shortcut is already used by another app: choose another one",
        "Ce raccourci est déjà pris par une autre app : choisissez-en un autre"
    )
}

/// `ERROR_HOTKEY_ALREADY_REGISTERED` de `WinError.h`.
const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

/// L'erreur d'un `RegisterHotKey` refusé, d'après `GetLastError`. Pure,
/// pour s'essayer sur tous les systèmes.
pub fn grab_error(code: u32) -> GrabError {
    if code == ERROR_HOTKEY_ALREADY_REGISTERED {
        GrabError::Taken
    } else {
        GrabError::Failed(std::io::Error::from_raw_os_error(code as i32).to_string())
    }
}

#[derive(Default)]
struct FakeState {
    taken: Vec<Hotkey>,
    next: u64,
    live: Vec<(u64, Hotkey, async_channel::Sender<Hotkey>)>,
}

/// La doublure des essais : aucune touche du système n'est prise. Ses
/// clones partagent le même état (l'un pour le service, l'autre pour
/// l'essai).
#[derive(Clone, Default)]
pub struct FakeGrabber {
    state: Arc<Mutex<FakeState>>,
}

fn lock(state: &Mutex<FakeState>) -> MutexGuard<'_, FakeState> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl FakeGrabber {
    pub fn new() -> Self {
        Self::default()
    }

    /// Les prochaines prises de `combo` rendent `Taken`.
    pub fn take(&self, combo: Hotkey) {
        lock(&self.state).taken.push(combo);
    }

    /// Un appui sur `combo` : il part sur le canal de sa prise vivante,
    /// sinon nulle part. Un récepteur parti est ignoré ; un canal plein
    /// (borné, contre le contrat de `Grabber`) fait paniquer l'essai.
    pub fn press(&self, combo: Hotkey) {
        let state = lock(&self.state);
        if let Some((_, _, tx)) = state.live.iter().find(|(_, c, _)| *c == combo) {
            if let Err(async_channel::TrySendError::Full(_)) = tx.try_send(combo) {
                drop(state);
                panic!("la doublure a perdu un appui : canal plein");
            }
        }
    }

    /// L'autre app rend `combo` : les prochaines prises réussissent.
    pub fn give_back(&self, combo: Hotkey) {
        lock(&self.state).taken.retain(|c| *c != combo);
    }

    /// Les combinaisons tenues, dans l'ordre des prises.
    pub fn active(&self) -> Vec<Hotkey> {
        lock(&self.state).live.iter().map(|(_, c, _)| *c).collect()
    }

    /// Le nombre de prises réussies depuis la création : une reprise en
    /// trop s'y voit.
    pub fn grabs(&self) -> u64 {
        lock(&self.state).next
    }
}

impl Grabber for FakeGrabber {
    fn grab(
        &self,
        combo: Hotkey,
        pressed: async_channel::Sender<Hotkey>,
    ) -> Result<Box<dyn Grab>, GrabError> {
        let mut state = lock(&self.state);
        if state.taken.contains(&combo) {
            return Err(GrabError::Taken);
        }
        let id = state.next;
        state.next += 1;
        state.live.push((id, combo, pressed));
        Ok(Box::new(FakeGrab {
            id,
            state: self.state.clone(),
        }))
    }
}

struct FakeGrab {
    id: u64,
    state: Arc<Mutex<FakeState>>,
}

impl Grab for FakeGrab {}

impl Drop for FakeGrab {
    fn drop(&mut self) {
        lock(&self.state).live.retain(|(id, _, _)| *id != self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctrl_alt_d() -> Hotkey {
        Hotkey::parse("Ctrl+Alt+D").unwrap()
    }

    #[test]
    fn a_taken_combo_is_refused() {
        let grabber = FakeGrabber::new();
        grabber.take(ctrl_alt_d());
        let (tx, _rx) = async_channel::unbounded();
        assert!(matches!(
            grabber.grab(ctrl_alt_d(), tx.clone()),
            Err(GrabError::Taken)
        ));
        assert!(grabber.active().is_empty());
        // Une autre combinaison, elle, se prend.
        let escape = grabber.grab(Hotkey::escape(), tx).unwrap();
        assert_eq!(grabber.active(), vec![Hotkey::escape()]);
        drop(escape);
    }

    #[test]
    fn a_press_reaches_only_the_live_grab() {
        let grabber = FakeGrabber::new();
        let (tx, rx) = async_channel::unbounded();
        let grab = grabber.grab(ctrl_alt_d(), tx).unwrap();
        assert_eq!(grabber.active(), vec![ctrl_alt_d()]);
        grabber.press(Hotkey::escape());
        assert!(rx.try_recv().is_err());
        grabber.press(ctrl_alt_d());
        assert_eq!(rx.try_recv().unwrap(), ctrl_alt_d());
        drop(grab);
        assert!(grabber.active().is_empty());
        grabber.press(ctrl_alt_d());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    #[should_panic(expected = "la doublure a perdu un appui : canal plein")]
    fn a_press_on_a_full_channel_panics() {
        let grabber = FakeGrabber::new();
        let (tx, _rx) = async_channel::bounded(1);
        let _grab = grabber.grab(ctrl_alt_d(), tx).unwrap();
        grabber.press(ctrl_alt_d());
        grabber.press(ctrl_alt_d());
    }

    #[test]
    fn a_press_after_the_listener_left_is_ignored() {
        let grabber = FakeGrabber::new();
        let (tx, rx) = async_channel::unbounded();
        let _grab = grabber.grab(ctrl_alt_d(), tx).unwrap();
        drop(rx);
        grabber.press(ctrl_alt_d());
    }

    #[test]
    fn windows_error_codes_become_grab_errors() {
        assert!(matches!(grab_error(1409), GrabError::Taken));
        assert!(matches!(grab_error(5), GrabError::Failed(_)));
        dysflow::i18n::with_ui_lang(dysflow::i18n::UiLang::Fr, || {
            assert_eq!(
                GrabError::Taken.message(),
                "Ce raccourci est déjà pris par une autre app : choisissez-en un autre"
            );
        });
        dysflow::i18n::with_ui_lang(dysflow::i18n::UiLang::En, || {
            assert_eq!(
                GrabError::Taken.message(),
                "This shortcut is already used by another app: choose another one"
            );
        });
    }
}
