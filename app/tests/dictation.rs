//! La dictée de bout en bout, en headless : le contrôleur sur la plateforme
//! de test de GPUI (aucune fenêtre réelle, aucun focus pris), le moteur
//! factice (`FakeEngine`), un micro factice qui pousse un tampon fixe de
//! zéros, le presse-papiers de la plateforme de test, un vrai lecteur muet.
//! Aucun son, aucun micro, aucun téléchargement.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dysflow::i18n::{set_ui_lang, UiLang};
use dysflow::models::Download;
use dysflow::reader::build::silent_reader;
use dysflow::reader::command::Command;
use dysflow::reader::handle::{ReaderHandle, Request};
use dysflow::stt::dictation::Event;
use dysflow_app::dictation::controller::{
    clipboard_reachable, DictationController, PillPlatform, DELIVERY_LIMIT,
};
use dysflow_app::dictation::deliver::{Deliverer, Delivery, FakeDeliverer};
use dysflow_app::dictation::engine::{DictationEngine, FakeEngine, ModelState};
use dysflow_app::dictation::flow::Phase;
use dysflow_app::dictation::mic::{Capture, MicError, MicErrorSink, MicSink, Microphone};
use dysflow_app::dictation::pill::PillEvent;
use dysflow_app::dictation::{window, DictationRequest, DictationRequests};
use dysflow_app::session::Session;
use gpui::{AppContext, EmptyView, Entity, TestAppContext};

/// Le micro factice : chaque ouverture pousse un tampon fixe de zéros (un
/// dixième de seconde à 16 kHz), compte les écoutes ouvertes, et garde le
/// rappel des pannes pour qu'un essai débranche le micro.
#[derive(Default)]
struct ZeroMic {
    opened: Arc<AtomicUsize>,
    live: Arc<AtomicUsize>,
    on_error: Mutex<Option<MicErrorSink>>,
    /// Un micro coupé par le système : deux secondes de zéros exacts à
    /// l'ouverture, au lieu d'un dixième.
    muted: std::sync::atomic::AtomicBool,
}

struct ZeroCapture(Arc<AtomicUsize>);

impl Capture for ZeroCapture {}

impl Drop for ZeroCapture {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Microphone for ZeroMic {
    fn open(
        &self,
        _device: &str,
        mut sink: MicSink,
        on_error: MicErrorSink,
    ) -> Result<Box<dyn Capture>, MicError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.live.fetch_add(1, Ordering::SeqCst);
        if self.muted.load(Ordering::SeqCst) {
            sink(&vec![0.0; 32_000]);
        } else {
            sink(&[0.0; 1600]);
        }
        *self.on_error.lock().unwrap() = Some(on_error);
        Ok(Box::new(ZeroCapture(self.live.clone())))
    }

    fn devices(&self) -> Vec<String> {
        Vec::new()
    }
}

impl ZeroMic {
    fn live(&self) -> usize {
        self.live.load(Ordering::SeqCst)
    }

    /// Le micro tombe en pleine dictée.
    fn unplug(&self) {
        if let Some(on_error) = self.on_error.lock().unwrap().as_ref() {
            on_error(MicError::NoDevice);
        }
    }
}

struct Rig {
    controller: Entity<DictationController>,
    requests: Entity<DictationRequests>,
    engine: Arc<FakeEngine>,
    mic: Arc<ZeroMic>,
    session: Arc<Session>,
    /// Les ouvertures de la pilule.
    opened: Rc<Cell<usize>>,
}

fn silent_session() -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(silent_reader)))
}

/// Un moteur qui dit « prêt », puis « Bonjour », et rend « Bonjour ».
fn speaking_engine() -> Arc<FakeEngine> {
    let engine = FakeEngine::new(ModelState::Installed);
    engine.script(
        vec![
            Event::Ready,
            Event::Partial {
                committed: "Bonjour".into(),
                pending: String::new(),
            },
        ],
        "Bonjour",
    );
    Arc::new(engine)
}

fn rig_with(
    cx: &mut TestAppContext,
    session: Arc<Session>,
    engine: Arc<FakeEngine>,
    clipboard: bool,
) -> Rig {
    rig_full(cx, session, engine, clipboard, true, None, || None)
}

