//! Le contrôleur de la dictée : il relie les demandes (`DictationRequests`),
//! la marche (`Flow`), le moteur, le micro, la pilule et le lecteur.
//!
//! Il passe à la marche les demandes, les événements du moteur, les pannes
//! du micro, les fins de lecture et les minuteries, puis exécute les effets
//! qu'elle rend, dans l'ordre. Rien n'y bloque le fil de l'interface : le
//! démarrage du moteur, l'ouverture et la fermeture du micro, la lecture des
//! réglages, la fin de la dictée et la réponse du lecteur se font sur
//! l'exécuteur d'arrière-plan (Ruling 8).

use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::reader::command::Command;
use dysflow::reader::handle::Request;
use dysflow::reader::settings::{DownloadView, SettingsView};
use dysflow::stt::dictation::Event;
use gpui::{App, AppContext, ClipboardItem, Context, Entity, Subscription, Task, WindowHandle};

use crate::dictation::audio::{Spectrum, BANDS};
use crate::dictation::deliver::{Deliverer, Delivery};
use crate::dictation::engine::{DictationEngine, ModelState, Running};
use crate::dictation::flow::{Effect, Flow, Input, Phase};
use crate::dictation::mic::{Capture, MicErrorSink, MicSink, Microphone};
use crate::dictation::pill::{model_label, PillEvent, PillStats, PillView};
use crate::dictation::{DictationRequest, DictationRequests};
use crate::session::Session;

pub use crate::dictation::system::clipboard_reachable;

/// La sonde du téléchargement du modèle.
pub const DOWNLOAD_POLL: Duration = Duration::from_millis(200);
/// Les sondes de suite sans téléchargement ni modèle installé avant
/// l'échec (8 × 200 ms ≈ 1,6 s) : le temps que l'instantané publie un
/// téléchargement à peine accepté, sans sonder sans fin un téléchargement
/// parti sans installer le modèle (Ruling 16, I6).
pub const DOWNLOAD_GONE_PROBES: u32 = 8;
/// Le moyen de saisie a ce temps pour répondre ; au-delà, la pilule garde
/// le texte avec « Copier » (`Delivery::Unreachable`).
pub const DELIVERY_LIMIT: Duration = Duration::from_secs(2);
/// Les barres reçoivent au plus 60 tranches du spectre par seconde.
pub const LEVELS_EVERY: Duration = Duration::from_micros(16_667);

/// L'ouverture de la fenêtre de la pilule.
pub type OpenPill = Box<dyn Fn(&mut App) -> Result<WindowHandle<PillView>, String>>;

/// Ce que la pilule demande à ce système : le presse-papiers est-il à portée
/// sans clic (`clipboard_reachable`), le moyen de saisie qui remet le texte
/// là où il ne l'est pas (`deliverer`, Wayland), et comment ouvrir sa
/// fenêtre. Les essais passent une ouverture sur la plateforme de test de
/// GPUI et une doublure du moyen de saisie.
pub struct PillPlatform {
    pub clipboard_reachable: bool,
    /// `None` : sans moyen de saisie (Linux sans Wayland, ou sans la
    /// dictée), le texte attend « Copier » dans la pilule.
    pub deliverer: Option<Arc<dyn Deliverer>>,
    pub open: OpenPill,
    /// La fenêtre au premier plan est-elle à l'app ? `None` : GPUI seul
    /// décide (`system::own_window_has_keyboard`). Le système :
    /// `system::foreground_is_own` ; les essais donnent leur réponse.
    pub foreground_own: fn() -> Option<bool>,
}

/// La pilule de ce système : `window::open`, et le presse-papiers selon
/// `WAYLAND_DISPLAY`. Sous Wayland (Linux, avec la dictée), le moyen de
/// saisie de `dictation::wayland` ; sa connexion attend la première dictée.
/// Sous Windows (avec la dictée), celui de `dictation::windows_paste`.
pub fn for_this_system() -> PillPlatform {
    let wayland = std::env::var("WAYLAND_DISPLAY").ok();
    PillPlatform {
        clipboard_reachable: clipboard_reachable(std::env::consts::OS, wayland.as_deref()),
        deliverer: wayland_deliverer(wayland.as_deref()).or_else(windows_deliverer),
        open: Box::new(crate::dictation::window::open),
        foreground_own: crate::dictation::system::foreground_is_own,
    }
}

