//! « Lire la sélection » et « Afficher ou masquer le lecteur », en
//! headless : `AppShell` sur la plateforme de test de GPUI, un vrai lecteur
//! muet, des sources de capture factices. Aucun vrai presse-papiers, aucune
//! vraie fenêtre, aucun son.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::i18n::{set_ui_lang, UiLang};
use dysflow::reader::build::silent_reader;
use dysflow::reader::command::Command;
use dysflow::reader::handle::{ReaderHandle, Request};
use dysflow::reader::view::Snapshot;
use dysflow_app::capture::{CaptureChain, CaptureOutcome, TextSource, Veto};
use dysflow_app::hotkey::portal::FakePortal;
use dysflow_app::hotkey::{FakeGrabber, Grabber, Hotkey};
use dysflow_app::instance::protocol::Answer;
use dysflow_app::session::Session;
use dysflow_app::shell::AppShell;
use dysflow_app::tray::{Removed, TrayHandle, TrayItem, TrayStatus};
use gpui::{AppContext, EmptyView, Entity, TestAppContext};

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

/// Une icône qui ne fait rien.
struct QuietTray;

impl TrayHandle for QuietTray {
    fn set_menu(&self, _: Vec<TrayItem>) {}

    fn remove(&self) -> Removed {
        Removed::none()
    }
}

fn shell_with(
    cx: &mut TestAppContext,
    session: Arc<Session>,
    status: TrayStatus,
) -> Entity<AppShell> {
    cx.update(gpui_component::init);
    cx.new(|cx| AppShell::new(session, Some(Box::new(QuietTray)), status, None, cx))
}

/// Doublure : répond toujours la même chose et compte ses appels.
struct Fixed {
    outcome: CaptureOutcome,
    calls: AtomicUsize,
}

impl Fixed {
    fn new(outcome: CaptureOutcome) -> Arc<Self> {
        Arc::new(Self {
            outcome,
            calls: AtomicUsize::new(0),
        })
    }
}

impl TextSource for Fixed {
    fn name(&self) -> &'static str {
        "fixe"
    }

    fn outcome(&self) -> CaptureOutcome {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.outcome.clone()
    }
}

/// Doublure d'une capture lente : elle attend que la porte s'ouvre. Sur la
/// plateforme de test, l'exécuteur d'arrière-plan tourne sur le fil de
/// l'essai : la porte s'ouvre avant `run_until_parked`.
struct Gate {
    open: async_channel::Receiver<CaptureOutcome>,
    calls: AtomicUsize,
}

impl TextSource for Gate {
    fn name(&self) -> &'static str {
        "porte"
    }

    fn outcome(&self) -> CaptureOutcome {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.open
            .recv_blocking()
            .unwrap_or(CaptureOutcome::Unsupported)
    }
}

fn chain(source: Arc<dyn TextSource>) -> Arc<CaptureChain> {
    Arc::new(CaptureChain::new(vec![source]))
}

/// L'identité du document ouvert, demandée au fil du lecteur.
fn identity(session: &Session) -> Option<String> {
    session
        .ask(|r| r.document_identity().map(String::from))
        .flatten()
}

fn reader_message(shell: &Entity<AppShell>, cx: &mut TestAppContext) -> String {
    shell.read_with(cx, |s, cx| {
        s.reader()
            .expect("un lecteur ouvert")
            .read(cx)
            .status_line()
    })
}

#[gpui::test]
fn a_selection_opens_in_the_reader_and_shows_it(cx: &mut TestAppContext) {
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let source = Fixed::new(CaptureOutcome::Text("Bonjour à tous.".into()));
    shell.update(cx, |s, _| s.set_capture(chain(source.clone())));
    assert_eq!(shell.update(cx, |s, cx| s.read_selection(cx)), Answer::Ok);
    cx.run_until_parked();
    assert!(
        shell.read_with(cx, |s, _| s.reader().is_some()),
        "le lecteur est ouvert"
    );
    assert_eq!(cx.windows().len(), 1);
    // `Play` n'a d'effet qu'après `OpenText` : sans texte, rien à lancer.
    wait_for(&session, "la lecture de la sélection", |s| {
        s.has_document && s.playing
    });
    let identity = identity(&session).expect("un document");
    assert!(identity.starts_with("selection:"), "{identity}");
    assert_eq!(source.calls.load(Ordering::SeqCst), 1);
}

