//! Les boutons de barre de l'app Mac (`BarButtonStyle`,
//! `PlayerBar.swift:64-124`), partagés par l'en-tête, la recherche, la
//! barre de lecture, les réglages et l'éditeur : une cible de 32 au moins,
//! un glyphe de 16, transparents au repos, un fond léger au survol (et
//! quand le bouton est choisi), plus marqué à l'appui ; à 40 % désactivés.
//! Aucun ne prend le focus au clic : les touches restent à la lecture.
//!
//! Puis les pièces des pages de l'interface (`Kit.swift`) : l'échelle des
//! textes, les cartes pleines et sans bord, leurs lignes à deux colonnes,
//! les menus locaux, la valeur d'un curseur, les touches et les encadrés.

use gpui::{div, prelude::*, px, App, Div, ElementId, FontWeight, Hsla, SharedString};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_component::switch::Switch;
use gpui_component::{Disableable, Icon, Selectable, Sizable};
use gpui_kit_assets::IconName;

use crate::theme::{self, Palette};

/// La cible de chaque bouton de barre : au moins 32 × 32.
pub const TARGET: f32 = 32.0;
/// Le glyphe des boutons de barre.
pub const GLYPH: f32 = 16.0;
/// Le rayon du fond de survol.
pub const RADIUS: f32 = 10.0;
/// Un bouton de barre désactivé, tout entier (`BarButtonStyle`).
pub const DISABLED_OPACITY: f32 = 0.4;
/// Un bouton de l'interface désactivé (`NotionButtonStyle`).
pub const BUTTON_DISABLED_OPACITY: f32 = 0.45;

/// Les marges d'un bouton titré.
const LABEL_PAD: f32 = 8.0;

/// Les couleurs d'un bouton de barre, selon son état.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarColors {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selected: Hsla,
    pub foreground: Hsla,
    pub selected_foreground: Hsla,
}

/// Les couleurs Felt : le texte à 8 % au survol et choisi, à 14 % à
/// l'appui ; l'encre des boutons (`bar_ink`, celle des libellés du Mac),
/// celle du texte quand le bouton est choisi.
pub fn bar_colors(p: &Palette) -> BarColors {
    BarColors {
        rest: gpui::transparent_black(),
        hover: p.bar_hover(),
        pressed: p.bar_pressed(),
        selected: p.bar_hover(),
        foreground: p.bar_ink(),
        selected_foreground: p.text(),
    }
}

/// Un bouton de barre, choisi ou non. Sans intitulé, il fait 32 × 32 ;
/// avec, 32 de haut et 8 de marge de chaque côté. Une autre taille passe
/// par `Styled` (`.size(px(28.)).min_w(px(28.))`). Désactivé par
/// `BarButton::enabled`, qui pose aussi l'opacité.
pub fn bar_button(id: impl Into<ElementId>, selected: bool, cx: &App) -> Button {
    let c = bar_colors(theme::colors(cx));
    let foreground = if selected {
        c.selected_foreground
    } else {
        c.foreground
    };
    // gpui-component peint un bouton choisi de sa couleur d'appui ; choisi,
    // il n'a pas d'appui à montrer (il n'en enregistre pas).
    let variant = ButtonCustomVariant::new(cx)
        .color(c.rest)
        .foreground(foreground)
        .hover(c.hover)
        .active(if selected { c.selected } else { c.pressed });
    Button::new(id)
        .custom(variant)
        // Le glyphe vaut les trois quarts de la taille ; le texte, à cette
        // taille, est celui de l'interface (13).
        .with_size(px(GLYPH / 0.75))
        .h(px(TARGET))
        .min_w(px(TARGET))
        .px(px(LABEL_PAD))
        .rounded(px(RADIUS))
        .text_color(foreground)
        .tab_stop(false)
        .cursor_pointer()
        .selected(selected)
}

/// Le chemin d'un dessin de l'app (`app/assets/icons`, `OWN_ICONS`).
pub fn icon_path(name: &str) -> SharedString {
    format!("icons/{name}.svg").into()
}

