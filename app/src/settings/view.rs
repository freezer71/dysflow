//! Le dessin de la fenêtre des réglages (`ReglagesView.swift`,
//! `SettingsSections.swift`) : la barre latérale de 190 (une ligne par
//! section, la choisie sur `selected`, son icône sur le citron), un filet,
//! puis le volet de la section, qui défile seul : son titre de 26, ses
//! cartes et leurs lignes (`SettingRow` : le texte à gauche, le contrôle à
//! droite). En bas du volet, l'erreur d'enregistrement et l'état de la voix.
//! Par-dessus, la feuille ouverte et les alertes.

use dysflow::config::{Theme, READING_FONTS};
use dysflow::reader::view::VoiceState;
use dysflow::tr;
use gpui::{
    div, prelude::*, px, Anchor, AnyElement, Context, FontWeight, IntoElement, KeyDownEvent,
    MouseButton, Role, SharedString, Window,
};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::{Disableable, Icon, Sizable};
use gpui_kit_assets::IconName;

use super::{controls, models, sheets, Section, SettingsEvent, SettingsPage, System};
use crate::autostart::LoginSupport;
use crate::fonts;
use crate::hotkey::service::ShortcutState;
use crate::hotkey::Action;
use crate::kit;
use crate::theme::Palette;

/// La barre latérale (`ReglagesView.sidebarWidth`).
pub const SIDEBAR_WIDTH: f32 = 190.0;
/// Les marges du volet d'une section (`SettingsPage`).
const PANE_SIDE: f32 = 36.0;
const PANE_TOP: f32 = 40.0;
const PANE_BOTTOM: f32 = 32.0;
/// La place d'un titre de groupe masqué.
const GROUP_GAP: f32 = 20.0;
/// La largeur des menus de la voix et de la sortie audio.
const VOICE_MENU: f32 = 260.0;
const OUTPUT_MENU: f32 = 240.0;

/// Les menus locaux de la page, chacun un arrêt de Tab : Entrée ou Espace
/// l'ouvre, ↑ ↓ y passent d'un choix à l'autre, Entrée choisit, Échap
/// referme le menu (pas la fenêtre).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsMenu {
    Voice,
    Output,
    Font,
    Theme,
    UiLanguage,
    Microphone,
}

impl SettingsMenu {
    pub(super) const ALL: [SettingsMenu; 6] = [
        SettingsMenu::Voice,
        SettingsMenu::Output,
        SettingsMenu::Font,
        SettingsMenu::Theme,
        SettingsMenu::UiLanguage,
        SettingsMenu::Microphone,
    ];

    fn index(self) -> usize {
        self as usize
    }

    /// L'identifiant du déclencheur, et le début de celui de ses choix.
    pub fn id(self) -> &'static str {
        match self {
            SettingsMenu::Voice => "settings-voice",
            SettingsMenu::Output => "settings-output",
            SettingsMenu::Font => "settings-font",
            SettingsMenu::Theme => "settings-theme",
            SettingsMenu::UiLanguage => "settings-ui-language",
            SettingsMenu::Microphone => "settings-microphone",
        }
    }

    /// Son nom, pour les lecteurs d'écran.
    fn name(self) -> &'static str {
        match self {
            SettingsMenu::Voice => tr!("Voice", "Voix"),
            SettingsMenu::Output => tr!("Audio output", "Sortie audio"),
            SettingsMenu::Font => tr!("Reading font", "Police de lecture"),
            SettingsMenu::Theme => tr!("Theme", "Thème"),
            SettingsMenu::UiLanguage => tr!("Interface language", "Langue de l'interface"),
            SettingsMenu::Microphone => tr!("Microphone", "Micro"),
        }
    }
}

/// Un choix d'un menu local : sa valeur, son intitulé, ce qui le nomme
/// pour les essais (`{menu}-{key}`) et, pour une police, sa famille.
struct Choice<T> {
    value: T,
    label: SharedString,
    key: String,
    family: Option<&'static str>,
}

impl<T> Choice<T> {
    fn new(value: T, label: impl Into<SharedString>, key: impl Into<String>) -> Self {
        Choice {
            value,
            label: label.into(),
            key: key.into(),
            family: None,
        }
    }
}

/// Une ligne de carte (`SettingRow`) : le texte à gauche (titre 13 medium,
/// description 12 `muted`), le contrôle à droite, 20 entre eux et un ressort
/// de 12 au moins ; marges 20 × 14, 56 de haut au moins ; un filet de 1 en
/// retrait de 20 au-dessus, sauf la première ligne d'une carte.
pub(super) fn setting_row(
    p: &Palette,
    first: bool,
    title: &'static str,
    detail: Option<&'static str>,
    control: impl IntoElement,
) -> gpui::Div {
    setting_row_with(p, first, title, detail, None, control)
}

/// `setting_row`, son détail repérable par `detail_id` (les essais).
fn setting_row_with(
    p: &Palette,
    first: bool,
    title: &'static str,
    detail: Option<&'static str>,
    detail_id: Option<&'static str>,
    control: impl IntoElement,
) -> gpui::Div {
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(20.0))
        .min_h(px(kit::ROW_HEIGHT))
        .px(px(kit::INSET))
        .py(px(14.0))
        .when(!first, |this| {
            this.child(
                rule(p)
                    .absolute()
                    .top_0()
                    .left(px(kit::INSET))
                    .right(px(kit::INSET)),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(160.0))
                // Le ressort de 12 et le second espacement de 20 : 52 en tout
                // du texte au contrôle, moins un point (SwiftUI arrondit ses
                // largeurs de texte, GPUI non : « …télécharger et choisir »
                // y tient tout juste).
                .mr(px(31.0))
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(16.0))
                        .font_weight(controls::MEDIUM)
                        .text_color(p.ink())
                        .child(title),
                )
                .children(detail.map(|d| {
                    div()
                        .when_some(detail_id, |this, id| {
                            this.debug_selector(move || id.to_string())
                        })
                        .text_size(px(12.0))
                        .line_height(px(15.0))
                        .text_color(p.muted())
                        .child(d)
                })),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(20.0))
                .child(control),
        )
}

/// Un filet de l'interface.
fn rule(p: &Palette) -> gpui::Div {
    div().h(px(1.0)).bg(p.divider())
}

/// Une carte de section (`SettingsGroup`) : le vide de 20 du titre masqué
/// au-dessus, pleine, rayon 16, sans bord.
/// Son contenu monte de 1 (le filet du haut de la première ligne passe
/// sous le bord), sans que la carte change de hauteur.
fn group(p: &Palette) -> gpui::Div {
    kit::card(p)
        .overflow_hidden()
        .pb(px(1.0))
        .child(div().flex_none().h_0().mt(px(-1.0)))
}

/// Une valeur à côté d'un contrôle (`ValueText`) : 13 `muted`, chiffres
/// fixes, alignée à droite sur `min`.
pub(super) fn value_text(p: &Palette, text: SharedString, min: f32) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .justify_end()
        .min_w(px(min))
        .text_size(px(13.0))
        .line_height(px(16.0))
        .font_features(kit::tabular())
        .text_color(p.muted())
        .child(text)
}

