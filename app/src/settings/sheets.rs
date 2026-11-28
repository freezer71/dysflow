//! Les deux feuilles des réglages, posées sur la fenêtre comme celles du
//! Mac (`VoiceLibrarySheet`, `ModelLibrarySheet`) : 760 × 680 au plus,
//! fond `page`, marges 28. Échap les ferme sans rien changer.
//!
//! La bibliothèque des voix montre toutes les voix des modèles de lecture
//! installés et celles du système, à écouter sur un texte à soi, à une
//! vitesse à soi (l'aperçu n'a pas celle de la lecture) ; « Utiliser »
//! passe au modèle de la voix s'il le faut, puis la choisit. La
//! bibliothèque des modèles montre tous les modèles de dictée, à
//! télécharger ou supprimer ; l'app GPUI ne dicte pas encore : « Utiliser »
//! y reste désactivé, et le dit.

use std::time::Instant;

use dysflow::reader::library::LibraryVoice;
use dysflow::reader::settings::VoiceModel;
use dysflow::tr;
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent,
    Role, Subscription, Window,
};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::slider::SliderState;
use gpui_component::{Icon, Sizable};
use gpui_kit_assets::IconName;

use super::models::{self, RowState};
use super::{controls, SettingsPage};
use crate::kit;
use crate::theme::Palette;

/// La taille d'une feuille du Mac, et ses marges.
pub const SHEET_SIZE: (f32, f32) = (760.0, 680.0);
const PAD: f32 = 28.0;
/// Une ligne de liste du Mac (`List`, style `.inset`) : la sélection à 10
/// du bord de la carte (la marge de la liste), le contenu à 6 de la
/// sélection, et 4 de plus en haut et en bas que la marge de 6 de la ligne.
const ROW_PAD_X: f32 = 6.0;
const ROW_PAD_Y: f32 = 10.0;
/// L'écart entre ce qui ouvre une ligne (logo, bouton « Écouter ») et son
/// texte, où commence le filet.
const ROW_GAP: f32 = 12.0;
/// Le bouton « Écouter » d'une voix.
const PLAY_WIDTH: f32 = 46.0;
/// Au-delà, le texte de l'aperçu est coupé (`MAX_PREVIEW_CHARS`).
const MAX_CHARS: usize = dysflow::reader::library::MAX_PREVIEW_CHARS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetKind {
    Voices,
    Models,
}

/// Une voix, par son modèle et son identifiant.
type VoiceKey = (String, String);

fn key_of(v: &LibraryVoice) -> VoiceKey {
    (v.model_id.clone(), v.voice_id.clone())
}

pub struct VoiceSheet {
    search: Entity<InputState>,
    text: Entity<TextareaState>,
    speed: Entity<SliderState>,
    list_focus: FocusHandle,
    entries: Vec<LibraryVoice>,
    loaded: bool,
    model: Option<String>,
    accent: Option<String>,
    gender: Option<String>,
    selected: Option<VoiceKey>,
    playing: Option<VoiceKey>,
    error: Option<String>,
    using: bool,
    _subscriptions: Vec<Subscription>,
}

pub struct ModelSheet {
    search: Entity<InputState>,
    list_focus: FocusHandle,
    developer: Option<String>,
    language: Option<&'static str>,
    status: Option<bool>,
    selected: Option<String>,
    _subscriptions: Vec<Subscription>,
}

pub enum Sheet {
    Voices(Box<VoiceSheet>),
    Models(Box<ModelSheet>),
}

impl Sheet {
    pub fn kind(&self) -> SheetKind {
        match self {
            Sheet::Voices(_) => SheetKind::Voices,
            Sheet::Models(_) => SheetKind::Models,
        }
    }

    pub fn open(
        kind: SheetKind,
        page: &mut SettingsPage,
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) -> Sheet {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(match kind {
                SheetKind::Voices => tr!("Search for a voice", "Rechercher une voix"),
                SheetKind::Models => tr!("Search for a model", "Rechercher un modèle"),
            })
        });
        let list_focus = cx.focus_handle().tab_stop(true);
        // Retour dans la recherche passe le clavier à la liste.
        let to_list = list_focus.clone();
        let mut subscriptions = vec![cx.subscribe_in(
            &search,
            window,
            move |_, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => to_list.focus(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        match kind {
            SheetKind::Voices => {
                let language = page.voice_language_for_preview();
                let text = cx.new(|cx| {
                    let mut state = TextareaState::new(window, cx);
                    state.set_value(dysflow::tts::preview::sample_text(&language), window, cx);
                    state
                });
                subscriptions.push(cx.observe(&text, |_, _, cx| cx.notify()));
                let speed_value = page.values().map_or(1.0, |v| v.speed);
                let speed = cx.new(|_| {
                    SliderState::new()
                        .min(dysflow::reader::library::MIN_SPEED)
                        .max(dysflow::reader::library::MAX_SPEED)
                        .step(0.05)
                        .default_value(speed_value)
                });
                subscriptions.push(cx.observe(&speed, |_, _, cx| cx.notify()));
                let sheet = VoiceSheet {
                    search,
                    text,
                    speed,
                    list_focus: list_focus.clone(),
                    selected: page
                        .library_fixture
                        .as_ref()
                        .and_then(|e| e.iter().find(|v| v.active))
                        .map(key_of),
                    entries: page.library_fixture.clone().unwrap_or_default(),
                    loaded: page.library_fixture.is_some(),
                    model: None,
                    accent: None,
                    gender: None,
                    playing: None,
                    error: None,
                    using: false,
                    _subscriptions: subscriptions,
                };
                if !sheet.loaded {
                    page.load_library(cx);
                }
                list_focus.focus(window, cx);
                Sheet::Voices(Box::new(sheet))
            }
            SheetKind::Models => {
                let selected = page
                    .table_rows(models::Table::Dictation)
                    .into_iter()
                    .find(|m| m.active)
                    .map(|m| m.id);
                list_focus.focus(window, cx);
                Sheet::Models(Box::new(ModelSheet {
                    search,
                    list_focus,
                    developer: None,
                    language: None,
                    status: None,
                    selected,
                    _subscriptions: subscriptions,
                }))
            }
        }
    }
}

/// Sans casse ni accents.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

fn gender_label(gender: &str) -> &'static str {
    match gender {
        "femme" | "woman" | "female" => tr!("woman", "femme"),
        "homme" | "man" | "male" => tr!("man", "homme"),
        _ => "",
    }
}