#[gpui::test]
fn a_second_press_while_capturing_is_ignored(cx: &mut TestAppContext) {
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let (open, gate) = async_channel::bounded(1);
    let source = Arc::new(Gate {
        open: gate,
        calls: AtomicUsize::new(0),
    });
    shell.update(cx, |s, _| s.set_capture(chain(source.clone())));
    shell.update(cx, |s, cx| s.read_selection(cx));
    assert!(shell.read_with(cx, |s, _| s.capture_busy()));
    assert_eq!(shell.update(cx, |s, cx| s.read_selection(cx)), Answer::Ok);
    open.try_send(CaptureOutcome::Text("Bonjour à tous.".into()))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(source.calls.load(Ordering::SeqCst), 1, "une seule capture");
    assert!(!shell.read_with(cx, |s, _| s.capture_busy()));
    wait_for(&session, "la sélection", |s| s.has_document);
    // Libre de nouveau : un nouvel appui capture.
    shell.update(cx, |s, cx| s.read_selection(cx));
    open.try_send(CaptureOutcome::NoSelection).unwrap();
    cx.run_until_parked();
    assert_eq!(source.calls.load(Ordering::SeqCst), 2);
}

#[gpui::test]
fn a_secure_field_says_so_and_opens_nothing(cx: &mut TestAppContext) {
    set_ui_lang(UiLang::Fr);
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let source = Fixed::new(CaptureOutcome::Veto(Veto::Secure));
    shell.update(cx, |s, _| s.set_capture(chain(source)));
    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    assert_eq!(reader_message(&shell, cx), "Champ sécurisé : rien n'est lu");
    assert!(identity(&session).is_none(), "aucun document ouvert");
    assert!(!session.snapshot().has_document);
}

#[gpui::test]
fn an_empty_clipboard_says_what_to_do(cx: &mut TestAppContext) {
    set_ui_lang(UiLang::Fr);
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    shell.update(cx, |s, _| {
        s.set_capture(chain(Fixed::new(CaptureOutcome::NoSelection)));
        // Jamais le vrai presse-papiers : un vide.
        s.set_on_reader_opened(|main, cx| {
            main.update(cx, |m, _| m.set_clipboard(|| Ok("  \n".into())))
        });
    });
    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    assert_eq!(
        reader_message(&shell, cx),
        "Sélectionnez ou copiez du texte"
    );
    assert!(identity(&session).is_none(), "aucun document ouvert");
}

/// Rien de sélectionné, un mot de passe copié depuis un gestionnaire :
/// le raccourci ne l'ouvre pas, ne le lit pas, et le dit.
#[gpui::test]
fn a_secret_clipboard_is_refused_without_a_selection(cx: &mut TestAppContext) {
    set_ui_lang(UiLang::Fr);
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let read = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&read);
    shell.update(cx, |s, _| {
        s.set_capture(chain(Fixed::new(CaptureOutcome::NoSelection)));
        s.set_clipboard_secret(|| true);
        s.set_on_reader_opened(move |main, cx| {
            let counted = Arc::clone(&counted);
            main.update(cx, |m, _| {
                m.set_clipboard(move || {
                    counted.fetch_add(1, Ordering::SeqCst);
                    Ok("motdepasse".into())
                })
            })
        });
    });
    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    assert_eq!(reader_message(&shell, cx), "Champ sécurisé : rien n'est lu");
    assert_eq!(
        read.load(Ordering::SeqCst),
        0,
        "le presse-papiers n'est pas lu"
    );
    assert!(identity(&session).is_none(), "aucun document ouvert");
}

