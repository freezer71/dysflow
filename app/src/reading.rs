//! La vue de lecture : le document mis en lignes et la vue qui suit la
//! lecture, comme le lecteur Mac (style Felt).
//!
//! Sous le texte, deux calques arrondis : la bande, sous la ligne lue
//! (réglage « règle »), et la pastille, serrée aux glyphes du mot lu. Pendant
//! la lecture, ils glissent d'un mot à l'autre (`motion`) et la pastille se
//! remplit jusqu'au point de la voix ; ailleurs, ils se posent. La règle bleue
//! d'avant n'existe plus : la bande la remplace. Le texte déjà lu passe à
//! l'encre `past`, le mot lu à `word_text`.
//!
//! Une image de plus n'est demandée que tant qu'un calque ou le défilement
//! glisse ; arrivés, plus rien ne tourne.
//!
//! Le fil du lecteur publie un instantané ; une tâche GPUI le relit (16 ms
//! pendant la lecture, 250 ms sinon) et ne redessine que s'il a changé. La
//! mise en page (`layout::lay_out`) n'est refaite que si le document, la
//! largeur, la police, sa taille ou l'interligne changent ; les largeurs de
//! mots mesurées restent en cache d'une mise en page à l'autre.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dysflow::config::{READING_SIZE_DEFAULT, READING_SIZE_MAX, READING_SIZE_MIN};
use dysflow::reader::command::Command;
use dysflow::reader::handle::Request;
use dysflow::reader::settings::SettingsView;
use dysflow::reader::view::{BlockKindView, DocView, Snapshot, WordView};
use gpui::{
    div, fill, font, point, px, relative, size, App, Bounds, ContentMask, Context, Corners,
    DispatchPhase, Element, ElementId, Entity, Font, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, ParentElement, Pixels,
    Point, Render, ScrollDelta, ScrollEvent, ShapedLine, SharedString, StrikethroughStyle, Style,
    Styled, Task, TextAlign, TextRun, UnderlineStyle, Window, WindowTextSystem,
};

use crate::layout::{felt_space, lay_out, BlockSpace, Layout, Line, Measure, WordBox};
use crate::motion::{is_far, wipe_rect, Rect, Track, BAND_GLIDE, PILL_GLIDE, SCROLL_GLIDE};
use crate::session::Session;
use crate::theme::{self, Palette};

/// Le bord du texte de chaque côté, comme sur le Mac : 22
/// (`PanelGeometry.horizontalPadding`) + 4 (`textContainerInset.width`) + 5
/// (`lineFragmentPadding`).
pub const SIDE: f32 = 31.0;
/// L'air au-dessus du texte, et sous lui (`textContainerInset.height`).
pub const TOP: f32 = 8.0;
/// La colonne la plus large : la fenêtre du Mac fait 760 au plus.
pub const COLUMN_MAX: f32 = 760.0 - 2.0 * SIDE;
/// L'air autour du mot, dans son fond arrondi (`ReadingTextView.pillPadding`).
const PILL_PAD: (f32, f32) = (5.0, 4.0);
/// Le rayon le plus grand de la pastille et de la bande ; au-dessous, la
/// moitié de leur hauteur (`ReadingUnderlay.swift:56-59`).
const PILL_RADIUS: f32 = 9.0;
const BAND_RADIUS: f32 = 12.0;
/// La bande déborde la boîte des glyphes de 7 en hauteur (`pad.height + 3`,
/// `ReadingTextView.swift:342`).
const BAND_PAD: f32 = PILL_PAD.1 + 3.0;
/// …et la colonne de 9 de chaque côté : le bord de la vue de texte du Mac
/// (4 + 5).
const BAND_SIDE: f32 = 9.0;
/// La ligne lue se tient à 35 % de la hauteur de la vue
/// (`ReadingTextView.keepLineInPlace`) : dans le tiers haut.
const ANCHOR: f32 = 0.35;
/// Relecture de l'instantané pendant la lecture, et sinon.
const FAST: Duration = Duration::from_millis(16);
const SLOW: Duration = Duration::from_millis(250);
/// La taille du code (en bloc et en ligne), en part de la taille de lecture.
const MONO_SCALE: f32 = 0.85;
/// Au-delà, le cache des largeurs repart de zéro.
const CACHE_LIMIT: usize = 100_000;

/// La vue suit-elle la lecture ? Repris de `FollowPolicy.swift` : un
/// défilement à la main suspend le suivi ; il reprend à la prochaine
/// commande de lecture, ou quand la voix passe à une nouvelle phrase après
/// quatre secondes sans défilement.
#[derive(Debug, Default)]
struct FollowPolicy {
    suspended: bool,
    last_user_scroll: Option<Instant>,
}

impl FollowPolicy {
    const QUIET_DELAY: Duration = Duration::from_secs(4);

    fn user_scrolled(&mut self, now: Instant) {
        self.suspended = true;
        self.last_user_scroll = Some(now);
    }

    fn resume(&mut self) {
        self.suspended = false;
    }

    fn should_follow(&mut self, new_sentence: bool, now: Instant) -> bool {
        let quiet = self
            .last_user_scroll
            .is_none_or(|at| now.saturating_duration_since(at) >= Self::QUIET_DELAY);
        if self.suspended && new_sentence && quiet {
            self.suspended = false;
        }
        !self.suspended
    }
}

/// Ce qui distingue deux mesures de texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct TextStyle {
    bold: bool,
    italic: bool,
    mono: bool,
    /// Taille en centièmes de pixel.
    size: u32,
}

/// La police des réglages, et ce qui en découle pour chaque genre de bloc.
#[derive(Debug, Clone, PartialEq)]
struct Fonts {
    family: SharedString,
    /// La police à chasse fixe du code : celle du thème de gpui-component,
    /// qui ne garde la police du système que si elle est installée (sinon
    /// une autre, puis `.SystemUIFont`). Aucune n'est écrite en dur ici.
    mono: SharedString,
    size: f32,
    /// Hauteur de ligne en multiple de la taille, comme l'app Swift :
    /// 1,35 plus 0,25 par cran d'interligne.
    line_multiple: f32,
}

