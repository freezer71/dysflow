//! Le service du raccourci de la dictée, en headless : la plateforme de
//! test de GPUI, la prise factice (`FakeGrabber`), le portail factice
//! (`FakePortal`), un vrai lecteur muet. Aucune touche du système n'est
//! prise, aucun bus, aucune fenêtre.

use std::cell::RefCell;
#[cfg(not(windows))]
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(not(windows))]
use dysflow::audio::Player;
#[cfg(not(windows))]
use dysflow::config::Config;
use dysflow::i18n::{set_ui_lang, with_ui_lang, UiLang};
use dysflow::reader::build::silent_reader;
use dysflow::reader::handle::ReaderHandle;
use dysflow::reader::settings::{SettingsPatch, SettingsView};
#[cfg(not(windows))]
use dysflow::reader::Reader;
#[cfg(not(windows))]
use dysflow::tts::silent::SilentEngine;
#[cfg(not(windows))]
use dysflow::tts::TtsEngine;
use dysflow_app::dictation::{DictationRequest, DictationRequests};
#[cfg(not(windows))]
use dysflow_app::hotkey::hyprland::HyprSyntax;
use dysflow_app::hotkey::portal::FakePortal;
use dysflow_app::hotkey::service::{
    choose_means, Means, ShortcutError, ShortcutService, ShortcutState,
};
use dysflow_app::hotkey::{Action, FakeGrabber, Grabber, Hotkey};
use dysflow_app::session::Session;
use gpui::{AppContext, Entity, Subscription, TestAppContext};

fn combo(text: &str) -> Hotkey {
    Hotkey::parse(text).unwrap()
}

fn ctrl_alt_d() -> Hotkey {
    combo("Ctrl+Alt+D")
}

/// Les trois combinaisons par défaut, dans l'ordre des prises du
/// lancement ; `dictate` à la place de celle de la dictée.
fn three(dictate: Hotkey) -> Vec<Hotkey> {
    vec![dictate, combo("Ctrl+Alt+Space"), combo("Ctrl+Alt+S")]
}

fn silent_session() -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(silent_reader)))
}

struct Rig {
    service: Entity<ShortcutService>,
    requests: Entity<DictationRequests>,
    session: Arc<Session>,
    /// Les demandes reçues par l'abonné de `DictationRequests`.
    got: Rc<RefCell<Vec<DictationRequest>>>,
    /// Les actions émises par le service.
    actions: Rc<RefCell<Vec<Action>>>,
    _subscriptions: [Subscription; 2],
}

/// Le service sur `session`, avec `grabber` (la prise directe, `None` sous
/// Wayland) et `portal`, puis l'attente de son lancement.
fn rig(
    cx: &mut TestAppContext,
    session: Arc<Session>,
    grabber: Option<&FakeGrabber>,
    portal: &FakePortal,
) -> Rig {
    set_ui_lang(UiLang::Fr);
    // Le lecteur répond depuis son propre fil : `allow_parking` accepte ce
    // fil réel (comme `tests/dictation.rs`).
    cx.executor().allow_parking();
    let requests = cx.new(|_| DictationRequests::new());
    let got = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&got);
    let subscription = cx.update(|cx| {
        cx.subscribe(&requests, move |_, r: &DictationRequest, _| {
            seen.borrow_mut().push(*r)
        })
    });
    let grabber = grabber.map(|g| Arc::new(g.clone()) as Arc<dyn Grabber>);
    let portal = Arc::new(portal.clone());
    let (given_requests, given_session) = (requests.clone(), Arc::clone(&session));
    let service =
        cx.new(|cx| ShortcutService::new(given_requests, given_session, grabber, portal, cx));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let emitted = Rc::clone(&actions);
    let listened = cx.update(|cx| {
        cx.subscribe(&service, move |_, a: &Action, _| {
            emitted.borrow_mut().push(*a)
        })
    });
    cx.run_until_parked();
    Rig {
        service,
        requests,
        session,
        got,
        actions,
        _subscriptions: [subscription, listened],
    }
}

impl Rig {
    fn state(&self, cx: &mut TestAppContext) -> ShortcutState {
        self.state_of(Action::Dictate, cx)
    }

    fn state_of(&self, action: Action, cx: &mut TestAppContext) -> ShortcutState {
        self.service.read_with(cx, |s, _| s.state(action).clone())
    }

    fn set_active(&self, on: bool, cx: &mut TestAppContext) {
        self.requests.update(cx, |r, cx| r.set_active(on, cx));
        cx.run_until_parked();
    }

    fn settings(&self) -> SettingsView {
        self.session.settings().expect("le lecteur répond")
    }

    fn got(&self) -> Vec<DictationRequest> {
        self.got.borrow().clone()
    }

    fn actions(&self) -> Vec<Action> {
        self.actions.borrow().clone()
    }
}

fn taken_text() -> &'static str {
    "Ce raccourci est déjà pris par une autre app : choisissez-en un autre"
}

/// L'erreur gardée est son genre, traduit à chaque rendu : la ligne suit
/// la langue de l'interface, même changée après l'échec.
#[test]
fn a_grab_error_follows_the_interface_language() {
    // La langue propre à ce fil : les autres essais fixent la globale.
    with_ui_lang(UiLang::En, || {
        assert_eq!(
            ShortcutError::Taken.message(),
            "This shortcut is already used by another app: choose another one"
        );
        assert_eq!(
            ShortcutError::Failed.message(),
            "The shortcut couldn't be set: choose another one"
        );
    });
    with_ui_lang(UiLang::En, || {
        assert_eq!(
            ShortcutError::Lost.message(),
            "The previous shortcut could not be taken back: choose another one"
        );
    });
    with_ui_lang(UiLang::Fr, || {
        assert_eq!(ShortcutError::Taken.message(), taken_text());
        assert_eq!(
            ShortcutError::Lost.message(),
            "L'ancien raccourci n'a pas pu être repris : choisissez-en un autre"
        );
        assert_eq!(
            ShortcutError::Failed.message(),
            "Le raccourci n'a pas pu être pris : choisissez-en un autre"
        );
    });
}