/// `pill_opens` faux : l'ouverture de la pilule échoue (le compositeur la
/// refuse).
fn rig_full(
    cx: &mut TestAppContext,
    session: Arc<Session>,
    engine: Arc<FakeEngine>,
    clipboard: bool,
    pill_opens: bool,
    deliverer: Option<Arc<dyn Deliverer>>,
    foreground_own: fn() -> Option<bool>,
) -> Rig {
    set_ui_lang(UiLang::Fr);
    // Le moteur factice livre ses événements depuis son propre fil, comme le
    // vrai : le canal réveille la tâche du contrôleur hors du fil du test.
    // L'ordonnanceur de test le refuse par défaut (« not deterministic ») ;
    // `allow_parking` l'accepte, pour ces seuls essais où un fil réel
    // participe (la doc de GPUI : un mélange d'asynchrone déterministe et
    // non déterministe, comme des E/S).
    cx.executor().allow_parking();
    cx.update(gpui_component::init);
    let mic = Arc::new(ZeroMic::default());
    let opened = Rc::new(Cell::new(0));
    let counted = Rc::clone(&opened);
    let platform = PillPlatform {
        clipboard_reachable: clipboard,
        deliverer,
        // La vraie ouverture, sur la plateforme de test : aucune fenêtre réelle.
        open: Box::new(move |cx| {
            counted.set(counted.get() + 1);
            if pill_opens {
                window::open(cx)
            } else {
                Err("refusée par le compositeur".into())
            }
        }),
        // Jamais le vrai premier plan de la machine qui fait les essais.
        foreground_own,
    };
    let requests = cx.new(|_| DictationRequests::new());
    let (given_requests, given_session) = (requests.clone(), Arc::clone(&session));
    let (given_engine, given_mic) = (Arc::clone(&engine), Arc::clone(&mic));
    let controller = cx.new(|cx| {
        DictationController::new(
            given_requests,
            given_session,
            given_engine,
            given_mic,
            platform,
            cx,
        )
    });
    Rig {
        controller,
        requests,
        engine,
        mic,
        session,
        opened,
    }
}

fn rig(cx: &mut TestAppContext, clipboard: bool) -> Rig {
    rig_with(cx, silent_session(), speaking_engine(), clipboard)
}

/// Wayland (presse-papiers hors de portée), avec un moyen de saisie.
fn rig_delivering(cx: &mut TestAppContext, deliverer: &Arc<FakeDeliverer>) -> Rig {
    rig_delivering_with(cx, deliverer, || None)
}

/// Comme `rig_delivering`, avec la réponse du système sur le premier plan.
fn rig_delivering_with(
    cx: &mut TestAppContext,
    deliverer: &Arc<FakeDeliverer>,
    foreground_own: fn() -> Option<bool>,
) -> Rig {
    let deliverer: Arc<dyn Deliverer> = deliverer.clone();
    rig_full(
        cx,
        silent_session(),
        speaking_engine(),
        false,
        true,
        Some(deliverer),
        foreground_own,
    )
}

impl Rig {
    fn press(&self, cx: &mut TestAppContext) {
        self.request(DictationRequest::Toggle, cx);
    }

    fn request(&self, r: DictationRequest, cx: &mut TestAppContext) {
        self.requests.update(cx, |d, cx| {
            d.request(r, cx);
        });
        cx.run_until_parked();
    }

    fn phase(&self, cx: &mut TestAppContext) -> Phase {
        self.controller.read_with(cx, |c, _| c.phase().clone())
    }

    fn active(&self, cx: &mut TestAppContext) -> bool {
        self.requests.read_with(cx, |d, _| d.active())
    }

    /// Le temps de l'exécuteur avance par pas de 50 ms (minuteries, sonde
    /// du téléchargement), et les fils du moteur factice ont le temps réel
    /// de livrer, jusqu'à `ok` ; cinq secondes réelles au plus.
    fn settle(
        &self,
        cx: &mut TestAppContext,
        what: &str,
        ok: impl Fn(&Rig, &mut TestAppContext) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            cx.run_until_parked();
            if ok(self, cx) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{what} : jamais arrivé ({:?})",
                self.phase(cx)
            );
            std::thread::sleep(Duration::from_millis(1));
            cx.executor().advance_clock(Duration::from_millis(50));
        }
    }

    fn listening(&self, cx: &mut TestAppContext) {
        self.press(cx);
        self.settle(cx, "l'écoute", |r, cx| {
            r.phase(cx) == Phase::Listening && r.mic.live() == 1
        });
    }
}

fn clipboard(cx: &mut TestAppContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

#[gpui::test]
fn a_dictate_order_opens_the_pill_and_listens(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    assert!(
        rig.requests.read_with(cx, |d, _| d.available()),
        "le moteur sait dicter : la dictée est disponible"
    );
    assert!(cx.windows().is_empty());
    rig.listening(cx);
    assert_eq!(rig.opened.get(), 1, "une pilule");
    assert_eq!(cx.windows().len(), 1);
    assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 1, "le micro écoute");
    assert_eq!(rig.engine.pushed(), 1600, "son tampon va au moteur");
    let pill = rig
        .controller
        .read_with(cx, |c, _| c.pill())
        .expect("la pilule");
    // Le texte s'écrit lettre à lettre, image après image.
    let shown = cx.windows()[0];
    rig.settle(cx, "le texte dans la pilule", |_, cx| {
        let _ = cx.update_window(shown, |_, window, cx| window.draw(cx).clear(cx));
        pill.read_with(cx, |p, _| p.line().text == "Bonjour")
    });
    assert_eq!(clipboard(cx), None, "rien n'est copié pendant la dictée");
}

