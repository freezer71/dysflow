//! Le service des raccourcis globaux : il choisit le moyen (le portail
//! du bureau, la prise directe, sinon les commandes `--dicter`, `--lire`,
//! `--lecteur`), pose de lui-même la combinaison des réglages de chaque
//! action (`Action`), et émet l'action à chaque appui ; la dictée bascule
//! aussi d'elle-même. Échap n'est pris que pendant une dictée, puis rendu
//! aux autres apps. Le réglage (`set_combo`, `suspend`, `resume`, `choose`)
//! passe par lui. Le portail porte les trois raccourcis dans une seule
//! session.
//!
//! Rien ici ne bloque l'interface : les réglages se lisent, les prises se
//! font et les écritures s'attendent sur l'exécuteur d'arrière-plan
//! (Ruling 4). Aucun réveil à vide : chaque tâche attend un appui, un
//! évènement du portail ou une réponse.

use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::reader::settings::{SettingsPatch, SettingsView};
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, EventEmitter, Subscription, Task, WeakEntity,
};

use super::hyprland::{hyprland_line, HyprSyntax};
use super::portal::{PortalCommand, PortalEvent, Preferred, ShortcutPortal, Triggers};
use super::{taken_text, Action, Grab, GrabError, Grabber, Hotkey};
use crate::dictation::{DictationRequest, DictationRequests};
use crate::session::Session;

/// Les reprises d'une combinaison tout juste lâchée (Ruling 6) : le fil de
/// la prise précédente la relâche après le signal de son `Drop`.
const RETRIES: usize = 3;
const RETRY_DELAY: Duration = Duration::from_millis(100);

/// Ce qui tient le raccourci.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Means {
    /// Le portail `GlobalShortcuts` du bureau (Wayland, et X11 qui l'offre).
    Portal,
    /// La prise directe : Windows, X11.
    Grab,
    /// Rien : la commande `dysflow-app --dicter`, à lier dans le bureau.
    Command,
}

/// Le moyen du raccourci. Windows : la prise directe ; Linux : le portail
/// s'il est là, sinon X11 (`DISPLAY` posé et `WAYLAND_DISPLAY` absent, voir
/// `x11_session`), sinon la commande.
pub fn choose_means(os_windows: bool, portal: bool, x11: bool) -> Means {
    if os_windows {
        Means::Grab
    } else if portal {
        Means::Portal
    } else if x11 {
        Means::Grab
    } else {
        Means::Command
    }
}

/// Une session X11 : `DISPLAY` posé et `WAYLAND_DISPLAY` absent (sous
/// XWayland, une prise X11 ne verrait que les apps X11).
pub fn x11_session() -> bool {
    std::env::var_os("DISPLAY").is_some() && std::env::var_os("WAYLAND_DISPLAY").is_none()
}

/// Ce que la ligne d'un raccourci montre.
#[derive(Clone, PartialEq, Debug)]
pub enum ShortcutState {
    /// Le lancement : réglages et portail pas encore lus.
    Starting,
    /// Le bureau garde le raccourci ; `trigger` est ce qu'il en dit,
    /// `None` si rien n'est lié.
    Portal { trigger: Option<String> },
    /// La prise directe de `combo` ; `error` dit pourquoi la dernière prise
    /// a échoué (`combo` reste alors celle d'avant, ou n'est pas tenue).
    Grab {
        combo: Hotkey,
        error: Option<ShortcutError>,
    },
    /// Ni portail ni prise : la commande.
    Command,
}

/// Pourquoi la dernière prise a échoué : son genre, traduit à chaque
/// rendu (`message`), dans la langue de l'interface du moment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShortcutError {
    /// Une autre app tient déjà la combinaison.
    Taken,
    /// La combinaison d'une autre ligne de Dysflow : refusée avant toute
    /// prise.
    Duplicate(Action),
    /// Toute autre panne ; son détail est allé sur la sortie d'erreur.
    Failed,
    /// La nouvelle combinaison refusée, l'ancienne n'a pas pu être reprise :
    /// rien n'est tenu ; la prochaine reprise la réessaie.
    Lost,
}