impl SettingsPage {
    /// « Détectée automatiquement » : la langue de la dictée n'a pas de menu.
    pub fn dictation_language_value() -> &'static str {
        texts::dictation_language_value()
    }

    /// Les noms que le lecteur d'écran dit des éléments de la ligne de
    /// `action`, propres à chaque ligne.
    pub fn shortcut_names(action: Action) -> texts::ShortcutNames {
        texts::names(action)
    }

    /// L'aide de la ligne « Dicter » sous Hyprland.
    pub fn dictation_hyprland_detail() -> &'static str {
        texts::dictation_hyprland_detail()
    }

    /// Le focus d'un menu local (ses essais au clavier le lisent).
    pub fn menu_focus(&self, menu: SettingsMenu) -> &gpui::FocusHandle {
        &self.menu_focus[menu.index()]
    }

    /// Un menu local du Mac, ses choix dans un menu de gpui-component.
    /// `width` : fixe, sinon à la taille du plus long des choix.
    #[allow(clippy::too_many_arguments)]
    fn local_menu<T: Clone + PartialEq + 'static>(
        &self,
        menu: SettingsMenu,
        choices: Vec<Choice<T>>,
        current: Option<T>,
        fallback: SharedString,
        width: Option<f32>,
        choose: fn(&mut SettingsPage, T, &mut Context<SettingsPage>),
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = menu.id();
        let label = choices
            .iter()
            .find(|c| Some(&c.value) == current.as_ref())
            .map_or(fallback, |c| c.label.clone());
        let width = width.unwrap_or_else(|| {
            controls::popup_width(choices.iter().map(|c| c.label.as_ref()), window, cx)
        });
        let enabled = !choices.is_empty();
        let entity = cx.entity();
        div()
            .debug_selector(move || id.to_string())
            .flex()
            .flex_none()
            .child(
                controls::popup(id, label, width, p, cx)
                    .track_focus(&self.menu_focus[menu.index()])
                    .accessibility_label(menu.name())
                    .disabled(!enabled)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |popup, _, _| {
                        let popup = popup.max_h(px(320.0)).scrollable(true).min_w(px(width));
                        choices.iter().fold(popup, |popup, choice| {
                            let entity = entity.clone();
                            let value = choice.value.clone();
                            let label = choice.label.clone();
                            let family = choice.family;
                            let key = format!("{id}-{}", choice.key);
                            popup.item(
                                // Un élément à soi, pour que l'essai le trouve ;
                                // une police s'y montre dans son dessin.
                                PopupMenuItem::element(move |_, _| {
                                    let key = key.clone();
                                    div()
                                        .debug_selector(move || key.clone())
                                        .when_some(family, |this, family| this.font_family(family))
                                        .child(label.clone())
                                })
                                .checked(Some(&choice.value) == current.as_ref())
                                .on_click(move |_, _, cx| {
                                    let value = value.clone();
                                    entity.update(cx, |page, cx| choose(page, value, cx));
                                }),
                            )
                        })
                    }),
            )
    }

    /// Un menu local montré mais sans fonction : son intitulé, à 45 %, et
    /// la bulle qui dit pourquoi.
    fn unavailable_menu(
        id: &'static str,
        label: &'static str,
        widest: &[&str],
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = controls::popup_width(widest.iter().copied(), window, cx);
        controls::unavailable(
            (id, 0usize),
            controls::popup_disabled(label.into(), width, p)
                .id(id)
                .role(Role::ComboBox)
                .aria_label(label)
                .aria_description(super::not_yet_available()),
            super::not_yet_available(),
        )
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let command = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
        if key == "escape" || (command && key == "w") {
            cx.stop_propagation();
            if key == "escape" && self.confirming.is_some() {
                self.confirm_removal(false, cx);
            } else if key == "escape" && self.replacing {
                self.replacing = false;
                cx.notify();
            } else if key == "escape" && self.sheet.is_some() {
                self.close_sheet(cx);
                self.focus(window, cx);
            } else {
                self.closed(cx);
                cx.emit(SettingsEvent::Close);
                window.remove_window();
            }
        }
    }

    fn sidebar_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.move_section(-1, cx),
            "down" => self.move_section(1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// La barre latérale (`SettingsSidebar`).
    fn sidebar(
        &self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focused = self.sidebar_focus.is_focused(window);
        let banner = self.snapshot().config_unreadable;
        let rows = Section::available()
            .into_iter()
            .enumerate()
            .map(|(i, section)| {
                let chosen = section == self.section;
                let icon: Icon = match section {
                    Section::Voix => Icon::new(IconName::Volume2),
                    Section::Affichage => Icon::new(IconName::ALargeSmall),
                    Section::Dictee => Icon::new(IconName::Mic),
                    Section::Raccourcis => Icon::new(IconName::Command),
                    Section::Autorisations => Icon::new(IconName::Hand),
                    Section::Demarrage => Icon::new(IconName::Power),
                };
                let hover = p.hover();
                div()
                    .id(("settings-section", i))
                    .debug_selector(move || format!("settings-section-{}", section.id()))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .min_h(px(36.0))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .role(Role::ListItem)
                    .aria_label(section.title())
                    .aria_selected(chosen)
                    .when(chosen, |this| this.bg(p.selected()))
                    .when(!chosen, |this| this.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |page, _, window, cx| {
                        page.select(section, cx);
                        page.focus(window, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(26.0))
                            .rounded(px(7.0))
                            .when(chosen, |this| this.bg(p.accent()))
                            .text_color(if chosen {
                                crate::theme::Rgb(0x141414).hsla()
                            } else {
                                p.muted()
                            })
                            .child(icon.with_size(px(14.0))),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .line_height(px(17.0))
                            .font_weight(if chosen {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(p.ink())
                            .child(section.title()),
                    )
                    .when(chosen && focused, |this| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(8.0))
                                .border(px(1.5))
                                .border_color(p.ink().opacity(0.4)),
                        )
                    })
            });
        div()
            .id("settings-sidebar")
            .debug_selector(|| "settings-sidebar".to_string())
            .track_focus(&self.sidebar_focus)
            .on_key_down(cx.listener(Self::sidebar_key))
            .role(Role::List)
            .aria_label(tr!("Settings sections", "Sections des réglages"))
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .bg(p.card())
            .pt(px(if banner { 12.0 } else { super::TITLEBAR_INSET }))
            .px(px(10.0))
            .pb(px(10.0))
            .gap(px(2.0))
            .children(rows)
    }

    /// Le titre d'une section (`pageTitle`) : 26 heavy à l'encre.
    fn page_title(p: &Palette, title: &'static str) -> impl IntoElement {
        div()
            .id("settings-title")
            .text_size(px(26.0))
            .line_height(px(30.0))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(p.ink())
            .role(Role::Heading)
            .aria_level(1)
            .child(title)
    }

    // Les sections.

    fn voice_section(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let values = self.values().cloned().unwrap_or_default();
        let mut card = group(p).child(
            self.model_table(models::Table::Speech, p, window, cx)
                .into_any_element(),
        );
        if self.shows_voice_row() {
            let options = self.voice_options();
            let current = self.current_voice();
            let menu = self.local_menu(
                SettingsMenu::Voice,
                options
                    .iter()
                    .map(|v| Choice::new(v.id.clone(), v.label.clone(), v.id.clone()))
                    .collect(),
                Some(current),
                tr!("Default voice", "Voix par défaut").into(),
                Some(VOICE_MENU),
                |page, id, cx| page.choose_voice(&id, cx),
                p,
                window,
                cx,
            );
            let listen = kit::button("settings-listen", kit::Kind::Secondary, true, p, cx)
                .font_weight(controls::MEDIUM)
                .gap(px(5.0))
                .child(Icon::new(IconName::Play).with_size(px(10.0)))
                .child(tr!("Listen", "Écouter"))
                .accessibility_label(tr!("Listen to the voice", "Écouter la voix"))
                .on_click(cx.listener(|page, _, _, cx| page.listen(cx)));
            card = card.child(setting_row(
                p,
                false,
                tr!("Voice", "Voix"),
                Some(tr!(
                    "Reads all the text, whatever its language",
                    "Lit tout le texte, quelle que soit sa langue"
                )),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(menu)
                    .child(listen),
            ));
        }
        if let Some(line) = self.preview_line() {
            let previewing = self.previewing();
            card = card.child(
                div()
                    .debug_selector(|| "settings-preview".to_string())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(kit::INSET))
                    .py(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .line_height(px(15.0))
                            .text_color(p.muted())
                            .child(line),
                    )
                    .child(
                        kit::button("settings-stop", kit::Kind::Plain, previewing, p, cx)
                            .label(tr!("Stop", "Arrêter"))
                            .accessibility_label(tr!("Stop listening", "Arrêter l'écoute"))
                            .on_click(cx.listener(|page, _, _, cx| page.stop_listening(cx))),
                    ),
            );
        }
        if self.family() == "system" {
            card = card.child(
                div()
                    .px(px(kit::INSET))
                    .pb(px(8.0))
                    .text_size(px(12.0))
                    .text_color(crate::theme::Rgb(0x0a64d6).hsla())
                    .child(tr!(
                        "Add voices in System Settings…",
                        "Ajouter des voix dans Réglages Système…"
                    )),
            );
        }
        card = card
            .child(setting_row(
                p,
                false,
                tr!("Voice library", "Bibliothèque des voix"),
                Some(tr!(
                    "All installed voices, to try on your text before choosing",
                    "Toutes les voix installées, à écouter sur votre texte avant de choisir"
                )),
                kit::button("settings-browse-voices", kit::Kind::Secondary, true, p, cx)
                    .font_weight(controls::MEDIUM)
                    .label(tr!("Browse voices…", "Parcourir les voix…"))
                    .on_click(cx.listener(|page, _, window, cx| {
                        page.open_sheet(sheets::SheetKind::Voices, window, cx)
                    })),
            ))
            .child(
                div()
                    .debug_selector(|| "settings-disk".to_string())
                    .px(px(kit::INSET))
                    .py(px(10.0))
                    .text_size(px(12.0))
                    .line_height(px(15.0))
                    .text_color(p.muted())
                    .child(self.disk_line()),
            );
        let speed = values.speed;
        card = card.child(setting_row(
            p,
            false,
            tr!("Speed", "Vitesse"),
            Some(tr!(
                "In the reader: + and −, or the speed in the bar",
                "Dans le lecteur : + et −, ou la vitesse de la barre"
            )),
            div()
                .flex()
                .items_center()
                .gap(px(20.0))
                .child(controls::slider(
                    "settings-speed",
                    &self.speed,
                    super::SLIDER_WIDTH,
                    tr!("Reading speed", "Vitesse de lecture"),
                    p,
                    window,
                    cx,
                ))
                .child(value_text(p, crate::transport::speed(speed).into(), 48.0)),
        ));
        let (devices, chosen) = self.outputs(cx);
        let outputs = crate::transport::output_choices(&devices, &chosen);
        let output_menu = self.local_menu(
            SettingsMenu::Output,
            outputs
                .into_iter()
                .enumerate()
                .map(|(i, o)| Choice::new(o.value, o.title, i.to_string()))
                .collect(),
            Some(chosen),
            SharedString::default(),
            Some(OUTPUT_MENU),
            |page, value, cx| page.choose_output(value, cx),
            p,
            window,
            cx,
        );
        card = card.child(setting_row(
            p,
            false,
            tr!("Audio output", "Sortie audio"),
            Some(tr!(
                "Sound plays only through this device; if it's unplugged, reading pauses",
                "Le son ne sort que par là : débranchée, la lecture se met en pause"
            )),
            output_menu,
        ));
        vec![card.into_any_element()]
    }

    fn display_section(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let values = self.values().cloned().unwrap_or_default();
        // Une valeur inconnue lit en Literata : le menu la montre ainsi.
        let chosen_font = READING_FONTS
            .iter()
            .copied()
            .find(|&id| id == values.reading_font)
            .unwrap_or(READING_FONTS[0]);
        let font = self.local_menu(
            SettingsMenu::Font,
            READING_FONTS
                .iter()
                .map(|&id| Choice {
                    family: Some(fonts::family(id)),
                    ..Choice::new(id, fonts::label(id), id)
                })
                .collect(),
            Some(chosen_font),
            SharedString::default(),
            None,
            |page, font, cx| page.set_reading_font(font, cx),
            p,
            window,
            cx,
        );
        let size = values.reading_size.round() as i32;
        let spacing = values.line_spacing.min(super::LINE_SPACING_MAX);
        let page = cx.entity();
        let stepper = controls::stepper(
            "settings-line-spacing",
            spacing,
            super::LINE_SPACING_MAX,
            tr!("Line spacing", "Interlignage"),
            p,
            window,
            cx,
            move |by, _, cx| {
                page.update(cx, |page, cx| {
                    let next =
                        (spacing as i32 + by).clamp(0, super::LINE_SPACING_MAX as i32) as u32;
                    if next != spacing {
                        page.set_line_spacing(next, cx);
                    }
                })
            },
        );
        let page = cx.entity();
        let ruler = values.reading_ruler;
        let ruler_switch = controls::switch(
            "settings-ruler",
            ruler,
            true,
            Some(super::not_yet_available()),
            tr!("Reading ruler", "Règle de lecture"),
            p,
            window,
            cx,
            move |on, _, cx| page.update(cx, |page, cx| page.set_reading_ruler(on, cx)),
        );
        let theme = self.local_menu(
            SettingsMenu::Theme,
            vec![
                Choice::new(Theme::System, tr!("System", "Système"), "0"),
                Choice::new(Theme::Light, tr!("Light", "Clair"), "1"),
                Choice::new(Theme::Dark, tr!("Dark", "Sombre"), "2"),
            ],
            Some(values.theme),
            SharedString::default(),
            None,
            |page, theme, cx| page.set_theme(theme, cx),
            p,
            window,
            cx,
        );
        let code: &'static str = match values.ui_language.as_str() {
            "fr" => "fr",
            "en" => "en",
            _ => "",
        };
        let languages = self.local_menu(
            SettingsMenu::UiLanguage,
            vec![
                Choice::new("", tr!("System", "Système"), "0"),
                // Chaque langue s'écrit dans la sienne : on la reconnaît
                // même sans lire l'autre.
                Choice::new("fr", "Français", "1"),
                Choice::new("en", "English", "2"),
            ],
            Some(code),
            SharedString::default(),
            None,
            |page, code, cx| page.set_ui_language(code, cx),
            p,
            window,
            cx,
        );
        let card = group(p)
            .child(setting_row(p, true, tr!("Font", "Police"), None, font))
            .child(setting_row(
                p,
                false,
                tr!("Size", "Taille"),
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(px(20.0))
                    .child(controls::slider(
                        "settings-size",
                        &self.size,
                        super::SLIDER_WIDTH,
                        tr!("Text size", "Taille du texte"),
                        p,
                        window,
                        cx,
                    ))
                    .child(value_text(p, format!("{size} pt").into(), 48.0)),
            ))
            .child(setting_row(
                p,
                false,
                tr!("Line spacing", "Interlignage"),
                Some(tr!(
                    "The space between two lines",
                    "L'air entre deux lignes"
                )),
                div()
                    .flex()
                    .items_center()
                    .gap(px(20.0))
                    .child(value_text(p, spacing.to_string().into(), 20.0))
                    .child(stepper),
            ))
            .child(setting_row(
                p,
                false,
                tr!("Reading ruler", "Règle de lecture"),
                Some(tr!(
                    "A band under the line being read, so you don't lose your place",
                    "Une bande sous la ligne lue, pour ne pas la perdre"
                )),
                ruler_switch,
            ))
            // Deux réglages de l'app GPUI que l'app Mac prend au système :
            // le thème et la langue de l'interface.
            .child(setting_row(p, false, tr!("Theme", "Thème"), None, theme))
            .child(setting_row(
                p,
                false,
                tr!("Interface language", "Langue de l'interface"),
                Some(tr!(
                    "Menus and messages. The text you read keeps its own language.",
                    "Menus et messages. Le texte lu garde sa propre langue."
                )),
                languages,
            ));
        vec![card.into_any_element()]
    }

    /// La ligne du raccourci de `action` (les trois ont la même) : active,
    /// selon le service, le champ enregistreur (la prise directe), le
    /// bouton de la fenêtre du bureau (le portail), la liaison de Hyprland,
    /// sinon la commande à associer à un raccourci du bureau et son bouton
    /// pour la copier ; inactive (le Mac, la dictée sans moteur), le champ
    /// grisé.
    fn action_shortcut_row(
        &self,
        action: Action,
        p: &'static Palette,
        first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ids = ShortcutIds::of(action);
        let system = self.system();
        if let Some(line) = self.shortcut_hyprland_line(action, cx) {
            return self.hyprland_row(action, line, p, first, cx);
        }
        match self.shortcut_state(action, cx) {
            Some(ShortcutState::Grab { .. }) => {
                return self.recorder_row(action, p, first, window, cx)
            }
            Some(ShortcutState::Portal { .. }) => return self.portal_row(action, p, first, cx),
            _ => {}
        }
        if self.shortcut_live(action) {
            // Le champ montre la commande courte ; « Copier » donne le chemin
            // complet du binaire en cours, que le bureau trouve même hors du
            // PATH (Ruling 16, M1).
            let command = texts::command(action);
            let copied = action_command(
                action,
                std::env::current_exe().ok().as_deref(),
                cfg!(windows),
            );
            let copy = kit::button(ids.copy, kit::Kind::Secondary, true, p, cx)
                .font_weight(controls::MEDIUM)
                .label(tr!("Copy the command", "Copier la commande"))
                .accessibility_label(texts::names(action).copy_command)
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copied.clone()))
                });
            let field = div()
                .debug_selector(move || ids.field.to_string())
                .flex()
                .flex_none()
                .items_center()
                .h(px(controls::POPUP_HEIGHT))
                .px(px(10.0))
                .rounded(px(7.0))
                .bg(p.control())
                .text_size(px(13.0))
                .text_color(p.ink())
                .child(command);
            return setting_row(
                p,
                first,
                action.title(),
                Some(texts::dictation_command_detail()),
                div().flex().items_center().gap(px(8.0)).child(field).child(
                    div()
                        .debug_selector(move || ids.copy.to_string())
                        .child(copy),
                ),
            );
        }
        setting_row(
            p,
            first,
            action.title(),
            Some(texts::shortcut_detail(action, system)),
            controls::unavailable(
                ids.why,
                controls::shortcut_field(
                    ids.field,
                    texts::shortcut(action, system).into(),
                    texts::names(action).field,
                    super::not_yet_available().into(),
                    p,
                ),
                super::not_yet_available(),
            )
            .debug_selector(move || ids.why.to_string()),
        )
    }

    /// La ligne de `action` avec la prise directe : le champ enregistreur,
    /// l'erreur dessous. Un clic, Entrée ou Espace l'ouvre ; la frappe
    /// suivante y reste (rien ne part aux touches des réglages).
    fn recorder_row(
        &self,
        action: Action,
        p: &'static Palette,
        first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ids = ShortcutIds::of(action);
        let recording = self.recording_action(action);
        let text: SharedString = self.shortcut_field_text(action, cx).into();
        let field = controls::shortcut_recorder(
            ids.field,
            text,
            recording,
            texts::names(action).field,
            self.shortcut_focus(action),
            p,
            window,
        )
        // Un autre enregistreur ouvert passe à ce champ dès l'appui, avant
        // que sa perte du focus ne le ferme (et ne reprenne les prises).
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |page, _, window, cx| {
                if page.recording_shortcut() {
                    page.start_recording(action, window, cx)
                }
            }),
        )
        .on_click(cx.listener(move |page, _, window, cx| page.start_recording(action, window, cx)))
        .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            if page.recording_shortcut() {
                // Tout reste au champ, même Échap (sinon la fenêtre se
                // fermerait) ; une touche tenue ne compte qu'une fois.
                cx.stop_propagation();
                if !event.is_held {
                    page.record_keystroke(keystroke, cx);
                }
            } else if matches!(keystroke.key.as_str(), "enter" | "space")
                && !keystroke.modifiers.modified()
            {
                cx.stop_propagation();
                page.start_recording(action, window, cx);
            }
        }));
        let row = setting_row(
            p,
            first,
            action.title(),
            Some(texts::recorder_detail(action)),
            field,
        );
        div()
            .child(row)
            .children(self.shortcut_error_text(action, cx).map(|e| {
                div()
                    .id(ids.error)
                    .debug_selector(move || ids.error.to_string())
                    // Une alerte : le lecteur d'écran la dit dès qu'elle
                    // paraît, sans que le focus quitte le champ.
                    .role(Role::Alert)
                    .aria_label(e.clone())
                    .px(px(kit::INSET))
                    .pb(px(14.0))
                    .text_size(px(12.0))
                    .line_height(px(15.0))
                    .text_color(p.error())
                    .child(e)
            }))
    }

    /// La ligne de `action` avec le portail : le raccourci que le bureau
    /// garde (ou « Aucun »), et le bouton qui ouvre sa fenêtre.
    fn portal_row(
        &self,
        action: Action,
        p: &'static Palette,
        first: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ids = ShortcutIds::of(action);
        let text: SharedString = self.shortcut_field_text(action, cx).into();
        let choose = kit::button(ids.choose, kit::Kind::Secondary, true, p, cx)
            .font_weight(controls::MEDIUM)
            .label(tr!("Choose the shortcut…", "Choisir le raccourci…"))
            .accessibility_label(texts::names(action).choose)
            .on_click(cx.listener(move |page, _, _, cx| page.choose_shortcut(action, cx)));
        setting_row(
            p,
            first,
            action.title(),
            Some(texts::dictation_portal_detail()),
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(controls::shortcut_value(
                    ids.field,
                    text,
                    texts::names(action).field,
                    p,
                ))
                .child(
                    div()
                        .debug_selector(move || ids.choose.to_string())
                        .child(choose),
                ),
        )
    }

    /// La ligne de `action` sous Hyprland : son portail n'ouvre aucune
    /// fenêtre et ignore la combinaison proposée ; la ligne montre la
    /// liaison à ajouter à sa config, pleine largeur sous la rangée (elle ne
    /// tient pas à droite), et le bouton qui la copie, comme la commande.
    fn hyprland_row(
        &self,
        action: Action,
        line: String,
        p: &'static Palette,
        first: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ids = ShortcutIds::of(action);
        let copied = line.clone();
        let copy = kit::button(ids.copy, kit::Kind::Secondary, true, p, cx)
            .font_weight(controls::MEDIUM)
            .label(tr!("Copy the line", "Copier la ligne"))
            .accessibility_label(texts::names(action).copy_line)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copied.clone()))
            });
        let row = setting_row(
            p,
            first,
            action.title(),
            Some(texts::dictation_hyprland_detail()),
            div()
                .debug_selector(move || ids.copy.to_string())
                .child(copy),
        );
        let shown: SharedString = line.into();
        div().child(row).child(
            div().px(px(kit::INSET)).pb(px(14.0)).child(
                div()
                    .id(ids.field)
                    .debug_selector(move || ids.field.to_string())
                    .role(Role::Code)
                    .aria_label(texts::names(action).line)
                    .aria_value(shown.clone())
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .bg(p.control())
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .text_color(p.ink())
                    .child(shown),
            ),
        )
    }

    fn dictation_section(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let live = self.dictation_live();
        let page = cx.entity();
        let stats = live && self.values().is_some_and(|v| v.dictation_stats);
        let delay = controls::switch(
            "settings-dictation-delay",
            stats,
            live,
            (!live).then(super::not_yet_available),
            tr!("Delay and memory", "Délai et mémoire"),
            p,
            window,
            cx,
            move |on, _, cx| {
                page.update(cx, |page, cx| {
                    if page.dictation_live() {
                        page.set_dictation_stats(on, cx)
                    }
                })
            },
        );
        let language: gpui::AnyElement = if live {
            div()
                .debug_selector(|| "settings-dictation-language".to_string())
                .child(value_text(p, Self::dictation_language_value().into(), 0.0))
                .into_any_element()
        } else {
            Self::unavailable_menu(
                "settings-dictation-language",
                tr!("French", "Français"),
                &[tr!("French", "Français"), tr!("English", "Anglais")],
                p,
                window,
                cx,
            )
            .into_any_element()
        };
        let microphone: gpui::AnyElement = if live {
            let chosen = self
                .values()
                .map(|v| v.input_device.clone())
                .unwrap_or_default();
            let choices = texts::microphone_choices(&self.microphones, &chosen);
            self.local_menu(
                SettingsMenu::Microphone,
                choices
                    .into_iter()
                    .enumerate()
                    .map(|(i, (value, title))| Choice::new(value, title, i.to_string()))
                    .collect(),
                Some(chosen),
                SharedString::default(),
                None,
                |page, value, cx| page.choose_microphone(value, cx),
                p,
                window,
                cx,
            )
            .into_any_element()
        } else {
            Self::unavailable_menu(
                "settings-dictation-microphone",
                texts::microphone_choice(self.system()),
                &[
                    texts::microphone_choice(self.system()),
                    tr!("System input", "Entrée du système"),
                ],
                p,
                window,
                cx,
            )
            .into_any_element()
        };
        let delay_row = if live {
            delay.into_any_element()
        } else {
            controls::unavailable(
                "settings-dictation-delay-why",
                delay,
                super::not_yet_available(),
            )
            .into_any_element()
        };
        let card = group(p)
            .child(
                self.model_table(models::Table::Dictation, p, window, cx)
                    .into_any_element(),
            )
            .child(setting_row(
                p,
                false,
                tr!("Model library", "Bibliothèque des modèles"),
                Some(tr!(
                    "All dictation models, to search, download and choose",
                    "Tous les modèles de dictée, à chercher, télécharger et choisir"
                )),
                kit::button("settings-browse-models", kit::Kind::Secondary, true, p, cx)
                    .font_weight(controls::MEDIUM)
                    .label(tr!("Browse models…", "Parcourir les modèles…"))
                    .on_click(cx.listener(|page, _, window, cx| {
                        page.open_sheet(sheets::SheetKind::Models, window, cx)
                    })),
            ))
            .child(self.action_shortcut_row(Action::Dictate, p, false, window, cx))
            .child(setting_row(
                p,
                false,
                tr!("Language", "Langue"),
                Some(texts::dictation_language_detail(self.system())),
                language,
            ))
            .child(setting_row(
                p,
                false,
                tr!("Microphone", "Micro"),
                Some(texts::microphone_detail(self.system())),
                microphone,
            ));
        let card = if live {
            card.child(setting_row(
                p,
                false,
                tr!("Typing", "Saisie"),
                Some(tr!(
                    "The text is copied once the dictation is done",
                    "Le texte est copié une fois la dictée finie"
                )),
                value_text(
                    p,
                    tr!("Through the clipboard", "Par le presse-papiers").into(),
                    0.0,
                ),
            ))
        } else {
            card
        };
        let card = card.child(setting_row(
            p,
            false,
            tr!("Delay and memory", "Délai et mémoire"),
            Some(tr!(
                "In the dictation window: the text delay and the memory the model uses",
                "Dans la fenêtre de dictée : le délai du texte et la mémoire occupée par le modèle"
            )),
            delay_row,
        ));
        vec![card.into_any_element()]
    }

    fn shortcuts_section(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let card = group(p)
            .child(self.action_shortcut_row(Action::ReadSelection, p, true, window, cx))
            .child(self.action_shortcut_row(Action::ToggleReader, p, false, window, cx))
            .child(self.action_shortcut_row(Action::Dictate, p, false, window, cx));
        let callout = texts::voiceover_callout(self.system())
            .map(|text| kit::callout(p, IconName::Info, text.into()).mt(px(14.0)));
        std::iter::once(card.into_any_element())
            .chain(callout.map(IntoElement::into_any_element))
            .collect()
    }

    fn permission_row(
        p: &'static Palette,
        first: bool,
        id: &'static str,
        title: &'static str,
        detail: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let button = kit::button(id, kit::Kind::Primary, false, p, cx)
            .label(tr!("Allow…", "Autoriser…"))
            .accessibility_label(tr!(en = "Allow: {}", fr = "Autoriser : {}", title));
        setting_row(
            p,
            first,
            title,
            Some(detail),
            controls::unavailable((id, 1usize), button, super::not_yet_available()),
        )
    }

    /// « Micro » des Autorisations quand l'app dicte : sous Windows l'état
    /// que le système donne et le bouton de ses réglages ; ailleurs, rien à
    /// autoriser.
    fn microphone_permission_row(&self, p: &'static Palette, cx: &mut Context<Self>) -> gpui::Div {
        let control: gpui::AnyElement = if cfg!(windows) {
            let open = kit::button(
                "settings-open-microphone-settings",
                kit::Kind::Secondary,
                true,
                p,
                cx,
            )
            .font_weight(controls::MEDIUM)
            .label(tr!(
                "Open microphone settings",
                "Ouvrir les réglages du micro"
            ))
            .on_click(|_, _, cx| cx.open_url("ms-settings:privacy-microphone"));
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .debug_selector(|| "settings-microphone-consent".to_string())
                        .child(value_text(p, texts::consent(self.consent()).into(), 0.0)),
                )
                .child(
                    div()
                        .debug_selector(|| "settings-open-microphone-settings".to_string())
                        .child(open),
                )
                .into_any_element()
        } else {
            div()
                .debug_selector(|| "settings-microphone-nothing".to_string())
                .child(value_text(
                    p,
                    tr!("Nothing to allow", "Rien à autoriser").into(),
                    0.0,
                ))
                .into_any_element()
        };
        setting_row(
            p,
            false,
            tr!("Microphone", "Micro"),
            Some(texts::microphone_permission_detail(self.system())),
            control,
        )
    }

    fn permissions_section(
        &mut self,
        p: &'static Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let card = group(p).child(Self::permission_row(
            p,
            true,
            "settings-allow-accessibility",
            tr!("Accessibility", "Accessibilité"),
            tr!(
                "To read the selection and type dictation where you write",
                "Pour lire la sélection et saisir la dictée là où vous écrivez"
            ),
            cx,
        ));
        let microphone = if self.dictation_live() {
            self.microphone_permission_row(p, cx)
        } else {
            Self::permission_row(
                p,
                false,
                "settings-allow-microphone",
                tr!("Microphone", "Micro"),
                texts::microphone_permission_detail(self.system()),
                cx,
            )
        };
        let card = card.child(microphone);
        vec![card.into_any_element()]
    }

    /// « Ouvrir Dysflow à la connexion », selon `login_row`.
    fn startup_section(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let title = tr!("Open Dysflow at login", "Ouvrir Dysflow à la connexion");
        let row = self.login_row();
        let page = cx.entity();
        let switch = controls::switch(
            "settings-login",
            row.enabled && self.login_state() == Some(true),
            row.enabled,
            row.why,
            title,
            p,
            window,
            cx,
            move |on, _, cx| page.update(cx, |page, cx| page.set_login(on, cx)),
        );
        let control = match row.why {
            Some(why) => controls::unavailable("settings-login-why", switch, why)
                .debug_selector(|| "settings-login-why".to_string())
                .into_any_element(),
            None => switch.into_any_element(),
        };
        let card = group(p)
            .child(setting_row_with(
                p,
                true,
                title,
                row.detail,
                Some("settings-login-detail"),
                control,
            ))
            .children(self.login_error().map(|e| {
                div()
                    .debug_selector(|| "settings-login-error".to_string())
                    .px(px(kit::INSET))
                    .pb(px(14.0))
                    .text_size(px(12.0))
                    .line_height(px(15.0))
                    .text_color(p.error())
                    .child(e.to_string())
            }));
        vec![card.into_any_element()]
    }

    /// Le bandeau « config.toml illisible » (`ConfigUnreadableBanner`).
    fn banner(&self, p: &'static Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "settings-banner".to_string())
            .flex()
            .flex_col()
            .flex_none()
            .items_start()
            .gap(px(6.0))
            .w_full()
            .px(px(40.0))
            .pt(px(40.0))
            .pb(px(14.0))
            .bg(p.notice())
            .child(
                div().text_size(px(13.0)).text_color(p.ink()).child(tr!(
                    "Unreadable configuration: config.toml could not be read. Settings still apply, but they are not saved until it is fixed or replaced.",
                    "Configuration illisible : config.toml n'a pas pu être lu. Les réglages s'appliquent, mais ne sont pas enregistrés tant qu'il n'est pas corrigé ou remplacé."
                )),
            )
            .child(
                kit::button("settings-replace-config", kit::Kind::Secondary, true, p, cx).font_weight(controls::MEDIUM)
                    .label(tr!("Replace config.toml with the current settings…", "Remplacer config.toml par les réglages actuels…"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.replacing = true;
                        cx.notify();
                    })),
            )
            .children(self.replace_error.clone().map(|e| div().text_size(px(13.0)).text_color(p.error()).child(e)))
    }

    /// Une alerte du système (`alert`) : son titre, son message, « Annuler »
    /// (par défaut : Retour et Échap) et l'action destructive.
    #[allow(clippy::too_many_arguments)]
    fn alert(
        p: &'static Palette,
        id: &'static str,
        title: String,
        message: String,
        action: &'static str,
        on_cancel: impl Fn(&mut SettingsPage, &mut Context<SettingsPage>) + 'static,
        on_confirm: impl Fn(&mut SettingsPage, &mut Context<SettingsPage>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::hsla(0.0, 0.0, 0.0, 0.2))
            .child(
                div()
                    .id(id)
                    .debug_selector(move || id.to_string())
                    .role(Role::AlertDialog)
                    .aria_label(title.clone())
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .w(px(280.0))
                    .p(px(20.0))
                    .rounded(px(kit::CARD_RADIUS))
                    .bg(p.card())
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0.0, 0.0, 0.0, 0.25),
                        offset: gpui::point(px(0.0), px(10.0)),
                        blur_radius: px(30.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }])
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ink())
                            .child(title),
                    )
                    .child(div().text_size(px(12.0)).text_color(p.ink()).child(message))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .pt(px(6.0))
                            .child(
                                kit::button((id, 0usize), kit::Kind::Secondary, true, p, cx)
                                    .font_weight(controls::MEDIUM)
                                    .flex_1()
                                    .label(tr!("Cancel", "Annuler"))
                                    .on_click(
                                        cx.listener(move |page, _, _, cx| on_cancel(page, cx)),
                                    ),
                            )
                            .child(
                                kit::button((id, 1usize), kit::Kind::Primary, true, p, cx)
                                    .flex_1()
                                    .label(action)
                                    .on_click(
                                        cx.listener(move |page, _, _, cx| on_confirm(page, cx)),
                                    ),
                            ),
                    ),
            )
    }

    /// La ligne d'état de la voix (`VoiceStatusLine`), en bas du volet.
    fn voice_status(
        &self,
        p: &'static Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let snapshot = self.snapshot();
        let download = snapshot.download.clone();
        let (text, retry) = match (&download, &snapshot.voice) {
            (Some(d), _) if d.failed.is_some() => (
                tr!(
                    en = "The voice could not be installed: {}",
                    fr = "La voix ne s'est pas installée : {}",
                    d.failed.clone().unwrap_or_default()
                ),
                Some(d.id.clone()),
            ),
            (Some(d), _) => (
                tr!(
                    en = "Installing the voice: {} of {} — the system voice reads in the meantime",
                    fr =
                        "Installation de la voix : {} sur {} — la voix du système lit en attendant",
                    models::mac_size(d.received),
                    models::mac_size(d.total)
                ),
                None,
            ),
            (None, VoiceState::Unavailable { reason }) => (
                tr!(
                    en = "Voice unavailable: {}",
                    fr = "Voix indisponible : {}",
                    reason
                ),
                None,
            ),
            (None, VoiceState::Fallback { reason }) => (
                tr!(
                    en = "System voice as a fallback: {}",
                    fr = "Voix du système en repli : {}",
                    reason
                ),
                None,
            ),
            (None, VoiceState::Loading) => (
                tr!(
                    "Preparing the voice (first time)…",
                    "Voix en préparation (première fois)…"
                )
                .into(),
                None,
            ),
            _ => return None,
        };
        let progress = download.as_ref().filter(|d| d.failed.is_none()).map(|d| {
            if d.total > 0 {
                (d.received as f32 / d.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
        Some(
            div()
                .debug_selector(|| "settings-voice-status".to_string())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .px(px(PANE_SIDE))
                .py(px(10.0))
                .text_size(px(12.0))
                .text_color(p.muted())
                .children(progress.map(|f| {
                    div()
                        .relative()
                        .flex_none()
                        .w(px(100.0))
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(p.muted().opacity(0.25))
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .h_full()
                                .w(px(100.0 * f))
                                .rounded(px(2.0))
                                .bg(p.muted()),
                        )
                }))
                .child(div().flex_1().min_w(px(0.0)).line_clamp(2).child(text))
                .children(retry.map(|id| {
                    kit::button("settings-retry-voice", kit::Kind::Secondary, true, p, cx)
                        .font_weight(controls::MEDIUM)
                        .label(tr!("Retry", "Réessayer"))
                        .accessibility_label(tr!(
                            "Retry installing the voice",
                            "Réessayer l'installation de la voix"
                        ))
                        .on_click(cx.listener(move |page, _, _, cx| page.install(&id, cx)))
                })),
        )
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = super::palette(cx);
        self.sync_sliders(window, cx);
        if self.sheet_only {
            return div()
                .size_full()
                .bg(p.page())
                .children(self.render_sheet(p, window, cx))
                .into_any_element();
        }
        let section = self.section;
        let groups: Vec<AnyElement> = if self.loaded() {
            match section {
                Section::Voix => self.voice_section(p, window, cx),
                Section::Affichage => self.display_section(p, window, cx),
                Section::Dictee => self.dictation_section(p, window, cx),
                Section::Raccourcis => self.shortcuts_section(p, window, cx),
                Section::Autorisations => self.permissions_section(p, cx),
                Section::Demarrage => self.startup_section(p, window, cx),
            }
        } else {
            vec![div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .text_color(p.muted())
                .child(Icon::new(IconName::LoaderCircle).with_size(px(14.0)))
                .child(tr!("Reading the settings…", "Lecture des réglages…"))
                .into_any_element()]
        };
        let pane = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .bg(p.page())
            .child(
                div()
                    // Changer de section remet le volet en haut.
                    .id(("settings-scroll", section as usize))
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pl(px(PANE_SIDE))
                            .pr(px(PANE_SIDE))
                            .pt(px(PANE_TOP))
                            .pb(px(PANE_BOTTOM))
                            .child(Self::page_title(p, section.title()))
                            .child(div().h(px(GROUP_GAP)))
                            .children(groups),
                    ),
            )
            .children(self.error().map(|e| {
                div()
                    .debug_selector(|| "settings-error".to_string())
                    .flex_none()
                    .px(px(PANE_SIDE))
                    .pt(px(8.0))
                    .text_size(px(13.0))
                    .text_color(p.error())
                    .child(e.to_string())
            }))
            .when(self.saving(), |this| {
                // Discret : le lecteur n'a pas encore répondu (il peut être
                // occupé longtemps) ; le réglage s'appliquera dès sa réponse.
                this.child(
                    div()
                        .debug_selector(|| "settings-saving".to_string())
                        .absolute()
                        .bottom(px(8.0))
                        .right(px(PANE_SIDE))
                        .text_size(px(12.0))
                        .text_color(p.muted())
                        .child(tr!("Saving…", "Enregistrement…")),
                )
            })
            .children(self.voice_status(p, cx));
        let sheet = self.render_sheet(p, window, cx).map(|sheet| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .bg(gpui::hsla(0.0, 0.0, 0.0, 0.2))
                .child(sheet)
        });
        let confirm = self.confirming.clone().map(|model| {
            let fallback = if model.active {
                if model.kind == "dictation" {
                    format!(
                        " {}",
                        tr!(
                            "Dictation will switch to macOS dictation.",
                            "La dictée passera à celle de macOS."
                        )
                    )
                } else {
                    format!(" {}", texts::speech_fallback(self.system()))
                }
            } else {
                String::new()
            };
            let freed = models::mac_size(model.disk_bytes.max(model.bytes));
            Self::alert(
                p,
                "settings-delete-alert",
                tr!(en = "Delete {}?", fr = "Supprimer {} ?", model.name),
                format!(
                    "{}{}",
                    tr!(
                        en = "{} will be freed. You will need to download it again to use it.",
                        fr = "{} seront libérés. Il faudra le retélécharger pour l'utiliser.",
                        freed
                    ),
                    fallback
                ),
                tr!("Delete", "Supprimer"),
                |page, cx| page.confirm_removal(false, cx),
                |page, cx| page.confirm_removal(true, cx),
                cx,
            )
        });
        let replace = self.replacing.then(|| {
            Self::alert(
                p,
                "settings-replace-alert",
                tr!("Replace config.toml?", "Remplacer config.toml ?").into(),
                tr!(
                    "The current file is kept alongside, named config.toml.illisible. The settings shown will be written in its place.",
                    "Le fichier actuel est gardé à côté, sous le nom config.toml.illisible. Les réglages affichés seront écrits à sa place."
                )
                .into(),
                tr!("Replace", "Remplacer"),
                |page, cx| {
                    page.replacing = false;
                    cx.notify();
                },
                |page, cx| page.replace_config(cx),
                cx,
            )
        });
        let banner = self
            .snapshot()
            .config_unreadable
            .then(|| self.banner(p, cx));
        div()
            .id("settings-page")
            .debug_selector(|| "settings-page".to_string())
            .track_focus(&self.focus)
            .key_context("Settings")
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(p.page())
            .text_color(p.ink())
            .children(banner)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(self.sidebar(p, window, cx))
                    .child(div().flex_none().w(px(1.0)).h_full().bg(p.divider()))
                    .child(pane),
            )
            .children(sheet)
            .children(confirm)
            .children(replace)
            .into_any_element()
    }
}