#[gpui::test]
fn the_second_press_copies_the_text_where_the_clipboard_is_reachable(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    rig.listening(cx);
    rig.press(cx);
    assert_eq!(rig.phase(cx), Phase::Finishing);
    assert_eq!(rig.mic.live(), 0, "le micro se ferme au second appui");
    assert_eq!(clipboard(cx), None, "pas avant que la pilule soit partie");
    rig.settle(cx, "le message", |r, cx| {
        matches!(r.phase(cx), Phase::Notice(_))
    });
    assert_eq!(clipboard(cx).as_deref(), Some("Bonjour"));
    assert_eq!(
        rig.phase(cx),
        Phase::Notice("Texte copié : Ctrl+V pour le coller".into())
    );
    assert_eq!(
        rig.requests
            .read_with(cx, |d, _| d.last_dictation().map(str::to_owned)),
        Some("Bonjour".into())
    );
    assert_eq!(
        rig.engine.cancels(),
        0,
        "une dictée finie n'est pas annulée"
    );
}

#[gpui::test]
fn on_wayland_the_text_waits_and_copy_writes_it(cx: &mut TestAppContext) {
    let rig = rig(cx, false);
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "le texte gardé", |r, cx| {
        r.phase(cx) == Phase::Holding("Bonjour".into())
    });
    assert_eq!(
        clipboard(cx),
        None,
        "Wayland : rien sans clic dans la pilule"
    );
    let pill = rig
        .controller
        .read_with(cx, |c, _| c.pill())
        .expect("la pilule ouverte");
    pill.update(cx, |_, cx| cx.emit(PillEvent::Copy));
    cx.run_until_parked();
    assert_eq!(clipboard(cx).as_deref(), Some("Bonjour"));
    assert!(matches!(rig.phase(cx), Phase::Notice(_)));
}

#[gpui::test]
fn on_wayland_copy_last_opens_the_pill_with_the_text(cx: &mut TestAppContext) {
    let rig = rig(cx, false);
    rig.requests.update(cx, |d, cx| {
        d.set_last_dictation(Some("Déjà dit.".into()), cx)
    });
    rig.controller.update(cx, |c, cx| c.copy_last(cx));
    cx.run_until_parked();
    assert_eq!(rig.phase(cx), Phase::Holding("Déjà dit.".into()));
    assert_eq!(cx.windows().len(), 1, "la pilule s'ouvre avec « Copier »");
    assert_eq!(clipboard(cx), None);
    let pill = rig.controller.read_with(cx, |c, _| c.pill()).unwrap();
    pill.update(cx, |_, cx| cx.emit(PillEvent::Copy));
    cx.run_until_parked();
    assert_eq!(clipboard(cx).as_deref(), Some("Déjà dit."));
}

/// Windows : le presse-papiers est à portée de GPUI, mais le moyen de
/// saisie colle quand même le texte dans l'app au premier plan. (Avant, le
/// presse-papiers à portée l'emportait : le texte n'était que copié.)
/// Le micro coupé dans les réglages du système s'ouvre sans erreur mais ne
/// donne que des zéros : la pilule le dit, au lieu d'écouter le vide et de
/// finir sans un mot.
#[gpui::test]
fn a_muted_microphone_is_said_in_the_pill(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    rig.mic.muted.store(true, Ordering::SeqCst);
    rig.press(cx);
    rig.settle(
        cx,
        "le message du micro muet",
        |r, cx| matches!(r.phase(cx), Phase::Failed(m) if m.contains("aucun son")),
    );
    assert!(
        rig.controller.read_with(cx, |c, _| c.pill()).is_some(),
        "la pilule dit le message"
    );
}

#[gpui::test]
fn on_windows_the_dictation_is_pasted_by_the_deliverer(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    let deliverer: Arc<dyn Deliverer> = fake.clone();
    let rig = rig_full(
        cx,
        silent_session(),
        speaking_engine(),
        true,
        true,
        Some(deliverer),
        || Some(false),
    );
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "le collage", |_, _| !fake.pasted().is_empty());
    rig.settle(cx, "la fin, sans pilule", |r, cx| {
        r.phase(cx) == Phase::Hidden && cx.windows().is_empty()
    });
    assert_eq!(fake.pasted(), vec!["Bonjour".to_string()]);
    assert_eq!(clipboard(cx), None, "le moyen de saisie s'en charge");
}

