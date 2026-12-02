//! La vue de lecture, en headless : un vrai lecteur muet (`silent_reader`)
//! sur son fil, la plateforme de test de GPUI, une horloge simulée pour la
//! boucle de rafraîchissement. Aucune fenêtre réelle, aucun son.

use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::reader::build::silent_reader;
use dysflow::reader::command::Command;
use dysflow::reader::handle::{ReaderHandle, Request};
use dysflow::reader::settings::{SettingsPatch, SettingsView};
use dysflow::reader::view::{BlockKindView, BlockView, DocView, SentenceView, Snapshot, WordView};
use dysflow_app::desktop::{self, Prefs};
use dysflow_app::reading::{Mark, Painted, ReadingView, TOP};
use dysflow_app::session::Session;
use dysflow_app::theme::{self, CONTRAST, LIGHT};
use gpui::{
    point, px, size, Entity, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
};

/// Un Markdown de `n` paragraphes d'une phrase chacun, assez pour défiler.
fn paragraphs(n: usize) -> String {
    (0..n)
        .map(|i| format!("Phrase {i} avec quelques mots."))
        .collect::<Vec<_>>()
        .join("\n\n")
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

/// Un rendu complet de la fenêtre de test.
fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// Laisse passer un tour de la boucle de rafraîchissement (horloge simulée),
/// puis redessine.
fn tick(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    draw(cx);
}

/// Le texte ouvert dans un lecteur muet, la vue dans une fenêtre de test de
/// 600 × 300.
fn open<'a>(
    cx: &'a mut TestAppContext,
    markdown: &str,
) -> (Arc<Session>, Entity<ReadingView>, &'a mut VisualTestContext) {
    let session = Arc::new(Session::new(ReaderHandle::spawn(silent_reader)));
    session.send(Request::OpenText {
        markdown: markdown.into(),
        source: "test".into(),
    });
    wait_for(&session, "le document", |s| {
        s.has_document && s.revision >= 1
    });
    let shared = Arc::clone(&session);
    let (view, cx) = cx.add_window_view(move |_window, cx| ReadingView::new(shared, cx));
    cx.simulate_resize(size(px(600.0), px(300.0)));
    draw(cx);
    (session, view, cx)
}

/// L'index global (`WordView.index`) du mot `word` de la phrase `sentence`.
fn index_of(session: &Session, (sentence, word): (usize, usize)) -> usize {
    session
        .document()
        .blocks
        .iter()
        .flat_map(|b| &b.sentences)
        .find(|s| s.id == sentence)
        .and_then(|s| s.words.get(word))
        .map(|w| w.index)
        .expect("le mot existe")
}

/// Attend que le lecteur lise ce mot.
fn wait_word(session: &Session, what: &str, at: (usize, usize)) {
    let index = index_of(session, at);
    wait_for(session, what, |s| {
        s.sentence == at.0 && s.word == Some(index)
    });
}

fn seek(session: &Session, cx: &mut VisualTestContext, sentence: usize, word: usize) {
    session.send(Request::Command(Command::SeekToWord { sentence, word }));
    wait_word(session, "le saut", (sentence, word));
    tick(cx);
}

#[gpui::test]
fn highlights_the_current_word(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, "Un deux trois. Quatre cinq six sept. Huit neuf.");
    seek(&session, cx, 1, 2);
    // `Snapshot.word` est l'index global du mot : « six » est le 6e mot du
    // document (3 + 2), pas la position 2 dans sa phrase.
    assert_eq!(session.snapshot().word, Some(5));
    view.read_with(cx, |v, _| {
        assert_eq!(v.highlighted(), Some((1, 2)));
        assert_eq!(v.highlighted_sentence(), 1);
    });

    // Rien ne change : ni nouvelle mise en page à chaque image, ni
    // rafraîchissement à chaque tour de la boucle.
    let (passes, updates) = view.read_with(cx, |v, _| (v.layout_passes(), v.updates()));
    for _ in 0..8 {
        tick(cx);
    }
    view.read_with(cx, |v, _| {
        assert_eq!(v.layout_passes(), passes);
        assert_eq!(v.updates(), updates);
    });
    // Une autre largeur refait la mise en page, une fois.
    cx.simulate_resize(size(px(400.0), px(300.0)));
    draw(cx);
    draw(cx);
    view.read_with(cx, |v, _| assert_eq!(v.layout_passes(), passes + 1));
}