/// La fenêtre des réglages : la page, et, sous Windows et Linux, la barre
/// de titre de gpui-component par-dessus, transparente, pour ses boutons
/// (le Mac a les siens, ceux d'AppKit) et le déplacement de la fenêtre.
pub struct SettingsWindow {
    page: gpui::Entity<SettingsPage>,
}

impl SettingsWindow {
    pub fn new(page: gpui::Entity<SettingsPage>, _cx: &mut Context<Self>) -> Self {
        SettingsWindow { page }
    }

    pub fn page(&self) -> &gpui::Entity<SettingsPage> {
        &self.page
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().relative().size_full().child(self.page.clone()).when(
            !cfg!(target_os = "macos"),
            |this| {
                this.child(
                    div().absolute().top_0().left_0().right_0().child(
                        gpui_component::TitleBar::new()
                            .bg(gpui::transparent_black())
                            .border_b_0(),
                    ),
                )
            },
        )
    }
}

/// Ce que montre la ligne « Ouvrir Dysflow à la connexion ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginRow {
    /// L'interrupteur répond au clic et au clavier.
    pub enabled: bool,
    /// Pourquoi il est grisé : son infobulle et ce qu'entend le lecteur
    /// d'écran. `None` : rien n'est dit.
    pub why: Option<&'static str>,
    /// Le texte sous le titre.
    pub detail: Option<&'static str>,
}

