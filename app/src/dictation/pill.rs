//! La pilule de la dictée : une petite carte sobre en bas de l'écran, à
//! l'image de celle du Mac (`DictationView.swift`, `DictationWindow.swift` ;
//! spec Felt § 17).
//!
//! En haut, une rangée de 16 : à gauche le curseur de texte, le modèle et
//! son chargement ; au centre huit barres qui suivent la voix (« Copier »
//! à leur place quand le texte reste dans la pilule) ; à droite le délai et
//! la mémoire, puis la croix qui annule. Dessous, les derniers mots entendus
//! sur deux lignes (les provisoires plus pâles), écrits lettre à lettre, ou
//! un message centré.
//!
//! La vue ne fait que dessiner : la marche (`flow`) lui donne sa phase, le
//! contrôleur ses niveaux, et elle rend `PillEvent`. Elle ne prend jamais le
//! clavier.

use std::ops::Range;
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, px, size, App, Context, EventEmitter, Font, HighlightStyle, Hsla,
    IndentAdjustment, LineFragment, Pixels, SharedString, Size, StyledText, Task, Window,
};
use gpui_component::button::{ButtonCustomVariant, ButtonVariants};
use gpui_component::{ActiveTheme, Icon, Sizable};
use gpui_kit_assets::IconName;

use crate::dictation::audio::BANDS;
use crate::dictation::flow::{Phase, Transcript};
use crate::kit;
use crate::motion::cubic_bezier;
use crate::settings::controls::MEDIUM;
use crate::settings::models::mac_size;
use crate::theme::{self, Palette};

/// La carte (`DictationMetrics.width/height`).
pub const CARD: Size<Pixels> = size(px(300.0), px(76.0));
/// La marge transparente autour de la carte.
pub const MARGIN: f32 = 14.0;
/// La fenêtre : la carte et sa marge, 328 × 104.
pub const WINDOW: Size<Pixels> = size(px(300.0 + 2.0 * MARGIN), px(76.0 + 2.0 * MARGIN));
/// L'écart entre la carte et le bas de la zone visible de l'écran.
pub const BOTTOM: f32 = 24.0;

const CARD_W: f32 = 300.0;
const CARD_H: f32 = 76.0;
/// Les marges du contenu : 14 à gauche et à droite, 10 en haut et en bas.
const PADDING: f32 = 14.0;
const PADDING_V: f32 = 10.0;
/// La rangée du haut, puis l'écart avant le texte.
const ROW: f32 = 16.0;
const ROW_GAP: f32 = 6.0;
/// Deux lignes de texte.
const TEXT_HEIGHT: f32 = 32.0;
const FONT_SIZE: f32 = 12.0;
/// Une ligne de 12 du système, et l'interligne de 1 du Mac.
const LINE_HEIGHT: f32 = 15.0;
/// La largeur du texte : la carte moins ses marges, et une réserve.
const TEXT_WIDTH: f32 = CARD_W - 2.0 * PADDING - 8.0;

/// Les barres : 2,5 de large, 3 d'écart, de 4 (repos) à 16.
const BAR_WIDTH: f32 = 2.5;
const BAR_GAP: f32 = 3.0;
pub const REST: f32 = 4.0;
const TALLEST: f32 = 16.0;
/// La largeur des huit barres (41).
const SPAN: f32 = BANDS as f32 * BAR_WIDTH + (BANDS as f32 - 1.0) * BAR_GAP;
/// Une colline : les bandes graves (les plus fortes) au centre.
const HILL: [usize; BANDS] = [6, 4, 2, 0, 1, 3, 5, 7];
/// La montée rapide et la retombée douce des barres, par seconde.
const RISE: f32 = 28.0;
const FALL: f32 = 9.0;
/// Les côtés de la rangée : jusqu'aux barres, sans les recouvrir (≈ 109,5).
const SIDE: f32 = (CARD_W - 2.0 * PADDING - SPAN) / 2.0 - 6.0;

/// 60 images par seconde au plus.
const FRAME: Duration = Duration::from_micros(16_667);
/// La marge d'une image mesurée un peu courte.
const FRAME_SLACK: Duration = Duration::from_millis(2);
/// La zone de clic de la croix (WCAG 2.5.8), autour de son dessin de 16.
const CLOSE_TARGET: f32 = 24.0;
/// Le compteur du chargement se relit tous les dixièmes de seconde.
const LOADING_TICK: Duration = Duration::from_millis(100);

/// L'écriture lettre à lettre : rattrapée en 0,5 s, 25 lettres par seconde
/// au moins (`TypingReveal`).
const CATCH_UP: f64 = 0.5;
const MINIMUM_RATE: f64 = 25.0;