#[test]
fn choose_means_prefers_the_portal_then_x11_then_the_command() {
    // Windows : toujours la prise directe.
    assert_eq!(choose_means(true, false, false), Means::Grab);
    assert_eq!(choose_means(true, true, true), Means::Grab);
    // Linux : le portail d'abord, même sous X11.
    assert_eq!(choose_means(false, true, true), Means::Portal);
    assert_eq!(choose_means(false, true, false), Means::Portal);
    // Puis X11.
    assert_eq!(choose_means(false, false, true), Means::Grab);
    // Rien : la commande.
    assert_eq!(choose_means(false, false, false), Means::Command);
}

#[gpui::test]
fn the_default_combo_is_grabbed_without_asking(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let portal = FakePortal::absent();
    let rig = rig(cx, silent_session(), Some(&grabber), &portal);
    assert_eq!(grabber.active(), three(ctrl_alt_d()));
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: None
        }
    );
    assert_eq!(portal.chosen(), 0, "aucune fenêtre du bureau");
}

#[gpui::test]
fn an_unreadable_combo_falls_back_to_ctrl_alt_d(cx: &mut TestAppContext) {
    let session = silent_session();
    let patch = SettingsPatch {
        dictation_shortcut: Some("Ctrl+Pomme".into()),
        ..Default::default()
    };
    session
        .post(move |r| r.update_settings(&patch, Instant::now()).is_ok())
        .wait();
    let grabber = FakeGrabber::new();
    let rig = rig(cx, session, Some(&grabber), &FakePortal::absent());
    assert_eq!(grabber.active(), three(ctrl_alt_d()));
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: None
        }
    );
}

#[gpui::test]
fn a_press_toggles_the_dictation(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    assert!(rig.got().is_empty());
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert_eq!(
        rig.got(),
        vec![DictationRequest::Toggle, DictationRequest::Toggle]
    );
}

#[gpui::test]
fn the_three_defaults_are_taken_at_launch(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    assert_eq!(
        grabber.active(),
        vec![
            combo("Ctrl+Alt+D"),
            combo("Ctrl+Alt+Space"),
            combo("Ctrl+Alt+S")
        ]
    );
    for action in Action::ALL {
        assert_eq!(
            rig.state_of(action, cx),
            ShortcutState::Grab {
                combo: action.default_combo(),
                error: None
            }
        );
    }
}

/// Les combinaisons du lancement viennent des réglages de chaque action.
#[gpui::test]
fn each_combo_is_read_from_its_setting(cx: &mut TestAppContext) {
    let session = silent_session();
    let patch = SettingsPatch {
        read_shortcut: Some("Ctrl+Alt+L".into()),
        reader_shortcut: Some("Ctrl+Pomme".into()),
        ..Default::default()
    };
    session
        .post(move |r| r.update_settings(&patch, Instant::now()).is_ok())
        .wait();
    let grabber = FakeGrabber::new();
    let rig = rig(cx, session, Some(&grabber), &FakePortal::absent());
    assert_eq!(
        grabber.active(),
        vec![ctrl_alt_d(), combo("Ctrl+Alt+L"), combo("Ctrl+Alt+S")],
        "un réglage illisible prend la combinaison par défaut"
    );
    assert_eq!(
        rig.state_of(Action::ReadSelection, cx),
        ShortcutState::Grab {
            combo: combo("Ctrl+Alt+L"),
            error: None
        }
    );
}

#[gpui::test]
fn a_press_on_the_read_combo_emits_read_selection(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    grabber.press(combo("Ctrl+Alt+Space"));
    cx.run_until_parked();
    assert_eq!(rig.actions(), vec![Action::ReadSelection]);
    assert!(rig.got().is_empty(), "aucune requête de dictée");
    grabber.press(combo("Ctrl+Alt+S"));
    cx.run_until_parked();
    assert_eq!(
        rig.actions(),
        vec![Action::ReadSelection, Action::ToggleReader]
    );
    assert!(rig.got().is_empty());
    // La dictée émet aussi son action, et garde sa requête.
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert_eq!(
        rig.actions(),
        vec![Action::ReadSelection, Action::ToggleReader, Action::Dictate]
    );
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);
}

/// Une combinaison déjà tenue par une autre ligne de Dysflow : refusée
/// avant toute prise, l'ancienne reste tenue, rien n'est enregistré.
#[gpui::test]
fn a_combo_used_by_another_line_is_refused(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    rig.service.update(cx, |s, cx| {
        s.set_combo(Action::ToggleReader, ctrl_alt_d(), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        rig.state_of(Action::ToggleReader, cx),
        ShortcutState::Grab {
            combo: combo("Ctrl+Alt+S"),
            error: Some(ShortcutError::Duplicate(Action::Dictate))
        }
    );
    assert_eq!(
        grabber.active(),
        three(ctrl_alt_d()),
        "Ctrl+Alt+S reste tenue"
    );
    assert_eq!(rig.settings().reader_shortcut, "Ctrl+Alt+S");
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: None
        },
        "la dictée ne bouge pas"
    );
    // Pendant l'enregistreur aussi : l'ancienne revient, l'erreur reste.
    rig.service.update(cx, |s, cx| {
        s.suspend(cx);
        s.set_combo(Action::ToggleReader, combo("Ctrl+Alt+Space"), cx);
        s.resume(cx);
    });
    cx.run_until_parked();
    assert_eq!(
        rig.state_of(Action::ToggleReader, cx),
        ShortcutState::Grab {
            combo: combo("Ctrl+Alt+S"),
            error: Some(ShortcutError::Duplicate(Action::ReadSelection))
        }
    );
    assert_eq!(
        grabber.active(),
        vec![combo("Ctrl+Alt+S"), ctrl_alt_d(), combo("Ctrl+Alt+Space")]
    );
    assert_eq!(rig.settings().reader_shortcut, "Ctrl+Alt+S");
}

#[test]
fn a_duplicate_names_the_other_line() {
    with_ui_lang(UiLang::Fr, || {
        assert_eq!(
            ShortcutError::Duplicate(Action::Dictate).message(),
            "Déjà pris par « Dicter » dans Dysflow"
        );
    });
    with_ui_lang(UiLang::En, || {
        assert_eq!(
            ShortcutError::Duplicate(Action::ReadSelection).message(),
            "Already used by \u{201c}Read the selection\u{201d} in Dysflow"
        );
    });
}

