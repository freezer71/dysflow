//! La fenêtre principale, en headless : un vrai lecteur muet
//! (`silent_reader`) sur son fil, la plateforme de test de GPUI. Aucune
//! fenêtre réelle, aucune boîte d'ouverture réelle, aucun vrai
//! presse-papiers, aucun son. Les fichiers viennent d'un dossier temporaire.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::reader::build::silent_reader;
use dysflow::reader::command::Command;
use dysflow::reader::handle::{ReaderHandle, Request};
use dysflow::reader::view::Snapshot;
use dysflow_app::help;
use dysflow_app::inputs::{self, key_press, open_path, paste_with};
use dysflow_app::keymap::{action, Action, KeyPress, Modifier};
use dysflow_app::session::Session;
use dysflow_app::window::{status_text, MainWindow};
use gpui::{
    point, px, size, Entity, ExternalPaths, FileDropEvent, Keystroke, Modifiers, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext,
};

/// Un dossier temporaire propre au test, retiré à la fin.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("dysflow-app-window-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dossier temporaire");
        Scratch(dir)
    }

    fn file(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, content).expect("fichier temporaire");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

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

fn open_text(session: &Session, markdown: &str) {
    session.send(Request::OpenText {
        markdown: markdown.into(),
        source: "test".into(),
    });
    wait_for(session, "le texte", |s| s.has_document && s.revision >= 1);
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// Un tour de la boucle de rafraîchissement (horloge simulée), puis un rendu.
fn tick(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    draw(cx);
}

/// La fenêtre principale dans une fenêtre de test de 800 × 500, sous la
/// racine de gpui-component, comme dans `run`.
fn window<'a>(
    cx: &'a mut TestAppContext,
    session: &Arc<Session>,
    initial: Option<PathBuf>,
) -> (Entity<MainWindow>, &'a mut VisualTestContext) {
    cx.update(gpui_component::init);
    let slot: Rc<RefCell<Option<Entity<MainWindow>>>> = Rc::default();
    let shared = Arc::clone(session);
    let out = Rc::clone(&slot);
    let (_, cx) = cx.add_window_view(move |window, cx| {
        let main = MainWindow::build(shared, initial, window, cx);
        *out.borrow_mut() = Some(main.clone());
        gpui_component::Root::new(main, window, cx)
    });
    cx.simulate_resize(size(px(800.0), px(500.0)));
    cx.run_until_parked();
    draw(cx);
    let main = slot.borrow().clone().expect("la fenêtre principale");
    (main, cx)
}

fn status(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> String {
    main.read_with(cx, |m, _| m.status_line())
}

/// La touche de commande du système, pour `simulate_keystrokes`.
fn command(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("cmd-{key}")
    } else {
        format!("ctrl-{key}")
    }
}

#[gpui::test]
fn argument_path_is_opened(cx: &mut TestAppContext) {
    let dir = Scratch::new("argument");
    let path = dir.file("notes.md", b"# Titre\n\nUne phrase. Une autre.");
    let session = session();
    let (main, cx) = window(cx, &session, Some(path));
    // L'ouverture attend le fil du lecteur sur l'exécuteur d'arrière-plan.
    cx.run_until_parked();
    wait_for(&session, "le fichier en argument", |s| s.revision >= 1);
    assert!(session.snapshot().has_document);
    assert_eq!(session.document().sentence_count, 3);
    tick(cx);
    main.read_with(cx, |m, _| assert_eq!(m.error(), None));
}

#[gpui::test]
fn dropped_file_is_opened(cx: &mut TestAppContext) {
    let dir = Scratch::new("drop");
    let path = dir.file("depose.txt", "Un texte déposé. Deux phrases.".as_bytes());
    let session = session();
    let (_main, cx) = window(cx, &session, None);
    let at = point(px(400.0), px(250.0));
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths: ExternalPaths([path].into_iter().collect()),
    });
    cx.simulate_event(FileDropEvent::Submit { position: at });
    cx.run_until_parked();
    wait_for(&session, "le fichier déposé", |s| s.revision >= 1);
    let words: Vec<String> = session
        .document()
        .blocks
        .iter()
        .flat_map(|b| &b.sentences)
        .flat_map(|s| &s.words)
        .map(|w| w.text.clone())
        .collect();
    assert_eq!(words.first().map(String::as_str), Some("Un"));
    assert!(words.iter().any(|w| w == "déposé."));
}

#[gpui::test]
fn dropped_markdown_file_is_opened(cx: &mut TestAppContext) {
    // Une extension que la fenêtre ne connaît pas : le cœur lit le texte
    // à ses octets, comme l'app Mac.
    let dir = Scratch::new("drop-markdown");
    let path = dir.file(
        "notes.markdown",
        b"# Notes\n\nUne phrase en Markdown. Une autre.",
    );
    let session = session();
    let (main, cx) = window(cx, &session, None);
    let at = point(px(400.0), px(250.0));
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths: ExternalPaths([path].into_iter().collect()),
    });
    cx.simulate_event(FileDropEvent::Submit { position: at });
    cx.run_until_parked();
    wait_for(&session, "le .markdown déposé", |s| s.revision >= 1);
    assert_eq!(session.document().sentence_count, 3);
    main.read_with(cx, |m, _| assert_eq!(m.error(), None));
}

