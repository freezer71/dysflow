//! La pilule de la dictée, en headless : la plateforme de test de GPUI
//! (aucune fenêtre réelle, aucun focus pris), sans micro ni moteur. La vue
//! reçoit ses phases et ses niveaux comme le contrôleur les lui donnera.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use dysflow::i18n::{set_ui_lang, UiLang};
use dysflow_app::dictation::audio::BANDS;
use dysflow_app::dictation::flow::{Phase, Transcript};
use dysflow_app::dictation::pill::{PillEvent, PillLine, PillStats, PillView, REST, WINDOW};
use dysflow_app::theme;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// Le temps passe (horloge simulée), puis un rendu ; `n` fois.
fn frames(cx: &mut VisualTestContext, n: usize, step: Duration) {
    for _ in 0..n {
        cx.executor().advance_clock(step);
        cx.run_until_parked();
        draw(cx);
    }
}

/// La pilule seule dans une fenêtre de test à sa taille, son ouverture
/// finie ; les événements qu'elle émet, notés.
fn pill(
    cx: &mut TestAppContext,
) -> (
    Entity<PillView>,
    Rc<RefCell<Vec<PillEvent>>>,
    &mut VisualTestContext,
) {
    set_ui_lang(UiLang::Fr);
    cx.update(gpui_component::init);
    let slot: Rc<RefCell<Option<Entity<PillView>>>> = Rc::default();
    let out = Rc::clone(&slot);
    let (_, cx) = cx.add_window_view(move |_, cx| {
        let view = PillView::new(cx);
        *out.borrow_mut() = Some(cx.entity());
        view
    });
    cx.simulate_resize(WINDOW);
    let view = slot.borrow().clone().expect("la pilule");
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&events);
    let sub = cx
        .update(|_, cx| cx.subscribe(&view, move |_, e: &PillEvent, _| log.borrow_mut().push(*e)));
    std::mem::forget(sub);
    frames(cx, 10, Duration::from_millis(100));
    (view, events, cx)
}

fn set(view: &Entity<PillView>, cx: &mut VisualTestContext, phase: Phase, transcript: Transcript) {
    view.update(cx, |v, cx| {
        v.set(phase, transcript, PillStats::default(), cx)
    });
    frames(cx, 10, Duration::from_millis(100));
}

fn line(view: &Entity<PillView>, cx: &mut VisualTestContext) -> PillLine {
    view.read_with(cx, |v, _| v.line().clone())
}

#[gpui::test]
fn the_empty_pill_invites_to_speak(cx: &mut TestAppContext) {
    let (view, _, cx) = pill(cx);
    set(&view, cx, Phase::Listening, Transcript::default());
    let line = line(&view, cx);
    assert_eq!(line.text, "Parlez, le texte s'écrit ici.");
    assert!(line.centered, "l'invitation est centrée");
    let p = cx.update(|_, cx| theme::colors(cx).clone());
    assert_eq!(
        line.color_at(0),
        p.chrome().opacity(0.8),
        "0,8 sur la page claire (WCAG AA)"
    );
}

#[gpui::test]
fn the_install_shows_its_percentage(cx: &mut TestAppContext) {
    let (view, _, cx) = pill(cx);
    set(
        &view,
        cx,
        Phase::Preparing {
            download: Some(0.42),
        },
        Transcript::default(),
    );
    let line = line(&view, cx);
    assert_eq!(line.text, "Installation de la langue… 42 %");
    assert!(line.centered);
    let p = cx.update(|_, cx| theme::colors(cx).clone());
    assert_eq!(line.color_at(0), p.text());
}

#[gpui::test]
fn committed_text_is_ink_and_pending_is_chrome(cx: &mut TestAppContext) {
    let (view, _, cx) = pill(cx);
    set(
        &view,
        cx,
        Phase::Listening,
        Transcript {
            committed: "Bonjour à tous.".into(),
            pending: "Comment allez".into(),
        },
    );
    let line = line(&view, cx);
    assert_eq!(line.text, "Bonjour à tous. Comment allez");
    assert!(!line.centered, "la transcription est alignée à gauche");
    let p = cx.update(|_, cx| theme::colors(cx).clone());
    let pending = line.text.find("Comment").unwrap();
    assert_eq!(line.color_at(0), p.text(), "le texte arrêté, à l'encre");
    assert_eq!(line.color_at(pending - 2), p.text());
    assert_eq!(line.color_at(pending), p.chrome(), "le provisoire, pâle");
    assert_eq!(line.color_at(line.text.len() - 1), p.chrome());
}