#[gpui::test]
fn under_wayland_the_dictation_is_pasted_by_the_deliverer(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    let rig = rig_delivering(cx, &fake);
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "le collage", |_, _| !fake.pasted().is_empty());
    rig.settle(cx, "la fin, sans pilule", |r, cx| {
        r.phase(cx) == Phase::Hidden && cx.windows().is_empty()
    });
    assert_eq!(fake.pasted(), vec!["Bonjour".to_string()]);
    assert!(fake.copied().is_empty());
    assert_eq!(
        rig.opened.get(),
        1,
        "aucune pilule rouverte après le collage"
    );
    assert!(rig.controller.read_with(cx, |c, _| c.pill()).is_none());
    assert_eq!(clipboard(cx), None, "GPUI n'écrit rien sous Wayland");
    assert_eq!(
        rig.requests
            .read_with(cx, |d, _| d.last_dictation().map(str::to_owned)),
        Some("Bonjour".into())
    );
}

/// Parité Mac (`ownWindow`) : une fenêtre de Dysflow a le clavier, pas de
/// Ctrl+V vers elle-même ; GPUI peut écrire, le texte est copié et dit.
#[gpui::test]
fn when_a_dysflow_window_has_the_keyboard_the_text_is_only_copied(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    let rig = rig_delivering(cx, &fake);
    let reader = cx.add_window(|_, _| EmptyView);
    cx.update_window(reader.into(), |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.active_window()).is_some());
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "le message", |r, cx| {
        matches!(r.phase(cx), Phase::Notice(_))
    });
    assert!(fake.pasted().is_empty(), "pas de collage vers Dysflow");
    assert_eq!(clipboard(cx).as_deref(), Some("Bonjour"));
    assert_eq!(
        rig.phase(cx),
        Phase::Notice("Texte copié : Ctrl+V pour le coller".into())
    );
    assert!(
        rig.controller.read_with(cx, |c, _| c.pill()).is_some(),
        "la pilule dit le message"
    );
}

/// Windows : GPUI dit le lecteur actif (`GetActiveWindow`, la dernière
/// fenêtre active de l'app), mais une autre app est au premier plan. Le
/// texte va chez elle : il est collé, pas seulement copié.
#[gpui::test]
fn another_app_in_the_foreground_gets_the_paste_even_if_a_dysflow_window_looks_active(
    cx: &mut TestAppContext,
) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    let rig = rig_delivering_with(cx, &fake, || Some(false));
    let reader = cx.add_window(|_, _| EmptyView);
    cx.update_window(reader.into(), |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.active_window()).is_some());
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "le collage", |_, _| !fake.pasted().is_empty());
    assert_eq!(fake.pasted(), vec!["Bonjour".to_string()]);
}

#[gpui::test]
fn copy_last_dictation_under_wayland_copies_through_the_deliverer(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    let rig = rig_delivering(cx, &fake);
    rig.requests.update(cx, |d, cx| {
        d.set_last_dictation(Some("Déjà dit.".into()), cx)
    });
    rig.controller.update(cx, |c, cx| c.copy_last(cx));
    rig.settle(cx, "la copie", |_, _| !fake.copied().is_empty());
    cx.run_until_parked();
    assert_eq!(fake.copied(), vec!["Déjà dit.".to_string()]);
    assert!(fake.pasted().is_empty());
    assert!(cx.windows().is_empty(), "pas de pilule");
    assert_eq!(rig.phase(cx), Phase::Hidden);
}

#[gpui::test]
fn copy_last_dictation_under_wayland_falls_back_to_the_pill(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, false);
    let rig = rig_delivering(cx, &fake);
    rig.requests.update(cx, |d, cx| {
        d.set_last_dictation(Some("Déjà dit.".into()), cx)
    });
    rig.controller.update(cx, |c, cx| c.copy_last(cx));
    rig.settle(cx, "la pilule avec « Copier »", |r, cx| {
        r.phase(cx) == Phase::Holding("Déjà dit.".into())
    });
    assert_eq!(fake.copied(), vec!["Déjà dit.".to_string()]);
    assert_eq!(cx.windows().len(), 1);
    assert_eq!(clipboard(cx), None);
}

/// Une copie par le moyen de saisie qui ne répond jamais (compositeur
/// figé) ne laisse pas le texte nulle part : après `DELIVERY_LIMIT`, la
/// pilule le montre avec « Copier ».
#[gpui::test]
fn a_copy_that_never_answers_ends_in_the_pill(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    fake.hold();
    let rig = rig_delivering(cx, &fake);
    rig.requests.update(cx, |d, cx| {
        d.set_last_dictation(Some("Déjà dit.".into()), cx)
    });
    let started = cx.executor().now();
    rig.controller.update(cx, |c, cx| c.copy_last(cx));
    rig.settle(cx, "la pilule avec « Copier »", |r, cx| {
        r.phase(cx) == Phase::Holding("Déjà dit.".into())
    });
    assert!(
        cx.executor().now() - started >= DELIVERY_LIMIT - Duration::from_millis(500),
        "pas avant la limite"
    );
    assert_eq!(fake.copied(), vec!["Déjà dit.".to_string()]);
    assert_eq!(cx.windows().len(), 1);
    // Une réponse tardive n'y change rien.
    fake.release();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(rig.phase(cx), Phase::Holding("Déjà dit.".into()));
    assert_eq!(clipboard(cx), None);
}