#[gpui::test]
fn refused_file_keeps_current_document(cx: &mut TestAppContext) {
    let dir = Scratch::new("refus");
    let session = session();
    open_text(&session, "Le document courant. Il reste.");
    let revision = session.snapshot().revision;
    let (main, cx) = window(cx, &session, None);

    // Un chemin qui n'existe pas : le cœur le refuse, son erreur est dans
    // la barre.
    let missing = dir.0.join("absent.md");
    let refused = open_path(&session, &missing).expect_err("un fichier absent est refusé");
    assert!(!refused.is_empty());
    main.update(cx, |m, cx| m.open(missing.clone(), cx));
    cx.run_until_parked();
    let line = main.read_with(cx, |m, cx| {
        status_text(&m.reading().read(cx).snapshot().clone(), m.error())
    });
    assert!(line.contains(&refused), "{line}");
    assert!(status(&main, cx).contains(&refused));
    assert_eq!(session.snapshot().revision, revision);

    // Un PDF illisible : le cœur le refuse, son erreur est dans la barre.
    let pdf = dir.file("casse.pdf", b"%PDF-1.7\nceci n'est pas un PDF");
    let core = open_path(&session, &pdf).expect_err("un PDF illisible est refusé");
    assert!(!core.is_empty());
    main.update(cx, |m, cx| m.open(pdf.clone(), cx));
    cx.run_until_parked();
    let line = main.read_with(cx, |m, cx| {
        status_text(&m.reading().read(cx).snapshot().clone(), m.error())
    });
    assert!(line.contains(&core), "{line}");
    assert!(status(&main, cx).contains(&core));
    assert_eq!(session.snapshot().revision, revision);
    assert_eq!(session.document().sentence_count, 2);

    // La prochaine ouverture réussie efface l'erreur.
    let good = dir.file("bon.md", b"Un bon fichier.");
    main.update(cx, |m, cx| m.open(good, cx));
    cx.run_until_parked();
    wait_for(&session, "le bon fichier", |s| s.revision > revision);
    main.read_with(cx, |m, _| assert_eq!(m.error(), None));
    assert!(!status(&main, cx).contains(&core));
}

#[gpui::test]
fn empty_clipboard_keeps_current_document(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Le document courant. Il reste.");
    let revision = session.snapshot().revision;

    let refused = paste_with(&session, || Err::<String, _>("presse-papiers vide"))
        .expect_err("rien à coller");
    assert!(refused.contains("presse-papiers vide"));
    let blank = paste_with(&session, || Ok::<_, String>("  \n ".into())).expect_err("blanc");
    assert!(!blank.is_empty());
    assert_eq!(session.snapshot().revision, revision);

    // Par la fenêtre et ⌘V, avec le presse-papiers injecté.
    let (main, cx) = window(cx, &session, None);
    main.update(cx, |m, _| {
        m.set_clipboard(|| Err("rien dans le presse-papiers".to_string()))
    });
    cx.simulate_keystrokes(&command("v"));
    cx.run_until_parked();
    assert!(status(&main, cx).contains("rien dans le presse-papiers"));
    assert_eq!(session.snapshot().revision, revision);

    // Un vrai texte injecté passe, et l'erreur s'efface.
    main.update(cx, |m, _| {
        m.set_clipboard(|| Ok("Texte collé. Fin.".to_string()))
    });
    cx.simulate_keystrokes(&command("v"));
    cx.run_until_parked();
    wait_for(&session, "le texte collé", |s| s.revision > revision);
    main.read_with(cx, |m, _| assert_eq!(m.error(), None));
}

#[gpui::test]
fn keys_reach_the_reader(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six. Sept huit.");
    let (_main, cx) = window(cx, &session, None);
    assert!(!session.snapshot().playing);
    cx.simulate_keystrokes("space");
    wait_for(&session, "la lecture", |s| s.playing);
    cx.simulate_keystrokes("space");
    wait_for(&session, "la pause", |s| !s.playing);
    cx.simulate_keystrokes("right");
    wait_for(&session, "la phrase suivante", |s| s.sentence == 1);
    // Une touche de ponctuation par le caractère produit : + accélère.
    let speed = session.snapshot().speed;
    cx.simulate_keystrokes("shift-=->+");
    wait_for(&session, "plus vite", |s| s.speed > speed + 0.05);
}

#[gpui::test]
fn help_lists_every_key(cx: &mut TestAppContext) {
    for modifier in [Modifier::Command, Modifier::Control] {
        let rows = help::rows(modifier);
        // Chaque ligne d'aide dit vrai : ses touches mènent à une action.
        let mut listed = Vec::new();
        for row in &rows {
            assert!(!row.label.is_empty() && !row.keys.is_empty());
            assert!(!row.presses.is_empty(), "{} : aucune touche", row.keys);
            for press in &row.presses {
                let found = action(press, modifier)
                    .unwrap_or_else(|| panic!("{} : {press:?} ne fait rien", row.keys));
                listed.push(found);
            }
        }
        // Et chaque action que le clavier peut produire a sa ligne, sauf
        // ⌘Q sur le Mac (Ruling 34 : l'aide du Mac ne change pas), qui
        // quitte sans ligne ; Ctrl+Q a la sienne.
        let bindings = every_binding(modifier);
        assert!(
            bindings.iter().any(|(_, found)| *found == Action::Quit),
            "{modifier:?} : la touche Quitter existe"
        );
        for (press, found) in bindings {
            if modifier == Modifier::Command && found == Action::Quit {
                assert!(
                    !listed.contains(&found),
                    "⌘Q ({press:?}) n'a pas de ligne d'aide sur le Mac"
                );
                continue;
            }
            assert!(
                listed.contains(&found),
                "{found:?} ({press:?}) n'a pas de ligne d'aide"
            );
        }
    }

    // `?` montre l'aide, Échap la ferme sans fermer la fenêtre.
    let session = session();
    let (main, cx) = window(cx, &session, None);
    cx.simulate_keystrokes("shift-/->?");
    main.read_with(cx, |m, _| assert!(m.help_visible()));
    cx.simulate_keystrokes("escape");
    main.read_with(cx, |m, _| assert!(!m.help_visible()));
    assert_eq!(cx.windows().len(), 1);
}

