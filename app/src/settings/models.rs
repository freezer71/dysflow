//! La table des modèles (`ModelsTable`, `ModelsSection.swift`) : des
//! lignes à colonnes fixes dans la carte des sections Voix et Dictée. Le
//! rond dit l'état (utilisé, installé, à télécharger), la pastille
//! l'éditeur, puis le nom, les langues et la précision, la taille, et les
//! actions (supprimer, annuler, réessayer). Un clic sur la zone de choix
//! utilise un modèle installé ou télécharge celui qui manque. Les modèles
//! de dictée portent leurs jauges de vitesse et de justesse.

use dysflow::i18n::UiLang;
use dysflow::reader::settings::{DownloadView, VoiceModel};
use dysflow::tr;
use gpui::{div, prelude::*, px, svg, Context, FontWeight, Hsla, Role, SharedString, Window};
use gpui_component::{Icon, Sizable};
use gpui_kit_assets::IconName;

use super::{controls, SettingsPage, System};
use crate::kit;
use crate::theme::Palette;

/// Les colonnes (`ModelsTable`) : le rond, la taille, les actions, la
/// pastille, l'espacement.
const DOT: f32 = 22.0;
const SIZE_COLUMN: f32 = 80.0;
const ACTIONS: f32 = 58.0;
pub(super) const BADGE: f32 = 28.0;
const GAP: f32 = 14.0;
/// Le cadre de survol déborde de 8 de chaque côté.
const HOVER_OVERFLOW: f32 = 8.0;

/// L'identifiant de la ligne « Dictée de macOS » (`DictationRows.systemID`).
pub const SYSTEM_DICTATION: &str = "system-dictation";

/// Une taille comme le Mac l'écrit (`SizeFormat`) : en base 1000, une
/// décimale sous 100, aucune au-delà, la virgule en français.
pub fn mac_size(bytes: u64) -> String {
    let fr = dysflow::i18n::ui_lang() == UiLang::Fr;
    if bytes < 1000 {
        return match (fr, bytes) {
            (true, 0 | 1) => format!("{bytes} octet"),
            (true, _) => format!("{bytes} octets"),
            (false, 1) => "1 byte".to_string(),
            (false, _) => format!("{bytes} bytes"),
        };
    }
    let units: [&str; 4] = if fr {
        ["Ko", "Mo", "Go", "To"]
    } else {
        ["KB", "MB", "GB", "TB"]
    };
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 999.95 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let mut text = if value >= 100.0 {
        format!("{value:.0}")
    } else {
        let t = format!("{value:.1}");
        t.strip_suffix(".0").map(str::to_string).unwrap_or(t)
    };
    if fr {
        text = text.replace('.', ",");
    }
    format!("{text} {}", units[unit])
}

/// L'éditeur d'un modèle : son logo, ou une initiale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Maker {
    Logo(&'static str),
    Initial(String),
}

/// L'éditeur d'après le début de l'identifiant (`ModelTable.maker`).
pub fn maker(row: &VoiceModel) -> Maker {
    // Les lignes du système : celles du Mac (la voix et la dictée de macOS)
    // portent le logo d'Apple ; ailleurs, la voix du système est espeak-ng.
    if row.system {
        return if row.licenses.contains("espeak-ng") {
            Maker::Initial("E".into())
        } else {
            Maker::Logo("apple")
        };
    }
    const PREFIXES: [(&str, &str); 8] = [
        ("parakeet", "nvidia"),
        ("canary", "nvidia"),
        ("magpie", "nvidia"),
        ("nemotron", "nvidia"),
        ("whisper", "openai"),
        ("voxtral", "mistral"),
        ("qwen", "qwen"),
        ("cohere", "cohere"),
    ];
    if let Some((_, logo)) = PREFIXES.iter().find(|(p, _)| row.id.starts_with(p)) {
        return Maker::Logo(logo);
    }
    if row.id.starts_with("phonon") {
        return Maker::Initial("F".into());
    }
    if row.id.starts_with("kokoro") {
        return Maker::Initial("K".into());
    }
    Maker::Initial(
        row.name
            .chars()
            .next()
            .map_or("?".into(), |c| c.to_uppercase().collect()),
    )
}

