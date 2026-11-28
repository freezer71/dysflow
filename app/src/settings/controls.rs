//! Les contrôles des réglages, dessinés comme ceux de l'app Mac : les
//! contrôles natifs d'AppKit (menu local, curseur, compteur, interrupteur,
//! en taille `small`), mesurés sur les captures du Mac et redessinés ici,
//! puis les pièces Felt des réglages (`Kit.swift`, `ModelsSection.swift`) :
//! bouton d'icône, étiquette, pastille d'éditeur, champ de raccourci.
//!
//! Comme sur le Mac, un curseur et un interrupteur allumé prennent le
//! citron quand la fenêtre est active, et passent au gris quand elle ne
//! l'est plus. Chaque contrôle se prend au clavier (Tab), son focus se voit,
//! et il se nomme aux lecteurs d'écran.

use gpui::{
    div, prelude::*, px, svg, App, BoxShadow, ElementId, FocusHandle, Font, FontWeight, Hsla,
    KeyDownEvent, Role, SharedString, Stateful, TextRun, Toggled, Window,
};
use gpui_base::slider::SliderState;
use gpui_base::{Slider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_component::{ActiveTheme, Sizable};

use crate::kit;
use crate::theme::{Palette, Rgb, DARK};

/// Le « medium » de San Francisco (510). GPUI choisit la graisse comme CSS :
/// demander 500, absent de la famille du système, retombe sur le regular
/// (400) ; au-dessus de 500, il prend la plus proche au-dessus, le medium.
pub const MEDIUM: FontWeight = FontWeight(501.0);

/// Les couleurs des contrôles natifs du Mac, clair ou sombre, relevées sur
/// les captures (`target/captures-felt/final/mac`).
#[derive(Debug, Clone, Copy)]
pub struct Native {
    /// Le fond d'un menu local, d'un compteur : translucide, comme le
    /// biseau d'AppKit, il fonce la page autant que la carte (#EBEBEB sur
    /// une carte blanche, #E0E0E0 sur la page #F2F2F2 ; #2E2E2E sur la
    /// carte sombre, #202020 sur sa page).
    pub field: Hsla,
    pub field_hover: Hsla,
    /// La double flèche d'un menu local.
    pub chevron: Hsla,
    /// Les flèches du compteur, et son filet.
    pub stepper_arrow: Hsla,
    pub stepper_line: Hsla,
    /// La piste d'un curseur, sa part remplie (fenêtre inactive), ses crans.
    pub track: Hsla,
    pub fill_inactive: Hsla,
    pub tick: Hsla,
    /// Le bouton d'un curseur et d'un interrupteur.
    pub knob: Hsla,
    pub knob_shadow: Hsla,
    /// La piste d'un interrupteur éteint, allumé dans une fenêtre inactive.
    pub switch_off: Hsla,
    pub switch_on_inactive: Hsla,
    /// La ligne choisie d'une liste (`List`, style `.inset`) dont la fenêtre
    /// n'a pas le clavier : #E0E0E0 / #373737 (le Mac dit #DCDCDC / #464646,
    /// où le texte secondaire ne garde pas 4,5:1).
    pub list_selected: Hsla,
    /// Le filet entre deux lignes d'une liste : #E5E5E5 sur la carte
    /// blanche, #383838 sur la sombre.
    pub list_rule: Hsla,
    /// La ligne choisie d'une liste qui a le clavier, dans la fenêtre
    /// active : l'accent du système (#0064E1 / #0059D1), texte en blanc.
    pub list_emphasis: Hsla,
}

/// Le texte sur `list_emphasis` : blanc, secondaire compris (le Mac y
/// garde un gris teinté, sous 4,5:1).
pub const ON_LIST_EMPHASIS: Rgb = Rgb(0xffffff);
const LIST_EMPHASIS_LIGHT: Rgb = Rgb(0x0064e1);
const LIST_EMPHASIS_DARK: Rgb = Rgb(0x0059d1);

fn hex(v: u32) -> Hsla {
    Rgb(v).hsla()
}

const LIGHT_NATIVE: fn() -> Native = || Native {
    field: gpui::hsla(0.0, 0.0, 0.0, 20.0 / 255.0),
    field_hover: gpui::hsla(0.0, 0.0, 0.0, 30.0 / 255.0),
    chevron: hex(0x242424),
    stepper_arrow: hex(0x767676),
    stepper_line: hex(0xcbcbcb),
    track: hex(0xe6e6e6),
    fill_inactive: hex(0xc5c5c5),
    tick: hex(0xc5c5c5),
    knob: hex(0xffffff),
    knob_shadow: gpui::hsla(0.0, 0.0, 0.0, 0.28),
    switch_off: hex(0xe3e3e3),
    switch_on_inactive: hex(0xdbdbdb),
    list_selected: hex(0xe0e0e0),
    list_rule: gpui::hsla(0.0, 0.0, 0.0, 26.0 / 255.0),
    list_emphasis: LIST_EMPHASIS_LIGHT.hsla(),
};

/// La ligne choisie d'une liste, en sombre : le #464646 du Mac laisserait
/// le texte secondaire (`muted`) sous 4,5:1.
const LIST_SELECTED_DARK: Rgb = Rgb(0x373737);

const DARK_NATIVE: fn() -> Native = || Native {
    field: gpui::hsla(0.0, 0.0, 1.0, 18.0 / 227.0),
    field_hover: gpui::hsla(0.0, 0.0, 1.0, 28.0 / 227.0),
    chevron: hex(0xdfdfdf),
    stepper_arrow: hex(0xa1a1a1),
    stepper_line: hex(0x4e4e4e),
    track: hex(0x303030),
    fill_inactive: hex(0x4f4f4f),
    tick: hex(0x545454),
    knob: hex(0xf6f6f6),
    knob_shadow: gpui::hsla(0.0, 0.0, 0.0, 0.5),
    switch_off: hex(0x3a3a3a),
    switch_on_inactive: hex(0x3a3a3a),
    list_selected: LIST_SELECTED_DARK.hsla(),
    list_rule: gpui::hsla(0.0, 0.0, 1.0, 28.0 / 227.0),
    list_emphasis: LIST_EMPHASIS_DARK.hsla(),
};

/// Les couleurs natives de la palette des réglages (`settings::palette`).
pub fn native(p: &Palette) -> Native {
    if std::ptr::eq(p, &DARK) || p.name == DARK.name {
        DARK_NATIVE()
    } else {
        LIGHT_NATIVE()
    }
}

/// La largeur d'un texte de l'interface, en points.
pub fn text_width(text: &str, size: f32, weight: FontWeight, window: &Window, cx: &App) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let font = Font {
        weight,
        ..gpui::font(cx.theme().font_family.clone())
    };
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.to_string().into(), px(size), &[run], None);
    f32::from(line.width)
}