/// L'ouverture : la largeur depuis le centre, rapide puis un long ralenti ;
/// le contenu arrive un peu après (§ 17.5).
const OPEN_CURVE: (f32, f32, f32, f32) = (0.22, 1.0, 0.36, 1.0);
const OPEN: f32 = 0.5;
const OPEN_FADE: f32 = 0.28;
const OPEN_FADE_DELAY: f32 = 0.1;
/// La fermeture : le contenu part d'abord, puis la largeur.
const CLOSE_CURVE: (f32, f32, f32, f32) = (0.65, 0.0, 0.35, 1.0);
const CLOSE: f32 = 0.34;
const CLOSE_DELAY: f32 = 0.05;
const CLOSE_FADE: f32 = 0.12;
/// « Réduire les animations » : la largeur posée, en 0,15 s sans
/// mouvement ; le fondu gardé.
const REDUCED: f32 = 0.15;
/// Les courbes `easeOut` et `easeIn` de Core Animation.
const EASE_OUT: (f32, f32, f32, f32) = (0.0, 0.0, 0.58, 1.0);
const EASE_IN: (f32, f32, f32, f32) = (0.42, 0.0, 1.0, 1.0);

/// Ce que la pilule rend au contrôleur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillEvent {
    /// « Copier » (le texte gardé dans la pilule).
    Copy,
    /// La croix : la dictée s'annule.
    Close,
    /// La fermeture animée est finie (`PillView::leave`) : la fenêtre peut
    /// partir.
    Left,
}

/// Les mesures de la rangée du haut.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PillStats {
    /// Le modèle qui transcrit (`model_label`).
    pub model: Option<String>,
    /// Le temps de chargement du modèle, une fois chargé.
    pub load_time: Option<Duration>,
    /// Le modèle se charge : un compteur tourne.
    pub loading: bool,
    /// Le délai du dernier énoncé clos.
    pub latency: Option<Duration>,
    /// La mémoire occupée par le modèle, en octets.
    pub memory: Option<u64>,
    /// Le réglage « Délai et mémoire ».
    pub show_stats: bool,
}

/// Le texte des deux lignes tel qu'il est dessiné : ses couleurs par
/// morceaux, centré (un message) ou à gauche (la transcription).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PillLine {
    pub text: String,
    pub runs: Vec<(Range<usize>, Hsla)>,
    pub centered: bool,
}

impl PillLine {
    /// La couleur de l'octet `ix` du texte.
    pub fn color_at(&self, ix: usize) -> Hsla {
        self.runs
            .iter()
            .find(|(range, _)| range.contains(&ix))
            .map(|(_, color)| *color)
            .unwrap_or_default()
    }
}

