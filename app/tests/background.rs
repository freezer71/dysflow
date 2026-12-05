//! L'app en fond, en headless : `AppShell` sur la plateforme de test de
//! GPUI, un vrai lecteur muet (`silent_reader`), une icône factice qui
//! enregistre ses menus. Aucune fenêtre réelle, aucun son, aucune vraie
//! icône ; l'horloge est celle de l'exécuteur de test.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::i18n::{set_ui_lang, ui_lang, UiLang};
use dysflow::reader::build::silent_reader;
use dysflow::reader::handle::{ReaderHandle, Request};
use dysflow::reader::view::Snapshot;
use dysflow_app::autostart::{LoginItem, LoginSupport};
use dysflow_app::dictation::DictationRequest;
use dysflow_app::instance::protocol::{Answer, Order};
use dysflow_app::presence::HOST_GRACE;
use dysflow_app::session::Session;
use dysflow_app::shell::{relay, wire, AppShell, Shell, ShellInput};
use dysflow_app::tray::{Removed, TrayAction, TrayEvent, TrayHandle, TrayItem, TrayStatus};
use gpui::{AppContext, Entity, TestAppContext};

/// Un dossier temporaire propre au test, retiré à la fin.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dysflow-app-background-{}-{name}",
            std::process::id()
        ));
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

/// L'icône factice : elle garde chaque menu reçu, et note son retrait.
#[derive(Clone, Default)]
struct RecordingTray {
    menus: Rc<RefCell<Vec<Vec<TrayItem>>>>,
    removed: Rc<Cell<bool>>,
}

impl TrayHandle for RecordingTray {
    fn set_menu(&self, items: Vec<TrayItem>) {
        self.menus.borrow_mut().push(items);
    }

    fn remove(&self) -> Removed {
        assert!(!self.removed.get(), "l'icône ne se retire qu'une fois");
        self.removed.set(true);
        Removed::none()
    }
}

fn shell_with(
    cx: &mut TestAppContext,
    session: Arc<Session>,
    status: TrayStatus,
) -> (Entity<AppShell>, RecordingTray) {
    cx.update(gpui_component::init);
    let tray = RecordingTray::default();
    let given = tray.clone();
    let shell = cx.new(|cx| AppShell::new(session, Some(Box::new(given)), status, None, cx));
    (shell, tray)
}

/// L'ouverture à la connexion, sans le vrai système : toujours éteinte.
struct OffLogin;

