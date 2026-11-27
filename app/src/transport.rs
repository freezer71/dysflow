//! La barre de lecture du mode moyen, reprise du lecteur Mac (`ReaderBar`,
//! `ReaderView.swift:204-246`), une pilule posée sous la page :
//!
//! ```text
//! ⏮ ▶ ⏭  ━━━━━━━━━╸──┃────────  0:56 / ~2:56  1,1×  🔊  🎧
//! ```
//!
//! Le transport (phrase précédente, lecture ou pause, phrase suivante), des
//! boutons de barre ordinaires ; la frise (`timeline::Timeline`), avec les
//! repères de section, sur toute la place qui reste ; le temps écoulé et la
//! durée estimée ; la vitesse (un menu des vitesses usuelles) ; le volume,
//! un curseur dans une bulle ; la sortie audio, un menu. Pictogrammes de
//! 16 sur des cibles de 32 ; chiffres à chasse fixe (`tnum` de la police
//! du système). Sans document, le transport est désactivé (à 40 %, pas
//! caché) et la frise ne répond pas ; le reste marche, comme sur le Mac.
//!
//! Aucun contrôle ne prend le focus au clic : un clic laisse les touches à
//! la vue de lecture (sinon Espace rappuierait le bouton au lieu de lire).
//! Le volume et la sortie audio, qui n'ont pas de touche, s'atteignent par
//! Tab : Entrée ou Espace les ouvrent ; dans la bulle, ← → (ou ↓ ↑) règlent
//! le volume de 5 %, Tab mène à « Couper le son » ; Échap referme. Fermés,
//! la bulle et le menu rendent les touches à la lecture.
//!
//! La liste des sorties audio vient d'une source posée par `run`
//! (`set_output_source`) ; les essais n'en posent pas, ou une à eux : aucun
//! n'énumère les vrais appareils.

use std::sync::Arc;
use std::time::Instant;

use dysflow::reader::command::Command;
use dysflow::reader::handle::Request;
use dysflow::reader::settings::SettingsPatch;
use dysflow::reader::view::{DocView, Snapshot};
use gpui::{
    div, prelude::*, px, Anchor, Context, FocusHandle, FontWeight, IntoElement, KeyDownEvent, Role,
    SharedString, Task, Window,
};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::popover::Popover;
use gpui_component::FocusTrapElement;

use crate::kit::{self, BarButton};
use crate::session::Session;
use crate::theme;
use crate::timeline::{section_marks, Timeline};

/// Les vitesses du menu, comme l'app Mac.
pub const SPEEDS: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];

/// Le volume de l'app, indépendant de celui du système : 0 à 200 %
/// (`VolumeFormat`, `BarControls.swift:204-222`).
pub const VOLUME_MAX: f32 = 2.0;
/// Le pas du volume : 5 %.
pub const VOLUME_STEP: f32 = 0.05;

/// La largeur du curseur du volume, et le diamètre de son pouce.
const VOLUME_WIDTH: f32 = 180.0;
const VOLUME_KNOB: f32 = 14.0;
/// La place du pourcentage, qui ne fait pas bouger la bulle.
const VOLUME_TEXT: f32 = 44.0;
/// La largeur minimale de la frise.
const TIMELINE_MIN: f32 = 80.0;

/// La sortie qui s'entend : la liste des appareils de sortie, par leur nom.
pub type OutputSource = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// Le temps, à la seconde : « 2:05 », « –:–– » tant qu'il n'est pas connu.
pub fn time(seconds: Option<f64>) -> String {
    match seconds {
        Some(s) if s.is_finite() => {
            let t = s.max(0.0).round() as u64;
            format!("{}:{:02}", t / 60, t % 60)
        }
        _ => "–:––".to_string(),
    }
}

/// Le temps restant estimé : « -2:00 », « –:–– » tant que la durée n'est
/// pas connue.
pub fn remaining(elapsed: Option<f64>, total: Option<f64>) -> String {
    match (elapsed, total) {
        (Some(e), Some(t)) if e.is_finite() && t.is_finite() => {
            format!("-{}", time(Some((t - e).max(0.0))))
        }
        _ => time(None),
    }
}

/// La vitesse : deux décimales au plus, sans zéro inutile, avec la virgule
/// en français (« 1× », « 1,25× », « 1,1× »).
pub fn speed(value: f32) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let mut text = format!("{rounded:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if dysflow::i18n::ui_lang() == dysflow::i18n::UiLang::Fr {
        text = text.replace('.', ",");
    }
    format!("{text}×")
}