/// La pastille d'éditeur (`MakerBadge`) : 28 × 28, rayon 5, sur `control`,
/// le logo de 16 à l'encre ou l'initiale en 13 semibold.
pub fn badge(row: &VoiceModel, p: &Palette) -> impl IntoElement {
    let inner: gpui::AnyElement = match maker(row) {
        Maker::Logo(name) => svg()
            .path(SharedString::from(format!("logos/logo-{name}.svg")))
            .size(px(16.0))
            .text_color(p.ink())
            .into_any_element(),
        Maker::Initial(letter) => div()
            .text_size(px(13.0))
            .line_height(px(16.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.ink())
            .child(letter)
            .into_any_element(),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(BADGE))
        .rounded(px(5.0))
        .bg(p.control())
        .child(inner)
}

/// Les scores publiés d'un modèle de dictée (`ModelScores.swift`) : le
/// taux de mots faux, la langue mesurée, la vitesse (RTFx).
#[derive(Debug, Clone, Copy)]
pub struct Score {
    pub wer: f32,
    pub french: bool,
    pub rtfx: Option<f32>,
}

const FASTEST: f32 = 6132.0;

impl Score {
    pub fn of(id: &str) -> Option<Score> {
        let s = |wer, french, rtfx| Some(Score { wer, french, rtfx });
        match id {
            // Le même modèle en int8 sur le processeur : les scores sont
            // ceux des poids d'origine, comme pour chaque version réduite
            // (`ModelScores.swift`).
            "parakeet_tdt_v3" | "parakeet_tdt_v3_int8" => s(4.68, true, Some(6132.0)),
            "phonon_2" => s(6.87, false, Some(1967.0)),
            "whisper_tiny_4bit" => s(41.4, true, None),
            "whisper_small_4bit" | "whisper_small_int8" => s(15.0, true, None),
            "whisper_large_v3_turbo_4bit" | "whisper_large_v3_turbo_int8" => s(4.90, true, Some(794.0)),
            "canary_1b_v2_q8" => s(4.35, true, Some(1821.0)),
            "voxtral_realtime_4bit" => s(8.19, true, Some(103.0)),
            "parakeet_tdt_v2" => s(6.02, false, Some(5988.0)),
            "nemotron_35_asr_streaming_8bit" => s(9.86, true, Some(1343.0)),
            "qwen3_asr_06b_8bit" => s(7.06, true, Some(745.0)),
            "qwen3_asr_17b_4bit" => s(4.06, true, Some(819.0)),
            "cohere_transcribe_8bit" => s(4.33, true, Some(902.0)),
            _ => None,
        }
    }

    /// 100 moins le taux de mots faux.
    pub fn accuracy(self) -> u32 {
        (100.0 - self.wer).round() as u32
    }

    /// La part de la vitesse du plus rapide, au moins 1 %.
    pub fn speed(self) -> Option<u32> {
        self.rtfx
            .map(|r| ((100.0 * r / FASTEST).round() as u32).max(1))
    }
}

fn percent(value: u32) -> String {
    match dysflow::i18n::ui_lang() {
        UiLang::Fr => format!("{value}\u{a0}%"),
        _ => format!("{value}%"),
    }
}

/// Une jauge (`ModelScoreLine`) : l'icône de 10 en citron, la barre de
/// 40 × 4, le pourcentage en 12 ; la place de l'étiquette « EN » gardée.
fn gauge(icon: IconName, value: u32, english: Option<bool>, p: &Palette) -> impl IntoElement {
    let fill = 40.0 * value.min(100) as f32 / 100.0;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.0))
        .w(px(if english.is_some() { 127.0 } else { 100.0 }))
        .child(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(px(12.0))
                .text_color(p.accent())
                .child(Icon::new(icon).with_size(px(10.0))),
        )
        .child(
            div()
                .relative()
                .flex_none()
                .w(px(40.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(p.muted().opacity(0.25))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(px(fill))
                        .rounded(px(2.0))
                        .bg(p.accent()),
                ),
        )
        .child(
            div()
                .flex_none()
                .w(px(38.0))
                .text_size(px(12.0))
                .line_height(px(15.0))
                .font_features(kit::tabular())
                .text_color(p.muted())
                .child(percent(value)),
        )
        .when(english == Some(true), |this| {
            this.child(
                div()
                    .flex_none()
                    .px(px(3.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(p.muted().opacity(0.5))
                    .text_size(px(9.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.muted())
                    .child("EN"),
            )
        })
}

/// Les jauges d'un modèle de dictée, côte à côte.
pub(super) fn gauges(score: Score, p: &Palette) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(GAP))
        .pt(px(2.0))
        .child(match score.speed() {
            Some(speed) => gauge(IconName::Zap, speed, None, p).into_any_element(),
            None => div().flex_none().w(px(100.0)).into_any_element(),
        })
        .child(gauge(
            IconName::Crosshair,
            score.accuracy(),
            Some(!score.french),
            p,
        ))
}

/// Ce que montre une ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    SystemUsed,
    System,
    Missing,
    Downloading,
    Failed,
    Installed,
    Used,
}

