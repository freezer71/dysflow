//! La modification du texte, en headless : un vrai lecteur muet
//! (`silent_reader`) sur son fil, la plateforme de test de GPUI. Aucune
//! fenêtre réelle, aucun son.
//!
//! Les cas de `macos/Tests/EditingTests.swift` et de
//! `PanelKeyRouterTests.testCommandEnterFinishesEditing`, plus ceux du plan.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::reader::build::silent_reader;
use dysflow::reader::command::Command;
use dysflow::reader::editable::{editable_source, resume_sentence};
use dysflow::reader::handle::{ReaderHandle, Request};
use dysflow::reader::view::Snapshot;
use dysflow_app::keymap::{action, Action, KeyPress};
use dysflow_app::session::Session;
use dysflow_app::window::{MainWindow, Panel};
use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext};

fn session() -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(silent_reader)))
}

/// Attend, sans dormir, que le fil du lecteur ait publié l'état voulu ;
/// cinq secondes au plus.
fn wait_for(session: &Session, what: &str, ok: impl Fn(&Snapshot) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ok(&session.snapshot()) {
        assert!(Instant::now() < deadline, "{what} : jamais publié");
        std::thread::yield_now();
    }
}

/// Une barrière : l'instantané calculé sur le fil du lecteur, une fois
/// traité tout ce qui le précède dans sa file.
fn settle(session: &Session) -> Snapshot {
    session
        .ask(|r| dysflow::reader::view::snapshot(r))
        .expect("le lecteur répond")
}

fn open_text(session: &Session, markdown: &str) {
    session.send(Request::OpenText {
        markdown: markdown.into(),
        source: "test".into(),
    });
    wait_for(session, "le texte", |s| s.has_document && s.revision >= 1);
}

fn seek(session: &Session, sentence: usize) {
    session.send(Request::Command(Command::SeekTo(sentence)));
    wait_for(session, "la phrase", |s| s.sentence == sentence);
}

/// Le texte ouvert dans le lecteur, tel quel.
fn opened_text(session: &Session) -> Option<String> {
    session
        .ask(|r| r.text_markdown().map(str::to_string))
        .flatten()
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn tick(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    draw(cx);
}

fn command(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("cmd-{key}")
    } else {
        format!("ctrl-{key}")
    }
}

fn window<'a>(
    cx: &'a mut TestAppContext,
    session: &Arc<Session>,
) -> (Entity<MainWindow>, &'a mut VisualTestContext) {
    cx.update(gpui_component::init);
    let slot: Rc<RefCell<Option<Entity<MainWindow>>>> = Rc::default();
    let shared = Arc::clone(session);
    let out = Rc::clone(&slot);
    let (_, cx) = cx.add_window_view(move |window, cx| {
        let main = MainWindow::build(shared, None::<PathBuf>, window, cx);
        *out.borrow_mut() = Some(main.clone());
        gpui_component::Root::new(main, window, cx)
    });
    cx.simulate_resize(size(px(900.0), px(600.0)));
    cx.run_until_parked();
    draw(cx);
    let main = slot.borrow().clone().expect("la fenêtre principale");
    tick(cx);
    (main, cx)
}

