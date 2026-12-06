//! Le raccourci par le portail `GlobalShortcuts` du bureau (KDE, GNOME ≥ 48,
//! Hyprland) : sous Wayland, c'est le bureau qui garde la combinaison. Le
//! service demande `available`, puis lance `run` sur l'exécuteur
//! d'arrière-plan ; `run` parle par deux canaux et rend la main quand le
//! portail s'en va (après un seul `Failed`) ou quand le service est parti.
//! `FakePortal` est la doublure publique des essais (tous systèmes) ;
//! `Ashpd`, le vrai portail, ne compile que sous Linux.
//!
//! Un raccourci n'est actif que s'il a été lié (`BindShortcuts`) dans la
//! session en cours : xdg-desktop-portal-kde ≥ 6.7.4 l'exige (bogues KDE
//! 523063, 498575), alors que `ListShortcuts` rend encore les raccourcis
//! gardés d'un lancement à l'autre ; Hyprland ne liste que ceux de la
//! session. D'où `Rebind`, à chaque session dès qu'un raccourci a été
//! accepté une fois. Les trois raccourcis (`Action`) vivent dans la même
//! session : chaque `BindShortcuts` porte leurs trois identifiants. L'API ne dit pas si un `BindShortcuts` ouvrira une
//! fenêtre : KDE ≥ 6.4 et GNOME 48 n'en ouvrent pas pour un raccourci déjà
//! connu, KDE plus ancien peut rouvrir la sienne à chaque lancement.
//!
//! Hyprland (xdg-desktop-portal-hyprland) n'ouvre aucune fenêtre et ignore
//! le déclencheur proposé : le raccourci y est déclaré comme ailleurs, mais
//! une touche ne le déclenche que par une liaison `global` de sa config
//! (`hyprland`), que la ligne de chaque action montre.

use std::sync::{Arc, Mutex, MutexGuard};

use super::hyprland::HyprSyntax;
use super::{Action, Hotkey};

/// L'identifiant de l'app, enregistré auprès du portail hors Flatpak.
pub const APP_ID: &str = "org.koumalabs.Dysflow";

/// Une future en boîte, envoyable entre fils : celle de `futures_lite`
/// (`Pin<Box<dyn Future<Output = T> + Send + 'static>>`, la même que
/// `futures::future::BoxFuture<'static, T>`), déjà dans les dépendances.
pub type BoxFuture<T> = futures_lite::future::Boxed<T>;

/// Les déclencheurs des trois raccourcis, dans l'ordre d'`Action::ALL` :
/// le `trigger_description` du bureau (« Ctrl+Alt+D »), `None` si rien
/// n'est lié.
pub type Triggers = Vec<(Action, Option<String>)>;

/// Les combinaisons proposées au bureau, une par action.
pub type Preferred = Vec<(Action, Hotkey)>;

/// Ce que le portail dit au service.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PortalEvent {
    /// La session est prête, avec ce que le bureau liste.
    Ready { triggers: Triggers },
    /// Les raccourcis ont changé (fenêtre du bureau, réglages du bureau) ;
    /// une fenêtre refusée rend les anciens.
    Bound { triggers: Triggers },
    /// Un appui sur le raccourci de l'action.
    Activated(Action),
    /// Le portail ne sert plus ; `run` rend la main juste après.
    Failed(String),
}

/// Ce que le service demande au portail.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PortalCommand {
    /// Ouvrir la fenêtre du bureau qui lie (ou change) les trois
    /// raccourcis, avec `preferred` comme proposition.
    Choose { preferred: Preferred },
    /// Relier, au début d'une session, les raccourcis déjà acceptés une
    /// fois (`BindShortcuts` avec les trois identifiants et `preferred`) :
    /// sans fenêtre sur les bureaux récents pour ceux qu'il connaît, il les
    /// rend actifs dans cette session.
    Rebind { preferred: Preferred },
}

/// Le portail des raccourcis du bureau.
pub trait ShortcutPortal: Send + Sync {
    /// Le bureau offre-t-il le portail ? Faux sans l'interface (GNOME < 48,
    /// Sway…) ou sans bus.
    fn available(&self) -> BoxFuture<bool>;

    /// Le bureau est-il Hyprland, et dans quelle syntaxe est sa config ?
    /// Son portail n'ouvre aucune fenêtre et ignore le déclencheur proposé :
    /// une touche n'y déclenche le raccourci que par une liaison `global`
    /// de sa config. `None` ailleurs.
    fn hyprland(&self) -> BoxFuture<Option<HyprSyntax>> {
        Box::pin(async { None })
    }

    /// La session : `Ready` d'abord, puis les appuis et les changements sur
    /// `events`, les demandes du service sur `commands`. Rend la main quand
    /// le portail s'en va (après un seul `Failed`, sans reprise), ou quand
    /// le récepteur d'`events` est parti. `events` vient
    /// d'`async_channel::unbounded`.
    fn run(
        &self,
        events: async_channel::Sender<PortalEvent>,
        commands: async_channel::Receiver<PortalCommand>,
    ) -> BoxFuture<()>;
}

/// Le déclencheur du raccourci `id` parmi les raccourcis
/// `(id, trigger_description)` du bureau ; un texte vide veut dire rien
/// de lié.
pub fn trigger_of<'a>(
    id: &str,
    shortcuts: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    shortcuts
        .into_iter()
        .find(|(listed, _)| *listed == id)
        .map(|(_, trigger)| trigger)
        .filter(|trigger| !trigger.is_empty())
        .map(str::to_owned)
}

/// Les déclencheurs des trois actions parmi les raccourcis du bureau.
pub fn triggers_of(shortcuts: &[(&str, &str)]) -> Triggers {
    Action::ALL
        .into_iter()
        .map(|action| {
            let trigger = trigger_of(action.portal_id(), shortcuts.iter().copied());
            (action, trigger)
        })
        .collect()
}

