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
use dysflow_app::instance::protocol::Answer;
use dysflow_app::session::Session;
use dysflow_app::shell::AppShell;
use dysflow_app::tray::{Removed, TrayHandle, TrayItem, TrayStatus};
use gpui::{AppContext, Entity, TestAppContext};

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