/// L'aide n'a pas de voile (`PanelContent.swift:80-144`) : une carte
/// centrée, et un clic sur le texte à côté va à la lecture.
#[gpui::test]
fn help_has_no_veil(cx: &mut TestAppContext) {
    let session = session();
    // Assez de texte pour défiler, et pour en avoir sous la carte et à côté.
    let text: Vec<String> = (0..300).map(|i| format!("Phrase {i}.")).collect();
    open_text(&session, &text.join(" "));
    let (main, cx) = window(cx, &session, None);
    tick(cx);
    cx.simulate_keystrokes("shift-/->?");
    draw(cx);
    main.read_with(cx, |m, _| assert!(m.help_visible()));
    let card = cx.debug_bounds("help-card").expect("la carte de l'aide");
    let reading = main.read_with(cx, |m, _| m.reading().clone());
    let word_at = |cx: &mut VisualTestContext, inside: bool| {
        (1..300)
            .find_map(|sentence| {
                let at = reading.read_with(cx, |v, _| v.word_position(sentence, 0))?;
                (card.contains(&at) == inside).then_some((sentence, at))
            })
            .expect("une phrase")
    };

    // La carte garde ses clics : un mot caché dessous ne se lit pas.
    let (_, hidden) = word_at(cx, true);
    cx.simulate_click(hidden, Modifiers::none());
    tick(cx);
    // Le fil du lecteur traite les requêtes dans l'ordre : sa réponse à
    // celle-ci vient après un éventuel déplacement demandé par le clic.
    let after = session
        .ask(|r| dysflow::reader::view::snapshot(r))
        .expect("le lecteur répond");
    assert_eq!(
        after.sentence, 0,
        "un clic sur la carte ne bouge pas la lecture"
    );
    // …et sa molette : la lecture ne défile pas dessous.
    let scroll = reading.read_with(cx, |v, _| v.scroll_offset());
    cx.simulate_event(ScrollEvent {
        position: card.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
        ..Default::default()
    });
    draw(cx);
    assert_eq!(
        reading.read_with(cx, |v, _| v.scroll_offset()),
        scroll,
        "la molette sur la carte ne fait pas défiler la lecture"
    );

    // À côté de la carte, rien ne prend le clic : il va au texte.
    let (sentence, at) = word_at(cx, false);
    cx.simulate_click(at, Modifiers::none());
    wait_for(&session, "le clic à côté de l'aide", |s| {
        s.sentence == sentence
    });
    tick(cx);
    let focus = main.read_with(cx, |m, _| m.focus_handle().clone());
    assert!(
        cx.update(|window, _| focus.is_focused(window)),
        "les touches vont à la lecture"
    );
}

/// Toutes les actions que `keymap` donne, sur toutes les touches nommées et
/// tous les caractères ASCII imprimables, seuls, avec Maj ou avec la touche
/// de commande.
fn every_binding(modifier: Modifier) -> Vec<(KeyPress, Action)> {
    let named = [
        "space",
        "escape",
        "home",
        "end",
        "left",
        "right",
        "up",
        "down",
        "enter",
        "tab",
        "backspace",
        "delete",
        "pageup",
        "pagedown",
    ];
    let mut keys: Vec<String> = named.iter().map(|k| k.to_string()).collect();
    keys.extend((0x21u8..0x7f).map(|b| (b as char).to_string()));
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for key in keys {
        for (shift, cmd) in [(false, false), (true, false), (false, true), (true, true)] {
            let press = KeyPress {
                key: key.clone(),
                shift,
                platform: cmd && modifier == Modifier::Command,
                control: cmd && modifier == Modifier::Control,
                ..KeyPress::default()
            };
            if let Some(a) = action(&press, modifier) {
                if seen.insert(format!("{a:?}")) {
                    found.push((press, a));
                }
            }
        }
    }
    assert!(
        found.len() > 15,
        "le clavier donne au moins les actions de la spec"
    );
    found
}

