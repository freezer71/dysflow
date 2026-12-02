//! Le thème de l'app : les trois palettes Felt (Papier, Nuit, Contraste),
//! le choix des réglages (`config::Theme`), l'apparence du système et
//! « Augmenter le contraste », en un seul endroit.
//!
//! Felt est le style de l'app Mac (`macos/Sources/Style`) : des gris
//! neutres, une page blanche le jour et presque noire la nuit, une seule
//! teinte, le citron du mot lu (la bande sous la ligne, la pastille sous le
//! mot, les interrupteurs et curseurs). L'action principale est à l'encre.
//! Le thème contrasté, pris dès que le système demande plus de contraste,
//! passe au noir et blanc purs, le citron devenant un jaune vif.
//!
//! Chaque palette a deux parties, comme sur le Mac : la lecture
//! (`Theme.swift` : page, bande, pastille, frise) et l'interface
//! (`Kit.swift` : page des réglages, cartes, boutons).
//!
//! Chaque couleur des composants de gpui-component (survol, sélection,
//! focus, bouton principal…) est tirée de la palette (`component_colors`) :
//! rien du thème par défaut ne reste. Les contrastes sont mesurés (WCAG 2,
//! `contrast`) par `palette_meets_contrast` ; les écarts que Felt assume
//! sont listés, avec leur rapport, dans `FELT_EXCEPTIONS`.

use dysflow::config::Theme;
use gpui::{px, rgb, App, Global, Hsla, Rgba, SharedString, WindowAppearance};
use gpui_component::theme::{Theme as ComponentTheme, ThemeColor, ThemeMode};

/// Une couleur opaque, en `0xRRGGBB` (sRGB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u32);

impl Rgb {
    fn channels(self) -> [f32; 3] {
        [16, 8, 0].map(|shift| ((self.0 >> shift) & 0xff) as f32 / 255.0)
    }