impl LoginItem for OffLogin {
    fn is_on(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn set(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

/// Un `AppShell` qui a un mécanisme d'ouverture à la connexion (`OffLogin`).
fn shell_with_login(cx: &mut TestAppContext, status: TrayStatus) -> Entity<AppShell> {
    cx.update(gpui_component::init);
    let login: Arc<dyn LoginItem> = Arc::new(OffLogin);
    let session = session();
    cx.new(|cx| {
        AppShell::new(
            session,
            Some(Box::new(RecordingTray::default())),
            status,
            Some(login),
            cx,
        )
    })
}

/// Ce que la page des réglages du lecteur ouvert propose.
fn reader_login(shell: &Entity<AppShell>, cx: &mut TestAppContext) -> LoginSupport {
    shell.read_with(cx, |s, cx| {
        s.reader()
            .expect("un lecteur ouvert")
            .read(cx)
            .settings()
            .read(cx)
            .login_support()
            .clone()
    })
}

fn shell(cx: &mut TestAppContext, status: TrayStatus) -> (Entity<AppShell>, RecordingTray) {
    shell_with(cx, session(), status)
}

fn quit_requested(shell: &Entity<AppShell>, cx: &mut TestAppContext) -> bool {
    shell.read_with(cx, |s, _| s.quit_requested())
}

/// Ferme la fenêtre du lecteur (pas celle de ses réglages) comme le ferait
/// le système, puis laisse GPUI le constater.
fn close_reader(cx: &mut TestAppContext, shell: &Entity<AppShell>) {
    let settings = shell.read_with(cx, |s, cx| {
        s.reader()
            .expect("un lecteur ouvert")
            .read(cx)
            .settings_window()
    });
    let reader: Vec<_> = cx
        .windows()
        .into_iter()
        .filter(|w| Some(*w) != settings)
        .collect();
    assert_eq!(reader.len(), 1, "une seule fenêtre de lecteur");
    cx.update(|cx| {
        reader[0]
            .update(cx, |_, window, _| window.remove_window())
            .unwrap()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn closing_the_reader_keeps_a_resident_app(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert_eq!(cx.windows().len(), 1);
    close_reader(cx, &shell);
    assert!(cx.windows().is_empty());
    assert!(
        shell.read_with(cx, |s, _| s.reader().is_none()),
        "le lecteur est oublié"
    );
    assert!(shell.read_with(cx, |s, _| s.resident()));
    assert!(!quit_requested(&shell, cx), "l'app reste en fond");
    assert!(!tray.removed.get(), "l'icône reste");
}

#[gpui::test]
fn closing_the_reader_quits_without_an_icon(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Unsupported);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert!(!quit_requested(&shell, cx), "un lecteur ouvert garde l'app");
    assert!(!shell.read_with(cx, |s, _| s.resident()));
    close_reader(cx, &shell);
    assert!(quit_requested(&shell, cx), "le Mac, GNOME sans extension");
    assert!(tray.removed.get());
}

#[gpui::test]
fn background_start_waits_for_the_host(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Starting);
    shell.update(cx, |s, cx| s.evaluate(cx));
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    assert!(!quit_requested(&shell, cx), "l'hôte a 15 s pour venir");
    shell.update(cx, |s, cx| s.tray_status(TrayStatus::Shown, cx));
    cx.executor().advance_clock(HOST_GRACE);
    cx.run_until_parked();
    assert!(!quit_requested(&shell, cx));
    assert!(shell.read_with(cx, |s, _| s.resident()));
}

#[gpui::test]
fn a_host_that_never_comes_ends_the_app(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Starting);
    cx.executor().advance_clock(Duration::from_secs(3));
    // Pas d'hôte au lancement : l'échéance reste celle du lancement.
    shell.update(cx, |s, cx| s.tray_status(TrayStatus::Gone, cx));
    cx.run_until_parked();
    assert!(!quit_requested(&shell, cx), "l'attente court encore");
    cx.executor()
        .advance_clock(HOST_GRACE - Duration::from_secs(4));
    cx.run_until_parked();
    assert!(!quit_requested(&shell, cx), "une seconde avant l'échéance");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(quit_requested(&shell, cx), "l'échéance passée, l'app sort");
    assert!(tray.removed.get());
}

#[gpui::test]
fn show_reopens_one_reader_with_its_document(cx: &mut TestAppContext) {
    let session = session();
    let (shell, _) = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    session.send(Request::OpenText {
        markdown: "# Titre\n\nUne phrase. Une autre.".into(),
        source: "test".into(),
    });
    wait_for(&session, "le texte", |s| s.has_document && s.revision >= 1);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    close_reader(cx, &shell);
    assert!(cx.windows().is_empty());

    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::Show, cx)),
        Answer::Ok
    );
    cx.run_until_parked();
    let first = shell.read_with(cx, |s, _| s.reader().cloned()).unwrap();
    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::Show, cx)),
        Answer::Ok
    );
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1, "un seul lecteur");
    let second = shell.read_with(cx, |s, _| s.reader().cloned()).unwrap();
    assert_eq!(first, second, "le second Show ramène le même lecteur");
    let shown = shell.read_with(cx, |s, cx| {
        s.reader()
            .unwrap()
            .read(cx)
            .reading()
            .read(cx)
            .snapshot()
            .has_document
    });
    assert!(shown, "le lecteur rouvert montre le document");
    assert!(!quit_requested(&shell, cx));
}