fn panel(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<Panel> {
    main.read_with(cx, |m, _| m.panel())
}

fn editing(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
    panel(main, cx) == Some(Panel::Edit)
}

/// `e`, puis l'attente du texte demandé au lecteur (exécuteur
/// d'arrière-plan) ; l'éditeur dessiné.
fn open_editor(main: &Entity<MainWindow>, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("e");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !editing(main, cx) {
        assert!(Instant::now() < deadline, "l'éditeur ne s'ouvre pas");
        cx.run_until_parked();
        std::thread::yield_now();
    }
    draw(cx);
}

fn draft(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> String {
    main.read_with(cx, |m, cx| m.editor().read(cx).text(cx))
}

fn set_draft(main: &Entity<MainWindow>, cx: &mut VisualTestContext, text: &str) {
    let editor = main.read_with(cx, |m, _| m.editor().clone());
    cx.update(|window, cx| editor.update(cx, |e, cx| e.set_text(text, window, cx)));
}

fn reading_focused(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
    let focus = main.read_with(cx, |m, _| m.focus_handle().clone());
    cx.update(|window, _| focus.is_focused(window))
}

fn editor_focused(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
    let editor = main.read_with(cx, |m, _| m.editor().clone());
    cx.update(|window, cx| editor.read(cx).focus_handle(cx).is_focused(window))
}

fn current_sentence_text(session: &Session) -> String {
    let s = session.snapshot();
    session
        .document()
        .blocks
        .iter()
        .flat_map(|b| &b.sentences)
        .find(|x| x.id == s.sentence)
        .map(|x| {
            x.words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

/// `testTheEKeyEdits` : `e` modifie, et l'aide le dit.
#[test]
fn the_e_key_edits() {
    let e = KeyPress {
        key: "e".into(),
        ..KeyPress::default()
    };
    assert_eq!(
        action(&e, dysflow_app::inputs::command_modifier()),
        Some(Action::Edit)
    );
    let label = dysflow::tr!("Edit the text", "Modifier le texte");
    assert!(
        dysflow_app::help::rows(dysflow_app::inputs::command_modifier())
            .iter()
            .any(|r| r.label == label)
    );
}

/// `testEditingStartsFromTheOpenedText`, et le plan : `e` ouvre l'éditeur
/// sur le Markdown ouvert, tel quel, le focus dans le champ.
#[gpui::test]
fn e_opens_editor_with_markdown(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "# Titre\n\nUn. Deux.");
    let (main, cx) = window(cx, &session);
    assert!(!editing(&main, cx));
    open_editor(&main, cx);
    assert_eq!(draft(&main, cx), "# Titre\n\nUn. Deux.");
    assert!(editor_focused(&main, cx), "le champ a le focus");
    assert!(!reading_focused(&main, cx));
    assert!(
        cx.debug_bounds("editor-text").is_some(),
        "le champ est dessiné"
    );
    assert!(
        cx.debug_bounds("editor-bar").is_some(),
        "la barre d'édition est dessinée"
    );
    assert_eq!(
        main.read_with(cx, |m, cx| m.editor().read(cx).source().to_string()),
        "test",
        "la source du document ouvert"
    );
}

/// Le champ de l'éditeur est celui du Mac (`TextEditingView.swift`) : à 22
/// des bords du lecteur (`PanelGeometry.horizontalPadding`), juste sous le
/// filet, centré sur la colonne de lecture quand la fenêtre est large.
#[gpui::test]
fn editor_sits_in_the_reading_column(cx: &mut TestAppContext) {
    const EDGE: f32 = 22.0;
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    let frame = cx.debug_bounds("editor").expect("le cadre de l'éditeur");
    let (column_x, column_width) = dysflow_app::reading::column(frame.size.width.as_f32());
    let text = cx.debug_bounds("editor-text").expect("le champ");
    let margin = dysflow_app::reading::SIDE - EDGE;
    let expected = frame.origin.x.as_f32() + column_x - margin;
    assert!(
        (text.origin.x.as_f32() - expected).abs() <= 1.0,
        "le champ à {:?}, la colonne à {expected}",
        text.origin.x
    );
    assert!((text.size.width.as_f32() - (column_width + 2.0 * margin)).abs() <= 1.0);
    assert!((text.origin.y.as_f32() - frame.origin.y.as_f32()).abs() <= 1.0);
}

/// Sans document, `e` n'ouvre rien.
#[gpui::test]
fn e_without_a_document_opens_nothing(cx: &mut TestAppContext) {
    let session = session();
    let (main, cx) = window(cx, &session);
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    tick(cx);
    assert!(!editing(&main, cx));
}

/// Ouvrir l'éditeur met la lecture en pause ; validé sans changement, la
/// voix repart (`beginEditing` / `finishEditing` de l'app Mac).
#[gpui::test]
fn editing_pauses_the_reading_and_resumes_it(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six. Sept huit neuf.");
    let (main, cx) = window(cx, &session);
    cx.simulate_keystrokes("space");
    wait_for(&session, "la lecture", |s| s.playing);
    open_editor(&main, cx);
    wait_for(&session, "la pause", |s| !s.playing);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    wait_for(&session, "la reprise", |s| s.playing);
    assert_eq!(session.snapshot().revision, 1, "rien ne s'est rechargé");
}

/// Routage : les lettres, Espace, Entrée, `/`, `?` s'écrivent dans
/// l'éditeur ; aucune action du lecteur ne part.
#[gpui::test]
fn typing_in_the_editor_stays_in_the_editor(cx: &mut TestAppContext) {
    let session = session();
    open_text(
        &session,
        "# Premier\n\nUn deux. Trois quatre.\n\n# Second\n\nCinq six.",
    );
    let (main, cx) = window(cx, &session);
    seek(&session, 1);
    let before = settle(&session);
    open_editor(&main, cx);
    let origin = draft(&main, cx);
    cx.simulate_keystrokes("n e t space / ? enter p");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(draft(&main, cx), format!("net /?\np{origin}"));
    let after = settle(&session);
    assert_eq!(after.section, before.section, "la section n'a pas bougé");
    assert_eq!(after.sentence, before.sentence, "la phrase n'a pas bougé");
    assert!(!after.playing, "Espace n'a rien lancé");
    assert!(after.search.is_none());
    main.read_with(cx, |m, _| {
        assert!(!m.search_visible(), "/ n'a pas ouvert la recherche");
        assert!(!m.help_visible(), "? n'a pas ouvert l'aide");
        assert_eq!(m.panel(), Some(Panel::Edit), "t, e : toujours l'éditeur");
    });
    assert!(editor_focused(&main, cx));
}

/// `testTheEditedTextReplacesTheDocumentAtTheSameSentence`.
#[gpui::test]
fn the_edited_text_replaces_the_document_at_the_same_sentence(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux. Trois. Quatre.");
    let (main, cx) = window(cx, &session);
    seek(&session, 2);
    tick(cx);
    open_editor(&main, cx);
    set_draft(&main, cx, "Un. Deux. Trois corrigée. Quatre.");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!editing(&main, cx));
    wait_for(&session, "le texte modifié", |s| {
        s.revision == 2 && s.sentence == 2
    });
    settle(&session);
    assert_eq!(
        opened_text(&session).as_deref(),
        Some("Un. Deux. Trois corrigée. Quatre.")
    );
    assert!(current_sentence_text(&session).contains("corrigée"));
}

/// `testAShorterTextResumesAtItsLastSentence`.
#[gpui::test]
fn a_shorter_text_resumes_at_its_last_sentence(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux. Trois. Quatre.");
    let (main, cx) = window(cx, &session);
    seek(&session, 3);
    tick(cx);
    open_editor(&main, cx);
    set_draft(&main, cx, "Un. Deux.");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    wait_for(&session, "le texte raccourci", |s| s.revision == 2);
    let s = settle(&session);
    assert_eq!(s.sentence, 1);
}

/// Review Focus 5 : la moitié du texte supprimée, dont la phrase en cours ;
/// « Terminé » : la phrase en cours vaut `resume_sentence`, le lecteur
/// répond toujours, la source est la même.
#[gpui::test]
fn validating_reopens_and_resumes_at_clamped_sentence(cx: &mut TestAppContext) {
    let session = session();
    let first = "Un deux. Trois quatre. Cinq six.";
    open_text(
        &session,
        &format!("{first}\n\nSept huit. Neuf dix. Onze douze."),
    );
    let (main, cx) = window(cx, &session);
    seek(&session, 4);
    tick(cx);
    open_editor(&main, cx);
    set_draft(&main, cx, first);
    draw(cx);
    let done = cx.debug_bounds("editor-done").expect("le bouton Terminé");
    cx.simulate_click(done.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(!editing(&main, cx));
    wait_for(&session, "le texte réduit", |s| s.revision == 2);
    let s = settle(&session);
    let count = session.document().sentence_count;
    assert_eq!(count, 3);
    assert_eq!(Some(s.sentence), resume_sentence(4, count));
    assert_eq!(s.sentence, 2);
    assert_eq!(opened_text(&session).as_deref(), Some(first));
    assert_eq!(
        session.ask(|r| editable_source(r)).flatten().as_deref(),
        Some("test"),
        "même source"
    );
    assert!(reading_focused(&main, cx), "le focus revient à la lecture");
}

/// Décision de l'utilisateur, comme l'app Mac : un texte vidé (ou seulement
/// des espaces) garde le document, sans panique ni saut hors du texte ; la
/// barre d'état le dit, et la voix repart si elle lisait.
#[gpui::test]
fn an_empty_text_keeps_the_document(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six. Sept huit neuf.");
    let (main, cx) = window(cx, &session);
    seek(&session, 1);
    tick(cx);
    cx.simulate_keystrokes("space");
    wait_for(&session, "la lecture", |s| s.playing);
    open_editor(&main, cx);
    wait_for(&session, "la pause", |s| !s.playing);
    set_draft(&main, cx, "  \n\n  ");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    wait_for(&session, "la reprise", |s| s.playing);
    let s = settle(&session);
    assert!(s.has_document);
    assert_eq!(s.revision, 1, "rien ne s'est rechargé");
    assert_eq!(
        opened_text(&session).as_deref(),
        Some("Un deux trois. Quatre cinq six. Sept huit neuf.")
    );
    tick(cx);
    assert!(!editing(&main, cx));
    assert!(
        cx.debug_bounds("invitation").is_none(),
        "pas « Rien à lire »"
    );
    assert!(reading_focused(&main, cx));
    let line = main.read_with(cx, |m, _| m.status_line());
    assert_eq!(
        line,
        dysflow::tr!(
            "Empty text: the document is kept",
            "Texte vide : le document est gardé"
        )
    );
}

/// `ReaderAction.escape` : « la saisie se valide ». Échap ferme l'éditeur,
/// rend le focus à la lecture, laisse la fenêtre ouverte, et ne s'écrit pas
/// dans le texte.
#[gpui::test]
fn escape_validates_like_the_mac(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    cx.simulate_keystrokes("x");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!editing(&main, cx));
    assert!(reading_focused(&main, cx));
    assert_eq!(cx.windows().len(), 1, "la fenêtre reste ouverte");
    wait_for(&session, "le texte modifié", |s| s.revision == 2);
    settle(&session);
    assert_eq!(opened_text(&session).as_deref(), Some("xUn. Deux."));
    // Échap depuis la lecture, ensuite : rien d'ouvert, il ne fait rien
    // (seul ⌘W ferme la fenêtre).
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
}

/// `testEscapeValidatesAndKeepsThePanel`.
#[gpui::test]
fn escape_validates_and_keeps_the_panel(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    set_draft(&main, cx, "Un. Trois.");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!editing(&main, cx));
    assert_eq!(cx.windows().len(), 1);
    wait_for(&session, "le texte modifié", |s| s.revision == 2);
}

/// `testNothingReloadsWhenNothingChanged` : validé tel quel, puis modifié
/// et annulé : rien ne se recharge.
#[gpui::test]
fn nothing_reloads_when_nothing_changed(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!editing(&main, cx));
    open_editor(&main, cx);
    set_draft(&main, cx, "Autre chose.");
    draw(cx);
    let cancel = cx.debug_bounds("editor-cancel").expect("le bouton Annuler");
    cx.simulate_click(cancel.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(!editing(&main, cx));
    assert!(reading_focused(&main, cx));
    let s = settle(&session);
    assert_eq!(s.revision, 1);
    assert_eq!(opened_text(&session).as_deref(), Some("Un. Deux."));
}

/// `testCommandEnterFinishesEditing` : ⌘↩ valide, sans aller à la ligne.
#[gpui::test]
fn command_enter_validates(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    cx.simulate_keystrokes("x");
    cx.simulate_keystrokes(&command("enter"));
    cx.run_until_parked();
    assert!(!editing(&main, cx));
    wait_for(&session, "le texte modifié", |s| s.revision == 2);
    settle(&session);
    assert_eq!(opened_text(&session).as_deref(), Some("xUn. Deux."));
}

/// L'éditeur ouvert, au repos : ni la fenêtre ni l'éditeur ne demandent
/// d'image (le curseur qui clignote est celui du champ).
#[gpui::test]
fn an_open_editor_stays_quiet_at_rest(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    tick(cx);
    tick(cx);
    let notified = Rc::new(std::cell::Cell::new(0usize));
    let (reading, editor) = main.read_with(cx, |m, _| (m.reading().clone(), m.editor().clone()));
    cx.update(|_, cx| {
        let count = Rc::clone(&notified);
        cx.observe(&main, move |_, _| count.set(count.get() + 1))
            .detach();
        let count = Rc::clone(&notified);
        cx.observe(&reading, move |_, _| count.set(count.get() + 1))
            .detach();
        let count = Rc::clone(&notified);
        cx.observe(&editor, move |_, _| count.set(count.get() + 1))
            .detach();
    });
    for _ in 0..20 {
        tick(cx);
    }
    assert_eq!(notified.get(), 0, "au repos, rien ne demande d'image");
    // Contrôle de la mesure : un changement du lecteur, lui, en demande.
    session.send(Request::Command(Command::Sentences(1)));
    wait_for(&session, "la phrase suivante", |s| s.sentence == 1);
    tick(cx);
    assert!(notified.get() > 0, "la mesure voit les changements");
}

/// La reprise après l'éditeur est « jouer si à l'arrêt », jamais un
/// `TogglePlay` à l'aveugle : la voix relancée pendant la modification (le
/// bouton de la barre) n'est pas arrêtée par « Annuler », ni par Échap sur
/// un texte inchangé.
#[gpui::test]
fn closing_the_editor_never_stops_a_voice_restarted_meanwhile(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six. Sept huit neuf.");
    let (main, cx) = window(cx, &session);
    for close in ["cancel", "escape"] {
        cx.simulate_keystrokes("space");
        wait_for(&session, "la lecture", |s| s.playing);
        open_editor(&main, cx);
        wait_for(&session, "la pause", |s| !s.playing);
        // La voix relancée pendant que l'éditeur est ouvert.
        session.send(Request::Command(Command::TogglePlay));
        wait_for(&session, "la relance", |s| s.playing);
        if close == "cancel" {
            let cancel = cx.debug_bounds("editor-cancel").expect("le bouton Annuler");
            cx.simulate_click(cancel.center(), Modifiers::none());
        } else {
            cx.simulate_keystrokes("escape");
        }
        cx.run_until_parked();
        assert!(!editing(&main, cx));
        let s = settle(&session);
        assert!(s.playing, "{close} : la voix lit toujours");
        assert_eq!(s.revision, 1, "{close} : rien ne s'est rechargé");
        // Pour le tour suivant : à l'arrêt.
        session.send(Request::Command(Command::Pause));
        wait_for(&session, "la pause", |s| !s.playing);
    }
}

/// `e` puis Échap avant la réponse du lecteur : la demande s'annule (rien
/// ne s'ouvre ensuite), la voix reprend, la fenêtre reste ouverte.
#[gpui::test]
fn escape_while_the_text_is_asked_cancels_the_edit(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six. Sept huit neuf.");
    let (main, cx) = window(cx, &session);
    cx.simulate_keystrokes("space");
    wait_for(&session, "la lecture", |s| s.playing);
    // Les deux touches de suite, sans laisser tourner l'exécuteur entre
    // elles : la réponse de `ask_draft` n'est pas encore arrivée.
    cx.simulate_keystrokes("e escape");
    main.read_with(cx, |m, _| {
        assert!(!m.edit_pending(), "la demande est oubliée")
    });
    // Le temps que la réponse serait arrivée.
    let deadline = Instant::now() + Duration::from_millis(300);
    while Instant::now() < deadline {
        cx.run_until_parked();
        std::thread::yield_now();
    }
    tick(cx);
    assert!(!editing(&main, cx), "l'éditeur ne s'ouvre pas après Échap");
    assert_eq!(cx.windows().len(), 1, "Échap ne ferme pas la fenêtre");
    wait_for(&session, "la reprise", |s| s.playing);
    assert_eq!(settle(&session).revision, 1);
    // Un nouveau `e` ouvre l'éditeur.
    open_editor(&main, cx);
    assert!(editing(&main, cx));
}

/// La révision suivie par l'éditeur est celle que le lecteur donne avec le
/// texte : `e` juste après un collage (l'instantané de la vue encore sur
/// l'ancien document) ouvre l'éditeur sur le texte collé, et il reste
/// ouvert quand la vue rattrape le lecteur.
#[gpui::test]
fn e_right_after_a_paste_opens_and_keeps_the_editor(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    main.update(cx, |m, _| {
        m.set_clipboard(|| Ok("Collé un. Collé deux.".to_string()))
    });
    let view_revision = |main: &Entity<MainWindow>, cx: &mut VisualTestContext| {
        main.read_with(cx, |m, cx| m.reading().read(cx).snapshot().revision)
    };
    cx.simulate_keystrokes(&command("v"));
    assert_eq!(
        view_revision(&main, cx),
        1,
        "la vue n'a pas encore vu le collage"
    );
    open_editor(&main, cx);
    assert_eq!(draft(&main, cx), "Collé un. Collé deux.");
    assert_eq!(
        main.read_with(cx, |m, cx| m.editor().read(cx).revision()),
        2,
        "la révision du texte collé"
    );
    for _ in 0..4 {
        tick(cx);
    }
    assert_eq!(view_revision(&main, cx), 2, "la vue a rattrapé le lecteur");
    assert!(editing(&main, cx), "l'éditeur reste ouvert");
}

/// Les réglages s'ouvrent dans leur propre fenêtre : la fenêtre de lecture
/// garde son panneau (aucun), et l'éditeur s'y ouvre pendant qu'ils restent
/// ouverts. Le bouton des réglages n'a plus d'état « sélectionné ».
#[gpui::test]
fn editing_while_the_settings_window_is_open(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    cx.simulate_keystrokes(&command(","));
    tick(cx);
    assert!(main.read_with(cx, |m, _| m.settings_window()).is_some());
    assert_eq!(panel(&main, cx), None);
    let edit = cx.debug_bounds("header-edit").expect("le bouton Modifier");
    cx.simulate_click(edit.center(), Modifiers::none());
    let deadline = Instant::now() + Duration::from_secs(5);
    while !editing(&main, cx) {
        assert!(Instant::now() < deadline, "l'éditeur ne s'ouvre pas");
        cx.run_until_parked();
        std::thread::yield_now();
    }
    draw(cx);
    assert!(
        main.read_with(cx, |m, _| m.settings_window()).is_some(),
        "les réglages restent ouverts"
    );
}

/// Une touche pressée puis relâchée : les boutons de gpui-component se
/// pressent au relâchement d'Entrée ou d'Espace.
fn press_and_release(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(key).expect("une touche"),
    });
    cx.run_until_parked();
}