#[gpui::test]
fn scrolling_detaches_and_follow_reattaches(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, &paragraphs(40));
    seek(&session, cx, 25, 1);
    let followed = view.read_with(cx, |v, _| {
        assert!(v.following());
        v.scroll_offset()
    });
    assert!(
        followed > 0.0,
        "la ligne lue loin dans le texte fait défiler"
    );

    cx.simulate_event(ScrollEvent {
        position: point(px(300.0), px(150.0)),
        delta: ScrollDelta::Pixels(point(px(0.0), px(120.0))),
        ..Default::default()
    });
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(!v.following(), "un défilement à la main détache la vue");
        assert_eq!(v.scroll_offset(), followed - 120.0);
    });
    // La lecture qui avance ne ramène pas la vue tant qu'on est détaché.
    tick(cx);
    view.read_with(cx, |v, _| assert_eq!(v.scroll_offset(), followed - 120.0));

    view.update(cx, |v, cx| v.follow(cx));
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(v.following());
        assert_eq!(
            v.scroll_offset(),
            followed,
            "follow() recentre la ligne lue"
        );
    });
}

#[gpui::test]
fn line_down_sends_seek_to_neighbour(cx: &mut TestAppContext) {
    // Une seule longue phrase : plusieurs lignes affichées.
    let long = "Un deux trois quatre cinq six sept huit neuf dix onze douze \
                treize quatorze quinze seize dix-sept dix-huit dix-neuf vingt.";
    let (session, view, cx) = open(cx, &format!("{long}\n\nFin du texte."));

    // Sans mot lu, la ligne voisine part de la première ligne de la phrase.
    view.read_with(cx, |v, _| {
        assert_eq!(v.highlighted(), None);
        assert_eq!(v.highlighted_sentence(), 0);
        assert!(
            v.layout().lines.len() >= 3,
            "la phrase tient sur plusieurs lignes"
        );
    });
    let first = view.read_with(cx, |v, _| {
        let start = v.layout().lines[0].words[0].clone();
        v.layout().neighbour(start.sentence, start.word, 1).unwrap()
    });
    view.update(cx, |v, cx| v.line(1, cx));
    wait_word(&session, "la ligne suivante", first);
    tick(cx);
    view.read_with(cx, |v, _| assert_eq!(v.highlighted(), Some(first)));

    // D'un mot lu, à la ligne d'après.
    let second = view.read_with(cx, |v, _| {
        v.layout().neighbour(first.0, first.1, 1).unwrap()
    });
    assert_ne!(second, first);
    view.update(cx, |v, cx| v.line(1, cx));
    wait_word(&session, "encore une ligne", second);
    tick(cx);
    view.read_with(cx, |v, _| assert_eq!(v.highlighted(), Some(second)));

    // Et retour.
    view.update(cx, |v, cx| v.line(-1, cx));
    wait_word(&session, "la ligne d'avant", first);
    tick(cx);
    view.read_with(cx, |v, _| assert_eq!(v.highlighted(), Some(first)));
}

#[gpui::test]
fn click_seeks_to_word(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, "Un deux trois. Quatre cinq six. Sept huit neuf.");
    let at = view
        .read_with(cx, |v, _| v.word_position(2, 1))
        .expect("« huit » est affiché");
    cx.simulate_click(at, Modifiers::none());
    wait_word(&session, "le clic", (2, 1));
    tick(cx);
    view.read_with(cx, |v, _| assert_eq!(v.highlighted(), Some((2, 1))));
    // Un clic hors du texte ne fait rien.
    cx.simulate_click(point(px(590.0), px(290.0)), Modifiers::none());
    tick(cx);
    view.read_with(cx, |v, _| assert_eq!(v.highlighted(), Some((2, 1))));
}

/// Le document `doc`, prolongé de `extra` paragraphes : ids de phrase et
/// index de mot continuent, comme quand le cœur publie la suite du découpage.
fn grown(doc: &DocView, extra: usize) -> DocView {
    let mut doc = doc.clone();
    let mut sentence = doc.sentence_count;
    let mut word = doc
        .blocks
        .iter()
        .flat_map(|b| &b.sentences)
        .flat_map(|s| &s.words)
        .map(|w| w.index + 1)
        .max()
        .unwrap_or(0);
    for i in 0..extra {
        let words = ["Suite", "numéro", &i.to_string(), "ajoutée."]
            .iter()
            .map(|t| {
                word += 1;
                WordView {
                    index: word - 1,
                    text: t.to_string(),
                    ..Default::default()
                }
            })
            .collect();
        doc.blocks.push(BlockView {
            id: doc.blocks.len(),
            sentences: vec![SentenceView {
                id: sentence,
                words,
            }],
            ..Default::default()
        });
        sentence += 1;
    }
    doc.sentence_count = sentence;
    doc
}

