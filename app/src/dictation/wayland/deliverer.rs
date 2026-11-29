//! Le vrai moyen de saisie sous Wayland (Hyprland, Sway, wlroots) : le
//! presse-papiers par data-control (`clipboard`) et le clavier virtuel
//! (`keyboard`), sur la même connexion et le même fil `dysflow-saisie`.
//!
//! Le collage, comme `TextInserter.swift` du Mac : garder l'ancien contenu,
//! écrire le texte (transitoire), envoyer Ctrl+V (Ctrl+Maj+V pour un terminal
//! sous Hyprland), puis remettre l'ancien contenu `RESTORE_DELAY` plus tard,
//! s'il n'a pas changé entre-temps. La remise vit sur le fil `dysflow-saisie`
//! (`Clipboard::restore_after`) : elle se fait même si le contrôleur a lâché
//! la future du collage (`DELIVERY_LIMIT`).
//!
//! La séquence (`paste_with`, `copy_with`) passe par deux petits traits, pour
//! s'essayer partout avec des doublures ; le reste est sous
//! `cfg(target_os = "linux")`.

// Hors de Linux, la séquence ne sert qu'aux essais.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::PathBuf;
use std::time::Duration;

use super::rules::{chord_for, steps, KeyStep, Restore, Target, RESTORE_DELAY};
use crate::dictation::deliver::Delivery;

/// Le presse-papiers, vu par la séquence.
trait Board {
    /// Ce qui dit si notre texte est toujours la sélection.
    type Owned;
    /// L'ancien contenu (bloquant).
    fn save(&self) -> Restore;
    /// Écrit le texte (bloquant).
    fn set_text(&self, text: &str, transient: bool) -> Result<Self::Owned, String>;
    /// Remet `restore` après `after`, sur le fil, si `owned` est toujours la
    /// sélection à ce moment ; rend aussitôt.
    fn restore_after(&self, after: Duration, restore: Restore, owned: Self::Owned);
}

/// Le clavier virtuel, vu par la séquence.
trait Keys {
    /// Envoie tous les pas, jusqu'au bout (aucune touche coincée).
    fn send(&self, steps: &[KeyStep]) -> Result<(), String>;
}

/// Ce qu'a donné un collage : la réponse au contrôleur, si le presse-papiers
/// a failli (la connexion sera refaite) et si les touches ont failli (le
/// clavier virtuel sera redemandé, le presse-papiers gardé).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pasting {
    delivery: Delivery,
    failed: bool,
    keys_failed: bool,
}

impl Pasting {
    fn done(delivery: Delivery) -> Pasting {
        Pasting {
            delivery,
            failed: false,
            keys_failed: false,
        }
    }

    /// Une copie ordinaire : `Copied`, sinon `Unreachable` et le
    /// presse-papiers a failli (sauf future lâchée).
    fn copied(copied: bool, abandoned: &dyn Fn() -> bool) -> Pasting {
        Pasting {
            delivery: if copied {
                Delivery::Copied
            } else {
                Delivery::Unreachable
            },
            failed: !copied && !abandoned(),
            keys_failed: false,
        }
    }
}