/// L'action d'un identifiant du portail ; `None` pour un autre.
pub fn action_of(id: &str) -> Option<Action> {
    Action::ALL.into_iter().find(|a| a.portal_id() == id)
}

/// Le texte du `Failed` quand le portail quitte le bus.
pub fn gone_message() -> String {
    dysflow::tr!(
        "The desktop no longer keeps the shortcut",
        "Le bureau ne garde plus le raccourci"
    )
    .to_string()
}

#[derive(Default)]
struct FakeState {
    absent: bool,
    /// Le déclencheur gardé de chaque action, dans l'ordre d'`Action::ALL`.
    triggers: [Option<String>; 3],
    /// Ce que rendra la fenêtre : `None` = pas dit (le bureau prend les
    /// combinaisons proposées), `Some(None)` = refusée, `Some(Some(t))` =
    /// acceptée, la dictée sur `t`, les deux autres sur leur proposition.
    gives: Option<Option<String>>,
    chosen: usize,
    /// Les identifiants de chaque `BindShortcuts` reçu : fenêtres et liens
    /// silencieux.
    binds: Vec<Vec<&'static str>>,
    /// Les raccourcis liés dans la session en cours : seuls leurs appuis
    /// arrivent (KDE ≥ 6.7.4).
    bound_here: [bool; 3],
    /// `ListShortcuts` ne rend que les raccourcis de la session (Hyprland) :
    /// `Ready` dit alors toujours `None`.
    lists_session_only: bool,
    /// Le bureau est Hyprland, avec cette syntaxe de config.
    hyprland: Option<HyprSyntax>,
    /// Les réponses attendent `release` : le récepteur d'une barrière que
    /// `hold` pose (fermée par `release`).
    gate: Option<(async_channel::Sender<()>, async_channel::Receiver<()>)>,
    /// Le canal de la session en cours, et de quoi l'arrêter.
    live: Option<(
        async_channel::Sender<PortalEvent>,
        async_channel::Sender<()>,
    )>,
}

/// La doublure des essais : aucun bus, aucun bureau. Ses clones partagent
/// le même état (l'un pour le service, l'autre pour l'essai).
#[derive(Clone, Default)]
pub struct FakePortal {
    state: Arc<Mutex<FakeState>>,
}

fn lock(state: &Mutex<FakeState>) -> MutexGuard<'_, FakeState> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl FakePortal {
    /// Un bureau sans le portail : `available` rend faux.
    pub fn absent() -> Self {
        let portal = Self::default();
        lock(&portal.state).absent = true;
        portal
    }

    /// Un bureau avec le portail, où le raccourci de la dictée est déjà
    /// lié sur `trigger` (ou rien) ; les deux autres ne le sont pas (une
    /// config d'une version qui ne portait que la dictée).
    pub fn with_trigger(trigger: Option<&str>) -> Self {
        let portal = Self::default();
        lock(&portal.state).triggers[Action::Dictate as usize] = trigger.map(str::to_owned);
        portal
    }

    /// Un bureau qui ne liste que les raccourcis liés dans la session
    /// (Hyprland) : chaque `Ready` dit `None`, même après un lien gardé.
    pub fn lists_session_only(self) -> Self {
        lock(&self.state).lists_session_only = true;
        self
    }

    /// Un bureau Hyprland, dont la config suit `syntax`.
    pub fn on_hyprland(self, syntax: HyprSyntax) -> Self {
        lock(&self.state).hyprland = Some(syntax);
        self
    }

    /// Le bureau oublie les raccourcis (retirés dans ses réglages,
    /// permissions du portail remises à zéro) : le prochain bind rouvre sa
    /// fenêtre.
    pub fn forget(&self) {
        lock(&self.state).triggers = Default::default();
    }

    /// Les commandes suivantes attendent `release` avant d'être traitées :
    /// une fenêtre du bureau qui reste ouverte.
    pub fn hold(&self) {
        lock(&self.state).gate = Some(async_channel::bounded(1));
    }

    /// Les commandes retenues par `hold` sont traitées.
    pub fn release(&self) {
        lock(&self.state).gate = None;
    }

    /// Ce que rendront les prochaines fenêtres du bureau : `None` = refusée
    /// (les anciens raccourcis restent), `Some(t)` = acceptée, la dictée
    /// sur `t`. Sans cet appel, le bureau prend les combinaisons proposées.
    pub fn choose_gives(&self, trigger: Option<&str>) {
        lock(&self.state).gives = Some(trigger.map(str::to_owned));
    }

    /// Un appui sur le raccourci de la dictée.
    pub fn press(&self) {
        self.activate(Action::Dictate);
    }

    /// Un appui sur le raccourci de `action` : il part vers la session en
    /// cours si le raccourci y a été lié, sinon nulle part. Un récepteur
    /// parti est ignoré ; un canal plein (borné, contre le contrat de `run`)
    /// fait paniquer l'essai.
    pub fn activate(&self, action: Action) {
        let state = lock(&self.state);
        if !state.bound_here[action as usize] {
            return;
        }
        if let Some((events, _)) = &state.live {
            if let Err(async_channel::TrySendError::Full(_)) =
                events.try_send(PortalEvent::Activated(action))
            {
                drop(state);
                panic!("la doublure a perdu un appui : canal plein");
            }
        }
    }

    /// Le portail quitte le bus : `Failed(reason)`, puis la session en
    /// cours rend la main.
    pub fn fail(&self, reason: &str) {
        let state = lock(&self.state);
        if let Some((events, stop)) = &state.live {
            let _ = events.try_send(PortalEvent::Failed(reason.to_owned()));
            let _ = stop.try_send(());
        }
    }

    /// Les fenêtres du bureau ouvertes (une par `Choose`).
    pub fn chosen(&self) -> usize {
        lock(&self.state).chosen
    }

    /// Les `BindShortcuts` reçus, fenêtres (`Choose`) et liens silencieux
    /// (`Rebind`) ensemble : le vrai portail ne permet pas de les
    /// distinguer.
    pub fn binds(&self) -> usize {
        lock(&self.state).binds.len()
    }

    /// Les identifiants de chaque `BindShortcuts` reçu, dans l'ordre.
    pub fn bound_ids(&self) -> Vec<Vec<&'static str>> {
        lock(&self.state).binds.clone()
    }
}