#[gpui::test]
fn growing_document_keeps_word_and_scroll(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, &paragraphs(30));
    seek(&session, cx, 20, 1);
    let followed = view.read_with(cx, |v, _| v.scroll_offset());
    assert!(followed > 0.0);

    // Piège : le document prolongé est donné à la main, sans passer par le
    // lecteur. Un `tick` ici ferait relire l'instantané réel (révision plus
    // ancienne, document d'origine) et défaire la révision injectée : les
    // assertions suivent donc `receive` sans faire tourner la boucle.
    // En suivant la lecture : la suite du document ne déplace rien.
    let snapshot = session.snapshot();
    let doc = session.document();
    let bigger = Arc::new(grown(&doc, 20));
    let next = Snapshot {
        revision: snapshot.revision + 1,
        ..snapshot.clone()
    };
    view.update(cx, |v, cx| v.receive(next.clone(), Arc::clone(&bigger), cx));
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.layout().lines.len(),
            50,
            "les blocs ajoutés sont mis en page"
        );
        assert_eq!(v.highlighted(), Some((20, 1)));
        assert_eq!(v.scroll_offset(), followed);
        assert!(v.following());
    });

    // Détaché, ailleurs dans le texte : la position choisie tient aussi.
    cx.simulate_event(ScrollEvent {
        position: point(px(300.0), px(150.0)),
        delta: ScrollDelta::Pixels(point(px(0.0), px(200.0))),
        ..Default::default()
    });
    draw(cx);
    let detached = view.read_with(cx, |v, _| v.scroll_offset());
    assert_eq!(detached, followed - 200.0);
    let biggest = Arc::new(grown(&bigger, 20));
    let after = Snapshot {
        revision: next.revision + 1,
        ..snapshot
    };
    view.update(cx, |v, cx| v.receive(after, biggest, cx));
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.layout().lines.len(), 70);
        assert_eq!(v.highlighted(), Some((20, 1)));
        assert_eq!(v.scroll_offset(), detached);
        assert!(!v.following());
    });
}

/// Change les réglages dans le cœur (lecteur hors disque : rien ne s'écrit).
fn patch(session: &Session, patch: SettingsPatch) {
    session.send(Request::Ask(Box::new(move |reader| {
        let _ = reader.update_settings(&patch, Instant::now());
    })));
}

/// Occupe le fil du lecteur `busy` (borné), comme une ouverture de fichier.
fn occupy(session: &Session, busy: Duration) {
    session.send(Request::Ask(Box::new(move |_| std::thread::sleep(busy))));
}

#[gpui::test]
fn creating_the_view_never_waits_for_the_reader(cx: &mut TestAppContext) {
    let session = Arc::new(Session::new(ReaderHandle::spawn(silent_reader)));
    session.send(Request::OpenText {
        markdown: "Un deux trois.".into(),
        source: "test".into(),
    });
    patch(
        &session,
        SettingsPatch {
            reading_size: Some(30.0),
            reading_ruler: Some(true),
            ..Default::default()
        },
    );
    wait_for(&session, "le document", |s| s.has_document);
    occupy(&session, Duration::from_millis(800));

    // La construction seule est chronométrée : `add_window_view` fait
    // ensuite tourner l'exécuteur de test, qui exécute sur ce fil-ci la
    // tâche d'arrière-plan (sur un vrai exécuteur, elle tourne ailleurs).
    let shared = Arc::clone(&session);
    let built = Arc::new(std::sync::Mutex::new(None));
    let seen = Arc::clone(&built);
    let (view, cx) = cx.add_window_view(move |_window, cx| {
        let started = Instant::now();
        let view = ReadingView::new(shared, cx);
        *seen.lock().unwrap() = Some((started.elapsed(), view.font_size(), view.ruler()));
        view
    });
    let (took, size, ruler) = built.lock().unwrap().take().expect("vue construite");
    assert!(
        took < Duration::from_millis(200),
        "la vue se crée sans attendre le fil du lecteur ({took:?})"
    );
    // En attendant, les valeurs par défaut.
    assert_eq!(size, 22.0);
    assert!(!ruler);

    // Les réglages arrivent ensuite (la tâche d'arrière-plan attend le fil
    // du lecteur, au plus 5 s) et sont appliqués.
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.font_size(), 30.0);
        assert!(v.ruler());
    });
}