impl SettingsPage {
    /// La langue de la voix en place, pour le texte d'exemple.
    fn voice_language_for_preview(&self) -> String {
        let voice = self.current_voice();
        self.voice_options()
            .into_iter()
            .find(|v| v.id == voice)
            .map(|v| v.language)
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| "fr".into())
    }

    /// Les voix de la bibliothèque, demandées au lecteur sans attendre.
    fn load_library(&mut self, cx: &mut Context<Self>) {
        let locale = sys_locale::get_locale()
            .unwrap_or_default()
            .replace('-', "_");
        let reply = self
            .session()
            .post(move |reader| reader.voice_library(&locale));
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait() })
                .await;
            let _ = this.update(cx, |page, cx| {
                if let Some(Sheet::Voices(sheet)) = page.sheet.as_mut() {
                    sheet.entries = answer.unwrap_or_default();
                    sheet.loaded = true;
                    sheet.selected = sheet.entries.iter().find(|v| v.active).map(key_of);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Les voix montrées : filtrées, le modèle qui lit d'abord, puis par
    /// modèle, les recommandées d'abord, puis par nom.
    fn shown_voices(sheet: &VoiceSheet, cx: &App) -> Vec<LibraryVoice> {
        let query = fold(sheet.search.read(cx).value().trim());
        let mut shown: Vec<_> = sheet
            .entries
            .iter()
            .filter(|v| query.is_empty() || fold(&v.label).contains(&query))
            .filter(|v| sheet.model.as_ref().is_none_or(|m| &v.model_id == m))
            .filter(|v| sheet.accent.as_ref().is_none_or(|a| &v.accent == a))
            .filter(|v| {
                sheet
                    .gender
                    .as_ref()
                    .is_none_or(|g| gender_label(&v.gender) == gender_label(g))
            })
            .cloned()
            .collect();
        shown.sort_by(|a, b| {
            b.model_active
                .cmp(&a.model_active)
                .then(a.model_label.cmp(&b.model_label))
                .then(b.recommended.cmp(&a.recommended))
                .then(a.label.cmp(&b.label))
        });
        shown
    }

    fn voice_sheet_mut(&mut self) -> Option<&mut VoiceSheet> {
        match self.sheet.as_mut() {
            Some(Sheet::Voices(sheet)) => Some(sheet),
            _ => None,
        }
    }

    /// ▶ ou ■ d'une ligne : l'aperçu de cette voix, sur le texte et à la
    /// vitesse de la feuille ; ou son arrêt.
    fn toggle_voice_preview(&mut self, key: VoiceKey, cx: &mut Context<Self>) {
        let Some(sheet) = self.voice_sheet_mut() else {
            return;
        };
        sheet.selected = Some(key.clone());
        if sheet.playing.as_ref() == Some(&key) {
            sheet.playing = None;
            self.session()
                .send(dysflow::reader::handle::Request::Ask(Box::new(|r| {
                    r.stop_preview()
                })));
            cx.notify();
            return;
        }
        let text = sheet.text.read(cx).value().to_string();
        let speed = sheet.speed.read(cx).value().end();
        sheet.playing = Some(key.clone());
        sheet.error = None;
        let (model, voice) = key;
        let reply = self
            .session()
            .post(move |r| r.preview_voice_with(&model, &voice, &text, speed, Instant::now()));
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait() })
                .await;
            let _ = this.update(cx, |page, cx| {
                if let Some(sheet) = page.voice_sheet_mut() {
                    if let Some(Err(why)) = answer {
                        sheet.error = Some(why);
                        sheet.playing = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// « Utiliser » : l'aperçu se tait, le modèle de la voix passe en
    /// lecture s'il le faut, la voix est choisie, la feuille se ferme ; en
    /// cas d'échec, l'erreur reste dans la feuille.
    fn use_library_voice(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.voice_sheet_mut() else {
            return;
        };
        let Some(key) = sheet.selected.clone() else {
            return;
        };
        let Some(entry) = sheet.entries.iter().find(|v| key_of(v) == key).cloned() else {
            return;
        };
        sheet.using = true;
        let reply = self.session().post(move |reader| {
            reader.stop_preview();
            if !entry.model_active {
                reader
                    .use_voice(&entry.model_id, Instant::now())
                    .map_err(|e| format!("{e:#}"))?;
            }
            Ok::<_, String>(entry)
        });
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { reply.wait() })
                .await;
            let _ = this.update(cx, |page, cx| match answer {
                Some(Ok(entry)) => {
                    page.load(cx);
                    let family_voice = entry.model_id != dysflow::reader::library::SYSTEM;
                    page.save(
                        dysflow::reader::settings::SettingsPatch {
                            voice: (!family_voice).then(|| entry.voice_id.clone()),
                            family_voice: family_voice.then(|| entry.voice_id.clone()),
                            ..Default::default()
                        },
                        cx,
                    );
                    page.close_sheet(cx);
                }
                other => {
                    if let Some(sheet) = page.voice_sheet_mut() {
                        sheet.using = false;
                        sheet.error = Some(match other {
                            Some(Err(why)) => why,
                            _ => super::no_answer(),
                        });
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// ↑ ↓ dans une liste, Espace écoute, Entrée utilise.
    fn sheet_list_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match self.sheet.as_ref() {
            Some(Sheet::Voices(sheet)) => {
                let shown = Self::shown_voices(sheet, cx);
                let at = sheet
                    .selected
                    .as_ref()
                    .and_then(|k| shown.iter().position(|v| &key_of(v) == k));
                match key {
                    "up" | "down" => {
                        let next = match (at, key) {
                            (None, _) => 0,
                            (Some(i), "up") => i.saturating_sub(1),
                            (Some(i), _) => (i + 1).min(shown.len().saturating_sub(1)),
                        };
                        if let Some(v) = shown.get(next) {
                            let k = key_of(v);
                            if let Some(sheet) = self.voice_sheet_mut() {
                                sheet.selected = Some(k);
                            }
                        }
                    }
                    "space" => {
                        if let Some(k) = sheet.selected.clone() {
                            self.toggle_voice_preview(k, cx);
                        }
                    }
                    "enter" => self.use_library_voice(cx),
                    _ => return,
                }
            }
            Some(Sheet::Models(sheet)) => {
                let shown = self.shown_models(sheet, cx);
                let at = sheet
                    .selected
                    .as_ref()
                    .and_then(|id| shown.iter().position(|m| &m.id == id));
                if !matches!(key, "up" | "down") {
                    return;
                }
                let next = match (at, key) {
                    (None, _) => 0,
                    (Some(i), "up") => i.saturating_sub(1),
                    (Some(i), _) => (i + 1).min(shown.len().saturating_sub(1)),
                };
                if let (Some(m), Some(Sheet::Models(sheet))) =
                    (shown.get(next), self.sheet.as_mut())
                {
                    sheet.selected = Some(m.id.clone());
                }
            }
            None => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn shown_models(&self, sheet: &ModelSheet, cx: &App) -> Vec<VoiceModel> {
        let query = fold(sheet.search.read(cx).value().trim());
        let mut rows: Vec<_> = self
            .table_rows(models::Table::Dictation)
            .into_iter()
            .filter(|m| query.is_empty() || fold(&m.name).contains(&query))
            .filter(|m| sheet.developer.as_ref().is_none_or(|d| &developer(m) == d))
            .filter(|m| match sheet.language {
                Some("fr") => m.languages.iter().any(|l| l == "fr"),
                Some("en") => m.languages.iter().all(|l| l == "en"),
                _ => true,
            })
            .filter(|m| {
                sheet
                    .status
                    .is_none_or(|installed| m.installed == installed)
            })
            .collect();
        rows.sort_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then(b.installed.cmp(&a.installed))
                .then(developer(a).cmp(&developer(b)))
                .then(a.name.cmp(&b.name))
        });
        rows
    }

    /// La feuille ouverte, dessinée : `width` × `height` au plus.
    pub(super) fn render_sheet(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let kind = self.sheet.as_ref()?.kind();
        let body = match kind {
            SheetKind::Voices => self.voice_sheet(p, window, cx).into_any_element(),
            SheetKind::Models => self.model_sheet(p, window, cx).into_any_element(),
        };
        Some(
            div()
                .id("settings-sheet")
                .debug_selector(|| "settings-sheet".to_string())
                .flex()
                .flex_col()
                .w(px(SHEET_SIZE.0))
                .max_w_full()
                .h(px(SHEET_SIZE.1))
                .max_h_full()
                .p(px(PAD))
                .bg(p.page())
                .text_color(p.ink())
                .role(Role::Dialog)
                .child(body)
                .into_any_element(),
        )
    }

    fn sheet_header(p: &Palette, title: &'static str, subtitle: &'static str) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(22.0))
                    // La hauteur de ligne de SwiftUI à 22 pt.
                    .line_height(px(26.0))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(p.ink())
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(16.0))
                    .text_color(p.muted())
                    .child(subtitle),
            )
    }

    /// Le filet sous une ligne, du début de son texte (après `lead`) à la
    /// fin de son contenu, comme les séparateurs d'une `List` du Mac : posé
    /// sur le bas de la ligne, il n'en change pas la hauteur.
    fn row_rule(lead: f32, p: &Palette) -> impl IntoElement {
        div()
            .absolute()
            .bottom_0()
            .left(px(ROW_PAD_X + lead + ROW_GAP))
            .right(px(ROW_PAD_X))
            .h(px(1.0))
            .bg(controls::native(p).list_rule)
    }

    fn search_field(
        p: &Palette,
        input: &Entity<InputState>,
        min: f32,
        label: &'static str,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .items_center()
            .min_w(px(min))
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(10.0))
            .bg(p.control())
            .child(
                Input::new(input)
                    .appearance(false)
                    .text_size(px(13.0))
                    .px(px(0.0))
                    .aria_label(label),
            )
    }

    /// Un filtre : son libellé en 12 medium, puis son menu à sa taille.
    #[allow(clippy::too_many_arguments)]
    fn filter<T: Clone + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: &'static str,
        choices: Vec<(Option<T>, String)>,
        current: Option<T>,
        set: fn(&mut SettingsPage, Option<T>),
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = controls::popup_width(choices.iter().map(|(_, l)| l.as_str()), window, cx);
        let shown = choices
            .iter()
            .find(|(v, _)| *v == current)
            .map_or_else(String::new, |(_, l)| l.clone());
        let entity = cx.entity();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(controls::MEDIUM)
                    .text_color(p.muted())
                    .child(label),
            )
            .child(
                controls::popup(id, shown.into(), width, p, cx)
                    .accessibility_label(label)
                    .dropdown_menu(move |menu, _, _| {
                        choices.iter().fold(
                            menu.max_h(px(320.0)).scrollable(true),
                            |menu, (value, title)| {
                                let value = value.clone();
                                let entity = entity.clone();
                                menu.item(
                                    PopupMenuItem::new(title.clone())
                                        .checked(value == current)
                                        .on_click(move |_, _, cx| {
                                            let value = value.clone();
                                            entity.update(cx, |page, cx| {
                                                set(page, value);
                                                cx.notify();
                                            });
                                        }),
                                )
                            },
                        )
                    }),
            )
    }

    fn sheet_list(
        &self,
        focus: &FocusHandle,
        rows: Vec<AnyElement>,
        empty: &'static str,
        loaded: bool,
        p: &'static Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let none = rows.is_empty() && loaded;
        div()
            .id("settings-sheet-list")
            .debug_selector(|| "settings-sheet-list".to_string())
            .track_focus(focus)
            .role(Role::List)
            .on_key_down(
                cx.listener(|page, event: &KeyDownEvent, _, cx| page.sheet_list_key(event, cx)),
            )
            .flex_1()
            .min_h(px(0.0))
            .mt(px(12.0))
            .rounded(px(kit::CARD_RADIUS))
            .bg(p.card())
            .overflow_y_scroll()
            .p(px(10.0))
            .when(none, |this| {
                this.flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(p.muted())
                    .child(empty)
            })
            .when(!none, |this| this.flex().flex_col().children(rows))
    }

    fn status_line(text: Option<(String, bool)>, p: &Palette) -> impl IntoElement {
        let (text, error) = text.unwrap_or_else(|| (" ".into(), false));
        div()
            .flex_none()
            .pt(px(8.0))
            .text_size(px(12.0))
            .line_height(px(15.0))
            .text_color(if error { p.error() } else { p.muted() })
            .child(text)
    }

    fn sheet_footer(
        p: &Palette,
        chosen: String,
        use_enabled: bool,
        use_tooltip: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let use_button = kit::button("settings-sheet-use", kit::Kind::Primary, use_enabled, p, cx)
            .label(tr!("Use", "Utiliser"))
            .on_click(cx.listener(|page, _, _, cx| {
                if page.sheet_open() == Some(SheetKind::Voices) {
                    page.use_library_voice(cx);
                }
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .pt(px(16.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(12.0))
                    .text_color(p.muted())
                    .child(chosen),
            )
            .child(
                kit::button("settings-sheet-cancel", kit::Kind::Secondary, true, p, cx)
                    .font_weight(controls::MEDIUM)
                    .label(tr!("Cancel", "Annuler"))
                    .on_click(cx.listener(|page, _, _, cx| page.close_sheet(cx))),
            )
            .child(match use_tooltip {
                Some(why) => controls::unavailable("settings-sheet-use-why", use_button, why)
                    .into_any_element(),
                None => use_button.into_any_element(),
            })
    }

    fn voice_sheet(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(Sheet::Voices(sheet)) = self.sheet.as_ref() else {
            return div().into_any_element();
        };
        let shown = Self::shown_voices(sheet, cx);
        let preview = &self.snapshot().preview;
        let playing = sheet
            .playing
            .clone()
            .filter(|_| preview.pending || preview.playing || preview.preparing);
        let mut models: Vec<(Option<String>, String)> = vec![(None, tr!("All", "Tous").into())];
        let mut by_model: Vec<&LibraryVoice> = sheet.entries.iter().collect();
        by_model.sort_by(|a, b| {
            b.model_active
                .cmp(&a.model_active)
                .then(a.model_label.cmp(&b.model_label))
        });
        for v in by_model {
            if !models.iter().any(|(m, _)| m.as_ref() == Some(&v.model_id)) {
                models.push((Some(v.model_id.clone()), v.model_label.clone()));
            }
        }
        let mut accents: Vec<String> = sheet
            .entries
            .iter()
            .map(|v| v.accent.clone())
            .filter(|a| !a.is_empty())
            .collect();
        accents.sort();
        accents.dedup();
        let accents: Vec<(Option<String>, String)> =
            std::iter::once((None, tr!("All", "Tous").to_string()))
                .chain(accents.into_iter().map(|a| (Some(a.clone()), a)))
                .collect();
        let genders: Vec<(Option<String>, String)> = vec![
            (None, tr!("All", "Tous").into()),
            (Some("femme".into()), tr!("Woman", "Femme").into()),
            (Some("homme".into()), tr!("Man", "Homme").into()),
        ];
        let (model, accent, gender) = (
            sheet.model.clone(),
            sheet.accent.clone(),
            sheet.gender.clone(),
        );
        let search = sheet.search.clone();
        let text = sheet.text.clone();
        let speed = sheet.speed.clone();
        let focus = sheet.list_focus.clone();
        let list_active = window.is_window_active() && focus.is_focused(window);
        let on_emphasis = controls::ON_LIST_EMPHASIS.hsla();
        let selected = sheet.selected.clone();
        let loaded = sheet.loaded;
        let using = sheet.using;
        let status = sheet.error.clone().map(|e| (e, true)).or_else(|| {
            if preview.preparing {
                Some((
                    tr!("Preparing the voice…", "Préparation de la voix…").into(),
                    false,
                ))
            } else if preview.pending {
                Some((
                    tr!("Preparing the preview…", "Synthèse de l'aperçu…").into(),
                    false,
                ))
            } else if preview.playing {
                Some((tr!("Listening…", "Écoute…").into(), false))
            } else {
                preview.error.clone().map(|e| (e, true))
            }
        });
        let chars = text.read(cx).value().chars().count();
        let speed_value = speed.read(cx).value().end();
        let chosen_label = selected
            .as_ref()
            .and_then(|k| sheet.entries.iter().find(|v| &key_of(v) == k))
            .map(|v| v.label.clone());
        let rows: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let key = key_of(v);
                let is_playing = playing.as_ref() == Some(&key);
                let is_selected = selected.as_ref() == Some(&key);
                let emphasized = is_selected && list_active;
                // Le Mac ne tire pas de filet contre la ligne choisie.
                let rule = shown
                    .get(i + 1)
                    .is_some_and(|next| !is_selected && selected.as_ref() != Some(&key_of(next)));
                let play_key = key.clone();
                let pick = key.clone();
                let detail = [
                    v.model_label.as_str(),
                    v.accent.as_str(),
                    gender_label(&v.gender),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
                div()
                    .id(("settings-voice-row", i))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(ROW_GAP))
                    .py(px(ROW_PAD_Y))
                    .px(px(ROW_PAD_X))
                    .rounded(px(6.0))
                    .role(Role::ListItem)
                    .aria_label(v.label.clone())
                    .aria_selected(is_selected)
                    .when(is_selected, |this| {
                        this.bg(controls::native(p).list_selected)
                    })
                    // Le clavier sur la liste, fenêtre active : l'accent,
                    // comme une liste du Mac.
                    .when(emphasized, |this| {
                        this.bg(controls::native(p).list_emphasis)
                            .text_color(on_emphasis)
                    })
                    .when(rule, |this| this.child(Self::row_rule(PLAY_WIDTH, p)))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if let Some(sheet) = page.voice_sheet_mut() {
                            sheet.selected = Some(pick.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        kit::button(
                            ("settings-voice-play", i),
                            kit::Kind::Secondary,
                            true,
                            p,
                            cx,
                        )
                        .font_weight(controls::MEDIUM)
                        .w(px(PLAY_WIDTH))
                        .px_0()
                        // `play.fill` du Mac, plein ; l'arrêt, le carré. En
                        // enfant : `icon` lui imposerait la taille du bouton.
                        .child(if is_playing {
                            Icon::new(IconName::Square).with_size(px(11.0))
                        } else {
                            // Le `play.fill` du Mac, en 13 medium : le
                            // dessin du lecteur tient dans une cible de
                            // 32 (un tiers de sa boîte), d'où 22.
                            Icon::empty()
                                .path(kit::icon_path("play-fill"))
                                .with_size(px(22.0))
                        })
                        .accessibility_label(if is_playing {
                            tr!(en = "Stop {}", fr = "Arrêter {}", v.label)
                        } else {
                            tr!(en = "Listen to {}", fr = "Écouter {}", v.label)
                        })
                        .tooltip(if is_playing {
                            tr!("Stop", "Arrêter")
                        } else {
                            tr!("Listen", "Écouter")
                        })
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.toggle_voice_preview(play_key.clone(), cx)
                        })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .line_height(px(16.0))
                                            .font_weight(controls::MEDIUM)
                                            .text_color(if emphasized {
                                                on_emphasis
                                            } else {
                                                p.ink()
                                            })
                                            .child(v.label.clone()),
                                    )
                                    .when(v.recommended, |this| {
                                        this.child(controls::green_tag(
                                            tr!("Recommended", "Recommandée").into(),
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .line_height(px(15.0))
                                    .text_color(if emphasized { on_emphasis } else { p.muted() })
                                    .child(detail),
                            ),
                    )
                    .when(v.active, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(4.0))
                                .text_size(px(12.0))
                                .font_weight(controls::MEDIUM)
                                .text_color(if emphasized { on_emphasis } else { p.ink() })
                                .child(Icon::new(IconName::Check).with_size(px(12.0)))
                                .child(tr!("In use", "Utilisée")),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        let counter = if chars > MAX_CHARS {
            (
                tr!(
                    en = "{} characters: only the first {} will be read",
                    fr = "{} caractères : seuls les {} premiers seront lus",
                    chars,
                    MAX_CHARS
                ),
                true,
            )
        } else {
            (
                tr!(
                    en = "{} characters (up to {})",
                    fr = "{} caractères sur {} au plus",
                    chars,
                    MAX_CHARS
                ),
                false,
            )
        };
        let filters = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(14.0))
            .pt(px(16.0))
            .child(Self::search_field(
                p,
                &search,
                180.0,
                tr!(
                    "Search for a voice by name",
                    "Rechercher une voix par son nom"
                ),
            ))
            .child(self.filter(
                "settings-sheet-model",
                tr!("Model", "Modèle"),
                models,
                model,
                |page, v| {
                    if let Some(s) = page.voice_sheet_mut() {
                        s.model = v;
                    }
                },
                p,
                window,
                cx,
            ))
            .child(self.filter(
                "settings-sheet-accent",
                tr!("Accent", "Accent"),
                accents,
                accent,
                |page, v| {
                    if let Some(s) = page.voice_sheet_mut() {
                        s.accent = v;
                    }
                },
                p,
                window,
                cx,
            ))
            .child(self.filter(
                "settings-sheet-gender",
                tr!("Gender", "Genre"),
                genders,
                gender,
                |page, v| {
                    if let Some(s) = page.voice_sheet_mut() {
                        s.gender = v;
                    }
                },
                p,
                window,
                cx,
            ));
        let text_card = div()
            .flex()
            .flex_col()
            .flex_none()
            .mt(px(12.0))
            .rounded(px(kit::CARD_RADIUS))
            .bg(p.card())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .px(px(16.0))
                    .py(px(12.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(16.0))
                            .font_weight(controls::MEDIUM)
                            .child(tr!("Text to read", "Texte à lire")),
                    )
                    .child(
                        div().h(px(64.0)).rounded(px(10.0)).bg(p.control()).child(
                            Textarea::new(&text)
                                .h_full()
                                .w_full()
                                .bordered(false)
                                // Les plus petites marges internes du champ
                                // (4 de côté, 0 en haut) : le texte à 10 et
                                // 6 du bord, comme le `TextEditor` du Mac.
                                .xsmall()
                                .p(px(6.0))
                                .text_size(px(13.0))
                                .bg(gpui::transparent_black())
                                .aria_label(tr!("Text to read", "Texte à lire")),
                        ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(15.0))
                            .text_color(if counter.1 { p.error() } else { p.muted() })
                            .child(counter.0),
                    ),
            )
            .child(super::view::setting_row(
                p,
                false,
                tr!("Preview speed", "Vitesse de l'essai"),
                Some(tr!(
                    "For previews only: reading keeps its own",
                    "Pour l'écoute seulement : la lecture garde la sienne"
                )),
                div()
                    .flex()
                    .items_center()
                    .gap(px(20.0))
                    .child(controls::slider(
                        "settings-sheet-speed",
                        &speed,
                        super::SLIDER_WIDTH,
                        tr!("Preview speed", "Vitesse de l'essai"),
                        p,
                        window,
                        cx,
                    ))
                    .child(super::view::value_text(
                        p,
                        crate::transport::speed(speed_value).into(),
                        48.0,
                    )),
            ));
        let chosen = chosen_label.map_or_else(String::new, |l| {
            tr!(en = "Selected voice: {}", fr = "Choisie : {}", l)
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(Self::sheet_header(
                p,
                tr!("Voice library", "Bibliothèque des voix"),
                tr!(
                    "Listen to each voice on your text, then choose the one that will read.",
                    "Écoutez chaque voix sur votre texte, puis choisissez celle qui lira."
                ),
            ))
            .child(filters)
            .child(self.sheet_list(
                &focus,
                rows,
                tr!(
                    "No voice matches these filters.",
                    "Aucune voix ne correspond à ces filtres."
                ),
                loaded,
                p,
                cx,
            ))
            .child(Self::status_line(status, p))
            .child(text_card)
            .child(Self::sheet_footer(
                p,
                chosen,
                selected.is_some() && !using,
                None,
                cx,
            ))
            .into_any_element()
    }

    fn model_sheet(
        &mut self,
        p: &'static Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(Sheet::Models(sheet)) = self.sheet.as_ref() else {
            return div().into_any_element();
        };
        let shown = self.shown_models(sheet, cx);
        let download = self.snapshot().download.clone();
        let busy = download.as_ref().is_some_and(|d| d.failed.is_none());
        let all = self.table_rows(models::Table::Dictation);
        // Hors Mac : rien ne se télécharge ni ne se supprime encore.
        let frozen = models::dictation_frozen(self.system());
        let mut developers: Vec<String> = all.iter().map(developer).collect();
        developers.sort();
        developers.dedup();
        let developers: Vec<(Option<String>, String)> =
            std::iter::once((None, tr!("All", "Tous").to_string()))
                .chain(developers.into_iter().map(|d| (Some(d.clone()), d)))
                .collect();
        let languages: Vec<(Option<&'static str>, String)> = vec![
            (None, tr!("All languages", "Toutes").into()),
            (Some("fr"), tr!("French", "Français").into()),
            (Some("en"), tr!("English only", "Anglais seulement").into()),
        ];
        let statuses: Vec<(Option<bool>, String)> = vec![
            (None, tr!("All", "Tous").into()),
            (Some(true), tr!("Installed", "Installés").into()),
            (Some(false), tr!("To download", "À télécharger").into()),
        ];
        let (dev, lang, status) = (sheet.developer.clone(), sheet.language, sheet.status);
        let search = sheet.search.clone();
        let focus = sheet.list_focus.clone();
        let list_active = window.is_window_active() && focus.is_focused(window);
        let on_emphasis = controls::ON_LIST_EMPHASIS.hsla();
        let selected = sheet.selected.clone();
        let rows: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let state = models::row_state(m, download.as_ref());
                let is_selected = selected.as_ref() == Some(&m.id);
                let emphasized = is_selected && list_active;
                // Le Mac ne tire pas de filet contre la ligne choisie.
                let rule = shown
                    .get(i + 1)
                    .is_some_and(|next| !is_selected && selected.as_ref() != Some(&next.id));
                let pick = m.id.clone();
                let detail = [m.languages_label.as_str(), m.precision.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let id = m.id.clone();
                let model = m.clone();
                let action: AnyElement = match state {
                    RowState::System | RowState::SystemUsed => div()
                        .text_size(px(13.0))
                        .text_color(p.muted())
                        .child(tr!("On this Mac", "Sur ce Mac"))
                        .into_any_element(),
                    RowState::Missing if frozen => controls::unavailable(
                        ("settings-sheet-download-why", i),
                        kit::button(
                            ("settings-sheet-download", i),
                            kit::Kind::Secondary,
                            false,
                            p,
                            cx,
                        )
                        .font_weight(controls::MEDIUM)
                        .label(tr!("Download", "Télécharger")),
                        super::not_yet_available(),
                    )
                    .into_any_element(),
                    RowState::Installed | RowState::Used if frozen => controls::unavailable(
                        ("settings-sheet-delete-why", i),
                        kit::button(("settings-sheet-delete", i), kit::Kind::Plain, false, p, cx)
                            .font_weight(controls::MEDIUM)
                            .label(tr!("Delete…", "Supprimer…")),
                        super::not_yet_available(),
                    )
                    .into_any_element(),
                    RowState::Missing => {
                        let button = kit::button(
                            ("settings-sheet-download", i),
                            kit::Kind::Secondary,
                            !busy,
                            p,
                            cx,
                        )
                        .font_weight(controls::MEDIUM)
                        .label(tr!("Download", "Télécharger"))
                        .on_click(cx.listener(move |page, _, _, cx| page.install(&id, cx)));
                        if busy {
                            controls::unavailable(
                                ("settings-sheet-download-why", i),
                                button,
                                tr!(
                                    "A download is in progress",
                                    "Un téléchargement est en cours"
                                ),
                            )
                            .into_any_element()
                        } else {
                            button.into_any_element()
                        }
                    }
                    RowState::Downloading => kit::button(
                        ("settings-sheet-cancel-dl", i),
                        kit::Kind::Plain,
                        true,
                        p,
                        cx,
                    )
                    .font_weight(controls::MEDIUM)
                    .label(tr!("Cancel", "Annuler"))
                    .on_click(cx.listener(|page, _, _, cx| page.cancel_download(cx)))
                    .into_any_element(),
                    RowState::Failed => kit::button(
                        ("settings-sheet-retry", i),
                        kit::Kind::Secondary,
                        true,
                        p,
                        cx,
                    )
                    .font_weight(controls::MEDIUM)
                    .label(tr!("Retry", "Réessayer"))
                    .on_click(cx.listener(move |page, _, _, cx| page.install(&id, cx)))
                    .into_any_element(),
                    RowState::Installed | RowState::Used => {
                        kit::button(("settings-sheet-delete", i), kit::Kind::Plain, true, p, cx)
                            .font_weight(controls::MEDIUM)
                            .label(tr!("Delete…", "Supprimer…"))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.ask_removal(model.clone(), cx)
                            }))
                            .into_any_element()
                    }
                };
                div()
                    .id(("settings-model-sheet-row", i))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(ROW_GAP))
                    .py(px(ROW_PAD_Y))
                    .px(px(ROW_PAD_X))
                    .rounded(px(6.0))
                    .role(Role::ListItem)
                    .aria_label(m.name.clone())
                    .aria_selected(is_selected)
                    .when(is_selected, |this| {
                        this.bg(controls::native(p).list_selected)
                    })
                    // Le clavier sur la liste, fenêtre active : l'accent,
                    // comme une liste du Mac.
                    .when(emphasized, |this| {
                        this.bg(controls::native(p).list_emphasis)
                            .text_color(on_emphasis)
                    })
                    .when(rule, |this| this.child(Self::row_rule(models::BADGE, p)))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if let Some(Sheet::Models(sheet)) = page.sheet.as_mut() {
                            sheet.selected = Some(pick.clone());
                        }
                        cx.notify();
                    }))
                    .child(models::badge(m, p))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .line_height(px(16.0))
                                            .font_weight(controls::MEDIUM)
                                            .child(m.name.clone()),
                                    )
                                    .when(m.active, |this| {
                                        this.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(3.0))
                                                .text_size(px(12.0))
                                                .line_height(px(16.0))
                                                .font_weight(controls::MEDIUM)
                                                .child(
                                                    Icon::new(IconName::Check).with_size(px(11.0)),
                                                )
                                                .child(if m.system {
                                                    tr!("In use", "Utilisée")
                                                } else {
                                                    tr!("In use", "Utilisé")
                                                }),
                                        )
                                    }),
                            )
                            .when(!detail.is_empty(), |this| {
                                this.child(
                                    div()
                                        .text_size(px(12.0))
                                        .line_height(px(15.0))
                                        .text_color(if emphasized {
                                            on_emphasis
                                        } else {
                                            p.muted()
                                        })
                                        .whitespace_nowrap()
                                        .child(detail),
                                )
                            })
                            // Les jauges de la table, comme la feuille du Mac.
                            .when_some(
                                models::Score::of(&m.id).filter(|_| !m.system),
                                |this, score| this.child(models::gauges(score, p)),
                            )
                            .when(!m.summary.is_empty(), |this| {
                                this.child(
                                    div()
                                        .text_size(px(12.0))
                                        .line_height(px(15.0))
                                        .text_color(if emphasized {
                                            on_emphasis
                                        } else {
                                            p.muted()
                                        })
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(m.summary.clone()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_end()
                            .w(px(76.0))
                            .text_size(px(13.0))
                            .font_features(kit::tabular())
                            .child(models::shown_size(m)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(8.0))
                            .w(px(180.0))
                            .child(action),
                    )
                    .into_any_element()
            })
            .collect();
        let chosen = selected
            .as_ref()
            .and_then(|id| all.iter().find(|m| &m.id == id))
            .map_or_else(String::new, |m| {
                tr!(en = "Selected model: {}", fr = "Choisi : {}", m.name)
            });
        let filters = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(14.0))
            .pt(px(16.0))
            .child(Self::search_field(
                p,
                &search,
                150.0,
                tr!("Search for a model", "Rechercher un modèle"),
            ))
            .child(self.filter(
                "settings-sheet-developer",
                tr!("Developer", "Éditeur"),
                developers,
                dev,
                |page, v| {
                    if let Some(Sheet::Models(s)) = page.sheet.as_mut() {
                        s.developer = v;
                    }
                },
                p,
                window,
                cx,
            ))
            .child(self.filter(
                "settings-sheet-language",
                tr!("Language", "Langue"),
                languages,
                lang,
                |page, v| {
                    if let Some(Sheet::Models(s)) = page.sheet.as_mut() {
                        s.language = v;
                    }
                },
                p,
                window,
                cx,
            ))
            .child(self.filter(
                "settings-sheet-status",
                tr!("Status", "État"),
                statuses,
                status,
                |page, v| {
                    if let Some(Sheet::Models(s)) = page.sheet.as_mut() {
                        s.status = v;
                    }
                },
                p,
                window,
                cx,
            ));
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(Self::sheet_header(
                p,
                tr!("Model library", "Bibliothèque des modèles"),
                tr!(
                    "All dictation models: download the ones you like, then choose the one that will write.",
                    "Tous les modèles de dictée : téléchargez ceux qui vous intéressent, puis choisissez celui qui écrira."
                ),
            ))
            .child(filters)
            .child(self.sheet_list(&focus, rows, tr!("No model matches these filters.", "Aucun modèle ne correspond à ces filtres."), true, p, cx))
            .child(Self::status_line(self.table_error().map(|e| (e.to_string(), true)), p))
            // Rien à choisir : sans le moteur, la dictée n'existe pas encore ;
            // avec lui, Parakeet est le seul modèle, utilisé dès qu'il est là.
            .child(Self::sheet_footer(p, chosen, false, Some(self.dictation_use_why()), cx))
            .into_any_element()
    }
}