#[gpui::test]
fn a_copied_text_opens_and_plays_when_nothing_is_selected(cx: &mut TestAppContext) {
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    shell.update(cx, |s, _| {
        s.set_capture(chain(Fixed::new(CaptureOutcome::NoSelection)));
        s.set_on_reader_opened(|main, cx| {
            main.update(cx, |m, _| {
                m.set_clipboard(|| Ok("Un texte copié. Une autre phrase.".into()))
            })
        });
    });
    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    wait_for(&session, "la lecture du presse-papiers", |s| {
        s.has_document && s.playing
    });
    let identity = identity(&session).expect("un document");
    assert!(identity.starts_with("clipboard:"), "{identity}");
}

#[gpui::test]
fn toggle_opens_a_reader_never_opened(cx: &mut TestAppContext) {
    let shell = shell_with(cx, session(), TrayStatus::Shown);
    assert!(cx.windows().is_empty(), "l'app est en fond");
    assert_eq!(shell.update(cx, |s, cx| s.toggle_reader(cx)), Answer::Ok);
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, _| s.reader().is_some()));
    assert_eq!(cx.windows().len(), 1);
}

/// Le lecteur fermé, une autre fenêtre devant (le Bloc-notes de l'essai de
/// bout en bout sous Windows) : le lecteur rouvert par le raccourci vient
/// devant. La plateforme de test, comme Windows, n'active pas une fenêtre à
/// sa création.
#[gpui::test]
fn toggle_brings_a_new_reader_in_front(cx: &mut TestAppContext) {
    let shell = shell_with(cx, session(), TrayStatus::Shown);
    let other = cx.add_window(|_, _| EmptyView);
    cx.update_window(other.into(), |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.active_window()), Some(other.into()));

    assert_eq!(shell.update(cx, |s, cx| s.toggle_reader(cx)), Answer::Ok);
    cx.run_until_parked();
    let reader = cx
        .windows()
        .into_iter()
        .find(|w| *w != other.into())
        .expect("le lecteur ouvert");
    assert_eq!(
        cx.update(|cx| cx.active_window()),
        Some(reader),
        "le lecteur est devant"
    );
}

/// Le raccourci de la prise directe mène au shell : Ctrl+Alt+S affiche le
/// lecteur (aucune vraie touche prise : la doublure).
#[gpui::test]
fn the_toggle_shortcut_shows_the_reader(cx: &mut TestAppContext) {
    let shell = shell_with(cx, session(), TrayStatus::Shown);
    // Le service lit les réglages sur le fil du lecteur.
    cx.executor().allow_parking();
    let grabber = FakeGrabber::new();
    let given = Arc::new(grabber.clone()) as Arc<dyn Grabber>;
    shell.update(cx, |s, cx| {
        s.start_shortcut(Some(given), Arc::new(FakePortal::absent()), cx)
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, _| s.reader().is_none()));
    grabber.press(Hotkey::parse("Ctrl+Alt+S").unwrap());
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, _| s.reader().is_some()));
}

/// La plateforme de test de GPUI n'a pas de fenêtre réduite (`minimize` y
/// panique) : l'essai remplace la réduction et compte ses appels.
#[gpui::test]
fn toggle_hides_an_active_reader_and_pauses(cx: &mut TestAppContext) {
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let minimized = Rc::new(Cell::new(0));
    let counted = Rc::clone(&minimized);
    shell.update(cx, |s, _| {
        s.set_minimize(move |_| counted.set(counted.get() + 1))
    });
    session.send(Request::OpenText {
        markdown: "Une phrase. Une autre. Une troisième.".into(),
        source: "test".into(),
    });
    session.send(Request::Command(Command::Play));
    wait_for(&session, "la lecture", |s| s.playing);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    // La fenêtre devient active au tour suivant de la boucle.
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    cx.run_until_parked();

    assert_eq!(shell.update(cx, |s, cx| s.toggle_reader(cx)), Answer::Ok);
    cx.run_until_parked();
    wait_for(&session, "la pause", |s| !s.playing);
    assert_eq!(minimized.get(), 1, "le lecteur est réduit");
    assert_eq!(cx.windows().len(), 1, "aucune fenêtre fermée");
    assert!(shell.read_with(cx, |s, _| s.reader().is_some()));
}