#[gpui::test]
fn open_opens_the_file_in_the_reader(cx: &mut TestAppContext) {
    let dir = Scratch::new("open");
    let path = dir.file("notes.md", b"# Notes\n\nUne phrase. Une autre.");
    let session = session();
    let (shell, _) = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::Open(path), cx)),
        Answer::Ok
    );
    // L'ouverture passe par l'exécuteur d'arrière-plan, puis le fil du lecteur.
    cx.run_until_parked();
    wait_for(&session, "le fichier", |s| s.has_document);
    assert_eq!(session.document().sentence_count, 3);
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn the_shell_input_answers_orders_and_follows_the_icon(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Starting);
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    shell.update(cx, |s, cx| {
        s.input(ShellInput::Order(Order::Show, reply), cx)
    });
    assert_eq!(answer.try_recv(), Ok(Answer::Ok));
    assert_eq!(cx.windows().len(), 1);
    shell.update(cx, |s, cx| {
        s.input(ShellInput::Tray(TrayEvent::Status(TrayStatus::Shown)), cx)
    });
    assert!(shell.read_with(cx, |s, _| s.resident()));
    shell.update(cx, |s, cx| {
        s.input(ShellInput::Tray(TrayEvent::Action(TrayAction::Quit)), cx)
    });
    assert!(quit_requested(&shell, cx));
    assert!(tray.removed.get());
}

#[gpui::test]
fn settings_from_the_icon_open_the_reader_and_its_settings(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Shown);
    assert!(cx.windows().is_empty());
    shell.update(cx, |s, cx| s.tray_action(TrayAction::Settings, cx));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2, "le lecteur et ses réglages");
    let settings = shell.read_with(cx, |s, cx| s.reader().unwrap().read(cx).settings_window());
    assert!(settings.is_some(), "les réglages appartiennent au lecteur");
}

#[gpui::test]
fn quit_from_the_icon_removes_it(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert!(!tray.removed.get());
    shell.update(cx, |s, cx| s.tray_action(TrayAction::Quit, cx));
    assert!(quit_requested(&shell, cx));
    assert!(tray.removed.get(), "l'icône part avant la sortie");
}

#[gpui::test]
fn copy_last_dictation_from_the_icon(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    let dictation = shell.read_with(cx, |s, _| s.dictation().clone());
    dictation.update(cx, |d, cx| {
        d.set_last_dictation(Some("Bonjour à tous.".into()), cx)
    });
    cx.run_until_parked();
    let last = tray.menus.borrow().last().cloned().unwrap();
    assert!(matches!(
        last[2],
        TrayItem::Action {
            action: TrayAction::CopyLastDictation,
            enabled: true,
            ..
        }
    ));
    shell.update(cx, |s, cx| s.tray_action(TrayAction::CopyLastDictation, cx));
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Bonjour à tous."));
    assert!(cx.windows().is_empty(), "copier n'ouvre rien");
}

/// Un micro qui n'ouvre rien : la copie n'en a pas besoin.
struct NoMic;

impl dysflow_app::dictation::mic::Microphone for NoMic {
    fn open(
        &self,
        _: &str,
        _: dysflow_app::dictation::mic::MicSink,
        _: dysflow_app::dictation::mic::MicErrorSink,
    ) -> Result<Box<dyn dysflow_app::dictation::mic::Capture>, dysflow_app::dictation::mic::MicError>
    {
        Err(dysflow_app::dictation::mic::MicError::NoDevice)
    }