/// Le focus d'un contrôle, gardé d'un rendu à l'autre sous son identifiant,
/// arrêt de Tab.
pub fn focus_for(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state(id, cx, |_, cx| cx.focus_handle().tab_stop(true))
        .read(cx)
        .clone()
}

/// L'anneau de focus d'un contrôle : un trait de 2 autour, à 2 du bord,
/// à l'encre à moitié (`Palette.focus`).
pub fn focus_ring(p: &Palette, radius: f32) -> impl IntoElement {
    div()
        .absolute()
        .top(px(-3.0))
        .left(px(-3.0))
        .right(px(-3.0))
        .bottom(px(-3.0))
        .rounded(px(radius + 3.0))
        .border_2()
        .border_color(p.focus())
}

// Le menu local (`NSPopUpButton`, taille normale).

/// La hauteur d'un menu local du Mac.
pub const POPUP_HEIGHT: f32 = 24.0;
/// Ce qui s'ajoute au plus long des intitulés pour la largeur d'un menu « à
/// sa taille » (`fixedSize`) : la marge, la double flèche et la sienne.
pub const POPUP_CHROME: f32 = 47.5;

/// La largeur d'un menu local à sa taille : son plus long intitulé, puis
/// ses marges et sa double flèche.
pub fn popup_width<'a>(
    labels: impl IntoIterator<Item = &'a str>,
    window: &Window,
    cx: &App,
) -> f32 {
    let widest = labels
        .into_iter()
        .map(|l| text_width(l, 13.0, FontWeight::NORMAL, window, cx))
        .fold(0.0, f32::max);
    (widest + POPUP_CHROME).ceil()
}