impl ShortcutError {
    /// Le texte de la ligne, qui dit quoi faire.
    pub fn message(self) -> String {
        match self {
            ShortcutError::Taken => taken_text().into(),
            ShortcutError::Duplicate(other) => dysflow::tr!(
                en = "Already used by “{}” in Dysflow",
                fr = "Déjà pris par « {} » dans Dysflow",
                other.title()
            ),
            ShortcutError::Failed => dysflow::tr!(
                "The shortcut couldn't be set: choose another one",
                "Le raccourci n'a pas pu être pris : choisissez-en un autre"
            )
            .into(),
            ShortcutError::Lost => dysflow::tr!(
                "The previous shortcut could not be taken back: choose another one",
                "L'ancien raccourci n'a pas pu être repris : choisissez-en un autre"
            )
            .into(),
        }
    }
}

/// Une demande au portail qui attend sa réponse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pending {
    Choose,
    Rebind,
}

/// Une opération sur les prises ; chacune attend la précédente.
#[derive(Clone, Copy)]
enum Op {
    /// Le lancement : les combinaisons des réglages.
    Take,
    /// Le réglage de l'action enregistre `Hotkey`.
    Set(Action, Hotkey),
    /// L'enregistreur s'ouvre : les trois prises sont lâchées.
    Suspend,
    /// L'enregistreur se ferme sans rien enregistrer : elles reviennent.
    Resume,
}

/// Le raccourci d'une action.
struct Slot {
    /// La combinaison des réglages (ou celle par défaut).
    combo: Hotkey,
    state: ShortcutState,
    /// La prise de `combo`.
    held: Option<Box<dyn Grab>>,
    /// `combo` a été tenue puis lâchée sans revenir : une reprise refusée
    /// dit `Lost` ; jamais tenue (prise au lancement), elle dit `Taken`.
    wanted_back: bool,
}

impl Slot {
    fn new(action: Action) -> Self {
        Self {
            combo: action.default_combo(),
            state: ShortcutState::Starting,
            held: None,
            wanted_back: false,
        }
    }
}

/// Le service des raccourcis (une entité GPUI), à côté de
/// `DictationRequests`. Un appui émet son `Action`.
pub struct ShortcutService {
    requests: Entity<DictationRequests>,
    session: Arc<Session>,
    /// La prise directe : Windows, X11 joignable ; `None` sous Wayland.
    grabber: Option<Arc<dyn Grabber>>,
    portal: Arc<dyn ShortcutPortal>,
    /// Le raccourci de chaque action, dans l'ordre de `Action::ALL`.
    slots: [Slot; 3],
    /// Le bureau est Hyprland : la syntaxe de sa config (`portal.hyprland`).
    hyprland: Option<HyprSyntax>,
    /// La fenêtre du portail a déjà été proposée une fois pour les
    /// raccourcis de la session (la première proposition, jamais refaite
    /// d'elle-même) : `dictation_shortcut_offered`, gardé tel quel d'une
    /// version qui ne portait que la dictée.
    offered: bool,
    /// Le portail a déjà accepté au moins un raccourci de la session : chaque
    /// session relie les trois sans fenêtre de Dysflow
    /// (`PortalCommand::Rebind`) ; `dictation_shortcut_bound`.
    bound: bool,
    /// L'enregistreur est ouvert : les prises sont lâchées.
    suspended: bool,
    /// La prise d'Échap, pendant une dictée seulement.
    escape: Option<Box<dyn Grab>>,
    /// Une prise d'Échap en cours.
    escape_pending: bool,
    /// Le canal des appuis de toutes les prises.
    pressed: async_channel::Sender<Hotkey>,
    /// Les demandes au portail ; `None` hors du portail ou une fois parti.
    commands: Option<async_channel::Sender<PortalCommand>>,
    /// La demande au portail en attente de sa réponse (Ruling 9 : une à
    /// la fois).
    pending: Option<Pending>,
    /// Un clic sur « Choisir le raccourci… » pendant un `Rebind` : la
    /// fenêtre suit sa réponse.
    choose_next: bool,
    /// La dernière opération sur la prise.
    work: Option<Task<()>>,
    _tasks: Vec<Task<()>>,
    _observed: Subscription,
}