#[gpui::test]
fn reload_settings_applies_a_new_size_and_lays_out_again(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, &paragraphs(5));
    cx.run_until_parked();
    draw(cx);
    let (size, passes, height) = view.read_with(cx, |v, _| {
        (v.font_size(), v.layout_passes(), v.layout().height)
    });
    assert_eq!(size, 22.0);

    patch(
        &session,
        SettingsPatch {
            reading_size: Some(16.0),
            ..Default::default()
        },
    );
    view.update(cx, |v, cx| v.reload_settings(cx));
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.font_size(), 16.0);
        assert_eq!(
            v.layout_passes(),
            passes + 1,
            "la nouvelle taille refait la mise en page"
        );
        assert!(v.layout().height < height);
    });
}

/// La hauteur naturelle de la police sur la plateforme de test (1,3 × 22),
/// son ascendante et sa descendante arrondies chacune au point comme sur le
/// Mac (`reading::natural_height`) : 29, et non 28,6.
const NATURAL: f32 = 29.0;

#[gpui::test]
fn column_is_capped_and_centered(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois.");
    cx.simulate_resize(size(px(1200.0), px(300.0)));
    draw(cx);
    view.read_with(cx, |v, _| assert_eq!(v.column(), (251.0, 698.0)));
    cx.simulate_resize(size(px(600.0), px(300.0)));
    draw(cx);
    view.read_with(cx, |v, _| assert_eq!(v.column(), (31.0, 538.0)));
    // La fonction pure, que l'éditeur appelle avec sa propre largeur.
    assert_eq!(dysflow_app::reading::column(1200.0), (251.0, 698.0));
    assert_eq!(dysflow_app::reading::column(20.0), (31.0, 0.0));
}

#[gpui::test]
fn lines_follow_the_font_metrics(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, "Un deux.\n\nTrois quatre.");
    cx.run_until_parked();
    draw(cx);
    let n = session.settings().unwrap().line_spacing as f32;
    let h = NATURAL * (1.35 + 0.25 * n);
    view.read_with(cx, |v, _| {
        let lines = &v.layout().lines;
        assert_eq!(lines.len(), 2);
        assert!(
            (lines[0].height - h).abs() < 1e-3,
            "{} ≠ {h}",
            lines[0].height
        );
        assert!((lines[1].y - (lines[0].y + h + 22.0 * 0.6)).abs() < 1e-3);
        // L'éditeur, comme le `TextEditor` du Mac : la hauteur naturelle
        // plus l'interligne (`lineSpacing`, la taille × (0,35 + 0,25 n)).
        let editor = NATURAL + 22.0 * (0.35 + 0.25 * n);
        assert!(
            (v.editor_font().line_height - editor).abs() < 1e-3,
            "{} ≠ {editor}",
            v.editor_font().line_height
        );
    });
}

#[gpui::test]
fn list_marker_is_painted_before_the_first_word_and_read_at_opening(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "- un deux");
    view.read_with(cx, |v, _| {
        let line = &v.layout().lines[0];
        let marker = line.marker.as_ref().expect("une puce");
        assert_eq!(marker.text, "• ");
        assert!(marker.x < line.words[0].x);
        // Et elle est peinte : à l'ouverture, la phrase 0 est la phrase lue
        // et la puce la précède, donc déjà lue, comme sur le Mac
        // (`pastUpTo` = début de la phrase, après la puce).
        assert_eq!(v.marker_ink(0), Some(LIGHT.past()));
        // Une ligne sans puce n'en peint pas.
        assert_eq!(v.marker_ink(1), None);
    });
}

#[gpui::test]
fn list_marker_joins_the_past_with_its_first_word(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "- un deux\n- trois quatre");
    let second = view.read_with(cx, |v, _| {
        v.layout()
            .lines
            .iter()
            .rposition(|l| l.marker.is_some())
            .expect("deux puces")
    });
    assert!(second > 0);
    // Dans le premier élément : la puce du second est encore à lire.
    play_at(&view, cx, (0, 1), 0.0, false);
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.marker_ink(0), Some(LIGHT.past()));
        assert_eq!(v.marker_ink(second), Some(LIGHT.text()));
    });
    // Dès son premier mot, elle est derrière la voix, comme sur le Mac (la
    // puce précède le mot ; `pastUpTo` est le mot).
    play_at(&view, cx, (1, 0), 0.0, false);
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.marker_ink(second), Some(LIGHT.past()));
    });
}