#[gpui::test]
fn transport_buttons_send_commands(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux. Trois quatre. Cinq six. Sept huit.");
    let (main, cx) = window(cx, &session, None);
    tick(cx);
    let focus = main.read_with(cx, |m, _| m.focus_handle().clone());
    let focused = |cx: &mut VisualTestContext| cx.update(|window, _| focus.is_focused(window));
    assert!(focused(cx), "le focus est sur la vue de lecture");

    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} est affiché"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
        draw(cx);
    };

    click(cx, "transport-next");
    wait_for(&session, "phrase suivante", |s| s.sentence == 1);
    assert!(focused(cx), "phrase suivante ne prend pas le focus");
    click(cx, "transport-next");
    wait_for(&session, "phrase suivante", |s| s.sentence == 2);
    click(cx, "transport-previous");
    wait_for(&session, "phrase précédente", |s| s.sentence == 1);
    assert!(focused(cx), "phrase précédente ne prend pas le focus");
    tick(cx);
    click(cx, "transport-play");
    wait_for(&session, "lecture", |s| s.playing);
    assert!(focused(cx), "lecture ne prend pas le focus");
    tick(cx);
    click(cx, "transport-play");
    wait_for(&session, "pause", |s| !s.playing);
    // Espace après un clic sur un bouton lit, il ne rappuie pas le bouton.
    cx.simulate_keystrokes("space");
    wait_for(&session, "lecture au clavier", |s| s.playing);
    session.send(Request::Command(Command::Pause));
    wait_for(&session, "pause", |s| !s.playing);
    tick(cx);

    // La vitesse : un menu des vitesses usuelles (0,75 · 1 · 1,25 · 1,5 · 2).
    click(cx, "transport-speed");
    assert!(!focused(cx), "le menu ouvert a le focus, pour ses flèches");
    click(cx, "speed-1.25");
    wait_for(&session, "vitesse 1,25", |s| (s.speed - 1.25).abs() < 0.001);
    draw(cx);
    assert!(
        focused(cx),
        "le menu des vitesses rend le focus à la lecture"
    );
}

/// Un clic au milieu d'un élément de la barre, puis un rendu.
fn click_on(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} est affiché"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
fn timeline_click_seeks_to_the_sentence(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux. Trois quatre. Cinq six. Sept huit.");
    let (main, cx) = window(cx, &session, None);
    tick(cx);
    let focus = main.read_with(cx, |m, _| m.focus_handle().clone());
    let timeline = cx
        .debug_bounds("transport-timeline")
        .expect("la frise est affichée");
    assert!(timeline.size.width > px(80.0), "la frise prend la place");
    // Aux trois quarts de la frise : la phrase 3 (sur 0…3).
    let at = point(
        timeline.origin.x + timeline.size.width * 0.75,
        timeline.center().y,
    );
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    wait_for(&session, "la phrase sous le clic", |s| s.sentence == 3);
    assert!(
        cx.update(|window, _| focus.is_focused(window)),
        "la frise ne prend pas le focus"
    );
}

#[gpui::test]
fn volume_popover_mutes(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux. Trois quatre.");
    let (_main, cx) = window(cx, &session, None);
    tick(cx);
    assert!(!session.snapshot().muted);
    click_on(cx, "transport-volume");
    assert!(
        cx.debug_bounds("volume-slider").is_some(),
        "la bulle montre le curseur"
    );
    click_on(cx, "volume-mute");
    wait_for(&session, "le son coupé", |s| s.muted);
}

#[gpui::test]
fn volume_slider_sets_and_saves_the_volume(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux. Trois quatre.");
    session.send(Request::Command(Command::SetVolume(0.5)));
    wait_for(&session, "le volume de départ", |s| {
        (s.volume - 0.5).abs() < 0.001
    });
    let (_main, cx) = window(cx, &session, None);
    tick(cx);
    click_on(cx, "transport-volume");
    // Les trois quarts du curseur : 150 %, au pas de 5 %.
    let slider = cx.debug_bounds("volume-slider").expect("le curseur");
    let at = point(
        slider.origin.x + slider.size.width * 0.75,
        slider.center().y,
    );
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    wait_for(&session, "le volume du geste", |s| {
        (s.volume - 1.5).abs() < 0.001
    });
    let saved = session.settings().expect("les réglages").volume;
    assert!(
        (saved - 1.5).abs() < 0.001,
        "le volume s'enregistre : {saved}"
    );
}

#[gpui::test]
fn output_menu_lists_the_injected_devices(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux. Trois quatre.");
    let (main, cx) = window(cx, &session, None);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let bar = main.read_with(cx, |m, _| m.bar().clone());
    bar.update(cx, |bar, cx| {
        bar.set_output_source(
            Arc::new(move || {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                vec!["Casque".into()]
            }),
            cx,
        )
    });
    tick(cx);
    assert!(calls.load(std::sync::atomic::Ordering::SeqCst) >= 1);
    assert_eq!(bar.read_with(cx, |b, _| b.outputs().to_vec()), ["Casque"]);
    let focus = main.read_with(cx, |m, _| m.focus_handle().clone());

    click_on(cx, "transport-output");
    click_on(cx, "output-Casque");
    let chosen = session.settings().expect("les réglages").output_device;
    assert_eq!(chosen, "Casque");
    assert!(
        cx.update(|window, _| focus.is_focused(window)),
        "le menu des sorties rend le focus à la lecture"
    );
}

/// Un lecteur muet qui veut écrire ses réglages sans savoir où :
/// `update_settings` applique, puis refuse (« répertoire de configuration
/// introuvable »). Rien ne s'écrit sur le disque.
fn unsaving_session() -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(|| {
        let mut reader = silent_reader();
        reader.set_persistent(true);
        reader.set_config_path(None);
        reader
    })))
}