/// Lecture possible : dès qu'un document est ouvert, quelle que soit la
/// voix. Celle de repli (Kokoro pas encore installé, ou en échec) lit tout
/// de suite : on n'attend pas la fin d'un téléchargement pour lire.
pub fn can_play(s: &Snapshot) -> bool {
    s.has_document
}

/// La phrase sous une part de la frise (0 à 1) ; `None` sans phrase.
pub fn sentence_at(fraction: f32, sentence_count: usize) -> Option<usize> {
    if sentence_count == 0 || !fraction.is_finite() {
        return None;
    }
    let f = fraction.clamp(0.0, 1.0);
    Some(((f * sentence_count as f32) as usize).min(sentence_count - 1))
}

/// Le temps écoulé et la durée estimée : « 0:56 / ~2:56 »
/// (`ReaderView.swift:225`).
pub fn elapsed_total(elapsed: Option<f64>, total: Option<f64>) -> String {
    format!("{} / ~{}", time(elapsed), time(total))
}

/// Le volume sous le pointeur, au pas de 5 %, borné à 0…200 %
/// (`BarControls.swift:208-222`).
pub fn volume_at(x: f32, width: f32) -> f32 {
    if width <= 0.0 || !width.is_finite() || !x.is_finite() {
        return 0.0;
    }
    volume_snapped((x / width).clamp(0.0, 1.0) * VOLUME_MAX)
}

/// Un volume au pas de 5 %, borné à 0…200 % (`VolumeFormat.snapped`).
pub fn volume_snapped(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    ((v / VOLUME_STEP).round() * VOLUME_STEP).clamp(0.0, VOLUME_MAX)
}

/// Le pas d'une touche sur le curseur du volume : ← et ↓ baissent, → et ↑
/// montent (`accessibilityAdjustableAction`, `BarControls.swift:356-361`).
pub fn volume_key_step(key: &str) -> Option<f32> {
    match key {
        "left" | "down" => Some(-VOLUME_STEP),
        "right" | "up" => Some(VOLUME_STEP),
        _ => None,
    }
}

/// Le volume en pour cent : « 85 % ».
pub fn volume_text(v: f32) -> String {
    dysflow::tr!(en = "{}%", fr = "{} %", (v * 100.0).round() as i32)
}

/// Le haut-parleur (`speaker.wave.3` à valeur variable,
/// `BarControls.swift:231-236`) : ses ondes s'allument selon le volume,
/// toutes dès 100 % ; barré (`speaker.slash`) quand on n'entend rien. Le
/// nom d'un dessin de l'app (`kit::icon_path`).
pub fn volume_icon(volume: f32, muted: bool) -> &'static str {
    if muted || volume <= 0.0 {
        return "speaker-slash";
    }
    let level = volume.min(1.0);
    if level > 2.0 / 3.0 {
        "speaker-wave-3"
    } else if level > 1.0 / 3.0 {
        "speaker-wave-2"
    } else {
        "speaker-wave-1"
    }
}

/// Un choix du menu des sorties audio.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputChoice {
    pub title: String,
    /// Le nom de la sortie ; vide : celle du système.
    pub value: String,
}

/// « Sortie du système » en tête, les sorties branchées ensuite ; une sortie
/// choisie mais débranchée reste listée, et le dit
/// (`AudioOutput.swift:16-23`).
pub fn output_choices(devices: &[String], chosen: &str) -> Vec<OutputChoice> {
    let mut list = vec![OutputChoice {
        title: dysflow::tr!("System output", "Sortie du système").into(),
        value: String::new(),
    }];
    list.extend(devices.iter().map(|d| OutputChoice {
        title: d.clone(),
        value: d.clone(),
    }));
    if !chosen.is_empty() && !devices.iter().any(|d| d == chosen) {
        list.push(OutputChoice {
            title: dysflow::tr!(en = "{} (disconnected)", fr = "{} (débranchée)", chosen),
            value: chosen.to_string(),
        });
    }
    list
}

/// L'icône de la sortie choisie : des écouteurs, sinon une sortie diffusée,
/// jamais un haut-parleur (c'est celle du volume, sa voisine)
/// (`AudioOutput.swift:40-44`).
pub fn output_icon(chosen: &str) -> &'static str {
    let name = chosen.to_lowercase();
    let worn = [
        "airpods",
        "casque",
        "écouteur",
        "ecouteur",
        "headphone",
        "buds",
        "beats",
    ];
    if worn.iter().any(|w| name.contains(w)) {
        "headphones"
    } else {
        "airplay-audio"
    }
}