/// Ruling 4 : la pilule qui aurait reçu le focus n'est pas « une fenêtre
/// de Dysflow au clavier » : le texte est collé, pas copié par GPUI.
#[gpui::test]
fn an_active_pill_does_not_count_as_a_dysflow_window(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    let rig = rig_delivering(cx, &fake);
    rig.listening(cx);
    let pill = cx.windows()[0];
    rig.press(cx);
    assert_eq!(rig.phase(cx), Phase::Finishing, "avant la fin de CLOSING");
    cx.update_window(pill, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.active_window()), Some(pill));
    rig.settle(cx, "la fin", |r, cx| {
        r.phase(cx) == Phase::Hidden && cx.windows().is_empty()
    });
    assert_eq!(fake.pasted(), vec!["Bonjour".to_string()]);
    assert_eq!(clipboard(cx), None, "rien d'écrit par GPUI");
}

/// Un moyen de saisie qui ne répond jamais ne garde pas la dictée en
/// remise : après `DELIVERY_LIMIT`, la pilule montre le texte avec
/// « Copier », et Échap suit les règles de `Holding`.
#[gpui::test]
fn a_delivery_that_never_answers_ends_in_the_pill(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    fake.hold();
    let rig = rig_delivering(cx, &fake);
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "la remise", |r, cx| r.phase(cx) == Phase::Delivering);
    let started = cx.executor().now();
    rig.settle(cx, "le texte gardé", |r, cx| {
        r.phase(cx) == Phase::Holding("Bonjour".into())
    });
    assert!(
        cx.executor().now() - started >= DELIVERY_LIMIT - Duration::from_millis(500),
        "pas avant la limite"
    );
    assert_eq!(fake.pasted(), vec!["Bonjour".to_string()]);
    assert_eq!(cx.windows().len(), 1, "la pilule avec « Copier »");
    assert!(rig.active(cx), "Holding : la pilule est là, Échap la ferme");
    // Une réponse tardive n'y change rien.
    fake.release();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(rig.phase(cx), Phase::Holding("Bonjour".into()));
    // Échap ferme la pilule, comme pour tout texte gardé.
    rig.request(DictationRequest::Cancel, cx);
    assert_eq!(rig.phase(cx), Phase::Hidden);
    rig.settle(cx, "Échap rendu", |r, cx| {
        !r.active(cx) && cx.windows().is_empty()
    });
    assert_eq!(clipboard(cx), None);
}

/// « Copier la dernière dictée » pendant une remise ne fait rien : il ne
/// doit pas croiser la remise du presse-papiers du vrai moyen de saisie.
#[gpui::test]
fn copy_last_while_delivering_does_nothing(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    fake.hold();
    let rig = rig_delivering(cx, &fake);
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "la remise", |r, cx| r.phase(cx) == Phase::Delivering);
    rig.controller.update(cx, |c, cx| c.copy_last(cx));
    cx.run_until_parked();
    assert!(fake.copied().is_empty(), "aucune copie pendant la remise");
    assert_eq!(rig.phase(cx), Phase::Delivering);
    fake.release();
    rig.settle(cx, "la fin", |r, cx| r.phase(cx) == Phase::Hidden);
    assert!(fake.copied().is_empty());
}

/// La touche Échap reste prise tant que le texte n'est pas remis, puis est
/// rendue.
#[gpui::test]
fn escape_is_released_once_the_text_is_delivered(cx: &mut TestAppContext) {
    let fake = FakeDeliverer::new(Delivery::Pasted, true);
    fake.hold();
    let rig = rig_delivering(cx, &fake);
    rig.listening(cx);
    rig.press(cx);
    rig.settle(cx, "la remise", |r, cx| {
        r.phase(cx) == Phase::Delivering && cx.windows().is_empty()
    });
    assert_eq!(fake.pasted(), vec!["Bonjour".to_string()]);
    assert!(rig.active(cx), "Échap reste pris pendant la remise");
    // Un appui ou Échap pendant la remise ne change rien.
    rig.press(cx);
    rig.request(DictationRequest::Cancel, cx);
    assert_eq!(rig.phase(cx), Phase::Delivering);
    assert_eq!(rig.opened.get(), 1);
    fake.release();
    rig.settle(cx, "Échap rendu", |r, cx| !r.active(cx));
    assert_eq!(rig.phase(cx), Phase::Hidden);
    assert_eq!(fake.pasted().len(), 1);
}

#[gpui::test]
fn elsewhere_copy_last_writes_the_clipboard_at_once(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    rig.requests.update(cx, |d, cx| {
        d.set_last_dictation(Some("Déjà dit.".into()), cx)
    });
    rig.controller.update(cx, |c, cx| c.copy_last(cx));
    cx.run_until_parked();
    assert_eq!(clipboard(cx).as_deref(), Some("Déjà dit."));
    assert!(cx.windows().is_empty(), "copier n'ouvre rien");
    assert_eq!(rig.phase(cx), Phase::Hidden);
}

