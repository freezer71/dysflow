//! Les réglages, dans une fenêtre à eux, comme ceux de l'app Mac
//! (`ReglagesView.swift`) : la liste des sections à gauche (Voix,
//! Affichage, Dictée sur le Mac, Raccourcis, Autorisations, Démarrage), la
//! section choisie à droite, qui défile seule. Le dessin est dans `view`
//! (la fenêtre, la barre latérale, les sections), `controls` (les contrôles
//! « natifs » du Mac, redessinés), `models` (la table des modèles) et
//! `sheets` (les bibliothèques des voix et des modèles).
//!
//! Ce module garde l'état et parle au lecteur. Chaque changement
//! s'enregistre tout de suite (`Reader::update_settings`, `config.toml`) :
//! il n'y a pas de bouton « Enregistrer ». Rien ne bloque le fil de
//! l'interface : chaque requête part au lecteur sans attendre
//! (`Session::post`, dans l'ordre des gestes), sa réponse s'attend sur
//! l'exécuteur d'arrière-plan et revient par `update`. La fenêtre de lecture
//! reçoit `SettingsEvent::Saved` et applique le reste (vue de lecture,
//! thème, langue de l'interface) : les réglages valent en direct.
//!
//! Tout se fait au clavier : la liste des sections a le clavier à
//! l'ouverture, ↑ ↓ y changent de section ; Tab parcourt ensuite les
//! contrôles (focus visible), Entrée ou Espace les actionnent et ouvrent les
//! menus, ← → déplacent les curseurs ; Échap ferme une feuille ouverte,
//! sinon la fenêtre.
//!
//! Ce que l'app GPUI ne sait pas faire (la dictée, les raccourcis globaux,
//! les autorisations du système) garde sa place et son dessin, désactivé,
//! avec une infobulle qui le dit (`NOT_YET_AVAILABLE`).
//!
//! L'ouverture à la connexion suit `LoginSupport`, que donne `AppShell` :
//! active sous Linux et Windows quand l'icône de la zone de notification
//! est là (`Ready`), grisée avec sa raison sans icône (`NoTray`), grisée sans
//! raison pendant que l'icône démarre (`Pending`), et « pas encore
//! disponible » sur le Mac (`Unavailable`). Le système se lit et s'écrit
//! sur l'exécuteur d'arrière-plan (fichiers, registre), jamais sur le fil
//! de l'interface.

pub mod controls;
pub mod models;
pub mod sheets;
mod view;

use std::sync::Arc;
use std::time::Instant;

use dysflow::config::{Theme, READING_SIZE_MAX, READING_SIZE_MIN};
use dysflow::i18n::UiLang;
use dysflow::reader::settings::{SettingsPatch, SettingsView, VoiceChoice, VoiceModel};
use dysflow::reader::view::{Snapshot, VoiceState};
use dysflow::tr;
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Subscription, Window,
};
use gpui_component::slider::{SliderEvent, SliderState};

use crate::autostart::LoginSupport;
use crate::dictation::consent::{self, Consent};
use crate::dictation::mic::Microphone;
use crate::hotkey::combo::ComboError;
use crate::hotkey::service::{ShortcutService, ShortcutState};
use crate::hotkey::{Action, Hotkey};
use crate::session::Session;
use crate::theme::{self, Palette};
use crate::transport::ReaderBar;

pub use view::texts::ShortcutNames;
pub use view::{dictation_command, LoginRow, SettingsMenu, SettingsWindow, SIDEBAR_WIDTH};

/// Les bornes de la vitesse, celles du cœur (`Config::normalised`).
const SPEED_MIN: f32 = 0.5;
const SPEED_MAX: f32 = 3.0;
/// La largeur d'un curseur (`notionSlider(width: 180)`).
pub const SLIDER_WIDTH: f32 = 180.0;
/// Les bornes de l'interlignage (`Stepper`, 0 à 3).
pub const LINE_SPACING_MAX: u32 = 3;

/// Ce que dit un contrôle sans fonction dans l'app GPUI.
pub fn not_yet_available() -> &'static str {
    tr!(
        "Not available yet in this version of Dysflow",
        "Pas encore disponible dans cette version de Dysflow"
    )
}

/// La langue de l'interface d'un réglage `ui_language` : vide, celle du
/// système (voir `ui_lang_choice`), lue dans l'environnement du processus
/// puis auprès de la plateforme (`sys-locale`).
pub fn ui_lang_for(code: &str) -> UiLang {
    ui_lang_choice(code, |k| std::env::var(k).ok(), sys_locale::get_locale)
}

/// Vide, « C » ou « POSIX » (« C.UTF-8 » compris) : la locale neutre, qui ne
/// dit aucune langue ; elle compte comme absente.
fn names_a_language(tag: &str) -> bool {
    let code = tag.split(['.', '@']).next().unwrap_or("");
    !(code.is_empty() || code == "C" || code == "POSIX")
}

/// Le choix de la langue de l'interface, sans rien lire lui-même. « fr » et
/// « en » s'imposent. Sinon (« Système ») : les variables de locale
/// (`LC_ALL`, `LC_MESSAGES`, `LANG`, comme le terminal), la première qui
/// nomme une langue (ni vide, ni « C », ni « POSIX ») ; à défaut la langue de la plateforme (`platform`,
/// lue seulement alors) : une app lancée du Finder ou sous Windows n'a
/// souvent pas `LANG`, et sortirait en anglais pour un francophone. Ni
/// l'un ni l'autre : l'anglais.
pub fn ui_lang_choice(
    code: &str,
    env: impl Fn(&str) -> Option<String>,
    platform: impl FnOnce() -> Option<String>,
) -> UiLang {
    match code {
        "fr" => return UiLang::Fr,
        "en" => return UiLang::En,
        _ => {}
    }
    let from_env = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| env(k))
        .find(|v| names_a_language(v));
    match from_env.or_else(|| platform().filter(|v| names_a_language(v))) {
        Some(tag) => UiLang::from_locale(&tag),
        None => UiLang::En,
    }
}

/// Les couleurs des réglages : celles du clair ou du sombre, jamais celles
/// du contraste. Sur le Mac, `Palette` n'a pas de variante contrastée : en
/// « Augmenter le contraste », la fenêtre des réglages garde ses couleurs
/// (seule la lecture passe au noir et jaune).
pub fn palette(cx: &App) -> &'static Palette {
    let state = cx.try_global::<theme::ThemeState>().copied();
    let appearance = state.map_or(theme::Appearance::Light, |s| {
        theme::resolve(s.choice, s.system_dark)
    });
    theme::palette(appearance)
}

/// Le système dont la page dit les touches, le matériel et la dictée : le
/// Mac, ou un autre (Linux, Windows). `System::current()` dans l'app ; les
/// essais, qui tournent sur un Mac, choisissent l'autre (`set_system`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Mac,
    Other,
}

impl System {
    pub fn current() -> System {
        if cfg!(target_os = "macos") {
            System::Mac
        } else {
            System::Other
        }
    }
}