/// Le déclencheur d'un menu local du Mac : 24 de haut, rayon 7, plein
/// (`#EBEBEB` / `#2E2E2E`), l'intitulé en 13 à 12 du bord, coupé s'il ne
/// tient pas, la double flèche de 7 × 10 à 10 du bord droit. Le menu se pose
/// par `DropdownMenu::dropdown_menu`.
pub fn popup(
    id: impl Into<ElementId>,
    label: SharedString,
    width: f32,
    p: &Palette,
    cx: &App,
) -> Button {
    let n = native(p);
    let variant = ButtonCustomVariant::new(cx)
        .color(n.field)
        .foreground(p.ink())
        .hover(n.field_hover)
        .active(n.field_hover);
    Button::new(id)
        .custom(variant)
        .with_size(px(kit::GLYPH / 0.75))
        .w(px(width))
        .min_w(px(width))
        .h(px(POPUP_HEIGHT))
        .px_0()
        .rounded(px(7.0))
        // Le fond au repos, tel quel : le bouton peindrait sinon sa couleur
        // à 20 %, à peine visible (le survol, lui, garde `field_hover`).
        .bg(n.field)
        .cursor_pointer()
        .child(
            div()
                .flex()
                .items_center()
                .w_full()
                .h_full()
                .pl(px(12.0))
                .pr(px(10.0))
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(13.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(p.ink())
                        .child(label),
                )
                .child(
                    svg()
                        .path(kit::icon_path("chevron-up-down"))
                        .flex_none()
                        .w(px(7.0))
                        .h(px(10.0))
                        .text_color(n.chevron),
                ),
        )
}

/// Un menu local désactivé, comme AppKit le dessine : le fond gardé,
/// l'intitulé et la double flèche grisés (à 45 %).
pub fn popup_disabled(label: SharedString, width: f32, p: &Palette) -> gpui::Div {
    let n = native(p);
    div()
        .flex()
        .flex_none()
        .items_center()
        .w(px(width))
        .h(px(POPUP_HEIGHT))
        .pl(px(12.0))
        .pr(px(10.0))
        .gap(px(6.0))
        .rounded(px(7.0))
        .bg(n.field)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(13.0))
                .line_height(px(16.0))
                .text_color(p.ink().opacity(kit::BUTTON_DISABLED_OPACITY))
                .child(label),
        )
        .child(
            svg()
                .path(kit::icon_path("chevron-up-down"))
                .flex_none()
                .w(px(7.0))
                .h(px(10.0))
                .text_color(n.chevron.opacity(kit::BUTTON_DISABLED_OPACITY)),
        )
}

// Le curseur (`NSSlider`, taille `small`, avec ses crans).

/// La hauteur du curseur : le bouton en haut, la piste, puis les crans.
pub const SLIDER_HEIGHT: f32 = 22.0;
/// La course du bouton commence et finit à 5 des bouts de la piste.
const SLIDER_INSET: f32 = 5.0;
const KNOB: (f32, f32) = (10.0, 17.5);
const TRACK_TOP: f32 = 7.0;
const TRACK_HEIGHT: f32 = 4.0;
const TICK: f32 = 1.5;
const TICK_CENTER: f32 = 14.75;