#[gpui::test]
fn the_recorder_releases_all_three(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    rig.service.update(cx, |s, cx| s.suspend(cx));
    cx.run_until_parked();
    assert!(grabber.active().is_empty(), "les trois sont lâchées");
    grabber.press(combo("Ctrl+Alt+Space"));
    cx.run_until_parked();
    assert!(rig.actions().is_empty());
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d()), "les trois reprises");
    for action in Action::ALL {
        assert_eq!(
            rig.state_of(action, cx),
            ShortcutState::Grab {
                combo: action.default_combo(),
                error: None
            }
        );
    }
}

#[gpui::test]
fn escape_is_held_only_during_a_dictation(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    assert_eq!(
        grabber.active(),
        three(ctrl_alt_d()),
        "pas d'Échap au repos"
    );
    // Un Échap au repos ne va nulle part.
    grabber.press(Hotkey::escape());
    cx.run_until_parked();
    assert!(rig.got().is_empty());

    rig.set_active(true, cx);
    assert_eq!(
        grabber.active(),
        [three(ctrl_alt_d()), vec![Hotkey::escape()]].concat()
    );
    grabber.press(Hotkey::escape());
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Cancel]);

    rig.set_active(false, cx);
    assert_eq!(
        grabber.active(),
        three(ctrl_alt_d()),
        "Échap revient aux autres apps"
    );

    // Une seconde dictée le reprend, une fin le rend encore.
    rig.set_active(true, cx);
    assert_eq!(
        grabber.active(),
        [three(ctrl_alt_d()), vec![Hotkey::escape()]].concat()
    );
    rig.set_active(false, cx);
    assert_eq!(grabber.active(), three(ctrl_alt_d()));
}

#[gpui::test]
fn a_refused_escape_says_nothing(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    grabber.take(Hotkey::escape());
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    rig.set_active(true, cx);
    // Les reprises d'Échap (Ruling 6) passent.
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d()));
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: None
        }
    );
}

#[gpui::test]
fn a_taken_combo_keeps_the_old_one(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    let taken = combo("Ctrl+Shift+Space");
    grabber.take(taken);
    rig.service
        .update(cx, |s, cx| s.set_combo(Action::Dictate, taken, cx));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d()), "l'ancien reste pris");
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: Some(ShortcutError::Taken)
        }
    );
    assert_eq!(rig.settings().dictation_shortcut, "Ctrl+Alt+D");
    // L'ancien marche toujours.
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);

    // Une combinaison libre remplace l'ancienne, qui est lâchée, et
    // s'enregistre.
    let free = combo("Ctrl+Alt+K");
    rig.service
        .update(cx, |s, cx| s.set_combo(Action::Dictate, free, cx));
    cx.run_until_parked();
    assert_eq!(
        grabber.active(),
        vec![combo("Ctrl+Alt+Space"), combo("Ctrl+Alt+S"), free]
    );
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: free,
            error: None
        }
    );
    assert_eq!(rig.settings().dictation_shortcut, "Ctrl+Alt+K");
}

#[gpui::test]
fn recording_suspends_then_resumes_the_grab(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());

    // L'enregistreur s'ouvre puis s'annule : la prise revient.
    rig.service.update(cx, |s, cx| s.suspend(cx));
    cx.run_until_parked();
    assert!(grabber.active().is_empty(), "l'appui va au champ");
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert!(rig.got().is_empty());
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d()));

    // Enregistrer la même combinaison : reprise, sans erreur.
    rig.service.update(cx, |s, cx| s.suspend(cx));
    rig.service
        .update(cx, |s, cx| s.set_combo(Action::Dictate, ctrl_alt_d(), cx));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d()));

    // Enregistrer une nouvelle combinaison : elle seule est prise.
    let next = combo("Ctrl+Shift+K");
    rig.service.update(cx, |s, cx| s.suspend(cx));
    rig.service
        .update(cx, |s, cx| s.set_combo(Action::Dictate, next, cx));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(next));
    assert_eq!(rig.settings().dictation_shortcut, "Ctrl+Shift+K");

    // Une combinaison prise pendant l'enregistrement : l'ancienne revient.
    let taken = combo("Ctrl+Alt+J");
    grabber.take(taken);
    rig.service.update(cx, |s, cx| s.suspend(cx));
    rig.service
        .update(cx, |s, cx| s.set_combo(Action::Dictate, taken, cx));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(next));
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: next,
            error: Some(ShortcutError::Taken)
        }
    );

    // Hors de l'enregistreur, une reprise ne prend rien de plus.
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(next));
}

/// Une combinaison jamais tenue (déjà prise au lancement, Xfce) puis
/// l'enregistreur ouvert et fermé par Échap : « déjà pris », pas « l'ancien
/// raccourci n'a pas pu être repris ».
#[gpui::test]
fn a_combo_never_held_says_taken_not_lost(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    grabber.take(ctrl_alt_d());
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    let taken = ShortcutState::Grab {
        combo: ctrl_alt_d(),
        error: Some(ShortcutError::Taken),
    };
    assert_eq!(rig.state(cx), taken);
    rig.service.update(cx, |s, cx| s.suspend(cx));
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d())[1..]);
    assert_eq!(rig.state(cx), taken);
    // Une nouvelle refusée aussi : l'ancienne, jamais tenue, dit « pris ».
    let other = combo("Ctrl+Alt+K");
    grabber.take(other);
    rig.service.update(cx, |s, cx| s.suspend(cx));
    rig.service.update(cx, |s, cx| {
        s.set_combo(Action::Dictate, other, cx);
        s.resume(cx);
    });
    cx.executor().advance_clock(Duration::from_millis(1000));
    cx.run_until_parked();
    assert_eq!(rig.state(cx), taken);
}