/// Un compositeur qui ignore la réduction (Hyprland) : le raccourci ne
/// fait qu'afficher. Sur un lecteur devant, rien : ni pause, ni réduction.
#[gpui::test]
fn toggle_without_minimize_leaves_an_active_reader_alone(cx: &mut TestAppContext) {
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let minimized = Rc::new(Cell::new(0));
    let counted = Rc::clone(&minimized);
    shell.update(cx, |s, _| {
        s.set_minimize(move |_| counted.set(counted.get() + 1));
        s.set_can_minimize(false);
    });
    session.send(Request::OpenText {
        markdown: "Une phrase. Une autre. Une troisième.".into(),
        source: "test".into(),
    });
    session.send(Request::Command(Command::Play));
    wait_for(&session, "la lecture", |s| s.playing);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    cx.run_until_parked();

    assert_eq!(shell.update(cx, |s, cx| s.toggle_reader(cx)), Answer::Ok);
    cx.run_until_parked();
    // Posée après le raccourci dans la file du lecteur : une pause envoyée
    // serait déjà faite.
    let playing = session.ask(|r| dysflow::reader::view::snapshot(r).playing);
    assert_eq!(playing, Some(true), "aucune pause");
    assert_eq!(minimized.get(), 0, "aucune réduction demandée");
    assert_eq!(cx.windows().len(), 1);
}

#[test]
fn only_hyprland_under_wayland_cannot_minimize() {
    use dysflow_app::shell::can_minimize;
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| std::ffi::OsString::from(v))
        }
    };
    assert!(!can_minimize(env(&[
        ("WAYLAND_DISPLAY", "wayland-1"),
        ("HYPRLAND_INSTANCE_SIGNATURE", "abc_1"),
    ])));
    assert!(can_minimize(env(&[("WAYLAND_DISPLAY", "wayland-1")])));
    assert!(can_minimize(env(&[
        ("DISPLAY", ":0"),
        ("HYPRLAND_INSTANCE_SIGNATURE", "abc_1"),
    ])));
    assert!(can_minimize(env(&[
        ("WAYLAND_DISPLAY", "wayland-1"),
        ("HYPRLAND_INSTANCE_SIGNATURE", ""),
    ])));
    assert!(can_minimize(env(&[])));
}

/// Doublure : une source qui panique, et compte ses appels.
struct Broken {
    calls: AtomicUsize,
}

impl TextSource for Broken {
    fn name(&self) -> &'static str {
        "cassée"
    }

    fn outcome(&self) -> CaptureOutcome {
        self.calls.fetch_add(1, Ordering::SeqCst);
        panic!("panne simulée de la capture");
    }
}

#[gpui::test]
fn a_failing_capture_frees_the_next_press(cx: &mut TestAppContext) {
    let shell = shell_with(cx, session(), TrayStatus::Shown);
    let source = Arc::new(Broken {
        calls: AtomicUsize::new(0),
    });
    shell.update(cx, |s, _| {
        s.set_capture(chain(source.clone()));
        // Une panne retombe sur le presse-papiers : jamais le vrai.
        s.set_on_reader_opened(|main, cx| {
            main.update(cx, |m, _| m.set_clipboard(|| Ok(String::new())))
        });
    });
    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    assert!(
        !shell.read_with(cx, |s, _| s.capture_busy()),
        "la panne libère"
    );
    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    assert_eq!(
        source.calls.load(Ordering::SeqCst),
        2,
        "le second appui capture"
    );
    assert!(!shell.read_with(cx, |s, _| s.capture_busy()));
}