/// L'identifiant d'un choix de sortie, pour les essais : `output-Casque`,
/// `output-system` pour celle du système.
fn output_id(value: &str) -> String {
    if value.is_empty() {
        "output-system".to_string()
    } else {
        format!("output-{value}")
    }
}

/// La largeur du menu de la sortie audio : le symbole et la marge d'un
/// menu sans bord du Mac, sans la cible minimale de 32.
const OUTPUT_WIDTH: f32 = 21.0;

/// Ce que la barre dit à la fenêtre.
#[derive(Debug, Clone, PartialEq)]
pub enum BarEvent {
    /// Un réglage de la barre (volume, sortie) n'a pas pu s'écrire : le
    /// message, pour les lignes d'état.
    NotSaved(String),
}

/// Un réglage de la barre en cours d'enregistrement.
enum Saving {
    Volume(f32),
    /// La sortie choisie, et celle d'avant, où revenir en cas de refus.
    Output {
        value: String,
        previous: String,
    },
}

pub struct ReaderBar {
    session: Arc<Session>,
    /// Où rendre le focus après un geste sur un menu.
    focus: FocusHandle,
    /// Le volume et la sortie audio, des arrêts de Tab ; le curseur et
    /// « Couper le son » dans la bulle.
    volume_focus: FocusHandle,
    output_focus: FocusHandle,
    slider_focus: FocusHandle,
    mute_focus: FocusHandle,
    bubble_focus: FocusHandle,
    snapshot: Snapshot,
    sentence_count: usize,
    /// Les repères de section de la frise.
    marks: Vec<f32>,
    /// La liste des sorties audio ; sans source, vide.
    output_source: Option<OutputSource>,
    outputs: Vec<String>,
    /// La sortie enregistrée (vide : celle du système).
    output_device: String,
    _outputs: Task<()>,
    /// La bulle du volume est ouverte : son bouton reste choisi.
    volume_open: bool,
    /// Le volume du geste, gardé jusqu'à ce que le lecteur le rende : le
    /// curseur ne revient pas en arrière entre-temps.
    volume_held: Option<f32>,
}

impl ReaderBar {
    pub fn new(
        session: Arc<Session>,
        focus: FocusHandle,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ReaderBar {
            session,
            focus,
            volume_focus: cx.focus_handle().tab_stop(true),
            output_focus: cx.focus_handle().tab_stop(true),
            slider_focus: cx.focus_handle().tab_stop(true),
            mute_focus: cx.focus_handle().tab_stop(true),
            bubble_focus: cx.focus_handle(),
            snapshot: Snapshot::default(),
            sentence_count: 0,
            marks: Vec::new(),
            output_source: None,
            outputs: Vec::new(),
            output_device: String::new(),
            _outputs: Task::ready(()),
            volume_open: false,
            volume_held: None,
        }
    }

    /// Le nouvel état du lecteur ; ne redessine que ce qui a changé.
    pub fn receive(&mut self, snapshot: &Snapshot, document: &DocView, cx: &mut Context<Self>) {
        let marks = section_marks(document);
        if *snapshot == self.snapshot
            && document.sentence_count == self.sentence_count
            && marks == self.marks
        {
            return;
        }
        // Le lecteur a rendu le volume du geste : il reprend la main.
        if self
            .volume_held
            .is_some_and(|held| (held - snapshot.volume).abs() < 0.001)
        {
            self.volume_held = None;
        }
        self.snapshot = snapshot.clone();
        self.sentence_count = document.sentence_count;
        self.marks = marks;
        cx.notify();
    }

    /// Pose la source des sorties audio (`run` : les vrais appareils), et
    /// relit la liste.
    pub fn set_output_source(&mut self, source: OutputSource, cx: &mut Context<Self>) {
        self.output_source = Some(source);
        self.refresh_outputs(cx);
    }