    /// La luminance relative de WCAG 2 (sRGB linéarisé).
    pub fn luminance(self) -> f32 {
        let [r, g, b] = self.channels().map(|c| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    pub fn hsla(self) -> Hsla {
        rgb(self.0).into()
    }
}

/// Le rapport de contraste WCAG 2 entre deux couleurs, de 1 à 21.
pub fn contrast(fg: Rgb, bg: Rgb) -> f32 {
    let (a, b) = (fg.luminance(), bg.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Une teinte translucide, posée sur un fond.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    pub color: Rgb,
    pub alpha: f32,
}

const fn tint(color: u32, alpha: f32) -> Tint {
    Tint {
        color: Rgb(color),
        alpha,
    }
}

impl Tint {
    pub fn hsla(self) -> Hsla {
        Rgba {
            a: self.alpha,
            ..rgb(self.color.0)
        }
        .into()
    }

    /// La couleur vue : la teinte posée sur `bg`, au canal près.
    pub fn over(self, bg: Rgb) -> Rgb {
        let [fr, fg, fb] = self.color.channels();
        let [br, bgc, bb] = bg.channels();
        let mix =
            |f: f32, b: f32| ((f * self.alpha + b * (1.0 - self.alpha)) * 255.0).round() as u32;
        Rgb((mix(fr, br) << 16) | (mix(fg, bgc) << 8) | mix(fb, bb))
    }
}

/// Ce que la fenêtre montre : clair, sombre, ou contrasté.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
    Contrast,
}

/// Le thème choisi dans les réglages, l'apparence du système à côté :
/// « Système » la suit, « Clair » et « Sombre » s'y tiennent.
pub fn resolve(theme: Theme, system_dark: bool) -> Appearance {
    match theme {
        Theme::Light => Appearance::Light,
        Theme::Dark => Appearance::Dark,
        Theme::System if system_dark => Appearance::Dark,
        Theme::System => Appearance::Light,
    }
}

/// L'apparence montrée : le contraste dès que le système le demande, quel
/// que soit le thème choisi (`Theme.resolve`, `Theme.swift:92-95`), sinon
/// `resolve`.
pub fn look(theme: Theme, system_dark: bool, increase_contrast: bool) -> Appearance {
    if increase_contrast {
        Appearance::Contrast
    } else {
        resolve(theme, system_dark)
    }
}

/// L'apparence de GPUI est-elle sombre ?
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Les couleurs d'une apparence : la lecture (`Theme.swift`), l'interface
/// (`Kit.swift`), puis les teintes qui en dérivent.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub name: &'static str,

    // La lecture.
    /// La page de lecture, l'éditeur, l'aide.
    pub background: Rgb,
    /// Le texte lu et les titres.
    pub text: Rgb,
    /// Le texte déjà lu.
    pub past: Rgb,
    /// L'encre du mot lu.
    pub word_text: Rgb,
    /// La bande sous la ligne lue.
    pub band: Tint,
    /// La pastille sous le mot lu, posée sur la bande.
    pub pill: Tint,
    /// Le remplissage de la part dite du mot, sur la pastille (aucun en
    /// contraste).
    pub wipe: Option<Tint>,
    /// La part lue de la frise, le disque, le curseur de volume.
    pub line: Rgb,
    /// Ce qui s'écrit sur `line`.
    pub on_line: Rgb,
    /// Le texte des contrôles de la lecture.
    pub chrome: Rgb,
    /// Les filets de la lecture.
    pub border: Rgb,
    /// Ce qui est posé sur la page : barre de lecture, sommaire.
    pub surface: Rgb,
    /// Le filet des surfaces posées, en contraste seulement
    /// (`ReaderView.swift:250-264`).
    pub edge: Option<Rgb>,

    // L'interface.
    /// La page des réglages.
    pub page: Rgb,
    /// Les cartes, la barre latérale, les menus, posés sur la page.
    pub card: Rgb,
    /// Le texte courant de l'interface.
    pub ink: Rgb,
    /// Descriptions et légendes ; jamais sur `selected`.
    pub muted: Rgb,
    /// Les icônes seulement, jamais du texte.
    pub faint: Rgb,
    /// Les filets de l'interface.
    pub divider: Rgb,
    pub hover: Rgb,
    pub selected: Rgb,
    /// Le fond plein d'un champ ou d'un bouton secondaire.
    pub control: Rgb,
    /// Le citron : interrupteurs, curseurs, « recommandé ».
    pub accent: Rgb,
    /// Ce qui s'écrit sur l'accent.
    pub on_accent: Rgb,
    /// L'action principale, à l'encre.
    pub primary: Rgb,
    pub primary_pressed: Rgb,
    pub on_primary: Rgb,
    pub error: Rgb,
    /// Le fond d'un bandeau d'avertissement (`ReglagesView.swift:305`).
    pub notice: Rgb,

    // Les dérivés.
    /// L'anneau du focus du clavier.
    pub focus: Tint,
    /// Le texte choisi dans un champ.
    pub selection: Tint,
    /// Un bouton de la barre de lecture survolé, puis appuyé
    /// (`PlayerBar.swift:110`).
    pub bar_hover: Tint,
    pub bar_pressed: Tint,
    /// L'encre des boutons de barre et d'en-tête : sur le Mac, la couleur
    /// des libellés du système (`.foregroundStyle(.foreground)` dans
    /// `BarButtonStyle`, `PlayerBar.swift:105-106`), le noir ou le blanc à
    /// 85 %, et non `chrome`. En contraste, `chrome` : le noir du système y
    /// serait invisible sur la page noire.
    pub bar_ink: Tint,
    /// L'intitulé d'un menu sans bord (la vitesse, `.borderlessButton`) :
    /// presque plein.
    pub menu_ink: Tint,
    /// La part à lire de la frise (`PlayerBar.swift:28`).
    pub track: Tint,
    /// Le fond d'une touche dans l'aide et l'éditeur.
    pub keycap: Tint,
    /// Le fond du texte en cours de modification.
    pub editing: Tint,
    /// Le pouce des barres de défilement.
    pub scroll_thumb: Tint,
    /// L'ombre des surfaces flottantes (`PanelContent.swift`, aide).
    pub shadow: Tint,
}

/// Papier : le jour.
pub const LIGHT: Palette = Palette {
    name: "Papier",
    background: Rgb(0xffffff),
    text: Rgb(0x1a1a1a),
    past: Rgb(0x9a9a9a),
    word_text: Rgb(0x0a0a0a),
    band: tint(0xc6f36b, 0.22),
    pill: tint(0xc6f36b, 0.45),
    wipe: Some(tint(0xc6f36b, 0.55)),
    line: Rgb(0x141414),
    on_line: Rgb(0xffffff),
    chrome: Rgb(0x4a4a4a),
    border: Rgb(0xebebeb),
    surface: Rgb(0xf3f3f3),
    edge: None,
    page: Rgb(0xf2f2f2),
    card: Rgb(0xffffff),
    ink: Rgb(0x141414),
    muted: Rgb(0x666666),
    faint: Rgb(0x8f8f8f),
    divider: Rgb(0xededed),
    hover: Rgb(0xe9e9e9),
    selected: Rgb(0xe0e0e0),
    control: Rgb(0xf2f2f2),
    accent: Rgb(0xa6e35a),
    on_accent: Rgb(0x141414),
    primary: Rgb(0x141414),
    primary_pressed: Rgb(0x3a3a3a),
    on_primary: Rgb(0xffffff),
    error: Rgb(0xa8140c),
    notice: Rgb(0xfbf3db),
    focus: tint(0x141414, 0.5),
    selection: tint(0xc6f36b, 0.45),
    bar_hover: tint(0x1a1a1a, 0.08),
    bar_pressed: tint(0x1a1a1a, 0.14),
    bar_ink: tint(0x000000, 0.85),
    menu_ink: tint(0x000000, 0.98),
    track: tint(0x1a1a1a, 0.12),
    keycap: tint(0x1a1a1a, 0.07),
    editing: tint(0x1a1a1a, 0.05),
    scroll_thumb: tint(0x4a4a4a, 0.45),
    shadow: tint(0x000000, 0.12),
};

/// Nuit : le soir.
pub const DARK: Palette = Palette {
    name: "Nuit",
    background: Rgb(0x161616),
    text: Rgb(0xe6e6e6),
    past: Rgb(0x7a7a7a),
    word_text: Rgb(0xffffff),
    band: tint(0xffffff, 0.06),
    pill: tint(0xc6f36b, 0.20),
    wipe: Some(tint(0xc6f36b, 0.30)),
    line: Rgb(0xc6f36b),
    on_line: Rgb(0x141414),
    chrome: Rgb(0xb5b5b5),
    border: Rgb(0x2a2a2a),
    surface: Rgb(0x222222),
    edge: None,
    page: Rgb(0x0e0e0e),
    card: Rgb(0x1c1c1c),
    ink: Rgb(0xededed),
    muted: Rgb(0xa0a0a0),
    faint: Rgb(0x7a7a7a),
    divider: Rgb(0x2a2a2a),
    hover: Rgb(0x2c2c2c),
    selected: Rgb(0x343434),
    control: Rgb(0x2a2a2a),
    accent: Rgb(0xc6f36b),
    on_accent: Rgb(0x141414),
    primary: Rgb(0xf2f2f2),
    primary_pressed: Rgb(0xc8c8c8),
    on_primary: Rgb(0x141414),
    error: Rgb(0xffa8a3),
    notice: Rgb(0x3a3220),
    focus: tint(0xededed, 0.5),
    selection: tint(0xc6f36b, 0.30),
    bar_hover: tint(0xe6e6e6, 0.08),
    bar_pressed: tint(0xe6e6e6, 0.14),
    bar_ink: tint(0xffffff, 0.85),
    menu_ink: tint(0xffffff, 0.98),
    track: tint(0xe6e6e6, 0.12),
    keycap: tint(0xe6e6e6, 0.07),
    editing: tint(0xe6e6e6, 0.05),
    scroll_thumb: tint(0xb5b5b5, 0.45),
    shadow: tint(0x000000, 0.12),
};

/// Contraste : « Augmenter le contraste » du système. La lecture vient du
/// Mac ; l'interface, que le Mac n'a pas, de ce plan.
pub const CONTRAST: Palette = Palette {
    name: "Contraste",
    background: Rgb(0x000000),
    text: Rgb(0xffffff),
    past: Rgb(0xb0b0b0),
    word_text: Rgb(0xffffff),
    band: tint(0xffe600, 0.20),
    pill: tint(0xffe600, 0.35),
    wipe: None,
    line: Rgb(0xffe600),
    on_line: Rgb(0x000000),
    chrome: Rgb(0xffffff),
    border: Rgb(0xffffff),
    surface: Rgb(0x000000),
    edge: Some(Rgb(0xffffff)),
    page: Rgb(0x000000),
    card: Rgb(0x000000),
    ink: Rgb(0xffffff),
    muted: Rgb(0xb0b0b0),
    faint: Rgb(0xb0b0b0),
    divider: Rgb(0xffffff),
    hover: Rgb(0x2c2c2c),
    selected: Rgb(0x3a3a3a),
    control: Rgb(0x1c1c1c),
    accent: Rgb(0xffe600),
    on_accent: Rgb(0x000000),
    primary: Rgb(0xffffff),
    primary_pressed: Rgb(0xc8c8c8),
    on_primary: Rgb(0x000000),
    error: Rgb(0xffa8a3),
    notice: Rgb(0x000000),
    focus: tint(0xffe600, 1.0),
    selection: tint(0xffe600, 0.35),
    bar_hover: tint(0xffffff, 0.08),
    bar_pressed: tint(0xffffff, 0.14),
    bar_ink: tint(0xffffff, 1.0),
    menu_ink: tint(0xffffff, 1.0),
    track: tint(0xffffff, 0.12),
    keycap: tint(0xffffff, 0.07),
    editing: tint(0xffffff, 0.05),
    scroll_thumb: tint(0xffffff, 0.45),
    shadow: tint(0x000000, 0.12),
};

/// Les paires que Felt laisse sous leur seuil, telles que le Mac les
/// dessine : (palette, paire, rapport mesuré). Le déjà-lu s'efface
/// volontairement, le citron clair est un aplat décoratif sans texte.
/// `felt_exceptions_are_pinned` vérifie que ce sont les seules.
pub const FELT_EXCEPTIONS: &[(&str, &str, f32)] = &[
    ("Papier", "déjà-lu sur la page", 2.81),
    ("Papier", "déjà-lu sur la bande", 2.65),
    ("Nuit", "déjà-lu sur la page", 4.22),
    ("Nuit", "déjà-lu sur la bande", 3.62),
    ("Nuit", "mot lu sur le remplissage", 4.43),
    ("Papier", "accent sur la page", 1.36),
    ("Papier", "accent sur une carte", 1.53),
];

pub fn palette(appearance: Appearance) -> &'static Palette {
    match appearance {
        Appearance::Light => &LIGHT,
        Appearance::Dark => &DARK,
        Appearance::Contrast => &CONTRAST,
    }
}