    fn devices(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Sous Wayland, la copie du menu de l'icône passe par la dictée : la
/// pilule s'ouvre avec le texte et « Copier », le presse-papiers attend.
#[gpui::test]
fn on_wayland_copy_last_dictation_opens_the_pill(cx: &mut TestAppContext) {
    use dysflow_app::dictation::controller::PillPlatform;
    use dysflow_app::dictation::engine::{FakeEngine, ModelState};
    use dysflow_app::dictation::flow::Phase;
    let (shell, _) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| {
        s.start_dictation(
            Arc::new(FakeEngine::new(ModelState::Installed)),
            Arc::new(NoMic),
            PillPlatform {
                clipboard_reachable: false,
                deliverer: None,
                open: Box::new(dysflow_app::dictation::window::open),
                foreground_own: || None,
            },
            cx,
        )
    });
    let dictation = shell.read_with(cx, |s, _| s.dictation().clone());
    assert!(dictation.read_with(cx, |d, _| d.available()));
    dictation.update(cx, |d, cx| {
        d.set_last_dictation(Some("Bonjour à tous.".into()), cx)
    });
    shell.update(cx, |s, cx| s.tray_action(TrayAction::CopyLastDictation, cx));
    cx.run_until_parked();
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), None);
    assert_eq!(cx.windows().len(), 1, "la pilule, pas le lecteur");
    let controller = shell.read_with(cx, |s, _| s.dictation_controller().cloned().unwrap());
    assert_eq!(
        controller.read_with(cx, |c, _| c.phase().clone()),
        Phase::Holding("Bonjour à tous.".into())
    );
    assert!(
        dictation.read_with(cx, |d, _| d.active()),
        "la pilule ouverte garde l'app"
    );
}

#[gpui::test]
fn dictation_orders_reach_dictation_requests(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let dictation = shell.read_with(cx, |s, _| s.dictation().clone());
    let log = seen.clone();
    let _sub = cx.update(|cx| {
        cx.subscribe(&dictation, move |_, e: &DictationRequest, _| {
            log.borrow_mut().push(*e)
        })
    });
    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::Dictate, cx)),
        Answer::Unavailable
    );
    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::CancelDictation, cx)),
        Answer::Ok
    );
    cx.run_until_parked();
    assert_eq!(
        *seen.borrow(),
        [DictationRequest::Toggle, DictationRequest::Cancel]
    );
    assert!(
        cx.windows().is_empty(),
        "aucune fenêtre ne s'ouvre pour dicter"
    );
    let first = tray.menus.borrow().last().cloned().unwrap();
    assert!(matches!(
        first[1],
        TrayItem::Action {
            action: TrayAction::Dictate,
            enabled: false,
            ..
        }
    ));
    dictation.update(cx, |d, cx| d.set_available(true, cx));
    cx.run_until_parked();
    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::Dictate, cx)),
        Answer::Ok
    );
    let last = tray.menus.borrow().last().cloned().unwrap();
    assert!(matches!(
        last[1],
        TrayItem::Action {
            action: TrayAction::Dictate,
            enabled: true,
            ..
        }
    ));
    shell.update(cx, |s, cx| s.tray_action(TrayAction::Dictate, cx));
    cx.run_until_parked();
    assert_eq!(
        *seen.borrow(),
        [
            DictationRequest::Toggle,
            DictationRequest::Cancel,
            DictationRequest::Toggle,
            DictationRequest::Toggle
        ],
        "Dicter dans le menu demande aussi la dictée"
    );
}

#[gpui::test]
fn a_dictation_in_progress_keeps_the_app(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Unsupported);
    let dictation = shell.read_with(cx, |s, _| s.dictation().clone());
    dictation.update(cx, |d, cx| d.set_active(true, cx));
    cx.run_until_parked();
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    close_reader(cx, &shell);
    assert!(!quit_requested(&shell, cx), "la dictée garde l'app");
    dictation.update(cx, |d, cx| d.set_active(false, cx));
    cx.run_until_parked();
    assert!(quit_requested(&shell, cx), "la dictée finie, l'app sort");
}

#[gpui::test]
fn quitting_the_app_removes_the_icon_once(cx: &mut TestAppContext) {
    // ⌘Q dans le lecteur appelle `cx.quit()` sans passer par `AppShell` :
    // la sortie de l'app retire l'icône.
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    cx.quit();
    assert!(tray.removed.get(), "la sortie retire l'icône");
}