impl Fonts {
    fn of(settings: &SettingsView, cx: &App) -> Self {
        let size = if settings.reading_size.is_finite() && settings.reading_size > 0.0 {
            settings
                .reading_size
                .clamp(READING_SIZE_MIN, READING_SIZE_MAX)
        } else {
            READING_SIZE_DEFAULT
        };
        let family = crate::fonts::family(&settings.reading_font);
        let mono = cx
            .try_global::<gpui_component::Theme>()
            .map(|theme| theme.mono_font_family.clone())
            .unwrap_or_else(|| ".SystemUIFont".into());
        Fonts {
            family: family.into(),
            mono,
            size,
            line_multiple: 1.35 + 0.25 * settings.line_spacing.min(3) as f32,
        }
    }

    /// La taille du texte d'un bloc : les titres plus grands, le code et
    /// les tableaux à 0,85 (`DocumentLayout.swift:43`).
    fn size_of(&self, kind: &BlockKindView) -> f32 {
        match kind {
            BlockKindView::Heading { level: 1 } => self.size * 1.6,
            BlockKindView::Heading { level: 2 } => self.size * 1.35,
            BlockKindView::Heading { .. } => self.size * 1.15,
            BlockKindView::Code { .. } | BlockKindView::TableRow { .. } => self.size * MONO_SCALE,
            _ => self.size,
        }
    }

    /// La hauteur de ligne avant toute mesure de la police : une hauteur
    /// naturelle estimée à 1,3 fois la taille.
    fn estimated_line_height(&self, kind: &BlockKindView) -> f32 {
        1.3 * self.size_of(kind) * self.line_multiple
    }

    fn style(&self, word: Option<&WordView>, kind: &BlockKindView) -> TextStyle {
        let verbatim = matches!(
            kind,
            BlockKindView::Code { .. } | BlockKindView::TableRow { .. }
        );
        let mono = verbatim || word.is_some_and(|w| w.code);
        // Le code en ligne aussi, même dans un titre.
        let size = if mono {
            self.size * MONO_SCALE
        } else {
            self.size_of(kind)
        };
        TextStyle {
            bold: matches!(kind, BlockKindView::Heading { .. })
                || matches!(kind, BlockKindView::TableRow { header: true })
                || word.is_some_and(|w| w.strong),
            italic: word.is_some_and(|w| w.italic),
            mono,
            size: (size * 100.0).round() as u32,
        }
    }

    /// L'ascendante et la descendante (positive) d'un style, lues dans la
    /// police réelle (en cache).
    fn metrics(
        &self,
        style: TextStyle,
        text: &WindowTextSystem,
        cache: &RefCell<Metrics>,
    ) -> (f32, f32) {
        if let Some(m) = cache.borrow().get(&style) {
            return *m;
        }
        let id = text.resolve_font(&self.font(style));
        let size = px(style_size(style));
        let m = (
            text.ascent(id, size).as_f32(),
            text.descent(id, size).as_f32().abs(),
        );
        cache.borrow_mut().insert(style, m);
        m
    }

    /// La hauteur naturelle d'un style.
    fn natural(&self, style: TextStyle, text: &WindowTextSystem, cache: &RefCell<Metrics>) -> f32 {
        let (ascent, descent) = self.metrics(style, text, cache);
        natural_height(ascent, descent)
    }

    fn font(&self, style: TextStyle) -> Font {
        let family: SharedString = if style.mono {
            self.mono.clone()
        } else {
            self.family.clone()
        };
        let mut f = font(family);
        if style.bold {
            f = f.bold();
        }
        if style.italic {
            f = f.italic();
        }
        f
    }

    /// Un texte à l'encre `ink`. Un lien garde son encre et prend un trait
    /// de `line` (`DocumentLayout.swift:85-88`) ; le barré est à l'encre.
    fn run(
        &self,
        style: TextStyle,
        len: usize,
        word: Option<&WordView>,
        ink: Hsla,
        line: Hsla,
    ) -> TextRun {
        TextRun {
            len,
            font: self.font(style),
            color: ink,
            background_color: None,
            underline: word.filter(|w| w.link).map(|_| UnderlineStyle {
                thickness: px(1.0),
                color: Some(line),
                wavy: false,
            }),
            strikethrough: word.filter(|w| w.struck).map(|_| StrikethroughStyle {
                thickness: px(1.0),
                color: Some(ink),
            }),
        }
    }
}

type Widths = HashMap<TextStyle, HashMap<String, f32>>;
/// Ascendante et descendante, par style.
type Metrics = HashMap<TextStyle, (f32, f32)>;

/// La mesure par le système de texte de GPUI, avec cache : la largeur d'un
/// texte dans un style (l'espace comprise) ne se demande qu'une fois.
struct GpuiMeasure<'a> {
    text: &'a WindowTextSystem,
    fonts: &'a Fonts,
    widths: &'a RefCell<Widths>,
    metrics: &'a RefCell<Metrics>,
}

impl Measure for GpuiMeasure<'_> {
    fn width(&self, text: &str, word: &WordView, kind: &BlockKindView) -> f32 {
        let style = self.fonts.style(Some(word), kind);
        if let Some(w) = self
            .widths
            .borrow()
            .get(&style)
            .and_then(|by_text| by_text.get(text))
        {
            return *w;
        }
        // La couleur ne change pas la largeur.
        let ink = theme::LIGHT.text();
        let run = self.fonts.run(style, text.len(), None, ink, ink);
        let width = self
            .text
            .layout_line(text, px(style.size as f32 / 100.0), &[run], None)
            .width
            .as_f32();
        self.widths
            .borrow_mut()
            .entry(style)
            .or_default()
            .insert(text.to_string(), width);
        width
    }

    /// La hauteur naturelle de la police du bloc, multipliée comme le
    /// `lineHeightMultiple` du Mac (`DocumentLayout.swift:176`).
    fn line_height(&self, kind: &BlockKindView) -> f32 {
        let style = self.fonts.style(None, kind);
        self.fonts.natural(style, self.text, self.metrics) * self.fonts.line_multiple
    }

    fn space(&self, kind: &BlockKindView) -> BlockSpace {
        felt_space(kind, self.fonts.size)
    }
}

/// Ce dont dépend la mise en page.
#[derive(Debug, Clone, PartialEq)]
struct LayoutKey {
    document: usize,
    /// Largeur au demi-pixel.
    width: i64,
    fonts: Fonts,
}