/// Les couleurs prêtes à peindre (`Hsla`), du même nom que les champs.
macro_rules! paint {
    ($($field:ident),* $(,)?) => {
        impl Palette {
            $(pub fn $field(&self) -> Hsla { self.$field.hsla() })*
        }
    };
}

paint!(
    background,
    text,
    past,
    word_text,
    band,
    pill,
    line,
    on_line,
    chrome,
    border,
    surface,
    page,
    card,
    ink,
    muted,
    faint,
    divider,
    hover,
    selected,
    control,
    accent,
    on_accent,
    primary,
    primary_pressed,
    on_primary,
    error,
    notice,
    focus,
    selection,
    bar_hover,
    bar_pressed,
    bar_ink,
    menu_ink,
    track,
    keycap,
    editing,
    scroll_thumb,
    shadow,
);

impl Palette {
    /// Le remplissage de la part dite, s'il y en a un.
    pub fn wipe(&self) -> Option<Hsla> {
        self.wipe.map(Tint::hsla)
    }

    /// Le filet des surfaces posées, en contraste seulement.
    pub fn edge(&self) -> Option<Hsla> {
        self.edge.map(Rgb::hsla)
    }

    /// Chaque paire texte/fond de l'app : 4,5:1 au moins, hors
    /// `FELT_EXCEPTIONS`.
    pub fn text_pairs(&self) -> Vec<(Rgb, Rgb, String)> {
        let mut pairs: Vec<(Rgb, Rgb, String)> = Vec::new();
        let mut push = |fg: Rgb, bg: Rgb, what: &str| pairs.push((fg, bg, what.to_string()));

        // La lecture.
        let page = self.background;
        let band = self.band.over(page);
        let pill = self.pill.over(band);
        push(self.text, page, "texte sur la page");
        push(self.text, band, "texte sur la bande");
        push(self.word_text, page, "mot lu sur la page");
        push(self.word_text, pill, "mot lu sur la pastille");
        if let Some(wipe) = self.wipe {
            push(self.word_text, wipe.over(pill), "mot lu sur le remplissage");
        }
        push(self.past, page, "déjà-lu sur la page");
        push(self.past, band, "déjà-lu sur la bande");
        push(self.chrome, page, "libellé sur la page");
        push(self.chrome, self.surface, "libellé sur la surface");
        push(
            self.chrome,
            self.bar_hover.over(self.surface),
            "libellé sur un bouton survolé",
        );
        push(
            self.chrome,
            self.bar_pressed.over(self.surface),
            "libellé sur un bouton appuyé",
        );
        for (bg, what) in [
            (page, "bouton sur la page"),
            (self.surface, "bouton sur la surface"),
            (self.bar_hover.over(page), "bouton survolé sur la page"),
            (
                self.bar_pressed.over(self.surface),
                "bouton appuyé sur la surface",
            ),
        ] {
            push(self.bar_ink.over(bg), bg, what);
        }
        push(
            self.menu_ink.over(self.surface),
            self.surface,
            "menu sur la surface",
        );
        push(self.text, self.surface, "texte sur la surface");
        push(self.text, self.keycap.over(page), "texte sur une touche");
        push(self.text, self.editing.over(page), "texte en modification");
        push(self.text, self.selection.over(page), "texte sélectionné");
        push(
            self.chrome,
            self.keycap.over(page),
            "libellé sur une touche",
        );
        push(self.on_line, self.line, "sur la part lue");

        // L'interface.
        for (fg, name) in [
            (self.ink, "encre"),
            (self.muted, "légende"),
            (self.error, "erreur"),
        ] {
            for (bg, ground) in [
                (self.page, "la page"),
                (self.card, "une carte"),
                (self.hover, "un survol"),
                (self.control, "un champ"),
                (self.notice, "un bandeau"),
            ] {
                // L'erreur ne s'écrit jamais dans un bandeau.
                if name != "erreur" || ground != "un bandeau" {
                    push(fg, bg, &format!("{name} sur {ground}"));
                }
            }
        }
        // `muted` ne se pose jamais sur `selected` (choix de dessin).
        push(self.ink, self.selected, "encre sur une sélection");
        // Un titre désactivé du sommaire, posé sur la surface.
        push(self.muted, self.surface, "légende sur la surface");
        push(self.on_primary, self.primary, "bouton principal");
        push(
            self.on_primary,
            self.primary_pressed,
            "bouton principal appuyé",
        );
        let primary_hover = Tint {
            color: self.primary,
            alpha: 0.88,
        };
        push(
            self.on_primary,
            primary_hover.over(self.card),
            "bouton principal survolé",
        );
        push(self.on_accent, self.accent, "sur l'accent");
        push(self.background, self.error, "bouton d'alerte");
        // Les boutons et états « info » de gpui-component (`*_foreground`).
        push(self.background, self.ink, "bouton d'information");
        pairs
    }