    /// Relit, sur l'exécuteur d'arrière-plan, les sorties audio et celle
    /// qui est enregistrée : à la pose de la source et à chaque activation
    /// de la fenêtre, jamais à intervalles.
    pub fn refresh_outputs(&mut self, cx: &mut Context<Self>) {
        let source = self.output_source.clone();
        let session = Arc::clone(&self.session);
        self._outputs = cx.spawn(async move |this, cx| {
            let (devices, chosen) = cx
                .background_executor()
                .spawn(async move {
                    let devices = source.map(|read| read()).unwrap_or_default();
                    (devices, session.settings().map(|s| s.output_device))
                })
                .await;
            let _ = this.update(cx, |bar, cx| {
                let chosen = chosen.unwrap_or_else(|| bar.output_device.clone());
                if bar.outputs != devices || bar.output_device != chosen {
                    bar.outputs = devices;
                    bar.output_device = chosen;
                    cx.notify();
                }
            });
        });
    }

    /// Choisit la sortie audio : la barre la montre tout de suite, et elle
    /// s'enregistre (`save`).
    pub fn choose_output(&mut self, value: String, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.output_device, value.clone());
        // Une relecture en cours rendrait l'ancienne sortie.
        self._outputs = Task::ready(());
        self.save(Saving::Output { value, previous }, cx);
        cx.notify();
    }

    /// Enregistre un réglage de la barre : la requête part au lecteur, sa
    /// réponse s'attend sur l'exécuteur d'arrière-plan, jamais sur le fil
    /// de l'interface. Un refus se dit (`BarEvent::NotSaved`, que la fenêtre
    /// montre dans ses lignes d'état) ; une sortie refusée revient à la
    /// précédente, comme sur le Mac (`ReaderModel.swift:332-359`).
    fn save(&mut self, saving: Saving, cx: &mut Context<Self>) {
        let patch = match &saving {
            Saving::Volume(v) => SettingsPatch {
                volume: Some(*v),
                ..Default::default()
            },
            Saving::Output { value, .. } => SettingsPatch {
                output_device: Some(value.clone()),
                ..Default::default()
            },
        };
        let reply = self.session.post(move |reader| {
            reader
                .update_settings(&patch, Instant::now())
                .map(|_| ())
                .map_err(|e| format!("{e:#}"))
        });
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait_unbounded() })
                .await;
            // Le lecteur arrêté ne répond plus : rien à dire.
            let Some(Err(error)) = answer else {
                return;
            };
            let _ = this.update(cx, |bar, cx| bar.not_saved(saving, error, cx));
        })
        .detach();
    }

    fn not_saved(&mut self, saving: Saving, error: String, cx: &mut Context<Self>) {
        let message = match saving {
            Saving::Volume(_) => dysflow::tr!(
                en = "Volume not saved: {}",
                fr = "Volume non enregistré : {}",
                error
            ),
            Saving::Output { value, previous } => {
                // Le cœur a appliqué la sortie avant d'échouer à l'écrire :
                // le son revient à la précédente, que la barre remontre
                // (seulement si rien n'a été choisi depuis). Le refus
                // d'écrire de ce retour est celui qu'on dit déjà.
                if self.output_device == value {
                    self.output_device = previous.clone();
                    let patch = SettingsPatch {
                        output_device: Some(previous),
                        ..Default::default()
                    };
                    let _ = self
                        .session
                        .post(move |reader| reader.update_settings(&patch, Instant::now()).is_ok());
                    cx.notify();
                }
                dysflow::tr!(
                    en = "Audio output not saved: {}",
                    fr = "Sortie audio non enregistrée : {}",
                    error
                )
            }
        };
        cx.emit(BarEvent::NotSaved(message));
    }

    /// La sortie audio enregistrée, telle que la barre la montre (vide :
    /// celle du système).
    pub fn output_device(&self) -> &str {
        &self.output_device
    }

    /// Les sorties audio connues (celles de la source).
    pub fn outputs(&self) -> &[String] {
        &self.outputs
    }

    /// Le bouton du volume, arrêt de Tab.
    pub fn volume_focus(&self) -> &FocusHandle {
        &self.volume_focus
    }

    /// Le bouton de la sortie audio, arrêt de Tab.
    pub fn output_focus(&self) -> &FocusHandle {
        &self.output_focus
    }

    /// Le curseur de la bulle du volume, focalisé à son ouverture.
    pub fn volume_slider_focus(&self) -> &FocusHandle {
        &self.slider_focus
    }

    /// « Couper le son », dans la bulle.
    pub fn mute_focus(&self) -> &FocusHandle {
        &self.mute_focus
    }

    /// Le focus est sur le bouton du volume ou sur celui de la sortie (pas
    /// dans la bulle ni dans le menu, qui gardent leurs touches).
    pub fn trigger_focused(&self, window: &Window) -> bool {
        self.volume_focus.is_focused(window) || self.output_focus.is_focused(window)
    }

    /// Une touche sur le curseur du volume : un pas de 5 % depuis le volume
    /// affiché (0 son coupé), appliqué et enregistré, comme le relâchement
    /// d'un geste.
    fn step_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let shown = if self.snapshot.muted {
            0.0
        } else {
            self.volume_held.unwrap_or(self.snapshot.volume)
        };
        let v = volume_snapped(shown + delta);
        self.volume_held = Some(v);
        self.send(Command::SetVolume(v));
        self.save(Saving::Volume(v), cx);
        cx.notify();
    }

    fn send(&self, command: Command) {
        self.session.send(Request::Command(command));
    }

    fn transport_button(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        key: &'static str,
        command: Command,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div().debug_selector(|| id.to_string()).child(
            kit::glyph_button(id, icon, false, cx)
                .accessibility_label(label)
                .tooltip(format!("{label} ({key})"))
                .enabled(self.snapshot.has_document)
                .on_click(cx.listener(move |bar, _, _, _| bar.send(command.clone()))),
        )
    }

    fn play_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.snapshot;
        let (icon, label) = if s.playing {
            ("pause-fill", dysflow::tr!("Pause", "Pause"))
        } else {
            ("play-fill", dysflow::tr!("Play", "Lecture"))
        };
        div().debug_selector(|| "transport-play".to_string()).child(
            kit::glyph_button("transport-play", icon, false, cx)
                .accessibility_label(label)
                .tooltip(format!("{label} ({})", dysflow::tr!("Space", "Espace")))
                .enabled(can_play(s))
                .on_click(cx.listener(|bar, _, _, _| bar.send(Command::TogglePlay))),
        )
    }

    fn timeline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.snapshot.has_document;
        let bar = cx.weak_entity();
        div()
            .id("transport-progress")
            .debug_selector(|| "transport-timeline".to_string())
            .role(Role::Slider)
            .aria_label(dysflow::tr!("Progress", "Progression"))
            .aria_numeric_value((self.snapshot.progress.clamp(0.0, 1.0) * 100.0).round() as f64)
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .flex_1()
            .min_w(px(TIMELINE_MIN))
            .child(
                Timeline::new("transport-timeline", self.snapshot.progress)
                    .marks(self.marks.clone())
                    .enabled(enabled)
                    .on_seek(move |fraction, _, cx| {
                        let _ = bar.update(cx, |bar, _| {
                            if let Some(sentence) = sentence_at(fraction, bar.sentence_count) {
                                bar.send(Command::SeekTo(sentence));
                            }
                        });
                    }),
            )
    }

    fn speed_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.snapshot.speed;
        let session = Arc::clone(&self.session);
        let focus = self.focus.clone();
        div()
            .debug_selector(|| "transport-speed".to_string())
            .child(
                kit::bar_button("transport-speed", false, cx)
                    // Un menu sans bord du Mac : l'intitulé et sa petite
                    // marge, sans cible minimale.
                    .pl(px(4.5))
                    .pr(px(3.5))
                    .min_w(px(0.0))
                    .label(SharedString::from(speed(current)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::colors(cx).menu_ink())
                    .tooltip(dysflow::tr!("Speed (+ −)", "Vitesse (+ −)"))
                    .dropdown_menu(move |menu, _, _| {
                        SPEEDS.iter().fold(menu, |menu, &value| {
                            let session = Arc::clone(&session);
                            let focus = focus.clone();
                            let label = speed(value);
                            menu.item(
                                // Un élément à soi, pour que l'essai le trouve
                                // (`speed-1.25`) ; le menu garde ses états.
                                PopupMenuItem::element(move |_, _| {
                                    div()
                                        .debug_selector(|| format!("speed-{value}"))
                                        .child(label.clone())
                                })
                                .checked((value - current).abs() < 0.001)
                                .on_click(move |_, window, cx| {
                                    session.send(Request::Command(Command::SetSpeed(value)));
                                    focus.focus(window, cx);
                                }),
                            )
                        })
                    }),
            )
    }

    /// Le volume : son bouton, choisi tant que la bulle est ouverte. Le
    /// glyphe tient dans 22 de large, sur une cible de 32 : la barre ne
    /// bouge pas quand le son se coupe.
    fn volume_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.snapshot;
        // Avec ou sans document, comme sur le Mac (seul le transport s'y
        // désactive).
        let button = kit::glyph_button(
            "transport-volume",
            volume_icon(s.volume, s.muted),
            self.volume_open,
            cx,
        )
        .accessibility_label(dysflow::tr!("Volume", "Volume"))
        .tooltip(dysflow::tr!("Volume", "Volume"))
        .tab_stop(true)
        .track_focus(&self.volume_focus);
        let trigger = div().debug_selector(|| "transport-volume".to_string());
        let bar = cx.weak_entity();
        let opened = bar.clone();
        let session = Arc::clone(&self.session);
        let shown = if s.muted {
            0.0
        } else {
            self.volume_held.unwrap_or(s.volume)
        };
        let muted = s.muted;
        let volume = s.volume;
        let focus = self.focus.clone();
        let slider_focus = self.slider_focus.clone();
        let mute_focus = self.mute_focus.clone();
        let bubble_focus = self.bubble_focus.clone();
        trigger.child(
            Popover::new("transport-volume-popover")
                .anchor(Anchor::BottomLeft)
                .p(px(12.0))
                .trigger(button)
                // Ouverte, le curseur prend les touches.
                .track_focus(&self.slider_focus)
                .on_open_change(move |open, window, cx| {
                    let _ = opened.update(cx, |bar, cx| {
                        bar.volume_open = *open;
                        cx.notify();
                    });
                    // Refermée, les touches reviennent à la lecture.
                    if !*open {
                        focus.focus(window, cx);
                    }
                })
                .content(move |_, window, cx| {
                    volume_popover(
                        VolumeState {
                            shown,
                            volume,
                            muted,
                            slider_focused: slider_focus.is_focused(window)
                                && window.last_input_was_keyboard(),
                        },
                        VolumeFocus {
                            slider: slider_focus.clone(),
                            mute: mute_focus.clone(),
                            bubble: bubble_focus.clone(),
                        },
                        bar.clone(),
                        Arc::clone(&session),
                        cx,
                    )
                }),
        )
    }

    /// La sortie audio : son icône, et la liste au clic.
    fn output_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.output_device.clone();
        let shown = if chosen.is_empty() {
            dysflow::tr!("System", "Système").to_string()
        } else {
            chosen.clone()
        };
        let choices = output_choices(&self.outputs, &chosen);
        let focus = self.focus.clone();
        let closed = self.focus.clone();
        let bar = cx.weak_entity();
        div()
            .debug_selector(|| "transport-output".to_string())
            .child(
                kit::glyph_button_wide(
                    "transport-output",
                    output_icon(&chosen),
                    OUTPUT_WIDTH,
                    false,
                    cx,
                )
                .accessibility_label(dysflow::tr!("Audio output", "Sortie audio"))
                .tooltip(dysflow::tr!(
                    en = "Audio output: {}",
                    fr = "Sortie audio : {}",
                    shown
                ))
                .tab_stop(true)
                .track_focus(&self.output_focus)
                .dropdown_menu(move |menu, _, _| {
                    choices.iter().fold(menu, |menu, choice| {
                        let focus = focus.clone();
                        let bar = bar.clone();
                        let title = choice.title.clone();
                        let value = choice.value.clone();
                        let id = output_id(&value);
                        menu.item(
                            PopupMenuItem::element(move |_, _| {
                                let id = id.clone();
                                div().debug_selector(move || id).child(title.clone())
                            })
                            .checked(choice.value == chosen)
                            .on_click(move |_, window, cx| {
                                let _ =
                                    bar.update(cx, |bar, cx| bar.choose_output(value.clone(), cx));
                                focus.focus(window, cx);
                            }),
                        )
                    })
                })
                // Refermé (Échap compris), les touches reviennent à la
                // lecture.
                .on_open_change(move |open, window, cx| {
                    if !*open {
                        closed.focus(window, cx);
                    }
                }),
            )
    }
}

