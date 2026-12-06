//! La fenêtre principale : l'en-tête (et la recherche, qui s'y ouvre), le
//! sommaire, la vue de lecture (ou, à sa place, l'éditeur du texte), les
//! réglages à droite, la barre de lecture, les lignes d'état et l'aide.
//!
//! Le focus est d'ordinaire sur la fenêtre (la vue de lecture) : les touches
//! y arrivent et passent par `keymap::action`. Le champ de recherche, quand
//! il a le focus, garde ses lettres (`n`, `t`, Espace s'y écrivent) ; seules
//! les commandes de la fenêtre (⌘W, ⌘O, ⌘F, ⌘,) passent. Le sommaire, quand
//! il a le focus, garde ↑ ↓ Entrée et Échap ; les autres touches du lecteur
//! y marchent. L'éditeur, quand il a le focus, garde ses touches comme le
//! champ de recherche (Entrée y va à la ligne) ; Échap y valide. Ouvrir un
//! fichier ou lire le presse-papiers attend le lecteur sur l'exécuteur d'arrière-plan
//! de GPUI, jamais sur le fil de l'interface ; le résultat revient par
//! `update`, et une erreur reste dans les lignes d'état jusqu'à la prochaine
//! ouverture réussie. Les réglages, quand ils ont le focus, gardent leurs
//! touches (Espace y presse un bouton) ; Échap les ferme, ⌘, aussi.
//!
//! La fenêtre suit l'apparence du système (`observe_window_appearance`) et,
//! à chaque activation, relit ses réglages d'accessibilité
//! (`desktop::refresh` : contraste, animations) et les sorties audio de la
//! barre (`ReaderBar::refresh_outputs`) ;
//! le thème choisi dans les réglages, la langue de l'interface et les
//! réglages de lecture s'appliquent dès qu'ils sont enregistrés.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dysflow::reader::command::Command;
use dysflow::reader::handle::Request;
use dysflow::reader::view::Snapshot;
use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, prelude::*, px, AnyWindowHandle, App, ClipboardItem, Context, Decorations, Entity,
    ExternalPaths, FocusHandle, FontWeight, IntoElement, KeyDownEvent, MouseButton, SharedString,
    Task, Window, WindowAppearance,
};
use gpui_component::Sizable;
use gpui_kit_assets::IconName;

use crate::capture::nothing_text;
use crate::contents::{ContentsEvent, ContentsPanel};
use crate::editor::{ask_draft, play_if_paused, EditorEvent, Outcome, TextEditor};
use crate::frame::{self, BOTTOM_PAD, HEADER_TOP, PANEL_PAD, PANEL_RADIUS, STACK_GAP};
use crate::help;
use crate::inputs::{self, command_modifier, key_press, open_path, paste_with, prompt_options};
use crate::keymap::{action, Action, Modifier};
use crate::kit::{self, BarButton};
use crate::reading::ReadingView;
use crate::search::{SearchBar, SearchEvent};
use crate::session::{Reply, Session};
use crate::settings::{SettingsEvent, SettingsPage};
use crate::startup::{first_launch, model_line, retry_label, VoiceStatus};
use crate::theme;
use crate::transport::{BarEvent, ReaderBar};

/// Le temps qu'un message passager (« Phrase copiée ») reste affiché.
const MESSAGE: Duration = Duration::from_secs(3);

/// Ce que disent les lignes d'état, dans l'ordre de ce qui compte : l'erreur de
/// la dernière ouverture ou du dernier collage (le refus d'`OpenFile` revient
/// par sa réponse, pas par l'instantané), la voix qui s'installe ou ne va
/// pas (`startup::VoiceStatus`), le message du lecteur, puis l'avis à lire.
/// Vide quand tout va bien.
pub fn status_text(s: &Snapshot, error: Option<&str>) -> String {
    compose(error, VoiceStatus::current(s, None).map(|v| v.text()), s)
}

fn compose(error: Option<&str>, voice: Option<String>, s: &Snapshot) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(error) = error {
        parts.push(error.to_string());
    }
    parts.extend(voice);
    if !s.status.is_empty() {
        parts.push(s.status.clone());
    }
    if let Some(notice) = &s.notice {
        parts.push(notice.clone());
    }
    parts.join(" · ")
}

/// Les panneaux posés à côté de la lecture. Échap ferme celui qui est
/// ouvert. La recherche n'en est pas un : sa barre s'ouvre en plus. Les
/// réglages non plus : ils ont leur fenêtre (`open_settings`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// Le sommaire.
    Contents,
    /// L'édition du texte : l'éditeur prend la place de la lecture.
    Edit,
}

type Clipboard = Arc<dyn Fn() -> Result<String, String> + Send + Sync>;

pub struct MainWindow {
    session: Arc<Session>,
    focus: FocusHandle,
    reading: Entity<ReadingView>,
    bar: Entity<ReaderBar>,
    search: Entity<SearchBar>,
    contents: Entity<ContentsPanel>,
    editor: Entity<TextEditor>,
    settings: Entity<SettingsPage>,
    /// La fenêtre des réglages, tant qu'elle est ouverte. Partagée avec la
    /// fermeture de la fenêtre de lecture, qui la ferme aussi.
    settings_window: Rc<Cell<Option<AnyWindowHandle>>>,
    /// La recherche est ouverte dans l'en-tête.
    searching: bool,
    /// Le presse-papiers lu par ⌘V : celui du système, sauf dans les essais.
    clipboard: Clipboard,
    help: bool,
    /// Le panneau ouvert : le sommaire ou l'éditeur.
    panel: Option<Panel>,
    /// La dernière erreur d'ouverture ou de collage.
    error: Option<String>,
    /// Ce qui s'ouvre en ce moment (« Ouverture de notes.pdf… »).
    opening: Option<String>,
    /// Un message passager : « Phrase copiée ».
    message: Option<SharedString>,
    title: String,
    /// Le titre de l'en-tête : la section lue et ses parents.
    breadcrumb: String,
    /// La lecture reprend le focus au prochain passage (l'éditeur fermé
    /// sans fenêtre à portée).
    refocus: bool,
    renders: usize,
    _opening: Task<()>,
    _message: Task<()>,
    _observe: gpui::Subscription,
    _search: gpui::Subscription,
    _contents: gpui::Subscription,
    _editor: gpui::Subscription,
    _bar: gpui::Subscription,
    _settings: gpui::Subscription,
    _appearance: gpui::Subscription,
    _activation: gpui::Subscription,
    /// La question au lecteur qui ouvre l'éditeur.
    _editing: Task<()>,
    /// Cette question est en route : un second `e` n'en pose pas d'autre
    /// (il perdrait que la voix lisait).
    edit_pending: bool,
    /// La voix lisait quand `e` a posé cette question : Échap, qui l'annule,
    /// la remet en route.
    edit_resume: bool,
    /// Le refus de la dernière demande d'installation de la voix
    /// (`first_launch`), jusqu'au prochain « Réessayer ».
    voice_setup: Option<String>,
    /// L'attente de cette réponse, sur l'exécuteur d'arrière-plan.
    _voice_setup: Task<()>,
    /// Le focus du bouton « Réessayer » : Entrée et Espace le pressent, les
    /// autres touches restent au lecteur.
    retry_focus: FocusHandle,
}