/// La nouvelle combinaison refusée pendant l'enregistreur, et l'ancienne
/// prise entre-temps par une autre app : la ligne le dit, rien n'est
/// montré comme tenu, et la reprise suivante réessaie l'ancienne.
#[gpui::test]
fn an_old_combo_that_cannot_come_back_is_reported_then_retried(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    let taken = combo("Ctrl+Alt+J");
    rig.service.update(cx, |s, cx| s.suspend(cx));
    cx.run_until_parked();
    grabber.take(taken);
    grabber.take(ctrl_alt_d());
    // Comme l'enregistreur : la nouvelle, puis la reprise.
    rig.service.update(cx, |s, cx| {
        s.set_combo(Action::Dictate, taken, cx);
        s.resume(cx);
    });
    cx.run_until_parked();
    // Les reprises de l'ancienne (Ruling 6) passent.
    cx.executor().advance_clock(Duration::from_millis(1000));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d())[1..]);
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: Some(ShortcutError::Lost)
        }
    );
    assert_eq!(rig.settings().dictation_shortcut, "Ctrl+Alt+D");
    // Une reprise encore refusée le dit de même.
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d())[1..]);
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: Some(ShortcutError::Lost)
        }
    );

    // L'autre app rend l'ancienne : la reprise suivante la reprend.
    grabber.give_back(ctrl_alt_d());
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.run_until_parked();
    assert_eq!(
        grabber.active(),
        vec![combo("Ctrl+Alt+Space"), combo("Ctrl+Alt+S"), ctrl_alt_d()]
    );
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: None
        }
    );
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);
}

#[gpui::test]
fn a_combo_still_taken_after_the_retries_is_reported(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let rig = rig(cx, silent_session(), Some(&grabber), &FakePortal::absent());
    rig.service.update(cx, |s, cx| s.suspend(cx));
    cx.run_until_parked();
    // Une autre app prend la combinaison pendant l'enregistrement.
    grabber.take(ctrl_alt_d());
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.run_until_parked();
    // Les reprises (3, à 100 ms d'écart) attendent leur minuteur.
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: None
        }
    );
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(grabber.active(), three(ctrl_alt_d())[1..]);
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: Some(ShortcutError::Lost)
        }
    );
}

/// Un dossier temporaire propre au test, retiré à la fin.
#[cfg(not(windows))]
struct Scratch(PathBuf);

#[cfg(not(windows))]
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dysflow-app-shortcut-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dossier temporaire");
        Scratch(dir)
    }
}

#[cfg(not(windows))]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Un lecteur muet qui lit et écrit `config` (un lancement de l'app).
#[cfg(not(windows))]
fn launch_on(config: PathBuf) -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(move || {
        let read = if config.exists() {
            Config::read_from(&config).expect("config.toml lisible")
        } else {
            Config::default()
        };
        let mut reader = Reader::new(
            read,
            Box::new(|_| Arc::new(SilentEngine) as Arc<dyn TtsEngine>),
            Box::new(|_: &str| Player::silent()),
            Instant::now(),
        );
        reader.set_persistent(true);
        reader.set_config_path(Some(config));
        reader
    })))
}

#[cfg(not(windows))]
#[gpui::test]
fn the_portal_window_opens_once_in_the_config_life(cx: &mut TestAppContext) {
    let scratch = Scratch::new("portal-once");
    let config = scratch.0.join("config.toml");
    let portal = FakePortal::with_trigger(None);
    // La fenêtre sera refusée.
    portal.choose_gives(None);

    // Premier lancement : la fenêtre s'ouvre, une fois.
    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.chosen(), 1);
    assert_eq!(first.state(cx), ShortcutState::Portal { trigger: None });
    assert!(first.settings().dictation_shortcut_offered);
    drop(first);
    cx.run_until_parked();

    // Second lancement sur la même config : plus de fenêtre.
    let second = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.chosen(), 1, "pas de fenêtre à chaque lancement");
    assert_eq!(portal.binds(), 1, "rien d'accepté : rien à relier");
    assert_eq!(second.state(cx), ShortcutState::Portal { trigger: None });

    // Le bouton de la ligne la rouvre ; un second clic pendant qu'elle est
    // ouverte ne fait rien (Ruling 9).
    portal.choose_gives(Some("Ctrl+Alt+D"));
    second.service.update(cx, |s, cx| {
        s.choose(Action::Dictate, cx);
        s.choose(Action::Dictate, cx);
    });
    cx.run_until_parked();
    assert_eq!(portal.chosen(), 2);
    assert_eq!(
        second.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+D".into())
        }
    );
}

/// KDE ≥ 6.7.4 n'active que les raccourcis liés dans la session en cours :
/// au second lancement, le raccourci accepté la première fois est relié
/// sans nouvelle fenêtre, et ses appuis basculent la dictée.
#[cfg(not(windows))]
#[gpui::test]
fn a_second_launch_binds_again_without_a_window(cx: &mut TestAppContext) {
    let scratch = Scratch::new("portal-rebind");
    let config = scratch.0.join("config.toml");
    let portal = FakePortal::with_trigger(None);

    // Premier lancement : la fenêtre, acceptée.
    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!((portal.chosen(), portal.binds()), (1, 1));
    assert_eq!(
        first.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+D".into())
        }
    );
    assert!(first.settings().dictation_shortcut_bound);
    drop(first);
    cx.run_until_parked();

    // Second lancement : un lien silencieux, aucune fenêtre de plus.
    let second = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.binds(), 2, "un bind dans la nouvelle session");
    assert_eq!(portal.chosen(), 1, "pas de nouvelle fenêtre");
    assert_eq!(
        second.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+D".into())
        }
    );
    portal.press();
    cx.run_until_parked();
    assert_eq!(second.got(), vec![DictationRequest::Toggle]);
    portal.press();
    cx.run_until_parked();
    assert_eq!(
        second.got(),
        vec![DictationRequest::Toggle, DictationRequest::Toggle]
    );
}

/// Hyprland ne liste que les raccourcis de la session : c'est la
/// configuration (`dictation_shortcut_bound`) qui dit de relier.
#[cfg(not(windows))]
#[gpui::test]
fn a_desktop_that_forgets_its_list_is_bound_again_from_the_config(cx: &mut TestAppContext) {
    let scratch = Scratch::new("portal-session-only");
    let config = scratch.0.join("config.toml");
    let portal = FakePortal::with_trigger(None).lists_session_only();

    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!((portal.chosen(), portal.binds()), (1, 1));
    drop(first);
    cx.run_until_parked();

    let second = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!((portal.chosen(), portal.binds()), (1, 2));
    assert_eq!(
        second.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+D".into())
        }
    );
    portal.press();
    cx.run_until_parked();
    assert_eq!(second.got(), vec![DictationRequest::Toggle]);
}