/// Le moyen de saisie sous Wayland : seulement sous Linux, avec la dictée,
/// et quand `WAYLAND_DISPLAY` nomme un compositeur.
fn wayland_deliverer(display: Option<&str>) -> Option<Arc<dyn Deliverer>> {
    #[cfg(target_os = "linux")]
    {
        use crate::dictation::wayland::{deliverer::WaylandDeliverer, rules::wants_wayland};
        if cfg!(feature = "dictation") && wants_wayland(display) {
            return Some(Arc::new(WaylandDeliverer::new()));
        }
    }
    let _ = display;
    None
}

/// Le moyen de saisie sous Windows (`dictation::windows_paste`) : le texte
/// au presse-papiers, Ctrl+V par `SendInput`, l'ancien contenu remis.
fn windows_deliverer() -> Option<Arc<dyn Deliverer>> {
    #[cfg(windows)]
    {
        if cfg!(feature = "dictation") {
            return Some(Arc::new(crate::dictation::windows_paste::WindowsDeliverer));
        }
    }
    None
}

/// Ce qui arrive des fils du moteur et du micro, marqué du numéro de la
/// dictée qui l'a produit : celui d'une dictée annulée est ignoré.
enum Message {
    Engine(u64, Event),
    MicFailed(u64, String),
    Levels(u64, [f32; BANDS]),
}

/// Le moteur lancé, et l'ouverture du micro (son échec, en clair).
type Launched = (Arc<dyn Running>, Result<Box<dyn Capture>, String>);

/// Ce que rend le démarrage, fait hors du fil de l'interface.
struct Started {
    settings: Option<SettingsView>,
    outcome: Result<Launched, String>,
}

impl Started {
    /// Le démarrage d'une dictée qui n'a plus cours : le moteur s'annule et
    /// le micro se ferme, sur le fil qui le rend.
    fn discard(self) {
        if let Ok((running, capture)) = self.outcome {
            running.cancel();
            drop(capture);
        }
    }
}

/// L'étape du téléchargement du modèle `model` que dit l'instantané du
/// lecteur (Ruling 14) : sa progression (jamais 1 tant qu'il court), son
/// échec, ou sa fin, quand il a quitté l'instantané et que le modèle est
/// installé. `None` : rien de neuf, attendre. Le téléchargement d'un autre
/// paquet (une voix, une autre dictée) ne dit rien de lui.
///
/// `absent` compte les sondes de suite où le téléchargement manque à
/// l'instantané sans que le modèle soit installé ; à
/// `DOWNLOAD_GONE_PROBES`, c'est un échec (Ruling 16, I6).
/// Comment la dictée obtient son modèle, d'après le téléchargement du
/// lecteur (il n'en mène qu'un à la fois).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStart {
    /// Le sien court déjà : suivi, pas relancé.
    Follow,
    /// Un autre court (la voix du premier lancement) : attendre sa fin,
    /// sinon le lecteur refuserait (« téléchargement déjà en cours »).
    Wait,
    /// Rien ne court (ou un échec) : le demander.
    Ask,
}

pub fn download_start(download: Option<&DownloadView>, model: &str) -> DownloadStart {
    match download {
        Some(d) if d.failed.is_none() && d.id == model => DownloadStart::Follow,
        Some(d) if d.failed.is_none() => DownloadStart::Wait,
        _ => DownloadStart::Ask,
    }
}

pub fn download_step(
    download: Option<&DownloadView>,
    installed: bool,
    absent: &mut u32,
    model: &str,
) -> Option<Input> {
    let here = download.filter(|d| d.id == model);
    if here.is_some() || installed {
        *absent = 0;
    }
    match here {
        Some(d) => Some(match &d.failed {
            Some(message) => Input::DownloadFailed(message.clone()),
            None => {
                let fraction = if d.total == 0 {
                    0.0
                } else {
                    d.received as f32 / d.total as f32
                };
                Input::Download(fraction.clamp(0.0, 0.99))
            }
        }),
        None if installed => Some(Input::Download(1.0)),
        None => {
            *absent += 1;
            (*absent >= DOWNLOAD_GONE_PROBES).then(|| {
                Input::DownloadFailed(
                    dysflow::tr!(
                        "the download ended without installing it",
                        "le téléchargement s'est arrêté sans l'installer"
                    )
                    .to_string(),
                )
            })
        }
    }
}

/// La pilule ouverte : sa fenêtre, sa vue, et si elle part (`leave`).
struct Pill {
    handle: WindowHandle<PillView>,
    view: Entity<PillView>,
    leaving: bool,
    _events: Subscription,
}