/// Un curseur du Mac, de `width` : la piste de 4, sa part remplie (citron
/// dans une fenêtre active, grise sinon), un cran par pas, le bouton blanc
/// ombré. Le clavier (← →), le glisser et les lecteurs d'écran viennent de
/// `gpui_base::Slider`.
#[allow(clippy::too_many_arguments)]
pub fn slider(
    id: &'static str,
    state: &gpui::Entity<SliderState>,
    width: f32,
    label: &'static str,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let n = native(p);
    let focus = focus_for(id, window, cx);
    let focused = focus.is_focused(window);
    let s = state.read(cx);
    let (min, max, step) = (s.min_value(), s.max_value(), s.step_value());
    let value = s.value().end();
    let fraction = if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let travel = width - 2.0 * SLIDER_INSET;
    let center = SLIDER_INSET + fraction * travel;
    let fill = if window.is_window_active() {
        p.accent()
    } else {
        n.fill_inactive
    };
    let ticks = if step > 0.0 {
        ((max - min) / step).round() as usize + 1
    } else {
        0
    };
    let tick_marks = (0..ticks.min(200)).map(move |i| {
        let x = SLIDER_INSET + travel * i as f32 / (ticks.max(2) - 1) as f32;
        div()
            .absolute()
            .left(px(x - TICK / 2.0))
            .top(px(TICK_CENTER - TICK / 2.0))
            .size(px(TICK))
            .rounded_full()
            .bg(n.tick)
    });
    div()
        .debug_selector(move || id.to_string())
        .flex_none()
        .w(px(width))
        .h(px(SLIDER_HEIGHT))
        .child(
            Slider::new(state)
                .horizontal()
                .track_focus(&focus)
                .accessibility_label(label)
                .size_full()
                .child(
                    SliderTrack::new(state)
                        .relative()
                        .size_full()
                        .cursor_pointer()
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(TRACK_TOP))
                                .h(px(TRACK_HEIGHT))
                                .rounded(px(2.0))
                                .bg(n.track),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .w(px(center))
                                .top(px(TRACK_TOP))
                                .h(px(TRACK_HEIGHT))
                                .rounded(px(2.0))
                                .bg(fill),
                        )
                        .children(tick_marks)
                        // La course : la valeur se lit de 5 à `width` − 5.
                        .child(
                            SliderIndicator::new(state)
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(px(SLIDER_INSET))
                                .right(px(SLIDER_INSET)),
                        )
                        .child(
                            SliderThumb::new(state)
                                .absolute()
                                .top(px(TRACK_TOP + TRACK_HEIGHT / 2.0 - KNOB.1 / 2.0))
                                .left(px(center - KNOB.0 / 2.0))
                                .w(px(KNOB.0))
                                .h(px(KNOB.1))
                                .rounded(px(KNOB.0 / 2.0))
                                .bg(n.knob)
                                .shadow(vec![
                                    BoxShadow {
                                        color: n.knob_shadow,
                                        offset: gpui::point(px(0.0), px(0.5)),
                                        blur_radius: px(1.5),
                                        spread_radius: px(0.0),
                                        inset: false,
                                    },
                                    BoxShadow {
                                        color: n.knob_shadow.opacity(0.35),
                                        offset: gpui::point(px(0.0), px(0.0)),
                                        blur_radius: px(0.0),
                                        spread_radius: px(0.5),
                                        inset: false,
                                    },
                                ])
                                .cursor_pointer(),
                        )
                        .when(focused, |this| this.child(focus_ring(p, 4.0))),
                ),
        )
}

// L'interrupteur (`NSSwitch`, taille `small`).

pub const SWITCH: (f32, f32) = (44.0, 20.0);
const SWITCH_KNOB: (f32, f32) = (26.0, 16.0);