impl ShortcutPortal for FakePortal {
    fn available(&self) -> BoxFuture<bool> {
        let available = !lock(&self.state).absent;
        Box::pin(async move { available })
    }

    fn hyprland(&self) -> BoxFuture<Option<HyprSyntax>> {
        let hyprland = lock(&self.state).hyprland;
        Box::pin(async move { hyprland })
    }

    fn run(
        &self,
        events: async_channel::Sender<PortalEvent>,
        commands: async_channel::Receiver<PortalCommand>,
    ) -> BoxFuture<()> {
        let state = self.state.clone();
        Box::pin(async move {
            let (stop, stopped) = async_channel::bounded(1);
            let triggers = {
                let mut s = lock(&state);
                s.live = Some((events.clone(), stop));
                // Une session neuve : rien n'y est encore lié.
                s.bound_here = [false; 3];
                if s.lists_session_only {
                    Action::ALL.into_iter().map(|a| (a, None)).collect()
                } else {
                    fake_triggers(&s)
                }
            };
            fake_session(&state, &events, &commands, &stopped, triggers).await;
            let mut s = lock(&state);
            s.live = None;
            s.bound_here = [false; 3];
        })
    }
}

/// Les déclencheurs gardés de la doublure.
fn fake_triggers(s: &FakeState) -> Triggers {
    Action::ALL
        .into_iter()
        .map(|a| (a, s.triggers[a as usize].clone()))
        .collect()
}

/// Ce que la fenêtre de la doublure rend pour `action` : `None` refusée.
fn fake_given(s: &FakeState, action: Action, preferred: Hotkey) -> Option<String> {
    match (&s.gives, action) {
        (Some(None), _) => None,
        (Some(Some(given)), Action::Dictate) => Some(given.clone()),
        _ => Some(preferred.to_string()),
    }
}

async fn fake_session(
    state: &Mutex<FakeState>,
    events: &async_channel::Sender<PortalEvent>,
    commands: &async_channel::Receiver<PortalCommand>,
    stopped: &async_channel::Receiver<()>,
    triggers: Triggers,
) {
    if events.send(PortalEvent::Ready { triggers }).await.is_err() {
        return;
    }
    loop {
        let command = futures_lite::future::or(async { commands.recv().await.ok() }, async {
            let _ = stopped.recv().await;
            None
        })
        .await;
        // Commandes closes ou `fail` : la session finit.
        let Some(command) = command else {
            return;
        };
        // `hold` : la réponse attend `release` (la barrière se ferme).
        let gate = lock(state).gate.as_ref().map(|(_, rx)| rx.clone());
        if let Some(gate) = gate {
            let _ = gate.recv().await;
        }
        let triggers = {
            let mut s = lock(state);
            let (preferred, window) = match command {
                PortalCommand::Choose { preferred } => (preferred, true),
                PortalCommand::Rebind { preferred } => (preferred, false),
            };
            s.binds
                .push(preferred.iter().map(|(a, _)| a.portal_id()).collect());
            s.chosen += usize::from(window);
            for (action, combo) in preferred {
                let i = action as usize;
                // La fenêtre prend ce qu'elle rend ; le lien silencieux rend
                // le raccourci gardé tel quel, et seul un raccourci inconnu
                // (oublié, ou nouveau) passe par la fenêtre (GNOME 48,
                // KDE ≥ 6.4). Refusée : l'ancien reste, lié ou non dans la
                // session.
                if window || s.triggers[i].is_none() {
                    if let Some(given) = fake_given(&s, action, combo) {
                        s.triggers[i] = Some(given);
                        s.bound_here[i] = true;
                    }
                }
                if !window {
                    s.bound_here[i] |= s.triggers[i].is_some();
                }
            }
            fake_triggers(&s)
        };
        if events.send(PortalEvent::Bound { triggers }).await.is_err() {
            return;
        }
    }
}

/// Aucun portail (Windows) : `available` rend faux, `run` rend la main
/// tout de suite.
#[derive(Clone, Copy, Default, Debug)]
pub struct NoPortal;

impl ShortcutPortal for NoPortal {
    fn available(&self) -> BoxFuture<bool> {
        Box::pin(async { false })
    }

    fn run(
        &self,
        _events: async_channel::Sender<PortalEvent>,
        _commands: async_channel::Receiver<PortalCommand>,
    ) -> BoxFuture<()> {
        Box::pin(async {})
    }
}

/// Les reprises de l'enregistrement de l'app quand son entrée vient d'être
/// écrite : xdg-desktop-portal la cherche par GIO, dont l'index d'un dossier
/// `applications` n'est vidé que par une surveillance de fichiers, qui peut
/// tarder d'une centaine de millisecondes. Bornées, comme le Ruling 6.
pub const REGISTER_RETRIES: usize = 3;
pub const REGISTER_DELAY: std::time::Duration = std::time::Duration::from_millis(200);

/// Une tentative : une connexion neuve, et ce qu'a dit son enregistrement
/// (le premier appel de la connexion).
pub type Attempt<C, R> = (C, Result<(), R>);

/// L'enregistrement, repris sur une connexion neuve à chaque fois si
/// `retry` (l'entrée de l'app vient d'être écrite) : au plus
/// `REGISTER_RETRIES` reprises, `wait` entre deux (un minuteur asynchrone,
/// jamais un sommeil du fil). Une connexion impossible (`Err`) s'arrête là.
/// Rend la dernière tentative.
pub async fn register_retrying<C, R, E>(
    retry: bool,
    attempt: impl FnMut() -> BoxFuture<Result<Attempt<C, R>, E>>,
    wait: impl FnMut() -> BoxFuture<()>,
) -> Result<Attempt<C, R>, E> {
    let (mut attempt, mut wait) = (attempt, wait);
    let mut left = if retry { REGISTER_RETRIES } else { 0 };
    loop {
        let (connection, registered) = attempt().await?;
        if registered.is_ok() || left == 0 {
            return Ok((connection, registered));
        }
        left -= 1;
        // L'enregistrement doit être le premier appel d'une connexion :
        // celle-ci part, la suivante sera neuve.
        drop(connection);
        wait().await;
    }
}