/// Le collage : `window`, la fenêtre active, n'est demandée qu'avec un
/// clavier virtuel (avant tout, pour qu'un espace de travail vide n'ait
/// qu'une copie ordinaire). `abandoned` dit que le contrôleur a lâché la
/// future (`DELIVERY_LIMIT`, la pilule montre déjà « Copier ») : rien ne
/// s'écrit et aucune touche ne part, pour ne pas coller plus tard dans
/// n'importe quelle fenêtre.
fn paste_with<B: Board, K: Keys>(
    board: &B,
    keys: Option<&K>,
    window: impl FnOnce() -> Target,
    text: &str,
    abandoned: &dyn Fn() -> bool,
) -> Pasting {
    if abandoned() {
        return Pasting::done(Delivery::Unreachable);
    }
    let Some(keys) = keys else {
        // Aucun collage possible : une copie ordinaire, qui reste pour
        // Ctrl+V (le message le dit) ; l'ancien contenu n'est pas gardé.
        return Pasting::copied(copy_with(board, text, abandoned), abandoned);
    };
    let class = match window() {
        // Aucune fenêtre ne recevrait Ctrl+V : le texte reste copié.
        Target::NoWindow => return Pasting::copied(copy_with(board, text, abandoned), abandoned),
        Target::App(class) => class,
        Target::Unknown => None,
    };
    let chord = chord_for(class.as_deref());
    let saved = board.save();
    let owned = match board.set_text(text, true) {
        Ok(owned) => owned,
        Err(why) => {
            eprintln!("dysflow: le texte dicté n'a pas pu s'écrire au presse-papiers ({why})");
            return Pasting {
                delivery: Delivery::Unreachable,
                failed: true,
                keys_failed: false,
            };
        }
    };
    if abandoned() {
        // Lâché pendant l'écriture : aucune touche, l'ancien contenu revient
        // tout de suite.
        board.restore_after(Duration::ZERO, saved, owned);
        return Pasting::done(Delivery::Unreachable);
    }
    match keys.send(&steps(chord)) {
        Ok(()) => {
            board.restore_after(RESTORE_DELAY, saved, owned);
            Pasting::done(Delivery::Pasted)
        }
        Err(why) => {
            // Les touches ont pu partir ou non : rien n'est remis, le texte
            // reste copié s'il le peut. Sur une connexion morte, nos sources
            // meurent avec elle : le compositeur vide la sélection, l'ancien
            // contenu de l'utilisateur est perdu et la copie échoue aussi —
            // seule la pilule garde le texte, avec « Copier ».
            eprintln!("dysflow: le raccourci de collage n'a pas pu partir ({why})");
            Pasting {
                keys_failed: true,
                ..Pasting::copied(copy_with(board, text, abandoned), abandoned)
            }
        }
    }
}

/// Une copie ordinaire, qui reste ; rien si la future est lâchée.
fn copy_with<B: Board>(board: &B, text: &str, abandoned: &dyn Fn() -> bool) -> bool {
    if abandoned() {
        return false;
    }
    match board.set_text(text, false) {
        Ok(_) => true,
        Err(why) => {
            eprintln!("dysflow: le texte n'a pas pu se copier ({why})");
            false
        }
    }
}

/// Le socket des requêtes de Hyprland :
/// `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`.
/// `None` hors de Hyprland.
fn hyprland_socket(runtime_dir: Option<&str>, signature: Option<&str>) -> Option<PathBuf> {
    let runtime_dir = runtime_dir.filter(|d| !d.is_empty())?;
    let signature = signature.filter(|s| !s.is_empty() && !s.contains(['/', '\0']))?;
    if signature == "." || signature == ".." {
        return None;
    }
    Some(
        PathBuf::from(runtime_dir)
            .join("hypr")
            .join(signature)
            .join(".socket.sock"),
    )
}

#[cfg(target_os = "linux")]
pub use self::linux::WaylandDeliverer;