    /// Les repères (focus, part lue, pouce, accent) contre leur fond : 3:1
    /// au moins, hors `FELT_EXCEPTIONS`.
    pub fn indicator_pairs(&self) -> Vec<(Rgb, Rgb, String)> {
        let mut pairs = Vec::new();
        for (bg, ground) in [
            (self.page, "la page"),
            (self.card, "une carte"),
            (self.control, "un champ"),
            (self.hover, "un survol"),
        ] {
            pairs.push((self.focus.over(bg), bg, format!("focus sur {ground}")));
        }
        pairs.push((
            self.line,
            self.track.over(self.surface),
            "part lue de la frise".into(),
        ));
        pairs.push((self.ink, self.card, "pouce de curseur".into()));
        pairs.push((self.accent, self.page, "accent sur la page".into()));
        pairs.push((self.accent, self.card, "accent sur une carte".into()));
        pairs
    }
}

/// L'état du thème : le choix des réglages, l'apparence du système et
/// « Augmenter le contraste ».
#[derive(Debug, Clone, Copy)]
pub struct ThemeState {
    pub choice: Theme,
    pub system_dark: bool,
    pub increase_contrast: bool,
}

impl Global for ThemeState {}

/// La police de l'interface choisie (`set_ui_font`) ; sans elle, `UI_FONT`.
struct UiFont(SharedString);

impl Global for UiFont {}

/// La palette en place ; sans état installé, celle du jour.
pub fn colors(cx: &App) -> &'static Palette {
    palette(appearance(cx))
}

pub fn appearance(cx: &App) -> Appearance {
    cx.try_global::<ThemeState>()
        .map_or(Appearance::Light, |s| {
            look(s.choice, s.system_dark, s.increase_contrast)
        })
}

/// Pose le thème au démarrage : le choix lu dans `config.toml`, l'apparence
/// du système telle que GPUI la voit.
pub fn install(choice: Theme, cx: &mut App) {
    let system_dark = is_dark(cx.window_appearance());
    let increase_contrast = current(cx).increase_contrast;
    cx.set_global(ThemeState {
        choice,
        system_dark,
        increase_contrast,
    });
    apply(cx);
}

/// Le choix des réglages a changé. Revenir à « Système » relit l'apparence
/// du système : elle a pu changer pendant qu'un thème était imposé.
pub fn set_choice(choice: Theme, cx: &mut App) {
    let mut state = current(cx);
    if state.choice == choice && cx.has_global::<ThemeState>() {
        return;
    }
    state.choice = choice;
    if choice == Theme::System {
        // Le cadre des fenêtres suit de nouveau le système (voir `apply`),
        // puis on lit ce qu'il montre.
        cx.set_window_appearance(None);
        state.system_dark = is_dark(cx.window_appearance());
    }
    cx.set_global(state);
    apply(cx);
}

/// L'apparence du système a changé (la fenêtre le dit). Sous un thème
/// imposé, la fenêtre ne fait que renvoyer celui-ci : rien ne change.
pub fn set_system_appearance(appearance: WindowAppearance, cx: &mut App) {
    let mut state = current(cx);
    if state.choice != Theme::System && cx.has_global::<ThemeState>() {
        return;
    }
    let dark = is_dark(appearance);
    if state.system_dark == dark && cx.has_global::<ThemeState>() {
        return;
    }
    state.system_dark = dark;
    cx.set_global(state);
    apply(cx);
}

/// « Augmenter le contraste » du système a changé : le thème contrasté
/// passe devant tout choix, puis s'efface pour lui.
pub fn set_increase_contrast(on: bool, cx: &mut App) {
    let mut state = current(cx);
    if state.increase_contrast == on && cx.has_global::<ThemeState>() {
        return;
    }
    state.increase_contrast = on;
    cx.set_global(state);
    apply(cx);
}

/// La police de l'interface a changé (réglages).
pub fn set_ui_font(family: SharedString, cx: &mut App) {
    cx.set_global(UiFont(family));
    if cx.has_global::<ThemeState>() {
        apply(cx);
    }
}

/// Pose le thème s'il ne l'est pas encore (une fenêtre ouverte sans
/// `install`, comme dans les essais).
pub fn ensure(cx: &mut App) {
    if !cx.has_global::<ThemeState>() {
        install(Theme::System, cx);
    }
}

fn current(cx: &App) -> ThemeState {
    cx.try_global::<ThemeState>()
        .copied()
        .unwrap_or(ThemeState {
            choice: Theme::System,
            system_dark: false,
            increase_contrast: false,
        })
}

/// La police de l'interface : celle du système (San Francisco sur le Mac),
/// comme l'app Mac.
pub const UI_FONT: &str = ".SystemUIFont";

