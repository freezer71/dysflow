//! L'app en fond : le lecteur s'ouvre et se ferme sans que l'app quitte
//! tant que l'icône de la zone de notification est là (`Presence`).
//! `AppShell` reçoit les ordres de l'instance unique et les actions de
//! l'icône, et passe les demandes de dictée à `DictationRequests`.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::Duration;

use dysflow::reader::command::Command;
use dysflow::reader::handle::Request;
use gpui::{
    AnyWindowHandle, App, AppContext, ClipboardItem, Context, Entity, Global, QuitMode, Styled,
    Subscription, Task, Window,
};

use crate::autostart::{self, LoginItem};
use crate::capture::linux::primary_outcome;
use crate::capture::{guard_clipboard, read_step, CaptureChain, CaptureOutcome, ReadStep};
use crate::dictation::controller::{DictationController, PillPlatform};
use crate::dictation::engine::DictationEngine;
use crate::dictation::mic::Microphone;
use crate::dictation::{DictationRequest, DictationRequests};
use crate::hotkey::portal::ShortcutPortal;
use crate::hotkey::service::ShortcutService;
use crate::hotkey::{Action, Grabber};
use crate::instance::protocol::{Answer, Order};
use crate::presence::{Presence, Verdict};
use crate::session::Session;
use crate::tray::{menu, TrayAction, TrayEvent, TrayHandle, TrayItem, TrayStatus};
use crate::window::MainWindow;

/// L'attente du retrait de l'icône avant de quitter (sans quoi Windows
/// garde une icône fantôme jusqu'au survol).
///
/// Ce blocage du fil de l'interface (500 ms au plus, à la sortie seulement)
/// est voulu (Rulings 13 et 28) : c'est la seule exception à « l'interface ne
/// bloque jamais ». L'app s'en va de toute façon.
const REMOVAL_WAIT: Duration = Duration::from_millis(500);

/// L'attente au plus que le lecteur, affiché par « Lire la sélection », soit
/// devant (`set_after_focus`) ; passé ce délai, le presse-papiers seul.
const FOCUS_WAIT: Duration = Duration::from_secs(1);

/// Ouvre la fenêtre du lecteur, sous la racine de gpui-component ; `path`
/// s'ouvre aussitôt, sans bloquer l'interface (voir `MainWindow::new`).
/// `Err` : la fenêtre n'a pas pu s'ouvrir (Metal, wgpu, Windows sans tête).
pub fn open_reader(
    session: Arc<Session>,
    path: Option<PathBuf>,
    cx: &mut App,
) -> Result<(AnyWindowHandle, Entity<MainWindow>), String> {
    // La partie visible de l'écran principal (sans la barre des menus ni le
    // Dock) : la fenêtre s'y place comme sur le Mac.
    let display = cx.primary_display().map(|d| d.visible_bounds());
    let options = crate::frame::window_options(display);
    let mut opened_main = None;
    let opened = cx.open_window(options, |window, cx| {
        let main = MainWindow::build(session, path, window, cx);
        opened_main = Some(main.clone());
        cx.new(|cx| {
            let root = gpui_component::Root::new(main, window, cx);
            // Sur le Mac, la fenêtre est transparente : seul le rectangle
            // arrondi du lecteur se peint (`MainWindow`).
            if cfg!(target_os = "macos") {
                root.bg(gpui::transparent_black())
            } else {
                root
            }
        })
    });
    match (opened, opened_main) {
        (Ok(handle), Some(main)) => Ok((handle.into(), main)),
        (Err(err), _) => Err(format!("{err:#}")),
        (Ok(_), None) => Err(dysflow::tr!(
            "The reader window has no view",
            "La fenêtre du lecteur n'a pas de vue"
        )
        .into()),
    }
}

/// Ce qui arrive des autres fils : un ordre de l'instance unique (avec où
/// rendre la réponse), ou un événement de l'icône.
pub enum ShellInput {
    Order(Order, SyncSender<Answer>),
    Tray(TrayEvent),
}

/// Transmet un ordre de l'instance unique à `AppShell` et attend sa réponse
/// `wait` au plus. Passé ce délai, l'ordre est déjà dans le canal : il sera
/// exécuté, et la réponse est `Ok` (accepté), pas « occupé ». Seul un canal
/// fermé (l'app quitte) refuse l'ordre.
pub fn relay(order: Order, inputs: &async_channel::Sender<ShellInput>, wait: Duration) -> Answer {
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    if inputs.try_send(ShellInput::Order(order, reply)).is_err() {
        return Answer::Error(
            dysflow::tr!(
                "Dysflow is quitting: launch it again in a moment",
                "Dysflow est en train de quitter : relancez dans un instant"
            )
            .into(),
        );
    }
    answer.recv_timeout(wait).unwrap_or(Answer::Ok)
}