/// Un interrupteur du Mac : la piste de 44 × 20 en capsule, le bouton blanc
/// de 26 × 16 à 2 du bord, à droite allumé. Allumé, la piste est citron
/// dans une fenêtre active, grise sinon. Espace ou Entrée le basculent ;
/// `on_toggle` reçoit le nouvel état. Désactivé : à 45 %, sans effet, et le
/// lecteur d'écran entend `disabled_why` (rien si `None`).
#[allow(clippy::too_many_arguments)]
pub fn switch(
    id: &'static str,
    on: bool,
    enabled: bool,
    disabled_why: Option<&'static str>,
    label: &'static str,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let n = native(p);
    let focus = focus_for(id, window, cx);
    let focused = focus.is_focused(window);
    let track = if on {
        if window.is_window_active() {
            p.accent()
        } else {
            n.switch_on_inactive
        }
    } else {
        n.switch_off
    };
    let toggle = std::rc::Rc::new(on_toggle);
    let on_key = toggle.clone();
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .relative()
        .flex_none()
        .w(px(SWITCH.0))
        .h(px(SWITCH.1))
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .when(enabled, |this| {
            this.track_focus(&focus)
                .cursor_pointer()
                .on_click(move |_, window, cx| toggle(!on, window, cx))
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                        cx.stop_propagation();
                        on_key(!on, window, cx);
                    }
                })
        })
        .when(!enabled, |this| {
            this.opacity(kit::BUTTON_DISABLED_OPACITY)
                .when_some(disabled_why, |this, why| this.aria_description(why))
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(SWITCH.1 / 2.0))
                .bg(track),
        )
        .child(
            div()
                .absolute()
                .top(px((SWITCH.1 - SWITCH_KNOB.1) / 2.0))
                .left(px(if on {
                    SWITCH.0 - SWITCH_KNOB.0 - 2.0
                } else {
                    2.0
                }))
                .w(px(SWITCH_KNOB.0))
                .h(px(SWITCH_KNOB.1))
                .rounded(px(SWITCH_KNOB.1 / 2.0))
                .bg(n.knob)
                .shadow(vec![BoxShadow {
                    color: n.knob_shadow.opacity(0.6),
                    offset: gpui::point(px(0.0), px(0.5)),
                    blur_radius: px(1.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]),
        )
        .when(focused, |this| this.child(focus_ring(p, SWITCH.1 / 2.0)))
}

// Le compteur (`NSStepper`).

pub const STEPPER: (f32, f32) = (20.0, 24.0);

/// Un compteur du Mac : 20 × 24, plein, rayon 5, une flèche en haut, une en
/// bas, un filet entre elles. ↑ ↓ au clavier ; `on_step` reçoit +1 ou −1.
#[allow(clippy::too_many_arguments)]
pub fn stepper(
    id: &'static str,
    value: u32,
    max: u32,
    label: &'static str,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
    on_step: impl Fn(i32, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let n = native(p);
    let focus = focus_for(id, window, cx);
    let focused = focus.is_focused(window);
    let step = std::rc::Rc::new(on_step);
    let (up, down, keys) = (step.clone(), step.clone(), step);
    let arrow = move |name: &'static str| {
        svg()
            .path(kit::icon_path(name))
            .w(px(8.0))
            .h(px(4.0))
            .text_color(n.stepper_arrow)
    };
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .w(px(STEPPER.0))
        .h(px(STEPPER.1))
        .rounded(px(5.0))
        .bg(n.field)
        .track_focus(&focus)
        .role(Role::SpinButton)
        .aria_label(label)
        .aria_numeric_value(value as f64)
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(max as f64)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let by = match event.keystroke.key.as_str() {
                "up" => 1,
                "down" => -1,
                _ => return,
            };
            cx.stop_propagation();
            keys(by, window, cx);
        })
        .child(
            div()
                .id((id, 0usize))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(move |_, window, cx| up(1, window, cx))
                .child(arrow("stepper-up")),
        )
        .child(div().mx(px(4.0)).h(px(1.0)).bg(n.stepper_line))
        .child(
            div()
                .id((id, 1usize))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(move |_, window, cx| down(-1, window, cx))
                .child(arrow("stepper-down")),
        )
        .when(focused, |this| this.child(focus_ring(p, 5.0)))
}

// Les pièces Felt.

/// Un bouton d'icône de la table (`IconButton`) : 26 × 26, rayon 4 ; au
/// repos l'icône en `muted`, au survol en `ink` sur `selected`. Sa bulle
/// d'aide est son nom.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<gpui_component::Icon>,
    name: SharedString,
    p: &Palette,
    cx: &App,
) -> Button {
    let variant = ButtonCustomVariant::new(cx)
        .color(gpui::transparent_black())
        .foreground(p.muted())
        .hover(p.selected())
        .active(p.selected());
    Button::new(id)
        .custom(variant)
        .size(px(26.0))
        .min_w(px(26.0))
        .px_0()
        .rounded(px(4.0))
        .icon(icon.into().with_size(px(13.0)))
        .accessibility_label(name.clone())
        .tooltip(name)
        .cursor_pointer()
}

/// Une étiquette (`Tag`) : 12 medium, 20 de haut, marges 8, en capsule.
pub fn tag(text: SharedString, fill: Hsla, ink: Hsla) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(20.0))
        .px(px(8.0))
        .rounded(px(10.0))
        .bg(fill)
        .text_size(px(12.0))
        .line_height(px(15.0))
        .font_weight(MEDIUM)
        .text_color(ink)
        .child(text)
}

/// L'étiquette verte (« Autorisé », « Recommandée ») : `#C6F36B`, texte
/// `#141414`, en clair comme en sombre.
pub fn green_tag(text: SharedString) -> gpui::Div {
    tag(text, hex(0xc6f36b), hex(0x141414))
}