/// Les sections, dans l'ordre de la barre latérale (`SettingsSection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Voix,
    Affichage,
    Dictee,
    Raccourcis,
    Autorisations,
    Demarrage,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::Voix,
        Section::Affichage,
        Section::Dictee,
        Section::Raccourcis,
        Section::Autorisations,
        Section::Demarrage,
    ];

    /// Les sections montrées : toutes, sur chaque système. La Dictée y est
    /// même là où l'app ne dicte pas encore (ses contrôles sont grisés).
    pub fn available() -> Vec<Section> {
        Section::ALL.to_vec()
    }

    /// L'identifiant de la section (`SettingsSection.rawValue`), aussi celui
    /// des scènes du banc de captures (`reglages-<id>`).
    pub fn id(self) -> &'static str {
        match self {
            Section::Voix => "voix",
            Section::Affichage => "affichage",
            Section::Dictee => "dictee",
            Section::Raccourcis => "raccourcis",
            Section::Autorisations => "autorisations",
            Section::Demarrage => "demarrage",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Section::Voix => tr!("Voice", "Voix"),
            Section::Affichage => tr!("Display", "Affichage"),
            Section::Dictee => tr!("Dictation", "Dictée"),
            Section::Raccourcis => tr!("Shortcuts", "Raccourcis"),
            Section::Autorisations => tr!("Permissions", "Autorisations"),
            Section::Demarrage => tr!("Startup", "Démarrage"),
        }
    }
}

/// Les modèles et la place qu'ils prennent, tels que la table les montre.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    /// Tous les modèles (lecture et dictée), la voix du système comprise.
    pub models: Vec<VoiceModel>,
    /// Octets occupés par les modèles.
    pub used: u64,
    /// Octets libres sur le disque, si on le sait.
    pub free: Option<u64>,
}

/// Ce que la page lit du lecteur à l'ouverture.
#[derive(Debug, Clone)]
struct Loaded {
    values: SettingsView,
    voices: Vec<VoiceChoice>,
    family: String,
    catalog: Catalog,
}

/// Ce que les réglages disent à la fenêtre de lecture.
#[derive(Debug, Clone)]
pub enum SettingsEvent {
    /// Un changement est enregistré : les réglages tels qu'appliqués.
    Saved(Box<SettingsView>),
    /// La fenêtre des réglages se ferme (Échap, ⌘W).
    Close,
}

type CatalogSource = Arc<dyn Fn() -> Catalog + Send + Sync>;

pub struct SettingsPage {
    session: Arc<Session>,
    /// La barre de lecture : la sortie audio se choisit par elle, et elle
    /// connaît les sorties branchées.
    bar: Option<Entity<ReaderBar>>,
    /// Le focus de la fenêtre des réglages (Échap, ⌘W).
    focus: FocusHandle,
    /// La liste des sections : ↑ ↓ y changent de section.
    sidebar_focus: FocusHandle,
    section: Section,
    loaded: Option<Loaded>,
    snapshot: Snapshot,
    /// Le refus d'« Écouter », dit par le lecteur.
    preview_note: Option<String>,
    /// La dernière erreur d'enregistrement.
    error: Option<String>,
    /// La dernière erreur d'une action de la table des modèles.
    table_error: Option<String>,
    /// La suppression d'un modèle à confirmer (l'alerte).
    pub(crate) confirming: Option<VoiceModel>,
    speed: Entity<SliderState>,
    size: Entity<SliderState>,
    /// Les menus locaux, chacun un arrêt de Tab (`SettingsMenu`).
    menu_focus: Vec<FocusHandle>,
    /// La feuille ouverte sur la fenêtre (bibliothèque des voix, des modèles).
    pub(crate) sheet: Option<sheets::Sheet>,
    /// Les modèles montrés à la place de ceux du lecteur (le banc de
    /// captures : ni disque, ni téléchargement).
    catalog_source: Option<CatalogSource>,
    /// Le système dont la page parle (`System::current()`).
    system: System,
    /// Les voix de la bibliothèque à la place de celles du lecteur (le banc
    /// de captures : pas les voix de ce Mac).
    pub(crate) library_fixture: Option<Vec<dysflow::reader::library::LibraryVoice>>,
    /// La page ne montre que sa feuille, à toute sa taille (le banc de
    /// captures, comme la feuille seule du Mac).
    pub(crate) sheet_only: bool,
    /// L'alerte « Remplacer config.toml ? » est ouverte.
    pub(crate) replacing: bool,
    /// L'échec du remplacement de config.toml.
    pub(crate) replace_error: Option<String>,
    /// Les curseurs reprennent la valeur enregistrée au prochain rendu.
    sync_sliders: bool,
    /// Un curseur est tenu : la lecture ne le ramène pas en arrière.
    dragging: bool,
    /// Numéro du dernier changement envoyé, et du dernier dont la réponse
    /// a été prise : une réponse plus ancienne n'écrase pas l'affichage.
    sent: u64,
    applied: u64,
    /// L'ouverture à la connexion, telle que l'app peut la proposer.
    login_support: LoginSupport,
    /// L'état lu sur le système ; `None` tant que la lecture n'est pas
    /// revenue (ou si elle a échoué).
    login: Option<bool>,
    /// La dernière erreur de lecture ou de changement, à afficher.
    login_error: Option<String>,
    /// Un changement est parti au système : un second attend sa réponse.
    login_writing: bool,
    /// Où lire les micros branchés (`None` : jamais lus ; les essais
    /// donnent une doublure, `run` le vrai système).
    microphone: Option<Arc<dyn Microphone>>,
    /// Les micros branchés, lus à l'ouverture de la section Dictée.
    microphones: Vec<String>,
    /// Le moteur de la dictée, qui apprend le modèle choisi (`None` : jamais
    /// donné ; `run` donne le vrai, les essais une doublure).
    dictation_engine: Option<Arc<dyn crate::dictation::engine::DictationEngine>>,
    /// L'autorisation du micro que Windows donne à l'app.
    consent: Consent,
    /// Les trois raccourcis (`None` : jamais donné ; `run` donne le vrai,
    /// les essais une doublure). Les lignes des raccourcis le suivent.
    shortcut: Option<Entity<ShortcutService>>,
    /// Le champ enregistreur de chaque ligne, dans l'ordre d'`Action::ALL`.
    shortcut_focus: [FocusHandle; 3],
    /// L'enregistreur ouvert, celui d'une seule ligne : la frappe suivante
    /// est la combinaison de son action.
    recording: Option<Action>,
    /// La dernière frappe refusée par l'enregistreur.
    combo_error: Option<ComboError>,
    /// Le banc de captures montre la dictée active sans le moteur.
    dictation_live_fixture: bool,
    _shortcut: Option<Subscription>,
    /// La perte du focus du champ, qui ferme l'enregistreur (dans la
    /// fenêtre de sa dernière ouverture).
    _shortcut_blur: Option<Subscription>,
    /// La fenêtre des réglages quittée (Alt+Tab) ferme l'enregistreur.
    _shortcut_leave: Option<Subscription>,
    _sliders: [Subscription; 2],
    _load: gpui::Task<()>,
    _inputs: gpui::Task<()>,
    _login: gpui::Task<()>,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(
        session: Arc<Session>,
        bar: Option<Entity<ReaderBar>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let speed = cx.new(|_| {
            SliderState::new()
                .min(SPEED_MIN)
                .max(SPEED_MAX)
                .step(0.05)
                .default_value(1.0)
        });
        let size = cx.new(|_| {
            SliderState::new()
                .min(READING_SIZE_MIN)
                .max(READING_SIZE_MAX)
                .step(1.0)
                .default_value(dysflow::config::READING_SIZE_DEFAULT)
        });
        let speed_events = cx.subscribe(&speed, |this: &mut Self, _, event: &SliderEvent, cx| {
            match event {
                // Pendant le geste, seul le chiffre suit ; au lâcher (ou à
                // chaque cran du clavier), la valeur s'enregistre.
                SliderEvent::Change(value) => this.show(|v| v.speed = round2(value.end()), cx),
                SliderEvent::Release(value) => {
                    this.dragging = false;
                    this.set_speed(value.end(), cx)
                }
            }
        });
        let size_events =
            cx.subscribe(
                &size,
                |this: &mut Self, _, event: &SliderEvent, cx| match event {
                    SliderEvent::Change(value) => {
                        this.show(|v| v.reading_size = value.end().round(), cx)
                    }
                    SliderEvent::Release(value) => {
                        this.dragging = false;
                        this.set_reading_size(value.end(), cx)
                    }
                },
            );
        SettingsPage {
            snapshot: session.snapshot(),
            session,
            bar,
            focus: cx.focus_handle(),
            sidebar_focus: cx.focus_handle().tab_stop(true),
            section: Section::Voix,
            loaded: None,
            preview_note: None,
            error: None,
            table_error: None,
            confirming: None,
            speed,
            size,
            menu_focus: SettingsMenu::ALL
                .iter()
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            sheet: None,
            catalog_source: None,
            system: System::current(),
            library_fixture: None,
            sheet_only: false,
            replacing: false,
            replace_error: None,
            sync_sliders: false,
            dragging: false,
            sent: 0,
            applied: 0,
            login_support: LoginSupport::Unavailable,
            login: None,
            login_error: None,
            login_writing: false,
            microphone: None,
            microphones: Vec::new(),
            dictation_engine: None,
            consent: Consent::Unknown,
            shortcut: None,
            shortcut_focus: [
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(true),
            ],
            recording: None,
            combo_error: None,
            dictation_live_fixture: false,
            _shortcut: None,
            _shortcut_blur: None,
            _shortcut_leave: None,
            _sliders: [speed_events, size_events],
            _load: gpui::Task::ready(()),
            _inputs: gpui::Task::ready(()),
            _login: gpui::Task::ready(()),
        }
    }