/// Ce que l'interface dit dans les deux langues, pour un message qui peut
/// être l'un ou l'autre.
fn says(status: &str, en: &str, fr: &str) -> bool {
    status.starts_with(en) || status.starts_with(fr)
}

#[gpui::test]
fn refused_output_reverts_and_says_so(cx: &mut TestAppContext) {
    let session = unsaving_session();
    open_text(&session, "Un deux. Trois quatre.");
    let (main, cx) = window(cx, &session, None);
    let bar = main.read_with(cx, |m, _| m.bar().clone());
    bar.update(cx, |bar, cx| {
        bar.set_output_source(Arc::new(|| vec!["Casque".into()]), cx)
    });
    tick(cx);
    let focus = main.read_with(cx, |m, _| m.focus_handle().clone());

    click_on(cx, "transport-output");
    click_on(cx, "output-Casque");
    // La réponse du lecteur s'attend sur l'exécuteur d'arrière-plan.
    let deadline = Instant::now() + Duration::from_secs(5);
    while bar.read_with(cx, |b, _| b.output_device().to_string()) == "Casque" {
        assert!(
            Instant::now() < deadline,
            "la sortie refusée ne revient jamais"
        );
        cx.run_until_parked();
    }
    draw(cx);
    assert_eq!(bar.read_with(cx, |b, _| b.output_device().to_string()), "");
    let status = status(&main, cx);
    assert!(
        says(
            &status,
            "Audio output not saved: ",
            "Sortie audio non enregistrée : "
        ),
        "les lignes d'état le disent : {status}"
    );
    // Le son revient lui aussi à la sortie du système.
    let applied = session.settings().expect("les réglages").output_device;
    assert_eq!(applied, "");
    assert!(cx.update(|window, _| focus.is_focused(window)));
}

#[gpui::test]
fn refused_volume_says_so(cx: &mut TestAppContext) {
    let session = unsaving_session();
    open_text(&session, "Un deux. Trois quatre.");
    let (main, cx) = window(cx, &session, None);
    tick(cx);
    click_on(cx, "transport-volume");
    let slider = cx.debug_bounds("volume-slider").expect("le curseur");
    cx.simulate_click(slider.center(), Modifiers::none());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        cx.run_until_parked();
        let status = status(&main, cx);
        if says(&status, "Volume not saved: ", "Volume non enregistré : ") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "le refus n'est jamais dit : {status}"
        );
    }
    // Le réglage reste appliqué : le son suit le geste.
    wait_for(&session, "le volume du geste", |s| {
        (s.volume - 1.0).abs() < 0.001
    });
}

#[gpui::test]
fn close_key_pauses_and_closes_the_window(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six.");
    let (_main, cx) = window(cx, &session, None);
    cx.simulate_keystrokes("space");
    wait_for(&session, "la lecture", |s| s.playing);
    assert_eq!(cx.windows().len(), 1);
    cx.simulate_keystrokes(&command("w"));
    cx.run_until_parked();
    wait_for(&session, "la pause à la fermeture", |s| !s.playing);
    assert!(cx.windows().is_empty(), "⌘W ferme la fenêtre");
}

/// ⌘W avec les réglages ouverts : les deux fenêtres se ferment, aucune ne
/// reste orpheline.
#[gpui::test]
fn close_key_also_closes_the_settings(cx: &mut TestAppContext) {
    let session = session();
    let (main, cx) = window(cx, &session, None);
    cx.simulate_keystrokes(&command(","));
    tick(cx);
    assert!(
        main.read_with(cx, |m, _| m.settings_window()).is_some(),
        "les réglages sont ouverts"
    );
    assert_eq!(cx.windows().len(), 2, "le lecteur et ses réglages");
    cx.simulate_keystrokes(&command("w"));
    cx.run_until_parked();
    assert!(cx.windows().is_empty(), "aucune fenêtre ne reste");
    assert!(main.read_with(cx, |m, _| m.settings_window()).is_none());
}

/// Décision de l'utilisateur : Échap en dernier recours ne fait rien. Rien
/// d'ouvert (ni aide, ni recherche, ni sommaire, ni réglages, ni éditeur) :
/// la fenêtre reste ouverte, la lecture continue ; seul ⌘W ferme.
#[gpui::test]
fn escape_does_nothing_when_nothing_is_open(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six.");
    let (main, cx) = window(cx, &session, None);
    cx.simulate_keystrokes("space");
    wait_for(&session, "la lecture", |s| s.playing);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        cx.windows().len(),
        1,
        "Échap sans rien d'ouvert ne ferme pas"
    );
    main.read_with(cx, |m, _| {
        assert_eq!(m.panel(), None);
        assert!(!m.help_visible());
        assert!(!m.search_visible());
    });
    let s = session
        .ask(|r| dysflow::reader::view::snapshot(r))
        .expect("le lecteur répond");
    assert!(s.playing, "Échap n'arrête pas la lecture");
    cx.simulate_keystrokes(&command("w"));
    cx.run_until_parked();
    assert!(cx.windows().is_empty(), "⌘W ferme");
}