impl MainWindow {
    /// La fenêtre principale, focalisée ; `initial` (le chemin donné en
    /// argument) s'ouvre aussitôt, sans attendre sur le fil de l'interface.
    pub fn build(
        session: Arc<Session>,
        initial: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| Self::new(session, initial, window, cx))
    }

    pub fn new(
        session: Arc<Session>,
        initial: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Pas de feux sur le Mac (`ReadingPanel.swift:47-49`) : Réduire et
        // Fermer sont des boutons de l'en-tête.
        #[cfg(target_os = "macos")]
        window.set_native_titlebar_visibility(false);
        let focus = cx.focus_handle();
        let reading = cx.new(|cx| ReadingView::new(Arc::clone(&session), cx));
        let bar = cx.new(|cx| ReaderBar::new(Arc::clone(&session), focus.clone(), window, cx));
        let search = cx.new(|cx| SearchBar::new(Arc::clone(&session), window, cx));
        let contents = cx.new(|cx| ContentsPanel::new(Arc::clone(&session), window, cx));
        let editor = cx.new(|cx| TextEditor::new(Arc::clone(&session), window, cx));
        let settings = cx.new(|cx| SettingsPage::new(Arc::clone(&session), Some(bar.clone()), cx));
        let settings_events =
            cx.subscribe_in(
                &settings,
                window,
                |this, _, event, window, cx| match event {
                    SettingsEvent::Saved(values) => this.settings_saved(values, window, cx),
                    SettingsEvent::Close => this.settings_closed(window, cx),
                },
            );
        let settings_window: Rc<Cell<Option<AnyWindowHandle>>> = Rc::default();
        // Le thème : posé au démarrage (`theme::install`), sinon ici ; puis
        // l'apparence du système, et chacun de ses changements.
        crate::theme::ensure(cx);
        crate::theme::set_system_appearance(window.appearance(), cx);
        let appearance = cx.observe_window_appearance(window, |this, window, cx| {
            this.system_appearance_changed(window.appearance(), window, cx)
        });
        // Le seul observateur d'activation de la fenêtre : ce qui se relit
        // au retour dans l'app passe par `window_activated`.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.window_activated(window, cx);
            }
        });
        // Un réglage de la barre refusé se dit dans les lignes d'état.
        let bar_events = cx.subscribe(&bar, |this, _, event: &BarEvent, cx| match event {
            BarEvent::NotSaved(message) => this.say(message.clone(), cx),
        });
        let editor_events =
            cx.subscribe_in(&editor, window, |this, _, event, window, cx| match event {
                EditorEvent::Done => this.finish_editing(true, window, cx),
                EditorEvent::Cancel => this.cancel_editing(window, cx),
            });
        let search_events = cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            match event {
                SearchEvent::Submitted => {
                    // La lecture suit le résultat, les touches reviennent à
                    // la lecture (N, P, Espace).
                    this.reading.update(cx, |r, cx| r.follow(cx));
                    this.focus.focus(window, cx);
                }
                SearchEvent::Cancel => this.close_search(window, cx),
            }
        });
        let contents_events =
            cx.subscribe_in(
                &contents,
                window,
                |this, _, event, window, cx| match event {
                    ContentsEvent::Chosen(_) => {
                        this.reading.update(cx, |r, cx| r.follow(cx));
                        this.focus.focus(window, cx);
                    }
                    ContentsEvent::Close => this.close_contents(window, cx),
                },
            );
        // La vue de lecture ne prévient que si l'instantané a changé : la
        // fenêtre suit, sans boucle à elle.
        let observe = cx.observe_in(&reading, window, |this: &mut Self, reading, window, cx| {
            this.sync(&reading, window, cx)
        });
        let session_for_close = Arc::clone(&session);
        let settings_for_close = Rc::clone(&settings_window);
        window.on_window_should_close(cx, move |_, cx| {
            // La fenêtre des réglages ne survit pas à celle de lecture.
            if let Some(handle) = settings_for_close.take() {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
            // Fermer la fenêtre arrête la lecture, et la position s'écrit
            // (sans l'attendre : la sortie de l'app l'attend, voir
            // `remember_position_on_quit`).
            session_for_close.send(Request::Command(Command::Pause));
            let _ = session_for_close.remember_position();
            true
        });
        focus.focus(window, cx);
        let mut this = MainWindow {
            session,
            focus,
            reading,
            bar,
            search,
            contents,
            editor,
            settings,
            settings_window,
            searching: false,
            clipboard: Arc::new(|| dysflow::source::clipboard().map_err(|e| format!("{e:#}"))),
            help: false,
            panel: None,
            error: None,
            opening: None,
            message: None,
            title: String::new(),
            breadcrumb: String::new(),
            refocus: false,
            renders: 0,
            _opening: Task::ready(()),
            _message: Task::ready(()),
            _observe: observe,
            _search: search_events,
            _contents: contents_events,
            _editor: editor_events,
            _bar: bar_events,
            _settings: settings_events,
            _appearance: appearance,
            _activation: activation,
            _editing: Task::ready(()),
            edit_pending: false,
            edit_resume: false,
            voice_setup: None,
            _voice_setup: Task::ready(()),
            retry_focus: cx.focus_handle(),
        };
        let reading = this.reading.clone();
        this.sync(&reading, window, cx);
        if let Some(path) = initial {
            this.open(path, cx);
        }
        this
    }

    /// Le focus des touches : celui de la vue de lecture.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn reading(&self) -> &Entity<ReadingView> {
        &self.reading
    }

    /// La dernière erreur d'ouverture ou de collage, effacée à la prochaine
    /// ouverture réussie.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn help_visible(&self) -> bool {
        self.help
    }

    /// Le panneau ouvert à côté de la lecture.
    pub fn panel(&self) -> Option<Panel> {
        self.panel
    }

    /// L'éditeur du texte est ouvert.
    pub fn editing(&self) -> bool {
        self.panel == Some(Panel::Edit)
    }

    /// La recherche est ouverte dans l'en-tête.
    pub fn search_visible(&self) -> bool {
        self.searching
    }

    pub fn search(&self) -> &Entity<SearchBar> {
        &self.search
    }

    pub fn contents(&self) -> &Entity<ContentsPanel> {
        &self.contents
    }

    pub fn editor(&self) -> &Entity<TextEditor> {
        &self.editor
    }

    pub fn settings(&self) -> &Entity<SettingsPage> {
        &self.settings
    }

    /// La barre de lecture.
    pub fn bar(&self) -> &Entity<ReaderBar> {
        &self.bar
    }

    /// La fenêtre des réglages, si elle est ouverte.
    pub fn settings_window(&self) -> Option<AnyWindowHandle> {
        self.settings_window.get()
    }

    /// Le fil d'Ariane de l'en-tête (`frame::breadcrumb`) : vide sans
    /// document, l'en-tête dit alors « Dysflow ».
    pub fn breadcrumb(&self) -> &str {
        &self.breadcrumb
    }

    /// `e` a demandé le texte au lecteur ; sa réponse n'est pas arrivée.
    pub fn edit_pending(&self) -> bool {
        self.edit_pending
    }

    /// L'apparence du système a changé : sous le thème « Système », la
    /// fenêtre passe en clair ou en sombre (appelée par l'observateur de
    /// GPUI ; les essais l'appellent eux-mêmes, la plateforme de test ne
    /// sachant pas simuler ce changement).
    pub fn system_appearance_changed(
        &mut self,
        appearance: WindowAppearance,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::theme::set_system_appearance(appearance, cx);
        crate::desktop::refresh(cx);
        cx.notify();
    }

    /// La fenêtre redevient active (l'utilisateur revient, par exemple, des
    /// Réglages Système) : les réglages d'accessibilité se relisent, et la
    /// barre relit les sorties audio (un casque branché entre-temps).
    pub fn window_activated(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        crate::desktop::refresh(cx);
        self.bar.update(cx, |bar, cx| bar.refresh_outputs(cx));
    }

    /// ⌘, ou l'écrou de l'en-tête : la fenêtre des réglages s'ouvre, ou
    /// revient devant si elle l'est déjà ; ses valeurs se lisent sans
    /// bloquer, sa liste des sections a le clavier.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing() {
            self.finish_editing(true, window, cx);
        }
        self.help = false;
        let snapshot = self.reading.read(cx).snapshot().clone();
        self.settings.update(cx, |page, cx| {
            page.receive(&snapshot, cx);
            page.load(cx);
        });
        if let Some(handle) = self.settings_window.get() {
            let page = self.settings.clone();
            let alive = handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    let sidebar = page.read(cx).sidebar_focus().clone();
                    sidebar.focus(window, cx);
                })
                .is_ok();
            if alive {
                cx.notify();
                return;
            }
            self.settings_window.set(None);
        }
        let page = self.settings.clone();
        let display = window.display(cx).map(|d| d.visible_bounds());
        let options = frame::settings_window_options(display, page.read(cx).title());
        let opened = cx.open_window(options, move |window, cx| {
            frame::prepare_settings_window(window);
            let sidebar = page.read(cx).sidebar_focus().clone();
            sidebar.focus(window, cx);
            let closing = page.clone();
            window.on_window_should_close(cx, move |_, cx| {
                closing.update(cx, |page, cx| {
                    page.closed(cx);
                    cx.emit(SettingsEvent::Close);
                });
                true
            });
            let view = cx.new(|cx| crate::settings::SettingsWindow::new(page.clone(), cx));
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        });
        match opened {
            Ok(handle) => self.settings_window.set(Some(handle.into())),
            Err(err) => self.say(format!("{err:#}"), cx),
        }
        cx.notify();
    }

    /// La fenêtre des réglages se ferme (Échap, ⌘W, son bouton) : la
    /// lecture reprend le clavier.
    fn settings_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_window.set(None);
        window.activate_window();
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Un réglage est enregistré : la vue de lecture relit les siens
    /// (police, taille, règle…), le thème et la langue de l'interface
    /// suivent, et toute la fenêtre se redessine.
    fn settings_saved(
        &mut self,
        values: &dysflow::reader::settings::SettingsView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reading.update(cx, |r, cx| r.reload_settings(cx));
        crate::theme::set_choice(values.theme, cx);
        let lang = crate::settings::ui_lang_for(&values.ui_language);
        if lang != dysflow::i18n::ui_lang() {
            dysflow::i18n::set_ui_lang(lang);
            // Les textes gardés par les composants (le champ de recherche)
            // se réécrivent ; le reste se relit au prochain rendu.
            self.search.update(cx, |s, cx| s.relabel(window, cx));
            cx.refresh_windows();
            // Le menu de l'icône aussi. `defer` : `AppShell` peut être prêté
            // (un réglage enregistré pendant l'une de ses mises à jour).
            if let Some(shell) = cx.try_global::<crate::shell::Shell>() {
                let shell = shell.0.downgrade();
                cx.defer(move |cx| {
                    let _ = shell.update(cx, |s, cx| s.refresh_menu(cx));
                });
            }
        }
        cx.notify();
    }

    /// Nombre de rendus de la fenêtre depuis sa création.
    pub fn renders(&self) -> usize {
        self.renders
    }

    /// Remplace le presse-papiers lu par ⌘V (les essais n'en lisent pas de
    /// vrai).
    pub fn set_clipboard(
        &mut self,
        read: impl Fn() -> Result<String, String> + Send + Sync + 'static,
    ) {
        self.clipboard = Arc::new(read);
    }

    /// Attend la réponse de `first_launch` sur l'exécuteur d'arrière-plan,
    /// jamais sur le fil de l'interface ; un refus reste dans la barre
    /// d'état, avec « Réessayer ».
    pub fn watch_voice_setup(&mut self, reply: Reply<Result<(), String>>, cx: &mut Context<Self>) {
        self._voice_setup = cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait_unbounded() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.voice_setup = match answer {
                    Some(Ok(())) => None,
                    Some(Err(why)) => Some(why),
                    None => Some(
                        dysflow::tr!("the reader has stopped", "le lecteur s'est arrêté")
                            .to_string(),
                    ),
                };
                cx.notify();
            });
        });
    }

    /// « Réessayer » : redemande l'installation de la voix au cœur.
    pub fn retry_voice(&mut self, cx: &mut Context<Self>) {
        self.voice_setup = None;
        let reply = first_launch(&self.session);
        self.watch_voice_setup(reply, cx);
        cx.notify();
    }

    /// L'installation de la voix a échoué : les lignes d'état offrent
    /// « Réessayer ».
    pub fn can_retry_voice(&self) -> bool {
        self.voice_status(&self.session.snapshot())
            .is_some_and(|v| v.can_retry())
    }

    /// Le focus du bouton « Réessayer » des lignes d'état.
    pub fn retry_focus(&self) -> &FocusHandle {
        &self.retry_focus
    }

    fn voice_status(&self, snapshot: &Snapshot) -> Option<VoiceStatus> {
        VoiceStatus::current(snapshot, self.voice_setup.as_deref())
    }

    /// Tout ce que disent les lignes d'état, en une ligne : le message passager, sinon ce qui
    /// s'ouvre, sinon `status_text` (avec le refus de l'installation de la
    /// voix).
    pub fn status_line_for(&self, snapshot: &Snapshot) -> String {
        self.status_line_with(snapshot, |v| Some(v.text()))
    }

    /// `status_line_for`, la voix dite par `voice` ; `None` la tait (les
    /// lignes d'état la disent sur sa propre ligne).
    fn status_line_with(
        &self,
        snapshot: &Snapshot,
        voice: impl Fn(&VoiceStatus) -> Option<String>,
    ) -> String {
        if let Some(message) = &self.message {
            return message.to_string();
        }
        let status = compose(
            self.error.as_deref(),
            self.voice_status(snapshot).and_then(|v| voice(&v)),
            snapshot,
        );
        match &self.opening {
            Some(name) if status.is_empty() => name.clone(),
            Some(name) => format!("{name} · {status}"),
            None => status,
        }
    }

    pub fn status_line(&self) -> String {
        // Sans contexte, l'instantané du lecteur tel que la session le voit.
        self.status_line_for(&self.session.snapshot())
    }

    /// Ouvre un fichier (argument, boîte d'ouverture, dépose) sur
    /// l'exécuteur d'arrière-plan ; une ouverture en cours est remplacée.
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // Une modification en cours s'applique d'abord : la file du lecteur
        // l'ouvre avant le fichier.
        self.apply_editing(cx);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.opening = Some(dysflow::tr!(
            en = "Opening {}…",
            fr = "Ouverture de {}…",
            name
        ));
        cx.notify();
        let session = Arc::clone(&self.session);
        self._opening = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { open_path(&session, &path) })
                .await;
            let _ = this.update(cx, |this, cx| this.opened(result, cx));
        });
    }

    /// Lit le presse-papiers et l'ouvre, sur l'exécuteur d'arrière-plan.
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        self.paste_then(false, cx);
    }

    /// Ouvre `markdown` (venu de `source`) et le lit aussitôt. Une
    /// modification en cours s'applique d'abord : sans quoi le nouveau
    /// document la ferait oublier (`sync`).
    pub fn read_text(&mut self, markdown: String, source: &str, cx: &mut Context<Self>) {
        self.apply_editing(cx);
        self.session.send(Request::OpenText {
            markdown,
            source: source.into(),
        });
        self.session.send(Request::Command(Command::Play));
    }

    /// « Lire la sélection » sans sélection : le presse-papiers s'ouvre et
    /// se lit aussitôt (`Command::Play`). Vide, le lecteur dit quoi faire
    /// (`nothing_text`) au lieu de « Le presse-papiers est vide ».
    pub fn read_clipboard_then(&mut self, cx: &mut Context<Self>) {
        self.paste_then(true, cx);
    }

    fn paste_then(&mut self, play: bool, cx: &mut Context<Self>) {
        self.apply_editing(cx);
        let session = Arc::clone(&self.session);
        let read = Arc::clone(&self.clipboard);
        self.opening =
            Some(dysflow::tr!("Reading the clipboard…", "Lecture du presse-papiers…").to_string());
        cx.notify();
        self._opening = cx.spawn(async move |this, cx| {
            let (result, empty) = cx
                .background_executor()
                .spawn(async move {
                    let mut empty = false;
                    let result = paste_with(&session, || {
                        let text = read();
                        empty = matches!(&text, Ok(t) if t.trim().is_empty());
                        text
                    });
                    if play && result.is_ok() {
                        session.send(Request::Command(Command::Play));
                    }
                    (result, empty)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if play && empty {
                    this.opened(Ok(()), cx);
                    this.say(nothing_text(), cx);
                } else {
                    this.opened(result, cx);
                }
            });
        });
    }

    fn opened(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.opening = None;
        self.error = result.err();
        cx.notify();
    }

    /// La boîte d'ouverture du système ; le fichier choisi s'ouvre.
    pub fn prompt_open(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(prompt_options());
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |this, cx| this.open(path, cx));
                }
            }
        })
        .detach();
    }

    /// Un message passager dans les lignes d'état (`MESSAGE`).
    pub fn say(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.message = Some(message.into());
        cx.notify();
        self._message = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MESSAGE).await;
            let _ = this.update(cx, |this, cx| {
                this.message = None;
                cx.notify();
            });
        });
    }

    /// ⌘C : la sélection quand la vue de lecture en aura une, sinon la
    /// phrase lue.
    fn copy(&mut self, cx: &mut Context<Self>) {
        let reading = self.reading.read(cx);
        let sentence = reading.snapshot().sentence;
        let text = reading
            .document()
            .blocks
            .iter()
            .flat_map(|b| &b.sentences)
            .find(|s| s.id == sentence)
            .map(|s| {
                s.words
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            });
        match text {
            Some(text) if !text.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.say(dysflow::tr!("Sentence copied", "Phrase copiée"), cx);
            }
            _ => self.say(dysflow::tr!("Nothing to copy", "Rien à copier"), cx),
        }
    }

    /// Échap : la saisie se valide, sinon l'aide, la recherche, le panneau
    /// ouvert (l'ordre de l'app Mac). Rien d'ouvert : Échap ne fait rien ;
    /// seul ⌘W (Ctrl+W ailleurs) ferme la fenêtre.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_pending {
            // `e` puis Échap avant la réponse : la demande s'annule, la voix
            // reprend comme avant ; rien d'autre ne se ferme.
            self.cancel_pending_edit(cx);
            return;
        }
        if self.editing() {
            self.finish_editing(true, window, cx);
        } else if self.help {
            self.help = false;
            cx.notify();
        } else if self.searching {
            self.close_search(window, cx);
        } else if self.panel.is_some() {
            self.close_contents(window, cx);
        }
    }

    /// / ou ⌘F : la barre s'ouvre (ou se retrouve) et le champ prend le
    /// focus, avec la requête déjà cherchée.
    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing() {
            self.finish_editing(true, window, cx);
        }
        if !self.reading.read(cx).snapshot().has_document {
            return;
        }
        self.searching = true;
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// La recherche s'annule, la barre se ferme, la lecture reprend les
    /// touches.
    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching {
            self.search.update(cx, |s, cx| s.cancel(window, cx));
            self.searching = false;
            cx.notify();
        }
        self.focus.focus(window, cx);
    }

    /// t : le sommaire s'ouvre, la liste prend le focus sur la section lue ;
    /// ouvert, il se ferme.
    fn toggle_contents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing() {
            self.finish_editing(true, window, cx);
        }
        if self.panel == Some(Panel::Contents) {
            self.close_contents(window, cx);
            return;
        }
        if !self.reading.read(cx).snapshot().has_document {
            return;
        }
        self.panel = Some(Panel::Contents);
        let reading = self.reading.clone();
        self.sync(&reading, window, cx);
        self.contents.update(cx, |c, cx| c.focus(window, cx));
        cx.notify();
    }

    fn close_contents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Some(Panel::Contents) {
            self.panel = None;
            cx.notify();
        }
        self.focus.focus(window, cx);
    }

    /// e ou le bouton « Modifier » : la lecture se met en pause, le texte
    /// ouvert est demandé au lecteur (sur l'exécuteur d'arrière-plan), puis
    /// l'éditeur s'ouvre dessus avec le focus. La recherche et l'aide se
    /// ferment, comme dans l'app Mac.
    pub fn begin_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snapshot = self.reading.read(cx).snapshot().clone();
        if self.editing() || self.edit_pending || !snapshot.has_document {
            return;
        }
        // L'instantané publié, plus frais que celui de la vue (sondée moins
        // souvent à l'arrêt). La pause part toujours : le lecteur l'ignore
        // sans lecture en cours.
        let resume = self.session.snapshot().playing;
        self.session.send(Request::Command(Command::Pause));
        if self.searching {
            self.close_search(window, cx);
        }
        self.help = false;
        let font = self.reading.read(cx).editor_font();
        let session = Arc::clone(&self.session);
        self.edit_pending = true;
        self.edit_resume = resume;
        self._editing = cx.spawn_in(window, async move |this, cx| {
            let draft = cx
                .background_executor()
                .spawn(async move { ask_draft(&session) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.edit_pending = false;
                // La révision est celle que le lecteur a donnée avec le
                // texte, pas celle d'un instantané (en retard juste après un
                // collage). Sans texte, ou un document plus récent déjà
                // publié : rien ne s'ouvre ; la voix reprend si elle lisait.
                let published = this.session.snapshot().revision;
                let Some(draft) = draft.filter(|d| d.revision >= published) else {
                    if resume {
                        play_if_paused(&this.session);
                    }
                    return;
                };
                // L'éditeur prend la place des réglages : l'écrou de
                // l'en-tête ne les montre plus ouverts.
                this.panel = Some(Panel::Edit);
                this.editor
                    .update(cx, |e, cx| e.begin(draft, resume, font, window, cx));
                cx.notify();
            });
        });
        cx.notify();
    }

    /// Échap avant la réponse de `ask_draft` : la question est oubliée (sa
    /// tâche abandonnée, l'éditeur ne s'ouvrira pas) et la voix reprend si
    /// elle lisait.
    fn cancel_pending_edit(&mut self, cx: &mut Context<Self>) {
        if !self.edit_pending {
            return;
        }
        self.edit_pending = false;
        self._editing = Task::ready(());
        if std::mem::take(&mut self.edit_resume) {
            play_if_paused(&self.session);
        }
        cx.notify();
    }

    /// Échap, ⌘↩, « Terminé » : la modification s'applique, l'éditeur se
    /// ferme, la lecture reprend les touches. `resume` faux : la voix reste
    /// en pause.
    fn finish_editing(&mut self, resume: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing() {
            return;
        }
        let sentence = self.session.snapshot().sentence;
        let outcome = self
            .editor
            .update(cx, |e, cx| e.finish(sentence, resume, cx));
        self.panel = None;
        match outcome {
            Outcome::Reopened => self.say(dysflow::tr!("Text edited", "Texte modifié"), cx),
            Outcome::KeptEmpty => self.say(
                dysflow::tr!(
                    "Empty text: the document is kept",
                    "Texte vide : le document est gardé"
                ),
                cx,
            ),
            Outcome::Unchanged => {}
        }
        self.reading.update(cx, |r, cx| r.follow(cx));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// La modification s'applique sans fenêtre à portée (ouverture d'un
    /// fichier, collage) ; le focus revient à la lecture au prochain rendu.
    fn apply_editing(&mut self, cx: &mut Context<Self>) {
        if !self.editing() {
            return;
        }
        let sentence = self.session.snapshot().sentence;
        self.editor
            .update(cx, |e, cx| e.finish(sentence, false, cx));
        self.panel = None;
        self.refocus = true;
        cx.notify();
    }

    /// « Annuler » : la modification s'oublie, la voix repart si elle lisait.
    fn cancel_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing() {
            return;
        }
        self.editor.update(cx, |e, _| e.cancel());
        self.panel = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// ⌘W : la lecture s'arrête, la position s'écrit (la requête part ;
    /// la sortie de l'app l'attend, voir `remember_position_on_quit`), la
    /// fenêtre se ferme, et celle des réglages avec elle (comme dans
    /// `on_window_should_close`, que `remove_window` ne passe pas).
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings_window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        self.session.send(Request::Command(Command::Pause));
        let _ = self.session.remember_position();
        window.remove_window();
    }

    fn perform(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Reader(command) => {
                let navigates = !matches!(command, Command::ChangeSpeed(_));
                self.session.send(Request::Command(command));
                if navigates {
                    // Une commande de lecture ramène la vue sur la ligne lue.
                    self.reading.update(cx, |r, cx| r.follow(cx));
                }
            }
            Action::Line(delta) => self.reading.update(cx, |r, cx| r.line(delta, cx)),
            Action::Follow => self.reading.update(cx, |r, cx| r.follow(cx)),
            Action::Escape => self.escape(window, cx),
            Action::Close => self.close(window, cx),
            Action::Copy => self.copy(cx),
            Action::Paste => self.paste(cx),
            Action::OpenFile => self.prompt_open(cx),
            Action::ShowHelp => {
                self.help = !self.help;
                cx.notify();
            }
            Action::OpenSearch => self.open_search(window, cx),
            Action::ToggleContents => self.toggle_contents(window, cx),
            Action::Edit => self.begin_editing(window, cx),
            Action::OpenSettings => self.open_settings(window, cx),
            // L'icône se retire à la sortie (`AppShell`, `on_app_quit`).
            Action::Quit => cx.quit(),
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let focused = window.focused(cx);
        let in_search = self.searching && self.search.read(cx).focus_handle(cx).is_focused(window);
        let in_contents = self.panel == Some(Panel::Contents)
            && self.contents.read(cx).focus_handle(cx).is_focused(window);
        // Le texte, ou un bouton de la barre de l'éditeur (Annuler, Terminé).
        let in_editor = self.editing() && self.editor.read(cx).contains_focus(window, cx);
        // « Réessayer » focalisé ne rend pas les touches du lecteur muettes :
        // il ne garde qu'Entrée et Espace, qui le pressent.
        let on_retry = self.retry_focus.is_focused(window);
        // Le volume ou la sortie audio, atteints par Tab : de même.
        let on_bar = self.bar.read(cx).trigger_focused(window);
        // Un menu ouvert (vitesse) garde ses touches.
        if !in_search
            && !in_contents
            && !in_editor
            && !on_retry
            && !on_bar
            && focused.is_some_and(|f| f != self.focus)
        {
            return;
        }
        if (on_retry || on_bar)
            && matches!(event.keystroke.key.as_str(), "enter" | "space")
            && !event.keystroke.modifiers.modified()
        {
            return;
        }
        // Échap sur le volume ou la sortie : les touches reviennent à la
        // lecture, rien d'autre.
        if on_bar && event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.focus.focus(window, cx);
            return;
        }
        let Some(found) = action(&key_press(&event.keystroke), command_modifier()) else {
            return;
        };
        if in_search || in_editor {
            // Le champ garde ses lettres, ses signes (/ ? + -), Espace, ses
            // flèches, ⌘C, ⌘V ; Échap y est pris par la barre (ou par
            // l'éditeur, qui valide), Entrée va à la ligne. Seules les
            // commandes de la fenêtre passent, et seulement avec la touche
            // de commande (/ sans elle s'écrit : « et/ou »).
            let m = event.keystroke.modifiers;
            let with_command = match command_modifier() {
                Modifier::Command => m.platform,
                Modifier::Control => m.control,
            };
            if !with_command
                || !matches!(
                    found,
                    Action::Close
                        | Action::OpenFile
                        | Action::OpenSearch
                        | Action::OpenSettings
                        | Action::Quit
                )
            {
                return;
            }
        } else if in_contents && matches!(found, Action::Escape | Action::Line(_)) {
            // La liste a déjà pris Échap (elle ferme le sommaire) et ↑ ↓.
            return;
        }
        // Une touche tenue répète la navigation, pas l'ouverture ni la
        // fermeture.
        let repeats = matches!(found, Action::Reader(_) | Action::Line(_));
        if event.is_held && !repeats {
            cx.stop_propagation();
            return;
        }
        cx.stop_propagation();
        self.perform(found, window, cx);
    }

    /// Le nouvel état publié : la barre, le titre de la fenêtre et le fil
    /// d'Ariane de l'en-tête.
    fn sync(&mut self, reading: &Entity<ReadingView>, window: &mut Window, cx: &mut Context<Self>) {
        let (snapshot, document, title, breadcrumb) = {
            let r = reading.read(cx);
            let breadcrumb = if r.snapshot().has_document {
                frame::breadcrumb(r.document(), r.snapshot().section)
            } else {
                String::new()
            };
            (
                r.snapshot().clone(),
                Arc::clone(r.document()),
                r.document().title.clone(),
                breadcrumb,
            )
        };
        self.breadcrumb = breadcrumb;
        self.bar
            .update(cx, |bar, cx| bar.receive(&snapshot, &document, cx));
        self.search.update(cx, |s, cx| s.receive(&snapshot, cx));
        if self.settings_window.get().is_some() {
            self.settings
                .update(cx, |page, cx| page.receive(&snapshot, cx));
        }
        // Plus récent seulement : l'instantané de la vue peut être en retard
        // sur la révision du texte modifié (un collage juste avant `e`).
        if self.editing() && snapshot.revision > self.editor.read(cx).revision() {
            // Un autre document est arrivé : le texte modifié ne vaut plus,
            // il s'oublie (rien ne part au lecteur).
            self.panel = None;
            self.focus.focus(window, cx);
        }
        if self.refocus && !self.editing() {
            self.refocus = false;
            self.focus.focus(window, cx);
        }
        if self.panel == Some(Panel::Contents) {
            let document = Arc::clone(reading.read(cx).document());
            self.contents.update(cx, |c, cx| {
                c.receive(&document, snapshot.section, window, cx)
            });
        }
        if title != self.title {
            let shown = if title.is_empty() {
                "Dysflow".to_string()
            } else {
                format!("{title} — Dysflow")
            };
            window.set_window_title(&shown);
            self.title = title;
        }
        cx.notify();
    }

    /// L'en-tête (`ReaderView.swift:96-200`) : la marque, le fil d'Ariane, la
    /// recherche quand elle est ouverte, les quatre boutons titrés (Coller,
    /// Sommaire, Rechercher, Modifier), puis Réglages et, sur le Mac,
    /// Réduire et Fermer, en icônes seules, groupés à droite comme sur le
    /// Mac. Ouvrir un fichier (⌘O) et l'aide (?) n'y ont pas de bouton,
    /// comme sur le Mac : ils passent par le clavier. Le `TitleBar` de
    /// gpui-component tient le déplacement de la fenêtre ; sous Windows et
    /// Linux, il dessine aussi Réduire, Agrandir et Fermer (alors pas les
    /// nôtres). Trop étroit (`frame::header_compact`), les boutons perdent
    /// leurs intitulés et le titre se coupe.
    fn header(
        &self,
        has_document: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = theme::colors(cx);
        let mac = cfg!(target_os = "macos");
        let caption = caption_buttons(window);
        let paddings = gpui_component::window_paddings(window);
        let width = f32::from(window.viewport_size().width - paddings.left - paddings.right);
        let compact = frame::header_compact(frame::header_width(width, caption), self.searching);
        // Les boutons du système prennent 102 de plus : étroit, la marque
        // part et les groupes se serrent, pour que rien ne sorte.
        let tight = compact && caption;
        let title = if self.breadcrumb.is_empty() {
            "Dysflow".to_string()
        } else {
            self.breadcrumb.clone()
        };
        let paste = kit::header_button(
            "paste",
            kit::PASTE_ICON,
            dysflow::tr!("Paste", "Coller").into(),
            compact,
            false,
            cx,
        )
        .tooltip(format!(
            "{} ({})",
            dysflow::tr!("Read the clipboard", "Lire le presse-papiers"),
            inputs::command_label("v")
        ))
        .on_click(cx.listener(|this, _, _, cx| this.paste(cx)));
        let contents = kit::header_button(
            "header-contents",
            kit::CONTENTS_ICON,
            dysflow::tr!("Contents", "Sommaire").into(),
            compact,
            self.panel == Some(Panel::Contents),
            cx,
        )
        .tooltip(format!("{} (t)", dysflow::tr!("Contents", "Sommaire")))
        .enabled(has_document)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_contents(window, cx)));
        let search = kit::header_button(
            "header-search",
            kit::SEARCH_ICON,
            dysflow::tr!("Search", "Rechercher").into(),
            compact,
            self.searching,
            cx,
        )
        .tooltip(format!(
            "{} (/ {} {})",
            dysflow::tr!("Search", "Rechercher"),
            dysflow::tr!("or", "ou"),
            inputs::command_label("f")
        ))
        .enabled(has_document)
        .on_click(cx.listener(|this, _, window, cx| this.open_search(window, cx)));
        let edit = kit::header_button(
            "header-edit",
            kit::EDIT_ICON,
            dysflow::tr!("Edit", "Modifier").into(),
            compact,
            self.editing(),
            cx,
        )
        .tooltip(format!(
            "{} (e)",
            dysflow::tr!("Edit the text", "Modifier le texte")
        ))
        .enabled(has_document)
        .on_click(cx.listener(|this, _, window, cx| {
            if this.editing() {
                this.finish_editing(true, window, cx);
            } else {
                this.begin_editing(window, cx);
            }
        }));
        // Une icône seule : son nom pour un lecteur d'écran (l'infobulle
        // n'en est que la description).
        let settings = kit::glyph_button("settings", "gearshape", false, cx)
            .accessibility_label(dysflow::tr!("Settings", "Réglages"))
            .tooltip(format!(
                "{} ({})",
                dysflow::tr!("Settings", "Réglages"),
                inputs::command_label(",")
            ))
            .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)));
        // Réduire et Fermer : sur le Mac, où les feux sont masqués
        // (`MainWindow::build`) ; ailleurs, la barre du système les a.
        let window_buttons = (mac && !caption).then(|| {
            let minimize = kit::glyph_button("minimize", "minus", false, cx)
                .accessibility_label(dysflow::tr!("Minimize to Dock", "Réduire dans le Dock"))
                .tooltip(dysflow::tr!(
                    "Minimize to the Dock, reading continues",
                    "Réduire dans le Dock, la lecture continue"
                ))
                .on_click(|_, window, _| window.minimize_window());
            let close = kit::glyph_button("close", "xmark", false, cx)
                .accessibility_label(dysflow::tr!("Close", "Fermer"))
                .tooltip(format!(
                    "{} ({})",
                    dysflow::tr!("Close, reading stops", "Fermer, la lecture s'arrête"),
                    inputs::command_label("w")
                ))
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
            [selector("minimize", minimize), selector("close", close)]
        });
        let row_gap = if tight { 0.0 } else { 4.0 };
        // Hors du flux : la rangée du `TitleBar` (qui ne rétrécit pas) prend
        // ainsi la largeur de la fenêtre, et non celle du titre entier ; le
        // titre peut se couper.
        let row = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            // `HStack(spacing: 4)` : entre tous les éléments de la rangée.
            .gap(px(row_gap))
            .overflow_hidden()
            .text_size(px(13.0))
            .text_color(p.chrome())
            .when(!tight, |row| {
                row.child(
                    gpui::svg()
                        .path("icons/dysflow-mark-small.svg")
                        .flex_none()
                        .size(px(16.0))
                        .mr(px(4.0))
                        .text_color(p.past()),
                )
            })
            .child(
                // Le titre prend la place qui reste (l'espace souple, au
                // moins 8) : il se coupe avant que le champ de recherche ou
                // les boutons ne perdent la leur. GPUI ne coupe qu'en fin de
                // ligne.
                div()
                    .debug_selector(|| "breadcrumb".to_string())
                    .flex_1()
                    .min_w(px(0.0))
                    .mr(px(8.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text())
                    .child(title),
            )
            .when(self.searching, |row| {
                // Le champ est dans la barre de titre : il en cache la zone
                // de déplacement, comme les boutons.
                row.child(
                    kit::in_title_bar(self.search.clone())
                        .flex_shrink(1.0)
                        .min_w(px(0.0))
                        .overflow_hidden(),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    // `HStack(spacing: 6)` entre les quatre boutons titrés.
                    .gap(px(if tight { 0.0 } else { 6.0 }))
                    .child(selector("paste", paste))
                    .child(selector("header-contents", contents))
                    .child(selector("header-search", search))
                    .child(selector("header-edit", edit)),
            )
            .child(selector("settings", settings))
            .children(window_buttons.into_iter().flatten());
        gpui_component::TitleBar::new()
            .h(px(HEADER_TOP + kit::TARGET + STACK_GAP))
            .pt(px(HEADER_TOP))
            .pb(px(STACK_GAP))
            // Sans fond : celui du lecteur, arrondi comme le cadre, passe
            // dessous. Un fond ici, plein cadre, débordait du filet dans
            // les coins du haut (ses rayons ne sont pas ceux du cadre).
            .bg(gpui::transparent_black())
            .border_b_0()
            .rounded_none()
            .map(|bar| {
                if mac {
                    // Sans feux (masqués), la rangée a la marge du lecteur
                    // des deux côtés.
                    bar.pl(px(PANEL_PAD)).pr(px(PANEL_PAD))
                } else {
                    // Les boutons du système, quand ils y sont, touchent le
                    // bord.
                    bar.pl(px(PANEL_PAD))
                        .pr(px(if caption { 0.0 } else { PANEL_PAD }))
                }
            })
            .child(row)
    }

    /// Sans document : la marque, puis une ligne, comme le lecteur vide de
    /// l'app Mac (`ReaderView.swift:76-91`).
    fn invitation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::colors(cx);
        div()
            .debug_selector(|| "invitation".to_string())
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                div()
                    .debug_selector(|| "invitation-mark".to_string())
                    .flex_none()
                    .size(px(28.0))
                    .child(
                        gpui::svg()
                            .path("icons/dysflow-mark.svg")
                            .size_full()
                            .text_color(p.past()),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "invitation-line".to_string())
                    .text_size(px(13.0))
                    // La ligne de SF Pro à 13 sur le Mac.
                    .line_height(px(16.0))
                    .text_color(p.chrome())
                    .child(dysflow::tr!(
                        en = "Paste some text ({}) or drop in a file",
                        fr = "Collez un texte ({}) ou déposez un fichier",
                        inputs::command_label("v")
                    )),
            )
    }

    /// Les lignes d'état sous la barre (`ReaderView.swift:31-42`) : le
    /// message (sa hauteur toujours réservée), le modèle qui lit, puis la
    /// voix quand elle n'est pas prête.
    fn status_lines(
        &self,
        snapshot: &Snapshot,
        p: &theme::Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let line = self.status_line_with(snapshot, |_| None);
        let failing = self.error.is_some() && self.message.is_none();
        let (model, fallback) = model_line(snapshot);
        let voice = self.voice_status(snapshot);
        let one_line = || {
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            // `VStack(spacing: 6)`, `ReaderView.swift:31`.
            .gap(px(6.0))
            .px(px(4.0))
            .text_color(p.chrome())
            .child(
                div()
                    .debug_selector(|| "status-message".to_string())
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(16.0))
                    .text_size(px(13.0))
                    .when(failing, |this| {
                        this.text_color(p.error()).child(
                            gpui_component::Icon::new(IconName::TriangleAlert)
                                .with_size(px(14.0))
                                .text_color(p.error()),
                        )
                    })
                    .child(one_line().child(line)),
            )
            .child(
                one_line()
                    .debug_selector(|| "status-model".to_string())
                    .text_size(px(11.0))
                    // La hauteur d'une ligne de SF Pro à 11 sur le Mac.
                    .line_height(px(14.0))
                    .when(fallback, |this| {
                        this.font_weight(FontWeight::SEMIBOLD).text_color(p.error())
                    })
                    .child(model),
            )
            .when_some(voice, |this, voice| {
                let retry = voice.can_retry();
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(12.0))
                        .when_some(voice.fraction(), |this, fraction| {
                            // L'avancement de l'installation : la piste, la
                            // part faite à l'accent.
                            this.child(
                                div()
                                    .debug_selector(|| "voice-progress".to_string())
                                    .flex_none()
                                    .w(px(100.0))
                                    .h(px(4.0))
                                    .rounded_full()
                                    .bg(p.track())
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(p.accent())
                                            .w(px(100.0 * fraction.clamp(0.0, 1.0))),
                                    ),
                            )
                        })
                        .child(one_line().child(voice.message()))
                        .when(retry, |this| {
                            this.child(
                                div().debug_selector(|| "voice-retry".to_string()).child(
                                    kit::bar_button("voice-retry", false, cx)
                                        .label(retry_label())
                                        // Tab l'atteint, comme le volume et
                                        // la sortie audio de la barre.
                                        .tab_stop(true)
                                        .track_focus(&self.retry_focus)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.retry_voice(cx);
                                            // Le bouton disparaît : les touches
                                            // reviennent à la lecture.
                                            this.focus.focus(window, cx);
                                        })),
                                ),
                            )
                        }),
                )
            })
    }
}