#[gpui::test]
fn quitting_after_the_icon_quit_does_not_remove_twice(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| s.tray_action(TrayAction::Quit, cx));
    assert!(tray.removed.get());
    // `RecordingTray::remove` panique au second appel.
    cx.quit();
}

/// Sans fenêtre possible, `run` sort par `process::exit`, sans
/// `on_app_quit` : il retire d'abord l'icône (`remove_icon`), une seule
/// fois, même si la sortie de l'app suit.
#[gpui::test]
fn removing_the_icon_before_an_exit_without_window(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, _| s.remove_icon());
    assert!(tray.removed.get(), "l'icône part avant la sortie");
    shell.update(cx, |s, _| s.remove_icon());
    // `RecordingTray::remove` panique au second appel.
    cx.quit();
}

#[gpui::test]
fn the_hook_runs_at_each_opening_of_the_reader(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Shown);
    let opened = Rc::new(Cell::new(0));
    let count = opened.clone();
    shell.update(cx, |s, _| {
        s.set_on_reader_opened(move |_, _| count.set(count.get() + 1))
    });
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert_eq!(opened.get(), 1, "ramener le lecteur devant ne l'ouvre pas");
    close_reader(cx, &shell);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert_eq!(opened.get(), 2, "rouvert après sa fermeture");
}

#[gpui::test]
fn show_reader_from_the_icon_opens_the_reader(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Shown);
    assert!(cx.windows().is_empty());
    shell.update(cx, |s, cx| s.tray_action(TrayAction::ShowReader, cx));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    assert!(shell.read_with(cx, |s, _| s.reader().is_some()));
    shell.update(cx, |s, cx| s.tray_action(TrayAction::ShowReader, cx));
    assert_eq!(cx.windows().len(), 1, "le même lecteur revient devant");
}

#[gpui::test]
fn open_on_an_open_reader_uses_it(cx: &mut TestAppContext) {
    let dir = Scratch::new("open-again");
    let path = dir.file("suite.md", b"# Suite\n\nUne. Deux. Trois. Quatre.");
    let session = session();
    let (shell, _) = shell_with(cx, Arc::clone(&session), TrayStatus::Shown);
    let main = shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::Open(path), cx)),
        Answer::Ok
    );
    cx.run_until_parked();
    wait_for(&session, "le fichier", |s| s.has_document);
    assert_eq!(session.document().sentence_count, 5);
    assert_eq!(cx.windows().len(), 1, "pas de second lecteur");
    let reader = shell.read_with(cx, |s, _| s.reader().cloned()).unwrap();
    assert_eq!(reader, main, "le fichier s'ouvre dans ce lecteur");
}

#[gpui::test]
fn open_of_a_missing_file_is_said_in_the_reader(cx: &mut TestAppContext) {
    // `MainWindow::open` lit le fichier en arrière-plan : l'ordre est
    // accepté (`Ok`), l'erreur s'affiche dans le lecteur.
    let dir = Scratch::new("missing");
    let missing = dir.0.join("absent.md");
    let (shell, _) = shell(cx, TrayStatus::Shown);
    assert_eq!(
        shell.update(cx, |s, cx| s.order(Order::Open(missing), cx)),
        Answer::Ok
    );
    cx.run_until_parked();
    let error = shell.read_with(cx, |s, cx| {
        s.reader().unwrap().read(cx).error().map(str::to_owned)
    });
    assert!(error.is_some(), "le lecteur dit l'erreur");
}

#[gpui::test]
fn orders_during_the_quit_are_refused(cx: &mut TestAppContext) {
    let dir = Scratch::new("quitting");
    let path = dir.file("tard.md", b"Trop tard.");
    let (shell, _) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| s.tray_action(TrayAction::Quit, cx));
    let shown = shell.update(cx, |s, cx| s.order(Order::Show, cx));
    assert!(matches!(shown, Answer::Error(_)), "{shown:?}");
    let opened = shell.update(cx, |s, cx| s.order(Order::Open(path), cx));
    assert!(matches!(opened, Answer::Error(_)), "{opened:?}");
    assert!(cx.windows().is_empty(), "aucune fenêtre ne se rouvre");
}