type ReaderHook = Box<dyn Fn(&Entity<MainWindow>, &mut App)>;
type Minimize = Box<dyn Fn(&mut Window)>;
type PrimaryReader = Box<dyn Fn(&mut App) -> Option<String>>;

/// L'`AppShell` de l'app, gardé pour toute sa vie : GPUI détruit une entité
/// dès que sa dernière référence forte part, et la tâche qui vide le canal
/// n'en garde qu'une faible.
pub struct Shell(pub Entity<AppShell>);

impl Global for Shell {}

/// Le câblage de l'app en fond : crée `AppShell` (avec `on_reader_opened`,
/// appelé à chaque ouverture du lecteur), le garde dans le global `Shell`,
/// puis lui passe tout ce qui arrive par `received` (les ordres de
/// l'instance, les événements de l'icône), jusqu'à la fermeture du canal.
pub fn wire(
    session: Arc<Session>,
    tray: Option<Box<dyn TrayHandle>>,
    status: TrayStatus,
    login: Option<Arc<dyn LoginItem>>,
    received: async_channel::Receiver<ShellInput>,
    on_reader_opened: impl Fn(&Entity<MainWindow>, &mut App) + 'static,
    cx: &mut App,
) {
    let shell = cx.new(|cx| {
        let mut shell = AppShell::new(session, tray, status, login, cx);
        shell.set_on_reader_opened(on_reader_opened);
        shell
    });
    let weak = shell.downgrade();
    cx.set_global(Shell(shell));
    cx.spawn(async move |cx| {
        while let Ok(input) = received.recv().await {
            if weak.update(cx, |s, cx| s.input(input, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// Le cœur de l'app en fond : le lecteur (au plus un), l'icône, la règle de
/// présence et les demandes de dictée.
pub struct AppShell {
    session: Arc<Session>,
    /// `None` sans hôte, ou une fois l'icône retirée (une seule fois).
    tray: Option<Box<dyn TrayHandle>>,
    presence: Presence,
    reader: Option<(AnyWindowHandle, Entity<MainWindow>)>,
    dictation: Entity<DictationRequests>,
    /// La dictée elle-même (`start_dictation`) ; `None` : les demandes ne
    /// vont nulle part (les essais, le Mac).
    controller: Option<Entity<DictationController>>,
    /// Le raccourci de la dictée (`start_shortcut`) ; `None` : les essais,
    /// le Mac.
    shortcut: Option<Entity<ShortcutService>>,
    on_reader_opened: Option<ReaderHook>,
    /// Les sources de « Lire la sélection » (`set_capture`) ; `None` : le
    /// presse-papiers seul.
    capture: Option<Arc<CaptureChain>>,
    /// Une capture court : un second appui est ignoré.
    capturing: bool,
    /// Le presse-papiers est-il marqué secret (`set_clipboard_secret`) ?
    /// Demandé hors du fil de l'interface, avant que le raccourci ne le
    /// lise ; faux par défaut (les essais, le Mac).
    clipboard_secret: fn() -> bool,
    /// Lire une fois le lecteur devant (GNOME, `set_after_focus`).
    after_focus: bool,
    /// Lit la sélection primaire, sur le fil de l'interface : celle de GPUI
    /// sous Linux, aucune ailleurs ; les essais la remplacent.
    primary: PrimaryReader,
    /// L'attente du lecteur devant (`set_after_focus`) : son abonnement à
    /// l'activation de la fenêtre et sa minuterie.
    focus_seen: Option<Subscription>,
    _focus_wait: Option<Task<()>>,
    /// Réduit la fenêtre du lecteur (`toggle_reader`) ; les essais la
    /// remplacent, la plateforme de test de GPUI ne sachant pas réduire.
    minimize: Minimize,
    /// Le lecteur se réduit-il ici (`can_minimize`) ? Sinon, le raccourci
    /// « Afficher / masquer » ne fait qu'afficher.
    can_minimize: bool,
    /// Le dernier menu envoyé à l'icône.
    menu: Option<Vec<TrayItem>>,
    quit_requested: bool,
    /// L'ouverture à la connexion de ce système (`None` : aucune, ou le
    /// Mac). Les réglages du lecteur la proposent selon l'icône.
    login: Option<Arc<dyn LoginItem>>,
    /// L'attente de l'hôte de l'icône (`Verdict::WaitUntil`).
    _waiting: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl AppShell {
    pub fn new(
        session: Arc<Session>,
        tray: Option<Box<dyn TrayHandle>>,
        status: TrayStatus,
        login: Option<Arc<dyn LoginItem>>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Hors du Mac, GPUI quitte de lui-même à la dernière fenêtre fermée
        // (`QuitMode::Default`) : ici, seule la présence décide.
        cx.set_quit_mode(QuitMode::Explicit);
        let dictation = cx.new(|_| DictationRequests::new());
        let shell = cx.weak_entity();
        let closed = cx.on_window_closed(move |cx, _| {
            // La fermeture se constate à la fin de la mise à jour de la
            // fenêtre, qui peut avoir lieu pendant une mise à jour d'`AppShell`
            // (une fenêtre fermée depuis l'un de ses appels) : `AppShell`
            // serait alors déjà prêté. `defer` attend la fin du cycle.
            let shell = shell.clone();
            cx.defer(move |cx| {
                let _ = shell.update(cx, |this, cx| this.window_closed(cx));
            });
        });
        let quit = cx.on_app_quit(|this, _| {
            // ⌘Q dans le lecteur, ou une sortie par le système : l'icône
            // part si ce n'est déjà fait.
            // L'attente est synchrone : `App::shutdown` n'attend les futurs
            // rendus que `SHUTDOWN_TIMEOUT` (200 ms), et son fil est de toute
            // façon bloqué jusqu'à la fin.
            this.remove_icon();
            async {}
        });
        let observed = cx.observe(&dictation, |this, dictation, cx| {
            let active = dictation.read(cx).active();
            this.presence.set_dictating(active);
            this.refresh_menu(cx);
            this.evaluate(cx);
        });
        let now = cx.background_executor().now();
        let mut this = Self {
            session,
            tray,
            presence: Presence::new(status, now),
            reader: None,
            dictation,
            controller: None,
            shortcut: None,
            on_reader_opened: None,
            capture: None,
            capturing: false,
            clipboard_secret: || false,
            after_focus: false,
            primary: Box::new(system_primary),
            focus_seen: None,
            _focus_wait: None,
            minimize: Box::new(|window| window.minimize_window()),
            can_minimize: true,
            menu: None,
            quit_requested: false,
            login,
            _waiting: None,
            _subscriptions: vec![closed, quit, observed],
        };
        this.refresh_menu(cx);
        this
    }

    /// Branche la dictée sur ses demandes : le moteur, le micro et la pilule
    /// de ce système (`run`), ou leurs doublures (les essais). Elle dit
    /// aussitôt si elle est disponible : un ordre `Dictate` qui suit a sa
    /// réponse.
    pub fn start_dictation(
        &mut self,
        engine: Arc<dyn DictationEngine>,
        mic: Arc<dyn Microphone>,
        platform: PillPlatform,
        cx: &mut Context<Self>,
    ) {
        let requests = self.dictation.clone();
        let session = Arc::clone(&self.session);
        self.controller = Some(
            cx.new(|cx| DictationController::new(requests, session, engine, mic, platform, cx)),
        );
    }

    pub fn dictation_controller(&self) -> Option<&Entity<DictationController>> {
        self.controller.as_ref()
    }

    /// Branche les raccourcis globaux : la dictée sur ses demandes, « Lire
    /// la sélection » et « Afficher / masquer le lecteur » ici ; par la
    /// prise directe et le portail de ce système (`run`), ou leurs
    /// doublures.
    pub fn start_shortcut(
        &mut self,
        grabber: Option<Arc<dyn Grabber>>,
        portal: Arc<dyn ShortcutPortal>,
        cx: &mut Context<Self>,
    ) {
        let requests = self.dictation.clone();
        let session = Arc::clone(&self.session);
        let service = cx.new(|cx| ShortcutService::new(requests, session, grabber, portal, cx));
        let pressed = cx.subscribe(&service, |this, _, action: &Action, cx| {
            let answer = match action {
                Action::ReadSelection => this.read_selection(cx),
                Action::ToggleReader => this.toggle_reader(cx),
                // La dictée suit déjà ses demandes (`DictationRequests`).
                Action::Dictate => return,
            };
            // Aucun client n'attend la réponse : une erreur va au journal.
            if let Answer::Error(message) = answer {
                eprintln!("dysflow: {message}");
            }
        });
        self._subscriptions.push(pressed);
        self.shortcut = Some(service);
        self.give_shortcut(cx);
    }

    pub fn shortcut(&self) -> Option<&Entity<ShortcutService>> {
        self.shortcut.as_ref()
    }

    /// Appelé à chaque ouverture du lecteur (pas à son simple retour devant).
    pub fn set_on_reader_opened(&mut self, hook: impl Fn(&Entity<MainWindow>, &mut App) + 'static) {
        self.on_reader_opened = Some(Box::new(hook));
    }

    /// Les sources de « Lire la sélection » de ce système (`run`), ou leurs
    /// doublures.
    pub fn set_capture(&mut self, chain: Arc<CaptureChain>) {
        self.capture = Some(chain);
    }

    /// Wayland sans data-control (GNOME) : rien ne se lit sans focus.
    /// « Lire la sélection » affiche d'abord le lecteur, puis, une fois
    /// devant, lit la primaire, sinon le presse-papiers.
    pub fn set_after_focus(&mut self, on: bool) {
        self.after_focus = on;
    }

    /// Remplace la lecture de la sélection primaire (les essais).
    pub fn set_primary(&mut self, read: impl Fn(&mut App) -> Option<String> + 'static) {
        self.primary = Box::new(read);
    }

    /// Remplace la réduction de la fenêtre du lecteur (les essais).
    pub fn set_minimize(&mut self, minimize: impl Fn(&mut Window) + 'static) {
        self.minimize = Box::new(minimize);
    }

    /// Le système sait-il réduire le lecteur (`can_minimize`) ? Décidé au
    /// lancement ; vrai par défaut.
    pub fn set_can_minimize(&mut self, on: bool) {
        self.can_minimize = on;
    }

    /// La vue du presse-papiers marqué secret de ce système
    /// (`capture::system_clipboard_is_secret`), ou sa doublure : demandée sur
    /// l'exécuteur d'arrière-plan quand le raccourci va lire le
    /// presse-papiers. Le bouton Coller du lecteur ne la consulte pas.
    pub fn set_clipboard_secret(&mut self, secret: fn() -> bool) {
        self.clipboard_secret = secret;
    }

    /// Une capture de la sélection est en cours.
    pub fn capture_busy(&self) -> bool {
        self.capturing
    }

    /// « Lire la sélection » : la chaîne de capture tourne sur l'exécuteur
    /// d'arrière-plan (elle bloque), puis le lecteur s'ouvre sur le texte,
    /// sur le presse-papiers (sauf marqué secret : `guard_clipboard`), ou dit
    /// pourquoi rien n'est lu. Un appui pendant une capture est ignoré.
    pub fn read_selection(&mut self, cx: &mut Context<Self>) -> Answer {
        if self.capturing {
            return Answer::Ok;
        }
        if self.after_focus {
            return self.read_after_focus(cx);
        }
        self.capturing = true;
        let chain = self.capture.clone();
        let secret = self.clipboard_secret;
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    // Une source qui panique ne doit pas laisser `capturing`
                    // vrai pour toujours : la panne retombe sur le
                    // presse-papiers.
                    let captured = std::panic::catch_unwind(AssertUnwindSafe(|| {
                        let outcome = match chain {
                            Some(chain) => chain.capture(),
                            None => CaptureOutcome::Unsupported,
                        };
                        // Sans sélection, le presse-papiers : un mot de
                        // passe copié n'est ni ouvert ni lu.
                        guard_clipboard(outcome, || {
                            let marked = secret();
                            if marked {
                                eprintln!(
                                    "dysflow: lire : presse-papiers marqué secret : rien n'est lu"
                                );
                            }
                            marked
                        })
                    }));
                    captured.unwrap_or_else(|_| {
                        eprintln!("dysflow: lire : panne de la capture");
                        CaptureOutcome::Unsupported
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.capturing = false;
                this.captured(read_step(outcome), cx);
            });
        })
        .detach();
        Answer::Ok
    }

    /// `set_after_focus` : le lecteur s'affiche, puis lit une fois devant
    /// (`read_focused`), ou au bout de `FOCUS_WAIT` le presse-papiers seul.
    fn read_after_focus(&mut self, cx: &mut Context<Self>) -> Answer {
        if let Err(message) = self.show_reader(None, cx) {
            return Answer::Error(message);
        }
        let Some((handle, _)) = self.reader.clone() else {
            return Answer::Ok;
        };
        self.capturing = true;
        self._focus_wait = Some(cx.spawn(async move |this, cx| {
            // Hors de la mise à jour d'`AppShell` : l'abonnement demande la
            // fenêtre, et la fenêtre en cours de mise à jour ne se rend pas.
            let _ = handle.update(cx, |_, window, cx| {
                // Un lecteur qui vient de s'ouvrir n'est pas encore activé.
                window.activate_window();
                let active = window.is_window_active();
                let _ = this.update(cx, |this, cx| {
                    if active {
                        this.read_focused(true, cx);
                        return;
                    }
                    this.focus_seen =
                        Some(cx.observe_window_activation(window, |this, window, cx| {
                            if window.is_window_active() {
                                this.read_focused(true, cx);
                            }
                        }));
                });
            });
            cx.background_executor().timer(FOCUS_WAIT).await;
            let _ = this.update(cx, |this, cx| this.read_focused(false, cx));
        }));
        Answer::Ok
    }

    /// La lecture d'après le focus, une seule fois par appui : la primaire
    /// si le lecteur est devant (`focused`), sinon le presse-papiers. Pas par
    /// `show_reader` : la fenêtre peut être en cours de mise à jour.
    fn read_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if !self.capturing {
            return;
        }
        self.capturing = false;
        // L'abonnement a servi : le lâcher ici, même depuis son rappel, est
        // prévu par GPUI.
        self.focus_seen = None;
        let Some(main) = self.reader().cloned() else {
            return;
        };
        let primary = if focused {
            primary_outcome((self.primary)(cx))
        } else {
            eprintln!("dysflow: lire : le lecteur n'est pas venu devant");
            CaptureOutcome::Unsupported
        };
        match primary {
            CaptureOutcome::Text(text) => {
                eprintln!(
                    "dysflow: lire : primaire : texte, {} caractères",
                    text.chars().count()
                );
                main.update(cx, |m, cx| m.read_text(text, "selection", cx));
            }
            _ => main.update(cx, |m, cx| m.read_clipboard_then(cx)),
        }
    }

    fn captured(&mut self, step: ReadStep, cx: &mut Context<Self>) {
        match step {
            ReadStep::Open(text) => {
                // Personne à qui répondre : l'erreur ne peut que se perdre.
                if let Ok(main) = self.show_reader(None, cx) {
                    main.update(cx, |m, cx| m.read_text(text, "selection", cx));
                }
            }
            ReadStep::Clipboard => {
                if let Ok(main) = self.show_reader(None, cx) {
                    main.update(cx, |m, cx| m.read_clipboard_then(cx));
                }
            }
            ReadStep::Say(message) => {
                if let Ok(main) = self.show_reader(None, cx) {
                    main.update(cx, |m, cx| m.say(message, cx));
                }
            }
        }
        self.evaluate(cx);
    }

    /// « Afficher ou masquer le lecteur » : devant, il se met en pause et se
    /// réduit ; sinon il revient (ou s'ouvre). Là où la réduction n'est pas
    /// suivie (`can_minimize`), le raccourci ne fait qu'afficher : devant,
    /// rien, pas même la pause.
    pub fn toggle_reader(&mut self, cx: &mut Context<Self>) -> Answer {
        let active = self.reader.as_ref().is_some_and(|(handle, _)| {
            handle
                .update(cx, |_, window, _| window.is_window_active())
                .unwrap_or(false)
        });
        if !active {
            let answer = answer_of(self.show_reader(None, cx));
            self.evaluate(cx);
            return answer;
        }
        if !self.can_minimize {
            return Answer::Ok;
        }
        self.session.send(Request::Command(Command::Pause));
        if let Some((handle, _)) = &self.reader {
            let minimize = &self.minimize;
            let _ = handle.update(cx, |_, window, _| minimize(window));
        }
        Answer::Ok
    }

    pub fn input(&mut self, input: ShellInput, cx: &mut Context<Self>) {
        match input {
            ShellInput::Order(order, reply) => {
                let answer = self.order(order, cx);
                // Le client a pu partir (délai passé) : la réponse se perd.
                let _ = reply.send(answer);
            }
            ShellInput::Tray(TrayEvent::Action(action)) => self.tray_action(action, cx),
            ShellInput::Tray(TrayEvent::Status(status)) => self.tray_status(status, cx),
        }
    }

    pub fn order(&mut self, order: Order, cx: &mut Context<Self>) -> Answer {
        let answer = match order {
            Order::Show => answer_of(self.show_reader(None, cx)),
            Order::Open(path) => answer_of(self.show_reader(Some(path), cx)),
            Order::Dictate => {
                let available = self.request(DictationRequest::Toggle, cx);
                if available {
                    Answer::Ok
                } else {
                    Answer::Unavailable
                }
            }
            Order::CancelDictation => {
                self.request(DictationRequest::Cancel, cx);
                Answer::Ok
            }
            Order::ReadSelection => self.read_selection(cx),
            Order::ToggleReader => self.toggle_reader(cx),
        };
        self.evaluate(cx);
        answer
    }

    pub fn tray_action(&mut self, action: TrayAction, cx: &mut Context<Self>) {
        match action {
            TrayAction::ShowReader => {
                // Personne à qui répondre : l'erreur ne peut que se perdre.
                let _ = self.show_reader(None, cx);
            }
            TrayAction::Dictate => {
                self.request(DictationRequest::Toggle, cx);
            }
            TrayAction::CopyLastDictation => match &self.controller {
                // Sous Wayland, la pilule s'ouvre avec « Copier » : le
                // presse-papiers n'y est écrit qu'après un clic dans l'app.
                Some(controller) => controller.update(cx, |c, cx| c.copy_last(cx)),
                None => {
                    if let Some(text) = self.dictation.read(cx).last_dictation() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    }
                }
            },
            TrayAction::Settings => {
                // Les réglages appartiennent au lecteur.
                if let Ok(main) = self.show_reader(None, cx) {
                    if let Some((handle, _)) = &self.reader {
                        let _ = handle.update(cx, |_, window, cx| {
                            main.update(cx, |m, cx| m.open_settings(window, cx))
                        });
                    }
                }
            }
            TrayAction::Quit => {
                self.quit(cx);
                return;
            }
        }
        self.evaluate(cx);
    }

    pub fn tray_status(&mut self, status: TrayStatus, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.presence.set_tray(status, now);
        self.give_login_support(cx);
        self.evaluate(cx);
    }

    /// Ramène le lecteur devant, ou l'ouvre ; `path` s'y ouvre ensuite.
    pub fn show_reader(
        &mut self,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Result<Entity<MainWindow>, String> {
        // Un ordre arrivé pendant la sortie ne rouvre rien.
        if self.quit_requested {
            return Err(
                dysflow::tr!("Dysflow is quitting", "Dysflow est en train de quitter").into(),
            );
        }
        let alive = self.reader.as_ref().and_then(|(handle, main)| {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .ok()
                .map(|_| main.clone())
        });
        let main = match alive {
            Some(main) => main,
            None => {
                let (handle, main) = open_reader(Arc::clone(&self.session), None, cx)?;
                // Une fenêtre neuve n'est pas forcément devant : sous Windows,
                // GPUI la montre sans la passer au premier plan (le verrou du
                // premier plan la laisse derrière l'app active) ; l'activer
                // passe par son contournement (`SetForegroundWindow`).
                let _ = handle.update(cx, |_, window, _| window.activate_window());
                self.reader = Some((handle, main.clone()));
                self.give_login_support(cx);
                self.give_shortcut(cx);
                if let Some(hook) = &self.on_reader_opened {
                    hook(&main, cx);
                }
                self.presence.set_reader_open(true);
                main
            }
        };
        cx.activate(true);
        if let Some(path) = path {
            main.update(cx, |m, cx| m.open(path, cx));
        }
        Ok(main)
    }

    /// Applique la règle de présence à l'instant de l'exécuteur : quitter,
    /// attendre l'hôte de l'icône (puis réévaluer), ou rester.
    pub fn evaluate(&mut self, cx: &mut Context<Self>) {
        if self.quit_requested {
            return;
        }
        let now = cx.background_executor().now();
        match self.presence.verdict(now) {
            Verdict::Quit => self.quit(cx),
            Verdict::WaitUntil(deadline) => {
                let wait = deadline.saturating_duration_since(now);
                self._waiting = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |this, cx| this.evaluate(cx));
                }));
            }
            Verdict::Stay => self._waiting = None,
        }
    }

    pub fn reader(&self) -> Option<&Entity<MainWindow>> {
        self.reader.as_ref().map(|(_, main)| main)
    }

    pub fn dictation(&self) -> &Entity<DictationRequests> {
        &self.dictation
    }

    /// L'icône est affichée : l'app peut vivre sans fenêtre.
    pub fn resident(&self) -> bool {
        self.presence.resident()
    }

    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    fn request(&mut self, request: DictationRequest, cx: &mut Context<Self>) -> bool {
        self.dictation.update(cx, |d, cx| d.request(request, cx))
    }

    /// Les réglages du lecteur ouvert proposent l'ouverture à la connexion
    /// selon l'icône (`autostart::login_support`).
    fn give_login_support(&mut self, cx: &mut Context<Self>) {
        let Some(main) = self.reader() else {
            return;
        };
        let support = autostart::login_support(self.login.as_ref(), self.presence.tray());
        let page = main.read(cx).settings().clone();
        page.update(cx, |p, cx| p.set_login_support(support, cx));
    }

    /// Les réglages du lecteur ouvert suivent le raccourci de la dictée,
    /// s'il y en a un (`start_shortcut`, par `run` seulement).
    fn give_shortcut(&mut self, cx: &mut Context<Self>) {
        let (Some(main), Some(service)) = (self.reader(), self.shortcut.clone()) else {
            return;
        };
        let page = main.read(cx).settings().clone();
        page.update(cx, |p, cx| p.set_shortcut_service(service, cx));
    }

    /// Une fenêtre s'est fermée : si c'est le lecteur, il est oublié.
    fn window_closed(&mut self, cx: &mut Context<Self>) {
        let Some((handle, _)) = &self.reader else {
            return;
        };
        if cx.windows().contains(handle) {
            return;
        }
        self.reader = None;
        self.presence.set_reader_open(false);
        self.evaluate(cx);
    }

    /// Le menu suit l'état de la dictée et la langue de l'interface (le
    /// lecteur l'appelle quand elle change) ; il ne part que s'il a changé.
    pub fn refresh_menu(&mut self, cx: &mut Context<Self>) {
        let dictation = self.dictation.read(cx);
        let items = menu(dictation.available(), dictation.last_dictation().is_some());
        if self.menu.as_ref() == Some(&items) {
            return;
        }
        if let Some(tray) = &self.tray {
            tray.set_menu(items.clone());
        }
        self.menu = Some(items);
    }

    /// Retire l'icône, une seule fois, en attendant son retrait au plus
    /// `REMOVAL_WAIT` (Rulings 13 et 28). `run` l'appelle aussi avant une
    /// sortie par `process::exit` (aucune fenêtre possible), qui ne passe
    /// pas par `on_app_quit` : sans lui, Windows garderait une icône
    /// fantôme.
    pub fn remove_icon(&mut self) {
        if let Some(tray) = self.tray.take() {
            tray.remove().wait(REMOVAL_WAIT);
        }
    }

    /// L'icône part (attendue au plus `REMOVAL_WAIT`), puis l'app quitte.
    fn quit(&mut self, cx: &mut Context<Self>) {
        self.remove_icon();
        self.quit_requested = true;
        self._waiting = None;
        cx.quit();
    }
}

/// La réduction d'une fenêtre est-elle suivie ici ? Pas sous Wayland avec
/// Hyprland (`HYPRLAND_INSTANCE_SIGNATURE` posé), qui ignore la demande de
/// GPUI ; partout ailleurs, oui. `env` lit une variable d'environnement.
pub fn can_minimize(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    let set = |name: &str| env(name).is_some_and(|v| !v.is_empty());
    !(set("WAYLAND_DISPLAY") && set("HYPRLAND_INSTANCE_SIGNATURE"))
}

/// La sélection primaire de GPUI, que le compositeur Wayland ne donne qu'à
/// la fenêtre qui a le focus (`set_after_focus`).
#[cfg(target_os = "linux")]
fn system_primary(cx: &mut App) -> Option<String> {
    cx.read_from_primary().and_then(|item| item.text())
}

/// Pas de sélection primaire hors de Linux.
#[cfg(not(target_os = "linux"))]
fn system_primary(_: &mut App) -> Option<String> {
    None
}

fn answer_of(shown: Result<Entity<MainWindow>, String>) -> Answer {
    match shown {
        Ok(_) => Answer::Ok,
        Err(message) => Answer::Error(message),
    }
}