impl EventEmitter<Action> for ShortcutService {}

impl ShortcutService {
    /// Le service, qui se lance aussitôt : les réglages et `available` du
    /// portail sont lus en arrière-plan, puis le moyen choisi. `grabber`
    /// vaut `None` sous Wayland ; sous X11 avec le portail, il sert à Échap.
    pub fn new(
        requests: Entity<DictationRequests>,
        session: Arc<Session>,
        grabber: Option<Arc<dyn Grabber>>,
        portal: Arc<dyn ShortcutPortal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (pressed, presses) = async_channel::unbounded::<Hotkey>();
        let listen = cx.spawn(async move |this, cx| {
            while let Ok(combo) = presses.recv().await {
                if this.update(cx, |this, cx| this.pressed(combo, cx)).is_err() {
                    break;
                }
            }
        });
        let start = {
            let session = Arc::clone(&session);
            let available = portal.available();
            let hyprland = portal.hyprland();
            cx.spawn(async move |this, cx| {
                let settings = cx.background_spawn(async move { session.settings() });
                let available = cx.background_spawn(available);
                let hyprland = cx.background_spawn(hyprland);
                let (settings, available) = (settings.await, available.await);
                let hyprland = hyprland.await;
                let _ = this.update(cx, |this, cx| {
                    this.hyprland = hyprland;
                    this.started(settings, available, cx)
                });
            })
        };
        let observed = cx.observe(&requests, |this, _, cx| this.sync_escape(cx));
        Self {
            requests,
            session,
            grabber,
            portal,
            slots: Action::ALL.map(Slot::new),
            hyprland: None,
            offered: false,
            bound: false,
            suspended: false,
            escape: None,
            escape_pending: false,
            pressed,
            commands: None,
            pending: None,
            choose_next: false,
            work: None,
            _tasks: vec![listen, start],
            _observed: observed,
        }
    }

    pub fn state(&self, action: Action) -> &ShortcutState {
        &self.slot(action).state
    }

    fn slot(&self, action: Action) -> &Slot {
        &self.slots[action as usize]
    }

    fn slot_mut(&mut self, action: Action) -> &mut Slot {
        &mut self.slots[action as usize]
    }

    /// L'autre action dont la combinaison est `combo` ; avec `held_only`,
    /// seulement si elle la tient.
    fn duplicate(&self, action: Action, combo: Hotkey, held_only: bool) -> Option<Action> {
        Action::ALL.into_iter().find(|&other| {
            let slot = self.slot(other);
            other != action && slot.combo == combo && (!held_only || slot.held.is_some())
        })
    }

    /// Sous Hyprland, avec le portail : la ligne à ajouter à sa config pour
    /// la combinaison des réglages de `action`. `None` ailleurs.
    pub fn hyprland_line(&self, action: Action) -> Option<String> {
        let syntax = self.hyprland?;
        let slot = self.slot(action);
        matches!(slot.state, ShortcutState::Portal { .. })
            .then(|| hyprland_line(action, &slot.combo, syntax == HyprSyntax::Lua))
    }

    /// Le bouton de la ligne, avec le portail : la fenêtre du bureau, une à
    /// la fois, pour les trois raccourcis de la session.
    pub fn choose(&mut self, _cx: &mut Context<Self>) {
        if matches!(self.state(Action::Dictate), ShortcutState::Portal { .. }) {
            self.send_choose();
        }
    }