pub struct DictationController {
    requests: Entity<DictationRequests>,
    session: Arc<Session>,
    engine: Arc<dyn DictationEngine>,
    mic: Arc<dyn Microphone>,
    platform: PillPlatform,
    flow: Flow,
    available: bool,
    pill: Option<Pill>,
    /// Le numéro de la dictée en cours ; avance à chaque démarrage et à
    /// chaque annulation.
    dictation: u64,
    running: Option<Arc<dyn Running>>,
    capture: Option<Box<dyn Capture>>,
    /// Le micro a été arrêté avant que son ouverture ne revienne.
    mic_stopped: bool,
    /// La fin a été demandée avant que le moteur ne soit là.
    finish_wanted: bool,
    show_stats: bool,
    /// La pilule n'a pas pu s'ouvrir pendant les effets en cours : la
    /// dictée s'annule après eux, et rien ne démarre d'ici là (I3).
    unshown: bool,
    /// Les sondes de suite sans téléchargement ni modèle (`download_step`).
    download_absent: u32,
    /// Le modèle dont le téléchargement est suivi : celui choisi quand il a
    /// été demandé.
    downloading: &'static str,
    messages: async_channel::Sender<Message>,
    _download: Option<Task<()>>,
    _receive: Task<()>,
    _requests: Subscription,
}