pub fn row_state(row: &VoiceModel, download: Option<&DownloadView>) -> RowState {
    let here = download.filter(|d| d.id == row.id);
    if row.system {
        return if row.active {
            RowState::SystemUsed
        } else {
            RowState::System
        };
    }
    match here {
        Some(d) if d.failed.is_some() => return RowState::Failed,
        Some(_) => return RowState::Downloading,
        None => {}
    }
    match (row.installed, row.active) {
        (true, true) => RowState::Used,
        (true, false) => RowState::Installed,
        (false, _) => RowState::Missing,
    }
}

/// Les deux tables : la lecture (section Voix) et la dictée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Speech,
    Dictation,
}

/// Les paquets de dictée que le moteur de `system` calculera, à montrer à
/// la place de ceux du lecteur : hors Mac, ceux d'ONNX Runtime sur le
/// processeur (Parakeet v3 · int8), même si ce binaire, sans `stt-sherpa`,
/// ne sait pas encore les charger. Sur le Mac, aucun : le lecteur donne les
/// siens.
pub fn system_dictation(system: System) -> Vec<&'static dysflow::models::ModelPackage> {
    match system {
        System::Mac => Vec::new(),
        System::Other => dysflow::models::dictation_for(&[dysflow::compute::Accelerator::OrtCpu]),
    }
}

/// Le catalogue que la page montre : celui du lecteur, dont les modèles de
/// dictée sont, hors Mac, ceux de `system_dictation` décrits par `describe`
/// (`voice_model`). La lecture garde ceux du lecteur.
pub fn with_system_dictation(
    system: System,
    reader: Vec<VoiceModel>,
    describe: impl Fn(&dysflow::models::ModelPackage) -> VoiceModel,
) -> Vec<VoiceModel> {
    match system {
        System::Mac => reader,
        System::Other => reader
            .into_iter()
            .filter(|m| m.kind != "dictation")
            .chain(system_dictation(system).into_iter().map(describe))
            .collect(),
    }
}

/// Les lignes de la dictée (`DictationRows.rows`). Sur le Mac, « Dictée de
/// macOS » en tête (utilisée : l'app GPUI ne dicte qu'avec elle), puis les
/// modèles de dictée. Ailleurs, aucune dictée du système : les modèles
/// seuls ; avec le moteur (`dictation`), le modèle `chosen` (l'identifiant
/// que rend `chosen_dictation`) est « utilisé » s'il est installé, et lui
/// seul ; sans le moteur, aucun ne l'est.
pub fn dictation_rows(all: &[VoiceModel], system: System, chosen: &str) -> Vec<VoiceModel> {
    let models = all
        .iter()
        .filter(|m| m.kind == "dictation")
        .cloned()
        .map(|mut m| {
            m.active = system == System::Other
                && cfg!(feature = "dictation")
                && m.installed
                && m.id == chosen;
            m
        });
    if system == System::Other {
        return models.collect();
    }
    let system = VoiceModel {
        id: SYSTEM_DICTATION.into(),
        name: tr!("macOS dictation", "Dictée de macOS").into(),
        bytes: 0,
        installed: true,
        active: true,
        recommended: false,
        summary: tr!(
            "On this Mac, no download.",
            "Sur ce Mac, sans téléchargement."
        )
        .into(),
        family: "system".into(),
        precision: String::new(),
        languages_label: tr!("French, English", "Français, anglais").into(),
        languages: vec!["fr".into(), "en".into()],
        pace: String::new(),
        voices_label: String::new(),
        licenses: String::new(),
        kind: "dictation".into(),
        disk_bytes: 0,
        system: true,
        has_files: false,
    };
    std::iter::once(system).chain(models).collect()
}