/// La colonne du texte dans une vue de `view_width` : son abscisse et sa
/// largeur. Elle fait au plus `COLUMN_MAX`, centrée, à `SIDE` des bords au
/// moins.
pub fn column(view_width: f32) -> (f32, f32) {
    column_after(view_width, SIDE)
}

/// La colonne quand la vue a, à gauche, `lead` de marge plutôt que `SIDE`
/// (le sommaire ouvert : 20 + 9 sur le Mac, `CONTENTS_LEAD`).
pub fn column_after(view_width: f32, lead: f32) -> (f32, f32) {
    let w = if view_width.is_finite() {
        view_width
    } else {
        0.0
    };
    // Centrée entre ses deux marges.
    let room = (w - lead - SIDE).max(0.0);
    let width = COLUMN_MAX.min(room);
    (lead + (room - width) / 2.0, width)
}

/// Le bord gauche du texte quand le sommaire est ouvert à côté : l'écart
/// de 20 de `ReaderView` (`HStack(spacing: 20)`) plus le bord de la vue de
/// texte du Mac (4 + 5).
pub const CONTENTS_LEAD: f32 = 20.0 + 9.0;

/// La hauteur naturelle d'une police, celle que TextKit multiplie par
/// `lineHeightMultiple` : l'ascendante et la descendante arrondies chacune
/// au point, comme le fait AppKit pour la hauteur de ligne par défaut
/// (Literata à 22 : 26 + 7 = 33, et non 32,7 ; mesuré sur les captures du
/// Mac, une ligne de 52,8 et non de 52,3).
pub fn natural_height(ascent: f32, descent: f32) -> f32 {
    ascent.round() + descent.abs().round()
}

/// Ce qui se peint sous le texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// La bande sous la ligne lue.
    Band,
    /// La pastille sous le mot lu.
    Pill,
    /// La part dite du mot, sur la pastille.
    Wipe,
}

/// Un calque peint, en coordonnées de fenêtre ; ses rayons dans l'ordre
/// haut gauche, haut droit, bas droit, bas gauche.
#[derive(Debug, Clone, PartialEq)]
pub struct Painted {
    pub mark: Mark,
    pub bounds: Bounds<Pixels>,
    pub color: Hsla,
    pub radii: [f32; 4],
}

/// Ce que la vue peint à une image : préparé en `prepaint`, peint ensuite.
struct Plan {
    hitbox: Hitbox,
    bounds: Bounds<Pixels>,
    marks: Vec<Painted>,
    texts: Vec<Text>,
}

/// Le défilement qui glisse vers la ligne lue.
#[derive(Debug, Clone, Copy)]
struct ScrollGlide {
    from: f32,
    to: f32,
    start: Instant,
}

/// Un texte façonné, à peindre à `origin` sur une ligne de `height`,
/// rogné à `clip` s'il n'est qu'un morceau de mot.
struct Text {
    origin: Point<Pixels>,
    line: ShapedLine,
    height: Pixels,
    clip: Option<Bounds<Pixels>>,
}

pub struct ReadingView {
    session: Arc<Session>,
    snapshot: Snapshot,
    document: Arc<DocView>,
    fonts: Fonts,
    ruler: bool,
    widths: RefCell<Widths>,
    /// Les métriques des polices, par style.
    metrics: RefCell<Metrics>,
    layout: Layout,
    /// La hauteur de ligne d'un paragraphe, à la dernière mise en page.
    paragraph_line: Option<f32>,
    layout_key: Option<LayoutKey>,
    layout_passes: usize,
    updates: usize,
    /// Le mot lu, en (id de phrase, position dans la phrase).
    highlight: Option<(usize, usize)>,
    /// Défilement, en pixels depuis le haut du texte.
    scroll: f32,
    /// Le cadre de la vue à la dernière image.
    bounds: Option<Bounds<Pixels>>,
    /// La marge gauche du texte : `SIDE`, ou `CONTENTS_LEAD` à côté du
    /// sommaire.
    lead: f32,
    policy: FollowPolicy,
    /// Le haut de la ligne tenue et la hauteur de la vue, la dernière fois.
    anchor_y: Option<(f32, f32)>,
    /// Le défilement en route vers la ligne lue ; `scroll` est la valeur
    /// peinte.
    scroll_glide: Option<ScrollGlide>,
    /// La bande et la pastille, en coordonnées du texte : `x` depuis le bord
    /// de la colonne, `y` depuis le haut du texte (sans défilement).
    band: Track,
    pill: Track,
    /// Le mot rempli et sa part dite, qui ne recule pas dans un même mot.
    wipe_progress: Option<((usize, usize), f32)>,
    /// La palette, les calques et l'encre des puces de la dernière image.
    palette: &'static Palette,
    painted: Vec<Painted>,
    marker_inks: Vec<(usize, Hsla)>,
    /// Vrai si la dernière image a demandé la suivante.
    animating: bool,
    _refresh: Task<()>,
    _settings: Task<()>,
}

impl ReadingView {
    pub fn new(session: Arc<Session>, cx: &mut Context<Self>) -> Self {
        // Les réglages arrivent par `reload_settings`, sans bloquer : en
        // attendant, ceux par défaut.
        let settings = SettingsView::default();
        let snapshot = session.snapshot();
        let document = session.document();
        let refresh = cx.spawn(async move |this, cx| loop {
            let Ok(playing) = this.update(cx, |view, cx| view.poll(cx)) else {
                break;
            };
            let wait = if playing { FAST } else { SLOW };
            cx.background_executor().timer(wait).await;
        });
        let mut view = ReadingView {
            session,
            snapshot,
            document,
            fonts: Fonts::of(&settings, cx),
            ruler: settings.reading_ruler,
            widths: RefCell::default(),
            metrics: RefCell::default(),
            layout: Layout::default(),
            paragraph_line: None,
            layout_key: None,
            layout_passes: 0,
            updates: 0,
            highlight: None,
            scroll: 0.0,
            bounds: None,
            lead: SIDE,
            policy: FollowPolicy::default(),
            anchor_y: None,
            scroll_glide: None,
            band: Track::default(),
            pill: Track::default(),
            wipe_progress: None,
            palette: &theme::LIGHT,
            painted: Vec::new(),
            marker_inks: Vec::new(),
            animating: false,
            _refresh: refresh,
            _settings: Task::ready(()),
        };
        view.highlight = view.locate();
        view.reload_settings(cx);
        view
    }