/// Le nom court d'un modèle : son nom d'affichage jusqu'au premier « · »,
/// rogné (« Parakeet v3 · int8 » → « Parakeet v3 »).
pub fn model_label(display_name: &str) -> String {
    display_name
        .split('·')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// « 120 ms » sous la seconde, « 1,4 s » au-delà.
pub fn duration_text(d: Duration) -> String {
    let ms = d.as_secs_f64() * 1000.0;
    if ms.round() < 1000.0 {
        return format!("{} ms", ms.round() as u64);
    }
    let seconds = format!("{:.1}", ms / 1000.0);
    match dysflow::i18n::ui_lang() {
        dysflow::i18n::UiLang::Fr => format!("{} s", seconds.replace('.', ",")),
        dysflow::i18n::UiLang::En => format!("{seconds} s"),
    }
}

/// « 120 ms · 506 Mo » : chacun absent tant qu'il n'est pas connu.
pub fn stats_text(latency: Option<Duration>, memory: Option<u64>) -> Option<String> {
    let parts: Vec<String> = [latency.map(duration_text), memory.map(mac_size)]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Le mouvement des barres : une montée rapide, une retombée douce
/// (`BarMotion`).
#[derive(Debug, Default)]
struct Bars {
    levels: [f32; BANDS],
    last: Option<Instant>,
}

impl Bars {
    fn step(&mut self, goal: [f32; BANDS], now: Instant, smooth: bool) {
        let last = self.last.replace(now);
        let Some(last) = last.filter(|_| smooth) else {
            self.levels = goal;
            return;
        };
        let dt = now.saturating_duration_since(last).as_secs_f32().min(0.1);
        for (level, goal) in self.levels.iter_mut().zip(goal) {
            let rate = if goal > *level { RISE } else { FALL };
            *level += (goal - *level) * (rate * dt).min(1.0);
        }
    }

    fn rest(&mut self) {
        *self = Bars::default();
    }

    fn heights(&self) -> [f32; BANDS] {
        self.levels
            .map(|l| REST + (TALLEST - REST) * l.clamp(0.0, 1.0))
    }
}

/// Les huit hauteurs visées (0 à 1) d'après les bandes : la colline.
fn hill(bands: [f32; BANDS]) -> [f32; BANDS] {
    HILL.map(|i| bands[i])
}

/// L'écriture lettre à lettre des mots nouveaux (`TypingReveal`) : les mots
/// écrits le restent, seuls les mots en plus s'écrivent ; sur deux lignes
/// pleines, le texte monte d'une ligne entière.
#[derive(Debug, Default)]
struct Reveal {
    target: String,
    shown: f64,
    rate: f64,
    last: Option<Instant>,
    /// Le premier mot affiché (les précédents sont montés hors de la carte).
    first_word: usize,
    start_cache: Option<(String, usize)>,
}

impl Reveal {
    fn reset(&mut self) {
        *self = Reveal::default();
    }

    fn typing(&self) -> bool {
        (self.shown as usize) < self.target.chars().count()
    }

    /// Le nombre de lettres de `text` écrites à l'instant `now`.
    fn visible(&mut self, text: &str, now: Instant, animated: bool) -> usize {
        let count = text.chars().count() as f64;
        if text != self.target {
            self.shown = kept(&self.target, self.shown as usize, text) as f64;
            self.target = text.to_string();
            self.rate = MINIMUM_RATE.max((count - self.shown) / CATCH_UP);
        }
        if !animated {
            self.shown = count;
        } else if let Some(last) = self.last {
            let dt = now.saturating_duration_since(last).as_secs_f64().min(0.1);
            self.shown = count.min(self.shown + self.rate * dt);
        }
        self.last = Some(now);
        self.shown as usize
    }

    /// Où commence l'affichage de `text` (en lettres) : au premier mot
    /// gardé ; sur deux lignes pleines, une ligne entière plus loin. Il ne
    /// recule jamais pendant une dictée. `lines` mesure un texte : son
    /// nombre de lignes, et le début de sa deuxième (en octets).
    fn start(&mut self, text: &str, lines: impl Fn(&str) -> (usize, Option<usize>)) -> usize {
        if let Some((cached, start)) = &self.start_cache {
            if cached == text {
                return *start;
            }
        }
        let count = text.chars().count();
        let mut start = end_of_words(self.first_word, text);
        if start > 0 && start < count {
            start += 1; // après l'espace
        }
        if start >= count {
            start = 0;
            self.first_word = 0;
        }
        loop {
            let rest: String = text.chars().skip(start).collect();
            let shown = if start > 0 {
                format!("…{rest}")
            } else {
                rest
            };
            let (n, second) = lines(&shown);
            if n <= 2 {
                break;
            }
            // Deux lignes pleines : la première monte hors de la carte.
            let Some(second) = second else { break };
            let advance = shown[..second].chars().count() - usize::from(start > 0);
            if advance == 0 {
                break;
            }
            let prefix: String = text.chars().skip(start).take(advance).collect();
            let words = prefix.split(' ').filter(|w| !w.is_empty()).count();
            if words == 0 {
                break;
            }
            self.first_word += words;
            start = end_of_words(self.first_word, text);
            if start < count {
                start += 1;
            }
        }
        self.start_cache = Some((text.to_string(), start));
        start
    }
}

/// Ce qui reste écrit de `new` quand il remplace `old`, dont `shown`
/// lettres étaient écrites : le début commun, et au moins autant de mots
/// entiers qu'il y en avait d'écrits (corrigés sur place).
fn kept(old: &str, shown: usize, new: &str) -> usize {
    let common = shown.min(
        old.chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .count(),
    );
    let written: String = old.chars().take(shown).collect();
    let mut words = written.split(' ').filter(|w| !w.is_empty()).count();
    if shown < old.chars().count() && !written.is_empty() && !written.ends_with(' ') {
        words = words.saturating_sub(1);
    }
    new.chars()
        .count()
        .min(common.max(end_of_words(words, new)))
}

/// La fin (en lettres) des `count` premiers mots de `text`.
fn end_of_words(count: usize, text: &str) -> usize {
    if count == 0 {
        return 0;
    }
    let (mut seen, mut in_word) = (0, false);
    for (i, c) in text.chars().enumerate() {
        if c == ' ' {
            if in_word {
                seen += 1;
                if seen == count {
                    return i;
                }
            }
            in_word = false;
        } else {
            in_word = true;
        }
    }
    text.chars().count()
}

/// L'attente avant l'image suivante : aucune si la dernière date d'une
/// image (à `FRAME_SLACK` près : un écran à 60 Hz mesure parfois un peu
/// moins de 16,67 ms, et attendre le ferait tomber à l'image d'après, vers
/// 30 i/s) ; le reste de l'intervalle quand les images viennent plus vite
/// (écran à 120 Hz).
fn frame_wait(since: Option<Duration>) -> Option<Duration> {
    let since = since?;
    (since + FRAME_SLACK < FRAME).then(|| FRAME - since)
}

/// L'invitation : `chrome` à 0,7 comme le Mac, 0,8 sur la page claire, où
/// 0,7 resterait sous 4,5:1 (WCAG AA ; Ruling 12).
fn placeholder_alpha(p: &Palette) -> f32 {
    if p.name == crate::theme::LIGHT.name {
        0.8
    } else {
        0.7
    }
}

/// L'octet de la lettre `chars` de `text`.
fn byte_of(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

/// La fermeture en cours : son départ, et d'où partent la largeur et
/// l'opacité.
#[derive(Debug, Clone, Copy)]
struct Leaving {
    at: Instant,
    width: f32,
    opacity: f32,
}

pub struct PillView {
    phase: Phase,
    transcript: Transcript,
    stats: PillStats,
    /// Les dernières bandes du spectre, du grave à l'aigu.
    bands: [f32; BANDS],
    bars: Bars,
    reveal: Reveal,
    loading_since: Option<Instant>,
    opened: Instant,
    leaving: Option<Leaving>,
    /// Le dernier rendu : son heure, sa largeur, son opacité, son texte.
    last_render: Option<Instant>,
    width: f32,
    opacity: f32,
    line: PillLine,
    bars_live: bool,
    /// L'image suivante, attendue pour ne pas dépasser 60 i/s.
    tick: Option<Task<()>>,
    loading_tick: Option<Task<()>>,
    _left: Option<Task<()>>,
}

impl EventEmitter<PillEvent> for PillView {}

impl PillView {
    /// Une pilule qui s'ouvre (§ 17.5) : rien n'est encore entendu.
    pub fn new(cx: &mut Context<Self>) -> Self {
        PillView {
            phase: Phase::Preparing { download: None },
            transcript: Transcript::default(),
            stats: PillStats::default(),
            bands: [0.0; BANDS],
            bars: Bars::default(),
            reveal: Reveal::default(),
            loading_since: None,
            opened: cx.background_executor().now(),
            leaving: None,
            last_render: None,
            width: 0.0,
            opacity: 0.0,
            line: PillLine::default(),
            bars_live: false,
            tick: None,
            loading_tick: None,
            _left: None,
        }
    }

    /// Le nom accessible de la croix.
    pub fn close_label() -> SharedString {
        dysflow::tr!("Cancel dictation", "Annuler la dictée").into()
    }

    /// Ce que la marche montre : la phase, le texte, les mesures.
    pub fn set(
        &mut self,
        phase: Phase,
        transcript: Transcript,
        stats: PillStats,
        cx: &mut Context<Self>,
    ) {
        // Une nouvelle dictée part d'un texte vide : l'écriture repart de zéro.
        if transcript.text().is_empty() && !matches!(phase, Phase::Holding(_)) {
            self.reveal.reset();
        }
        if stats.loading {
            if self.loading_since.is_none() {
                self.loading_since = Some(cx.background_executor().now());
            }
        } else {
            self.loading_since = None;
            self.loading_tick = None;
        }
        if phase != Phase::Listening {
            self.bands = [0.0; BANDS];
        }
        self.phase = phase;
        self.transcript = transcript;
        self.stats = stats;
        cx.notify();
    }

    /// Les bandes de la dernière tranche du spectre (0 à 1, du grave à
    /// l'aigu). Hors écoute, elles ne bougent rien.
    pub fn set_levels(&mut self, levels: [f32; BANDS], cx: &mut Context<Self>) {
        if self.phase == Phase::Listening {
            self.bands = levels;
            cx.notify();
        }
    }

    /// La fermeture animée (§ 17.5), puis `PillEvent::Left`.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if self.leaving.is_some() {
            return;
        }
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let (width, opacity) = self.geometry(now, reduce);
        self.leaving = Some(Leaving {
            at: now,
            width,
            opacity,
        });
        let total = if reduce {
            REDUCED.max(CLOSE_FADE)
        } else {
            (CLOSE_DELAY + CLOSE).max(CLOSE_FADE)
        };
        let timer = cx
            .background_executor()
            .timer(Duration::from_secs_f32(total));
        self._left = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |_, cx| cx.emit(PillEvent::Left));
        }));
        cx.notify();
    }

    /// Le texte dessiné au dernier rendu.
    pub fn line(&self) -> &PillLine {
        &self.line
    }

    /// Les hauteurs des huit barres au dernier rendu, de gauche à droite.
    pub fn bar_heights(&self) -> [f32; BANDS] {
        self.bars.heights()
    }

    /// Les barres ont demandé une image de plus au dernier rendu.
    pub fn bars_animating(&self) -> bool {
        self.bars_live
    }

    /// La largeur de la carte au dernier rendu.
    pub fn card_width(&self) -> f32 {
        self.width
    }

    /// La largeur de la carte et l'opacité du contenu à l'instant `now`.
    fn geometry(&self, now: Instant, reduce: bool) -> (f32, f32) {
        let since = |at: Instant| now.saturating_duration_since(at).as_secs_f32();
        let progress = |t: f32, delay: f32, duration: f32| ((t - delay) / duration).clamp(0.0, 1.0);
        match self.leaving {
            None => {
                let t = since(self.opened);
                let width = if reduce {
                    CARD_W
                } else {
                    CARD_W * cubic_bezier(OPEN_CURVE, progress(t, 0.0, OPEN))
                };
                let delay = if reduce { 0.0 } else { OPEN_FADE_DELAY };
                let opacity = cubic_bezier(EASE_OUT, progress(t, delay, OPEN_FADE));
                (width, opacity)
            }
            Some(leaving) => {
                let t = since(leaving.at);
                let width = if reduce {
                    0.0
                } else {
                    leaving.width
                        * (1.0 - cubic_bezier(CLOSE_CURVE, progress(t, CLOSE_DELAY, CLOSE)))
                };
                let opacity =
                    leaving.opacity * (1.0 - cubic_bezier(EASE_IN, progress(t, 0.0, CLOSE_FADE)));
                (width, opacity)
            }
        }
    }

    /// L'ouverture ou la fermeture bouge encore.
    fn moving(&self, now: Instant, reduce: bool) -> bool {
        let (at, total) = match self.leaving {
            None => (
                self.opened,
                if reduce {
                    OPEN_FADE
                } else {
                    OPEN.max(OPEN_FADE_DELAY + OPEN_FADE)
                },
            ),
            Some(l) => (
                l.at,
                if reduce {
                    CLOSE_FADE
                } else {
                    (CLOSE_DELAY + CLOSE).max(CLOSE_FADE)
                },
            ),
        };
        now.saturating_duration_since(at).as_secs_f32() < total
    }

    /// Une image de plus, à 60 i/s au plus : tout de suite si la dernière
    /// date d'au moins une image, sinon après le reste de l'intervalle.
    fn next_frame(&mut self, since: Option<Duration>, window: &mut Window, cx: &mut Context<Self>) {
        match frame_wait(since) {
            Some(wait) => {
                if self.tick.is_none() {
                    let timer = cx.background_executor().timer(wait);
                    self.tick = Some(cx.spawn(async move |this, cx| {
                        timer.await;
                        let _ = this.update(cx, |view, cx| {
                            view.tick = None;
                            cx.notify();
                        });
                    }));
                }
            }
            None => window.request_animation_frame(),
        }
    }

    /// Le compteur du chargement se relit dans un dixième de seconde.
    fn tick_loading(&mut self, cx: &mut Context<Self>) {
        if self.loading_tick.is_some() {
            return;
        }
        let timer = cx.background_executor().timer(LOADING_TICK);
        self.loading_tick = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |view, cx| {
                view.loading_tick = None;
                cx.notify();
            });
        }));
    }

    /// Ce que disent les deux lignes à la place du texte.
    fn status(&self) -> Option<String> {
        match &self.phase {
            Phase::Preparing {
                download: Some(fraction),
            } => {
                let percent = (fraction * 100.0).round() as i64;
                Some(dysflow::tr!(
                    en = "Installing the language… {}%",
                    fr = "Installation de la langue… {} %",
                    percent
                ))
            }
            Phase::Notice(message) | Phase::Failed(message) => Some(message.clone()),
            _ => None,
        }
    }

    /// Le texte des deux lignes, et s'il reste des lettres à écrire.
    fn compose(&mut self, p: &Palette, now: Instant, reduce: bool, font: &Font, cx: &App) -> bool {
        if let Some(status) = self.status() {
            self.line = PillLine {
                runs: vec![(0..status.len(), p.text())],
                text: status,
                centered: true,
            };
            return false;
        }
        // Le texte gardé (« Copier ») est tout entier arrêté.
        let (text, settled) = match &self.phase {
            Phase::Holding(held) => {
                let held = held.trim().to_string();
                let n = held.chars().count();
                (held, n)
            }
            _ => (
                self.transcript.text(),
                self.transcript.committed.trim().chars().count(),
            ),
        };
        if text.is_empty() {
            let placeholder = dysflow::tr!(
                "Speak, and the text appears here.",
                "Parlez, le texte s'écrit ici."
            );
            self.line = PillLine {
                text: placeholder.to_string(),
                runs: vec![(
                    0..placeholder.len(),
                    p.chrome().opacity(placeholder_alpha(p)),
                )],
                centered: true,
            };
            return false;
        }

        let shown = self.reveal.visible(&text, now, !reduce);
        let full: String = text.chars().take(shown).collect();
        let text_system = cx.text_system().clone();
        let lines = |s: &str| {
            let mut wrapper = text_system.line_wrapper(font.clone(), px(FONT_SIZE));
            let fragments = [LineFragment::text(s)];
            let breaks: Vec<usize> = wrapper
                .wrap_line(&fragments, px(TEXT_WIDTH), IndentAdjustment::NoIndent)
                .map(|b| b.ix)
                .collect();
            (breaks.len() + 1, breaks.first().copied())
        };
        let start = self.reveal.start(&full, lines).min(full.chars().count());
        let settled_end = settled.min(full.chars().count());

        let mut line = String::new();
        let mut runs = Vec::new();
        if start > 0 {
            line.push('…');
            runs.push((0..line.len(), p.text()));
        }
        let from = byte_of(&full, start);
        let middle = byte_of(&full, settled_end.max(start));
        if from < middle {
            let at = line.len();
            line.push_str(&full[from..middle]);
            runs.push((at..line.len(), p.text()));
        }
        if middle < full.len() {
            let at = line.len();
            line.push_str(&full[middle..]);
            runs.push((at..line.len(), p.chrome()));
        }
        self.line = PillLine {
            text: line,
            runs,
            centered: false,
        };
        self.reveal.typing()
    }

    /// Les huit barres, centrées sur la rangée.
    fn bars_element(&self, p: &Palette) -> impl IntoElement {
        let color = p.text().opacity(if self.phase == Phase::Listening {
            0.9
        } else {
            0.4
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(BAR_GAP))
            .w(px(SPAN))
            .h(px(TALLEST))
            .children(self.bars.heights().map(|h| {
                div()
                    .flex_none()
                    .w(px(BAR_WIDTH))
                    .h(px(h))
                    .rounded(px(BAR_WIDTH / 2.0))
                    .bg(color)
            }))
    }

    /// À gauche : le curseur de texte, le modèle, son chargement.
    fn left(&self, p: &Palette, now: Instant) -> impl IntoElement {
        let model = self.stats.model.clone().map(|name| {
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(10.0))
                .font_weight(MEDIUM)
                .text_color(p.chrome().opacity(0.8))
                .child(name)
        });
        // « Copier » prend la place des barres : le chargement s'efface
        // pour lui laisser la largeur (la dictée est finie).
        let holding = matches!(self.phase, Phase::Holding(_));
        let loading = self
            .loading_since
            .filter(|_| !holding)
            .map(|since| (now.saturating_duration_since(since), true))
            .or(self
                .stats
                .load_time
                .filter(|_| !holding)
                .map(|took| (took, false)));
        let load = loading.map(|(took, loading)| {
            let color = p.chrome().opacity(if loading { 1.0 } else { 0.8 });
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.0))
                .text_color(color)
                .child(Icon::new(IconName::Hourglass).with_size(px(8.0)))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(MEDIUM)
                        .font_features(kit::tabular())
                        .whitespace_nowrap()
                        .child(duration_text(took)),
                )
        });
        div()
            .absolute()
            .left_0()
            .top_0()
            .h(px(ROW))
            .w(px(SIDE))
            .flex()
            .items_center()
            .gap(px(6.0))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(14.0))
                    .text_color(p.bar_ink())
                    .child(Icon::new(IconName::TextCursor).with_size(px(10.0))),
            )
            .children(model)
            .children(load)
    }

    /// À droite : le délai et la mémoire, puis la croix.
    fn right(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let stats = self
            .stats
            .show_stats
            // Le texte gardé : les mesures laissent la place à « Copier ».
            .then_some(())
            .filter(|_| !matches!(self.phase, Phase::Holding(_)))
            .and_then(|_| stats_text(self.stats.latency, self.stats.memory))
            .map(|text| {
                div()
                    .whitespace_nowrap()
                    .text_size(px(10.0))
                    .font_weight(MEDIUM)
                    .font_features(kit::tabular())
                    .text_color(p.chrome().opacity(0.8))
                    .child(text)
            });
        // La cible fait 24 × 24, le dessin (et son fond de survol) 16 × 16 au
        // centre ; les marges négatives gardent le dessin à sa place.
        let colors = kit::bar_colors(p);
        let inset = (CLOSE_TARGET - ROW) / 2.0;
        let close = div()
            .group("pill-close")
            .flex_none()
            .mx(px(-inset))
            .debug_selector(|| "pill-close".to_string())
            .child(
                kit::bar_button("pill-close", false, cx)
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(gpui::transparent_black())
                            .foreground(colors.foreground)
                            .hover(gpui::transparent_black())
                            .active(gpui::transparent_black()),
                    )
                    .size(px(CLOSE_TARGET))
                    .min_w(px(CLOSE_TARGET))
                    .h(px(CLOSE_TARGET))
                    .px_0()
                    .accessibility_label(Self::close_label())
                    .child(
                        div()
                            .id("pill-close-glyph")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(ROW))
                            .rounded(px(4.0))
                            .group_hover("pill-close", |s| s.bg(colors.hover))
                            .group_active("pill-close", |s| s.bg(colors.pressed))
                            .child(
                                Icon::new(IconName::X)
                                    .with_size(px(10.0))
                                    .text_color(p.chrome()),
                            ),
                    )
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PillEvent::Close))),
            );
        div()
            .absolute()
            .right_0()
            .top_0()
            .h(px(ROW))
            .w(px(SIDE))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .children(stats)
            .child(close)
    }
}