/// Le champ d'un raccourci (`ShortcutRecorder`) : 13 medium, 150 au moins,
/// marges 14, 32 de haut, plein `control`, rayon 10 ; puis la croix pleine
/// qui l'efface (14, `muted`, dans 22 × 22). Ici sans fonction : l'app GPUI
/// n'a pas de raccourcis globaux, le champ montre ceux du Mac, désactivé.
pub fn shortcut_field(
    id: &'static str,
    shortcut: SharedString,
    label: &'static str,
    tooltip: SharedString,
    p: &Palette,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .flex()
                .items_center()
                .justify_center()
                .min_w(px(150.0))
                .h(px(32.0))
                .px(px(14.0))
                .rounded(px(10.0))
                .bg(p.control())
                .text_size(px(13.0))
                .line_height(px(16.0))
                .font_weight(MEDIUM)
                .text_color(p.ink())
                .whitespace_nowrap()
                .role(Role::Button)
                .aria_label(label)
                .aria_value(shortcut.clone())
                .aria_description(tooltip.clone())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .child(shortcut),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(22.0))
                .child(
                    svg()
                        .path(kit::icon_path("xmark-circle-fill"))
                        .size(px(14.0))
                        .text_color(p.muted()),
                ),
        )
}

/// Le champ enregistreur d'un raccourci, actif (la ligne « Dicter » avec la
/// prise directe) : l'allure de `shortcut_field`, sans la croix (un
/// raccourci de la dictée est toujours posé). Au survol `hover` ; ouvert,
/// sur `selected`, l'encre gardée ; l'anneau de focus au clavier. Rôle
/// bouton, un arrêt de Tab (`focus`) ; l'appelant donne le clic et les
/// touches.
#[allow(clippy::too_many_arguments)]
pub fn shortcut_recorder(
    id: &'static str,
    text: SharedString,
    recording: bool,
    label: &'static str,
    detail: &'static str,
    focus: &FocusHandle,
    p: &Palette,
    window: &Window,
) -> Stateful<gpui::Div> {
    let focused = focus.is_focused(window);
    let hover = p.hover();
    shortcut_box(id, text.clone(), p)
        .relative()
        .bg(if recording { p.selected() } else { p.control() })
        .when(!recording, |this| this.hover(move |style| style.bg(hover)))
        .cursor_pointer()
        .track_focus(focus)
        .role(Role::Button)
        .aria_label(label)
        .aria_value(text)
        .aria_description(detail)
        .when(focused, |this| this.child(focus_ring(p, 10.0)))
}

/// Un raccourci montré sans être réglable ici (celui que garde le bureau) :
/// l'allure de `shortcut_field`, sans la croix ni le focus.
pub fn shortcut_value(
    id: &'static str,
    text: SharedString,
    label: &'static str,
    p: &Palette,
) -> Stateful<gpui::Div> {
    shortcut_box(id, text.clone(), p)
        .bg(p.control())
        .aria_label(label)
        .aria_value(text)
}

/// La boîte d'un champ de raccourci : 13 medium, 150 au moins, marges 14,
/// 32 de haut, rayon 10, le texte centré.
fn shortcut_box(id: &'static str, text: SharedString, p: &Palette) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(px(150.0))
        .h(px(32.0))
        .px(px(14.0))
        .rounded(px(10.0))
        .text_size(px(13.0))
        .line_height(px(16.0))
        .font_weight(MEDIUM)
        .text_color(p.ink())
        .whitespace_nowrap()
        .child(text)
}

/// Un contrôle sans fonction dans l'app GPUI, enveloppé pour garder sa
/// bulle d'aide (un bouton désactivé n'en montre pas) : elle dit pourquoi.
pub fn unavailable(
    id: impl Into<ElementId>,
    control: impl IntoElement,
    why: &'static str,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(why).build(window, cx))
        .child(control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast, LIGHT};

    #[test]
    fn list_selection_keeps_the_text_readable() {
        // En sombre, le texte secondaire d'une ligne choisie garde 4,5:1.
        assert!(contrast(DARK.muted, LIST_SELECTED_DARK) >= 4.5);
        assert!(contrast(DARK.ink, LIST_SELECTED_DARK) >= 4.5);
        for blue in [LIST_EMPHASIS_LIGHT, LIST_EMPHASIS_DARK] {
            assert!(contrast(ON_LIST_EMPHASIS, blue) >= 4.5);
        }
        // En clair, la sélection reste celle de la palette, jamais plus foncée.
        assert_eq!(LIGHT_NATIVE().list_selected, LIGHT.selected.hsla());
    }
}