/// Applique l'apparence voulue à gpui-component (le mode, puis toutes ses
/// couleurs, ses rayons, sa police) et redessine chaque fenêtre.
fn apply(cx: &mut App) {
    let appearance = appearance(cx);
    let p = palette(appearance);
    let mode = match appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark | Appearance::Contrast => ThemeMode::Dark,
    };
    let font: SharedString = cx
        .try_global::<UiFont>()
        .map_or_else(|| UI_FONT.into(), |f| f.0.clone());
    // Le mode charge le thème inscrit de gpui-component : nos couleurs
    // passent ensuite, dans une seconde modification (voir `Theme::update`).
    ComponentTheme::change(mode, None, cx);
    ComponentTheme::update(cx, |theme| {
        theme.colors = component_colors(p);
        theme.radius = px(10.);
        theme.radius_lg = px(16.);
        // Les coins du cadre sous Linux, décoré par le client
        // (`window_border`, posé par `Root`) ; sans effet ailleurs.
        theme.window_radius = px(crate::frame::PANEL_RADIUS);
        theme.font_size = px(13.);
        theme.font_family = font;
    });
    let state = current(cx);
    cx.set_window_appearance(frame_appearance(state.choice, state.increase_contrast));
    cx.refresh_windows();
}

/// Le cadre des fenêtres (barre de titre du Mac) : il suit un thème imposé,
/// et le thème contrasté (sombre) quand celui-ci passe devant ; « Système »
/// le laisse toujours au système, pour que `system_dark` reste ce que le
/// système montre. Sans effet hors du Mac.
pub fn frame_appearance(choice: Theme, increase_contrast: bool) -> Option<WindowAppearance> {
    match choice {
        Theme::System => None,
        _ if increase_contrast => Some(WindowAppearance::Dark),
        Theme::Light => Some(WindowAppearance::Light),
        Theme::Dark => Some(WindowAppearance::Dark),
    }
}

/// Toutes les couleurs de gpui-component, tirées de la palette.
pub fn component_colors(p: &Palette) -> ThemeColor {
    paint_over(ThemeColor::default(), p)
}