#[gpui::test]
fn holding_shows_copy_and_clicking_it_emits_copy(cx: &mut TestAppContext) {
    let (view, events, cx) = pill(cx);
    set(&view, cx, Phase::Listening, Transcript::default());
    assert!(
        cx.debug_bounds("pill-copy").is_none(),
        "pas de « Copier » en écoute"
    );
    set(
        &view,
        cx,
        Phase::Holding("Bonjour à tous.".into()),
        Transcript {
            committed: "Bonjour à tous.".into(),
            pending: String::new(),
        },
    );
    assert_eq!(line(&view, cx).text, "Bonjour à tous.");
    let copy = cx.debug_bounds("pill-copy").expect("le bouton Copier");
    cx.simulate_click(copy.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*events.borrow(), [PillEvent::Copy]);
}

#[gpui::test]
fn the_cross_emits_close_and_is_named_for_screen_readers(cx: &mut TestAppContext) {
    let (view, events, cx) = pill(cx);
    assert_eq!(PillView::close_label(), "Annuler la dictée");
    for phase in [
        Phase::Preparing { download: None },
        Phase::Listening,
        Phase::Holding("x".into()),
        Phase::Failed("Aucun micro branché".into()),
    ] {
        set(&view, cx, phase.clone(), Transcript::default());
        assert!(
            cx.debug_bounds("pill-close").is_some(),
            "la croix est toujours là ({phase:?})"
        );
    }
    set(&view, cx, Phase::Listening, Transcript::default());
    let close = cx.debug_bounds("pill-close").expect("la croix");
    assert_eq!(
        (f32::from(close.size.width), f32::from(close.size.height)),
        (24.0, 24.0),
        "la zone de clic de la croix fait 24 × 24 (WCAG 2.5.8)"
    );
    cx.simulate_click(close.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*events.borrow(), [PillEvent::Close]);
}

#[gpui::test]
fn bars_do_not_animate_outside_listening(cx: &mut TestAppContext) {
    let (view, _, cx) = pill(cx);
    let loud = [1.0; BANDS];
    for phase in [
        Phase::Preparing { download: None },
        Phase::Preparing {
            download: Some(0.5),
        },
        Phase::Finishing,
        Phase::Holding("Bonjour".into()),
        Phase::Notice("Texte copié : Ctrl+V pour le coller".into()),
        Phase::Failed("Aucun micro branché".into()),
    ] {
        set(&view, cx, phase.clone(), Transcript::default());
        view.update(cx, |v, cx| v.set_levels(loud, cx));
        frames(cx, 5, Duration::from_millis(16));
        let (heights, animating) = view.read_with(cx, |v, _| (v.bar_heights(), v.bars_animating()));
        assert_eq!(heights, [REST; BANDS], "au repos en {phase:?}");
        assert!(!animating, "aucune image demandée en {phase:?}");
    }

    set(&view, cx, Phase::Listening, Transcript::default());
    view.update(cx, |v, cx| v.set_levels(loud, cx));
    frames(cx, 5, Duration::from_millis(17));
    let (heights, animating) = view.read_with(cx, |v, _| (v.bar_heights(), v.bars_animating()));
    assert!(
        heights.iter().all(|h| *h > REST),
        "en écoute, les barres montent : {heights:?}"
    );
    assert!(animating, "en écoute, les barres demandent des images");
}

#[gpui::test]
fn leaving_animates_then_emits_left(cx: &mut TestAppContext) {
    let (view, events, cx) = pill(cx);
    set(&view, cx, Phase::Listening, Transcript::default());
    view.update(cx, |v, cx| v.leave(cx));
    frames(cx, 2, Duration::from_millis(100));
    assert!(events.borrow().is_empty(), "la fermeture se joue d'abord");
    let width = view.read_with(cx, |v, _| v.card_width());
    assert!(
        width < 300.0 && width > 0.0,
        "la carte se referme : {width}"
    );
    frames(cx, 4, Duration::from_millis(100));
    assert_eq!(*events.borrow(), [PillEvent::Left]);
}