/// Le bureau a oublié le raccourci (retiré dans ses réglages) : le lien
/// du lancement suivant rouvre sa fenêtre, une fois ; refusée, plus aucun
/// lien ni fenêtre aux lancements suivants. Le bouton de la ligne reste.
#[cfg(not(windows))]
#[gpui::test]
fn a_forgotten_shortcut_refused_again_is_not_bound_at_the_next_launch(cx: &mut TestAppContext) {
    let scratch = Scratch::new("portal-forgotten");
    let config = scratch.0.join("config.toml");
    let portal = FakePortal::with_trigger(None);

    // Premier lancement : accepté.
    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!((portal.chosen(), portal.binds()), (1, 1));
    drop(first);
    cx.run_until_parked();

    // Retiré dans le bureau ; second lancement : le lien rouvre la fenêtre,
    // refusée.
    portal.forget();
    portal.choose_gives(None);
    let second = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!((portal.chosen(), portal.binds()), (1, 2));
    assert_eq!(second.state(cx), ShortcutState::Portal { trigger: None });
    assert!(!second.settings().dictation_shortcut_bound);
    assert!(second.settings().dictation_shortcut_offered);
    drop(second);
    cx.run_until_parked();

    // Troisième lancement : rien ne s'ouvre de lui-même.
    let third = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(
        portal.binds(),
        2,
        "pas de nouveau bind au lancement suivant"
    );
    assert_eq!(portal.chosen(), 1);
    assert_eq!(third.state(cx), ShortcutState::Portal { trigger: None });

    // Le bouton de la ligne rouvre la fenêtre.
    portal.choose_gives(Some("Ctrl+Alt+D"));
    third
        .service
        .update(cx, |s, cx| s.choose(Action::Dictate, cx));
    cx.run_until_parked();
    assert_eq!((portal.chosen(), portal.binds()), (2, 3));
    assert!(third.settings().dictation_shortcut_bound);
}

/// Un clic sur « Choisir le raccourci… » pendant le lien du lancement :
/// la fenêtre suit la réponse du lien (une demande à la fois, Ruling 9),
/// une seule fois même après deux clics.
#[cfg(not(windows))]
#[gpui::test]
fn a_choose_during_the_rebind_follows_it(cx: &mut TestAppContext) {
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    portal.hold();
    let rig = rig(cx, silent_session(), None, &portal);
    rig.service.update(cx, |s, cx| {
        s.choose(Action::Dictate, cx);
        s.choose(Action::Dictate, cx);
    });
    cx.run_until_parked();
    assert_eq!((portal.chosen(), portal.binds()), (0, 0), "le lien attend");
    portal.release();
    cx.run_until_parked();
    assert_eq!((portal.chosen(), portal.binds()), (1, 2));
    assert_eq!(
        rig.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+D".into())
        }
    );
}

#[cfg(not(windows))]
#[gpui::test]
fn a_portal_press_toggles_the_dictation(cx: &mut TestAppContext) {
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    let rig = rig(cx, silent_session(), None, &portal);
    assert_eq!(
        rig.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+D".into())
        }
    );
    // Déjà lié : relié seul dans cette session, sans fenêtre ; puis la
    // fenêtre propose une fois les deux nouveaux.
    assert_eq!(
        portal.bound_ids(),
        vec![vec!["dicter"], vec!["dicter", "lire", "lecteur"]]
    );
    assert_eq!(portal.chosen(), 1);
    portal.press();
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);
}

#[cfg(not(windows))]
#[gpui::test]
fn with_the_portal_on_x11_escape_still_uses_the_grab(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    let rig = rig(cx, silent_session(), Some(&grabber), &portal);
    assert!(
        matches!(rig.state(cx), ShortcutState::Portal { .. }),
        "le portail d'abord"
    );
    assert!(
        grabber.active().is_empty(),
        "le bureau garde la combinaison"
    );
    rig.set_active(true, cx);
    assert_eq!(grabber.active(), vec![Hotkey::escape()]);
    grabber.press(Hotkey::escape());
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Cancel]);
    rig.set_active(false, cx);
    assert!(grabber.active().is_empty());
}

#[cfg(not(windows))]
#[gpui::test]
fn a_failed_portal_falls_back_to_the_command(cx: &mut TestAppContext) {
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    let rig = rig(cx, silent_session(), None, &portal);
    assert!(matches!(rig.state(cx), ShortcutState::Portal { .. }));
    portal.fail("le portail est parti");
    cx.run_until_parked();
    assert_eq!(rig.state(cx), ShortcutState::Command);
    // Plus rien ne vient du portail parti.
    portal.press();
    cx.run_until_parked();
    assert!(rig.got().is_empty());
}

/// Sous X11, un portail qui tombe laisse la prise directe : la
/// combinaison des réglages est prise, la commande n'est pas nécessaire.
#[cfg(not(windows))]
#[gpui::test]
fn a_failed_portal_on_x11_falls_back_to_the_grab(cx: &mut TestAppContext) {
    let grabber = FakeGrabber::new();
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    let rig = rig(cx, silent_session(), Some(&grabber), &portal);
    assert!(matches!(rig.state(cx), ShortcutState::Portal { .. }));
    assert!(grabber.active().is_empty());
    portal.fail("le portail est parti");
    cx.run_until_parked();
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: None
        }
    );
    assert_eq!(grabber.active(), three(ctrl_alt_d()));
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);
}

#[gpui::test]
fn without_portal_nor_grab_the_command_remains(cx: &mut TestAppContext) {
    let portal = FakePortal::absent();
    let rig = rig(cx, silent_session(), None, &portal);
    assert_eq!(rig.state(cx), ShortcutState::Command);
    rig.set_active(true, cx);
    assert_eq!(rig.state(cx), ShortcutState::Command);
}