#[gpui::test]
fn code_block_announced_keeps_later_markers_unread(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "- un deux\n\n```\ncode\n```\n\n- trois quatre");
    let (code, markers) = view.read_with(cx, |v, _| {
        let code = v
            .document()
            .blocks
            .iter()
            .find(|b| matches!(b.kind, BlockKindView::Code { .. }))
            .expect("le bloc de code")
            .sentences[0]
            .id;
        let markers: Vec<usize> = v
            .layout()
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.marker.is_some())
            .map(|(i, _)| i)
            .collect();
        (code, markers)
    });
    assert_eq!(markers.len(), 2);
    // Le bloc de code annoncé, sans mot lu : le déjà-lu s'arrête à son début.
    view.update(cx, |v, cx| {
        let snapshot = Snapshot {
            sentence: code,
            word: None,
            ..v.snapshot().clone()
        };
        let doc = Arc::clone(v.document());
        v.receive(snapshot, doc, cx);
    });
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.marker_ink(markers[0]), Some(LIGHT.past()));
        assert_eq!(v.marker_ink(markers[1]), Some(LIGHT.text()));
    });
}

/// Fait lire le mot `at` (phrase, position) à la vue, par un instantané fait
/// main (même révision). Piège : ne jamais faire tourner la boucle ensuite
/// (`tick`, `run_until_parked`), elle relirait l'instantané réel.
fn play_at(
    view: &Entity<ReadingView>,
    cx: &mut VisualTestContext,
    (sentence, word): (usize, usize),
    progress: f32,
    playing: bool,
) {
    view.update(cx, |v, cx| {
        let doc = Arc::clone(v.document());
        let index = doc
            .blocks
            .iter()
            .flat_map(|b| &b.sentences)
            .find(|s| s.id == sentence)
            .and_then(|s| s.words.get(word))
            .map(|w| w.index)
            .expect("le mot existe");
        let snapshot = Snapshot {
            sentence,
            word: Some(index),
            word_progress: progress,
            playing,
            ..v.snapshot().clone()
        };
        v.receive(snapshot, doc, cx);
    });
}

fn ruled(on: bool) -> SettingsView {
    SettingsView {
        reading_ruler: on,
        ..Default::default()
    }
}

/// Ce qui a été peint de ce genre, à la dernière image.
fn marks(v: &ReadingView, mark: Mark) -> Vec<Painted> {
    v.painted()
        .iter()
        .filter(|p| p.mark == mark)
        .cloned()
        .collect()
}

fn one(v: &ReadingView, mark: Mark) -> Painted {
    let found = marks(v, mark);
    assert_eq!(found.len(), 1, "{mark:?} : {found:?}");
    found[0].clone()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// Le haut de la boîte des glyphes de la ligne `line`, en coordonnées de
/// fenêtre : la hauteur naturelle (`NATURAL`) posée au bas de la ligne.
fn glyph_top(v: &ReadingView, line: usize) -> f32 {
    let line = &v.layout().lines[line];
    TOP + line.y - v.scroll_offset() + line.height - NATURAL
}

/// L'abscisse, en fenêtre, de la pastille du mot `word` de la ligne 0.
fn pill_x(v: &ReadingView, word: usize) -> f32 {
    v.column().0 + v.layout().lines[0].words[word].x - 5.0
}

#[gpui::test]
fn band_and_pill_hug_the_word(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    view.update(cx, |v, cx| v.set_settings(&ruled(true), cx));
    play_at(&view, cx, (0, 1), 0.0, false);
    draw(cx);
    view.read_with(cx, |v, _| {
        let (column_x, column_w) = v.column();
        let top = glyph_top(v, 0);
        let b = v.layout().lines[0].words[1].clone();
        let band = one(v, Mark::Band);
        assert!(close(band.bounds.origin.y.as_f32(), top - 7.0), "{band:?}");
        assert!(
            close(band.bounds.size.height.as_f32(), NATURAL + 14.0),
            "{band:?}"
        );
        assert!(close(band.bounds.origin.x.as_f32(), column_x - 9.0));
        assert!(close(band.bounds.size.width.as_f32(), column_w + 18.0));
        assert_eq!(band.radii, [12.0; 4]);
        assert_eq!(band.color, LIGHT.band());
        let pill = one(v, Mark::Pill);
        assert!(close(pill.bounds.origin.y.as_f32(), top - 4.0), "{pill:?}");
        assert!(
            close(pill.bounds.size.height.as_f32(), NATURAL + 8.0),
            "{pill:?}"
        );
        assert!(close(pill.bounds.origin.x.as_f32(), column_x + b.x - 5.0));
        assert!(close(pill.bounds.size.width.as_f32(), b.width + 10.0));
        assert_eq!(pill.radii, [9.0; 4]);
        assert_eq!(pill.color, LIGHT.pill());
        // En pause, rien ne se remplit.
        assert!(marks(v, Mark::Wipe).is_empty());
        // La bande et la pastille passent sous le texte.
        let order: Vec<Mark> = v.painted().iter().map(|p| p.mark).collect();
        assert_eq!(order, [Mark::Band, Mark::Pill]);
    });
}

#[gpui::test]
fn no_band_without_ruler(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    view.update(cx, |v, cx| v.set_settings(&ruled(false), cx));
    play_at(&view, cx, (0, 1), 0.0, false);
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(marks(v, Mark::Band).is_empty());
        one(v, Mark::Pill);
    });
}