/// Ce que montre la bulle du volume.
struct VolumeState {
    /// Le volume affiché : 0 son coupé, sinon celui du geste ou du lecteur.
    shown: f32,
    /// Le volume du lecteur, pour l'icône.
    volume: f32,
    muted: bool,
    /// Le curseur a le focus du clavier : son anneau se voit.
    slider_focused: bool,
}

/// Les focus de la bulle : le curseur, et « Couper le son ».
struct VolumeFocus {
    slider: FocusHandle,
    mute: FocusHandle,
    /// La bulle : Tab et Maj+Tab y tournent sans en sortir.
    bubble: FocusHandle,
}

/// La bulle du volume (`VolumePopover`, `BarControls.swift:268-298`) :
/// couper le son, le curseur, le pourcentage.
fn volume_popover(
    state: VolumeState,
    focus: VolumeFocus,
    bar: gpui::WeakEntity<ReaderBar>,
    session: Arc<Session>,
    cx: &mut gpui::App,
) -> impl IntoElement {
    let label = if state.muted {
        dysflow::tr!("Unmute", "Rétablir le son")
    } else {
        dysflow::tr!("Mute", "Couper le son")
    };
    let mute = Arc::clone(&session);
    let changed = bar.clone();
    let stepped = bar.clone();
    let committed = bar;
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .text_size(px(13.0))
        .text_color(theme::colors(cx).chrome())
        .child(
            div().debug_selector(|| "volume-mute".to_string()).child(
                kit::glyph_button(
                    "volume-mute",
                    volume_icon(state.volume, state.muted),
                    false,
                    cx,
                )
                .accessibility_label(label)
                .tooltip(label)
                .tab_stop(true)
                .track_focus(&focus.mute)
                .on_click(move |_, _, _| {
                    mute.send(Request::Command(Command::ToggleMute));
                }),
            ),
        )
        .child(
            div()
                .id("volume-slider")
                .debug_selector(|| "volume-slider".to_string())
                .track_focus(&focus.slider)
                .role(Role::Slider)
                .aria_label(dysflow::tr!("Volume", "Volume"))
                .aria_value(volume_text(state.shown))
                .aria_numeric_value((state.shown * 100.0).round() as f64)
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value((VOLUME_MAX * 100.0) as f64)
                .aria_numeric_value_step((VOLUME_STEP * 100.0) as f64)
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    let k = &event.keystroke;
                    if k.modifiers.modified() {
                        return;
                    }
                    if let Some(delta) = volume_key_step(&k.key) {
                        cx.stop_propagation();
                        let _ = stepped.update(cx, |bar, cx| bar.step_volume(delta, cx));
                    }
                })
                .w(px(VOLUME_WIDTH))
                .child(
                    Timeline::new("volume-slider", state.shown / VOLUME_MAX)
                        .knob(VOLUME_KNOB)
                        .focused(state.slider_focused)
                        .on_change(move |fraction, _, cx| {
                            let v = volume_at(fraction, 1.0);
                            let _ = changed.update(cx, |bar, cx| {
                                if bar.volume_held != Some(v) {
                                    bar.volume_held = Some(v);
                                    bar.send(Command::SetVolume(v));
                                    cx.notify();
                                }
                            });
                        })
                        .on_seek(move |fraction, _, cx| {
                            let v = volume_at(fraction, 1.0);
                            let _ = committed.update(cx, |bar, cx| {
                                bar.volume_held = Some(v);
                                bar.send(Command::SetVolume(v));
                                bar.save(Saving::Volume(v), cx);
                                cx.notify();
                            });
                        }),
                ),
        )
        .child(
            div()
                .min_w(px(VOLUME_TEXT))
                .flex()
                .justify_end()
                .font_weight(FontWeight::MEDIUM)
                .font_features(kit::tabular())
                .child(volume_text(state.shown)),
        )
        // Tab et Maj+Tab vont du curseur à « Couper le son » et retour, sans
        // sortir de la bulle (Échap la referme).
        .focus_trap("volume-bubble", &focus.bubble)
}