#[gpui::test]
fn copy_puts_the_sentence_on_the_clipboard(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six.");
    session.send(Request::Command(Command::Sentences(1)));
    wait_for(&session, "la deuxième phrase", |s| s.sentence == 1);
    let (main, cx) = window(cx, &session, None);
    tick(cx);
    cx.simulate_keystrokes(&command("c"));
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Quatre cinq six."));
    assert!(!status(&main, cx).is_empty(), "la copie se dit");
}

#[gpui::test]
fn open_key_prompts_for_a_file(cx: &mut TestAppContext) {
    let dir = Scratch::new("prompt");
    let path = dir.file("choisi.md", b"Choisi dans la boite. Fin.");
    let session = session();
    let (_main, cx) = window(cx, &session, None);
    cx.simulate_keystrokes(&command("o"));
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths(), "⌘O ouvre la boîte du système");
    let chosen = path.clone();
    cx.simulate_path_prompt_response(move |options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![chosen])
    });
    cx.run_until_parked();
    wait_for(&session, "le fichier choisi", |s| s.revision >= 1);
    assert_eq!(session.document().sentence_count, 2);
}

#[gpui::test]
fn idle_window_does_not_redraw(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux trois. Quatre cinq six.");
    let (main, cx) = window(cx, &session, None);
    tick(cx);
    tick(cx);
    // Chaque `notify` de la fenêtre ou de la vue de lecture demande une
    // image : au repos, cinq secondes d'images dessinées n'en demandent
    // aucune.
    let notified = Rc::new(std::cell::Cell::new(0usize));
    let reading = main.read_with(cx, |m, _| m.reading().clone());
    cx.update(|_, cx| {
        let count = Rc::clone(&notified);
        cx.observe(&main, move |_, _| count.set(count.get() + 1))
            .detach();
        let count = Rc::clone(&notified);
        cx.observe(&reading, move |_, _| count.set(count.get() + 1))
            .detach();
    });
    let renders = main.read_with(cx, |m, _| m.renders());
    for _ in 0..20 {
        tick(cx);
    }
    assert_eq!(notified.get(), 0, "au repos, rien ne demande d'image");
    assert!(main.read_with(cx, |m, _| m.renders()) > renders);
    // Contrôle de la mesure : un changement du lecteur, lui, en demande.
    session.send(Request::Command(Command::Sentences(1)));
    wait_for(&session, "la phrase suivante", |s| s.sentence == 1);
    tick(cx);
    assert!(notified.get() > 0, "la mesure voit les changements");
}

#[test]
fn punctuation_keys_follow_the_layout() {
    let stroke = |key: &str, shift: bool, key_char: Option<&str>| Keystroke {
        modifiers: Modifiers {
            shift,
            ..Modifiers::default()
        },
        key: key.into(),
        key_char: key_char.map(str::to_string),
    };
    let mac = Modifier::Command;
    // AZERTY : ? est Maj+, ; + est Maj+= ; / est Maj+: .
    assert_eq!(
        action(&key_press(&stroke(",", true, Some("?"))), mac),
        Some(Action::ShowHelp)
    );
    assert_eq!(
        action(&key_press(&stroke("=", true, Some("+"))), mac),
        Some(Action::Reader(Command::ChangeSpeed(0.1)))
    );
    assert_eq!(
        action(&key_press(&stroke(":", true, Some("/"))), mac),
        Some(Action::OpenSearch)
    );
    assert_eq!(
        action(&key_press(&stroke("-", false, Some("-"))), mac),
        Some(Action::Reader(Command::ChangeSpeed(-0.1)))
    );
    // US : ? est Maj+/.
    assert_eq!(
        action(&key_press(&stroke("/", true, Some("?"))), mac),
        Some(Action::ShowHelp)
    );
    // Les lettres gardent leur touche et Maj : ⇧N, résultat suivant.
    assert_eq!(
        action(&key_press(&stroke("n", true, Some("N"))), mac),
        Some(Action::Reader(Command::SearchAdvance(1)))
    );
    // Une touche nommée garde son nom.
    assert_eq!(
        action(&key_press(&stroke("space", false, Some(" "))), mac),
        Some(Action::Reader(Command::TogglePlay))
    );
    // La commande et sa touche, sans caractère produit : ⌘, ouvre les réglages.
    let settings = Keystroke {
        modifiers: Modifiers {
            platform: true,
            ..Modifiers::default()
        },
        key: ",".into(),
        key_char: None,
    };
    assert_eq!(
        action(&key_press(&settings), mac),
        Some(Action::OpenSettings)
    );
    let expected = if cfg!(target_os = "macos") {
        Modifier::Command
    } else {
        Modifier::Control
    };
    assert_eq!(inputs::command_modifier(), expected);
}