/// Un bouton de l'en-tête, que les essais retrouvent par son nom
/// (`debug_bounds`) ; dans la barre de titre, il en cache la zone de
/// déplacement (`kit::in_title_bar`).
fn selector(id: &'static str, button: impl IntoElement) -> impl IntoElement {
    kit::in_title_bar(button).debug_selector(move || id.to_string())
}

/// La barre de titre dessine Réduire, Agrandir et Fermer : toujours sous
/// Windows, sous Linux quand la fenêtre est décorée par le client
/// (`gpui_component::TitleBar`).
fn caption_buttons(window: &Window) -> bool {
    cfg!(target_os = "windows")
        || (cfg!(target_os = "linux")
            && matches!(window.window_decorations(), Decorations::Client { .. }))
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::colors(cx);
        self.renders += 1;
        // À côté du sommaire, le texte commence à 29 de la carte, comme sur
        // le Mac (20 d'écart + le bord de 9 de la vue de texte).
        let lead = if self.panel == Some(Panel::Contents) {
            crate::reading::CONTENTS_LEAD
        } else {
            crate::reading::SIDE
        };
        self.reading.update(cx, |r, cx| r.set_lead(lead, cx));
        let snapshot = self.reading.read(cx).snapshot().clone();
        let has_document = snapshot.has_document;
        let reading = div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            // Un clic dans la page rend les touches à la lecture.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.focus.focus(window, cx)),
            )
            .child(self.reading.clone())
            .when(!has_document && self.opening.is_none(), |this| {
                this.child(self.invitation(cx))
            });
        // La pile du lecteur (`ReaderView.swift:11`, `PanelContent.swift`) :
        // l'en-tête et son filet, le corps, la barre, les lignes d'état.
        div()
            .id("fenetre")
            .track_focus(&self.focus)
            .key_context("Dysflow")
            .on_key_down(cx.listener(Self::key_down))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                // Un seul document à la fois : le premier fichier déposé.
                if let Some(path) = paths.paths().first() {
                    this.open(path.clone(), cx);
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .pb(px(BOTTOM_PAD))
            .bg(p.background())
            .text_color(p.text())
            // Sur le Mac, la fenêtre est transparente : le lecteur est un
            // rectangle arrondi, cerné d'un filet. Ailleurs, les coins sont
            // ceux du cadre : arrondis sous Linux décoré par le client
            // (`window_border`), nuls sinon. Les masques de GPUI sont
            // rectangulaires : le fond doit suivre lui-même ces arrondis.
            .map(|this| {
                if cfg!(target_os = "macos") {
                    this.relative().rounded(px(PANEL_RADIUS))
                } else {
                    let r = gpui_component::window_corner_radii(window, cx);
                    this.rounded_tl(r.top_left)
                        .rounded_tr(r.top_right)
                        .rounded_bl(r.bottom_left)
                        .rounded_br(r.bottom_right)
                }
            })
            .child(self.header(has_document, window, cx))
            .child(
                div()
                    .flex_none()
                    .h(px(1.0))
                    .mx(px(PANEL_PAD))
                    .bg(p.border()),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .mt(px(STACK_GAP))
                    // Le sommaire, une carte posée à gauche du texte, dans
                    // la marge du panneau (`ReaderView.swift:16-19`). Le
                    // cadre du texte commence à son bord, sans le chevaucher :
                    // la carte garde ses clics et sa molette. Sa marge à lui
                    // (`reading::CONTENTS_LEAD`) met le texte à 29 de la
                    // carte, comme sur le Mac (20 + 9).
                    .when(self.panel == Some(Panel::Contents), |this| {
                        this.child(
                            div()
                                .flex_none()
                                .ml(px(PANEL_PAD))
                                .child(self.contents.clone()),
                        )
                    })
                    .when(self.editing(), |this| this.child(self.editor.clone()))
                    .when(!self.editing(), |this| this.child(reading)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(6.0))
                    .px(px(PANEL_PAD))
                    .mt(px(STACK_GAP))
                    // En édition, la barre de lecture disparaît ; les lignes
                    // d'état restent (`ReaderView.swift:32-34`).
                    .when(!self.editing(), |this| {
                        this.child(
                            div()
                                // Un clic à côté des boutons rend aussi les
                                // touches à la lecture.
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| this.focus.focus(window, cx)),
                                )
                                .child(self.bar.clone()),
                        )
                    })
                    .child(self.status_lines(&snapshot, p, cx)),
            )
            // Le filet du cadre, par-dessus le contenu (`strokeBorder`,
            // `PanelContent.swift:26-31`) : il ne le pousse pas d'un point
            // vers l'intérieur. Sans écouteur, il ne prend aucun clic.
            .when(cfg!(target_os = "macos"), |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(PANEL_RADIUS))
                        .border_1()
                        .border_color(p.border()),
                )
            })
            // L'aide, sans voile, sur tout le lecteur à 16 de ses bords
            // (`PanelContent.swift`, `.overlay`) : hors de la carte, rien ne
            // prend le clic, il va dessous.
            .when(self.help, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(px(16.0))
                        .child(help::card(command_modifier(), p)),
                )
            })
    }
}