/// L'encre d'un bouton de barre : celle des contrôles, celle du texte quand
/// il est choisi.
fn ink(selected: bool, cx: &App) -> Hsla {
    let c = bar_colors(theme::colors(cx));
    if selected {
        c.selected_foreground
    } else {
        c.foreground
    }
}

/// Un dessin de l'app, `width` × 32 de haut : les symboles du Mac y sont
/// posés à leurs mesures (`app/assets/icons`), sans redimensionnement.
fn drawing(name: &str, width: f32, color: Hsla) -> gpui::Svg {
    gpui::svg()
        .path(icon_path(name))
        .flex_none()
        .w(px(width))
        .h(px(TARGET))
        .text_color(color)
}

/// Un bouton de barre fait d'un seul dessin (`BarIconButton`) : la cible de
/// 32 × 32, le dessin à cette taille, le symbole du Mac à sa place
/// (`app/assets/icons`, une boîte de 32 pt).
/// Un élément qu'on clique dans la barre de titre (`gpui_component::TitleBar`) :
/// il cache ce qui est sous lui. Sous Windows, la rangée de la barre est une
/// zone de déplacement ; sans ce blocage, GPUI y répond `HTCAPTION`, Windows
/// prend l'appui pour un déplacement de la fenêtre et le clic n'arrive
/// jamais à l'élément. Pas sur les boutons de barre eux-mêmes : un
/// déclencheur de menu qui les entoure ne recevrait plus l'appui.
pub fn in_title_bar(child: impl IntoElement) -> Div {
    div().occlude().child(child)
}

pub fn glyph_button(id: impl Into<ElementId>, name: &str, selected: bool, cx: &App) -> Button {
    glyph_button_wide(id, name, TARGET, selected, cx)
}

/// Un bouton de barre fait d'un seul dessin, d'une autre largeur que la
/// cible (le menu de la sortie audio du Mac, sans cadre minimal, fait 21).
pub fn glyph_button_wide(
    id: impl Into<ElementId>,
    name: &str,
    width: f32,
    selected: bool,
    cx: &App,
) -> Button {
    bar_button(id, selected, cx)
        .px_0()
        .w(px(width))
        .min_w(px(width))
        .child(drawing(name, width, ink(selected, cx)))
}

/// L'icône d'un bouton titré de l'en-tête (`HeaderButton`) : son dessin, la
/// largeur de sa boîte (jusqu'au début de l'intitulé, l'espace du `Label`
/// du Mac compris), et le milieu de son trait, pour la centrer seule.
#[derive(Debug, Clone, Copy)]
pub struct HeaderIcon {
    pub name: &'static str,
    pub width: f32,
    pub center: f32,
}

/// Coller (`doc.on.clipboard`).
pub const PASTE_ICON: HeaderIcon = HeaderIcon {
    name: "doc-on-clipboard",
    width: 24.0,
    center: 8.4,
};
/// Sommaire (`list.bullet`).
pub const CONTENTS_ICON: HeaderIcon = HeaderIcon {
    name: "list-bullet",
    width: 23.5,
    center: 8.0,
};
/// Rechercher (`magnifyingglass`).
pub const SEARCH_ICON: HeaderIcon = HeaderIcon {
    name: "magnifyingglass",
    width: 23.5,
    center: 7.0,
};
/// Modifier (`pencil`).
pub const EDIT_ICON: HeaderIcon = HeaderIcon {
    name: "pencil",
    width: 21.0,
    center: 6.0,
};

/// Un bouton titré de l'en-tête (`HeaderButton`, `BarControls.swift:106-133`) :
/// l'icône puis l'intitulé en 13, 8 de marge de chaque côté, 32 de haut.
/// Compact (`labelStyle(.iconOnly)`), l'icône seule, centrée sur 32 × 32.
pub fn header_button(
    id: impl Into<ElementId>,
    icon: HeaderIcon,
    label: SharedString,
    compact: bool,
    selected: bool,
    cx: &App,
) -> Button {
    let color = ink(selected, cx);
    let button = bar_button(id, selected, cx).accessibility_label(label.clone());
    if compact {
        button.px_0().w(px(TARGET)).child(
            div().relative().flex_none().size(px(TARGET)).child(
                drawing(icon.name, icon.width, color)
                    .absolute()
                    .top_0()
                    .left(px(TARGET / 2.0 - icon.center)),
            ),
        )
    } else {
        button.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .text_size(px(13.0))
                .font_weight(FontWeight::NORMAL)
                .child(drawing(icon.name, icon.width, color))
                .child(label),
        )
    }
}