/// Un dossier temporaire propre au test, retiré à la fin.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dysflow-app-dictation-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dossier temporaire");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static INSTALLS: AtomicUsize = AtomicUsize::new(0);

#[gpui::test]
fn a_missing_model_downloads_through_the_reader(cx: &mut TestAppContext) {
    let scratch = Scratch::new("download");
    let config = scratch.0.join("config.toml");
    // Un lecteur qui écrit sur disque (sinon il ne télécharge rien), dans
    // le dossier du test ; le téléchargement est factice et déjà fini :
    // jamais le réseau.
    let session = Arc::new(Session::new(ReaderHandle::spawn(move || {
        let mut reader = silent_reader();
        reader.set_persistent(true);
        reader.set_config_path(Some(config));
        reader.set_download_start(|package| {
            INSTALLS.fetch_add(1, Ordering::SeqCst);
            Ok(Download::fake(package, true))
        });
        reader
    })));
    let engine = speaking_engine();
    engine.set_state(ModelState::Missing);
    let rig = rig_with(cx, session, engine, true);
    rig.press(cx);
    if cfg!(feature = "dictation") {
        rig.settle(cx, "la demande au lecteur", |_, _| {
            INSTALLS.load(Ordering::SeqCst) == 1
        });
        assert!(matches!(
            rig.phase(cx),
            Phase::Preparing { download: Some(_) }
        ));
        assert_eq!(
            rig.mic.opened.load(Ordering::SeqCst),
            0,
            "pas de micro avant le modèle"
        );
        // Le téléchargement fini a quitté l'instantané ; le modèle est là.
        rig.engine.set_state(ModelState::Installed);
        rig.settle(cx, "l'écoute après l'installation", |r, cx| {
            r.phase(cx) == Phase::Listening
        });
        assert_eq!(
            INSTALLS.load(Ordering::SeqCst),
            1,
            "install_voice demandé une fois"
        );
    } else {
        // Sans la feature, le lecteur ne connaît pas Parakeet : sa réponse
        // (le refus) vient bien de lui, et se montre dans la pilule.
        rig.settle(cx, "le refus du lecteur", |r, cx| {
            matches!(r.phase(cx), Phase::Failed(_))
        });
        let Phase::Failed(message) = rig.phase(cx) else {
            unreachable!()
        };
        assert!(message.contains("parakeet_tdt_v3_int8"), "{message}");
        assert_eq!(INSTALLS.load(Ordering::SeqCst), 0);
    }
    assert!(rig.session.snapshot().download.is_none());
}

static CHOSEN_INSTALLS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Le modèle choisi manque : c'est lui qui se télécharge, jamais Parakeet
/// à sa place, et la dictée n'écoute pas avant lui.
#[gpui::test]
fn a_missing_chosen_model_downloads_that_model(cx: &mut TestAppContext) {
    let scratch = Scratch::new("download-chosen");
    let config = scratch.0.join("config.toml");
    let session = Arc::new(Session::new(ReaderHandle::spawn(move || {
        let mut reader = silent_reader();
        reader.set_persistent(true);
        reader.set_config_path(Some(config));
        reader.set_download_start(|package| {
            CHOSEN_INSTALLS.lock().unwrap().push(package.id);
            Ok(Download::fake(package, false))
        });
        reader
    })));
    let engine = speaking_engine();
    engine.set_model("whisper_small_int8");
    engine.set_state(ModelState::Missing);
    let rig = rig_with(cx, session, engine, true);
    rig.press(cx);
    if cfg!(feature = "dictation") {
        rig.settle(cx, "la demande au lecteur", |_, _| {
            !CHOSEN_INSTALLS.lock().unwrap().is_empty()
        });
        assert_eq!(*CHOSEN_INSTALLS.lock().unwrap(), ["whisper_small_int8"]);
        rig.settle(cx, "la progression suivie", |r, cx| {
            matches!(r.phase(cx), Phase::Preparing { download: Some(_) })
        });
    } else {
        // Sans la feature, le lecteur ne connaît pas Whisper : il refuse,
        // et son refus nomme le modèle choisi.
        rig.settle(cx, "le refus du lecteur", |r, cx| {
            matches!(r.phase(cx), Phase::Failed(_))
        });
        let Phase::Failed(message) = rig.phase(cx) else {
            unreachable!()
        };
        assert!(message.contains("whisper_small_int8"), "{message}");
        assert!(CHOSEN_INSTALLS.lock().unwrap().is_empty());
    }
    assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0, "pas de micro");
}

static GONE_INSTALLS: AtomicUsize = AtomicUsize::new(0);