impl DictationController {
    pub fn new(
        requests: Entity<DictationRequests>,
        session: Arc<Session>,
        engine: Arc<dyn DictationEngine>,
        mic: Arc<dyn Microphone>,
        platform: PillPlatform,
        cx: &mut Context<Self>,
    ) -> Self {
        let available = engine.state() != ModelState::Unsupported;
        requests.update(cx, |r, cx| r.set_available(available, cx));
        let subscription = cx.subscribe(&requests, |this, _, request, cx| {
            // Un binaire qui ne sait pas dicter ne montre rien.
            if !this.available {
                return;
            }
            match request {
                DictationRequest::Toggle => this.input(Input::Toggle, cx),
                DictationRequest::Cancel => this.input(Input::Cancel, cx),
            }
        });
        let (messages, received) = async_channel::unbounded::<Message>();
        let receive = cx.spawn(async move |this, cx| {
            while let Ok(message) = received.recv().await {
                if this
                    .update(cx, |this, cx| this.message(message, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            flow: if platform.deliverer.is_some() {
                Flow::new(platform.clipboard_reachable).delivering()
            } else {
                Flow::new(platform.clipboard_reachable)
            },
            requests,
            session,
            engine,
            mic,
            platform,
            available,
            pill: None,
            dictation: 0,
            running: None,
            capture: None,
            mic_stopped: false,
            finish_wanted: false,
            show_stats: false,
            unshown: false,
            download_absent: 0,
            downloading: "",
            messages,
            _download: None,
            _receive: receive,
            _requests: subscription,
        }
    }

    /// La phase de la marche (les essais).
    pub fn phase(&self) -> &Phase {
        self.flow.phase()
    }

    /// La vue de la pilule ouverte, même pendant son départ (les essais).
    pub fn pill(&self) -> Option<Entity<PillView>> {
        self.pill.as_ref().map(|p| p.view.clone())
    }

    /// « Copier la dernière dictée » : écrite tout de suite là où le
    /// presse-papiers est à portée ; sous Wayland, par le moyen de saisie,
    /// et s'il ne peut pas, la pilule s'ouvre avec le texte et « Copier »
    /// (le compositeur exige un clic dans l'app).
    pub fn copy_last(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.requests.read(cx).last_dictation().map(str::to_owned) else {
            return;
        };
        if self.platform.clipboard_reachable {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return;
        }
        // Pendant une remise, le moyen de saisie tient le presse-papiers
        // (le texte transitoire, puis l'ancien contenu) : ne pas le croiser.
        if *self.flow.phase() == Phase::Delivering {
            return;
        }
        let Some(deliverer) = self.platform.deliverer.clone() else {
            self.input(Input::Hold(text), cx);
            return;
        };
        // Comme le collage : au-delà de `DELIVERY_LIMIT` (compositeur figé),
        // la future est lâchée et la pilule montre le texte avec « Copier ».
        let limit = cx.background_executor().timer(DELIVERY_LIMIT);
        let copy = cx.background_spawn(futures_lite::future::or(
            deliverer.copy(text.clone()),
            async move {
                limit.await;
                false
            },
        ));
        cx.spawn(async move |this, cx| {
            if !copy.await {
                let _ = this.update(cx, |this, cx| this.input(Input::Hold(text), cx));
            }
        })
        .detach();
    }

    fn input(&mut self, input: Input, cx: &mut Context<Self>) {
        let before = self.flow.phase().trace();
        if let Some(line) = input.trace() {
            eprintln!("dysflow: dictée : {line}");
        }
        for effect in self.flow.input(input) {
            self.run(effect, cx);
        }
        // Une dictée sans pilule écouterait sans que rien ne le montre :
        // elle s'annule (le texte dit est retenu, comme par la croix).
        if std::mem::take(&mut self.unshown) && *self.flow.phase() != Phase::Hidden {
            for effect in self.flow.input(Input::Cancel) {
                self.run(effect, cx);
            }
        }
        let after = self.flow.phase().trace();
        // Le pourcentage du téléchargement change à chaque sonde : seul le
        // passage d'une étape à l'autre est écrit.
        if !(before.starts_with("téléchargement") && after.starts_with("téléchargement"))
            && before != after
        {
            eprintln!("dysflow: dictée : {before} → {after}");
        }
        self.show_phase(cx);
        self.publish_active(cx);
    }

    fn run(&mut self, effect: Effect, cx: &mut Context<Self>) {
        match effect {
            Effect::Show => self.show(cx),
            Effect::Hide => self.hide(cx),
            Effect::PauseReading => self.session.send(Request::Command(Command::Pause)),
            // L'annulation suit : ni téléchargement ni micro d'ici là.
            Effect::Download | Effect::StartEngine if self.unshown => {}
            Effect::Download => self.download(cx),
            Effect::StartEngine => self.start_engine(cx),
            Effect::StopMic => {
                self.mic_stopped = true;
                if let Some(capture) = self.capture.take() {
                    drop_off_thread(capture, cx);
                }
            }
            Effect::Finish => self.finish(cx),
            Effect::CancelEngine => self.cancel_engine(cx),
            Effect::WriteClipboard(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            Effect::After(delay, n) => {
                let timer = cx.background_executor().timer(delay);
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |this, cx| this.input(Input::Timer(n), cx));
                })
                .detach();
            }
            Effect::Deliver(text) => self.deliver(text, cx),
            Effect::Remember(text) => {
                self.requests
                    .update(cx, |r, cx| r.set_last_dictation(Some(text), cx));
            }
        }
    }

    /// Remet le texte : une fenêtre ouverte de l'app, hors pilule, a le
    /// clavier, GPUI peut écrire et Ctrl+V irait à Dysflow, le texte est
    /// seulement copié (parité Mac `ownWindow`) ; sinon le moyen de saisie
    /// le colle, hors du fil de l'interface, en `DELIVERY_LIMIT` au plus.
    /// Sa réponse d'une dictée annulée entre-temps est ignorée, comme les
    /// messages du moteur.
    fn deliver(&mut self, text: String, cx: &mut Context<Self>) {
        let pill = self.pill.as_ref().map(|p| p.handle.window_id());
        // Une fenêtre fermée (la pilule partie) n'a plus le clavier, même si
        // la plateforme la dit encore active ; sous Windows, une autre app au
        // premier plan l'emporte sur la fenêtre que GPUI dit active.
        let open = cx.windows();
        let gpui = cx
            .active_window()
            .is_some_and(|w| open.contains(&w) && Some(w.window_id()) != pill);
        let foreground = (self.platform.foreground_own)();
        let own = crate::dictation::system::own_window_has_keyboard(gpui, foreground);
        eprintln!(
            "dysflow: dictée : remise ({}, fenêtre active de GPUI : {gpui}, premier plan à Dysflow : {foreground:?})",
            if own { "copie" } else { "collage" }
        );
        if own {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.input(Input::Delivered(Delivery::Copied), cx);
            return;
        }
        let Some(deliverer) = self.platform.deliverer.clone() else {
            self.input(Input::Delivered(Delivery::Unreachable), cx);
            return;
        };
        let n = self.dictation;
        // Au-delà de la limite, la future du collage est lâchée et la pilule
        // garde le texte. Une réponse plus tardive n'arrive donc jamais ici ;
        // et si elle arrivait, la marche, sortie de `Delivering`, l'ignorerait.
        let limit = cx.background_executor().timer(DELIVERY_LIMIT);
        let pasted = cx.background_spawn(futures_lite::future::or(
            deliverer.paste(text),
            async move {
                limit.await;
                Delivery::Unreachable
            },
        ));
        cx.spawn(async move |this, cx| {
            let outcome = pasted.await;
            let _ = this.update(cx, |this, cx| {
                // Le numéro écarte la réponse d'une dictée annulée. Mais une
                // marche en `Delivering` n'attend que cette réponse-ci (une
                // remise à la fois, ni appui ni Échap ne la quittent) : elle
                // la reçoit même si le numéro a changé, pour ne jamais rester
                // en remise.
                if this.dictation == n || *this.flow.phase() == Phase::Delivering {
                    this.input(Input::Delivered(outcome), cx);
                }
            });
        })
        .detach();
    }

    /// Ouvre la pilule ; déjà ouverte, rien. Une pilule qui part est fermée
    /// aussitôt, et une neuve s'ouvre (Ruling 13).
    fn show(&mut self, cx: &mut Context<Self>) {
        if let Some(pill) = &self.pill {
            if !pill.leaving {
                return;
            }
        }
        if let Some(leaving) = self.pill.take() {
            close_window(leaving.handle, cx);
        }
        let opened = (self.platform.open)(cx).and_then(|handle| {
            handle
                .update(cx, |_, _, cx| cx.entity())
                .map(|view| (handle, view))
                .map_err(|e| e.to_string())
        });
        match opened {
            Ok((handle, view)) => {
                let events = cx.subscribe(&view, Self::pill_event);
                self.pill = Some(Pill {
                    handle,
                    view,
                    leaving: false,
                    _events: events,
                });
            }
            // Sans pilule, la dictée s'annule à la fin des effets en cours
            // (`input`) : jamais de micro qui écoute sans rien montrer.
            Err(err) => {
                eprintln!(
                    "{}",
                    dysflow::tr!(
                        en = "dysflow: the dictation pill cannot open ({})",
                        fr = "dysflow : la pilule de la dictée ne peut pas s'ouvrir ({})",
                        err
                    )
                );
                self.unshown = true;
            }
        }
    }

    /// La pilule part, animée ; sa fenêtre se ferme sur `PillEvent::Left`
    /// (Ruling 11). Fermée ou déjà partante, rien.
    fn hide(&mut self, cx: &mut Context<Self>) {
        if let Some(pill) = self.pill.as_mut().filter(|p| !p.leaving) {
            pill.leaving = true;
            pill.view.update(cx, |v, cx| v.leave(cx));
        }
    }

    fn pill_event(&mut self, view: Entity<PillView>, event: &PillEvent, cx: &mut Context<Self>) {
        match event {
            PillEvent::Copy => self.input(Input::Copied, cx),
            PillEvent::Close => self.input(Input::Cancel, cx),
            PillEvent::Left => {
                if self.pill.as_ref().is_some_and(|p| p.view == view) {
                    if let Some(pill) = self.pill.take() {
                        close_window(pill.handle, cx);
                    }
                    self.publish_active(cx);
                }
            }
        }
    }

    /// La pilule ouverte dessine la phase, le texte et les mesures.
    fn show_phase(&mut self, cx: &mut Context<Self>) {
        let Some(pill) = self.pill.as_ref().filter(|p| !p.leaving) else {
            return;
        };
        let phase = self.flow.phase().clone();
        if phase == Phase::Hidden {
            return;
        }
        let stats = PillStats {
            model: dysflow::models::CATALOG
                .iter()
                .find(|p| p.id == self.engine.model_id())
                .map(|p| model_label(p.display_name.get())),
            load_time: self.flow.load_time(),
            loading: self.flow.loading(),
            latency: self.flow.latency(),
            memory: self.flow.memory(),
            show_stats: self.show_stats,
        };
        let transcript = self.flow.transcript().clone();
        pill.view
            .update(cx, |v, cx| v.set(phase, transcript, stats, cx));
    }

    /// L'app reste tant qu'une dictée court ou que sa pilule est à l'écran.
    fn publish_active(&mut self, cx: &mut Context<Self>) {
        let active = *self.flow.phase() != Phase::Hidden || self.pill.is_some();
        if self.requests.read(cx).active() != active {
            self.requests.update(cx, |r, cx| r.set_active(active, cx));
        }
    }

    fn message(&mut self, message: Message, cx: &mut Context<Self>) {
        match message {
            Message::Engine(n, event) if n == self.dictation => {
                self.input(Input::Engine(event), cx)
            }
            Message::MicFailed(n, reason) if n == self.dictation => {
                self.input(Input::MicFailed(reason), cx)
            }
            Message::Levels(n, levels) if n == self.dictation => {
                if let Some(pill) = self.pill.as_ref().filter(|p| !p.leaving) {
                    pill.view.update(cx, |v, cx| v.set_levels(levels, cx));
                }
            }
            _ => {}
        }
    }

    /// Le modèle choisi manque : la marche le télécharge (jamais un autre ne
    /// dicte à sa place). Sinon, hors du fil de
    /// l'interface, les réglages (le micro choisi, les mesures), le moteur,
    /// puis le micro, dont le son va au moteur et au spectre.
    fn start_engine(&mut self, cx: &mut Context<Self>) {
        match self.engine.state() {
            ModelState::Missing => {
                self.input(Input::ModelMissing, cx);
                return;
            }
            ModelState::Unsupported | ModelState::Installed => {}
        }
        self.dictation += 1;
        let n = self.dictation;
        self.mic_stopped = false;
        self.finish_wanted = false;
        let (session, engine, mic) = (
            Arc::clone(&self.session),
            Arc::clone(&self.engine),
            Arc::clone(&self.mic),
        );
        let messages = self.messages.clone();
        let started = cx.background_spawn(async move {
            let settings = session.settings();
            if let Some(s) = &settings {
                engine.set_keep_minutes(s.keep_voice_minutes);
            }
            let events = messages.clone();
            let running: Arc<dyn Running> = match engine.start(Box::new(move |event| {
                let _ = events.try_send(Message::Engine(n, event));
            })) {
                Ok(running) => Arc::from(running),
                Err(reason) => {
                    return Started {
                        settings,
                        outcome: Err(reason),
                    }
                }
            };
            let device = settings
                .as_ref()
                .map(|s| s.input_device.clone())
                .unwrap_or_default();
            let capture = mic
                .open(
                    &device,
                    sink(Arc::clone(&running), messages.clone(), n),
                    failures(messages, n),
                )
                .map_err(|e| e.message());
            Started {
                settings,
                outcome: Ok((running, capture)),
            }
        });
        cx.spawn(async move |this, cx| {
            let mut started = Some(started.await);
            let _ = this.update(cx, |this, cx| {
                if let Some(started) = started.take() {
                    this.started(n, started, cx);
                }
            });
            // Le contrôleur parti : rien ne doit rester ouvert.
            if let Some(left) = started {
                cx.background_spawn(async move { left.discard() }).detach();
            }
        })
        .detach();
    }

    fn started(&mut self, n: u64, started: Started, cx: &mut Context<Self>) {
        if n != self.dictation {
            cx.background_spawn(async move { started.discard() })
                .detach();
            return;
        }
        if let Some(settings) = &started.settings {
            self.show_stats = settings.dictation_stats;
        }
        match started.outcome {
            Err(reason) => self.input(Input::Engine(Event::Failed(reason)), cx),
            Ok((running, capture)) => {
                self.running = Some(running);
                match capture {
                    Ok(capture) if self.mic_stopped => drop_off_thread(capture, cx),
                    Ok(capture) => self.capture = Some(capture),
                    Err(_) if self.mic_stopped => {}
                    Err(reason) => self.input(Input::MicFailed(reason), cx),
                }
                if self.finish_wanted {
                    self.finish(cx);
                }
                self.show_phase(cx);
            }
        }
    }

    /// La fin de la parole, sur un fil : le texte revient en `Finished`.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let Some(running) = self.running.clone() else {
            self.finish_wanted = true;
            return;
        };
        self.finish_wanted = false;
        let n = self.dictation;
        let finished = cx.background_spawn(async move { running.finish() });
        cx.spawn(async move |this, cx| {
            let result = finished.await;
            let _ = this.update(cx, |this, cx| {
                if this.dictation == n {
                    this.running = None;
                    this.input(Input::Finished(result), cx);
                }
            });
        })
        .detach();
    }