impl gpui::EventEmitter<BarEvent> for ReaderBar {}

impl Render for ReaderBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::colors(cx);
        let s = self.snapshot.clone();
        let previous = self.transport_button(
            "transport-previous",
            "backward-end-fill",
            dysflow::tr!("Previous sentence", "Phrase précédente"),
            "←",
            Command::Sentences(-1),
            cx,
        );
        let next = self.transport_button(
            "transport-next",
            "forward-end-fill",
            dysflow::tr!("Next sentence", "Phrase suivante"),
            "→",
            Command::Sentences(1),
            cx,
        );
        let play = self.play_button(cx);
        let timeline = self.timeline(cx);
        let speed = self.speed_menu(cx);
        let volume = self.volume_button(cx);
        let output = self.output_menu(cx);
        // Passer en mini (`ReaderView.swift:234-237`) : le mini lecteur n'existe
        // pas encore ici. Le bouton est à sa place, au repos, sans effet ;
        // son infobulle le dit.
        let mini = div().debug_selector(|| "transport-mini".to_string()).child(
            kit::glyph_button(
                "transport-mini",
                "arrow-down-right-and-arrow-up-left",
                false,
                cx,
            )
            .accessibility_label(dysflow::tr!("Collapse", "Passer en mini"))
            .tooltip(dysflow::tr!(
                "Collapse to the mini player: not available yet",
                "Passer en mini : pas encore disponible"
            )),
        );
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(8.0))
            .py(px(6.0))
            .rounded(px(22.0))
            .bg(p.surface())
            .when_some(p.edge(), |bar, edge| bar.border_1().border_color(edge))
            .text_size(px(13.0))
            .text_color(p.chrome())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(previous)
                    .child(play)
                    .child(next),
            )
            .child(timeline)
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::MEDIUM)
                    // Les chiffres ne dansent pas d'une seconde à l'autre.
                    .font_features(kit::tabular())
                    .child(elapsed_total(s.elapsed, s.total)),
            )
            .child(speed)
            .child(volume)
            .child(output)
            .child(mini)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(time(Some(125.4)), "2:05");
        assert_eq!(time(Some(-3.0)), "0:00");
        assert_eq!(time(None), "–:––");
        assert_eq!(time(Some(f64::NAN)), "–:––");
        assert_eq!(remaining(Some(56.0), Some(176.0)), "-2:00");
        assert_eq!(remaining(Some(200.0), Some(176.0)), "-0:00");
        assert_eq!(remaining(None, Some(176.0)), "–:––");
    }

    #[test]
    fn speeds() {
        let fr = dysflow::i18n::ui_lang() == dysflow::i18n::UiLang::Fr;
        let sep = if fr { "," } else { "." };
        assert_eq!(speed(1.0), "1×");
        assert_eq!(speed(1.25), format!("1{sep}25×"));
        assert_eq!(speed(1.1), format!("1{sep}1×"));
        assert_eq!(speed(0.75), format!("0{sep}75×"));
    }

    #[test]
    fn bar_texts_and_choices() {
        assert_eq!(elapsed_total(Some(56.0), Some(176.0)), "0:56 / ~2:56");
        assert_eq!(elapsed_total(None, None), "–:–– / ~–:––");
        assert_eq!(volume_at(90.0, 180.0), 1.0);
        assert_eq!(volume_at(-5.0, 180.0), 0.0);
        assert_eq!(volume_at(1000.0, 180.0), 2.0);
        assert!((volume_snapped(1.0 + VOLUME_STEP) - 1.05).abs() < 1e-6);
        assert!((volume_snapped(0.97) - 0.95).abs() < 1e-6);
        assert_eq!(volume_snapped(-0.05), 0.0);
        assert_eq!(volume_snapped(2.05), 2.0);
        assert_eq!(volume_key_step("right"), Some(VOLUME_STEP));
        assert_eq!(volume_key_step("up"), Some(VOLUME_STEP));
        assert_eq!(volume_key_step("left"), Some(-VOLUME_STEP));
        assert_eq!(volume_key_step("down"), Some(-VOLUME_STEP));
        assert_eq!(volume_key_step("space"), None);
        assert_eq!(volume_icon(0.0, false), "speaker-slash");
        assert_eq!(volume_icon(1.0, true), "speaker-slash");
        assert_eq!(volume_icon(0.2, false), "speaker-wave-1");
        assert_eq!(volume_icon(0.5, false), "speaker-wave-2");
        assert_eq!(volume_icon(1.5, false), "speaker-wave-3");
        assert_eq!(output_icon("Casque de Léa"), "headphones");
        assert_eq!(output_icon("Haut-parleurs"), "airplay-audio");
        let c = output_choices(&["A".into()], "B");
        assert_eq!(
            c.iter().map(|c| c.value.as_str()).collect::<Vec<_>>(),
            ["", "A", "B"]
        );
    }

    #[test]
    fn timeline_fraction_to_sentence() {
        assert_eq!(sentence_at(0.0, 10), Some(0));
        assert_eq!(sentence_at(0.55, 10), Some(5));
        assert_eq!(sentence_at(1.0, 10), Some(9));
        assert_eq!(sentence_at(2.0, 10), Some(9));
        assert_eq!(sentence_at(0.5, 0), None);
        assert_eq!(sentence_at(f32::NAN, 10), None);
    }
}