/// Ruling 16 (I6) : un téléchargement sorti de l'instantané sans échec, le
/// modèle toujours absent, finit en échec au lieu d'une sonde sans fin.
#[gpui::test]
fn a_download_that_ends_without_the_model_fails(cx: &mut TestAppContext) {
    if !cfg!(feature = "dictation") {
        // Sans la feature, le lecteur ne télécharge pas Parakeet.
        return;
    }
    let scratch = Scratch::new("download-gone");
    let config = scratch.0.join("config.toml");
    let session = Arc::new(Session::new(ReaderHandle::spawn(move || {
        let mut reader = silent_reader();
        reader.set_persistent(true);
        reader.set_config_path(Some(config));
        reader.set_download_start(|package| {
            GONE_INSTALLS.fetch_add(1, Ordering::SeqCst);
            Ok(Download::fake(package, true))
        });
        reader
    })));
    let engine = speaking_engine();
    // Le modèle reste absent malgré le téléchargement fini.
    engine.set_state(ModelState::Missing);
    let rig = rig_with(cx, session, engine, true);
    rig.press(cx);
    rig.settle(cx, "l'échec de l'installation", |r, cx| {
        matches!(r.phase(cx), Phase::Failed(_))
    });
    let Phase::Failed(message) = rig.phase(cx) else {
        unreachable!()
    };
    assert!(
        message.starts_with("Le modèle de dictée n'a pas pu s'installer"),
        "{message}"
    );
    assert_eq!(GONE_INSTALLS.load(Ordering::SeqCst), 1);
    assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0);
}

static RUNNING_INSTALLS: AtomicUsize = AtomicUsize::new(0);