#[cfg(target_os = "linux")]
mod linux {
    use super::super::clipboard::{Clipboard, Owned};
    use super::super::keyboard::{Missing, VirtualKeyboard};
    use super::super::rules::active_window;
    use super::*;
    use crate::dictation::deliver::Deliverer;
    use crate::hotkey::portal::BoxFuture;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};

    /// Le temps laissé à Hyprland pour dire la fenêtre active ; au-delà, Ctrl+V.
    const HYPRLAND_LIMIT: Duration = Duration::from_millis(100);
    /// La taille maximale de la réponse de `j/activewindow`.
    const HYPRLAND_REPLY_LIMIT: u64 = 1024 * 1024;

    /// La ligne sur stderr du clavier virtuel absent, une fois par lancement.
    static KEYBOARD_WARNED: AtomicBool = AtomicBool::new(false);

    impl Board for Clipboard {
        type Owned = Owned;

        fn save(&self) -> Restore {
            Clipboard::save(self)
        }

        fn set_text(&self, text: &str, transient: bool) -> Result<Owned, String> {
            Clipboard::set_text(self, text, transient)
        }

        fn restore_after(&self, after: Duration, restore: Restore, owned: Owned) {
            Clipboard::restore_after(self, after, restore, owned)
        }
    }

    impl Keys for VirtualKeyboard {
        fn send(&self, steps: &[KeyStep]) -> Result<(), String> {
            VirtualKeyboard::send(self, steps)
        }
    }

    /// La connexion de la saisie : le presse-papiers, et le clavier virtuel
    /// s'il y en a un (lâché avant le presse-papiers, qui finit le fil).
    struct Link {
        keyboard: Option<VirtualKeyboard>,
        clipboard: Clipboard,
        /// Redemander le clavier virtuel au prochain collage (après un échec
        /// passager) ; faux une fois créé, absent du compositeur ou refusé.
        ask_keyboard: bool,
    }

    #[derive(Default)]
    struct Inner {
        link: Option<Link>,
        /// Le compositeur a refusé le clavier virtuel (`unauthorized`,
        /// connexion fermée) : on ne le redemande plus, pour ne pas perdre
        /// chaque nouvelle connexion.
        keyboard_refused: bool,
    }

    impl Inner {
        /// La connexion gardée, refaite si elle est morte, avec son clavier
        /// virtuel si `keyboard` (redemandé après un échec passager) ;
        /// `None` sans presse-papiers Wayland.
        fn link(&mut self, keyboard: bool) -> Option<&Link> {
            if self.link.as_ref().is_some_and(|l| !l.clipboard.alive()) {
                self.link = None;
            }
            if self.link.is_none() {
                self.link = Clipboard::connect().map(|clipboard| Link {
                    keyboard: None,
                    clipboard,
                    ask_keyboard: !self.keyboard_refused,
                });
            }
            if keyboard && self.link.as_ref().is_some_and(|l| l.ask_keyboard) {
                self.add_keyboard();
            }
            self.link.as_ref()
        }

        fn add_keyboard(&mut self) {
            let Some(link) = self.link.as_mut() else {
                return;
            };
            match VirtualKeyboard::create(&link.clipboard) {
                Ok(keyboard) => {
                    link.keyboard = Some(keyboard);
                    link.ask_keyboard = false;
                }
                Err(why @ Missing::NotOffered) => {
                    warn_keyboard(&why);
                    link.ask_keyboard = false;
                }
                // Passager : redemandé au prochain collage.
                Err(why @ Missing::Failed(_)) => warn_keyboard(&why),
                Err(why @ Missing::TimedOut(_)) => {
                    // Le compositeur ne répond pas : la connexion est refaite
                    // au prochain appel.
                    warn_keyboard(&why);
                    self.link = None;
                }
                Err(why @ Missing::Refused(_)) => {
                    // L'erreur de protocole a fermé la connexion : une neuve,
                    // sans clavier virtuel, pour de bon.
                    warn_keyboard(&why);
                    self.keyboard_refused = true;
                    self.link = None;
                    self.link = Clipboard::connect().map(|clipboard| Link {
                        keyboard: None,
                        clipboard,
                        ask_keyboard: false,
                    });
                }
            }
        }
    }

    fn warn_keyboard(why: &Missing) {
        if !KEYBOARD_WARNED.swap(true, Ordering::SeqCst) {
            eprintln!(
                "dysflow: pas de clavier virtuel Wayland ({why}) : la dictée sera copiée, pas collée"
            );
        }
    }

    /// Mis à vrai quand la future du contrôleur est lâchée (ou finie).
    struct Abandon(Arc<AtomicBool>);

    impl Drop for Abandon {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// Le moyen de saisie sous Wayland. La connexion se fait à la première
    /// dictée, sur un fil à elle (`dysflow-collage`), puis se garde ; un
    /// collage à la fois.
    #[derive(Default)]
    pub struct WaylandDeliverer {
        inner: Arc<Mutex<Inner>>,
    }

    impl WaylandDeliverer {
        pub fn new() -> WaylandDeliverer {
            WaylandDeliverer::default()
        }

        /// Fait `work` sur un fil à part (les appels au presse-papiers sont
        /// bloquants) ; la future rend son résultat, ou `fallback` si le fil
        /// n'a pas pu partir. Lâcher la future (`DELIVERY_LIMIT`) le dit au
        /// travail (`abandoned`) : s'il attendait encore le verrou ou le
        /// compositeur, il ne fait rien ; la remise d'un collage déjà fait
        /// reste confiée au fil `dysflow-saisie`.
        fn on_thread<R: Send + 'static>(
            &self,
            fallback: R,
            work: impl FnOnce(&mut Inner, &dyn Fn() -> bool) -> R + Send + 'static,
        ) -> BoxFuture<R> {
            let inner = self.inner.clone();
            let dropped = Arc::new(AtomicBool::new(false));
            let abandon = Abandon(dropped.clone());
            let (reply, answer) = async_channel::bounded(1);
            let spawned = std::thread::Builder::new()
                .name("dysflow-collage".into())
                .spawn(move || {
                    let mut inner = inner.lock().unwrap_or_else(|p| p.into_inner());
                    let abandoned = || dropped.load(Ordering::SeqCst);
                    if abandoned() {
                        return;
                    }
                    let _ = reply.send_blocking(work(&mut inner, &abandoned));
                })
                .is_ok();
            Box::pin(async move {
                let _abandon = abandon;
                if !spawned {
                    return fallback;
                }
                answer.recv().await.unwrap_or(fallback)
            })
        }
    }

    impl Deliverer for WaylandDeliverer {
        fn paste(&self, text: String) -> BoxFuture<Delivery> {
            self.on_thread(Delivery::Unreachable, move |inner, abandoned| {
                let Some(link) = inner.link(true) else {
                    return Delivery::Unreachable;
                };
                let pasting = paste_with(
                    &link.clipboard,
                    link.keyboard.as_ref(),
                    hyprland_window,
                    &text,
                    abandoned,
                );
                if pasting.failed {
                    // Le presse-papiers a failli : connexion neuve au
                    // prochain appel.
                    inner.link = None;
                } else if pasting.keys_failed {
                    // Seules les touches ont failli et le texte est copié :
                    // garder le presse-papiers (une connexion lâchée viderait
                    // la sélection), redemander le clavier au collage suivant.
                    if let Some(link) = inner.link.as_mut() {
                        link.keyboard = None;
                        link.ask_keyboard = !inner.keyboard_refused;
                    }
                }
                pasting.delivery
            })
        }

        fn copy(&self, text: String) -> BoxFuture<bool> {
            self.on_thread(false, move |inner, abandoned| {
                let Some(link) = inner.link(false) else {
                    return false;
                };
                let copied = copy_with(&link.clipboard, &text, abandoned);
                if !copied && !abandoned() {
                    inner.link = None;
                }
                copied
            })
        }
    }

    /// La fenêtre active sous Hyprland (`j/activewindow`), en
    /// `HYPRLAND_LIMIT` au plus ; `Unknown` hors de Hyprland ou au moindre
    /// échec.
    fn hyprland_window() -> Target {
        hyprland_reply().map_or(Target::Unknown, |json| active_window(&json))
    }

    /// La réponse brute de `j/activewindow`.
    fn hyprland_reply() -> Option<String> {
        let path = hyprland_socket(
            std::env::var("XDG_RUNTIME_DIR").ok().as_deref(),
            std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
        )?;
        // `connect` d'un socket local peut bloquer (file d'attente pleine) :
        // la requête a son fil, qu'on n'attend que `HYPRLAND_LIMIT`.
        let (reply, answer) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("dysflow-hyprland".into())
            .spawn(move || {
                let _ = reply.send(ask_hyprland(&path));
            })
            .ok()?;
        answer.recv_timeout(HYPRLAND_LIMIT).ok().flatten()
    }

    fn ask_hyprland(path: &std::path::Path) -> Option<String> {
        let mut stream = UnixStream::connect(path).ok()?;
        stream.set_read_timeout(Some(HYPRLAND_LIMIT)).ok()?;
        stream.set_write_timeout(Some(HYPRLAND_LIMIT)).ok()?;
        stream.write_all(b"j/activewindow").ok()?;
        let mut json = Vec::new();
        stream
            .take(HYPRLAND_REPLY_LIMIT)
            .read_to_end(&mut json)
            .ok()?;
        Some(String::from_utf8_lossy(&json).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::{Chord, Saved, Target};
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Ce que les doublures ont reçu, dans l'ordre.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Call {
        Save,
        Set {
            text: String,
            transient: bool,
        },
        Send(Vec<KeyStep>),
        /// La remise faite, à l'échéance de la minuterie.
        Restored(Restore),
        Class,
    }

    type Log = Rc<RefCell<Vec<Call>>>;
    /// Vrai tant que notre texte est la sélection.
    type Ours = Rc<RefCell<bool>>;

    /// La doublure du presse-papiers : `restore_after` retient la remise
    /// jusqu'à `fire` (la minuterie du fil), qui la fait si notre texte est
    /// toujours la sélection ; `user_copies` remplace la sélection.
    struct FakeBoard {
        log: Log,
        saved: Restore,
        fail_set: bool,
        current: RefCell<Option<Ours>>,
        pending: RefCell<Vec<(Duration, Restore, Ours)>>,
    }

    impl FakeBoard {
        fn new(log: &Log, saved: Restore) -> FakeBoard {
            FakeBoard {
                log: log.clone(),
                saved,
                fail_set: false,
                current: RefCell::new(None),
                pending: RefCell::new(Vec::new()),
            }
        }

        fn user_copies(&self) {
            if let Some(ours) = self.current.borrow_mut().take() {
                *ours.borrow_mut() = false;
            }
        }

        /// Les délais demandés, puis l'échéance de chaque minuterie.
        fn fire(&self) -> Vec<Duration> {
            let pending = std::mem::take(&mut *self.pending.borrow_mut());
            let mut delays = Vec::new();
            for (after, restore, owned) in pending {
                delays.push(after);
                if *owned.borrow() {
                    self.log.borrow_mut().push(Call::Restored(restore));
                }
            }
            delays
        }
    }

    impl Board for FakeBoard {
        type Owned = Ours;

        fn save(&self) -> Restore {
            self.log.borrow_mut().push(Call::Save);
            self.saved.clone()
        }

        fn set_text(&self, text: &str, transient: bool) -> Result<Self::Owned, String> {
            self.log.borrow_mut().push(Call::Set {
                text: text.to_string(),
                transient,
            });
            if self.fail_set {
                return Err("plus de data-control".to_string());
            }
            self.user_copies();
            let ours = Rc::new(RefCell::new(true));
            *self.current.borrow_mut() = Some(ours.clone());
            Ok(ours)
        }

        fn restore_after(&self, after: Duration, restore: Restore, owned: Self::Owned) {
            self.pending.borrow_mut().push((after, restore, owned));
        }
    }

    struct FakeKeys {
        log: Log,
        fail: bool,
    }

    impl Keys for FakeKeys {
        fn send(&self, steps: &[KeyStep]) -> Result<(), String> {
            self.log.borrow_mut().push(Call::Send(steps.to_vec()));
            if self.fail {
                Err("connexion perdue".to_string())
            } else {
                Ok(())
            }
        }
    }

    fn old() -> Restore {
        Restore::Formats(Saved {
            formats: vec![("text/plain".to_string(), b"avant".to_vec())],
        })
    }

    fn set(text: &str, transient: bool) -> Call {
        Call::Set {
            text: text.to_string(),
            transient,
        }
    }

    /// La fenêtre active : une app de cette classe, ou inconnue (`None`).
    fn class(log: &Log, class: Option<&str>) -> impl FnOnce() -> Target {
        let target = match class {
            Some(c) => Target::App(Some(c.to_string())),
            None => Target::Unknown,
        };
        window(log, target)
    }

    fn window(log: &Log, target: Target) -> impl FnOnce() -> Target {
        let log = log.clone();
        move || {
            log.borrow_mut().push(Call::Class);
            target
        }
    }

    fn keys(log: &Log, fail: bool) -> FakeKeys {
        FakeKeys {
            log: log.clone(),
            fail,
        }
    }

    /// Un collage que le contrôleur attend jusqu'au bout.
    fn paste<B: Board>(
        board: &B,
        keys: Option<&FakeKeys>,
        class: impl FnOnce() -> Target,
        text: &str,
    ) -> Pasting {
        paste_with(board, keys, class, text, &|| false)
    }

    fn ok(delivery: Delivery) -> Pasting {
        Pasting {
            delivery,
            failed: false,
            keys_failed: false,
        }
    }

    fn failed(delivery: Delivery) -> Pasting {
        Pasting {
            delivery,
            failed: true,
            keys_failed: false,
        }
    }

    #[test]
    fn paste_saves_writes_transient_sends_the_chord_then_restores_after_the_delay() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let keys = keys(&log, false);
        let outcome = paste(&board, Some(&keys), class(&log, Some("firefox")), "bonjour");
        assert_eq!(outcome, ok(Delivery::Pasted));
        // Rien n'est remis avant l'échéance de la minuterie.
        assert_eq!(
            *log.borrow(),
            vec![
                Call::Class,
                Call::Save,
                set("bonjour", true),
                Call::Send(steps(Chord::CtrlV)),
            ]
        );
        assert_eq!(board.fire(), vec![RESTORE_DELAY]);
        assert_eq!(log.borrow().last(), Some(&Call::Restored(old())));
        assert_eq!(log.borrow().len(), 5);
    }

    #[test]
    fn without_a_virtual_keyboard_the_text_stays_copied() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let outcome = paste(&board, None, class(&log, Some("kitty")), "bonjour");
        assert_eq!(outcome, ok(Delivery::Copied));
        // Ni lecture de l'ancien contenu ni texte transitoire : une copie.
        assert_eq!(*log.borrow(), vec![set("bonjour", false)]);
        assert!(board.fire().is_empty(), "aucune remise");
    }

    #[test]
    fn a_failed_write_is_unreachable_and_sends_no_key() {
        let log = Log::default();
        let mut board = FakeBoard::new(&log, old());
        board.fail_set = true;
        let keys = keys(&log, false);
        let outcome = paste(&board, Some(&keys), class(&log, None), "bonjour");
        assert_eq!(outcome, failed(Delivery::Unreachable));
        assert!(!log.borrow().iter().any(|c| matches!(c, Call::Send(_))));
        assert!(board.fire().is_empty(), "aucune remise");
    }

    #[test]
    fn a_terminal_class_sends_ctrl_shift_v() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let keys = keys(&log, false);
        let outcome = paste(&board, Some(&keys), class(&log, Some("kitty")), "ls");
        assert_eq!(outcome, ok(Delivery::Pasted));
        assert!(log.borrow().contains(&Call::Send(steps(Chord::CtrlShiftV))));
        assert!(!log.borrow().contains(&Call::Send(steps(Chord::CtrlV))));
    }

    #[test]
    fn a_copy_made_during_the_delay_is_kept() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let keys = keys(&log, false);
        let outcome = paste(&board, Some(&keys), class(&log, None), "bonjour");
        assert_eq!(outcome, ok(Delivery::Pasted));
        // L'utilisateur copie autre chose avant l'échéance : notre texte
        // n'est plus la sélection, sa copie reste.
        board.user_copies();
        assert_eq!(board.fire(), vec![RESTORE_DELAY]);
        assert!(!log.borrow().iter().any(|c| matches!(c, Call::Restored(_))));
    }

    #[test]
    fn keys_that_fail_leave_the_text_copied_without_restoring() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let keys = keys(&log, true);
        let outcome = paste(&board, Some(&keys), class(&log, None), "bonjour");
        // La copie a réussi : le presse-papiers reste (la connexion n'est pas
        // refaite, sans quoi le compositeur viderait la sélection), seul le
        // clavier virtuel est à redemander.
        assert_eq!(
            outcome,
            Pasting {
                delivery: Delivery::Copied,
                failed: false,
                keys_failed: true,
            }
        );
        assert_eq!(log.borrow().last(), Some(&set("bonjour", false)));
        assert!(board.fire().is_empty(), "aucune remise");
    }

    #[test]
    fn keys_that_fail_then_a_copy_that_fails_redo_the_connection() {
        struct SetOnce(FakeBoard, RefCell<bool>);
        impl Board for SetOnce {
            type Owned = Ours;
            fn save(&self) -> Restore {
                self.0.save()
            }
            fn set_text(&self, text: &str, transient: bool) -> Result<Ours, String> {
                if self.1.replace(true) {
                    return Err("connexion perdue".to_string());
                }
                self.0.set_text(text, transient)
            }
            fn restore_after(&self, after: Duration, restore: Restore, owned: Ours) {
                self.0.restore_after(after, restore, owned)
            }
        }
        let log = Log::default();
        let board = SetOnce(FakeBoard::new(&log, old()), RefCell::new(false));
        let keys = keys(&log, true);
        let outcome = paste(&board, Some(&keys), class(&log, None), "bonjour");
        assert_eq!(
            outcome,
            Pasting {
                delivery: Delivery::Unreachable,
                failed: true,
                keys_failed: true,
            }
        );
    }

    #[test]
    fn an_empty_hyprland_workspace_gets_a_plain_copy_and_no_key() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let keys = keys(&log, false);
        let outcome = paste(
            &board,
            Some(&keys),
            window(&log, Target::NoWindow),
            "bonjour",
        );
        assert_eq!(outcome, ok(Delivery::Copied));
        assert_eq!(*log.borrow(), vec![Call::Class, set("bonjour", false)]);
        assert!(board.fire().is_empty(), "aucune remise");
    }

    #[test]
    fn a_copy_that_fails_without_keyboard_leaves_the_pill_with_copy() {
        let log = Log::default();
        let mut board = FakeBoard::new(&log, old());
        board.fail_set = true;
        let outcome = paste(&board, None, class(&log, None), "bonjour");
        assert_eq!(outcome, failed(Delivery::Unreachable));
    }

    #[test]
    fn an_abandoned_paste_writes_nothing_and_sends_no_key() {
        // Lâché avant que le fil ne commence (il attendait le verrou).
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let keys = keys(&log, false);
        let outcome = paste_with(&board, Some(&keys), class(&log, None), "bonjour", &|| true);
        assert_eq!(outcome, ok(Delivery::Unreachable));
        assert!(log.borrow().is_empty(), "{:?}", log.borrow());
        let outcome = paste_with(&board, None::<&FakeKeys>, class(&log, None), "x", &|| true);
        assert_eq!(outcome, ok(Delivery::Unreachable));
        assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    }

    #[test]
    fn a_paste_abandoned_before_the_keys_sends_none_and_restores_at_once() {
        // Lâché pendant l'écriture (le compositeur tardait) : aucune touche,
        // l'ancien contenu revient tout de suite.
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        let keys = keys(&log, false);
        let dropped = Rc::new(RefCell::new(false));
        let flag = dropped.clone();
        let class = move || {
            *flag.borrow_mut() = true;
            Target::Unknown
        };
        let outcome = paste_with(&board, Some(&keys), class, "bonjour", &|| *dropped.borrow());
        assert_eq!(outcome, ok(Delivery::Unreachable));
        assert!(!log.borrow().iter().any(|c| matches!(c, Call::Send(_))));
        assert_eq!(board.fire(), vec![Duration::ZERO]);
        assert_eq!(log.borrow().last(), Some(&Call::Restored(old())));
    }

    #[test]
    fn copy_writes_a_text_that_stays() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        assert!(copy_with(&board, "bonjour", &|| false));
        assert_eq!(*log.borrow(), vec![set("bonjour", false)]);
        let mut board = FakeBoard::new(&log, old());
        board.fail_set = true;
        assert!(!copy_with(&board, "bonjour", &|| false));
    }

    #[test]
    fn an_abandoned_copy_writes_nothing() {
        let log = Log::default();
        let board = FakeBoard::new(&log, old());
        assert!(!copy_with(&board, "bonjour", &|| true));
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn the_hyprland_socket_needs_both_variables() {
        assert_eq!(
            hyprland_socket(Some("/run/user/1000"), Some("abc_123")),
            Some(PathBuf::from("/run/user/1000/hypr/abc_123/.socket.sock"))
        );
        assert_eq!(hyprland_socket(None, Some("abc")), None);
        assert_eq!(hyprland_socket(Some("/run/user/1000"), None), None);
        assert_eq!(hyprland_socket(Some(""), Some("abc")), None);
        assert_eq!(hyprland_socket(Some("/run/user/1000"), Some("")), None);
        // Une signature qui sortirait du dossier est refusée.
        assert_eq!(hyprland_socket(Some("/run/user/1000"), Some("../x")), None);
        assert_eq!(hyprland_socket(Some("/run/user/1000"), Some(".")), None);
        assert_eq!(hyprland_socket(Some("/run/user/1000"), Some("..")), None);
        assert_eq!(hyprland_socket(Some("/run/user/1000"), Some("a\0b")), None);
    }
}