#[gpui::test]
fn band_holds_the_line_when_no_word_is_read(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    view.update(cx, |v, cx| v.set_settings(&ruled(true), cx));
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.highlighted(), None);
        let line = v.layout().lines[0].clone();
        let band = one(v, Mark::Band);
        let line_top = TOP + line.y - v.scroll_offset();
        assert!(close(band.bounds.origin.y.as_f32(), line_top - 2.0));
        assert!(close(band.bounds.size.height.as_f32(), line.height + 4.0));
        // Aucun mot lu : ni pastille, ni fond sous la phrase.
        assert!(marks(v, Mark::Pill).is_empty());
        assert_eq!(v.painted().len(), 1);
    });
}

#[gpui::test]
fn past_and_word_ink(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    play_at(&view, cx, (1, 1), 0.0, false);
    draw(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.ink_of(0, 2), Some(LIGHT.past()));
        assert_eq!(v.ink_of(1, 0), Some(LIGHT.past()));
        assert_eq!(v.ink_of(1, 1), Some(LIGHT.word_text()));
        assert_eq!(v.ink_of(1, 2), Some(LIGHT.text()));
        assert_eq!(v.ink_of(1, 9), None);
    });
}

#[gpui::test]
fn wipe_only_while_playing_and_never_in_contrast(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    play_at(&view, cx, (0, 1), 0.5, true);
    draw(cx);
    view.read_with(cx, |v, _| {
        let b = v.layout().lines[0].words[1].clone();
        let pill = one(v, Mark::Pill);
        let wipe = one(v, Mark::Wipe);
        assert!(
            close(wipe.bounds.size.width.as_f32(), 0.5 * b.width + 5.0 + 5.0),
            "{wipe:?}"
        );
        assert_eq!(wipe.bounds.origin, pill.bounds.origin);
        assert_eq!(wipe.bounds.size.height, pill.bounds.size.height);
        assert_eq!(wipe.color, LIGHT.wipe().unwrap());
        assert_eq!(wipe.radii, [9.0, 0.0, 0.0, 9.0]);
        // Peint au-dessus de la pastille (et de la bande, s'il y en a une).
        let order: Vec<Mark> = v.painted().iter().map(|p| p.mark).collect();
        assert!(order.ends_with(&[Mark::Pill, Mark::Wipe]), "{order:?}");
    });
    // Dans le même mot, la voix ne recule pas.
    play_at(&view, cx, (0, 1), 0.2, true);
    draw(cx);
    view.read_with(cx, |v, _| {
        let b = v.layout().lines[0].words[1].clone();
        let wipe = one(v, Mark::Wipe);
        assert!(close(wipe.bounds.size.width.as_f32(), 0.5 * b.width + 10.0));
    });
    // Le thème contrasté passe par celui de gpui-component.
    cx.update(|_, cx| {
        gpui_component::init(cx);
        theme::set_increase_contrast(true, cx);
    });
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(marks(v, Mark::Wipe).is_empty());
        assert_eq!(one(v, Mark::Pill).color, CONTRAST.pill());
    });
}