/// Sous Hyprland, le service déclare toujours le raccourci au portail
/// (c'est ce qui le fait paraître dans `hyprctl globalshortcuts`), et la
/// ligne « Dicter » reçoit la liaison à ajouter, dans la syntaxe de la
/// config, pour la combinaison des réglages.
#[cfg(not(windows))]
#[gpui::test]
fn under_hyprland_the_portal_still_binds_and_the_line_follows_the_combo(cx: &mut TestAppContext) {
    let session = silent_session();
    let patch = SettingsPatch {
        dictation_shortcut: Some("Super+Shift+F5".into()),
        ..Default::default()
    };
    session
        .post(move |r| r.update_settings(&patch, Instant::now()).is_ok())
        .wait();
    let portal = FakePortal::with_trigger(None)
        .lists_session_only()
        .on_hyprland(HyprSyntax::Lua);
    let rig = rig(cx, session, None, &portal);
    // La première proposition part comme ailleurs ; xdph lie sans fenêtre.
    assert_eq!(portal.binds(), 1);
    assert!(matches!(rig.state(cx), ShortcutState::Portal { .. }));
    assert_eq!(
        rig.service
            .read_with(cx, |s, _| s.hyprland_line(Action::Dictate)),
        Some(
            r#"hl.bind("SHIFT + SUPER + F5", hl.dsp.global("org.koumalabs.Dysflow:dicter"))"#
                .into()
        )
    );
    // Les appuis que Hyprland envoie basculent la dictée.
    portal.press();
    cx.run_until_parked();
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);
}

#[cfg(not(windows))]
#[gpui::test]
fn a_classic_hyprland_config_gets_the_bind_line(cx: &mut TestAppContext) {
    let portal = FakePortal::with_trigger(None).on_hyprland(HyprSyntax::Classic);
    let rig = rig(cx, silent_session(), None, &portal);
    assert_eq!(
        rig.service
            .read_with(cx, |s, _| s.hyprland_line(Action::Dictate)),
        Some("bind = CTRL ALT, D, global, org.koumalabs.Dysflow:dicter".into())
    );
    // Le portail tombé : la commande, plus de ligne Hyprland.
    portal.fail("le portail est parti");
    cx.run_until_parked();
    assert_eq!(rig.state(cx), ShortcutState::Command);
    assert_eq!(
        rig.service
            .read_with(cx, |s, _| s.hyprland_line(Action::Dictate)),
        None
    );
}

#[cfg(not(windows))]
#[gpui::test]
fn outside_hyprland_there_is_no_line(cx: &mut TestAppContext) {
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    let rig = rig(cx, silent_session(), None, &portal);
    assert!(matches!(rig.state(cx), ShortcutState::Portal { .. }));
    assert_eq!(
        rig.service
            .read_with(cx, |s, _| s.hyprland_line(Action::Dictate)),
        None
    );
    // Sans portail, même un Hyprland détecté ne donne pas de ligne : rien
    // ne recevrait les appuis.
    let absent = rig_absent_hyprland(cx);
    assert_eq!(absent.state(cx), ShortcutState::Command);
    assert_eq!(
        absent
            .service
            .read_with(cx, |s, _| s.hyprland_line(Action::Dictate)),
        None
    );
}

#[cfg(not(windows))]
fn rig_absent_hyprland(cx: &mut TestAppContext) -> Rig {
    let portal = FakePortal::absent().on_hyprland(HyprSyntax::Classic);
    rig(cx, silent_session(), None, &portal)
}

/// Le service sur un lecteur muet dont les réglages ont reçu `patch` (une
/// config écrite à la main, ou celle d'une version précédente).
fn session_with(patch: SettingsPatch) -> Arc<Session> {
    let session = silent_session();
    session
        .post(move |r| r.update_settings(&patch, Instant::now()).is_ok())
        .wait();
    session
}

/// Le portail porte les trois raccourcis dans une seule session : un seul
/// `BindShortcuts`, une seule fenêtre, et chaque ligne dit son déclencheur.
#[cfg(not(windows))]
#[gpui::test]
fn the_three_shortcuts_go_through_the_portal(cx: &mut TestAppContext) {
    let portal = FakePortal::with_trigger(None);
    let rig = rig(cx, silent_session(), None, &portal);
    assert_eq!(portal.chosen(), 1);
    assert_eq!(portal.bound_ids(), vec![vec!["dicter", "lire", "lecteur"]]);
    for action in Action::ALL {
        assert_eq!(
            rig.state_of(action, cx),
            ShortcutState::Portal {
                trigger: Some(action.default_combo().to_string())
            }
        );
    }
    assert!(rig.settings().dictation_shortcut_bound);
    // Un appui sur « lire » émet sa seule action ; la dictée ne bouge pas.
    portal.activate(Action::ReadSelection);
    cx.run_until_parked();
    assert_eq!(rig.actions(), vec![Action::ReadSelection]);
    assert!(rig.got().is_empty());
    portal.activate(Action::ToggleReader);
    portal.press();
    cx.run_until_parked();
    assert_eq!(
        rig.actions(),
        vec![Action::ReadSelection, Action::ToggleReader, Action::Dictate]
    );
    assert_eq!(rig.got(), vec![DictationRequest::Toggle]);
}