#[gpui::test]
fn the_reader_settings_follow_the_icon_for_login(cx: &mut TestAppContext) {
    let shell = shell_with_login(cx, TrayStatus::Gone);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert!(
        matches!(reader_login(&shell, cx), LoginSupport::NoTray),
        "sans icône"
    );
    shell.update(cx, |s, cx| s.tray_status(TrayStatus::Shown, cx));
    assert!(
        matches!(reader_login(&shell, cx), LoginSupport::Ready(_)),
        "icône affichée"
    );
    shell.update(cx, |s, cx| s.tray_status(TrayStatus::Gone, cx));
    assert!(
        matches!(reader_login(&shell, cx), LoginSupport::NoTray),
        "icône partie"
    );
    cx.run_until_parked();
}

#[gpui::test]
fn the_reader_settings_wait_while_the_icon_starts(cx: &mut TestAppContext) {
    let shell = shell_with_login(cx, TrayStatus::Starting);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert!(matches!(reader_login(&shell, cx), LoginSupport::Pending));
    shell.update(cx, |s, cx| s.tray_status(TrayStatus::Shown, cx));
    assert!(matches!(reader_login(&shell, cx), LoginSupport::Ready(_)));
    cx.run_until_parked();
}

#[gpui::test]
fn without_a_login_mechanism_the_reader_settings_stay_unavailable(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert!(matches!(
        reader_login(&shell, cx),
        LoginSupport::Unavailable
    ));
}

/// Le câblage de `run` (`shell::wire`) sans garder `AppShell` : le global
/// `Shell` le garde, et les entrées du canal l'atteignent encore après le
/// démarrage.
fn wired(
    cx: &mut TestAppContext,
    status: TrayStatus,
) -> (async_channel::Sender<ShellInput>, Rc<Cell<usize>>) {
    let (inputs, opened, _) = wired_with_tray(cx, status);
    (inputs, opened)
}

/// `wired`, et l'icône factice qu'il a reçue.
fn wired_with_tray(
    cx: &mut TestAppContext,
    status: TrayStatus,
) -> (
    async_channel::Sender<ShellInput>,
    Rc<Cell<usize>>,
    RecordingTray,
) {
    cx.update(gpui_component::init);
    let (inputs, received) = async_channel::unbounded();
    let opened = Rc::new(Cell::new(0));
    let counted = Rc::clone(&opened);
    let session = session();
    let tray = RecordingTray::default();
    let given = tray.clone();
    cx.update(|cx| {
        wire(
            session,
            Some(Box::new(given)),
            status,
            None,
            received,
            move |_, _| counted.set(counted.get() + 1),
            cx,
        )
    });
    cx.run_until_parked();
    (inputs, opened, tray)
}

/// Passe `order` par le canal, comme le fil de l'instance, et rend la
/// réponse.
fn send_order(
    cx: &mut TestAppContext,
    inputs: &async_channel::Sender<ShellInput>,
    order: Order,
) -> Option<Answer> {
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    inputs
        .try_send(ShellInput::Order(order, reply))
        .expect("le canal est ouvert");
    cx.run_until_parked();
    answer.try_recv().ok()
}

#[gpui::test]
fn the_wired_shell_outlives_the_startup(cx: &mut TestAppContext) {
    let (inputs, opened) = wired(cx, TrayStatus::Starting);
    inputs
        .try_send(ShellInput::Tray(TrayEvent::Status(TrayStatus::Shown)))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        send_order(cx, &inputs, Order::Show),
        Some(Answer::Ok),
        "un ordre après l'icône reçoit sa réponse"
    );
    assert_eq!(cx.windows().len(), 1, "le lecteur est ouvert");
    assert_eq!(opened.get(), 1, "le crochet d'ouverture a tourné");
}