    /// Le titre de la fenêtre, dans la langue de l'interface (Mission
    /// Control, la barre des tâches).
    pub fn title(&self) -> &'static str {
        tr!("Settings", "Réglages")
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// La liste des sections (elle a le clavier à l'ouverture).
    pub fn sidebar_focus(&self) -> &FocusHandle {
        &self.sidebar_focus
    }

    /// La liste des sections prend le clavier.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.sidebar_focus.focus(window, cx);
    }

    /// Les modèles viennent de `source`, pas du lecteur : pour le banc de
    /// captures, qui montre les mêmes doublures que l'app Mac.
    #[doc(hidden)]
    pub fn set_catalog_source(&mut self, source: impl Fn() -> Catalog + Send + Sync + 'static) {
        self.catalog_source = Some(Arc::new(source));
    }

    /// La page parle de `system` et non du sien : les essais montrent sur
    /// un Mac la page de Linux et de Windows. Avant `load`.
    #[doc(hidden)]
    pub fn set_system(&mut self, system: System) {
        self.system = system;
    }

    /// Le système dont la page parle.
    pub fn system(&self) -> System {
        self.system
    }

    /// Les voix de la bibliothèque viennent de `voices` (le banc de
    /// captures).
    #[doc(hidden)]
    pub fn set_library_fixture(&mut self, voices: Vec<dysflow::reader::library::LibraryVoice>) {
        self.library_fixture = Some(voices);
    }

    /// La page ne dessine que sa feuille, à toute sa taille (le banc de
    /// captures).
    #[doc(hidden)]
    pub fn set_sheet_only(&mut self, on: bool) {
        self.sheet_only = on;
    }

    /// « Remplacer » : config.toml illisible est mis de côté, les réglages
    /// affichés sont écrits à sa place.
    pub fn replace_config(&mut self, cx: &mut Context<Self>) {
        self.replacing = false;
        let reply = self.session.post(|reader| {
            reader
                .replace_unreadable_config()
                .map_err(|e| format!("{e:#}"))
        });
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait() })
                .await;
            let _ = this.update(cx, |page, cx| {
                page.replace_error = match answer {
                    Some(Ok(())) => None,
                    Some(Err(why)) => Some(why),
                    None => Some(no_answer()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // Les sections.

    pub fn section(&self) -> Section {
        self.section
    }

    /// Montre une section ; le volet repart du haut, une feuille se ferme.
    pub fn select(&mut self, section: Section, cx: &mut Context<Self>) {
        if Section::available().contains(&section) && section != self.section {
            self.section = section;
            self.close_sheet(cx);
            if matches!(section, Section::Dictee | Section::Autorisations) {
                self.read_dictation_inputs(cx);
            }
            cx.notify();
        }
    }

    /// La dictée de cette app est active : avec le moteur (`dictation`), sous
    /// Linux et Windows. Sinon la section reste montrée, grisée.
    pub fn dictation_live(&self) -> bool {
        (cfg!(feature = "dictation") || self.dictation_live_fixture) && self.system == System::Other
    }

    /// La dictée se montre active sans le moteur : pour le banc de
    /// captures du Mac, qui ne lie pas sherpa.
    #[doc(hidden)]
    pub fn set_dictation_live_fixture(&mut self, on: bool) {
        self.dictation_live_fixture = on;
    }

    /// Les lignes des raccourcis suivent `service` : ici seulement (`run`,
    /// par l'`AppShell`), les essais donnent une doublure.
    pub fn set_shortcut_service(
        &mut self,
        service: Entity<ShortcutService>,
        cx: &mut Context<Self>,
    ) {
        self.stop_recording(cx);
        self._shortcut = Some(cx.observe(&service, |_, _, cx| cx.notify()));
        self.shortcut = Some(service);
        cx.notify();
    }

    /// La ligne de `action` est active : celle de la dictée avec son moteur
    /// (`dictation_live`), celles du lecteur hors du Mac, sans lui. Sinon
    /// la ligne reste grisée.
    pub(crate) fn shortcut_live(&self, action: Action) -> bool {
        match action {
            Action::Dictate => self.dictation_live(),
            Action::ReadSelection | Action::ToggleReader => self.system == System::Other,
        }
    }

    /// Ce que la ligne de `action` montre : `None`, la commande (ligne
    /// active sans service, ou avec la commande), ou la ligne grisée.
    pub(crate) fn shortcut_state(&self, action: Action, cx: &App) -> Option<ShortcutState> {
        if !self.shortcut_live(action) {
            return None;
        }
        match self.shortcut.as_ref()?.read(cx).state(action) {
            ShortcutState::Starting | ShortcutState::Command => None,
            state => Some(state.clone()),
        }
    }

    /// Sous Hyprland, avec le portail : la liaison que la ligne de `action`
    /// montre, à ajouter à la config de Hyprland.
    pub(crate) fn shortcut_hyprland_line(&self, action: Action, cx: &App) -> Option<String> {
        if !matches!(
            self.shortcut_state(action, cx),
            Some(ShortcutState::Portal { .. })
        ) {
            return None;
        }
        self.shortcut.as_ref()?.read(cx).hyprland_line(action)
    }

    /// Le texte du champ de la ligne de `action`.
    pub fn shortcut_field_text(&self, action: Action, cx: &App) -> String {
        if let Some(line) = self.shortcut_hyprland_line(action, cx) {
            return line;
        }
        match self.shortcut_state(action, cx) {
            Some(ShortcutState::Grab { .. }) if self.recording == Some(action) => {
                tr!("Type the shortcut…", "Tapez le raccourci…").into()
            }
            Some(ShortcutState::Grab { combo, .. }) => combo.to_string(),
            Some(ShortcutState::Portal { trigger }) => {
                trigger.unwrap_or_else(|| tr!("None", "Aucun").into())
            }
            _ if self.shortcut_live(action) => view::texts::command(action),
            _ => view::texts::shortcut(action, self.system).into(),
        }
    }

    /// L'erreur sous la ligne de `action`, dans la langue du moment : la
    /// frappe refusée pendant son enregistreur, sinon la prise refusée.
    pub fn shortcut_error_text(&self, action: Action, cx: &App) -> Option<String> {
        let Some(ShortcutState::Grab { error, .. }) = self.shortcut_state(action, cx) else {
            return None;
        };
        if self.recording == Some(action) {
            return self.combo_error.as_ref().map(|e| e.message().into());
        }
        error.map(|e| e.message())
    }

    /// Un enregistreur de raccourci est ouvert.
    pub fn recording_shortcut(&self) -> bool {
        self.recording.is_some()
    }

    /// L'enregistreur de la ligne de `action` est ouvert.
    pub(crate) fn recording_action(&self, action: Action) -> bool {
        self.recording == Some(action)
    }

    /// Le champ enregistreur de la ligne de `action` (un arrêt de Tab).
    pub fn shortcut_focus(&self, action: Action) -> &FocusHandle {
        &self.shortcut_focus[action as usize]
    }

    /// Ouvre l'enregistreur de `action` : les prises sont lâchées le temps
    /// de la frappe (sinon l'appui partirait au système, pas au champ).
    /// Celui d'une autre ligne déjà ouvert passe à celle-ci : les prises
    /// restent lâchées, aucune n'est reprise entre les deux.
    pub(crate) fn start_recording(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording == Some(action)
            || !matches!(
                self.shortcut_state(action, cx),
                Some(ShortcutState::Grab { .. })
            )
        {
            return;
        }
        let Some(service) = self.shortcut.clone() else {
            return;
        };
        if self.recording.replace(action).is_none() {
            service.update(cx, |s, cx| s.suspend(cx));
        }
        self.combo_error = None;
        let focus = self.shortcut_focus(action).clone();
        focus.focus(window, cx);
        // La perte du focus annule. Posée à chaque ouverture, dans la
        // fenêtre du moment : la page survit à sa fenêtre des réglages, et
        // l'écoute d'une fenêtre fermée ne verrait plus rien. Seulement si
        // l'enregistreur est encore celui de cette ligne.
        self._shortcut_blur = Some(cx.on_focus_out(&focus, window, move |page, _, _, cx| {
            if page.recording == Some(action) {
                page.stop_recording(cx)
            }
        }));
        // La fenêtre quittée (Alt+Tab, clic dans une autre app) annule
        // aussi, sans attendre de rendu : la perte du focus qui la suit ne
        // se dit qu'au rendu suivant, qu'une fenêtre cachée peut ne jamais
        // recevoir ; la prise resterait lâchée dans les autres apps.
        self._shortcut_leave = Some(cx.observe_window_activation(window, |page, window, cx| {
            if !window.is_window_active() {
                page.stop_recording(cx);
            }
        }));
        cx.notify();
    }

    /// Une frappe pendant l'enregistreur : Échap seul annule, une touche
    /// avec Ctrl, Alt ou Super devient le raccourci de son action, une
    /// autre est refusée (l'enregistreur reste ouvert).
    pub(crate) fn record_keystroke(&mut self, keystroke: &gpui::Keystroke, cx: &mut Context<Self>) {
        let Some(action) = self.recording else {
            return;
        };
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            self.stop_recording(cx);
            return;
        }
        match Hotkey::from_keystroke(keystroke) {
            Ok(combo) => {
                self.recording = None;
                self.combo_error = None;
                if let Some(service) = self.shortcut.clone() {
                    // `resume` après : la prise revient si la nouvelle n'a
                    // pas tenu (une reprise sans effet sinon).
                    service.update(cx, |s, cx| {
                        s.set_combo(action, combo, cx);
                        s.resume(cx);
                    });
                }
            }
            Err(error) => self.combo_error = Some(error),
        }
        cx.notify();
    }

    /// Ferme l'enregistreur sans rien enregistrer : les prises reviennent.
    pub(crate) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_none() {
            return;
        }
        self.combo_error = None;
        if let Some(service) = self.shortcut.clone() {
            service.update(cx, |s, cx| s.resume(cx));
        }
        cx.notify();
    }

    /// « Choisir le raccourci… » de la ligne de `action` : la fenêtre du
    /// bureau.
    pub(crate) fn choose_shortcut(&mut self, action: Action, cx: &mut Context<Self>) {
        if let Some(service) = self.shortcut.clone() {
            service.update(cx, |s, cx| s.choose(action, cx));
        }
    }

    /// Les micros se lisent sur `source` : ici seulement, les essais ne
    /// touchent jamais au vrai système.
    pub fn set_microphone_source(&mut self, source: Arc<dyn Microphone>) {
        self.microphone = Some(source);
    }

    /// Le moteur de la dictée : « Utiliser » sur un modèle de dictée le lui
    /// donne (`use_dictation`).
    pub fn set_dictation_engine(
        &mut self,
        engine: Arc<dyn crate::dictation::engine::DictationEngine>,
    ) {
        self.dictation_engine = Some(engine);
    }

    /// L'identifiant du modèle de dictée choisi, tel que les réglages le
    /// disent (vide ou inconnu : Parakeet v3 int8).
    pub fn chosen_dictation(&self) -> &'static str {
        crate::dictation::engine::dictation_package(
            self.values().map_or("", |v| v.dictation_model.as_str()),
        )
        .id
    }

    /// « Utiliser » sur un modèle de dictée installé : écrit dans la config
    /// (`update_settings`, comme les autres réglages), puis donné au moteur,
    /// hors du fil de l'interface. La dictée en cours garde le sien ; la
    /// suivante prend celui-ci. `""` revient à Parakeet (`MODEL_ID`).
    pub fn use_dictation(&mut self, id: &str, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                dictation_model: Some(id.to_string()),
                ..Default::default()
            },
            cx,
        );
        if let Some(engine) = self.dictation_engine.clone() {
            let id = id.to_string();
            cx.background_spawn(async move { engine.set_model(&id) })
                .detach();
        }
    }

    /// Les micros branchés, tels que la section les a lus.
    pub fn microphones(&self) -> &[String] {
        &self.microphones
    }

    /// L'autorisation du micro, telle que la page l'a lue.
    pub fn consent(&self) -> Consent {
        self.consent
    }

    /// Lit les micros et l'autorisation du micro hors du fil de l'interface
    /// (le système peut mettre du temps à répondre).
    fn read_dictation_inputs(&mut self, cx: &mut Context<Self>) {
        if !self.dictation_live() {
            return;
        }
        let source = self.microphone.clone();
        self._inputs = cx.spawn(async move |this, cx| {
            let (devices, consent) = cx
                .background_executor()
                .spawn(async move {
                    (
                        source.map(|m| m.devices()),
                        if cfg!(windows) {
                            consent::mic_consent()
                        } else {
                            Consent::Unknown
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                if let Some(devices) = devices {
                    page.microphones = devices;
                }
                page.consent = consent;
                cx.notify();
            });
        });
    }

    /// Choisit le micro de la dictée (vide : celui du système).
    pub fn choose_microphone(&mut self, value: String, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                input_device: Some(value),
                ..Default::default()
            },
            cx,
        );
    }

    /// « Délai et mémoire » : la pilule montre ses mesures.
    pub fn set_dictation_stats(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                dictation_stats: Some(on),
                ..Default::default()
            },
            cx,
        );
    }

    /// ↑ (−1) ou ↓ (+1) dans la liste : la section voisine, sans boucler.
    pub fn move_section(&mut self, by: isize, cx: &mut Context<Self>) {
        let all = Section::available();
        let at = all.iter().position(|s| *s == self.section).unwrap_or(0) as isize;
        let next = (at + by).clamp(0, all.len() as isize - 1) as usize;
        self.select(all[next], cx);
    }

    /// Relit réglages, voix et modèles, sans bloquer : la question attend le
    /// lecteur sur l'exécuteur d'arrière-plan.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.read_login(cx);
        let source = self.catalog_source.clone();
        let system = self.system;
        let reply = self.session.post(move |reader| {
            let capabilities = reader.capabilities();
            let catalog = match &source {
                Some(source) => source(),
                None => {
                    let mut counted = dysflow::models::available_with(true);
                    for p in models::system_dictation(system) {
                        if !counted.iter().any(|c| c.id == p.id) {
                            counted.push(p);
                        }
                    }
                    let used: u64 = counted
                        .into_iter()
                        .map(dysflow::models::installed_bytes)
                        .sum();
                    Catalog {
                        models: models::with_system_dictation(system, reader.voices(), |p| {
                            dysflow::reader::settings::voice_model(p, "", true)
                        }),
                        used,
                        free: dysflow::models::free_space(),
                    }
                }
            };
            Loaded {
                values: reader.settings(),
                voices: capabilities.voices,
                family: capabilities.family,
                catalog,
            }
        });
        self._load = cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait() })
                .await;
            let _ = this.update(cx, |page, cx| match answer {
                Some(loaded) => page.receive_loaded(loaded, cx),
                None => {
                    page.error = Some(no_answer());
                    cx.notify();
                }
            });
        });
    }

    // L'ouverture à la connexion.

    /// Ce que l'app peut proposer (`AppShell`, à l'ouverture du lecteur et à
    /// chaque changement de l'icône). Le passage à `Ready` relit l'état du
    /// système ; `Ready` → `Ready` ne relit rien (`load` le fait à
    /// l'ouverture des réglages).
    pub fn set_login_support(&mut self, support: LoginSupport, cx: &mut Context<Self>) {
        let ready = matches!(support, LoginSupport::Ready(_));
        let was_ready = matches!(self.login_support, LoginSupport::Ready(_));
        self.login_support = support;
        if ready {
            // Déjà prêt (une icône encore affichée) : l'état lu vaut toujours.
            if !was_ready {
                self.read_login(cx);
            }
        } else {
            // Rien à lire ni à changer : un changement en cours ne peut plus
            // s'afficher.
            self.login = None;
            self.login_error = None;
            self.login_writing = false;
            self._login = gpui::Task::ready(());
        }
        cx.notify();
    }

    pub fn login_support(&self) -> &LoginSupport {
        &self.login_support
    }

    /// L'état lu sur le système : `None` tant que la lecture n'est pas
    /// revenue.
    pub fn login_state(&self) -> Option<bool> {
        self.login
    }

    /// Ce que montre la ligne « Ouvrir Dysflow à la connexion ».
    pub fn login_row(&self) -> LoginRow {
        view::login_row(&self.login_support, self.login, self.system)
    }

    /// La dernière erreur de l'ouverture à la connexion, telle qu'affichée.
    pub fn login_error(&self) -> Option<&str> {
        self.login_error.as_deref()
    }

    /// Demande (`true`) ou retire (`false`) l'ouverture à la connexion, puis
    /// relit l'état, ensemble sur l'exécuteur d'arrière-plan. Un échec est
    /// dit (`login_error`) et l'interrupteur montre l'état relu, jamais
    /// celui demandé. Sans `Ready`, ou un changement déjà en cours : rien.
    pub fn set_login(&mut self, on: bool, cx: &mut Context<Self>) {
        let LoginSupport::Ready(item) = &self.login_support else {
            return;
        };
        if self.login_writing {
            return;
        }
        let item = Arc::clone(item);
        self.login_writing = true;
        let work = cx.background_spawn(async move {
            let set = item.set(on);
            (set, item.is_on())
        });
        self._login = cx.spawn(async move |this, cx| {
            let (set, read) = work.await;
            let _ = this.update(cx, |page, cx| {
                page.login_writing = false;
                page.login = read.as_ref().ok().copied();
                page.login_error = match (set, read) {
                    (Err(e), _) => Some(tr!(
                        en = "Could not change opening at login: {}",
                        fr = "Impossible de changer l'ouverture à la connexion : {}",
                        e
                    )),
                    (Ok(()), Err(e)) => Some(read_error(&e)),
                    (Ok(()), Ok(_)) => None,
                };
                cx.notify();
            });
        });
    }

    /// Relit l'état du système, sans bloquer, si l'app peut le proposer.
    /// Pas pendant un changement : sa propre relecture va revenir.
    fn read_login(&mut self, cx: &mut Context<Self>) {
        let LoginSupport::Ready(item) = &self.login_support else {
            return;
        };
        if self.login_writing {
            return;
        }
        let item = Arc::clone(item);
        let work = cx.background_spawn(async move { item.is_on() });
        self._login = cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |page, cx| {
                match read {
                    Ok(on) => {
                        page.login = Some(on);
                        page.login_error = None;
                    }
                    Err(e) => {
                        page.login = None;
                        page.login_error = Some(read_error(&e));
                    }
                }
                cx.notify();
            });
        });
    }

    fn receive_loaded(&mut self, loaded: Loaded, cx: &mut Context<Self>) {
        self.loaded = Some(loaded);
        self.sync_sliders = true;
        cx.notify();
    }

    /// Les réglages sont lus.
    pub fn loaded(&self) -> bool {
        self.loaded.is_some()
    }

    /// Les réglages tels que la page les montre.
    pub fn values(&self) -> Option<&SettingsView> {
        self.loaded.as_ref().map(|l| &l.values)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// L'erreur de la dernière action sur un modèle.
    pub fn table_error(&self) -> Option<&str> {
        self.table_error.as_deref()
    }

    /// Les modèles du catalogue (lecture et dictée, la voix du système
    /// comprise).
    pub fn catalog(&self) -> Catalog {
        self.loaded
            .as_ref()
            .map(|l| l.catalog.clone())
            .unwrap_or_default()
    }

    /// Les modèles de lecture du catalogue (la voix du système comprise).
    pub fn models(&self) -> Vec<VoiceModel> {
        self.catalog()
            .models
            .into_iter()
            .filter(|m| m.kind == "speech")
            .collect()
    }

    pub fn size_slider(&self) -> &Entity<SliderState> {
        &self.size
    }

    pub fn speed_slider(&self) -> &Entity<SliderState> {
        &self.speed
    }

    /// L'instantané du lecteur, tel que la page l'a reçu.
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Le nouvel instantané du lecteur : la vitesse changée au clavier (+ −),
    /// l'aperçu, un téléchargement qui avance ou finit.
    pub fn receive(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        if *snapshot == self.snapshot {
            return;
        }
        let finished = self.snapshot.download.is_some() && snapshot.download.is_none();
        let speed = snapshot.speed;
        self.snapshot = snapshot.clone();
        // Pas pendant un geste ni avant la réponse d'un changement : la
        // vitesse publiée y est encore l'ancienne.
        let settled = !self.dragging && self.sent == self.applied;
        if let Some(values) = self
            .loaded
            .as_mut()
            .map(|l| &mut l.values)
            .filter(|_| settled)
        {
            if (values.speed - speed).abs() > 0.001 && speed > 0.0 {
                values.speed = speed;
                self.sync_sliders = true;
            }
        }
        if finished && self.loaded.is_some() {
            // Un modèle installé : sa ligne change, ses voix arrivent.
            self.load(cx);
        }
        cx.notify();
    }

    // La voix.

    /// La famille du modèle qui lit (`system`, `kokoro`…).
    pub fn family(&self) -> &str {
        self.loaded.as_ref().map_or("", |l| l.family.as_str())
    }

    /// Le menu « Voix » se montre : le modèle a des voix, et la voix n'est
    /// ni en repli ni muette (`VoiceSection.suggestsModels`).
    pub fn shows_voice_row(&self) -> bool {
        let suggests_models = matches!(
            self.snapshot.voice,
            VoiceState::Fallback { .. } | VoiceState::Unavailable { .. }
        );
        self.loaded.as_ref().is_some_and(|l| !l.voices.is_empty()) && !suggests_models
    }

    /// Les voix du menu (`VoiceSection.voiceOptions`) : celles du modèle ;
    /// la voix du système ajoute en tête sa voix par défaut (valeur vide).
    pub fn voice_options(&self) -> Vec<VoiceChoice> {
        let Some(loaded) = &self.loaded else {
            return Vec::new();
        };
        let mut options = Vec::new();
        if loaded.family == "system" {
            options.push(VoiceChoice {
                id: String::new(),
                label: dysflow::reader::library::MAC_DEFAULT_VOICE
                    .get()
                    .to_string(),
                language: String::new(),
            });
        }
        options.extend(loaded.voices.iter().cloned());
        options
    }

    /// La voix en place (`VoiceSection.voice`). Voix du système : celle des
    /// réglages, vide (sa voix par défaut) si elle n'est pas dans la liste ;
    /// sinon la française (une voix pour toutes les langues), à défaut la
    /// première du modèle.
    pub fn current_voice(&self) -> String {
        let Some(loaded) = &self.loaded else {
            return String::new();
        };
        if loaded.family == "system" {
            let voice = &loaded.values.voice;
            return if loaded.voices.iter().any(|v| &v.id == voice) {
                voice.clone()
            } else {
                String::new()
            };
        }
        let chosen = loaded.values.voices_by_language.get("fr");
        loaded
            .voices
            .iter()
            .find(|v| Some(&v.id) == chosen)
            .or_else(|| loaded.voices.first())
            .map(|v| v.id.clone())
            .unwrap_or_default()
    }

    /// La langue de l'aperçu d'une voix : la sienne, à défaut le français.
    fn language_of(&self, voice: &str) -> String {
        self.loaded
            .as_ref()
            .and_then(|l| l.voices.iter().find(|v| v.id == voice))
            .map(|v| v.language.clone())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| "fr".into())
    }

    /// Une voix pour tout le texte, quelle que soit sa langue
    /// (`SettingsStore.setFamilyVoice`).
    pub fn choose_voice(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(loaded) = &self.loaded else { return };
        let patch = if loaded.family == "system" || loaded.family.is_empty() {
            SettingsPatch {
                voice: Some(id.to_string()),
                ..Default::default()
            }
        } else {
            SettingsPatch {
                family_voice: Some(id.to_string()),
                ..Default::default()
            }
        };
        self.preview_note = None;
        self.save(patch, cx);
    }

    /// « Écouter » : la phrase d'exemple, avec la voix et la vitesse en
    /// place, dans la langue de la voix.
    pub fn listen(&mut self, cx: &mut Context<Self>) {
        let language = self.language_of(&self.current_voice());
        let reply = self
            .session
            .post(move |reader| reader.preview_voice_in(&language, Instant::now()));
        self.preview_note = None;
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait() })
                .await;
            let _ = this.update(cx, |page, cx| {
                page.preview_note = match answer {
                    Some(Ok(())) => None,
                    Some(Err(why)) => Some(why),
                    None => Some(no_answer()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn stop_listening(&mut self, cx: &mut Context<Self>) {
        self.session
            .send(dysflow::reader::handle::Request::Ask(Box::new(|reader| {
                reader.stop_preview()
            })));
        cx.notify();
    }

    pub(crate) fn previewing(&self) -> bool {
        self.snapshot.preview.pending || self.snapshot.preview.playing
    }

    /// Ce que dit l'aperçu (`VoiceSection.previewLine`) : son refus, son
    /// échec, ou ce qu'il fait.
    pub fn preview_line(&self) -> Option<String> {
        if let Some(note) = &self.preview_note {
            return Some(note.clone());
        }
        let preview = &self.snapshot.preview;
        if let Some(error) = &preview.error {
            return Some(error.clone());
        }
        if preview.pending {
            return Some(tr!("Preparing the preview…", "Synthèse de l'aperçu…").into());
        }
        if preview.playing {
            return Some(tr!("Listening…", "Écoute…").into());
        }
        None
    }

    // La table des modèles.

    /// Installe un modèle du catalogue : le téléchargement se suit dans la
    /// table.
    pub fn install(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_string();
        let reply = self
            .session
            .post(move |reader| reader.install_voice(&id).map_err(|e| format!("{e:#}")));
        self.answer(reply, false, cx);
    }

    /// Lit avec une voix installée : le lecteur la charge à la même phrase.
    pub fn use_model(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_string();
        let reply = self.session.post(move |reader| {
            reader
                .use_voice(&id, Instant::now())
                .map_err(|e| format!("{e:#}"))
        });
        self.answer(reply, true, cx);
    }

    /// Annule le téléchargement en cours.
    pub fn cancel_download(&mut self, cx: &mut Context<Self>) {
        let reply = self
            .session
            .post(|reader| reader.cancel_download().map_err(|e| format!("{e:#}")));
        self.answer(reply, true, cx);
    }

    /// Demande la suppression d'un modèle : l'alerte la fait confirmer.
    pub fn ask_removal(&mut self, model: VoiceModel, cx: &mut Context<Self>) {
        self.confirming = Some(model);
        cx.notify();
    }

    /// La suppression confirmée (« Supprimer ») ou non (« Annuler »).
    pub fn confirm_removal(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        let Some(model) = self.confirming.take() else {
            return;
        };
        if confirmed {
            // Le modèle de dictée choisi s'en va : le choix revient à vide
            // (Parakeet), sinon le raccourci suivant le retéléchargerait.
            // Avant la suppression : un modèle à moitié supprimé ne doit pas
            // non plus rester choisi.
            let stored = self.values().map_or("", |v| v.dictation_model.as_str());
            if !stored.is_empty() && self.chosen_dictation() == model.id {
                self.use_dictation("", cx);
            }
            let id = model.id.clone();
            let reply = self
                .session
                .post(move |reader| reader.remove_model(&id).map_err(|e| format!("{e:#}")));
            self.answer(reply, true, cx);
        }
        cx.notify();
    }

    /// Attend la réponse d'une action sur les modèles ; `reload` relit tout
    /// ensuite (les voix proposées changent avec le modèle).
    fn answer(
        &mut self,
        reply: crate::session::Reply<Result<(), String>>,
        reload: bool,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait() })
                .await;
            let _ = this.update(cx, |page, cx| {
                page.table_error = match answer {
                    Some(Ok(())) => None,
                    Some(Err(why)) => Some(why),
                    None => Some(no_answer()),
                };
                if reload {
                    page.load(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // La sortie audio : celle de la barre de lecture.

    /// Les sorties branchées et celle qui est choisie (vide : celle du
    /// système).
    pub fn outputs(&self, cx: &App) -> (Vec<String>, String) {
        match &self.bar {
            Some(bar) => {
                let bar = bar.read(cx);
                (bar.outputs().to_vec(), bar.output_device().to_string())
            }
            None => (
                Vec::new(),
                self.values()
                    .map(|v| v.output_device.clone())
                    .unwrap_or_default(),
            ),
        }
    }

    /// Choisit la sortie audio, par la barre (qui la montre et
    /// l'enregistre).
    pub fn choose_output(&mut self, value: String, cx: &mut Context<Self>) {
        match self.bar.clone() {
            Some(bar) => bar.update(cx, |bar, cx| bar.choose_output(value, cx)),
            None => self.save(
                SettingsPatch {
                    output_device: Some(value),
                    ..Default::default()
                },
                cx,
            ),
        }
        cx.notify();
    }

    // Les autres réglages.

    pub fn set_speed(&mut self, value: f32, cx: &mut Context<Self>) {
        let speed = round2(value.clamp(SPEED_MIN, SPEED_MAX));
        self.save(
            SettingsPatch {
                speed: Some(speed),
                ..Default::default()
            },
            cx,
        );
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                theme: Some(theme),
                ..Default::default()
            },
            cx,
        );
    }

    pub fn set_reading_font(&mut self, font: &str, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                reading_font: Some(font.to_string()),
                ..Default::default()
            },
            cx,
        );
    }

    /// La taille du texte, ramenée entre 14 et 40 points, au point près.
    pub fn set_reading_size(&mut self, value: f32, cx: &mut Context<Self>) {
        let size = if value.is_finite() {
            value.round().clamp(READING_SIZE_MIN, READING_SIZE_MAX)
        } else {
            dysflow::config::READING_SIZE_DEFAULT
        };
        self.save(
            SettingsPatch {
                reading_size: Some(size),
                ..Default::default()
            },
            cx,
        );
    }

    /// L'interlignage, de 0 à 3 (le compteur).
    pub fn set_line_spacing(&mut self, value: u32, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                line_spacing: Some(value.min(LINE_SPACING_MAX)),
                ..Default::default()
            },
            cx,
        );
    }

    /// La règle de lecture (l'interrupteur).
    pub fn set_reading_ruler(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                reading_ruler: Some(on),
                ..Default::default()
            },
            cx,
        );
    }

    /// « », « fr » ou « en ».
    pub fn set_ui_language(&mut self, code: &str, cx: &mut Context<Self>) {
        self.save(
            SettingsPatch {
                ui_language: Some(code.to_string()),
                ..Default::default()
            },
            cx,
        );
    }

    /// Montre une valeur sans l'enregistrer (un curseur qu'on fait glisser).
    fn show(&mut self, change: impl FnOnce(&mut SettingsView), cx: &mut Context<Self>) {
        self.dragging = true;
        if let Some(loaded) = self.loaded.as_mut() {
            change(&mut loaded.values);
            cx.notify();
        }
    }

    /// Enregistre un changement : l'affichage suit tout de suite, la requête
    /// part au lecteur dans l'ordre des gestes, sa réponse revient par
    /// `update` et la fenêtre de lecture en est prévenue.
    pub(crate) fn save(&mut self, patch: SettingsPatch, cx: &mut Context<Self>) {
        if let Some(loaded) = self.loaded.as_mut() {
            preview_patch(&mut loaded.values, &patch);
            self.sync_sliders = true;
        }
        self.sent += 1;
        let sent = self.sent;
        let reply =
            self.session.post(
                move |reader| match reader.update_settings(&patch, Instant::now()) {
                    Ok(applied) => (applied, None),
                    Err(e) => (reader.settings(), Some(format!("{e:#}"))),
                },
            );
        // Sans délai : un réglage envoyé s'applique toujours, même quand le
        // lecteur est occupé longtemps ; la page dit « Enregistrement… »
        // en attendant.
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait_unbounded() })
                .await;
            let _ = this.update(cx, |page, cx| page.saved(sent, answer, cx));
        })
        .detach();
        cx.notify();
    }

    /// Un changement attend encore la réponse du lecteur.
    pub fn saving(&self) -> bool {
        self.applied < self.sent
    }

    /// Le numéro du dernier changement envoyé.
    pub fn last_sent(&self) -> u64 {
        self.sent
    }

    /// Fait arriver la réponse du changement n° `sent`, comme le lecteur la
    /// rendrait. Pour les essais : l'ordre des réponses n'y est pas garanti
    /// (une tâche d'arrière-plan par changement), il faut pouvoir le forcer.
    #[doc(hidden)]
    pub fn deliver_saved(&mut self, sent: u64, applied: SettingsView, cx: &mut Context<Self>) {
        self.saved(sent, Some((applied, None)), cx);
    }

    fn saved(
        &mut self,
        sent: u64,
        answer: Option<(SettingsView, Option<String>)>,
        cx: &mut Context<Self>,
    ) {
        // Une réponse plus ancienne que la dernière prise ne change rien :
        // ni la page, ni la fenêtre (thème, langue, lecture).
        let newest = sent >= self.applied;
        let Some((applied, failure)) = answer else {
            // Le canal s'est fermé : le lecteur s'est arrêté.
            self.error = Some(
                tr!(
                    "The reader has stopped: this setting was not applied",
                    "Le lecteur s'est arrêté : ce réglage n'est pas appliqué"
                )
                .to_string(),
            );
            if newest {
                self.applied = sent;
            }
            cx.notify();
            return;
        };
        match failure {
            // Le réglage est appliqué, mais pas écrit : on le dit.
            Some(why) => {
                self.error = Some(tr!(
                    en = "The setting applies but could not be saved: {}",
                    fr = "Le réglage s'applique mais n'a pas pu s'enregistrer : {}",
                    why
                ))
            }
            None if newest => self.error = None,
            None => {}
        }
        if newest {
            self.applied = sent;
            if let Some(loaded) = self.loaded.as_mut() {
                loaded.values = applied.clone();
            }
            self.sync_sliders = true;
            cx.emit(SettingsEvent::Saved(Box::new(applied)));
        }
        cx.notify();
    }

    /// Les curseurs reprennent la valeur montrée (au rendu : `set_value`
    /// demande la fenêtre).
    fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sync_sliders {
            return;
        }
        self.sync_sliders = false;
        if let Some(values) = self.values().cloned() {
            if (self.speed.read(cx).value().end() - values.speed).abs() > 1e-4 {
                self.speed
                    .update(cx, |s, cx| s.set_value(values.speed, window, cx));
            }
            if (self.size.read(cx).value().end() - values.reading_size).abs() > 1e-4 {
                self.size
                    .update(cx, |s, cx| s.set_value(values.reading_size, window, cx));
            }
        }
    }

    // Les feuilles.

    /// La feuille ouverte, s'il y en a une.
    pub fn sheet_open(&self) -> Option<sheets::SheetKind> {
        self.sheet.as_ref().map(|s| s.kind())
    }

    /// Ouvre la bibliothèque des voix ou celle des modèles.
    pub fn open_sheet(
        &mut self,
        kind: sheets::SheetKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sheet = sheets::Sheet::open(kind, self, window, cx);
        self.sheet = Some(sheet);
        cx.notify();
    }

    /// Ferme la feuille : l'aperçu se tait, le modèle chargé pour lui est
    /// relâché.
    pub fn close_sheet(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = self.sheet.take() {
            if sheet.kind() == sheets::SheetKind::Voices {
                self.session
                    .send(dysflow::reader::handle::Request::Ask(Box::new(|reader| {
                        reader.stop_preview();
                        reader.release_voice_preview();
                    })));
            }
            cx.notify();
        }
    }

    /// La fenêtre se ferme : la feuille aussi, et la page oublie son
    /// aperçu.
    pub fn closed(&mut self, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        self.close_sheet(cx);
        self.confirming = None;
        self.dragging = false;
    }

    pub(crate) fn session(&self) -> &Arc<Session> {
        &self.session
    }
}