#[gpui::test]
fn a_draft_being_edited_is_applied_before_the_selection_opens(cx: &mut TestAppContext) {
    let session = session();
    session.send(Request::OpenText {
        markdown: "Un texte. À modifier.".into(),
        source: "test".into(),
    });
    wait_for(&session, "le texte", |s| s.has_document && s.revision >= 1);
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let source = Fixed::new(CaptureOutcome::Text("Bonjour à tous.".into()));
    shell.update(cx, |s, _| s.set_capture(chain(source)));
    let main = shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    let handle = cx.windows()[0];

    // `e` : l'éditeur s'ouvre quand la vue a le document et que le lecteur
    // a rendu le texte.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !main.read_with(cx, |m, _| m.editing()) {
        assert!(Instant::now() < deadline, "l'éditeur ne s'ouvre pas");
        cx.update(|cx| {
            handle
                .update(cx, |_, window, cx| {
                    main.update(cx, |m, cx| m.begin_editing(window, cx))
                })
                .unwrap()
        });
        cx.executor().advance_clock(Duration::from_millis(250));
        cx.run_until_parked();
        std::thread::yield_now();
    }
    let editor = main.read_with(cx, |m, _| m.editor().clone());
    cx.update(|cx| {
        handle
            .update(cx, |_, window, cx| {
                editor.update(cx, |e, cx| e.set_text("Un texte modifié.", window, cx))
            })
            .unwrap()
    });
    let before = session.snapshot().revision;

    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    // Deux ouvertures : le texte modifié, puis la sélection.
    wait_for(&session, "la sélection après le brouillon", |s| {
        s.revision >= before + 2 && s.playing
    });
    let opened = session
        .ask(|r| r.text_markdown().map(str::to_string))
        .flatten();
    assert_eq!(opened.as_deref(), Some("Bonjour à tous."));
    assert!(
        !main.read_with(cx, |m, _| m.editing()),
        "l'éditeur est fermé"
    );
}

/// Pose `text` dans la sélection primaire : celle de la plateforme de test
/// sous Linux (lue par le lecteur par défaut, `cx.read_from_primary()`) ;
/// ailleurs, GPUI n'en ayant pas, une doublure du lecteur de la primaire.
fn put_primary(shell: &Entity<AppShell>, cx: &mut TestAppContext, text: &'static str) {
    #[cfg(target_os = "linux")]
    {
        let _ = shell;
        cx.update(|cx| cx.write_to_primary(gpui::ClipboardItem::new_string(text.into())));
    }
    #[cfg(not(target_os = "linux"))]
    shell.update(cx, |s, _| s.set_primary(move |_| Some(text.to_string())));
}

#[gpui::test]
fn after_focus_reads_the_primary_once_the_reader_is_shown(cx: &mut TestAppContext) {
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let source = Fixed::new(CaptureOutcome::Text("jamais".into()));
    shell.update(cx, |s, _| {
        s.set_after_focus(true);
        // Sans focus, aucune source ne sait lire : la chaîne n'est pas
        // interrogée.
        s.set_capture(chain(source.clone()));
    });
    put_primary(&shell, cx, "Bonjour primaire.");
    assert_eq!(shell.update(cx, |s, cx| s.read_selection(cx)), Answer::Ok);
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, _| s.reader().is_some()));
    wait_for(&session, "la lecture de la primaire", |s| {
        s.has_document && s.playing
    });
    let identity = identity(&session).expect("un document");
    assert!(identity.starts_with("selection:"), "{identity}");
    let opened = session
        .ask(|r| r.text_markdown().map(str::to_string))
        .flatten();
    assert_eq!(opened.as_deref(), Some("Bonjour primaire."));
    assert_eq!(source.calls.load(Ordering::SeqCst), 0);
    assert!(!shell.read_with(cx, |s, _| s.capture_busy()));
}

#[gpui::test]
fn after_focus_without_a_primary_reads_the_clipboard(cx: &mut TestAppContext) {
    let session = session();
    let shell = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    shell.update(cx, |s, _| {
        s.set_after_focus(true);
        s.set_primary(|_| None);
        s.set_on_reader_opened(|main, cx| {
            main.update(cx, |m, _| m.set_clipboard(|| Ok("Un texte copié.".into())))
        });
    });
    shell.update(cx, |s, cx| s.read_selection(cx));
    cx.run_until_parked();
    wait_for(&session, "la lecture du presse-papiers", |s| {
        s.has_document && s.playing
    });
    let identity = identity(&session).expect("un document");
    assert!(identity.starts_with("clipboard:"), "{identity}");
}