#[cfg(target_os = "linux")]
pub use linux::Ashpd;

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Once;

    use ashpd::desktop::global_shortcuts::{
        BindShortcutsOptions, ConfigureShortcutsOptions, GlobalShortcuts, ListShortcutsOptions,
        NewShortcut, Shortcut,
    };
    use ashpd::desktop::{CreateSessionOptions, ResponseError, Session};
    use ashpd::{AppID, Error};
    use futures_lite::future;
    use futures_lite::stream::{self, StreamExt};

    use super::{
        action_of, gone_message, register_retrying, triggers_of, Attempt, BoxFuture, HyprSyntax,
        PortalCommand, PortalEvent, Preferred, ShortcutPortal, Triggers, APP_ID, REGISTER_DELAY,
    };

    const DESKTOP_DESTINATION: &str = "org.freedesktop.portal.Desktop";
    const DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";
    const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";

    /// Le vrai portail, par D-Bus (ashpd). Chaque appel ouvre sa propre
    /// connexion de session, qui ne sert qu'au raccourci : l'enregistrement
    /// de l'app doit y être le premier appel.
    #[derive(Clone, Copy, Default, Debug)]
    pub struct Ashpd;

    /// La lecture de la propriété `version` de l'interface dit-elle le
    /// portail présent ? Toute erreur dit non : pas de portail sur le bus
    /// (`ServiceUnknown` : i3, Openbox…), interface absente (`InvalidArgs`,
    /// `UnknownInterface` : GNOME < 48, Sway…). Une version 0 aussi.
    pub fn version_says_available(version: Result<u32, zbus::fdo::Error>) -> bool {
        matches!(version, Ok(v) if v >= 1)
    }

    /// Une connexion neuve, l'app enregistrée dessus (premier appel de la
    /// connexion). Le frontal xdg-desktop-portal (GNOME, KDE, Hyprland)
    /// n'accepte l'enregistrement d'une app hôte que si
    /// `org.koumalabs.Dysflow.desktop` est installé, et `GlobalShortcuts`
    /// refuse ensuite toute app sans identifiant (« An app id is
    /// required ») : l'entrée est donc écrite avant la première connexion,
    /// une fois par lancement, sur l'exécuteur d'arrière-plan (`available`
    /// est appelé hors du fil de l'interface). Tout juste écrite, GIO peut
    /// ne pas la voir encore : l'enregistrement est alors repris sur des
    /// connexions neuves (`register_retrying`).
    ///
    /// Un enregistrement refusé n'arrête rien ici (la session le dira par
    /// son `Failed`). Seule la connexion de la session (`report`, celle de
    /// `run`) le dit sur la sortie d'erreur, après sa dernière tentative :
    /// `available` ne lit qu'une propriété, sans besoin d'enregistrement, et
    /// son refus ne dirait rien de la session. `run` n'ouvre qu'une session
    /// par lancement ; `REPORTED` garde la ligne unique quand même.
    async fn open(report: bool) -> Result<zbus::Connection, Error> {
        static REPORTED: AtomicBool = AtomicBool::new(false);
        static ENTRY: Once = Once::new();
        static WRITTEN: AtomicBool = AtomicBool::new(false);
        // La même garde que `start_shortcut` : sans le moteur, rien n'est
        // écrit.
        if cfg!(feature = "dictation") {
            ENTRY.call_once(|| {
                WRITTEN.store(crate::hotkey::entry::install_for_user(), Ordering::Relaxed)
            });
        }
        let (connection, registered) = register_retrying(
            WRITTEN.load(Ordering::Relaxed),
            || Box::pin(register_on_new_connection()),
            || {
                Box::pin(async {
                    async_io::Timer::after(REGISTER_DELAY).await;
                })
            },
        )
        .await?;
        if let Err(err) = registered {
            if report && !REPORTED.swap(true, Ordering::Relaxed) {
                eprintln!(
                    "{}",
                    dysflow::tr!(
                        en = "dysflow: the app couldn't register with the desktop portal ({}): carrying on",
                        fr = "dysflow: l'app n'a pas pu s'enregistrer auprès du portail du bureau ({}) : on continue",
                        err
                    )
                );
            }
        }
        Ok(connection)
    }

    /// Une tentative : une connexion de session neuve, et son
    /// enregistrement comme premier appel.
    async fn register_on_new_connection() -> Result<Attempt<zbus::Connection, Error>, Error> {
        let connection = zbus::Connection::session().await?;
        let registered = match AppID::try_from(APP_ID) {
            Ok(app_id) => {
                ashpd::register_host_app_with_connection(connection.clone(), app_id).await
            }
            Err(err) => Err(err),
        };
        Ok((connection, registered))
    }

    /// La version de l'interface, lue sans cache ni repli : ashpd rend 1
    /// pour toute erreur qu'il ne reconnaît pas (dont l'absence de portail).
    async fn read_version(connection: &zbus::Connection) -> Result<u32, zbus::fdo::Error> {
        let proxy: zbus::Proxy = zbus::proxy::Builder::new(connection)
            .destination(DESKTOP_DESTINATION)?
            .path(DESKTOP_PATH)?
            .interface(INTERFACE)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        proxy
            .get_property::<u32>("version")
            .await
            .map_err(zbus::fdo::Error::from)
    }

    fn triggers_in(shortcuts: &[Shortcut]) -> Triggers {
        let listed: Vec<(&str, &str)> = shortcuts
            .iter()
            .map(|s| (s.id(), s.trigger_description()))
            .collect();
        triggers_of(&listed)
    }

    /// Ce qui réveille la boucle de la session. Chaque flux finit par sa
    /// marque de fin, puis ne rend plus rien : la fusion ne finit jamais
    /// d'elle-même et chaque fin se voit.
    enum Signal {
        Activated(String),
        Changed(Triggers),
        Command(PortalCommand),
        CommandsClosed,
        Gone,
    }

    impl ShortcutPortal for Ashpd {
        fn available(&self) -> BoxFuture<bool> {
            Box::pin(async {
                match open(false).await {
                    Ok(connection) => version_says_available(read_version(&connection).await),
                    Err(err) => {
                        eprintln!(
                            "{}",
                            dysflow::tr!(
                                en = "dysflow: desktop shortcut portal unreachable ({})",
                                fr = "dysflow: portail des raccourcis du bureau injoignable ({})",
                                err
                            )
                        );
                        false
                    }
                }
            })
        }

        /// Les vraies variables de la session et le vrai dossier de la
        /// config, lus sur l'exécuteur d'arrière-plan.
        fn hyprland(&self) -> BoxFuture<Option<HyprSyntax>> {
            Box::pin(async { crate::hotkey::hyprland::system_syntax() })
        }

        fn run(
            &self,
            events: async_channel::Sender<PortalEvent>,
            commands: async_channel::Receiver<PortalCommand>,
        ) -> BoxFuture<()> {
            Box::pin(async move {
                if let Err(reason) = session(&events, commands).await {
                    let _ = events.send(PortalEvent::Failed(reason)).await;
                }
            })
        }
    }

    /// La session entière. `Ok` : le service est parti, rien à dire ;
    /// `Err` : le texte du seul `Failed`.
    async fn session(
        events: &async_channel::Sender<PortalEvent>,
        commands: async_channel::Receiver<PortalCommand>,
    ) -> Result<(), String> {
        let failed = |err: Error| err.to_string();
        let connection = open(true).await.map_err(failed)?;
        let portal = GlobalShortcuts::with_connection(connection)
            .await
            .map_err(failed)?;
        let session = portal
            .create_session(CreateSessionOptions::default())
            .await
            .map_err(failed)?;
        // Les abonnements avant la liste : aucun changement ne se perd entre
        // les deux.
        let activated = portal.receive_activated().await.map_err(failed)?;
        let changed = portal.receive_shortcuts_changed().await.map_err(failed)?;
        let owner = portal
            .receive_owner_changed()
            .await
            .map_err(Error::from)
            .map_err(failed)?;
        let closed = session.receive_closed().await.map_err(failed)?;
        let listed = portal
            .list_shortcuts(&session, ListShortcutsOptions::default())
            .await
            .and_then(|request| request.response())
            .map_err(failed)?;
        let mut current = triggers_in(listed.shortcuts());
        if events
            .send(PortalEvent::Ready {
                triggers: current.clone(),
            })
            .await
            .is_err()
        {
            return Ok(());
        }

        let ended = |last: Signal| stream::once(last).chain(stream::pending());
        let activated = activated
            .map(|a| Signal::Activated(a.shortcut_id().to_owned()))
            .chain(ended(Signal::Gone));
        let changed = changed
            .map(|c| Signal::Changed(triggers_in(c.shortcuts())))
            .chain(ended(Signal::Gone));
        // Le portail quitte le bus (propriétaire du nom perdu) ou ferme la
        // session : les flux de signaux, eux, ne finissent qu'avec la
        // connexion.
        let owner = owner
            .filter_map(|owner| owner.is_none().then_some(Signal::Gone))
            .chain(ended(Signal::Gone));
        let closed = closed.map(|_| Signal::Gone).chain(ended(Signal::Gone));
        let commands = commands
            .map(Signal::Command)
            .chain(ended(Signal::CommandsClosed));
        let all = stream::or(
            stream::or(activated, changed),
            stream::or(owner, stream::or(closed, commands)),
        );
        futures_lite::pin!(all);
        // Ce qui est arrivé pendant qu'une fenêtre du bureau était ouverte,
        // rendu ensuite dans l'ordre.
        let mut waiting: VecDeque<Signal> = VecDeque::new();

        loop {
            let signal = match waiting.pop_front() {
                Some(signal) => signal,
                // La fusion ne finit jamais : `None` ne se voit pas.
                None => all.next().await.unwrap_or(Signal::Gone),
            };
            let event = match signal {
                Signal::Activated(id) => match action_of(&id) {
                    Some(action) => PortalEvent::Activated(action),
                    None => continue,
                },
                Signal::Changed(triggers) => {
                    current = triggers;
                    PortalEvent::Bound {
                        triggers: current.clone(),
                    }
                }
                Signal::Command(command) => {
                    // La réponse de la fenêtre (ou du lien silencieux), ou
                    // le portail qui s'en va pendant qu'elle est ouverte ;
                    // le reste attend.
                    let answer = future::or(
                        async {
                            Some(match command {
                                PortalCommand::Choose { preferred } => {
                                    choose(&portal, &session, preferred, current.clone()).await
                                }
                                PortalCommand::Rebind { preferred } => {
                                    bind(&portal, &session, preferred, current.clone()).await
                                }
                            })
                        },
                        async {
                            loop {
                                match all.next().await {
                                    Some(Signal::Gone) | None => return None,
                                    Some(other) => waiting.push_back(other),
                                }
                            }
                        },
                    )
                    .await;
                    match answer {
                        None => return Err(gone_message()),
                        Some(Ok(triggers)) => current = triggers,
                        // Le portail reste : les anciens raccourcis aussi.
                        Some(Err(err)) => eprintln!(
                            "{}",
                            dysflow::tr!(
                                en = "dysflow: the desktop didn't bind the shortcut ({})",
                                fr = "dysflow: le bureau n'a pas lié le raccourci ({})",
                                err
                            )
                        ),
                    }
                    PortalEvent::Bound {
                        triggers: current.clone(),
                    }
                }
                Signal::CommandsClosed if events.is_closed() => return Ok(()),
                Signal::CommandsClosed => continue,
                Signal::Gone => return Err(gone_message()),
            };
            if events.send(event).await.is_err() {
                return Ok(());
            }
        }
    }

    /// La fenêtre du bureau : `bind_shortcuts` la première fois ;
    /// `configure_shortcuts` (version ≥ 2) quand un raccourci de la session
    /// est déjà lié. Rend les raccourcis liés ; une fenêtre refusée rend
    /// `current`.
    async fn choose(
        portal: &GlobalShortcuts,
        session: &Session<GlobalShortcuts>,
        preferred: Preferred,
        current: Triggers,
    ) -> Result<Triggers, Error> {
        if portal.version() >= 2 && current.iter().any(|(_, t)| t.is_some()) {
            // Pas de réponse : le nouveau raccourci arrive par
            // `ShortcutsChanged`. D'ici là, l'ancien reste.
            portal
                .configure_shortcuts(session, None, ConfigureShortcutsOptions::default())
                .await?;
            return Ok(current);
        }
        bind(portal, session, preferred, current).await
    }

    /// Un seul `BindShortcuts` pour les trois raccourcis, `preferred`
    /// proposé : la fenêtre la première fois ; les raccourcis déjà connus
    /// sont reliés sans fenêtre (KDE ≥ 6.4, GNOME 48 ; KDE plus ancien peut
    /// la rouvrir), un nouveau peut l'ouvrir. Rend les raccourcis liés ; une
    /// fenêtre refusée rend `current`.
    async fn bind(
        portal: &GlobalShortcuts,
        session: &Session<GlobalShortcuts>,
        preferred: Preferred,
        current: Triggers,
    ) -> Result<Triggers, Error> {
        let shortcuts: Vec<NewShortcut> = preferred
            .iter()
            .map(|(action, combo)| {
                NewShortcut::new(action.portal_id(), action.title())
                    .preferred_trigger(combo.portal_trigger().as_str())
            })
            .collect();
        let answer = portal
            .bind_shortcuts(session, &shortcuts, None, BindShortcutsOptions::default())
            .await
            .and_then(|request| request.response());
        match answer {
            Ok(bound) => Ok(triggers_in(bound.shortcuts())),
            Err(Error::Response(ResponseError::Cancelled)) => Ok(current),
            Err(err) => Err(err),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::version_says_available;
        use zbus::fdo::Error;

        #[test]
        fn only_a_real_version_says_the_portal_is_there() {
            // Aucun portail sur le bus (i3, Openbox, Xfce minimal).
            assert!(!version_says_available(Err(Error::ServiceUnknown(
                "org.freedesktop.portal.Desktop".into()
            ))));
            // Le portail sans l'interface (GNOME < 48, Sway).
            assert!(!version_says_available(Err(Error::InvalidArgs(
                "No such interface “org.freedesktop.portal.GlobalShortcuts”".into()
            ))));
            assert!(!version_says_available(Err(Error::UnknownInterface(
                "org.freedesktop.portal.GlobalShortcuts".into()
            ))));
            assert!(!version_says_available(Ok(0)));
            assert!(version_says_available(Ok(1)));
            assert!(version_says_available(Ok(2)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;

    /// Une suite de réponses de l'enregistrement : chaque tentative compte,
    /// chaque attente aussi.
    fn register_with(
        answers: Vec<Result<(), &'static str>>,
        retry: bool,
    ) -> (
        Result<Attempt<usize, &'static str>, &'static str>,
        usize,
        usize,
    ) {
        let answers = Arc::new(Mutex::new(answers.into_iter()));
        let tried = Arc::new(Mutex::new(0));
        let waited = Arc::new(Mutex::new(0));
        let (t, w) = (tried.clone(), waited.clone());
        let result = block_on(register_retrying(
            retry,
            move || {
                let answers = answers.clone();
                let t = t.clone();
                Box::pin(async move {
                    let mut n = t.lock().unwrap();
                    *n += 1;
                    let answer = answers.lock().unwrap().next().expect("une réponse prévue");
                    // La connexion est le numéro de la tentative : chacune
                    // est neuve.
                    Ok((*n, answer))
                })
            },
            move || {
                let w = w.clone();
                Box::pin(async move { *w.lock().unwrap() += 1 })
            },
        ));
        let (tried, waited) = (*tried.lock().unwrap(), *waited.lock().unwrap());
        (result, tried, waited)
    }

    #[test]
    fn a_refused_register_is_retried_on_new_connections_when_the_entry_is_new() {
        // Refusé deux fois (l'index de GIO en retard), puis accepté.
        let (result, tried, waited) =
            register_with(vec![Err("not found"), Err("not found"), Ok(())], true);
        assert_eq!(result, Ok((3, Ok(()))));
        assert_eq!((tried, waited), (3, 2));
        // Toujours refusé : au plus trois reprises, la dernière rendue.
        let (result, tried, waited) = register_with(vec![Err("not found"); 4], true);
        assert_eq!(result, Ok((4, Err("not found"))));
        assert_eq!((tried, waited), (1 + REGISTER_RETRIES, REGISTER_RETRIES));
    }

    #[test]
    fn without_a_new_entry_a_refusal_is_not_retried() {
        let (result, tried, waited) = register_with(vec![Err("not found")], false);
        assert_eq!(result, Ok((1, Err("not found"))));
        assert_eq!((tried, waited), (1, 0));
        // Accepté du premier coup : aucune attente.
        let (result, tried, waited) = register_with(vec![Ok(())], true);
        assert_eq!(result, Ok((1, Ok(()))));
        assert_eq!((tried, waited), (1, 0));
    }

    #[test]
    fn no_bus_stops_the_retries() {
        let tried = Arc::new(Mutex::new(0));
        let t = tried.clone();
        let result: Result<Attempt<(), ()>, &str> = block_on(register_retrying(
            true,
            move || {
                *t.lock().unwrap() += 1;
                Box::pin(async { Err("no bus") })
            },
            || Box::pin(async {}),
        ));
        assert_eq!(result, Err("no bus"));
        assert_eq!(*tried.lock().unwrap(), 1);
    }

    /// Les combinaisons proposées pour les trois raccourcis : `dictate` pour
    /// la dictée, les défauts pour les deux autres.
    fn preferred(dictate: &str) -> Vec<(Action, Hotkey)> {
        Action::ALL
            .into_iter()
            .map(|a| match a {
                Action::Dictate => (a, Hotkey::parse(dictate).unwrap()),
                _ => (a, a.default_combo()),
            })
            .collect()
    }

    /// Les déclencheurs des trois raccourcis, dans l'ordre d'`Action::ALL`.
    fn triggers(
        dictate: Option<&str>,
        read: Option<&str>,
        reader: Option<&str>,
    ) -> Vec<(Action, Option<String>)> {
        Action::ALL
            .into_iter()
            .zip([dictate, read, reader])
            .map(|(a, t)| (a, t.map(str::to_owned)))
            .collect()
    }

    /// Les défauts, liés par le bureau ; `dictate` pour la dictée.
    fn bound_defaults(dictate: &str) -> Vec<(Action, Option<String>)> {
        triggers(Some(dictate), Some("Ctrl+Alt+Space"), Some("Ctrl+Alt+S"))
    }

    #[test]
    fn an_absent_portal_is_not_available() {
        assert!(!block_on(FakePortal::absent().available()));
        assert!(block_on(FakePortal::with_trigger(None).available()));
    }

    #[test]
    fn a_ready_portal_says_its_trigger() {
        let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded::<PortalCommand>();
        drop(commands);
        block_on(portal.run(events, waiting));
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Ready {
                triggers: triggers(Some("Ctrl+Alt+D"), None, None)
            }
        );
        assert!(received.try_recv().is_err());
        assert_eq!(portal.chosen(), 0);
    }

    #[test]
    fn choosing_opens_the_desktop_window_once() {
        let portal = FakePortal::with_trigger(None);
        portal.choose_gives(Some("Ctrl+Alt+D"));
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded();
        commands
            .try_send(PortalCommand::Choose {
                preferred: preferred("Ctrl+Alt+D"),
            })
            .unwrap();
        drop(commands);
        block_on(portal.run(events, waiting));
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Ready {
                triggers: triggers(None, None, None)
            }
        );
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Bound {
                triggers: bound_defaults("Ctrl+Alt+D")
            }
        );
        assert!(received.try_recv().is_err());
        assert_eq!(portal.chosen(), 1);
    }

    /// Une seule session, un seul `BindShortcuts` : les trois identifiants
    /// ensemble, dans l'ordre d'`Action::ALL`.
    #[test]
    fn the_portal_binds_the_three_shortcuts_in_one_session() {
        let portal = FakePortal::with_trigger(None);
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded();
        commands
            .try_send(PortalCommand::Choose {
                preferred: preferred("Ctrl+Alt+D"),
            })
            .unwrap();
        drop(commands);
        block_on(portal.run(events, waiting));
        assert_eq!(portal.bound_ids(), vec![vec!["dicter", "lire", "lecteur"]]);
        received.try_recv().unwrap();
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Bound {
                triggers: bound_defaults("Ctrl+Alt+D")
            }
        );
    }

    #[test]
    fn a_refused_window_keeps_the_previous_trigger() {
        let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
        portal.choose_gives(None);
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded();
        commands
            .try_send(PortalCommand::Choose {
                preferred: preferred("Ctrl+Alt+F7"),
            })
            .unwrap();
        drop(commands);
        block_on(portal.run(events, waiting));
        received.try_recv().unwrap();
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Bound {
                triggers: triggers(Some("Ctrl+Alt+D"), None, None)
            }
        );
        assert_eq!(portal.chosen(), 1);
    }

    #[test]
    fn without_an_answer_the_desktop_takes_the_preferred_combo() {
        let portal = FakePortal::with_trigger(None);
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded();
        commands
            .try_send(PortalCommand::Choose {
                preferred: preferred("Ctrl+Alt+F7"),
            })
            .unwrap();
        drop(commands);
        block_on(portal.run(events, waiting));
        received.try_recv().unwrap();
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Bound {
                triggers: bound_defaults("Ctrl+Alt+F7")
            }
        );
    }

    #[test]
    fn a_press_reaches_the_running_portal_only() {
        let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
        // Avant `run` : l'appui ne va nulle part.
        portal.press();
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded::<PortalCommand>();
        let running = portal.clone();
        let thread = std::thread::spawn(move || block_on(running.run(events, waiting)));
        assert!(matches!(
            received.recv_blocking().unwrap(),
            PortalEvent::Ready { .. }
        ));
        commands
            .try_send(PortalCommand::Rebind {
                preferred: preferred("Ctrl+Alt+D"),
            })
            .unwrap();
        assert!(matches!(
            received.recv_blocking().unwrap(),
            PortalEvent::Bound { .. }
        ));
        portal.press();
        assert_eq!(
            received.recv_blocking().unwrap(),
            PortalEvent::Activated(Action::Dictate)
        );
        drop(commands);
        thread.join().unwrap();
        // `run` a rendu la main : l'appui ne va plus nulle part.
        portal.press();
        assert!(received.try_recv().is_err());
    }

    /// Chaque raccourci de la session a ses appuis : celui de « lire »
    /// rend `Activated(ReadSelection)`.
    #[test]
    fn an_activation_of_lire_emits_read_selection() {
        let portal = FakePortal::with_trigger(None);
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded::<PortalCommand>();
        let running = portal.clone();
        let thread = std::thread::spawn(move || block_on(running.run(events, waiting)));
        received.recv_blocking().unwrap();
        // Pas encore lié dans la session : l'appui ne va nulle part.
        portal.activate(Action::ReadSelection);
        commands
            .try_send(PortalCommand::Choose {
                preferred: preferred("Ctrl+Alt+D"),
            })
            .unwrap();
        assert!(matches!(
            received.recv_blocking().unwrap(),
            PortalEvent::Bound { .. }
        ));
        portal.activate(Action::ReadSelection);
        assert_eq!(
            received.recv_blocking().unwrap(),
            PortalEvent::Activated(Action::ReadSelection)
        );
        portal.activate(Action::ToggleReader);
        assert_eq!(
            received.recv_blocking().unwrap(),
            PortalEvent::Activated(Action::ToggleReader)
        );
        drop(commands);
        thread.join().unwrap();
        assert!(received.try_recv().is_err());
    }

    /// KDE ≥ 6.7.4 : un raccourci gardé d'un lancement à l'autre est listé,
    /// mais n'est actif qu'une fois relié dans la session ; le lien gardé
    /// survit aux sessions.
    #[test]
    fn a_press_needs_a_bind_in_the_session() {
        let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D"));
        for session in 1..=2 {
            let (events, received) = async_channel::unbounded();
            let (commands, waiting) = async_channel::unbounded::<PortalCommand>();
            let running = portal.clone();
            let thread = std::thread::spawn(move || block_on(running.run(events, waiting)));
            let listed = if session == 1 {
                triggers(Some("Ctrl+Alt+D"), None, None)
            } else {
                bound_defaults("Ctrl+Alt+D")
            };
            assert_eq!(
                received.recv_blocking().unwrap(),
                PortalEvent::Ready { triggers: listed }
            );
            // Listé, pas encore lié : l'appui ne va nulle part.
            portal.press();
            commands
                .try_send(PortalCommand::Rebind {
                    preferred: preferred("Ctrl+Alt+F7"),
                })
                .unwrap();
            // Le raccourci gardé revient, pas la proposition ; les deux
            // nouveaux prennent la leur.
            assert_eq!(
                received.recv_blocking().unwrap(),
                PortalEvent::Bound {
                    triggers: bound_defaults("Ctrl+Alt+D")
                }
            );
            portal.press();
            assert_eq!(
                received.recv_blocking().unwrap(),
                PortalEvent::Activated(Action::Dictate)
            );
            drop(commands);
            thread.join().unwrap();
            assert!(received.try_recv().is_err());
            assert_eq!(portal.binds(), session);
        }
        assert_eq!(portal.chosen(), 0, "aucune fenêtre");
    }

    /// Hyprland : `ListShortcuts` ne rend que les raccourcis de la session.
    #[test]
    fn a_session_only_desktop_lists_nothing_at_start() {
        let portal = FakePortal::with_trigger(Some("Ctrl+Alt+D")).lists_session_only();
        let (events, received) = async_channel::unbounded();
        let (commands, waiting) = async_channel::unbounded();
        commands
            .try_send(PortalCommand::Rebind {
                preferred: preferred("Ctrl+Alt+D"),
            })
            .unwrap();
        drop(commands);
        block_on(portal.run(events, waiting));
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Ready {
                triggers: triggers(None, None, None)
            }
        );
        assert_eq!(
            received.try_recv().unwrap(),
            PortalEvent::Bound {
                triggers: bound_defaults("Ctrl+Alt+D")
            }
        );
    }

    #[test]
    fn a_failure_ends_the_run() {
        let portal = FakePortal::with_trigger(None);
        let (events, received) = async_channel::unbounded();
        let (_commands, waiting) = async_channel::unbounded::<PortalCommand>();
        let running = portal.clone();
        let thread = std::thread::spawn(move || block_on(running.run(events, waiting)));
        received.recv_blocking().unwrap();
        portal.fail("parti");
        assert_eq!(
            received.recv_blocking().unwrap(),
            PortalEvent::Failed("parti".into())
        );
        // La future rend la main alors que les commandes restent ouvertes.
        thread.join().unwrap();
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn the_run_ends_when_the_service_is_gone() {
        let portal = FakePortal::with_trigger(None);
        let (events, received) = async_channel::unbounded();
        let (_commands, waiting) = async_channel::unbounded::<PortalCommand>();
        drop(received);
        // Les commandes restent ouvertes : seul le récepteur parti l'arrête.
        block_on(portal.run(events, waiting));
    }

    #[test]
    fn trigger_of_reads_the_asked_id_only() {
        let listed = [
            ("autre", "Ctrl+X"),
            ("dicter", "Ctrl+Alt+D"),
            ("lire", "Ctrl+Alt+Space"),
        ];
        assert_eq!(trigger_of("dicter", listed), Some("Ctrl+Alt+D".into()));
        assert_eq!(trigger_of("lire", listed), Some("Ctrl+Alt+Space".into()));
        assert_eq!(trigger_of("lecteur", listed), None);
        // Un raccourci sans touche liée : rien n'est lié.
        assert_eq!(trigger_of("dicter", [("dicter", "")]), None);
        assert_eq!(trigger_of("dicter", []), None);
        // Les trois, dans l'ordre d'`Action::ALL`.
        assert_eq!(
            triggers_of(&listed),
            triggers(Some("Ctrl+Alt+D"), Some("Ctrl+Alt+Space"), None)
        );
    }

    #[test]
    fn an_id_names_its_action() {
        for action in Action::ALL {
            assert_eq!(action_of(action.portal_id()), Some(action));
        }
        assert_eq!(action_of("autre"), None);
    }

    #[test]
    fn the_desktop_gone_message_is_translated() {
        dysflow::i18n::with_ui_lang(dysflow::i18n::UiLang::Fr, || {
            assert_eq!(gone_message(), "Le bureau ne garde plus le raccourci");
        });
        dysflow::i18n::with_ui_lang(dysflow::i18n::UiLang::En, || {
            assert_eq!(gone_message(), "The desktop no longer keeps the shortcut");
        });
        assert_eq!(APP_ID, "org.koumalabs.Dysflow");
    }
}