/// L'état de l'ouverture à la connexion n'a pas pu être lu.
fn read_error(e: &str) -> String {
    tr!(
        en = "Could not read opening at login: {}",
        fr = "Impossible de lire l'ouverture à la connexion : {}",
        e
    )
}

pub(crate) fn no_answer() -> String {
    tr!(
        "The reader did not answer: try again in a moment",
        "Le lecteur n'a pas répondu : réessaie dans un instant"
    )
    .to_string()
}

fn round2(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

/// Ce que l'affichage montre d'un changement, avant la réponse du lecteur.
fn preview_patch(values: &mut SettingsView, patch: &SettingsPatch) {
    if let Some(speed) = patch.speed {
        values.speed = speed;
    }
    if let Some(theme) = patch.theme {
        values.theme = theme;
    }
    if let Some(font) = &patch.reading_font {
        values.reading_font = font.clone();
    }
    if let Some(size) = patch.reading_size {
        values.reading_size = size;
    }
    if let Some(spacing) = patch.line_spacing {
        values.line_spacing = spacing;
    }
    if let Some(ruler) = patch.reading_ruler {
        values.reading_ruler = ruler;
    }
    if let Some(code) = &patch.ui_language {
        values.ui_language = code.clone();
    }
    if let Some(voice) = &patch.voice {
        values.voice = voice.clone();
    }
    if let Some(device) = &patch.output_device {
        values.output_device = device.clone();
    }
    if let Some(device) = &patch.input_device {
        values.input_device = device.clone();
    }
    if let Some(on) = patch.dictation_stats {
        values.dictation_stats = on;
    }
    if let Some(combo) = &patch.dictation_shortcut {
        values.dictation_shortcut = combo.clone();
    }
    if let Some(offered) = patch.dictation_shortcut_offered {
        values.dictation_shortcut_offered = offered;
    }
    if let Some(bound) = patch.dictation_shortcut_bound {
        values.dictation_shortcut_bound = bound;
    }
    if let Some(model) = &patch.dictation_model {
        values.dictation_model = model.clone();
    }
    if let Some((language, voice)) = &patch.voice_for_language {
        values
            .voices_by_language
            .insert(language.clone(), voice.clone());
    }
    if let Some(voice) = &patch.family_voice {
        for language in ["fr", "en"] {
            values
                .voices_by_language
                .insert(language.to_string(), voice.clone());
        }
    }
}

/// La largeur minimale d'une fenêtre des réglages, et sa taille à
/// l'ouverture (`ReglagesView.minWidth…idealHeight`).
pub const WINDOW_SIZE: (f32, f32) = (880.0, 640.0);
pub const WINDOW_MIN: (f32, f32) = (860.0, 520.0);

/// La place laissée en haut de la barre latérale aux boutons de la fenêtre.
pub const TITLEBAR_INSET: f32 = 44.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// Le raccourci de la dictée se montre avant la réponse du lecteur,
    /// comme les autres réglages (Ruling 3).
    #[test]
    fn the_preview_shows_the_dictation_shortcut() {
        let mut values = SettingsView::default();
        preview_patch(
            &mut values,
            &SettingsPatch {
                dictation_shortcut: Some("Ctrl+Shift+K".into()),
                dictation_shortcut_offered: Some(true),
                dictation_shortcut_bound: Some(true),
                ..Default::default()
            },
        );
        assert_eq!(values.dictation_shortcut, "Ctrl+Shift+K");
        assert!(values.dictation_shortcut_offered);
        assert!(values.dictation_shortcut_bound);
    }

    /// La Dictée est montrée sur chaque système, même là où l'app ne dicte
    /// pas encore.
    #[test]
    fn dictation_is_a_section_everywhere() {
        assert_eq!(Section::available(), Section::ALL.to_vec());
        assert!(Section::available().contains(&Section::Dictee));
    }

    #[test]
    fn sections_keep_the_mac_order() {
        let ids: Vec<_> = Section::ALL.iter().map(|s| s.id()).collect();
        assert_eq!(
            ids,
            [
                "voix",
                "affichage",
                "dictee",
                "raccourcis",
                "autorisations",
                "demarrage"
            ]
        );
    }
}