/// Ruling 14 : un second appui pendant le téléchargement annule la dictée,
/// pas le téléchargement ; la dictée suivante le suit sans le relancer.
#[gpui::test]
fn a_cancelled_dictation_leaves_the_download_running_for_the_next(cx: &mut TestAppContext) {
    if !cfg!(feature = "dictation") {
        // Sans la feature, le lecteur ne télécharge pas Parakeet.
        return;
    }
    let scratch = Scratch::new("download-follow");
    let config = scratch.0.join("config.toml");
    // Un téléchargement factice qui ne finit jamais : jamais le réseau.
    let session = Arc::new(Session::new(ReaderHandle::spawn(move || {
        let mut reader = silent_reader();
        reader.set_persistent(true);
        reader.set_config_path(Some(config));
        reader.set_download_start(|package| {
            RUNNING_INSTALLS.fetch_add(1, Ordering::SeqCst);
            Ok(Download::fake(package, false))
        });
        reader
    })));
    let engine = speaking_engine();
    engine.set_state(ModelState::Missing);
    let rig = rig_with(cx, session, engine, true);
    rig.press(cx);
    rig.settle(cx, "le téléchargement", |r, _| {
        r.session
            .snapshot()
            .download
            .is_some_and(|d| d.id == "parakeet_tdt_v3_int8")
    });
    rig.press(cx);
    assert_eq!(rig.phase(cx), Phase::Hidden);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(
        rig.session.snapshot().download.is_some(),
        "le téléchargement continue"
    );
    rig.press(cx);
    rig.settle(cx, "la progression suivie", |r, cx| {
        matches!(r.phase(cx), Phase::Preparing { download: Some(_) })
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(RUNNING_INSTALLS.load(Ordering::SeqCst), 1, "pas relancé");
    assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn cancel_closes_the_microphone_and_the_engine(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    rig.listening(cx);
    rig.request(DictationRequest::Cancel, cx);
    assert_eq!(rig.phase(cx), Phase::Hidden);
    rig.settle(cx, "le micro et le moteur arrêtés", |r, _| {
        r.mic.live() == 0 && r.engine.cancels() == 1
    });
    // Rien n'arrive plus tard : ni texte, ni presse-papiers.
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(clipboard(cx), None);
    assert_eq!(rig.phase(cx), Phase::Hidden);
}

#[gpui::test]
fn a_second_press_while_loading_leaves_nothing_open(cx: &mut TestAppContext) {
    // Un moteur qui ne dit jamais « prêt » : la dictée reste en préparation.
    let engine = Arc::new(FakeEngine::new(ModelState::Installed));
    let rig = rig_with(cx, silent_session(), engine, true);
    rig.press(cx);
    rig.settle(cx, "le micro ouvert", |r, _| r.mic.live() == 1);
    assert_eq!(rig.phase(cx), Phase::Preparing { download: None });
    rig.press(cx);
    assert_eq!(rig.phase(cx), Phase::Hidden);
    rig.settle(cx, "tout fermé", |r, cx| {
        r.mic.live() == 0 && r.engine.cancels() == 1 && cx.windows().is_empty()
    });
    assert_eq!(clipboard(cx), None);
}

/// Ruling 16 (I4) : le micro perdu en pleine écoute finit la dictée comme
/// un second appui ; le texte rendu est copié, puis la panne se montre.
#[gpui::test]
fn a_microphone_lost_while_listening_keeps_the_text_then_is_shown(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    rig.listening(cx);
    rig.mic.unplug();
    cx.run_until_parked();
    assert_eq!(rig.phase(cx), Phase::Finishing);
    rig.settle(cx, "la panne", |r, cx| {
        matches!(r.phase(cx), Phase::Failed(_))
    });
    assert_eq!(
        rig.phase(cx),
        Phase::Failed("Aucun micro branché. Texte copié : Ctrl+V pour le coller".into())
    );
    assert_eq!(clipboard(cx).as_deref(), Some("Bonjour"), "le texte rendu");
    assert_eq!(
        rig.requests
            .read_with(cx, |d, _| d.last_dictation().map(str::to_owned)),
        Some("Bonjour".into())
    );
    assert_eq!(rig.mic.live(), 0, "le micro est fermé");
    assert_eq!(rig.engine.cancels(), 0, "le moteur a fini, pas annulé");
}

/// Ruling 16 (I3) : une pilule qui ne peut pas s'ouvrir annule la dictée,
/// sans micro resté à l'écoute derrière.
#[gpui::test]
fn a_pill_that_cannot_open_leaves_nothing_listening(cx: &mut TestAppContext) {
    let rig = rig_full(
        cx,
        silent_session(),
        speaking_engine(),
        true,
        false,
        None,
        || None,
    );
    rig.press(cx);
    assert_eq!(rig.opened.get(), 1, "l'ouverture a été tentée");
    assert_eq!(rig.phase(cx), Phase::Hidden);
    assert!(!rig.active(cx));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(20));
    cx.run_until_parked();
    assert_eq!(rig.mic.opened.load(Ordering::SeqCst), 0, "jamais de micro");
    assert_eq!(rig.phase(cx), Phase::Hidden);
    assert_eq!(clipboard(cx), None);
    // L'appui suivant essaie de nouveau.
    rig.press(cx);
    assert_eq!(rig.opened.get(), 2);
    assert_eq!(rig.phase(cx), Phase::Hidden);
}

#[gpui::test]
fn dictation_marks_the_app_active_until_the_pill_leaves(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    assert!(!rig.active(cx));
    rig.listening(cx);
    assert!(rig.active(cx));
    rig.request(DictationRequest::Cancel, cx);
    assert_eq!(rig.phase(cx), Phase::Hidden);
    assert!(rig.active(cx), "la pilule part encore");
    assert_eq!(cx.windows().len(), 1);
    rig.settle(cx, "la pilule partie", |_, cx| cx.windows().is_empty());
    assert!(!rig.active(cx));
}

/// Ruling 13 : une dictée qui repart pendant le départ de la pilule ferme
/// aussitôt la fenêtre sortante et en ouvre une neuve.
#[gpui::test]
fn a_new_dictation_during_the_leave_opens_a_fresh_pill(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    rig.listening(cx);
    rig.request(DictationRequest::Cancel, cx);
    let leaving = rig.controller.read_with(cx, |c, _| c.pill()).unwrap();
    assert_eq!(cx.windows().len(), 1, "la pilule part encore");
    rig.press(cx);
    assert_eq!(rig.opened.get(), 2, "une pilule neuve");
    assert_eq!(cx.windows().len(), 1, "la sortante est fermée");
    let fresh = rig.controller.read_with(cx, |c, _| c.pill()).unwrap();
    assert_ne!(leaving, fresh);
    rig.settle(cx, "l'écoute", |r, cx| r.phase(cx) == Phase::Listening);
    // La fermeture de l'ancienne ne ferme pas la neuve.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn reading_pauses_when_dictation_starts(cx: &mut TestAppContext) {
    let rig = rig(cx, true);
    rig.session.send(Request::OpenText {
        markdown: "Un deux trois. Quatre cinq six. Sept huit neuf.".into(),
        source: "test".into(),
    });
    rig.session.send(Request::Command(Command::TogglePlay));
    wait_for(&rig.session, "la lecture", |s| s.playing);
    rig.press(cx);
    wait_for(&rig.session, "la pause", |s| !s.playing && !s.finished);
}

/// Attend, sans dormir, que le fil du lecteur ait publié l'état voulu.
fn wait_for(session: &Session, what: &str, ok: impl Fn(&dysflow::reader::view::Snapshot) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ok(&session.snapshot()) {
        assert!(Instant::now() < deadline, "{what} : jamais publié");
        std::thread::yield_now();
    }
}

#[test]
fn the_clipboard_is_reachable_on_windows_and_x11_only() {
    assert!(clipboard_reachable("windows", None));
    assert!(clipboard_reachable("linux", None));
    assert!(clipboard_reachable("linux", Some("")));
    assert!(!clipboard_reachable("linux", Some("wayland-0")));
    assert!(!clipboard_reachable("macos", None));
}