/// La ligne selon `support` et l'état lu (`state`) : `Ready` active
/// l'interrupteur une fois l'état connu ; `Pending` le grise sans rien dire ;
/// `NoTray` le grise avec sa raison, sans « prêt à lire » qui la
/// contredirait ; `Unavailable` garde la ligne du Mac.
pub fn login_row(support: &LoginSupport, state: Option<bool>, system: System) -> LoginRow {
    let detail = Some(texts::login_detail(system));
    match support {
        LoginSupport::Ready(_) => LoginRow {
            enabled: state.is_some(),
            why: None,
            detail,
        },
        LoginSupport::Pending => LoginRow {
            enabled: false,
            why: None,
            detail,
        },
        LoginSupport::NoTray => LoginRow {
            enabled: false,
            why: Some(texts::login_no_tray()),
            detail: None,
        },
        LoginSupport::Unavailable => LoginRow {
            enabled: false,
            why: Some(super::not_yet_available()),
            detail,
        },
    }
}

/// Les identifiants des éléments de la ligne d'une action : ceux de la
/// dictée (`settings-shortcut-dictation…`), de la lecture de la sélection
/// (`settings-shortcut-read…`) et du lecteur (`settings-shortcut-reader…`).
#[derive(Clone, Copy)]
struct ShortcutIds {
    field: &'static str,
    copy: &'static str,
    choose: &'static str,
    error: &'static str,
    why: &'static str,
}

