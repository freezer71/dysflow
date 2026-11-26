//! Les boutons de barre de l'app Mac (`BarButtonStyle`,
//! `PlayerBar.swift:64-124`), partagés par l'en-tête, la recherche, la
//! barre de lecture, les réglages et l'éditeur : une cible de 32 au moins,
//! un glyphe de 16, transparents au repos, un fond léger au survol (et
//! quand le bouton est choisi), plus marqué à l'appui ; à 40 % désactivés.
//! Aucun ne prend le focus au clic : les touches restent à la lecture.

use gpui::{prelude::*, px, App, ElementId, Hsla};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_component::{Disableable, Selectable, Sizable};

use crate::theme::{self, Palette};

/// La cible de chaque bouton de barre : au moins 32 × 32.
pub const TARGET: f32 = 32.0;
/// Le glyphe des boutons de barre.
pub const GLYPH: f32 = 16.0;
/// Le rayon du fond de survol.
pub const RADIUS: f32 = 10.0;
/// Un bouton désactivé, tout entier.
pub const DISABLED_OPACITY: f32 = 0.4;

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
/// l'appui ; l'encre des contrôles, celle du texte quand le bouton est
/// choisi.
pub fn bar_colors(p: &Palette) -> BarColors {
    BarColors {
        rest: gpui::transparent_black(),
        hover: p.bar_hover(),
        pressed: p.bar_pressed(),
        selected: p.bar_hover(),
        foreground: p.chrome(),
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

/// L'état actif d'un bouton de barre.
pub trait BarButton {
    /// Désactivé : sans effet au clic, et à 40 % d'opacité, glyphe et texte
    /// compris (le gris de gpui-component ne vaut pas l'encre des
    /// contrôles).
    fn enabled(self, enabled: bool) -> Self;
}

impl BarButton for Button {
    fn enabled(self, enabled: bool) -> Self {
        self.disabled(!enabled)
            .when(!enabled, |b| b.opacity(DISABLED_OPACITY).cursor_default())
    }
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
            assert_eq!(c.foreground, p.chrome());
            assert_eq!(c.selected_foreground, p.text());
        }
    }
}