    /// La prise directe de `combo` pour `action` : refusée d'emblée si une
    /// autre ligne l'a ; sinon la nouvelle d'abord, l'ancienne lâchée
    /// seulement si elle a réussi, puis le réglage de l'action enregistré.
    /// Refusée, l'ancienne reste et `error` le dit. Pendant l'enregistreur,
    /// les autres prises reviennent ensuite.
    pub fn set_combo(&mut self, action: Action, combo: Hotkey, cx: &mut Context<Self>) {
        self.schedule(Op::Set(action, combo), cx);
    }

    /// L'enregistreur des réglages s'ouvre : les trois prises sont lâchées,
    /// l'appui va au champ et non au système.
    pub fn suspend(&mut self, cx: &mut Context<Self>) {
        self.schedule(Op::Suspend, cx);
    }

    /// L'enregistreur se ferme sans rien enregistrer : les prises reviennent.
    pub fn resume(&mut self, cx: &mut Context<Self>) {
        self.schedule(Op::Resume, cx);
    }

    /// Un appui de la prise directe : Échap annule la dictée ; une
    /// combinaison tenue émet l'action de la ligne qui la tient (une config
    /// écrite à la main peut la donner à deux lignes).
    fn pressed(&mut self, combo: Hotkey, cx: &mut Context<Self>) {
        if combo == Hotkey::escape() {
            self.request(DictationRequest::Cancel, cx);
            return;
        }
        if let Some(action) = Action::ALL.into_iter().find(|&a| {
            let slot = self.slot(a);
            slot.combo == combo && slot.held.is_some()
        }) {
            self.activated(action, cx);
        }
    }

    /// L'action émise ; la dictée bascule aussi d'elle-même.
    fn activated(&mut self, action: Action, cx: &mut Context<Self>) {
        if action == Action::Dictate {
            self.request(DictationRequest::Toggle, cx);
        }
        cx.emit(action);
    }

    fn request(&mut self, request: DictationRequest, cx: &mut Context<Self>) {
        self.requests.update(cx, |r, cx| {
            r.request(request, cx);
        });
    }

    fn started(&mut self, settings: Option<SettingsView>, available: bool, cx: &mut Context<Self>) {
        let (offered, bound) = match &settings {
            Some(s) => (s.dictation_shortcut_offered, s.dictation_shortcut_bound),
            // Le lecteur n'a pas répondu : aucune fenêtre du bureau sans
            // savoir si elle a déjà été proposée ; le lien suivra alors ce
            // que le bureau liste.
            None => (true, false),
        };
        for action in Action::ALL {
            // Un réglage illisible prend la combinaison par défaut.
            self.slot_mut(action).combo = settings
                .as_ref()
                .and_then(|s| Hotkey::parse(action.setting(s)).ok())
                .unwrap_or_else(|| action.default_combo());
        }
        self.offered = offered;
        self.bound = bound;
        let means = match choose_means(cfg!(windows), available, self.grabber.is_some()) {
            Means::Grab if self.grabber.is_none() => Means::Command,
            means => means,
        };
        match means {
            Means::Grab => self.schedule(Op::Take, cx),
            Means::Portal => {
                self.set_states(ShortcutState::Portal { trigger: None });
                self.start_portal(cx);
            }
            Means::Command => self.set_states(ShortcutState::Command),
        }
        self.sync_escape(cx);
        cx.notify();
    }

    fn set_states(&mut self, state: ShortcutState) {
        for slot in &mut self.slots {
            slot.state = state.clone();
        }
    }