/// La dictée de `system` ne se choisit, ne se télécharge ni ne se supprime
/// encore : hors Mac, sans la feature `dictation` (sherpa-onnx lié), le
/// lecteur de l'app ne connaît pas ses paquets (`Reader::package`).
pub fn dictation_frozen(system: System) -> bool {
    system == System::Other && !cfg!(feature = "dictation")
}

/// Une ligne de dictée se choisit (« Utiliser ») : hors Mac, avec le
/// moteur, installée et pas encore utilisée.
pub fn dictation_choosable(row: &VoiceModel, state: RowState, system: System) -> bool {
    system == System::Other
        && cfg!(feature = "dictation")
        && !row.system
        && state == RowState::Installed
}

/// La taille montrée : celle sur le disque, sinon celle à télécharger ; le
/// système, « — ».
pub fn shown_size(row: &VoiceModel) -> String {
    if row.system {
        "—".into()
    } else if row.installed && row.disk_bytes > 0 {
        mac_size(row.disk_bytes)
    } else {
        mac_size(row.bytes)
    }
}

impl SettingsPage {
    /// Les lignes d'une table.
    pub fn table_rows(&self, table: Table) -> Vec<VoiceModel> {
        let all = self.catalog().models;
        match table {
            Table::Speech => all.into_iter().filter(|m| m.kind == "speech").collect(),
            Table::Dictation => dictation_rows(&all, self.system(), self.chosen_dictation()),
        }
    }

    /// La place occupée par les modèles, et la place libre
    /// (« 982 Mo utilisés par les modèles · 120 Go libres »).
    pub fn disk_line(&self) -> String {
        let catalog = self.catalog();
        let used = mac_size(catalog.used);
        let free = catalog
            .free
            .map(|f| tr!(en = " · {} free", fr = " · {} libres", mac_size(f)))
            .unwrap_or_default();
        tr!(
            en = "{} used by models{}",
            fr = "{} utilisés par les modèles{}",
            used,
            free
        )
    }