/// La plus petite fenêtre (420 × 260) et un titre très long : les boutons
/// de l'en-tête perdent leurs intitulés, le titre se coupe, aucun ne sort
/// de la fenêtre.
#[gpui::test]
fn narrow_header_keeps_every_button_inside(cx: &mut TestAppContext) {
    let session = session();
    open_text(
        &session,
        "# Un titre de document vraiment très long, bien plus long que l'en-tête \
         d'une petite fenêtre ne pourra jamais le montrer en entier\n\nUne phrase. Une autre.",
    );
    let (main, cx) = window(cx, &session, None);
    cx.simulate_resize(size(px(420.0), px(260.0)));
    cx.run_until_parked();
    tick(cx);
    let inside = gpui::Bounds::new(point(px(0.0), px(0.0)), size(px(420.0), px(260.0)));
    let title = cx.debug_bounds("breadcrumb").expect("le fil d'Ariane");
    let paste = cx.debug_bounds("paste").expect("Coller");
    assert!(
        title.right() <= paste.left(),
        "le titre se coupe avant les boutons : {title:?}, {paste:?}"
    );
    every_header_button_inside(cx, inside);
    // La recherche ouverte serre son champ, pas les boutons.
    cx.simulate_keystrokes("/");
    tick(cx);
    assert!(main.read_with(cx, |m, _| m.search_visible()));
    assert!(
        cx.debug_bounds("search-result").is_some(),
        "la recherche est affichée"
    );
    every_header_button_inside(cx, inside);
}

fn every_header_button_inside(cx: &mut VisualTestContext, inside: gpui::Bounds<gpui::Pixels>) {
    for selector in [
        "paste",
        "header-contents",
        "header-search",
        "header-edit",
        "settings",
    ]
    .into_iter()
    // Réduire et Fermer : sur le Mac seulement (ailleurs, ceux du système).
    .chain(
        cfg!(target_os = "macos")
            .then_some(["minimize", "close"])
            .into_iter()
            .flatten(),
    ) {
        let b = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} est affiché"));
        assert!(
            b.left() >= inside.left()
                && b.right() <= inside.right()
                && b.top() >= inside.top()
                && b.bottom() <= inside.bottom(),
            "{selector} sort de la fenêtre : {b:?}"
        );
        assert!(
            b.size.width <= px(32.0),
            "{selector} garde son intitulé : {b:?}"
        );
    }
}

/// Le titre de l'en-tête est le fil d'Ariane de la section lue.
#[gpui::test]
fn header_shows_the_breadcrumb(cx: &mut TestAppContext) {
    let session = session();
    open_text(
        &session,
        "# Premier\n\nUne phrase. Deux phrases.\n\n## Sous-partie\n\nTrois.\n\n# Second\n\nQuatre. Cinq.",
    );
    let doc = session.document();
    let sub = doc
        .sections
        .iter()
        .find(|s| s.title == "Sous-partie")
        .expect("la sous-partie");
    session.send(Request::Command(Command::SeekTo(
        sub.first_sentence.expect("une phrase"),
    )));
    let id = sub.id;
    wait_for(&session, "la sous-partie", |s| s.section == Some(id));
    let (main, cx) = window(cx, &session, None);
    tick(cx);
    main.read_with(cx, |m, _| {
        assert_eq!(m.breadcrumb(), "Premier ▸ Sous-partie")
    });
}

/// Sans document : la marque et une ligne, comme le lecteur vide du Mac ;
/// ni titre ni boutons.
#[gpui::test]
fn empty_reader_is_the_mark_and_one_line(cx: &mut TestAppContext) {
    let session = session();
    let (_main, cx) = window(cx, &session, None);
    tick(cx);
    assert!(cx.debug_bounds("invitation").is_some());
    let mark = cx.debug_bounds("invitation-mark").expect("la marque");
    assert_eq!(mark.size, size(px(28.0), px(28.0)), "la marque fait 28");
    let line = cx.debug_bounds("invitation-line").expect("la ligne");
    // Une seule ligne de 13 (21 de haut ; deux en feraient 42), 10 sous la
    // marque : le tout tient en 60 au plus. L'ancienne invitation (titre de
    // 20, ligne, boutons, à 14 d'écart) n'y tenait pas.
    assert_eq!(line.top() - mark.bottom(), px(10.0), "10 sous la marque");
    assert!(line.size.height < px(30.0), "une seule ligne : {line:?}");
    assert!(
        line.bottom() - mark.top() <= px(60.0),
        "la marque et une ligne : {mark:?} {line:?}"
    );
    assert!(cx.debug_bounds("invitation-open").is_none());
    assert!(cx.debug_bounds("invitation-paste").is_none());
}

/// Les lignes d'état s'espacent de 6, comme sur le Mac (`VStack(spacing:
/// 6)`, `ReaderView.swift:31-42`) : le message, puis le modèle.
#[gpui::test]
fn status_lines_are_six_apart(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux. Trois quatre.");
    let (_main, cx) = window(cx, &session, None);
    tick(cx);
    let message = cx.debug_bounds("status-message").expect("le message");
    let model = cx.debug_bounds("status-model").expect("le modèle");
    assert_eq!(
        model.origin.y - message.bottom(),
        px(6.0),
        "{message:?} {model:?}"
    );
}