    fn start_portal(&mut self, cx: &mut Context<Self>) {
        let (events, received) = async_channel::unbounded();
        let (commands, asked) = async_channel::unbounded();
        self.commands = Some(commands);
        let run = cx.background_spawn(self.portal.run(events, asked));
        let listen = cx.spawn(async move |this, cx| {
            while let Ok(event) = received.recv().await {
                if this
                    .update(cx, |this, cx| this.portal_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self._tasks.extend([run, listen]);
    }

    fn portal_event(&mut self, event: PortalEvent, cx: &mut Context<Self>) {
        match event {
            PortalEvent::Ready { triggers } => {
                if any_bound(&triggers) || self.bound {
                    // Déjà accepté une fois (listé par le bureau, ou dit
                    // par la config quand le bureau ne liste que la
                    // session) : les trois reliés sans fenêtre de Dysflow,
                    // sinon KDE ≥ 6.7.4 les garde inactifs dans cette
                    // session. Un raccourci que le bureau ne connaît pas
                    // encore (« lire » et « lecteur » après une version qui
                    // ne portait que la dictée) peut y ouvrir la sienne :
                    // c'est le bureau qui l'exige.
                    self.send(PortalCommand::Rebind {
                        preferred: self.preferred(),
                    });
                } else if !self.offered {
                    // Rien de lié, et jamais proposé : la fenêtre du
                    // bureau, une fois dans la vie de la config.
                    self.offered = true;
                    self.send_choose();
                    self.save(
                        SettingsPatch {
                            dictation_shortcut_offered: Some(true),
                            ..Default::default()
                        },
                        cx,
                    );
                }
                self.note_bound(&triggers, cx);
                self.set_triggers(triggers);
            }
            PortalEvent::Bound { triggers } => {
                let answered = self.pending.take();
                if answered == Some(Pending::Rebind) && !any_bound(&triggers) {
                    // Le bureau avait oublié les raccourcis, et sa fenêtre
                    // est refusée : plus de lien à chaque lancement, sinon
                    // elle reviendrait toujours. `offered` reste : rien ne
                    // se rouvre de soi-même, le bouton de la ligne reste.
                    self.forget_bound(cx);
                } else {
                    self.note_bound(&triggers, cx);
                }
                self.set_triggers(triggers);
                if std::mem::take(&mut self.choose_next) {
                    self.send_choose();
                }
            }
            PortalEvent::Activated(action) => self.activated(action, cx),
            PortalEvent::Failed(reason) => {
                eprintln!(
                    "{}",
                    dysflow::tr!(
                        en = "dysflow: the desktop shortcut stopped ({})",
                        fr = "dysflow : le raccourci du bureau s'est arrêté ({})",
                        reason
                    )
                );
                self.commands = None;
                self.pending = None;
                self.choose_next = false;
                if self.grabber.is_some() {
                    // Une session X11 : la prise directe prend le relais.
                    for slot in &mut self.slots {
                        slot.state = ShortcutState::Grab {
                            combo: slot.combo,
                            error: None,
                        };
                    }
                    self.schedule(Op::Take, cx);
                } else {
                    self.set_states(ShortcutState::Command);
                }
            }
        }
        cx.notify();
    }

    fn send_choose(&mut self) {
        self.send(PortalCommand::Choose {
            preferred: self.preferred(),
        });
    }

    /// Les combinaisons des réglages, proposées au bureau.
    fn preferred(&self) -> Preferred {
        Action::ALL
            .into_iter()
            .map(|action| (action, self.slot(action).combo))
            .collect()
    }

    /// Ce que le bureau dit de chaque raccourci, sur sa ligne.
    fn set_triggers(&mut self, triggers: Triggers) {
        for (action, trigger) in triggers {
            self.slot_mut(action).state = ShortcutState::Portal { trigger };
        }
    }

    /// Une demande au portail, une à la fois (Ruling 9) : un lien
    /// silencieux peut, lui aussi, ouvrir une fenêtre (KDE < 6.4, ou un
    /// raccourci oublié par le bureau). Un `Choose` pendant un `Rebind`
    /// suit sa réponse ; pendant une fenêtre ouverte, il ne fait rien.
    fn send(&mut self, command: PortalCommand) {
        let kind = match command {
            PortalCommand::Choose { .. } => Pending::Choose,
            PortalCommand::Rebind { .. } => Pending::Rebind,
        };
        if let Some(pending) = self.pending {
            if pending == Pending::Rebind && kind == Pending::Choose {
                self.choose_next = true;
            }
            return;
        }
        if let Some(commands) = &self.commands {
            if commands.try_send(command).is_ok() {
                self.pending = Some(kind);
            }
        }
    }

    /// Plus aucun raccourci n'est accepté : `dictation_shortcut_bound`
    /// repasse à faux.
    fn forget_bound(&mut self, cx: &mut Context<Self>) {
        if !self.bound {
            return;
        }
        self.bound = false;
        self.save(
            SettingsPatch {
                dictation_shortcut_bound: Some(false),
                ..Default::default()
            },
            cx,
        );
    }

    /// Un raccourci lié par le bureau, vu pour la première fois :
    /// `dictation_shortcut_bound` enregistré, pour relier les trois à
    /// chaque lancement.
    fn note_bound(&mut self, triggers: &Triggers, cx: &mut Context<Self>) {
        if !any_bound(triggers) || self.bound {
            return;
        }
        self.bound = true;
        self.save(
            SettingsPatch {
                dictation_shortcut_bound: Some(true),
                ..Default::default()
            },
            cx,
        );
    }

    /// Enregistre `patch` sans attendre ; un refus d'écrire va sur la
    /// sortie d'erreur.
    fn save(&self, patch: SettingsPatch, cx: &mut Context<Self>) {
        let reply = self.session.post(move |reader| {
            reader
                .update_settings(&patch, Instant::now())
                .map(|_| ())
                .map_err(|e| format!("{e:#}"))
        });
        cx.background_spawn(async move {
            if let Some(Err(e)) = reply.wait_unbounded() {
                eprintln!(
                    "{}",
                    dysflow::tr!(
                        en = "dysflow: the dictation shortcut wasn't saved ({})",
                        fr = "dysflow : le raccourci de la dictée n'a pas été enregistré ({})",
                        e
                    )
                );
            }
        })
        .detach();
    }

    /// Échap pris pendant une dictée, lâché sinon. Une prise refusée ne dit
    /// rien : la croix de la pilule et `--dicter-annuler` restent.
    fn sync_escape(&mut self, cx: &mut Context<Self>) {
        let Some(grabber) = self.grabber.clone() else {
            return;
        };
        if !self.requests.read(cx).active() {
            self.escape = None;
            return;
        }
        if self.escape.is_some() || self.escape_pending {
            return;
        }
        self.escape_pending = true;
        let pressed = self.pressed.clone();
        cx.spawn(async move |this, cx| {
            // Échap vient souvent d'être lâché (une dictée juste finie).
            let grabbed = grab(grabber, Hotkey::escape(), pressed, true, cx).await;
            let _ = this.update(cx, |this, cx| {
                this.escape_pending = false;
                // La dictée a pu finir entre-temps : la prise part alors.
                if let Ok(grab) = grabbed {
                    if this.requests.read(cx).active() {
                        this.escape = Some(grab);
                    }
                }
            });
        })
        .detach();
    }

    fn schedule(&mut self, op: Op, cx: &mut Context<Self>) {
        let previous = self.work.take();
        self.work = Some(cx.spawn(async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            perform(this, op, cx).await;
        }));
    }
}

/// Le bureau a-t-il lié au moins un des raccourcis ?
fn any_bound(triggers: &Triggers) -> bool {
    triggers.iter().any(|(_, trigger)| trigger.is_some())
}

/// Le genre d'une prise refusée, pour la ligne. Le détail d'une panne va
/// sur la sortie d'erreur.
fn error_kind(error: &GrabError) -> ShortcutError {
    match error {
        GrabError::Taken => ShortcutError::Taken,
        GrabError::Failed(_) => {
            eprintln!("dysflow: {}", error.message());
            ShortcutError::Failed
        }
    }
}

/// Une prise, faite en arrière-plan (elle attend le fil du système). Avec
/// `retry`, un `Taken` est repris `RETRIES` fois à `RETRY_DELAY` d'écart
/// (Ruling 6), puis rendu.
async fn grab(
    grabber: Arc<dyn Grabber>,
    combo: Hotkey,
    pressed: async_channel::Sender<Hotkey>,
    retry: bool,
    cx: &mut AsyncApp,
) -> Result<Box<dyn Grab>, GrabError> {
    let mut retries = if retry { RETRIES } else { 0 };
    loop {
        let (grabber, pressed) = (Arc::clone(&grabber), pressed.clone());
        let result = cx
            .background_spawn(async move { grabber.grab(combo, pressed) })
            .await;
        match result {
            Err(GrabError::Taken) if retries > 0 => {
                retries -= 1;
                cx.background_executor().timer(RETRY_DELAY).await;
            }
            result => {
                match &result {
                    Ok(_) => eprintln!("dysflow: raccourci : {combo} pris"),
                    Err(error) => eprintln!("dysflow: raccourci : {combo} refusé ({error:?})"),
                }
                return result;
            }
        }
    }
}

/// Ce qu'une opération demande pour une action : la prise de `combo`
/// (reprise si tout juste lâchée), ou son refus d'emblée (`refused`), et si
/// l'enregistreur était ouvert.
struct Wanted {
    grabber: Arc<dyn Grabber>,
    pressed: async_channel::Sender<Hotkey>,
    combo: Hotkey,
    retry: bool,
    suspended: bool,
    refused: Option<ShortcutError>,
}

/// Une opération sur les prises : chaque action à son tour, dans l'ordre de
/// `Action::ALL`.
async fn perform(this: WeakEntity<ShortcutService>, op: Op, cx: &mut AsyncApp) {
    match op {
        Op::Take | Op::Suspend => {
            for action in Action::ALL {
                perform_one(&this, action, op, cx).await;
            }
        }
        Op::Resume => resume(&this, None, cx).await,
        Op::Set(action, _) => {
            let recording = this.update(cx, |s, _| s.suspended).unwrap_or(false);
            perform_one(&this, action, op, cx).await;
            // Une combinaison enregistrée ferme l'enregistreur : les autres
            // prises reviennent.
            if recording {
                resume(&this, Some(action), cx).await;
            }
        }
    }
}

/// Les prises lâchées reviennent, sauf celle de `except` ; l'enregistreur
/// est fermé.
async fn resume(this: &WeakEntity<ShortcutService>, except: Option<Action>, cx: &mut AsyncApp) {
    for action in Action::ALL {
        if Some(action) != except {
            perform_one(this, action, Op::Resume, cx).await;
        }
    }
    let _ = this.update(cx, |s, _| s.suspended = false);
}

async fn perform_one(
    this: &WeakEntity<ShortcutService>,
    action: Action,
    op: Op,
    cx: &mut AsyncApp,
) {
    // Ce qu'il faut prendre, d'après l'état au moment de l'opération (les
    // précédentes sont finies).
    let wanted = this.update(cx, |s, cx| {
        let grabber = s.grabber.clone()?;
        let pressed = s.pressed.clone();
        let suspended = s.suspended;
        // Une autre ligne tient déjà la combinaison (une config écrite à la
        // main) : refusée sans prise.
        let held_elsewhere = |combo| s.duplicate(action, combo, true);
        let slot = s.slot(action);
        let wanted = move |combo, retry, refused: Option<Action>| {
            Some(Wanted {
                grabber,
                pressed,
                combo,
                retry,
                suspended,
                refused: refused.map(ShortcutError::Duplicate),
            })
        };
        match op {
            Op::Take => wanted(slot.combo, false, held_elsewhere(slot.combo)),
            _ if !matches!(slot.state, ShortcutState::Grab { .. }) => None,
            Op::Suspend => {
                let slot = s.slot_mut(action);
                if slot.held.take().is_some() {
                    slot.wanted_back = true;
                }
                s.suspended = true;
                None
            }
            // Rien à reprendre : la combinaison est tenue (sinon lâchée par
            // l'enregistreur, ou perdue : réessayée).
            Op::Resume if slot.held.is_some() => None,
            Op::Resume => wanted(slot.combo, true, held_elsewhere(slot.combo)),
            Op::Set(_, combo) => match s.duplicate(action, combo, false) {
                // La combinaison d'une autre ligne : refusée avant toute
                // prise.
                Some(other) => wanted(combo, false, Some(other)),
                // La même, déjà tenue : rien à reprendre.
                None if combo == slot.combo && slot.held.is_some() => {
                    s.slot_mut(action).state = ShortcutState::Grab { combo, error: None };
                    cx.notify();
                    None
                }
                // La même, lâchée par l'enregistreur : reprise.
                None => wanted(combo, combo == slot.combo, None),
            },
        }
    });
    let Ok(Some(wanted)) = wanted else {
        return;
    };
    let Wanted {
        grabber,
        pressed,
        combo,
        retry,
        suspended,
        refused,
    } = wanted;
    let result = match refused {
        Some(refused) => Err(refused),
        None => grab(Arc::clone(&grabber), combo, pressed.clone(), retry, cx)
            .await
            .map_err(|e| error_kind(&e)),
    };
    let setting = matches!(op, Op::Set(..));
    let back = this.update(cx, |s, cx| {
        let slot = s.slot_mut(action);
        let old = slot.combo;
        let back = match result {
            Ok(grab) => {
                // L'ancienne part ici, après la nouvelle.
                slot.held = Some(grab);
                slot.wanted_back = false;
                slot.combo = combo;
                slot.state = ShortcutState::Grab { combo, error: None };
                if setting {
                    s.save(action.patch(&combo), cx);
                }
                false
            }
            Err(kind) => {
                slot.state = ShortcutState::Grab {
                    combo: old,
                    // Une reprise refusée d'une combinaison tenue avant :
                    // la ligne ne la montre plus comme tenue.
                    error: Some(if matches!(op, Op::Resume) && slot.wanted_back {
                        ShortcutError::Lost
                    } else {
                        kind
                    }),
                };
                // Refusée pendant l'enregistreur : l'ancienne revient.
                setting && suspended && combo != old && slot.held.is_none()
            }
        };
        cx.notify();
        back.then_some(old)
    });
    let Ok(Some(old)) = back else {
        return;
    };
    let result = grab(grabber, old, pressed, true, cx).await;
    let _ = this.update(cx, |s, cx| {
        let slot = s.slot_mut(action);
        match result {
            Ok(grab) => {
                slot.held = Some(grab);
                slot.wanted_back = false;
            }
            // Rien n'est tenu : la ligne le dit (`Lost` si l'ancienne était
            // tenue avant l'enregistreur), et la prochaine reprise
            // (`resume`) la réessaie.
            Err(error) => {
                let kind = error_kind(&error);
                slot.state = ShortcutState::Grab {
                    combo: old,
                    error: Some(if slot.wanted_back {
                        ShortcutError::Lost
                    } else {
                        kind
                    }),
                };
            }
        }
        cx.notify();
    });
}

/// La prise directe de ce système : Windows ; X11 joignable dans une
/// session X11 ; `None` sous Wayland.
#[cfg(windows)]
pub fn system_grabber() -> Option<Arc<dyn Grabber>> {
    Some(Arc::new(super::windows::SystemGrabber))
}

/// La prise directe de ce système : Windows ; X11 joignable dans une
/// session X11 ; `None` sous Wayland.
#[cfg(target_os = "linux")]
pub fn system_grabber() -> Option<Arc<dyn Grabber>> {
    if !x11_session() {
        return None;
    }
    super::x11::SystemGrabber::connect().map(|g| Arc::new(g) as Arc<dyn Grabber>)
}

/// Le portail des raccourcis de ce système : `Ashpd` sous Linux, aucun
/// sous Windows.
#[cfg(target_os = "linux")]
pub fn system_portal() -> Arc<dyn ShortcutPortal> {
    Arc::new(super::portal::Ashpd)
}

/// Le portail des raccourcis de ce système : `Ashpd` sous Linux, aucun
/// sous Windows.
#[cfg(windows)]
pub fn system_portal() -> Arc<dyn ShortcutPortal> {
    Arc::new(super::portal::NoPortal)
}