/// L'état actif d'un bouton de barre.
pub trait BarButton {
    /// Désactivé : sans effet au clic, et à 40 % d'opacité, glyphe et texte
    /// compris (le gris de gpui-component ne vaut pas l'encre des
    /// contrôles).
    fn enabled(self, enabled: bool) -> Self;
}

impl BarButton for Button {
    fn enabled(self, enabled: bool) -> Self {
        enabled_at(self, enabled, DISABLED_OPACITY)
    }
}

/// Désactivé : sans effet au clic, le curseur ordinaire, et le bouton
/// entier à cette opacité.
fn enabled_at(button: Button, enabled: bool, opacity: f32) -> Button {
    button
        .disabled(!enabled)
        .when(!enabled, |b| b.opacity(opacity).cursor_default())
}

/// Les chiffres à chasse fixe de la police de l'interface : une valeur qui
/// change ne fait pas danser la ligne.
pub fn tabular() -> gpui::FontFeatures {
    gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

/// Le genre d'un bouton de l'interface (`NotionButtonStyle.Kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// L'action principale, à l'encre.
    Primary,
    /// Un bouton plein, sur `control`.
    Secondary,
    /// Un bouton sans fond au repos.
    Plain,
}

/// Un bouton de l'interface (`NotionButtonStyle`, `Kit.swift:293-351`) :
/// 13, 32 de haut, marges 16, rayon 10. L'action principale à l'encre
/// (88 % au survol, `primary_pressed` à l'appui) ; un bouton secondaire
/// sur `control`, un bouton plain transparent, puis `hover` au survol et
/// `selected` à l'appui. Désactivé, à 45 % (`BUTTON_DISABLED_OPACITY`).
/// `p` : la palette de la surface (les réglages gardent le clair ou le
/// sombre même en contraste, `settings::palette`).
pub fn button(
    id: impl Into<ElementId>,
    kind: Kind,
    enabled: bool,
    p: &Palette,
    cx: &App,
) -> Button {
    // Le fond au repos, posé tel quel : la variante le peindrait à 20 %.
    let rest = match kind {
        Kind::Primary => p.primary(),
        Kind::Secondary => p.control(),
        Kind::Plain => gpui::transparent_black(),
    };
    let variant = match kind {
        Kind::Primary => ButtonCustomVariant::new(cx)
            .color(p.primary())
            .foreground(p.on_primary())
            .hover(p.primary().opacity(0.88))
            .active(p.primary_pressed()),
        Kind::Secondary | Kind::Plain => ButtonCustomVariant::new(cx)
            .color(if kind == Kind::Plain {
                gpui::transparent_black()
            } else {
                p.control()
            })
            .foreground(p.ink())
            .hover(p.hover())
            .active(p.selected()),
    };
    let button = Button::new(id)
        .custom(variant)
        // À cette taille, le texte est celui de l'interface (13).
        .with_size(px(GLYPH / 0.75))
        .h(px(32.0))
        .px(px(16.0))
        .rounded(px(RADIUS))
        .bg(rest)
        .font_weight(if kind == Kind::Primary {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .cursor_pointer();
    enabled_at(button, enabled, BUTTON_DISABLED_OPACITY)
}

/// L'échelle des textes de l'interface (`Kit.swift:50-57`) : 13 pour tout
/// ce qu'on lit, jamais moins de 12. Chaque taille avec sa graisse.
pub mod typo {
    use gpui::FontWeight;

    pub const PAGE_TITLE: (f32, FontWeight) = (26., FontWeight::EXTRA_BOLD);
    pub const SECTION_TITLE: (f32, FontWeight) = (14., FontWeight::SEMIBOLD);
    pub const ROW_TITLE: (f32, FontWeight) = (13., FontWeight::MEDIUM);
    pub const BODY: (f32, FontWeight) = (13., FontWeight::NORMAL);
    pub const DETAIL: (f32, FontWeight) = (12., FontWeight::NORMAL);
    pub const CAPTION: (f32, FontWeight) = (12., FontWeight::MEDIUM);
}

/// Un texte à une taille de l'échelle (`typo`).
fn sized(this: Div, (size, weight): (f32, FontWeight)) -> Div {
    this.text_size(px(size)).font_weight(weight)
}

/// Le rayon des cartes et des encadrés.
pub const CARD_RADIUS: f32 = 16.0;
/// La marge gauche et droite du contenu d'une carte (`Space.inset`).
pub const INSET: f32 = 20.0;
/// La hauteur minimale d'une ligne (`Space.row`).
pub const ROW_HEIGHT: f32 = 56.0;

/// Le filet `edge` des surfaces posées, en contraste seulement : ailleurs,
/// rien.
fn edged(this: Div, p: &Palette) -> Div {
    match p.edge() {
        Some(edge) => this.border_1().border_color(edge),
        None => this,
    }
}

/// Une carte (`SettingsGroup`, `Kit.swift:104-131`) : pleine, rayon 16,
/// sans bord, ses lignes en colonne.
pub fn card(p: &Palette) -> Div {
    edged(
        div()
            .flex()
            .flex_col()
            .rounded(px(CARD_RADIUS))
            .bg(p.card()),
        p,
    )
}

/// Une ligne d'une carte (`SettingRow`, `Kit.swift:140-169`) : le texte à
/// gauche, le contrôle à droite, centrés sur la hauteur ; 56 au moins,
/// marges 20 × 14. Sauf la première, un filet `divider` au-dessus, en
/// retrait de 20 de chaque côté comme sur le Mac.
pub fn row(p: &Palette, first: bool) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .min_h(px(ROW_HEIGHT))
        .px(px(INSET))
        .py(px(14.0))
        .when(!first, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(INSET))
                    .right(px(INSET))
                    .h(px(1.0))
                    .bg(p.divider()),
            )
        })
}