/// Repeint chaque champ de `c` : aucun ne doit garder la valeur de départ
/// (`every_component_color_is_assigned`).
fn paint_over(mut c: ThemeColor, p: &Palette) -> ThemeColor {
    // L'encre à 0 : invisible, mais distincte du transparent noir par
    // défaut, même en contraste où la page est noire (le test le voit
    // repeint).
    let transparent = Tint {
        color: p.ink,
        alpha: 0.0,
    }
    .hsla();
    let light = |color: Rgb| Tint { color, alpha: 0.15 }.hsla();
    // Le survol de l'action principale : l'encre à 88 % (`Kit.swift:330-331`).
    let primary_hover = Tint {
        color: p.primary,
        alpha: 0.88,
    }
    .hsla();

    // Le fond, le texte, les filets.
    c.background = p.background();
    c.foreground = p.text();
    c.border = p.divider();
    c.window_border = p.border();
    c.caret = p.text();
    c.ring = p.focus();
    c.selection = p.selection();
    c.overlay = p.shadow();
    // Le bord du champ se fond dans son fond : pas de filet visible.
    c.input = p.control();
    c.drag_border = p.focus();
    c.drop_target = p.hover();
    c.link = p.text();
    c.link_hover = p.text();
    c.link_active = p.text();
    c.skeleton = p.hover();

    // Survol (menus, listes, boutons fantômes) et choix.
    c.accent = p.hover();
    c.accent_foreground = p.ink();
    c.muted = p.control();
    c.muted_foreground = p.muted();
    c.secondary = p.control();
    c.secondary_hover = p.hover();
    c.secondary_active = p.selected();
    c.secondary_foreground = p.ink();

    // L'action principale, à l'encre.
    c.primary = p.primary();
    c.primary_hover = primary_hover;
    c.primary_active = p.primary_pressed();
    c.primary_foreground = p.on_primary();

    // Les boutons.
    c.button = p.control();
    c.button_hover = p.hover();
    c.button_active = p.selected();
    c.button_foreground = p.ink();
    c.button_primary = p.primary();
    c.button_primary_hover = primary_hover;
    c.button_primary_active = p.primary_pressed();
    c.button_primary_foreground = p.on_primary();
    c.button_secondary = p.control();
    c.button_secondary_hover = p.hover();
    c.button_secondary_active = p.selected();
    c.button_secondary_foreground = p.ink();
    c.button_danger = p.error();
    c.button_danger_hover = p.error();
    c.button_danger_active = p.error();
    c.button_danger_foreground = p.background();
    c.button_info = p.ink();
    c.button_info_hover = p.ink();
    c.button_info_active = p.ink();
    c.button_info_foreground = p.background();
    c.button_success = p.accent();
    c.button_success_hover = p.accent();
    c.button_success_active = p.accent();
    c.button_success_foreground = p.on_accent();
    c.button_warning = p.accent();
    c.button_warning_hover = p.accent();
    c.button_warning_active = p.accent();
    c.button_warning_foreground = p.on_accent();

    // Les états.
    c.danger = p.error();
    c.danger_hover = p.error();
    c.danger_active = p.error();
    c.danger_foreground = p.background();
    c.info = p.ink();
    c.info_hover = p.ink();
    c.info_active = p.ink();
    c.info_foreground = p.background();
    c.success = p.accent();
    c.success_hover = p.accent();
    c.success_active = p.accent();
    c.success_foreground = p.on_accent();
    c.warning = p.accent();
    c.warning_hover = p.accent();
    c.warning_active = p.accent();
    c.warning_foreground = p.on_accent();

    // Les listes (sommaire) et les tableaux. La ligne active n'a pas de
    // fond : le sommaire peint lui-même la section lue, le curseur se voit
    // par l'anneau.
    c.list = p.surface();
    c.list_even = p.surface();
    c.list_head = p.surface();
    c.list_hover = p.hover();
    c.list_active = transparent;
    c.list_active_border = p.focus();
    c.list_highlight_foreground = p.ink();
    c.table = p.card();
    c.table_even = p.page();
    c.table_head = p.page();
    c.table_head_foreground = p.muted();
    c.table_foot = p.page();
    c.table_foot_foreground = p.muted();
    c.table_hover = p.hover();
    c.table_active = p.selected();
    c.table_active_border = p.focus();
    c.table_row_border = p.divider();

    // Les surfaces posées.
    c.popover = p.card();
    c.popover_foreground = p.ink();
    c.accordion = p.card();
    c.group_box = p.card();
    c.group_box_foreground = p.ink();
    c.description_list_label = p.page();
    c.description_list_label_foreground = p.muted();
    c.sidebar = p.card();
    c.sidebar_foreground = p.ink();
    c.sidebar_border = p.divider();
    c.sidebar_accent = p.selected();
    c.sidebar_accent_foreground = p.ink();
    c.sidebar_primary = p.primary();
    c.sidebar_primary_foreground = p.on_primary();
    c.title_bar = p.background();
    c.title_bar_border = p.border();
    c.status_bar = p.background();
    c.status_bar_border = p.border();
    c.tab = transparent;
    c.tab_bar = p.control();
    c.tab_bar_segmented = p.control();
    c.tab_active = p.card();
    c.tab_active_foreground = p.ink();
    c.tab_foreground = p.muted();

    // Les curseurs, la progression, l'interrupteur, le défilement.
    c.slider_bar = p.accent();
    c.slider_thumb = p.ink();
    c.progress_bar = p.accent();
    // `switch` est la piste d'un interrupteur éteint ; allumé, il prend
    // `primary` (l'encre) ou sa `.color(…)` : `kit::switch` lui donne le
    // citron, comme `notionSwitch` (`Kit.swift:374-375`). Éteint, un gris
    // neutre : `selected` plutôt que `control`, qui vaut la page le jour
    // (#F2F2F2) et y disparaîtrait.
    c.switch = p.selected();
    c.switch_thumb = p.card();
    c.scrollbar = transparent;
    c.scrollbar_thumb = p.scroll_thumb();
    c.scrollbar_thumb_hover = p.muted();

    // Les graphiques et les teintes nommées : la palette, sans autre teinte.
    c.chart_1 = p.accent();
    c.chart_2 = p.ink();
    c.chart_3 = p.muted();
    c.chart_4 = p.error();
    c.chart_5 = p.muted();
    c.chart_bullish = p.accent();
    c.chart_bearish = p.error();
    c.chart_grid = p.divider();
    c.red = p.error();
    c.red_light = light(p.error);
    c.green = p.accent();
    c.green_light = light(p.accent);
    c.blue = p.ink();
    c.blue_light = light(p.ink);
    c.yellow = p.accent();
    c.yellow_light = light(p.accent);
    c.magenta = p.ink();
    c.magenta_light = light(p.ink);
    c.cyan = p.ink();
    c.cyan_light = light(p.ink);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_follows_the_contrast_theme_unless_system() {
        assert_eq!(frame_appearance(Theme::System, false), None);
        assert_eq!(frame_appearance(Theme::System, true), None);
        assert_eq!(
            frame_appearance(Theme::Light, false),
            Some(WindowAppearance::Light)
        );
        assert_eq!(
            frame_appearance(Theme::Light, true),
            Some(WindowAppearance::Dark)
        );
        assert_eq!(
            frame_appearance(Theme::Dark, false),
            Some(WindowAppearance::Dark)
        );
        assert_eq!(
            frame_appearance(Theme::Dark, true),
            Some(WindowAppearance::Dark)
        );
    }

    #[test]
    fn switch_is_neutral_off() {
        for p in [&LIGHT, &DARK, &CONTRAST] {
            let c = component_colors(p);
            // Éteint : un gris neutre, jamais le citron ni la page.
            assert_eq!(c.switch, p.selected(), "{}", p.name);
            assert_ne!(c.switch, p.accent(), "{}", p.name);
            assert_ne!(c.switch, p.page(), "{}", p.name);
            assert_eq!(c.switch_thumb, p.card(), "{}", p.name);
        }
    }

    #[test]
    fn contrast_is_wcag_2() {
        assert!((contrast(Rgb(0x000000), Rgb(0xffffff)) - 21.0).abs() < 1e-3);
        assert!((contrast(Rgb(0xffffff), Rgb(0x000000)) - 21.0).abs() < 1e-3);
        assert!((contrast(Rgb(0x777777), Rgb(0x777777)) - 1.0).abs() < 1e-6);
        // Valeurs de référence (WebAIM) : #767676 sur blanc, 4,54:1.
        assert!((contrast(Rgb(0x767676), Rgb(0xffffff)) - 4.54).abs() < 0.01);
    }

    #[test]
    fn resolve_follows_the_system_only_for_system() {
        assert_eq!(resolve(Theme::System, false), Appearance::Light);
        assert_eq!(resolve(Theme::System, true), Appearance::Dark);
        assert_eq!(resolve(Theme::Light, true), Appearance::Light);
        assert_eq!(resolve(Theme::Dark, false), Appearance::Dark);
    }

    #[test]
    fn contrast_wins_over_every_choice() {
        for theme in [Theme::System, Theme::Light, Theme::Dark] {
            for dark in [false, true] {
                assert_eq!(look(theme, dark, true), Appearance::Contrast);
                assert_eq!(look(theme, dark, false), resolve(theme, dark));
            }
        }
        assert_eq!(palette(Appearance::Contrast), &CONTRAST);
    }

    #[test]
    fn felt_values_match_the_swift() {
        // Lecture (`Theme.swift:53-75`).
        assert_eq!(LIGHT.background, Rgb(0xffffff));
        assert_eq!(LIGHT.text, Rgb(0x1a1a1a));
        assert_eq!(DARK.background, Rgb(0x161616));
        assert_eq!(DARK.text, Rgb(0xe6e6e6));
        assert_eq!(CONTRAST.background, Rgb(0x000000));
        assert_eq!(CONTRAST.text, Rgb(0xffffff));

        assert_eq!(LIGHT.past, Rgb(0x9a9a9a));
        assert_eq!(LIGHT.word_text, Rgb(0x0a0a0a));
        assert_eq!(DARK.past, Rgb(0x7a7a7a));
        assert_eq!(DARK.word_text, Rgb(0xffffff));
        assert_eq!(CONTRAST.past, Rgb(0xb0b0b0));
        assert_eq!(CONTRAST.word_text, Rgb(0xffffff));

        assert_eq!(LIGHT.band, tint(0xc6f36b, 0.22));
        assert_eq!(DARK.band, tint(0xffffff, 0.06));
        assert_eq!(CONTRAST.band, tint(0xffe600, 0.20));

        assert_eq!(LIGHT.pill, tint(0xc6f36b, 0.45));
        assert_eq!(LIGHT.wipe, Some(tint(0xc6f36b, 0.55)));
        assert_eq!(DARK.pill, tint(0xc6f36b, 0.20));
        assert_eq!(DARK.wipe, Some(tint(0xc6f36b, 0.30)));
        assert_eq!(CONTRAST.pill, tint(0xffe600, 0.35));
        assert_eq!(CONTRAST.wipe, None);

        assert_eq!(LIGHT.line, Rgb(0x141414));
        assert_eq!(LIGHT.on_line, Rgb(0xffffff));
        assert_eq!(DARK.line, Rgb(0xc6f36b));
        assert_eq!(DARK.on_line, Rgb(0x141414));
        assert_eq!(CONTRAST.line, Rgb(0xffe600));
        assert_eq!(CONTRAST.on_line, Rgb(0x000000));

        assert_eq!(LIGHT.chrome, Rgb(0x4a4a4a));
        assert_eq!(LIGHT.border, Rgb(0xebebeb));
        assert_eq!(LIGHT.surface, Rgb(0xf3f3f3));
        assert_eq!(DARK.chrome, Rgb(0xb5b5b5));
        assert_eq!(DARK.border, Rgb(0x2a2a2a));
        assert_eq!(DARK.surface, Rgb(0x222222));
        assert_eq!(CONTRAST.chrome, Rgb(0xffffff));
        assert_eq!(CONTRAST.border, Rgb(0xffffff));
        assert_eq!(CONTRAST.surface, Rgb(0x000000));

        assert_eq!(LIGHT.edge, None);
        assert_eq!(DARK.edge, None);
        assert_eq!(CONTRAST.edge, Some(Rgb(0xffffff)));

        // Interface (`Kit.swift:23-46`, `ErrorText.swift:40-46`).
        assert_eq!(LIGHT.page, Rgb(0xf2f2f2));
        assert_eq!(LIGHT.card, Rgb(0xffffff));
        assert_eq!(DARK.page, Rgb(0x0e0e0e));
        assert_eq!(DARK.card, Rgb(0x1c1c1c));
        assert_eq!(CONTRAST.page, Rgb(0x000000));
        assert_eq!(CONTRAST.card, Rgb(0x000000));

        assert_eq!(LIGHT.ink, Rgb(0x141414));
        assert_eq!(LIGHT.muted, Rgb(0x666666));
        assert_eq!(LIGHT.faint, Rgb(0x8f8f8f));
        assert_eq!(DARK.ink, Rgb(0xededed));
        assert_eq!(DARK.muted, Rgb(0xa0a0a0));
        assert_eq!(DARK.faint, Rgb(0x7a7a7a));
        assert_eq!(CONTRAST.ink, Rgb(0xffffff));
        assert_eq!(CONTRAST.muted, Rgb(0xb0b0b0));
        assert_eq!(CONTRAST.faint, Rgb(0xb0b0b0));

        assert_eq!(LIGHT.divider, Rgb(0xededed));
        assert_eq!(LIGHT.hover, Rgb(0xe9e9e9));
        assert_eq!(LIGHT.selected, Rgb(0xe0e0e0));
        assert_eq!(LIGHT.control, Rgb(0xf2f2f2));
        assert_eq!(DARK.divider, Rgb(0x2a2a2a));
        assert_eq!(DARK.hover, Rgb(0x2c2c2c));
        assert_eq!(DARK.selected, Rgb(0x343434));
        assert_eq!(DARK.control, Rgb(0x2a2a2a));
        assert_eq!(CONTRAST.divider, Rgb(0xffffff));
        assert_eq!(CONTRAST.hover, Rgb(0x2c2c2c));
        assert_eq!(CONTRAST.selected, Rgb(0x3a3a3a));
        assert_eq!(CONTRAST.control, Rgb(0x1c1c1c));

        assert_eq!(LIGHT.accent, Rgb(0xa6e35a));
        assert_eq!(LIGHT.on_accent, Rgb(0x141414));
        assert_eq!(DARK.accent, Rgb(0xc6f36b));
        assert_eq!(DARK.on_accent, Rgb(0x141414));
        assert_eq!(CONTRAST.accent, Rgb(0xffe600));
        assert_eq!(CONTRAST.on_accent, Rgb(0x000000));

        assert_eq!(LIGHT.primary, Rgb(0x141414));
        assert_eq!(LIGHT.primary_pressed, Rgb(0x3a3a3a));
        assert_eq!(LIGHT.on_primary, Rgb(0xffffff));
        assert_eq!(DARK.primary, Rgb(0xf2f2f2));
        assert_eq!(DARK.primary_pressed, Rgb(0xc8c8c8));
        assert_eq!(DARK.on_primary, Rgb(0x141414));
        assert_eq!(CONTRAST.primary, Rgb(0xffffff));
        assert_eq!(CONTRAST.primary_pressed, Rgb(0xc8c8c8));
        assert_eq!(CONTRAST.on_primary, Rgb(0x000000));

        assert_eq!(LIGHT.error, Rgb(0xa8140c));
        assert_eq!(DARK.error, Rgb(0xffa8a3));
        assert_eq!(CONTRAST.error, Rgb(0xffa8a3));

        // Le bandeau d'avertissement (`ReglagesView.swift:305`).
        assert_eq!(LIGHT.notice, Rgb(0xfbf3db));
        assert_eq!(DARK.notice, Rgb(0x3a3220));
        assert_eq!(CONTRAST.notice, Rgb(0x000000));

        // Le focus et la sélection : ce plan.
        assert_eq!(LIGHT.focus, tint(0x141414, 0.5));
        assert_eq!(DARK.focus, tint(0xededed, 0.5));
        assert_eq!(CONTRAST.focus, tint(0xffe600, 1.0));
        assert_eq!(LIGHT.selection, tint(0xc6f36b, 0.45));
        assert_eq!(DARK.selection, tint(0xc6f36b, 0.30));
        assert_eq!(CONTRAST.selection, tint(0xffe600, 0.35));

        // Les dérivés, du texte ou du chrome de chaque palette.
        for p in [&LIGHT, &DARK, &CONTRAST] {
            let of = |color: Rgb, alpha| Tint { color, alpha };
            assert_eq!(p.bar_hover, of(p.text, 0.08), "{}", p.name);
            assert_eq!(p.bar_pressed, of(p.text, 0.14), "{}", p.name);
            assert_eq!(p.track, of(p.text, 0.12), "{}", p.name);
            assert_eq!(p.keycap, of(p.text, 0.07), "{}", p.name);
            assert_eq!(p.editing, of(p.text, 0.05), "{}", p.name);
            assert_eq!(p.scroll_thumb, of(p.chrome, 0.45), "{}", p.name);
            assert_eq!(p.shadow, tint(0x000000, 0.12), "{}", p.name);
        }
    }

    /// Chaque paire de la palette, avec son seuil : 4,5 pour le texte, 3
    /// pour les repères.
    fn every_pair(p: &Palette) -> Vec<(Rgb, Rgb, String, f32)> {
        let text = p.text_pairs().into_iter().map(|(f, b, w)| (f, b, w, 4.5));
        let marks = p.indicator_pairs().into_iter();
        text.chain(marks.map(|(f, b, w)| (f, b, w, 3.0))).collect()
    }

    fn exception(p: &Palette, what: &str) -> Option<f32> {
        FELT_EXCEPTIONS
            .iter()
            .find(|(name, pair, _)| *name == p.name && *pair == what)
            .map(|e| e.2)
    }

    #[test]
    fn palette_meets_contrast() {
        for p in [&LIGHT, &DARK, &CONTRAST] {
            for (fg, bg, what, floor) in every_pair(p) {
                let ratio = contrast(fg, bg);
                let kind = if floor > 4.0 { "texte" } else { "repère" };
                let note = if exception(p, &what).is_some() {
                    " (exception Felt)"
                } else {
                    ""
                };
                // `--nocapture` : la table des rapports, pour le rapport.
                println!("{} | {kind} | {what} | {ratio:.2}{note}", p.name);
                if exception(p, &what).is_none() {
                    assert!(ratio >= floor, "{} {what} : {ratio:.2}:1", p.name);
                }
            }
        }
    }

    #[test]
    fn felt_exceptions_are_pinned() {
        // Exactement ces paires échouent, à 0,01 près, et aucune autre.
        let expected = [
            ("Papier", "déjà-lu sur la page", 2.81),
            ("Papier", "déjà-lu sur la bande", 2.65),
            ("Nuit", "déjà-lu sur la page", 4.22),
            ("Nuit", "déjà-lu sur la bande", 3.62),
            ("Nuit", "mot lu sur le remplissage", 4.43),
            ("Papier", "accent sur la page", 1.36),
            ("Papier", "accent sur une carte", 1.53),
        ];
        assert_eq!(FELT_EXCEPTIONS.len(), expected.len());
        for ((name, pair, ratio), (e_name, e_pair, e_ratio)) in FELT_EXCEPTIONS.iter().zip(expected)
        {
            assert_eq!((*name, *pair), (e_name, e_pair));
            assert!((ratio - e_ratio).abs() < 0.01, "{name} {pair} : {ratio}");
        }

        // Recalculées : chaque exception échoue bien, avec ce rapport, et
        // aucune autre paire n'échoue.
        let mut failing = Vec::new();
        for p in [&LIGHT, &DARK, &CONTRAST] {
            for (fg, bg, what, floor) in every_pair(p) {
                let ratio = contrast(fg, bg);
                if ratio < floor {
                    failing.push((p.name, what.clone(), ratio));
                }
                if let Some(pinned) = exception(p, &what) {
                    assert!(
                        (ratio - pinned).abs() < 0.01,
                        "{} {what} : {ratio:.2}:1, attendu {pinned}",
                        p.name
                    );
                }
            }
        }
        let mut got: Vec<_> = failing.iter().map(|f| (f.0, f.1.as_str())).collect();
        let mut want: Vec<_> = expected.iter().map(|e| (e.0, e.1)).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "les paires sous leur seuil : {failing:?}");
    }

    #[test]
    fn every_component_color_is_assigned() {
        // Trois départs différents : un champ oublié garderait la valeur de
        // son départ, et les trois résultats différeraient sur ce champ.
        let bases = [
            ThemeColor::default(),
            *ThemeColor::light(),
            *ThemeColor::dark(),
        ];
        let starts: Vec<_> = bases.iter().map(|b| fields(&format!("{b:?}"))).collect();
        assert!(starts[0].len() > 100, "toutes les couleurs sont lues");
        for p in [&LIGHT, &DARK, &CONTRAST] {
            let painted: Vec<_> = bases
                .iter()
                .map(|b| fields(&format!("{:?}", paint_over(*b, p))))
                .collect();
            for field in starts[0].keys() {
                let same_result = painted[1][field] == painted[0][field]
                    && painted[2][field] == painted[0][field];
                // Un champ égal dans les trois départs (transparent partout,
                // comme `tab`) : il doit au moins avoir changé.
                let blind =
                    starts[1][field] == starts[0][field] && starts[2][field] == starts[0][field];
                assert!(
                    same_result && (!blind || painted[0][field] != starts[0][field]),
                    "{} : {field} n'est pas repeint",
                    p.name
                );
            }
        }
    }

    /// `champ: Hsla { … }` de l'affichage de débogage de `ThemeColor`.
    fn fields(debug: &str) -> std::collections::BTreeMap<String, String> {
        let body = debug
            .trim_start_matches("ThemeColor {")
            .trim_end_matches('}');
        body.split("}, ")
            .filter_map(|part| {
                let (name, value) = part.split_once(": ")?;
                Some((
                    name.trim().to_string(),
                    format!("{} }}", value.trim().trim_end_matches(['}', ' '])),
                ))
            })
            .collect()
    }
}