fn focused_on(cx: &mut VisualTestContext, handle: &gpui::FocusHandle) -> bool {
    cx.update(|window, _| handle.is_focused(window))
}

/// Choix de l'utilisateur : Tab et Maj+Tab indentent et désindentent dans
/// le texte, comme avant ; ils ne quittent pas le champ.
#[gpui::test]
fn tab_indents_a_list_line(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "- un\n- deux");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    let before = draft(&main, cx);
    cx.simulate_keystrokes("tab");
    draw(cx);
    let indented = draft(&main, cx);
    assert!(
        editor_focused(&main, cx),
        "Tab garde le focus dans le texte"
    );
    assert_ne!(indented, before, "Tab indente");
    assert!(
        indented.starts_with(char::is_whitespace) && indented.trim_start().starts_with("- un"),
        "la ligne de liste est indentée : {indented:?}"
    );
    cx.simulate_keystrokes("shift-tab");
    draw(cx);
    assert_eq!(draft(&main, cx), before, "Maj+Tab désindente");
    assert!(editor_focused(&main, cx));
}

/// La barre de l'éditeur s'atteint par F6 : « Annuler », Tab vers
/// « Terminé », Tab de nouveau vers « Annuler », Entrée le presse. Aucune de
/// ces touches ne s'écrit dans le texte.
#[gpui::test]
fn f6_reaches_the_editor_buttons(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    cx.simulate_keystrokes("x");
    let editor = main.read_with(cx, |m, _| m.editor().clone());
    let (cancel, done) = editor.read_with(cx, |e, _| {
        (e.cancel_focus().clone(), e.done_focus().clone())
    });
    cx.simulate_keystrokes("f6");
    draw(cx);
    assert!(focused_on(cx, &cancel), "F6 : « Annuler »");
    cx.simulate_keystrokes("tab");
    assert!(focused_on(cx, &done), "Tab : « Terminé »");
    cx.simulate_keystrokes("shift-tab");
    assert!(focused_on(cx, &cancel), "Maj+Tab : « Annuler »");
    cx.simulate_keystrokes("tab");
    assert!(focused_on(cx, &done));
    cx.simulate_keystrokes("f6");
    assert!(
        editor_focused(&main, cx),
        "F6 sur un bouton : retour au texte"
    );
    assert_eq!(draft(&main, cx), "xUn. Deux.", "ni F6 ni Tab ne s'écrivent");
    cx.simulate_keystrokes("f6");
    // Les touches du lecteur ne partent pas d'un bouton de l'éditeur, et ne
    // s'écrivent nulle part.
    let before = settle(&session);
    cx.simulate_keystrokes("right space n");
    assert_eq!(settle(&session).sentence, before.sentence);
    assert!(!settle(&session).playing);
    assert!(focused_on(cx, &cancel));
    press_and_release(cx, "enter");
    assert!(
        !editing(&main, cx),
        "Entrée sur « Annuler » ferme l'éditeur"
    );
    assert!(reading_focused(&main, cx));
    let s = settle(&session);
    assert_eq!(s.revision, 1, "la modification est oubliée");
    assert_eq!(opened_text(&session).as_deref(), Some("Un. Deux."));
}