/// Le texte d'une ligne : son titre (13 medium, à l'encre), sa description
/// dessous (12, `muted`) ; il prend la largeur que le contrôle laisse.
pub fn row_text(p: &Palette, title: SharedString, detail: Option<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(px(4.0))
        .child(
            sized(div(), typo::ROW_TITLE)
                .text_color(p.ink())
                .child(title),
        )
        .children(detail.map(|detail| {
            sized(div(), typo::DETAIL)
                .text_color(p.muted())
                .child(detail)
        }))
}

/// La hauteur d'un menu local.
pub const MENU_HEIGHT: f32 = 30.0;

/// Le déclencheur d'un menu local (`PopUpPicker`, et le champ plein de
/// `Kit.swift:356-365`) : plein `control`, sans bord ; `hover` au survol,
/// `selected` à l'appui ; 30 de haut, rayon 10, marges 10 ; son intitulé
/// en 13 à l'encre, coupé s'il ne tient pas, puis la double flèche de 12
/// en `faint`. Le menu se pose par `DropdownMenu::dropdown_menu`.
pub fn menu_button(id: impl Into<ElementId>, label: SharedString, cx: &App) -> Button {
    let p = theme::colors(cx);
    let variant = ButtonCustomVariant::new(cx)
        .color(p.control())
        .foreground(p.ink())
        .hover(p.hover())
        .active(p.selected());
    Button::new(id)
        .custom(variant)
        // À cette taille, le texte est celui de l'interface (13).
        .with_size(px(GLYPH / 0.75))
        .h(px(MENU_HEIGHT))
        .px(px(10.0))
        .rounded(px(RADIUS))
        .text_color(p.ink())
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(label),
        )
        .child(
            Icon::new(IconName::ChevronsUpDown)
                .with_size(px(12.0))
                .text_color(p.faint()),
        )
}