/// Le remplissage repart de zéro dès que le mot dit change, même en pause
/// (`ReadingTextView.swift:321`) : mis en pause au milieu d'un mot, puis
/// ailleurs et de retour, le mot relancé ne garde pas l'ancienne part.
#[gpui::test]
fn wipe_restarts_when_the_word_changes(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    let wipe_width = |cx: &mut VisualTestContext| {
        view.read_with(cx, |v, _| one(v, Mark::Wipe).bounds.size.width.as_f32())
    };
    play_at(&view, cx, (0, 1), 0.6, true);
    draw(cx);
    let b = view.read_with(cx, |v, _| v.layout().lines[0].words[1].clone());
    assert!(close(wipe_width(cx), 0.6 * b.width + 10.0));
    // Pause au milieu du mot, puis → (le mot suivant) et ← (de retour).
    play_at(&view, cx, (0, 1), 0.6, false);
    draw(cx);
    play_at(&view, cx, (0, 2), 0.0, false);
    draw(cx);
    play_at(&view, cx, (0, 1), 0.0, false);
    draw(cx);
    // La lecture reprend au début du mot : le remplissage aussi.
    play_at(&view, cx, (0, 1), 0.1, true);
    draw(cx);
    assert!(
        close(wipe_width(cx), 0.1 * b.width + 10.0),
        "le remplissage repart de zéro : {}",
        wipe_width(cx)
    );
}

/// Fait passer les images demandées ; rend leur nombre.
fn frames(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.simulate_next_frame(cx))
}

/// Joue le mot A (0, 0), puis le mot B (0, 2) de la même ligne, et avance de
/// 80 ms : la pastille est en chemin. Rend les abscisses de A et de B.
///
/// Avancer l'horloge fait tourner la boucle de rafraîchissement, qui relit
/// l'instantané réel. Le lecteur muet est donc d'abord mené sur A puis sur B :
/// quand la boucle relit, elle ne change que `playing` (la lecture se met en
/// pause), pas le mot.
fn mid_glide(
    session: &Session,
    view: &Entity<ReadingView>,
    cx: &mut VisualTestContext,
) -> (f32, f32) {
    seek(session, cx, 0, 0);
    play_at(view, cx, (0, 0), 0.0, true);
    draw(cx);
    session.send(Request::Command(Command::SeekToWord {
        sentence: 0,
        word: 2,
    }));
    wait_word(session, "le mot B", (0, 2));
    play_at(view, cx, (0, 2), 0.0, true);
    draw(cx);
    assert!(frames(cx) >= 1, "la glissade demande des images");
    cx.executor().advance_clock(Duration::from_millis(80));
    draw(cx);
    view.read_with(cx, |v, _| {
        let (a, b) = (pill_x(v, 0), pill_x(v, 2));
        let x = one(v, Mark::Pill).bounds.origin.x.as_f32();
        assert!(v.animating());
        assert!(a < x && x < b, "{a} < {x} < {b}");
        (a, b)
    })
}

#[gpui::test]
fn glide_ends_and_stops_asking_for_frames(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    let (_, b) = mid_glide(&session, &view, cx);
    assert!(frames(cx) >= 1, "toujours en chemin");
    cx.executor().advance_clock(Duration::from_millis(250));
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(close(one(v, Mark::Pill).bounds.origin.x.as_f32(), b));
        assert!(!v.animating());
    });
    // Arrivée : plus aucune image demandée.
    frames(cx);
    draw(cx);
    assert_eq!(frames(cx), 0, "une glissade finie ne demande plus d'image");
    let updates = view.read_with(cx, |v, _| v.updates());
    cx.executor().advance_clock(Duration::from_millis(250));
    draw(cx);
    assert_eq!(frames(cx), 0);
    view.read_with(cx, |v, _| assert_eq!(v.updates(), updates));
}

#[gpui::test]
fn reduce_motion_mid_glide_jumps_to_target(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    let (_, b) = mid_glide(&session, &view, cx);
    cx.update(|_, cx| {
        gpui_component::init(cx);
        desktop::apply(
            Prefs {
                reduce_motion: true,
                ..Default::default()
            },
            cx,
        )
    });
    draw(cx);
    view.read_with(cx, |v, _| {
        let pill = one(v, Mark::Pill);
        assert!(close(pill.bounds.origin.x.as_f32(), b));
        assert!(!v.animating());
    });
    frames(cx);
    draw(cx);
    assert_eq!(frames(cx), 0, "réduire les animations arrête les images");
    // Le mot suivant se pose, sans glisser.
    play_at(&view, cx, (1, 0), 0.0, true);
    draw(cx);
    view.read_with(cx, |v, _| assert!(!v.animating()));
    assert_eq!(frames(cx), 0);
}