/// Une config d'une version précédente : « dicter » déjà proposé et
/// accepté. Au lancement, « dicter » est relié seul, sans fenêtre ; puis
/// « lire » et « lecteur » sont proposés une fois. La fenêtre fermée : la
/// dictée reste active, et au lancement suivant ni fenêtre ni nouvelle
/// proposition.
#[cfg(not(windows))]
#[gpui::test]
fn an_earlier_bound_dictation_comes_back_and_the_new_ones_are_offered_once(
    cx: &mut TestAppContext,
) {
    let scratch = Scratch::new("portal-upgrade");
    let config = scratch.0.join("config.toml");
    std::fs::write(
        &config,
        "[app]\ndictation_shortcut_offered = true\ndictation_shortcut_bound = true\n",
    )
    .expect("config.toml écrite");
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+K"));
    portal.choose_gives(None);

    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(
        portal.bound_ids(),
        vec![vec!["dicter"], vec!["dicter", "lire", "lecteur"]],
        "le lien de la dictée seule, puis la proposition des deux nouveaux"
    );
    assert_eq!(portal.windows(), 1, "la seule fenêtre : la proposition");
    assert_eq!(
        first.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+K".into())
        }
    );
    for action in [Action::ReadSelection, Action::ToggleReader] {
        assert_eq!(
            first.state_of(action, cx),
            ShortcutState::Portal { trigger: None }
        );
    }
    portal.press();
    cx.run_until_parked();
    assert_eq!(first.got(), vec![DictationRequest::Toggle], "la dictée vit");
    let settings = first.settings();
    assert!(settings.dictation_shortcut_bound);
    assert!(settings.read_shortcut_offered && !settings.read_shortcut_bound);
    assert!(settings.reader_shortcut_offered && !settings.reader_shortcut_bound);
    drop(first);
    cx.run_until_parked();

    let second = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.binds(), 3, "le seul lien de la dictée");
    assert_eq!(portal.bound_ids()[2], vec!["dicter"]);
    assert_eq!((portal.windows(), portal.chosen()), (1, 1));
    portal.press();
    cx.run_until_parked();
    assert_eq!(second.got(), vec![DictationRequest::Toggle]);
}

/// Le bouton de la ligne « lire », pas encore liée : un `BindShortcuts`
/// (qui garde la dictée déjà liée), pas `configure_shortcuts`. Une fois
/// liée, le même bouton ouvre la configuration.
#[cfg(not(windows))]
#[gpui::test]
fn the_button_of_an_unbound_line_binds_it(cx: &mut TestAppContext) {
    let session = session_with(SettingsPatch {
        dictation_shortcut_offered: Some(true),
        dictation_shortcut_bound: Some(true),
        read_shortcut_offered: Some(true),
        reader_shortcut_offered: Some(true),
        ..Default::default()
    });
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    let rig = rig(cx, session, None, &portal);
    assert_eq!(portal.bound_ids(), vec![vec!["dicter"]]);
    assert_eq!(
        rig.state_of(Action::ReadSelection, cx),
        ShortcutState::Portal { trigger: None }
    );
    rig.service
        .update(cx, |s, cx| s.choose(Action::ReadSelection, cx));
    cx.run_until_parked();
    assert_eq!(portal.configured(), 0, "pas de configuration");
    assert_eq!(
        portal.bound_ids(),
        vec![vec!["dicter"], vec!["dicter", "lire"]]
    );
    assert_eq!(
        rig.state_of(Action::ReadSelection, cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+Space".into())
        }
    );
    assert!(rig.settings().read_shortcut_bound);
    portal.activate(Action::ReadSelection);
    cx.run_until_parked();
    assert_eq!(rig.actions(), vec![Action::ReadSelection]);
    // Liée : le bouton la configure.
    rig.service
        .update(cx, |s, cx| s.choose(Action::ReadSelection, cx));
    cx.run_until_parked();
    assert_eq!(portal.configured(), 1);
    assert_eq!(portal.binds(), 2);
}

/// Un lien du lancement annulé (le bureau avait oublié la dictée, sa
/// fenêtre fermée) : la ligne dit « rien de lié », et au lancement
/// suivant, ni lien ni fenêtre, même si le bureau la liste encore.
#[cfg(not(windows))]
#[gpui::test]
fn a_cancelled_rebind_leaves_the_line_unbound_without_a_loop(cx: &mut TestAppContext) {
    let scratch = Scratch::new("portal-rebind-cancelled");
    let config = scratch.0.join("config.toml");
    std::fs::write(
        &config,
        "[app]\ndictation_shortcut_offered = true\ndictation_shortcut_bound = true\n\
         read_shortcut_offered = true\nreader_shortcut_offered = true\n",
    )
    .expect("config.toml écrite");
    // Le bureau ne connaît plus la dictée : son lien ouvre sa fenêtre,
    // fermée.
    let portal = FakePortal::with_trigger(None);
    portal.choose_gives(None);
    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.bound_ids(), vec![vec!["dicter"]]);
    assert_eq!(first.state(cx), ShortcutState::Portal { trigger: None });
    assert!(!first.settings().dictation_shortcut_bound);
    drop(first);
    cx.run_until_parked();

    // Le bureau la liste de nouveau (gardée d'avant, inactive) : rien ne
    // part de soi-même, et la ligne ne montre pas un raccourci inactif.
    let listed = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    let second = rig(cx, launch_on(config.clone()), None, &listed);
    assert_eq!((listed.binds(), listed.windows()), (0, 0));
    assert_eq!(second.state(cx), ShortcutState::Portal { trigger: None });
}

/// Une erreur du portail sur le lien du lancement (D-Bus, pas une fenêtre
/// fermée) : la ligne ne montre rien de lié pour cette session, mais rien
/// n'est oublié ; le lancement suivant relie, sans fenêtre.
#[cfg(not(windows))]
#[gpui::test]
fn a_rebind_error_is_retried_at_the_next_launch(cx: &mut TestAppContext) {
    let scratch = Scratch::new("portal-rebind-error");
    let config = scratch.0.join("config.toml");
    std::fs::write(
        &config,
        "[app]\ndictation_shortcut_offered = true\ndictation_shortcut_bound = true\n\
         read_shortcut_offered = true\nreader_shortcut_offered = true\n",
    )
    .expect("config.toml écrite");
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
    portal.fail_rebind();
    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.bound_ids(), vec![vec!["dicter"]]);
    assert_eq!(first.state(cx), ShortcutState::Portal { trigger: None });
    let settings = first.settings();
    assert!(settings.dictation_shortcut_bound, "rien n'est oublié");
    assert!(settings.dictation_shortcut_offered);
    drop(first);
    cx.run_until_parked();

    let second = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.bound_ids(), vec![vec!["dicter"], vec!["dicter"]]);
    assert_eq!((portal.windows(), portal.chosen()), (0, 0), "sans fenêtre");
    assert_eq!(
        second.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+D".into())
        }
    );
    portal.press();
    cx.run_until_parked();
    assert_eq!(second.got(), vec![DictationRequest::Toggle]);
}