impl ShortcutIds {
    fn of(action: Action) -> Self {
        let [field, copy, choose, error, why] = match action {
            Action::Dictate => [
                "settings-shortcut-dictation",
                "settings-shortcut-dictation-copy",
                "settings-shortcut-dictation-choose",
                "settings-shortcut-dictation-error",
                "settings-shortcut-dictation-why",
            ],
            Action::ReadSelection => [
                "settings-shortcut-read",
                "settings-shortcut-read-copy",
                "settings-shortcut-read-choose",
                "settings-shortcut-read-error",
                "settings-shortcut-read-why",
            ],
            Action::ToggleReader => [
                "settings-shortcut-reader",
                "settings-shortcut-reader-copy",
                "settings-shortcut-reader-choose",
                "settings-shortcut-reader-error",
                "settings-shortcut-reader-why",
            ],
        };
        ShortcutIds {
            field,
            copy,
            choose,
            error,
            why,
        }
    }
}

/// La commande de la dictée qu'un raccourci du bureau lance
/// (`action_command` de `Action::Dictate`).
pub fn dictation_command(exe: Option<&std::path::Path>, windows: bool) -> String {
    action_command(Action::Dictate, exe, windows)
}

/// La commande de `action` qu'un raccourci du bureau lance : le chemin
/// complet du binaire (`exe`), entre guillemets s'il le faut, puis son
/// option (`--dicter`, `--lire`, `--lecteur`) ; sans chemin connu,
/// `dysflow-app` et l'option. Sous Windows, des guillemets doubles autour
/// d'un chemin qui a une espace ; ailleurs, des guillemets simples (POSIX,
/// que lisent GNOME et KDE) autour d'un chemin qui a un caractère spécial
/// au shell, ou `%` (un code de champ pour l'Exec= d'un fichier .desktop).
pub fn action_command(action: Action, exe: Option<&std::path::Path>, windows: bool) -> String {
    let Some(exe) = exe.and_then(|p| p.to_str()) else {
        return texts::command(action);
    };
    let quoted = if windows {
        if exe.contains(char::is_whitespace) {
            format!("\"{exe}\"")
        } else {
            exe.to_string()
        }
    } else if exe
        .chars()
        .all(|c| c.is_alphanumeric() || "/._-+@:,=".contains(c))
    {
        exe.to_string()
    } else {
        format!("'{}'", exe.replace('\'', "'\\''"))
    };
    format!("{quoted} {}", action.command())
}