/// Un interrupteur (`notionSwitch`, `Kit.swift:374-375`) : petit, citron
/// allumé ; éteint, la piste `switch` du thème (`selected`).
pub fn switch(id: impl Into<ElementId>, cx: &App) -> Switch {
    Switch::new(id)
        .small()
        .color(theme::colors(cx).accent())
        .cursor_pointer()
}

/// La valeur à côté d'un curseur (`ValueText`, `Kit.swift:385-402`) : 13
/// en `muted`, à chiffres fixes, alignée à droite sur 48 au moins : une
/// valeur qui change ne fait pas danser la ligne.
pub fn value_text(p: &Palette, text: SharedString) -> Div {
    sized(div(), typo::BODY)
        .flex()
        .flex_none()
        .justify_end()
        .min_w(px(48.0))
        .text_color(p.muted())
        .font_features(tabular())
        .child(text)
}

/// Une touche, écrite comme sur le clavier (`Keycap`, `Kit.swift:243-256`) :
/// 12 medium, marges 5, 20 × 20 au moins, rayon 4, sur le fond `keycap`.
pub fn keycap(p: &Palette, text: SharedString) -> Div {
    sized(div(), typo::CAPTION)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px(px(5.0))
        .min_w(px(20.0))
        .min_h(px(20.0))
        .rounded(px(4.0))
        .bg(p.keycap())
        .text_color(p.text())
        .child(text)
}

/// Un encadré (`Callout`, `Kit.swift:180-209`) : une icône de 14 dans un
/// cadre de 18 (en `muted`), le texte en 13 à l'encre, marges 16, fond
/// `card`, rayon 16, sans bord (le filet `edge` en contraste). Un bandeau
/// d'avertissement change le fond (`.bg(p.notice())`).
pub fn callout(p: &Palette, icon: IconName, text: SharedString) -> Div {
    edged(
        div()
            .flex()
            .items_start()
            .gap(px(10.0))
            .p(px(16.0))
            .rounded(px(CARD_RADIUS))
            .bg(p.card()),
        p,
    )
    .child(
        div()
            .flex()
            .flex_none()
            .justify_center()
            .w(px(18.0))
            .text_color(p.muted())
            .child(Icon::new(icon).with_size(px(14.0))),
    )
    .child(
        sized(div(), typo::BODY)
            .flex_1()
            .min_w(px(0.0))
            .text_color(p.ink())
            .child(text),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{CONTRAST, DARK, LIGHT};

    #[test]
    fn bar_colors_are_felt() {
        let c = bar_colors(&LIGHT);
        assert_eq!(c.hover, LIGHT.bar_hover());
        assert_eq!(c.pressed, LIGHT.bar_pressed());
        assert_eq!(c.selected, LIGHT.bar_hover());
        assert_eq!(c.rest.a, 0.0);
        for p in [&LIGHT, &DARK, &CONTRAST] {
            let c = bar_colors(p);
            assert_eq!(c.foreground, p.bar_ink());
            assert_eq!(c.selected_foreground, p.text());
        }
    }

    #[test]
    fn felt_metrics() {
        assert_eq!(typo::PAGE_TITLE, (26., FontWeight::EXTRA_BOLD));
        assert_eq!(typo::SECTION_TITLE, (14., FontWeight::SEMIBOLD));
        assert_eq!(typo::ROW_TITLE, (13., FontWeight::MEDIUM));
        assert_eq!(typo::BODY, (13., FontWeight::NORMAL));
        assert_eq!(typo::DETAIL, (12., FontWeight::NORMAL));
        assert_eq!(typo::CAPTION, (12., FontWeight::MEDIUM));

        // Une carte pleine, sans bord ; en contraste, le filet `edge`.
        let mut light = card(&LIGHT);
        assert_eq!(light.style().background, Some(LIGHT.card().into()));
        assert_eq!(light.style().border_widths.top, None);
        let mut dark = card(&DARK);
        assert_eq!(dark.style().background, Some(DARK.card().into()));
        assert_eq!(dark.style().border_widths.top, None);
        let mut contrast = card(&CONTRAST);
        assert_eq!(contrast.style().border_widths.top, Some(px(1.).into()));
        assert_eq!(contrast.style().border_color, CONTRAST.edge());
    }
}