impl SettingsPage {
    /// Pourquoi « Utiliser » reste grisé dans la bibliothèque de la dictée.
    fn dictation_use_why(&self) -> &'static str {
        if self.dictation_live() {
            tr!(
                "The only dictation model here: it is used as soon as it is installed.",
                "Le seul modèle de dictée ici : il est utilisé dès qu'il est installé."
            )
        } else {
            super::not_yet_available()
        }
    }
}

/// L'éditeur d'un modèle, en toutes lettres (le filtre « Éditeur »).
pub fn developer(m: &VoiceModel) -> String {
    match models::maker(m) {
        models::Maker::Logo("apple") => "Apple".into(),
        models::Maker::Logo("nvidia") => "NVIDIA".into(),
        models::Maker::Logo("openai") => "OpenAI".into(),
        models::Maker::Logo("mistral") => "Mistral".into(),
        models::Maker::Logo("qwen") => "Qwen".into(),
        models::Maker::Logo("cohere") => "Cohere".into(),
        models::Maker::Initial(i) if i == "E" && m.system => "espeak-ng".into(),
        models::Maker::Initial(i) if i == "F" => "Fermion Research".into(),
        models::Maker::Initial(i) if i == "K" => "hexgrad".into(),
        _ => m.name.split_whitespace().next().unwrap_or("").to_string(),
    }
}