/// Les textes qui changent avec le système : les touches du Mac (⌃⌥,
/// Option droite, VoiceOver) et « votre Mac » ne se disent que sur le Mac.
/// Ailleurs, les mêmes raccourcis écrits comme le système les écrit
/// (`Ctrl+Alt+D`, comme `inputs::command_label` pour ⌘) et l'ordinateur.
pub(crate) mod texts {
    use dysflow::tr;

    use super::System;
    use crate::hotkey::Action;

    /// « Lire la sélection ».
    pub fn read_shortcut(system: System) -> &'static str {
        match system {
            System::Mac => tr!("⌃⌥Space", "⌃⌥Espace"),
            System::Other => tr!("Ctrl+Alt+Space", "Ctrl+Alt+Espace"),
        }
    }

    /// « Afficher / masquer le lecteur ».
    pub fn reader_shortcut(system: System) -> &'static str {
        match system {
            System::Mac => "⌃⌥S",
            System::Other => "Ctrl+Alt+S",
        }
    }

    /// La commande courte de `action` que le bureau associe à un
    /// raccourci : `dysflow-app --dicter`, `--lire` ou `--lecteur`.
    pub fn command(action: Action) -> String {
        format!("dysflow-app {}", action.command())
    }

    /// La combinaison de `action` écrite comme le système l'écrit (le
    /// champ grisé).
    pub fn shortcut(action: Action, system: System) -> &'static str {
        match action {
            Action::Dictate => dictation_shortcut(system),
            Action::ReadSelection => read_shortcut(system),
            Action::ToggleReader => reader_shortcut(system),
        }
    }

    /// L'aide de la ligne grisée de `action`.
    pub fn shortcut_detail(action: Action, system: System) -> &'static str {
        match action {
            Action::Dictate => dictation_shortcut_detail(system),
            Action::ReadSelection => tr!(
                "The selected text, or the clipboard if nothing is selected",
                "Le texte sélectionné, sinon le presse-papiers"
            ),
            Action::ToggleReader => tr!("At its last size", "Dans sa dernière taille"),
        }
    }

    /// Les noms que le lecteur d'écran dit des éléments d'une ligne de
    /// raccourci : les textes visibles (« Copier la commande »…) sont les
    /// mêmes sur les trois lignes, les noms disent l'action.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct ShortcutNames {
        /// Le champ du raccourci.
        pub field: &'static str,
        /// « Copier la commande ».
        pub copy_command: &'static str,
        /// « Choisir le raccourci… » (le portail).
        pub choose: &'static str,
        /// « Copier la ligne » (Hyprland).
        pub copy_line: &'static str,
        /// La liaison de Hyprland à ajouter.
        pub line: &'static str,
    }

    pub fn names(action: Action) -> ShortcutNames {
        match action {
            Action::Dictate => ShortcutNames {
                field: tr!("Dictation shortcut", "Raccourci de la dictée"),
                copy_command: tr!(
                    "Copy the dictation command",
                    "Copier la commande de la dictée"
                ),
                choose: tr!(
                    "Choose the dictation shortcut…",
                    "Choisir le raccourci de la dictée…"
                ),
                copy_line: tr!("Copy the dictation line", "Copier la ligne de la dictée"),
                line: tr!(
                    "Line to add to the Hyprland configuration for dictation",
                    "Ligne à ajouter à la configuration de Hyprland pour la dictée"
                ),
            },
            Action::ReadSelection => ShortcutNames {
                field: tr!(
                    "Read selection shortcut",
                    "Raccourci de la lecture de la sélection"
                ),
                copy_command: tr!(
                    "Copy the read selection command",
                    "Copier la commande de la lecture de la sélection"
                ),
                choose: tr!(
                    "Choose the read selection shortcut…",
                    "Choisir le raccourci de la lecture de la sélection…"
                ),
                copy_line: tr!(
                    "Copy the read selection line",
                    "Copier la ligne de la lecture de la sélection"
                ),
                line: tr!(
                    "Line to add to the Hyprland configuration for reading the selection",
                    "Ligne à ajouter à la configuration de Hyprland pour la lecture de la sélection"
                ),
            },
            Action::ToggleReader => ShortcutNames {
                field: tr!("Reader shortcut", "Raccourci du lecteur"),
                copy_command: tr!("Copy the reader command", "Copier la commande du lecteur"),
                choose: tr!(
                    "Choose the reader shortcut…",
                    "Choisir le raccourci du lecteur…"
                ),
                copy_line: tr!("Copy the reader line", "Copier la ligne du lecteur"),
                line: tr!(
                    "Line to add to the Hyprland configuration for the reader",
                    "Ligne à ajouter à la configuration de Hyprland pour le lecteur"
                ),
            },
        }
    }

    /// L'aide de la ligne de `action` avec la prise directe.
    pub fn recorder_detail(action: Action) -> &'static str {
        match action {
            Action::Dictate => dictation_recorder_detail(),
            Action::ReadSelection => tr!(
                "The selected text, or the clipboard if nothing is selected. Click the field, then type the shortcut",
                "Le texte sélectionné, sinon le presse-papiers. Cliquez sur le champ, puis tapez le raccourci"
            ),
            Action::ToggleReader => tr!(
                "At its last size. Click the field, then type the shortcut",
                "Dans sa dernière taille. Cliquez sur le champ, puis tapez le raccourci"
            ),
        }
    }

    /// L'aide de la ligne « Dicter » avec la prise directe.
    pub fn dictation_recorder_detail() -> &'static str {
        tr!(
            "Press once to open dictation, again to copy the text; Esc cancels. Click the field, then type the shortcut",
            "Un appui ouvre la dictée, un second copie le texte ; Échap annule. Cliquez sur le champ, puis tapez le raccourci"
        )
    }

    /// L'aide de la ligne « Dicter » avec le portail du bureau.
    pub fn dictation_portal_detail() -> &'static str {
        tr!(
            "Your desktop keeps the shortcut: it opens its window to confirm or change it",
            "Votre bureau garde le raccourci : il ouvre sa fenêtre pour le confirmer ou le changer"
        )
    }

    /// L'aide de la ligne « Dicter » sous Hyprland, qui montre la liaison à
    /// ajouter à sa config.
    pub fn dictation_hyprland_detail() -> &'static str {
        tr!(
            "Hyprland binds keys in its configuration: add this line, then reload Hyprland.",
            "Hyprland relie les touches dans sa configuration : ajoutez cette ligne, puis rechargez Hyprland."
        )
    }

    /// L'aide de la ligne « Dicter » qui montre la commande.
    pub fn dictation_command_detail() -> &'static str {
        tr!(
            "Bind this command to a shortcut in your desktop's settings",
            "Associez cette commande à un raccourci dans les réglages de votre bureau"
        )
    }

    /// La langue de la dictée : celle que le modèle reconnaît.
    pub fn dictation_language_value() -> &'static str {
        tr!("Detected automatically", "Détectée automatiquement")
    }

    /// Les choix du menu du micro : celui du système, les micros branchés,
    /// puis le choisi s'il est débranché. La valeur vide est le système.
    pub fn microphone_choices(devices: &[String], chosen: &str) -> Vec<(String, String)> {
        let mut list = vec![(
            String::new(),
            tr!("System microphone", "Micro du système").to_owned(),
        )];
        list.extend(devices.iter().map(|d| (d.clone(), d.clone())));
        if !chosen.is_empty() && !devices.iter().any(|d| d == chosen) {
            list.push((
                chosen.to_owned(),
                tr!(en = "{} (disconnected)", fr = "{} (débranché)", chosen),
            ));
        }
        list
    }

    /// L'autorisation du micro que Windows donne à l'app.
    pub fn consent(consent: crate::dictation::consent::Consent) -> &'static str {
        use crate::dictation::consent::Consent;
        match consent {
            Consent::Allowed => tr!("Allowed", "Autorisé"),
            Consent::Denied => tr!(
                "Denied: allow it in the Windows settings",
                "Refusé : autorisez-le dans les réglages de Windows"
            ),
            Consent::Unknown => tr!("Not known yet", "Pas encore connu"),
        }
    }

    /// « Dicter » : sur le Mac, la touche Option droite seule aussi.
    pub fn dictation_shortcut(system: System) -> &'static str {
        match system {
            System::Mac => tr!("Right Option or ⌃⌥D", "Option droite ou ⌃⌥D"),
            System::Other => "Ctrl+Alt+D",
        }
    }

    /// L'aide de « Dicter » : la touche seule et l'Accessibilité sont
    /// celles du Mac.
    pub fn dictation_shortcut_detail(system: System) -> &'static str {
        match system {
            System::Mac => tr!(
                "Press once to open dictation, again to type the text where you're writing; Esc cancels. A single key (right Option…) requires Accessibility access",
                "Un appui ouvre la dictée, un second saisit le texte là où vous écrivez ; Échap annule. Une touche seule (Option droite…) demande l'Accessibilité"
            ),
            System::Other => tr!(
                "Press once to open dictation, again to type the text where you're writing; Esc cancels",
                "Un appui ouvre la dictée, un second saisit le texte là où vous écrivez ; Échap annule"
            ),
        }
    }

    /// L'encadré sous les raccourcis : ⌃⌥ n'est la touche de VoiceOver que
    /// sur le Mac.
    pub fn voiceover_callout(system: System) -> Option<&'static str> {
        match system {
            System::Mac => Some(tr!(
                "⌃⌥ is also the VoiceOver key: with VoiceOver on, choose other keys.",
                "⌃⌥ est aussi la touche de VoiceOver : avec VoiceOver actif, choisissez d'autres touches."
            )),
            System::Other => None,
        }
    }

    /// La langue de la dictée.
    pub fn dictation_language_detail(system: System) -> &'static str {
        match system {
            System::Mac => tr!(
                "Recognized on your Mac: nothing leaves it.",
                "Reconnue sur votre Mac : rien n'en sort."
            ),
            System::Other => tr!(
                "Recognized on your computer: nothing leaves it.",
                "Reconnue sur votre ordinateur : rien n'en sort."
            ),
        }
    }

    /// Le micro de la dictée : celui de la machine plutôt que celui des
    /// écouteurs Bluetooth.
    pub fn microphone_choice(system: System) -> &'static str {
        match system {
            System::Mac => tr!(
                "Mac microphone with Bluetooth headphones",
                "Micro du Mac avec des écouteurs Bluetooth"
            ),
            System::Other => tr!(
                "Computer microphone with Bluetooth headphones",
                "Micro de l'ordinateur avec des écouteurs Bluetooth"
            ),
        }
    }

    pub fn microphone_detail(system: System) -> &'static str {
        match system {
            System::Mac => tr!(
                "The microphone of Bluetooth headphones switches them to call mode: music cuts out and comes back muffled. The Mac microphone avoids it",
                "Le micro d'écouteurs Bluetooth les fait passer en mode appel : la musique se coupe et revient étouffée. Le micro du Mac l'évite"
            ),
            System::Other => tr!(
                "The microphone of Bluetooth headphones switches them to call mode: music cuts out and comes back muffled. The computer's microphone avoids it",
                "Le micro d'écouteurs Bluetooth les fait passer en mode appel : la musique se coupe et revient étouffée. Le micro de l'ordinateur l'évite"
            ),
        }
    }

    /// La ligne « Micro » des Autorisations.
    pub fn microphone_permission_detail(system: System) -> &'static str {
        match system {
            System::Mac => tr!(
                "For dictation; your voice is transcribed on your Mac",
                "Pour la dictée ; la voix est transcrite sur votre Mac"
            ),
            System::Other => tr!(
                "For dictation; your voice is transcribed on your computer",
                "Pour la dictée ; la voix est transcrite sur votre ordinateur"
            ),
        }
    }

    /// L'aide d'« Ouvrir Dysflow à la connexion » : où l'app attend.
    pub fn login_detail(system: System) -> &'static str {
        match system {
            System::Mac => tr!(
                "In the menu bar, ready to read",
                "Dans la barre des menus, prêt à lire"
            ),
            System::Other => tr!(
                "In the notification area, ready to read",
                "Dans la zone de notification, prêt à lire"
            ),
        }
    }

    /// Pourquoi l'ouverture à la connexion est grisée sans icône.
    pub fn login_no_tray() -> &'static str {
        tr!(
            "Your desktop shows no notification icons: Dysflow cannot stay in the background",
            "Votre bureau n'affiche pas d'icônes de notification : Dysflow ne peut pas rester en fond"
        )
    }

    /// Ce que dit la suppression du modèle de lecture utilisé : la voix du
    /// système prend le relais (« Voix de macOS » sur le Mac, « Voix du
    /// système » ailleurs, `system_voice_texts` du lecteur).
    pub fn speech_fallback(system: System) -> &'static str {
        match system {
            System::Mac => tr!(
                "Reading will switch to the macOS voice.",
                "La lecture passera à la voix de macOS."
            ),
            System::Other => tr!(
                "Reading will switch to the system voice.",
                "La lecture passera à la voix du système."
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use dysflow::i18n::{with_ui_lang, UiLang};

    use super::texts::*;
    use super::{dictation_command, login_row, LoginRow, System};
    use crate::autostart::{LoginItem, LoginSupport};

    struct Off;
    impl LoginItem for Off {
        fn is_on(&self) -> Result<bool, String> {
            Ok(false)
        }
        fn set(&self, _: bool) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn the_dictation_command_names_the_running_binary() {
        use std::path::Path;
        assert_eq!(dictation_command(None, false), "dysflow-app --dicter");
        assert_eq!(
            dictation_command(
                Some(Path::new("/home/léa/.local/lib/dysflow/dysflow-app")),
                false
            ),
            "/home/léa/.local/lib/dysflow/dysflow-app --dicter"
        );
        assert_eq!(
            dictation_command(Some(Path::new("/opt/Mon Dysflow/dysflow-app")), false),
            "'/opt/Mon Dysflow/dysflow-app' --dicter"
        );
        // `%` : un code de champ dans l'Exec= d'un .desktop (KDE).
        assert_eq!(
            dictation_command(Some(Path::new("/opt/100%/dysflow-app")), false),
            "'/opt/100%/dysflow-app' --dicter"
        );
        assert_eq!(
            dictation_command(Some(Path::new("/opt/l'app/dysflow-app")), false),
            "'/opt/l'\\''app/dysflow-app' --dicter"
        );
        assert_eq!(
            dictation_command(
                Some(Path::new(r"C:\Users\Léa\Dysflow\dysflow-app.exe")),
                true
            ),
            r"C:\Users\Léa\Dysflow\dysflow-app.exe --dicter"
        );
        assert_eq!(
            dictation_command(
                Some(Path::new(r"C:\Program Files\Dysflow\dysflow-app.exe")),
                true
            ),
            r#""C:\Program Files\Dysflow\dysflow-app.exe" --dicter"#
        );
    }

    /// Ce que dit la ligne, et ce qu'entend le lecteur d'écran : la raison
    /// sans icône, rien pendant le démarrage de l'icône ni tant que l'état
    /// n'est pas lu, « pas encore disponible » sur le Mac.
    #[test]
    fn login_row_says_why_only_when_it_is_true() {
        with_ui_lang(UiLang::Fr, || {
            let ready = LoginSupport::Ready(Arc::new(Off));
            let other = Some(login_detail(System::Other));
            assert_eq!(
                login_row(&ready, Some(false), System::Other),
                LoginRow {
                    enabled: true,
                    why: None,
                    detail: other
                }
            );
            assert_eq!(
                login_row(&ready, None, System::Other),
                LoginRow {
                    enabled: false,
                    why: None,
                    detail: other
                },
                "état inconnu : grisé, sans description"
            );
            assert_eq!(
                login_row(&LoginSupport::Pending, None, System::Other),
                LoginRow {
                    enabled: false,
                    why: None,
                    detail: other
                }
            );
            assert_eq!(
                login_row(&LoginSupport::NoTray, None, System::Other),
                LoginRow {
                    enabled: false,
                    why: Some(login_no_tray()),
                    detail: None
                }
            );
            assert_eq!(
                login_row(&LoginSupport::Unavailable, None, System::Mac),
                LoginRow {
                    enabled: false,
                    why: Some("Pas encore disponible dans cette version de Dysflow"),
                    detail: Some("Dans la barre des menus, prêt à lire"),
                },
                "le Mac, identique"
            );
        });
    }

    /// Hors Mac, aucune touche ni aucun mot du Mac ; sur le Mac, ses textes
    /// d'origine. La langue est celle du fil (`with_ui_lang`).
    #[test]
    fn mac_words_stay_on_the_mac() {
        for lang in [UiLang::En, UiLang::Fr] {
            with_ui_lang(lang, || {
                let other = [
                    read_shortcut(System::Other),
                    reader_shortcut(System::Other),
                    dictation_shortcut(System::Other),
                    dictation_shortcut_detail(System::Other),
                    dictation_language_detail(System::Other),
                    microphone_choice(System::Other),
                    microphone_detail(System::Other),
                    microphone_permission_detail(System::Other),
                    speech_fallback(System::Other),
                    login_detail(System::Other),
                    login_no_tray(),
                ];
                for text in other {
                    for mac in ["⌃", "⌥", "Option", "Mac", "macOS", "VoiceOver", "Accessib"] {
                        assert!(!text.contains(mac), "« {text} » dit « {mac} » hors Mac");
                    }
                }
                assert_eq!(voiceover_callout(System::Other), None);
                assert!(voiceover_callout(System::Mac).is_some());
            });
        }
        with_ui_lang(UiLang::Fr, || {
            assert_eq!(dictation_shortcut(System::Mac), "Option droite ou ⌃⌥D");
            assert_eq!(dictation_shortcut(System::Other), "Ctrl+Alt+D");
            assert_eq!(read_shortcut(System::Mac), "⌃⌥Espace");
            assert_eq!(read_shortcut(System::Other), "Ctrl+Alt+Espace");
            assert_eq!(
                microphone_permission_detail(System::Mac),
                "Pour la dictée ; la voix est transcrite sur votre Mac"
            );
            assert_eq!(
                microphone_permission_detail(System::Other),
                "Pour la dictée ; la voix est transcrite sur votre ordinateur"
            );
        });
        with_ui_lang(UiLang::En, || {
            assert_eq!(dictation_shortcut(System::Other), "Ctrl+Alt+D");
            assert_eq!(read_shortcut(System::Other), "Ctrl+Alt+Space");
            assert_eq!(
                login_detail(System::Other),
                "In the notification area, ready to read"
            );
            assert_eq!(login_detail(System::Mac), "In the menu bar, ready to read");
        });
        with_ui_lang(UiLang::Fr, || {
            assert_eq!(
                login_detail(System::Other),
                "Dans la zone de notification, prêt à lire"
            );
            assert_eq!(
                login_detail(System::Mac),
                "Dans la barre des menus, prêt à lire"
            );
            assert_eq!(
                login_no_tray(),
                "Votre bureau n'affiche pas d'icônes de notification : Dysflow ne peut pas rester en fond"
            );
        });
    }
}