    /// Le moteur s'annule, le micro se ferme, la sonde du téléchargement
    /// s'arrête (le téléchargement, lui, continue pour la prochaine fois) ;
    /// tout ce qui arrive encore de cette dictée est ignoré.
    fn cancel_engine(&mut self, cx: &mut Context<Self>) {
        self.dictation += 1;
        self.finish_wanted = false;
        self._download = None;
        if let Some(running) = self.running.take() {
            cx.background_spawn(async move { running.cancel() })
                .detach();
        }
        if let Some(capture) = self.capture.take() {
            drop_off_thread(capture, cx);
        }
    }

    /// Demande le modèle choisi au lecteur, sauf si son téléchargement court
    /// déjà (il est alors suivi, pas relancé), puis sonde sa progression.
    fn download(&mut self, cx: &mut Context<Self>) {
        let model = self.engine.model_id();
        self.downloading = model;
        self.download_absent = 0;
        self._download = Some(cx.spawn(async move |this, cx| {
            // Un autre téléchargement court : la pilule reste à 0 % jusqu'à
            // sa fin, puis le modèle est demandé.
            let start = loop {
                let start = this.update(cx, |this, _| {
                    download_start(this.session.snapshot().download.as_ref(), model)
                });
                match start {
                    Ok(DownloadStart::Wait) => {
                        cx.background_executor().timer(DOWNLOAD_POLL).await;
                    }
                    Ok(start) => break start,
                    Err(_) => return,
                }
            };
            let reply = (start == DownloadStart::Ask)
                .then(|| {
                    this.update(cx, |this, _| {
                        this.session.post(move |reader| {
                            reader.install_voice(model).map_err(|e| e.to_string())
                        })
                    })
                    .ok()
                })
                .flatten();
            if let Some(reply) = reply {
                let answer = cx
                    .background_spawn(async move { reply.wait_unbounded() })
                    .await;
                let refused = match answer {
                    Some(Ok(())) => None,
                    Some(Err(reason)) => Some(reason),
                    None => Some(
                        dysflow::tr!("the reader stopped", "le lecteur s'est arrêté").to_string(),
                    ),
                };
                if let Some(reason) = refused {
                    let _ =
                        this.update(cx, |this, cx| this.input(Input::DownloadFailed(reason), cx));
                    return;
                }
            }
            loop {
                cx.background_executor().timer(DOWNLOAD_POLL).await;
                match this.update(cx, |this, cx| this.poll_download(cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        }));
    }

    /// Une sonde : rend `true` tant qu'il faut sonder encore.
    fn poll_download(&mut self, cx: &mut Context<Self>) -> bool {
        if !matches!(self.flow.phase(), Phase::Preparing { download: Some(_) }) {
            return false;
        }
        let installed = self.engine.state() == ModelState::Installed;
        let snapshot = self.session.snapshot();
        let Some(step) = download_step(
            snapshot.download.as_ref(),
            installed,
            &mut self.download_absent,
            self.downloading,
        ) else {
            return true;
        };
        let more = matches!(step, Input::Download(f) if f < 1.0);
        self.input(step, cx);
        more
    }
}

/// Le son du micro : au moteur, et au spectre, dont les tranches partent
/// vers la pilule au plus 60 fois par seconde.
fn sink(running: Arc<dyn Running>, messages: async_channel::Sender<Message>, n: u64) -> MicSink {
    let mut spectrum = Spectrum::new();
    let mut last: Option<Instant> = None;
    let mut silence = crate::dictation::mic::SilenceWatch::default();
    Box::new(move |samples| {
        running.push(samples);
        // Un micro coupé par le système s'ouvre sans erreur et ne donne
        // que des zéros : la dictée le dit au lieu d'écouter le vide.
        if silence.push(samples) {
            let muted = crate::dictation::mic::MicError::Silent.message();
            let _ = messages.try_send(Message::MicFailed(n, muted));
        }
        if let Some(levels) = spectrum.push(samples) {
            let now = Instant::now();
            if last.is_none_or(|at| now.duration_since(at) >= LEVELS_EVERY) {
                last = Some(now);
                let _ = messages.try_send(Message::Levels(n, levels));
            }
        }
    })
}

/// La panne d'un micro qui écoutait : `Input::MicFailed` (Ruling 7).
fn failures(messages: async_channel::Sender<Message>, n: u64) -> MicErrorSink {
    Box::new(move |error| {
        let _ = messages.try_send(Message::MicFailed(n, error.message()));
    })
}

/// Lâcher une écoute attend la fin de son fil : jamais sur celui de
/// l'interface.
fn drop_off_thread(capture: Box<dyn Capture>, cx: &mut App) {
    cx.background_spawn(async move { drop(capture) }).detach();
}

fn close_window(handle: WindowHandle<PillView>, cx: &mut App) {
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictation::engine::MODEL_ID;
    use dysflow::i18n::{with_ui_lang, UiLang};

    fn view(id: &str, received: u64, failed: Option<&str>) -> DownloadView {
        DownloadView {
            id: id.into(),
            received,
            total: 200,
            failed: failed.map(str::to_owned),
        }
    }

    #[test]
    fn the_dictation_waits_for_another_download_then_asks_for_its_own() {
        assert_eq!(download_start(None, MODEL_ID), DownloadStart::Ask);
        let voice = view("kokoro_82m_int8", 10, None);
        assert_eq!(download_start(Some(&voice), MODEL_ID), DownloadStart::Wait);
        let failed = view("kokoro_82m_int8", 10, Some("réseau"));
        assert_eq!(download_start(Some(&failed), MODEL_ID), DownloadStart::Ask);
        let own = view(MODEL_ID, 10, None);
        assert_eq!(download_start(Some(&own), MODEL_ID), DownloadStart::Follow);
        let own_failed = view(MODEL_ID, 10, Some("réseau"));
        assert_eq!(
            download_start(Some(&own_failed), MODEL_ID),
            DownloadStart::Ask
        );
    }

    #[test]
    fn the_download_says_its_progress_but_never_one_while_it_runs() {
        let absent = &mut 0;
        let d = view(MODEL_ID, 50, None);
        assert_eq!(
            download_step(Some(&d), false, absent, MODEL_ID),
            Some(Input::Download(0.25))
        );
        let full = view(MODEL_ID, 200, None);
        assert_eq!(
            download_step(Some(&full), true, absent, MODEL_ID),
            Some(Input::Download(0.99)),
            "100 % reçus, mais pas encore sorti de l'instantané"
        );
        let unknown = DownloadView {
            total: 0,
            ..view(MODEL_ID, 0, None)
        };
        assert_eq!(
            download_step(Some(&unknown), false, absent, MODEL_ID),
            Some(Input::Download(0.0))
        );
        assert_eq!(*absent, 0);
    }

    #[test]
    fn the_download_ends_only_once_gone_and_installed() {
        let absent = &mut 0;
        assert_eq!(
            download_step(None, true, absent, MODEL_ID),
            Some(Input::Download(1.0))
        );
        assert_eq!(
            download_step(None, false, absent, MODEL_ID),
            None,
            "pas encore publié"
        );
        // Un autre téléchargement (une voix) ne dit rien du modèle.
        let other = view("kokoro_82m_int8", 10, None);
        assert_eq!(download_step(Some(&other), false, absent, MODEL_ID), None);
        assert_eq!(
            download_step(Some(&other), true, absent, MODEL_ID),
            Some(Input::Download(1.0))
        );
    }

    /// Ruling 16 (I6) : parti sans échec et sans modèle installé, le
    /// téléchargement finit en échec après quelques sondes, pas jamais.
    #[test]
    fn a_download_gone_without_the_model_fails_after_a_few_probes() {
        with_ui_lang(UiLang::Fr, || {
            let absent = &mut 0;
            for _ in 1..DOWNLOAD_GONE_PROBES {
                assert_eq!(download_step(None, false, absent, MODEL_ID), None);
            }
            assert_eq!(
                download_step(None, false, absent, MODEL_ID),
                Some(Input::DownloadFailed(
                    "le téléchargement s'est arrêté sans l'installer".into()
                ))
            );
            assert!(DOWNLOAD_POLL * DOWNLOAD_GONE_PROBES >= Duration::from_millis(1500));
        });
        // Le téléchargement revu dans l'instantané, ou le modèle installé,
        // remet le compte à zéro.
        let absent = &mut 0;
        let d = view(MODEL_ID, 50, None);
        for _ in 1..DOWNLOAD_GONE_PROBES {
            download_step(None, false, absent, MODEL_ID);
        }
        download_step(Some(&d), false, absent, MODEL_ID);
        assert_eq!(*absent, 0);
        assert_eq!(download_step(None, false, absent, MODEL_ID), None);
        // Une autre voix ne compte pas comme le modèle.
        let other = view("kokoro_82m_int8", 10, None);
        for _ in 1..DOWNLOAD_GONE_PROBES {
            download_step(Some(&other), false, absent, MODEL_ID);
        }
        assert!(matches!(
            download_step(Some(&other), false, absent, MODEL_ID),
            Some(Input::DownloadFailed(_))
        ));
    }

    /// Le téléchargement suivi est celui du modèle choisi : celui d'un autre
    /// modèle de dictée ne dit rien de lui.
    #[test]
    fn the_download_follows_the_chosen_model() {
        let absent = &mut 0;
        let whisper = view("whisper_small_int8", 50, None);
        assert_eq!(
            download_step(Some(&whisper), false, absent, "whisper_small_int8"),
            Some(Input::Download(0.25))
        );
        let parakeet = view(MODEL_ID, 50, None);
        assert_eq!(
            download_step(Some(&parakeet), false, absent, "whisper_small_int8"),
            None,
            "Parakeet n'est pas le modèle choisi"
        );
        assert_eq!(*absent, 1);
    }

    #[test]
    fn a_failed_download_is_said() {
        let failed = view(MODEL_ID, 0, Some("réseau coupé"));
        assert_eq!(
            download_step(Some(&failed), false, &mut 0, MODEL_ID),
            Some(Input::DownloadFailed("réseau coupé".into()))
        );
    }
}