    /// Vrai tant que la vue ramène la ligne lue.
    pub fn following(&self) -> bool {
        !self.policy.suspended
    }

    /// Reprend le suivi et recentre la ligne lue.
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        self.policy.resume();
        self.anchor_y = None;
        let now = cx.background_executor().now();
        self.place(true, false, now);
        cx.notify();
    }

    /// Va au premier mot de la ligne affichée voisine (seul le signe de
    /// `delta` compte). Sans mot lu, part de la première ligne de la phrase.
    pub fn line(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some((sentence, word)) = self.neighbour(delta) {
            self.seek(sentence, word, cx);
        }
    }

    /// Nouveaux réglages : police, taille, interligne, règle.
    pub fn set_settings(&mut self, settings: &SettingsView, cx: &mut Context<Self>) {
        self.fonts = Fonts::of(settings, cx);
        self.ruler = settings.reading_ruler;
        cx.notify();
    }

    /// La taille du texte courant, en pixels.
    pub fn font_size(&self) -> f32 {
        self.fonts.size
    }

    /// La police de lecture, que l'éditeur du texte reprend.
    pub fn editor_font(&self) -> crate::editor::EditorFont {
        let kind = BlockKindView::Paragraph;
        crate::editor::EditorFont {
            family: self.fonts.family.clone(),
            size: self.fonts.size_of(&kind),
            // `TextEditor` du Mac : la hauteur naturelle plus l'interligne
            // de `lineSpacing` (la taille × (0,35 + 0,25 par cran)), et non
            // le multiple de la lecture.
            line_height: {
                let multiple = self.fonts.line_multiple;
                self.paragraph_line_height() / multiple + self.fonts.size * (multiple - 1.0)
            },
        }
    }

    /// La hauteur de ligne d'un paragraphe : celle de la dernière mise en
    /// page, ou une estimée avant la première.
    fn paragraph_line_height(&self) -> f32 {
        self.paragraph_line
            .unwrap_or_else(|| self.fonts.estimated_line_height(&BlockKindView::Paragraph))
    }

    /// La colonne du texte à la dernière image (`column` de sa largeur).
    pub fn column(&self) -> (f32, f32) {
        column_after(
            self.bounds.map_or(0.0, |b| b.size.width.as_f32()),
            self.lead,
        )
    }

    /// La marge gauche du texte (`SIDE`, ou `CONTENTS_LEAD` à côté du
    /// sommaire) ; le texte se recompose à sa nouvelle largeur.
    pub fn set_lead(&mut self, lead: f32, cx: &mut Context<Self>) {
        if self.lead != lead {
            self.lead = lead;
            cx.notify();
        }
    }

    /// Vrai si la bande sous la ligne lue est montrée (le réglage « règle »).
    pub fn ruler(&self) -> bool {
        self.ruler
    }

    /// Relit les réglages du lecteur sans bloquer l'interface : la demande
    /// attend le fil du lecteur sur l'exécuteur d'arrière-plan, puis le
    /// résultat s'applique par `set_settings`. Sans réponse (fil occupé plus
    /// de 5 s, ou arrêté), les réglages courants restent. À appeler après un
    /// changement de réglages ; une demande en cours est remplacée.
    pub fn reload_settings(&mut self, cx: &mut Context<Self>) {
        let session = Arc::clone(&self.session);
        self._settings = cx.spawn(async move |this, cx| {
            let asked = cx
                .background_executor()
                .spawn(async move { session.settings() })
                .await;
            if let Some(settings) = asked {
                let _ = this.update(cx, |view, cx| view.set_settings(&settings, cx));
            }
        });
    }

    /// Le mot lu, en (id de phrase, position dans la phrase) ; `None` quand
    /// aucun mot ne l'est.
    pub fn highlighted(&self) -> Option<(usize, usize)> {
        self.highlight
    }

    /// Le dernier instantané pris.
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Le document de la révision affichée.
    pub fn document(&self) -> &Arc<DocView> {
        &self.document
    }

    /// La phrase lue.
    pub fn highlighted_sentence(&self) -> usize {
        self.snapshot.sentence
    }

    /// La mise en page de la dernière image.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Nombre de mises en page faites depuis la création.
    pub fn layout_passes(&self) -> usize {
        self.layout_passes
    }

    /// Nombre d'instantanés pris (et donc de redessins demandés) par
    /// `receive`.
    pub fn updates(&self) -> usize {
        self.updates
    }

    /// Le défilement peint à la dernière image.
    pub fn scroll_offset(&self) -> f32 {
        self.scroll
    }

    /// La bande, la pastille et le remplissage peints à la dernière image,
    /// dans l'ordre de la peinture.
    pub fn painted(&self) -> &[Painted] {
        &self.painted
    }

    /// L'encre du mot `word` de la phrase `sentence`, dans la palette de la
    /// dernière image.
    pub fn ink_of(&self, sentence: usize, word: usize) -> Option<Hsla> {
        let index = self
            .document
            .blocks
            .iter()
            .flat_map(|b| &b.sentences)
            .find(|s| s.id == sentence)?
            .words
            .get(word)?
            .index;
        Some(self.word_ink((sentence, word), index, self.past_bound(), self.palette))
    }

    /// L'encre de la puce (ou du numéro) peinte sur la ligne `line` à la
    /// dernière image ; `None` sans puce peinte.
    pub fn marker_ink(&self, line: usize) -> Option<Hsla> {
        self.marker_inks
            .iter()
            .find(|(l, _)| *l == line)
            .map(|(_, ink)| *ink)
    }

    /// Vrai si quelque chose glissait à la dernière image, qui a donc
    /// demandé la suivante.
    pub fn animating(&self) -> bool {
        self.animating
    }

    /// Le centre du mot, en coordonnées de fenêtre, à la dernière image.
    pub fn word_position(&self, sentence: usize, word: usize) -> Option<Point<Pixels>> {
        let bounds = self.bounds?;
        let (line, b) = self.layout.lines.iter().find_map(|line| {
            line.words
                .iter()
                .find(|b| b.sentence == sentence && b.word == word)
                .map(|b| (line, b))
        })?;
        let (column_x, _) = self.column();
        Some(point(
            bounds.origin.x + px(column_x + b.x + b.width / 2.0),
            bounds.origin.y + px(TOP + line.y - self.scroll + line.height / 2.0),
        ))
    }

    /// Prend un instantané et le document de sa révision : c'est ce que la
    /// boucle de rafraîchissement appelle quand l'un des deux change.
    ///
    /// Un document qui prolonge le précédent (mêmes blocs, d'autres à la
    /// suite) garde le défilement et le suivi ; un autre document repart du
    /// haut, en suivant la lecture.
    pub fn receive(&mut self, snapshot: Snapshot, document: Arc<DocView>, cx: &mut Context<Self>) {
        if !Arc::ptr_eq(&document, &self.document) {
            if !continues(&self.document, &document) {
                self.scroll = 0.0;
                self.anchor_y = None;
                self.policy.resume();
            }
            self.document = document;
            self.layout_key = None;
        }
        let new_sentence = snapshot.sentence != self.snapshot.sentence;
        self.snapshot = snapshot;
        self.updates += 1;
        let highlight = self.locate();
        // Un autre mot dit, même en pause ou vers aucun : son remplissage
        // repart de zéro (`ReadingTextView.swift:321`).
        if highlight != self.highlight {
            self.wipe_progress = None;
        }
        self.highlight = highlight;
        let now = cx.background_executor().now();
        self.policy.should_follow(new_sentence, now);
        let animate = self.snapshot.playing && !cx.reduce_motion();
        self.place(false, animate, now);
        cx.notify();
    }

    /// Relit le lecteur ; rend vrai pendant la lecture.
    fn poll(&mut self, cx: &mut Context<Self>) -> bool {
        let snapshot = self.session.snapshot();
        if snapshot != self.snapshot {
            let document = if snapshot.revision != self.snapshot.revision {
                self.session.document()
            } else {
                Arc::clone(&self.document)
            };
            self.receive(snapshot, document, cx);
        }
        self.snapshot.playing
    }

    fn seek(&mut self, sentence: usize, word: usize, cx: &mut Context<Self>) {
        self.session
            .send(Request::Command(Command::SeekToWord { sentence, word }));
        // Une commande de lecture : la vue reprend le suivi.
        if self.policy.suspended {
            self.policy.resume();
            self.anchor_y = None;
        }
        cx.notify();
    }

    fn click_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(bounds) = self.bounds else { return };
        let x = (position.x - bounds.origin.x).as_f32() - self.column().0;
        let y = (position.y - bounds.origin.y).as_f32() - TOP + self.scroll;
        if let Some((sentence, word)) = self.layout.hit(x, y) {
            self.seek(sentence, word, cx);
        }
    }

    fn scroll_by(&mut self, delta: ScrollDelta, cx: &mut Context<Self>) {
        let line = px(self.paragraph_line_height());
        let dy = delta.pixel_delta(line).y.as_f32();
        if dy == 0.0 || !dy.is_finite() {
            return;
        }
        // La molette arrête la glissade là où elle est.
        self.scroll_glide = None;
        self.scroll = (self.scroll - dy).clamp(0.0, self.max_scroll());
        self.policy.user_scrolled(cx.background_executor().now());
        self.anchor_y = None;
        cx.notify();
    }

    fn max_scroll(&self) -> f32 {
        let viewport = self.bounds.map_or(0.0, |b| b.size.height.as_f32());
        (self.layout.height + 2.0 * TOP - viewport).max(0.0)
    }

    /// Le mot lu, d'après l'instantané : `Snapshot.word` est l'index global
    /// du mot (`WordView.index`), ramené ici à sa position dans la phrase.
    fn locate(&self) -> Option<(usize, usize)> {
        let index = self.snapshot.word?;
        let sentence = self
            .document
            .blocks
            .iter()
            .flat_map(|b| &b.sentences)
            .find(|s| s.id == self.snapshot.sentence)?;
        let word = sentence.words.iter().position(|w| w.index == index)?;
        Some((sentence.id, word))
    }

    /// Le bloc qui porte une phrase.
    fn block_of(&self, sentence: usize) -> Option<usize> {
        self.document
            .blocks
            .iter()
            .position(|b| b.sentences.iter().any(|s| s.id == sentence))
    }

    /// La ligne qui tient la lecture : celle du mot lu, sinon la première
    /// de la phrase lue, sinon la première du bloc (code, tableau).
    fn anchor_line(&self) -> Option<usize> {
        let sentence = self.snapshot.sentence;
        if let Some((s, w)) = self.highlight {
            if let Some(i) = self.layout.line_of(s, w) {
                return Some(i);
            }
        }
        if let Some(i) = self
            .layout
            .lines
            .iter()
            .position(|l| l.words.iter().any(|b| b.sentence == sentence))
        {
            return Some(i);
        }
        let block = self.block_of(sentence)?;
        self.layout.lines.iter().position(|l| l.block == block)
    }

    fn neighbour(&self, delta: isize) -> Option<(usize, usize)> {
        if let Some((s, w)) = self.highlight {
            return self.layout.neighbour(s, w, delta);
        }
        // Sans mot lu : la ligne voisine de la première ligne de la phrase.
        let start = self.anchor_line()?;
        if let Some(first) = self.layout.lines[start].words.first() {
            return self.layout.neighbour(first.sentence, first.word, delta);
        }
        // La phrase n'a pas de mot affiché (code, tableau) : on enjambe ses
        // lignes jusqu'à une ligne qui en a.
        let step = delta.signum();
        if step == 0 {
            return None;
        }
        let mut i = start as isize;
        loop {
            i += step;
            let line = self.layout.lines.get(usize::try_from(i).ok()?)?;
            if let Some(first) = line.words.first() {
                return Some((first.sentence, first.word));
            }
        }
    }

    /// Tient la ligne lue à 35 % de la hauteur, si l'on suit la lecture et
    /// que cette ligne ou la hauteur de la vue a changé (ou si `force`).
    /// `animate`, on y glisse (`SCROLL_GLIDE`), sauf si `force` ou au premier
    /// placement ; sinon on y saute.
    fn place(&mut self, force: bool, animate: bool, now: Instant) {
        if self.policy.suspended || self.layout_key.is_none() {
            return;
        }
        let Some(bounds) = self.bounds else { return };
        let Some(line) = self.anchor_line().map(|i| &self.layout.lines[i]) else {
            return;
        };
        let (y, height) = (line.y, line.height);
        let viewport = bounds.size.height.as_f32();
        // Une autre ligne, ou une vue d'une autre hauteur : on recentre.
        if !force && self.anchor_y == Some((y, viewport)) {
            return;
        }
        let first = self.anchor_y.is_none();
        self.anchor_y = Some((y, viewport));
        let wanted = (TOP + y + height / 2.0 - viewport * ANCHOR).clamp(0.0, self.max_scroll());
        if animate && !force && !first && wanted != self.scroll {
            self.scroll_glide = Some(ScrollGlide {
                from: self.scroll,
                to: wanted,
                start: now,
            });
        } else {
            self.scroll_glide = None;
            self.scroll = wanted;
        }
    }

    /// Avance le défilement qui glisse jusqu'à `now` (`gpui::ease_in_out`,
    /// le défaut de `NSAnimationContext`) ; `reduce`, il saute au bout. Rend
    /// vrai s'il n'est pas arrivé.
    fn settle_scroll(&mut self, now: Instant, reduce: bool) -> bool {
        let Some(glide) = self.scroll_glide else {
            return false;
        };
        let t =
            now.saturating_duration_since(glide.start).as_secs_f32() / SCROLL_GLIDE.as_secs_f32();
        let max = self.max_scroll();
        if reduce || t >= 1.0 {
            self.scroll = glide.to.clamp(0.0, max);
            self.scroll_glide = None;
            return false;
        }
        let at = glide.from + (glide.to - glide.from) * gpui::ease_in_out(t);
        self.scroll = at.clamp(0.0, max);
        true
    }

    /// La borne du déjà-lu : l'index global du mot lu ; sans mot lu, celui
    /// du premier mot de la phrase lue (ou d'après, pour un bloc de code ou
    /// un tableau, qui n'a pas de mots). Tout mot d'index inférieur est lu
    /// (`ReadingView.swift:82`).
    fn past_bound(&self) -> usize {
        if let Some(word) = self.snapshot.word {
            return word;
        }
        let mut found = false;
        for sentence in self.document.blocks.iter().flat_map(|b| &b.sentences) {
            found |= sentence.id == self.snapshot.sentence;
            if found {
                if let Some(word) = sentence.words.first() {
                    return word.index;
                }
            }
        }
        // Une phrase sans mots en fin de texte : tout est derrière.
        if found {
            usize::MAX
        } else {
            0
        }
    }

    /// L'encre d'un mot (`ReadingTextView.swift:465-501`).
    fn word_ink(&self, at: (usize, usize), index: usize, bound: usize, p: &Palette) -> Hsla {
        if index < bound {
            p.past()
        } else if self.highlight == Some(at) {
            p.word_text()
        } else {
            p.text()
        }
    }

    /// Où vont la bande et la pastille, en coordonnées du texte, et la
    /// boîte du mot lu (`ReadingTextView.swift:330-349`).
    fn targets(
        &self,
        column_w: f32,
        text: &WindowTextSystem,
    ) -> (Option<Rect>, Option<Rect>, Option<WordBox>) {
        let word = self.highlight.and_then(|(s, w)| {
            let i = self.layout.line_of(s, w)?;
            let b = self.layout.lines[i]
                .words
                .iter()
                .find(|b| (b.sentence, b.word) == (s, w))?;
            Some((i, b.clone()))
        });
        let Some(i) = word
            .as_ref()
            .map(|(i, _)| *i)
            .or_else(|| self.anchor_line())
        else {
            return (None, None, None);
        };
        let line = &self.layout.lines[i];
        let line_top = TOP + line.y;
        // Les glyphes posent au bas de la ligne, sur leur hauteur naturelle.
        let glyph = self
            .document
            .blocks
            .get(line.block)
            .map_or(line.height, |block| {
                let style = self.fonts.style(None, &block.kind);
                self.fonts.natural(style, text, &self.metrics)
            });
        let boxed = word.as_ref().map(|(_, b)| Rect {
            x: b.x,
            y: line_top + line.height - glyph,
            w: b.width,
            h: glyph,
        });
        let pill = boxed.map(|r| Rect {
            x: r.x - PILL_PAD.0,
            y: r.y - PILL_PAD.1,
            w: r.w + 2.0 * PILL_PAD.0,
            h: r.h + 2.0 * PILL_PAD.1,
        });
        let band = self.ruler.then(|| {
            let (y, h) = match boxed {
                Some(r) => (r.y - BAND_PAD, r.h + 2.0 * BAND_PAD),
                // Une phrase annoncée, du code : la ligne tenue.
                None => (line_top - 2.0, line.height + 4.0),
            };
            Rect {
                x: -BAND_SIDE,
                y,
                w: column_w + 2.0 * BAND_SIDE,
                h,
            }
        });
        (band, pill, word.map(|(_, b)| b))
    }

    /// Refait la mise en page si ce dont elle dépend a changé.
    fn ensure_layout(&mut self, width: f32, window: &Window) {
        let key = LayoutKey {
            document: Arc::as_ptr(&self.document) as usize,
            width: (width * 2.0).round() as i64,
            fonts: self.fonts.clone(),
        };
        if self.layout_key.as_ref() == Some(&key) {
            return;
        }
        let font_changed = self.layout_key.as_ref().is_none_or(|old| {
            old.fonts.family != key.fonts.family || old.fonts.mono != key.fonts.mono
        });
        if font_changed {
            self.metrics.borrow_mut().clear();
        }
        if font_changed
            || self
                .widths
                .borrow()
                .values()
                .map(HashMap::len)
                .sum::<usize>()
                > CACHE_LIMIT
        {
            self.widths.borrow_mut().clear();
        }
        let text = window.text_system().clone();
        let measure = GpuiMeasure {
            text: &text,
            fonts: &self.fonts,
            widths: &self.widths,
            metrics: &self.metrics,
        };
        // L'interligne est déjà dans la hauteur de ligne de la mesure.
        self.layout = lay_out(&self.document, width, 0, &measure);
        self.paragraph_line = Some(measure.line_height(&BlockKindView::Paragraph));
        self.layout_passes += 1;
        self.layout_key = Some(key);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// Mise en page, suivi, calques, puis tout ce qu'il faut peindre, à
    /// l'heure `now`. `reduce` : réduire les animations.
    fn prepare(
        &mut self,
        bounds: Bounds<Pixels>,
        hitbox: Hitbox,
        window: &Window,
        p: &'static Palette,
        now: Instant,
        reduce: bool,
    ) -> Plan {
        self.bounds = Some(bounds);
        self.palette = p;
        let (column_x, width) = column_after(bounds.size.width.as_f32(), self.lead);
        self.ensure_layout(width, window);
        let animate = self.snapshot.playing && !reduce;
        self.place(false, animate, now);
        let scrolling = self.settle_scroll(now, reduce);
        let text = window.text_system().clone();

        // La bande et la pastille : « loin » se juge depuis la bande
        // affichée (sinon la pastille) vers sa cible
        // (`ReadingTextView.swift:307-314`).
        let (band_to, pill_to, word) = self.targets(width, &text);
        let far = match (self.band.at(now).or(self.pill.at(now)), band_to.or(pill_to)) {
            (Some(from), Some(to)) => is_far(from, to),
            _ => true,
        };
        let glide = animate && !far;
        self.band.set(band_to, glide, now, BAND_GLIDE);
        self.pill.set(pill_to, glide, now, PILL_GLIDE);
        if reduce {
            // En pleine glissade, on saute au bout.
            self.band.rest();
            self.pill.rest();
        }
        self.animating = scrolling || self.band.moving(now) || self.pill.moving(now);
        if self.animating {
            window.request_animation_frame();
        }

        let origin_x = bounds.origin.x.as_f32() + column_x;
        let shown_y = bounds.origin.y.as_f32() - self.scroll;
        let on_window = |r: Rect| rect(origin_x + r.x, shown_y + r.y, r.w, r.h);
        let mut marks = Vec::new();
        if let Some(band) = self.band.at(now) {
            marks.push(Painted {
                mark: Mark::Band,
                bounds: on_window(band),
                color: p.band(),
                radii: [BAND_RADIUS.min(band.h / 2.0); 4],
            });
        }
        if let Some(pill) = self.pill.at(now) {
            let radius = PILL_RADIUS.min(pill.h / 2.0);
            marks.push(Painted {
                mark: Mark::Pill,
                bounds: on_window(pill),
                color: p.pill(),
                radii: [radius; 4],
            });
            // Le remplissage : pendant la lecture, et jamais en contraste.
            if let (true, Some(color), Some(b)) = (self.snapshot.playing, p.wipe(), &word) {
                let at = (b.sentence, b.word);
                // Avec « réduire les animations », le mot entier
                // (`CursorLine.swift`).
                let live = if reduce {
                    1.0
                } else {
                    self.snapshot.word_progress
                };
                let live = if live.is_nan() { 0.0 } else { live };
                let progress = match self.wipe_progress {
                    Some((word, before)) if word == at => before.max(live),
                    _ => live,
                };
                self.wipe_progress = Some((at, progress));
                if let Some((wipe, radii)) = wipe_rect(pill, b.x, b.width, progress, radius) {
                    marks.push(Painted {
                        mark: Mark::Wipe,
                        bounds: on_window(wipe),
                        color,
                        radii,
                    });
                }
            }
        }
        self.painted = marks.clone();
        self.marker_inks.clear();

        let mut plan = Plan {
            hitbox,
            bounds,
            marks,
            texts: Vec::new(),
        };
        let top = self.scroll - TOP;
        let bottom = self.scroll + bounds.size.height.as_f32();
        let origin_y = bounds.origin.y.as_f32() + TOP - self.scroll;
        let first = self.layout.lines.partition_point(|l| l.y + l.height < top);
        let bound = self.past_bound();
        let read_block = self.block_of(self.snapshot.sentence);

        for i in first..self.layout.lines.len() {
            let line = &self.layout.lines[i];
            if line.y > bottom {
                break;
            }
            let Some(block) = self.document.blocks.get(line.block) else {
                continue;
            };
            let kind = &block.kind;
            let line_top = origin_y + line.y;
            // Les glyphes posent au bas de la ligne, sur leur hauteur
            // naturelle, comme TextKit avec `lineHeightMultiple` : c'est la
            // boîte des glyphes, de `glyph_top` sur `glyph`.
            let block_style = self.fonts.style(None, kind);
            let (_, block_descent) = self.fonts.metrics(block_style, &text, &self.metrics);
            let glyph = self.fonts.natural(block_style, &text, &self.metrics);
            let glyph_top = line_top + line.height - glyph;
            let baseline = line_top + line.height - block_descent;

            if line.words.is_empty() {
                // Code, tableau : la ligne telle quelle, sans mots suivis.
                // Son rang parmi les lignes du bloc.
                let k = self.layout.lines[..i]
                    .iter()
                    .rev()
                    .take_while(|l| l.block == line.block)
                    .count();
                let shown: String = block
                    .display_lines
                    .get(k)
                    .map(|s| s.replace(['\n', '\r'], " "))
                    .unwrap_or_default();
                // Lue si son bloc précède celui de la phrase lue.
                let ink = if read_block.is_some_and(|read| line.block < read) {
                    p.past()
                } else {
                    p.text()
                };
                let run = self
                    .fonts
                    .run(block_style, shown.len(), None, ink, p.line());
                let shaped =
                    text.shape_line(shown.into(), px(style_size(block_style)), &[run], None);
                plan.texts.push(Text {
                    origin: point(px(origin_x), px(glyph_top)),
                    line: shaped,
                    height: px(glyph),
                    clip: None,
                });
                continue;
            }

            if let Some(marker) = &line.marker {
                // La puce ou le numéro, dans la police du bloc. Sur le Mac,
                // c'est du texte posé juste avant le premier mot
                // (`DocumentLayout.swift:67`), et le déjà-lu s'arrête au mot
                // lu, sinon au début de la phrase lue (`ReadingView.swift:82`) :
                // la puce est lue dès que son premier mot est atteint, y
                // compris la première à l'ouverture (phrase 0). Un bloc de
                // code annoncé arrête le déjà-lu à son début : les puces
                // d'après restent à lire.
                let first_word = block
                    .sentences
                    .iter()
                    .flat_map(|s| &s.words)
                    .map(|w| w.index)
                    .next();
                let reached = read_block.is_some_and(|read| line.block <= read);
                let ink = if reached && first_word.is_some_and(|w| w <= bound) {
                    p.past()
                } else {
                    p.text()
                };
                self.marker_inks.push((i, ink));
                let run = self
                    .fonts
                    .run(block_style, marker.text.len(), None, ink, p.line());
                let shaped = text.shape_line(
                    marker.text.clone().into(),
                    px(style_size(block_style)),
                    &[run],
                    None,
                );
                plan.texts.push(Text {
                    origin: point(px(origin_x + marker.x), px(glyph_top)),
                    line: shaped,
                    height: px(glyph),
                    clip: None,
                });
            }

            for (j, b) in line.words.iter().enumerate() {
                let Some(word) = block
                    .sentences
                    .iter()
                    .find(|s| s.id == b.sentence)
                    .and_then(|s| s.words.get(b.word))
                else {
                    continue;
                };
                // Un mot coupé sur plusieurs lignes : chaque boîte montre sa
                // part du mot entier, décalé de ce que montrent les boîtes
                // d'avant.
                let offset = if j == 0 { self.split_offset(i, b) } else { 0.0 };
                let style = self.fonts.style(Some(word), kind);
                // Un mot d'une autre police (le code en ligne) garde la
                // ligne de base du bloc.
                let (ascent, descent) = self.fonts.metrics(style, &text, &self.metrics);
                let word_top = baseline - ascent;
                let word_glyph = ascent + descent;
                let ink = self.word_ink((b.sentence, b.word), word.index, bound, p);
                let run = self
                    .fonts
                    .run(style, word.text.len(), Some(word), ink, p.line());
                let shaped = text.shape_line(
                    word.text.clone().into(),
                    px(style_size(style)),
                    &[run],
                    None,
                );
                let clip = (offset > 0.0 || self.is_split(i, b))
                    .then(|| rect(origin_x + b.x, line_top, b.width, line.height));
                plan.texts.push(Text {
                    origin: point(px(origin_x + b.x - offset), px(word_top)),
                    line: shaped,
                    height: px(word_glyph),
                    clip,
                });
            }
        }
        plan
    }

    /// La largeur du mot déjà montrée par les lignes d'avant, quand la
    /// boîte `b`, en tête de la ligne `i`, en continue un coupé.
    fn split_offset(&self, i: usize, b: &WordBox) -> f32 {
        self.layout.lines[..i]
            .iter()
            .rev()
            .take_while(|l| same_word_alone(l, b))
            .map(|l| l.words[0].width)
            .sum()
    }

    /// Vrai si la boîte `b` de la ligne `i` est un morceau de mot.
    fn is_split(&self, i: usize, b: &WordBox) -> bool {
        let line = &self.layout.lines[i];
        let alone_first = line.words.first() == Some(b);
        let alone_last = line.words.last() == Some(b);
        (alone_first && i > 0 && same_word_alone(&self.layout.lines[i - 1], b))
            || (alone_last
                && line.words.len() == 1
                && self
                    .layout
                    .lines
                    .get(i + 1)
                    .and_then(|l| l.words.first())
                    .is_some_and(|n| (n.sentence, n.word) == (b.sentence, b.word)))
    }
}