impl Render for PillView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::colors(cx);
        let now = cx.background_executor().now();
        // Réduire les animations : l'option que `desktop::apply` pose.
        let reduce = cx.reduce_motion();
        let since = self.last_render.map(|at| now.saturating_duration_since(at));
        self.last_render = Some(now);

        let (width, opacity) = self.geometry(now, reduce);
        self.width = width;
        self.opacity = opacity;

        // Les barres : en écoute seulement, au pas de l'écran.
        let live = self.phase == Phase::Listening && self.leaving.is_none();
        if live {
            self.bars.step(hill(self.bands), now, !reduce);
        } else {
            self.bars.rest();
        }
        self.bars_live = live;

        let font = Font {
            weight: MEDIUM,
            ..gpui::font(cx.theme().font_family.clone())
        };
        let typing = self.compose(p, now, reduce, &font, cx);
        if live || typing || self.moving(now, reduce) {
            self.next_frame(since, window, cx);
        }
        if self.loading_since.is_some() {
            self.tick_loading(cx);
        }

        let holding = matches!(self.phase, Phase::Holding(_));
        let center = if holding {
            div()
                .debug_selector(|| "pill-copy".to_string())
                .child(
                    kit::button("pill-copy", kit::Kind::Primary, true, p, cx)
                        .h(px(22.0))
                        .px(px(10.0))
                        .tab_stop(false)
                        .child(
                            div()
                                .text_size(px(12.0))
                                .child(dysflow::tr!("Copy", "Copier")),
                        )
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PillEvent::Copy))),
                )
                .into_any_element()
        } else {
            self.bars_element(p).into_any_element()
        };

        let line = &self.line;
        let text = StyledText::new(line.text.clone()).with_highlights(
            line.runs
                .iter()
                .map(|(range, color)| {
                    (
                        range.clone(),
                        HighlightStyle {
                            color: Some(*color),
                            ..Default::default()
                        },
                    )
                })
                .collect::<Vec<_>>(),
        );

        let content = div()
            .absolute()
            .top_0()
            .left(px((width - CARD_W) / 2.0))
            .w(px(CARD_W))
            .h(px(CARD_H))
            .px(px(PADDING))
            .py(px(PADDING_V))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .opacity(opacity)
            .font_family(cx.theme().font_family.clone())
            .child(
                div()
                    .relative()
                    .h(px(ROW))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(center)
                    .child(self.left(p, now))
                    .child(self.right(p, cx)),
            )
            .child(
                div()
                    .h(px(TEXT_HEIGHT))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .text_size(px(FONT_SIZE))
                            .line_height(px(LINE_HEIGHT))
                            .font_weight(MEDIUM)
                            .line_clamp(2)
                            .when(line.centered, |this| this.text_center())
                            .child(text),
                    ),
            );

        div()
            .id("pill")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("pill-card")
                    .relative()
                    .flex_none()
                    .w(px(width))
                    .h(px(CARD_H))
                    .rounded(px(16.0))
                    .overflow_hidden()
                    .bg(p.background())
                    .child(content)
                    // Le filet par-dessus : il ne décale pas le contenu.
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .rounded(px(16.0))
                            .border_1()
                            .border_color(p.border()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_the_macs() {
        assert_eq!(WINDOW, size(px(328.0), px(104.0)));
        assert_eq!(CARD, size(px(300.0), px(76.0)));
        assert_eq!(SPAN, 41.0);
        assert!((SIDE - 109.5).abs() < 1e-3);
    }

    #[test]
    fn durations_and_sizes_read_like_the_mac() {
        dysflow::i18n::with_ui_lang(dysflow::i18n::UiLang::Fr, || {
            assert_eq!(duration_text(Duration::from_millis(120)), "120 ms");
            assert_eq!(duration_text(Duration::from_millis(1400)), "1,4 s");
            assert_eq!(
                stats_text(Some(Duration::from_millis(120)), Some(506_000_000)).as_deref(),
                Some("120 ms · 506 Mo")
            );
            assert_eq!(stats_text(None, None), None);
        });
        dysflow::i18n::with_ui_lang(dysflow::i18n::UiLang::En, || {
            assert_eq!(duration_text(Duration::from_millis(1400)), "1.4 s");
        });
    }

    #[test]
    fn frames_are_capped_at_60_per_second_without_halving_a_60_hz_screen() {
        let ms = |v: f64| Some(Duration::from_secs_f64(v / 1000.0));
        assert_eq!(frame_wait(None), None, "la première image, tout de suite");
        assert_eq!(frame_wait(ms(16.5)), None, "60 Hz mesuré un peu court");
        assert_eq!(frame_wait(ms(16.7)), None);
        let wait = frame_wait(ms(8.3)).expect("120 Hz : on attend");
        assert!(
            (wait.as_secs_f64() * 1000.0 - 8.367).abs() < 0.01,
            "{wait:?}"
        );
    }

    #[test]
    fn the_invitation_reads_at_aa_contrast() {
        use crate::theme::{contrast, Tint, CONTRAST, DARK, LIGHT};
        for p in [&LIGHT, &DARK, &CONTRAST] {
            let ink = Tint {
                color: p.chrome,
                alpha: placeholder_alpha(p),
            }
            .over(p.background);
            let ratio = contrast(ink, p.background);
            assert!(ratio >= 4.5, "{} : {ratio:.2}:1", p.name);
        }
        assert_eq!(placeholder_alpha(&DARK), 0.7, "0,7 du Mac gardé en sombre");
    }

    #[test]
    fn the_model_name_stops_at_the_dot() {
        assert_eq!(model_label("Parakeet v3 · int8"), "Parakeet v3");
        assert_eq!(model_label("Whisper tiny"), "Whisper tiny");
    }

    #[test]
    fn bars_rise_fast_and_fall_slowly() {
        let t0 = Instant::now();
        let mut bars = Bars::default();
        bars.step([0.0; BANDS], t0, true);
        bars.step([1.0; BANDS], t0 + Duration::from_millis(20), true);
        let risen = bars.levels[0];
        assert!((risen - 0.56).abs() < 1e-3, "{risen}");
        bars.step([0.0; BANDS], t0 + Duration::from_millis(40), true);
        assert!((bars.levels[0] - risen * (1.0 - 0.18)).abs() < 1e-3);
        // Réduire les animations : posées sans lissage.
        bars.step([0.3; BANDS], t0 + Duration::from_millis(60), false);
        assert_eq!(bars.levels, [0.3; BANDS]);
        assert_eq!(
            hill([0., 1., 2., 3., 4., 5., 6., 7.]),
            [6., 4., 2., 0., 1., 3., 5., 7.]
        );
    }

    #[test]
    fn typing_keeps_written_words_and_catches_up() {
        let t0 = Instant::now();
        let mut r = Reveal::default();
        assert_eq!(r.visible("Bonjour", t0, true), 0);
        let half = r.visible("Bonjour", t0 + Duration::from_millis(100), true);
        assert_eq!(half, 2, "25 lettres par seconde au moins");
        // Chaque image avance d'un dixième de seconde au plus.
        let mut shown = half;
        for i in 2..=10 {
            shown = r.visible("Bonjour", t0 + Duration::from_millis(100 * i), true);
        }
        assert_eq!(shown, 7);
        // Un mot corrigé sur place : rien ne se réécrit.
        assert_eq!(r.visible("Bonsoir à", t0 + Duration::from_secs(1), true), 7);
        assert_eq!(kept("Yeah ok", 7, "Yes ok"), 6);
        // Sans animation : tout de suite.
        let mut r = Reveal::default();
        assert_eq!(r.visible("Bonjour à tous", t0, false), 14);
    }

    #[test]
    fn a_full_text_rises_by_whole_lines() {
        // Une ligne de 10 lettres au plus, coupée aux espaces.
        let lines = |s: &str| {
            let mut breaks = Vec::new();
            let (mut line_start, mut last_space) = (0, None);
            for (i, c) in s.char_indices() {
                if c == ' ' {
                    last_space = Some(i + 1);
                }
                if s[line_start..i + c.len_utf8()].chars().count() > 10 {
                    if let Some(at) = last_space.filter(|at| *at > line_start) {
                        breaks.push(at);
                        line_start = at;
                    }
                }
            }
            (breaks.len() + 1, breaks.first().copied())
        };
        let mut r = Reveal::default();
        assert_eq!(
            r.start("un deux trois", lines),
            0,
            "deux lignes : tout tient"
        );
        let start = r.start("un deux trois quatre cinq six", lines);
        assert!(start > 0, "la première ligne est montée");
        let text = "un deux trois quatre cinq six";
        let rest: String = text.chars().skip(start).collect();
        assert!(lines(&format!("…{rest}")).0 <= 2);
        // Il ne recule jamais pendant la dictée.
        assert!(r.start("un deux trois quatre cinq six sept", lines) >= start);
    }
}