/// Entrée sur « Terminé » (atteint par F6 puis Tab) valide.
#[gpui::test]
fn enter_on_done_validates(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    cx.simulate_keystrokes("x f6 tab");
    press_and_release(cx, "enter");
    assert!(!editing(&main, cx));
    wait_for(&session, "le texte modifié", |s| s.revision == 2);
    settle(&session);
    assert_eq!(opened_text(&session).as_deref(), Some("xUn. Deux."));
}

/// Échap sur un bouton de la barre revient au texte, sans valider ; Échap
/// dans le texte valide ensuite, comme avant.
#[gpui::test]
fn escape_on_an_editor_button_goes_back_to_the_text(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un. Deux.");
    let (main, cx) = window(cx, &session);
    open_editor(&main, cx);
    cx.simulate_keystrokes("x f6");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(editing(&main, cx), "l'éditeur reste ouvert");
    assert!(editor_focused(&main, cx), "retour au texte");
    assert_eq!(draft(&main, cx), "xUn. Deux.");
    assert_eq!(settle(&session).revision, 1, "rien n'est validé");
    cx.simulate_keystrokes("escape");
    assert!(!editing(&main, cx));
    wait_for(&session, "le texte modifié", |s| s.revision == 2);
    assert_eq!(cx.windows().len(), 1);
}

/// L'aide et la barre de l'éditeur disent F6, en français et en anglais ;
/// l'infobulle d'« Annuler » ne parle plus de Tab.
#[test]
fn the_help_names_f6_for_the_editor_buttons() {
    use dysflow::i18n::{with_ui_lang, UiLang};
    use dysflow_app::help::editor_rows;
    use dysflow_app::keymap::Modifier;
    for (lang, word) in [(UiLang::Fr, "Annuler"), (UiLang::En, "Cancel")] {
        for modifier in [Modifier::Command, Modifier::Control] {
            let rows = with_ui_lang(lang, || editor_rows(modifier));
            let f6 = rows
                .iter()
                .find(|(keys, _)| keys == "F6")
                .expect("une ligne F6");
            assert!(f6.1.contains(word), "{lang:?} : {}", f6.1);
            assert!(rows.iter().any(|(keys, _)| keys.starts_with("Tab ⇧Tab")));
        }
    }
}