/// La ligne ne montre qu'un morceau du même mot que `b`.
fn same_word_alone(line: &Line, b: &WordBox) -> bool {
    line.words.len() == 1 && (line.words[0].sentence, line.words[0].word) == (b.sentence, b.word)
}

/// `new` prolonge `old` : mêmes blocs, sauf le dernier qui a pu grandir, et
/// d'autres éventuellement à la suite.
fn continues(old: &DocView, new: &DocView) -> bool {
    let Some((last, before)) = old.blocks.split_last() else {
        return false;
    };
    new.blocks.len() >= old.blocks.len()
        && new.blocks[..before.len()] == *before
        && new.blocks[before.len()].id == last.id
}

/// La taille de police d'un style, en pixels.
fn style_size(style: TextStyle) -> f32 {
    style.size as f32 / 100.0
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds {
        origin: point(px(x), px(y)),
        size: size(px(width.max(0.0)), px(height.max(0.0))),
    }
}

impl Render for ReadingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::colors(cx);
        div()
            .size_full()
            .bg(p.background())
            .child(ReadingElement { view: cx.entity() })
    }
}

/// L'élément qui peint la bande, la pastille et le texte, et reçoit clic et
/// molette.
struct ReadingElement {
    view: Entity<ReadingView>,
}

impl Element for ReadingElement {
    type RequestLayoutState = ();
    type PrepaintState = Plan;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Plan {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        self.view.update(cx, |view, cx| {
            let p = theme::colors(cx);
            let now = cx.background_executor().now();
            // Réduire les animations : lu ici seulement, que
            // `desktop::apply` pose.
            let reduce = cx.reduce_motion();
            view.prepare(bounds, hitbox, window, p, now, reduce)
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        plan: &mut Plan,
        window: &mut Window,
        cx: &mut App,
    ) {
        let bounds = plan.bounds;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for mark in &plan.marks {
                let [top_left, top_right, bottom_right, bottom_left] = mark.radii.map(px);
                window.paint_quad(fill(mark.bounds, mark.color).corner_radii(Corners {
                    top_left,
                    top_right,
                    bottom_right,
                    bottom_left,
                }));
            }
            for text in &plan.texts {
                // Un mot coupé se rogne à sa boîte ; le reste, au cadre.
                let clip = text.clip.map(|bounds| ContentMask { bounds });
                window.with_content_mask(clip, |window| {
                    let _ = text.line.paint(
                        text.origin,
                        text.height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                });
            }
        });

        let hitbox = plan.hitbox.clone();
        let view = self.view.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && hitbox.is_hovered(window)
            {
                view.update(cx, |view, cx| view.click_at(event.position, cx));
            }
        });
        let hitbox = plan.hitbox.clone();
        let view = self.view.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                view.update(cx, |view, cx| view.scroll_by(event.delta, cx));
            }
        });
    }
}