/// Une config d'une version précédente, la proposition de « lire » et
/// « lecteur » en erreur (le bureau refuse un second `BindShortcuts` dans la
/// session) : la dictée reste liée, les deux nouveaux ne sont pas marqués
/// proposés, et le lancement suivant les propose, une fois.
#[cfg(not(windows))]
#[gpui::test]
fn an_offer_error_is_offered_again_once_at_the_next_launch(cx: &mut TestAppContext) {
    let scratch = Scratch::new("portal-offer-error");
    let config = scratch.0.join("config.toml");
    std::fs::write(
        &config,
        "[app]\ndictation_shortcut_offered = true\ndictation_shortcut_bound = true\n",
    )
    .expect("config.toml écrite");
    let portal = FakePortal::with_trigger(Some("Ctrl+Alt+K"));
    portal.fail_choose();
    let first = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(
        portal.bound_ids(),
        vec![vec!["dicter"], vec!["dicter", "lire", "lecteur"]]
    );
    assert_eq!(
        first.state(cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+K".into())
        }
    );
    for action in [Action::ReadSelection, Action::ToggleReader] {
        assert_eq!(
            first.state_of(action, cx),
            ShortcutState::Portal { trigger: None }
        );
    }
    portal.press();
    cx.run_until_parked();
    assert_eq!(first.got(), vec![DictationRequest::Toggle], "la dictée vit");
    let settings = first.settings();
    assert!(settings.dictation_shortcut_bound);
    assert!(!settings.read_shortcut_offered && !settings.read_shortcut_bound);
    assert!(!settings.reader_shortcut_offered && !settings.reader_shortcut_bound);
    drop(first);
    cx.run_until_parked();

    let second = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.chosen(), 1, "proposés de nouveau");
    assert_eq!(portal.bound_ids()[3], vec!["dicter", "lire", "lecteur"]);
    assert_eq!(
        second.state_of(Action::ReadSelection, cx),
        ShortcutState::Portal {
            trigger: Some("Ctrl+Alt+Space".into())
        }
    );
    assert!(second.settings().read_shortcut_offered);
    drop(second);
    cx.run_until_parked();

    let third = rig(cx, launch_on(config.clone()), None, &portal);
    assert_eq!(portal.chosen(), 1, "une fois");
    assert_eq!(portal.bound_ids()[4], vec!["dicter", "lire", "lecteur"]);
    drop(third);
    cx.run_until_parked();
}

/// Sous Hyprland : une ligne par action, la même forme, l'identifiant de
/// l'action.
#[cfg(not(windows))]
#[gpui::test]
fn under_hyprland_each_action_gets_its_line(cx: &mut TestAppContext) {
    let portal = FakePortal::with_trigger(None)
        .lists_session_only()
        .on_hyprland(HyprSyntax::Classic);
    let rig = rig(cx, silent_session(), None, &portal);
    let line = |action| rig.service.read_with(cx, |s, _| s.hyprland_line(action));
    assert_eq!(
        line(Action::ReadSelection),
        Some("bind = CTRL ALT, SPACE, global, org.koumalabs.Dysflow:lire".into())
    );
    assert_eq!(
        line(Action::ToggleReader),
        Some("bind = CTRL ALT, S, global, org.koumalabs.Dysflow:lecteur".into())
    );
    assert_eq!(
        line(Action::Dictate),
        Some("bind = CTRL ALT, D, global, org.koumalabs.Dysflow:dicter".into())
    );
}

/// Une config écrite à la main : « lire » sur la combinaison de la dictée.
/// La dictée la tient, « lire » dit le doublon ; la combinaison n'est tenue
/// qu'une fois.
#[gpui::test]
fn a_duplicate_written_by_hand_is_refused_at_launch(cx: &mut TestAppContext) {
    let session = session_with(SettingsPatch {
        read_shortcut: Some("Ctrl+Alt+D".into()),
        ..Default::default()
    });
    let grabber = FakeGrabber::new();
    let rig = rig(cx, session, Some(&grabber), &FakePortal::absent());
    assert_eq!(
        rig.state_of(Action::ReadSelection, cx),
        ShortcutState::Grab {
            combo: ctrl_alt_d(),
            error: Some(ShortcutError::Duplicate(Action::Dictate))
        }
    );
    assert_eq!(grabber.active(), vec![ctrl_alt_d(), combo("Ctrl+Alt+S")]);
    grabber.press(ctrl_alt_d());
    cx.run_until_parked();
    assert_eq!(rig.actions(), vec![Action::Dictate]);
}

/// La même combinaison écrite à la main pour la dictée et « lire » ; la
/// dictée refusée (une autre app la tenait), « lire » la reprend ensuite :
/// un appui va à la ligne qui tient la prise, pas à la dictée.
#[gpui::test]
fn a_press_goes_to_the_line_that_holds_the_grab(cx: &mut TestAppContext) {
    let x = combo("Ctrl+Alt+J");
    let session = session_with(SettingsPatch {
        dictation_shortcut: Some(x.to_string()),
        read_shortcut: Some(x.to_string()),
        ..Default::default()
    });
    let grabber = FakeGrabber::new();
    grabber.take(x);
    let rig = rig(cx, session, Some(&grabber), &FakePortal::absent());
    // La reprise : la dictée épuise ses essais (Ruling 6), puis l'autre app
    // rend la combinaison pendant ceux de « lire ».
    rig.service.update(cx, |s, cx| s.resume(cx));
    cx.run_until_parked();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
    grabber.give_back(x);
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert_eq!(
        rig.state(cx),
        ShortcutState::Grab {
            combo: x,
            error: Some(ShortcutError::Taken)
        }
    );
    assert_eq!(
        rig.state_of(Action::ReadSelection, cx),
        ShortcutState::Grab {
            combo: x,
            error: None
        }
    );
    assert_eq!(grabber.active(), vec![combo("Ctrl+Alt+S"), x]);
    grabber.press(x);
    cx.run_until_parked();
    assert_eq!(rig.actions(), vec![Action::ReadSelection]);
    assert!(rig.got().is_empty(), "aucune bascule de la dictée");
}