#[gpui::test]
fn the_wired_shell_quits_when_the_reader_closes_without_an_icon(cx: &mut TestAppContext) {
    let (inputs, _) = wired(cx, TrayStatus::Unsupported);
    assert_eq!(send_order(cx, &inputs, Order::Show), Some(Answer::Ok));
    let shell = cx.read(|cx| cx.global::<Shell>().0.clone());
    assert!(!quit_requested(&shell, cx));
    close_reader(cx, &shell);
    assert!(
        quit_requested(&shell, cx),
        "le Mac : fermer le lecteur quitte"
    );
}

/// Rétablit la langue globale de l'interface à la fin d'un essai, même s'il
/// échoue. Aucun autre essai de ce fichier ne compare de texte traduit.
struct LangGuard(UiLang);

impl Drop for LangGuard {
    fn drop(&mut self) {
        set_ui_lang(self.0);
    }
}

/// Le texte de la première ligne du menu (« Afficher le lecteur »).
fn first_label(menu: &[TrayItem]) -> &'static str {
    match menu.first() {
        Some(TrayItem::Action { label, .. }) => label,
        other => panic!("la première ligne n'est pas une action : {other:?}"),
    }
}

#[gpui::test]
fn the_icon_menu_follows_the_interface_language(cx: &mut TestAppContext) {
    let _lang = LangGuard(ui_lang());
    set_ui_lang(UiLang::Fr);
    let (inputs, _, tray) = wired_with_tray(cx, TrayStatus::Shown);
    let sent = |tray: &RecordingTray| tray.menus.borrow().last().cloned().unwrap();
    assert_eq!(first_label(&sent(&tray)), "Afficher le lecteur");
    assert_eq!(send_order(cx, &inputs, Order::Show), Some(Answer::Ok));
    let shell = cx.read(|cx| cx.global::<Shell>().0.clone());
    let page = shell.read_with(cx, |s, cx| s.reader().unwrap().read(cx).settings().clone());

    page.update(cx, |p, cx| p.set_ui_language("en", cx));
    cx.run_until_parked();
    assert_eq!(ui_lang(), UiLang::En, "le réglage est appliqué");
    let menu = sent(&tray);
    assert_eq!(first_label(&menu), "Show Reader");
    assert_eq!(menu, dysflow_app::tray::menu(false, false), "tout le menu");

    page.update(cx, |p, cx| p.set_ui_language("fr", cx));
    cx.run_until_parked();
    assert_eq!(first_label(&sent(&tray)), "Afficher le lecteur");
}

#[test]
fn an_order_nobody_has_handled_yet_is_accepted() {
    let (inputs, _received) = async_channel::unbounded();
    let started = Instant::now();
    assert_eq!(
        relay(Order::Show, &inputs, Duration::from_millis(50)),
        Answer::Ok
    );
    assert!(started.elapsed() >= Duration::from_millis(50));
}

#[test]
fn an_order_handled_in_time_returns_its_answer() {
    let (inputs, received) = async_channel::unbounded::<ShellInput>();
    std::thread::spawn(move || {
        if let Ok(ShellInput::Order(_, reply)) = received.recv_blocking() {
            let _ = reply.send(Answer::Unavailable);
        }
    });
    assert_eq!(
        relay(Order::Dictate, &inputs, Duration::from_secs(2)),
        Answer::Unavailable
    );
}

#[test]
fn an_order_to_a_quitting_app_is_refused() {
    let _lang = LangGuard(ui_lang());
    set_ui_lang(UiLang::Fr);
    let (inputs, received) = async_channel::unbounded::<ShellInput>();
    drop(received);
    assert_eq!(
        relay(Order::Show, &inputs, Duration::from_millis(50)),
        Answer::Error("Dysflow est en train de quitter : relancez dans un instant".into())
    );
}