    /// La table d'une section : l'en-tête, puis chaque ligne et son filet.
    pub(super) fn model_table(
        &self,
        table: Table,
        p: &'static Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rows = self.table_rows(table);
        let download = self.snapshot().download.clone();
        let busy = download.as_ref().is_some_and(|d| d.failed.is_none());
        let rule = || div().mx(px(kit::INSET)).h(px(1.0)).bg(p.divider());
        let header = div()
            .flex()
            .items_center()
            .gap(px(GAP))
            .px(px(kit::INSET))
            .pt(px(14.0))
            .pb(px(10.0))
            .text_size(px(12.0))
            .line_height(px(15.0))
            .font_weight(controls::MEDIUM)
            .text_color(p.muted())
            .child(div().flex_none().w(px(DOT + GAP + BADGE)))
            .child(div().flex_1().min_w(px(0.0)).child(tr!("Model", "Modèle")))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(px(SIZE_COLUMN))
                    .child(tr!("Size", "Taille")),
            )
            .child(div().flex_none().w(px(ACTIONS)));
        let mut body = div()
            .debug_selector(move || format!("settings-models-{table:?}").to_lowercase())
            .flex()
            .flex_col()
            .pb(px(8.0))
            .child(header)
            .child(rule());
        for (i, row) in rows.into_iter().enumerate() {
            let state = row_state(&row, download.as_ref());
            body = body
                .child(self.model_row(table, i, row, state, download.as_ref(), busy, p, cx))
                .child(rule());
        }
        body.children(self.table_error().map(|e| {
            div()
                .px(px(kit::INSET))
                .pt(px(8.0))
                .text_size(px(13.0))
                .text_color(p.error())
                .child(e.to_string())
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn model_row(
        &self,
        table: Table,
        index: usize,
        row: VoiceModel,
        state: RowState,
        download: Option<&DownloadView>,
        busy: bool,
        p: &'static Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dictation = table == Table::Dictation;
        // Hors Mac, ce binaire ne charge pas encore la dictée (`stt-sherpa`)
        // : ni choix, ni téléchargement, ni suppression.
        let frozen = dictation && dictation_frozen(self.system());
        // Ce qu'un clic sur la zone de choix fait. La dictée se choisit hors
        // Mac, avec le moteur (`dictation_choosable`).
        #[derive(Clone, Copy, PartialEq)]
        enum Click {
            Use,
            Download,
            Nothing,
        }
        let click = match state {
            _ if frozen => Click::Nothing,
            RowState::System | RowState::Installed if !dictation => Click::Use,
            _ if dictation && dictation_choosable(&row, state, self.system()) => Click::Use,
            RowState::Missing if !busy => Click::Download,
            RowState::Failed => Click::Download,
            _ => Click::Nothing,
        };
        let size = shown_size(&row);
        let detail = [row.languages_label.as_str(), row.precision.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let (dot, dot_color) = match state {
            RowState::Used | RowState::SystemUsed => ("largecircle-fill-circle", p.accent()),
            RowState::Installed | RowState::System => ("circle", p.muted()),
            _ => ("arrow-down-circle", p.muted()),
        };
        let used = matches!(state, RowState::Used | RowState::SystemUsed);
        let spoken = format!(
            "{}, {}",
            row.name,
            if used {
                if row.system {
                    tr!("in use", "utilisée")
                } else {
                    tr!("in use", "utilisé")
                }
            } else {
                tr!("not in use", "non utilisé")
            }
        );
        let progress = download
            .filter(|d| d.id == row.id && d.failed.is_none())
            .map(|d| {
                if d.total > 0 {
                    (d.received as f32 / d.total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            });
        let size_cell: gpui::AnyElement = match progress {
            Some(fraction) => div()
                .relative()
                .w(px(SIZE_COLUMN))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(p.muted().opacity(0.25))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(px(SIZE_COLUMN * fraction))
                        .rounded(px(2.0))
                        .bg(p.accent()),
                )
                .into_any_element(),
            None => div()
                .text_size(px(13.0))
                .line_height(px(16.0))
                .font_features(kit::tabular())
                .text_color(p.ink())
                .child(size.clone())
                .into_any_element(),
        };
        let id = row.id.clone();
        let tooltip: Option<SharedString> = match click {
            _ if frozen => Some(super::not_yet_available().into()),
            Click::Download => Some(
                tr!(
                    en = "Download {} ({})",
                    fr = "Télécharger {} ({})",
                    row.name,
                    size
                )
                .into(),
            ),
            _ if state == RowState::Missing && busy => Some(
                tr!(
                    "A download is in progress",
                    "Un téléchargement est en cours"
                )
                .into(),
            ),
            _ if dictation && state == RowState::Installed && click != Click::Use => {
                Some(super::not_yet_available().into())
            }
            _ => None,
        };
        let choice = div()
            .id((
                "settings-model-choice",
                index + if dictation { 1000 } else { 0 },
            ))
            .debug_selector({
                let id = row.id.clone();
                move || format!("settings-model-{id}")
            })
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .items_center()
            .gap(px(GAP))
            .role(Role::Button)
            .aria_label(spoken)
            .when(click != Click::Nothing, |this| {
                this.cursor_pointer()
                    .active(|s| s.opacity(0.7))
                    .on_click(cx.listener(move |page, _, _, cx| match click {
                        Click::Use if dictation => page.use_dictation(&id, cx),
                        Click::Use => page.use_model(&id, cx),
                        Click::Download => page.install(&id, cx),
                        Click::Nothing => {}
                    }))
            })
            .when_some(tooltip, |this, tip| {
                this.tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(DOT))
                    .child(
                        svg()
                            .path(kit::icon_path(dot))
                            .size(px(13.0))
                            .text_color(dot_color),
                    ),
            )
            .child(badge(&row, p))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(16.0))
                            .font_weight(controls::MEDIUM)
                            .text_color(p.ink())
                            .child(row.name.clone()),
                    )
                    .when(!detail.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(12.0))
                                .line_height(px(15.0))
                                .text_color(p.muted())
                                .child(detail.clone()),
                        )
                    })
                    .when_some(
                        Score::of(&row.id).filter(|_| dictation && !row.system),
                        |this, score| this.child(gauges(score, p)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(px(SIZE_COLUMN))
                    .child(size_cell),
            );
        // Les actions, alignées à droite.
        let mut actions = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .w(px(ACTIONS));
        let name = row.name.clone();
        match state {
            RowState::Downloading => {
                actions = actions.child(
                    controls::icon_button(
                        ("settings-model-cancel", index),
                        Icon::empty().path(kit::icon_path("xmark-circle-fill")),
                        tr!(
                            en = "Cancel downloading {}",
                            fr = "Annuler le téléchargement de {}",
                            name
                        )
                        .into(),
                        p,
                        cx,
                    )
                    .on_click(cx.listener(|page, _, _, cx| page.cancel_download(cx))),
                )
            }
            RowState::Failed => {
                let id = row.id.clone();
                actions = actions.child(
                    controls::icon_button(
                        ("settings-model-retry", index),
                        IconName::RotateCw,
                        tr!(
                            en = "Retry downloading {}",
                            fr = "Réessayer de télécharger {}",
                            name
                        )
                        .into(),
                        p,
                        cx,
                    )
                    .on_click(cx.listener(move |page, _, _, cx| page.install(&id, cx))),
                )
            }
            _ => {}
        }
        let removable = !frozen
            && (matches!(state, RowState::Installed | RowState::Used)
                || (!row.system && row.has_files && state != RowState::Downloading));
        if removable {
            let model = row.clone();
            actions = actions.child(
                controls::icon_button(
                    (
                        "settings-model-delete",
                        index + if dictation { 1000 } else { 0 },
                    ),
                    IconName::Close,
                    tr!(en = "Delete {}", fr = "Supprimer {}", row.name).into(),
                    p,
                    cx,
                )
                .on_click(cx.listener(move |page, _, _, cx| page.ask_removal(model.clone(), cx))),
            );
        }
        let failure = download
            .filter(|d| d.id == row.id)
            .and_then(|d| d.failed.clone());
        let hover: Hsla = p.hover();
        div().px(px(kit::INSET)).child(
            div()
                .flex()
                .flex_col()
                .justify_center()
                .min_h(px(64.0))
                .py(px(3.0))
                .child(
                    div()
                        .id((
                            "settings-model-row",
                            index + if dictation { 1000 } else { 0 },
                        ))
                        .mx(px(-HOVER_OVERFLOW))
                        .px(px(HOVER_OVERFLOW))
                        .py(px(8.0))
                        .rounded(px(4.0))
                        .when(click != Click::Nothing, |this| {
                            this.hover(move |s| s.bg(hover))
                        })
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(GAP))
                                .child(choice)
                                .child(actions),
                        )
                        .children(failure.map(|why| {
                            div()
                                .pl(px(DOT + GAP + BADGE + GAP))
                                .text_size(px(12.0))
                                .text_color(p.error())
                                .child(tr!(
                                    en = "Download failed: {}",
                                    fr = "Échec du téléchargement : {}",
                                    why
                                ))
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_mac_system_rows_carry_the_apple_logo() {
        let mut mac = row("system", "speech", true, true);
        mac.licenses = "Apple".into();
        assert_eq!(maker(&mac), Maker::Logo("apple"));
        let dictation = row(SYSTEM_DICTATION, "dictation", true, true);
        assert_eq!(maker(&dictation), Maker::Logo("apple"));
        // Linux et Windows : la voix du système est espeak-ng.
        let mut other = row("system", "speech", true, true);
        other.licenses = "GPL-3.0 (espeak-ng)".into();
        assert_eq!(maker(&other), Maker::Initial("E".into()));
        assert_eq!(crate::settings::sheets::developer(&other), "espeak-ng");
    }

    #[test]
    fn sizes_are_written_like_the_mac() {
        dysflow::i18n::set_ui_lang(UiLang::Fr);
        assert_eq!(mac_size(342_264_783), "342 Mo");
        assert_eq!(mac_size(1_200_000_000), "1,2 Go");
        assert_eq!(mac_size(982_264_783), "982 Mo");
        assert_eq!(mac_size(120_000_000_000), "120 Go");
        assert_eq!(mac_size(40_000_000), "40 Mo");
        assert_eq!(mac_size(84_300_000_000), "84,3 Go");
    }

    fn row(id: &str, kind: &str, system: bool, active: bool) -> VoiceModel {
        VoiceModel {
            id: id.into(),
            name: id.into(),
            bytes: 1,
            installed: active,
            active,
            recommended: false,
            summary: String::new(),
            family: id.into(),
            precision: String::new(),
            languages_label: String::new(),
            languages: vec!["fr".into()],
            pace: String::new(),
            voices_label: String::new(),
            licenses: String::new(),
            kind: kind.into(),
            disk_bytes: 0,
            system,
            has_files: false,
        }
    }

    /// Ce que le lecteur d'un Mac donne : la voix du système, une voix,
    /// un modèle de dictée MLX.
    fn reader_catalog() -> Vec<VoiceModel> {
        vec![
            row("system", "speech", true, true),
            row("kokoro_82m_mlx", "speech", false, false),
            row("parakeet_tdt_v3", "dictation", false, true),
        ]
    }

    /// Décrit un paquet sans lire le disque.
    fn describe(p: &dysflow::models::ModelPackage) -> VoiceModel {
        row(p.id, "dictation", false, false)
    }

    #[test]
    fn the_mac_keeps_its_dictation_and_the_reader_catalog() {
        assert!(system_dictation(System::Mac).is_empty());
        let all = with_system_dictation(System::Mac, reader_catalog(), describe);
        assert_eq!(all, reader_catalog());
        let rows = dictation_rows(&all, System::Mac, "parakeet_tdt_v3_int8");
        let ids: Vec<_> = rows.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, [SYSTEM_DICTATION, "parakeet_tdt_v3"]);
        assert!(
            rows[0].system && rows[0].active,
            "la dictée de macOS est utilisée"
        );
        assert!(!rows[1].active);
        assert!(!dictation_frozen(System::Mac));
    }

    /// Hors Mac : pas de dictée du système, les paquets que son moteur
    /// calculera (Parakeet v3 · int8, ONNX Runtime sur le processeur), même
    /// si ce binaire ne les charge pas, aucun utilisé, et rien ne se choisit
    /// ni ne se télécharge. La lecture garde le catalogue du lecteur.
    #[test]
    fn elsewhere_dictation_lists_the_cpu_models_none_in_use() {
        let ids: Vec<_> = system_dictation(System::Other)
            .iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(
            ids,
            ["parakeet_tdt_v3_int8", "whisper_small_int8", "whisper_large_v3_turbo_int8"]
        );
        let all = with_system_dictation(System::Other, reader_catalog(), describe);
        let speech: Vec<_> = all
            .iter()
            .filter(|m| m.kind == "speech")
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(speech, ["system", "kokoro_82m_mlx"]);
        let mut used = all.clone();
        used.iter_mut().for_each(|m| m.active = true);
        let rows = dictation_rows(&used, System::Other, "parakeet_tdt_v3_int8");
        let ids: Vec<_> = rows.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            ["parakeet_tdt_v3_int8", "whisper_small_int8", "whisper_large_v3_turbo_int8"]
        );
        assert!(rows.iter().all(|m| !m.system));
        // Utilisé seulement avec le moteur, s'il est installé et choisi.
        assert!(rows.iter().all(|m| m.active
            == (cfg!(feature = "dictation") && m.installed && m.id == "parakeet_tdt_v3_int8")));
    }

    /// Avec le moteur, Parakeet installé est « utilisé » ; non installé, non.
    #[test]
    fn an_installed_parakeet_is_in_use_only_with_the_engine() {
        let mut installed = row("parakeet_tdt_v3_int8", "dictation", false, true);
        installed.active = false;
        let missing = row("parakeet_tdt_v3_int8", "dictation", false, false);
        let rows = dictation_rows(&[installed, missing], System::Other, "parakeet_tdt_v3_int8");
        assert_eq!(rows[0].active, cfg!(feature = "dictation"));
        assert!(!rows[1].active);
        // Le Mac garde sa dictée du système, le modèle n'y est pas utilisé.
        let mut mac = row("parakeet_tdt_v3", "dictation", false, true);
        mac.active = false;
        assert!(!dictation_rows(&[mac], System::Mac, "parakeet_tdt_v3")[1].active);
    }

    #[test]
    fn only_the_chosen_installed_model_is_in_use() {
        let installed = |id: &str| {
            let mut m = row(id, "dictation", false, false);
            m.installed = true;
            m
        };
        let all = [
            installed("parakeet_tdt_v3_int8"),
            installed("whisper_small_int8"),
            row("whisper_large_v3_turbo_int8", "dictation", false, false),
        ];
        let used = |chosen: &str| -> Vec<bool> {
            dictation_rows(&all, System::Other, chosen)
                .iter()
                .map(|m| m.active)
                .collect()
        };
        let engine = cfg!(feature = "dictation");
        assert_eq!(used("parakeet_tdt_v3_int8"), [engine, false, false]);
        assert_eq!(used("whisper_small_int8"), [false, engine, false]);
        // Choisi mais pas installé : aucun n'est utilisé, aucun autre ne
        // dicte à sa place.
        assert_eq!(used("whisper_large_v3_turbo_int8"), [false, false, false]);
        // Seule une ligne installée et non utilisée se choisit, et seulement
        // avec le moteur.
        let rows = dictation_rows(&all, System::Other, "parakeet_tdt_v3_int8");
        let choosable: Vec<bool> = rows
            .iter()
            .map(|m| dictation_choosable(m, row_state(m, None), System::Other))
            .collect();
        assert_eq!(choosable, [false, engine, false]);
        // Sur le Mac, la dictée ne se choisit pas dans l'app GPUI.
        let mac = dictation_rows(&all, System::Mac, "whisper_small_int8");
        assert!(mac
            .iter()
            .all(|m| !dictation_choosable(m, row_state(m, None), System::Mac)));
    }

    /// La table de la dictée ne se fige que sans le moteur : avec la feature
    /// `dictation` (sherpa-onnx lié), Linux et Windows la choisissent.
    #[test]
    fn the_dictation_table_is_frozen_only_without_the_dictation_engine() {
        assert_eq!(
            dictation_frozen(System::Other),
            !cfg!(feature = "dictation")
        );
    }

    #[test]
    fn parakeet_int8_has_the_scores_of_its_weights() {
        let int8 = Score::of("parakeet_tdt_v3_int8").unwrap();
        let mlx = Score::of("parakeet_tdt_v3").unwrap();
        assert_eq!(
            (int8.accuracy(), int8.speed()),
            (mlx.accuracy(), mlx.speed())
        );
    }

    #[test]
    fn whisper_int8_has_the_scores_of_its_weights() {
        for (int8, mlx) in [
            ("whisper_small_int8", "whisper_small_4bit"),
            ("whisper_large_v3_turbo_int8", "whisper_large_v3_turbo_4bit"),
        ] {
            let (int8, mlx) = (Score::of(int8).unwrap(), Score::of(mlx).unwrap());
            assert_eq!((int8.accuracy(), int8.speed()), (mlx.accuracy(), mlx.speed()));
        }
    }

    #[test]
    fn scores_follow_the_mac() {
        let p = Score::of("parakeet_tdt_v3").unwrap();
        assert_eq!((p.accuracy(), p.speed()), (95, Some(100)));
        let w = Score::of("whisper_tiny_4bit").unwrap();
        assert_eq!((w.accuracy(), w.speed()), (59, None));
        assert_eq!(Score::of("voxtral_realtime_4bit").unwrap().speed(), Some(2));
    }
}