#[gpui::test]
fn reduce_motion_fills_the_whole_word(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    cx.update(|_, cx| {
        gpui_component::init(cx);
        desktop::apply(
            Prefs {
                reduce_motion: true,
                ..Default::default()
            },
            cx,
        )
    });
    play_at(&view, cx, (0, 1), 0.3, true);
    draw(cx);
    view.read_with(cx, |v, _| {
        // Le remplissage saute au bout du mot : toute la pastille.
        let pill = one(v, Mark::Pill);
        let wipe = one(v, Mark::Wipe);
        assert!(close(
            wipe.bounds.size.width.as_f32(),
            pill.bounds.size.width.as_f32()
        ));
        assert_eq!(wipe.radii, [9.0; 4]);
    });
}

#[gpui::test]
fn pause_never_glides(cx: &mut TestAppContext) {
    let (_session, view, cx) = open(cx, "Un deux trois. Quatre cinq six.");
    play_at(&view, cx, (0, 0), 0.0, false);
    draw(cx);
    play_at(&view, cx, (0, 2), 0.0, false);
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(!v.animating());
        assert!(close(
            one(v, Mark::Pill).bounds.origin.x.as_f32(),
            pill_x(v, 2)
        ));
    });
    frames(cx);
    draw(cx);
    assert_eq!(frames(cx), 0, "en pause, rien ne demande d'image");
}

#[gpui::test]
fn scroll_glides_to_the_line_then_stops(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, &paragraphs(40));
    // Comme `mid_glide` : le lecteur muet est mené sur chaque mot, pour que
    // la boucle, quand l'horloge avance, ne ramène pas un autre mot.
    seek(&session, cx, 25, 0);
    play_at(&view, cx, (25, 0), 0.0, true);
    draw(cx);
    let start = view.read_with(cx, |v, _| v.scroll_offset());
    assert!(start > 0.0);
    session.send(Request::Command(Command::SeekToWord {
        sentence: 28,
        word: 0,
    }));
    wait_word(&session, "trois lignes plus bas", (28, 0));
    play_at(&view, cx, (28, 0), 0.0, true);
    draw(cx);
    cx.executor().advance_clock(Duration::from_millis(100));
    draw(cx);
    let midway = view.read_with(cx, |v, _| {
        assert!(v.animating());
        v.scroll_offset()
    });
    assert!(midway > start, "{start} < {midway}");
    cx.executor().advance_clock(Duration::from_millis(250));
    draw(cx);
    let end = view.read_with(cx, |v, _| {
        assert!(!v.animating());
        v.scroll_offset()
    });
    assert!(midway < end, "{midway} < {end}");
    frames(cx);
    draw(cx);
    assert_eq!(
        frames(cx),
        0,
        "un défilement arrivé ne demande plus d'image"
    );
    // Arrivé là où `follow()` pose la ligne, à 35 %.
    view.update(cx, |v, cx| v.follow(cx));
    draw(cx);
    view.read_with(cx, |v, _| assert_eq!(v.scroll_offset(), end));
}

#[gpui::test]
fn wheel_stops_the_scroll_glide(cx: &mut TestAppContext) {
    let (session, view, cx) = open(cx, &paragraphs(40));
    seek(&session, cx, 25, 0);
    play_at(&view, cx, (25, 0), 0.0, true);
    draw(cx);
    play_at(&view, cx, (28, 0), 0.0, true);
    draw(cx);
    let at = view.read_with(cx, |v, _| {
        assert!(v.animating());
        v.scroll_offset()
    });
    cx.simulate_event(ScrollEvent {
        position: point(px(300.0), px(150.0)),
        delta: ScrollDelta::Pixels(point(px(0.0), px(40.0))),
        ..Default::default()
    });
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(!v.animating(), "la molette arrête la glissade");
        assert_eq!(v.scroll_offset(), at - 40.0);
    });
    frames(cx);
    draw(cx);
    assert_eq!(frames(cx), 0);
}