/// Le volume, la coupure du son et la sortie audio, sans souris : Tab
/// atteint le volume, Entrée ouvre sa bulle (le curseur a les touches),
/// → ← règlent le volume de 5 % et l'enregistrent, Tab mène à « Couper le
/// son », Espace le presse, Échap referme ; puis Tab atteint la sortie,
/// Entrée ouvre son menu, ↓ ↓ Entrée choisit. Chaque fermeture rend les
/// touches à la lecture.
#[gpui::test]
fn volume_and_output_work_from_the_keyboard(cx: &mut TestAppContext) {
    let session = session();
    open_text(&session, "Un deux. Trois quatre. Cinq six.");
    session.send(Request::Command(Command::SetVolume(1.0)));
    wait_for(&session, "le volume de départ", |s| {
        (s.volume - 1.0).abs() < 0.001
    });
    let (main, cx) = window(cx, &session, None);
    let bar = main.read_with(cx, |m, _| m.bar().clone());
    bar.update(cx, |bar, cx| {
        bar.set_output_source(Arc::new(|| vec!["Casque".into()]), cx)
    });
    tick(cx);
    let reading = main.read_with(cx, |m, _| m.focus_handle().clone());
    let (volume, output, slider, mute) = bar.read_with(cx, |b, _| {
        (
            b.volume_focus().clone(),
            b.output_focus().clone(),
            b.volume_slider_focus().clone(),
            b.mute_focus().clone(),
        )
    });
    let is = |cx: &mut VisualTestContext, f: &gpui::FocusHandle| {
        cx.update(|window, _| f.is_focused(window))
    };
    let tab_to = |cx: &mut VisualTestContext, f: &gpui::FocusHandle, what: &str| {
        for _ in 0..20 {
            if is(cx, f) {
                return;
            }
            cx.simulate_keystrokes("tab");
            cx.run_until_parked();
            draw(cx);
        }
        panic!("Tab n'atteint pas {what}");
    };
    let volume_is = |v: f32| move |s: &Snapshot| (s.volume - v).abs() < 0.001;
    let saved = |session: &Session| session.settings().expect("les réglages").volume;
    assert!(is(cx, &reading));

    // Tab jusqu'au volume ; les touches du lecteur y marchent toujours.
    tab_to(cx, &volume, "le volume");
    cx.simulate_keystrokes("right");
    wait_for(&session, "la phrase suivante", |s| s.sentence == 1);
    assert!(is(cx, &volume), "→ laisse le focus au volume");

    // Entrée ouvre la bulle ; le curseur prend les touches.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("volume-slider").is_some(),
        "la bulle s'ouvre"
    );
    assert!(is(cx, &slider), "le curseur a le focus");
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    draw(cx);
    wait_for(&session, "le volume monté", volume_is(1.05));
    assert!(
        (saved(&session) - 1.05).abs() < 0.001,
        "le volume s'enregistre"
    );
    cx.simulate_keystrokes("left left");
    cx.run_until_parked();
    draw(cx);
    wait_for(&session, "le volume baissé", volume_is(0.95));
    assert!((saved(&session) - 0.95).abs() < 0.001);
    assert_eq!(
        session.snapshot().sentence,
        1,
        "← → dans la bulle ne changent pas de phrase"
    );

    // Bulle ouverte, Tab et Maj+Tab vont du curseur à « Couper le son » et
    // retour, d'une seule touche, sans en sortir.
    let press = |cx: &mut VisualTestContext, key: &str| {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        draw(cx);
    };
    press(cx, "tab");
    assert!(is(cx, &mute), "Tab : du curseur à « Couper le son »");
    press(cx, "tab");
    assert!(is(cx, &slider), "Tab : de « Couper le son » au curseur");
    press(cx, "shift-tab");
    assert!(is(cx, &mute), "Maj+Tab : du curseur à « Couper le son »");
    press(cx, "shift-tab");
    assert!(is(cx, &slider), "Maj+Tab : de « Couper le son » au curseur");
    assert!(
        cx.debug_bounds("volume-slider").is_some(),
        "la bulle reste ouverte"
    );

    // Espace presse « Couper le son ».
    press(cx, "tab");
    assert!(is(cx, &mute));
    assert!(!session.snapshot().muted);
    // Un bouton se presse au relâchement de la touche.
    cx.simulate_keystrokes("space");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: Keystroke::parse("space").expect("Espace"),
    });
    cx.run_until_parked();
    draw(cx);
    wait_for(&session, "le son coupé", |s| s.muted);
    assert!(
        !session.snapshot().playing,
        "Espace n'a pas lancé la lecture"
    );

    // Échap referme la bulle ; les touches reviennent à la lecture.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("volume-slider").is_none(),
        "la bulle se referme"
    );
    assert!(is(cx, &reading), "la bulle rend le focus à la lecture");

    // Échap sur le bouton du volume : retour à la lecture, sans rien fermer.
    tab_to(cx, &volume, "le volume");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(is(cx, &reading), "Échap rend le focus à la lecture");
    assert!(session.snapshot().has_document);

    // La sortie : Tab, Entrée, ↓ ↓ (Sortie du système, Casque), Entrée.
    tab_to(cx, &output, "la sortie audio");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("output-Casque").is_some(),
        "le menu s'ouvre"
    );
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("output-Casque").is_none(),
        "le menu se referme"
    );
    assert_eq!(
        bar.read_with(cx, |b, _| b.output_device().to_string()),
        "Casque"
    );
    assert_eq!(
        session.settings().expect("les réglages").output_device,
        "Casque"
    );
    assert!(is(cx, &reading), "le menu rend le focus à la lecture");

    // Échap dans le menu ouvert le referme, et rend aussi la lecture.
    tab_to(cx, &output, "la sortie audio");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("output-system").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("output-system").is_none());
    assert!(is(cx, &reading), "Échap dans le menu rend la lecture");
    assert!(
        session.snapshot().has_document,
        "Échap n'a rien fermé d'autre"
    );
}
