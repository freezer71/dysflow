//! L'édition du texte lu (e) : le champ multiligne de gpui-component, à la
//! police et à la taille de lecture, et sous lui la barre « Modification du
//! texte » (Échap valide, Annuler, Terminé).
//!
//! Comme l'app Mac (`PanelController.beginEditing` / `finishEditing`) :
//! ouvrir l'éditeur met la lecture en pause ; Échap, ⌘↩ ou « Terminé »
//! valident : le texte modifié remplace le document, sous la même source,
//! et la voix reprend à la même phrase (la dernière si le texte a raccourci),
//! puis repart si elle lisait. Un texte inchangé ne recharge rien.
//! « Annuler » oublie les modifications. Un texte vidé ne ferme rien : le
//! document est gardé, comme dans l'app Mac, et la barre d'état le dit.
//! Tab et Maj+Tab indentent et désindentent dans le texte (⌘] / Ctrl+]
//! aussi). F6 passe du texte à la barre : « Annuler », puis Tab ou Maj+Tab
//! vers « Terminé » ; Entrée ou Espace pressent le bouton ; F6 ou Échap
//! reviennent au texte, sans valider.
//!
//! Le texte à modifier vient du fil du lecteur (`editable_markdown`) par
//! une question posée sur l'exécuteur d'arrière-plan (voir
//! `MainWindow::begin_editing`) ; la validation n'attend rien : elle met en
//! file l'ouverture, puis la reprise.

use std::sync::Arc;
use std::time::Instant;

use dysflow::reader::command::Command;
use dysflow::reader::editable::{editable_markdown, editable_source, resume_sentence};
use dysflow::reader::handle::Request;
use gpui::{
    div, prelude::*, px, App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    SharedString, Window,
};
use gpui_component::input::{Enter, Escape, InputEvent, Textarea, TextareaState};
use gpui_component::{Icon, Sizable};

use crate::session::Session;
use crate::{kit, reading, theme};

/// Le texte à modifier, la source sous laquelle il se rouvrira, et la
/// révision du document dont il vient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub markdown: String,
    pub source: String,
    /// `Reader::revision()` au moment où le texte a été pris : celle du
    /// document modifié, même si l'instantané de l'interface est en retard
    /// (un collage juste avant `e`).
    pub revision: u64,
}

/// Demande au fil du lecteur le texte à modifier. BLOQUE jusqu'à sa réponse
/// (5 s au plus) : jamais depuis le fil de l'interface. `None` sans document
/// ou sans réponse.
pub fn ask_draft(session: &Session) -> Option<Draft> {
    session
        .ask(|reader| {
            let markdown = editable_markdown(reader)?;
            let source = editable_source(reader).unwrap_or_else(|| "edit".to_string());
            Some(Draft {
                markdown,
                source,
                revision: reader.revision(),
            })
        })
        .flatten()
}

/// Remet la voix en route si elle est à l'arrêt (la requête « jouer si à
/// l'arrêt » de la reprise après modification), jamais un `TogglePlay` à
/// l'aveugle : relancée entre-temps (le bouton de la barre), la voix
/// s'arrêterait au lieu de reprendre. Ne bloque pas.
pub fn play_if_paused(session: &Session) {
    session.send(Request::Ask(Box::new(|reader| {
        if !dysflow::reader::view::snapshot(reader).playing {
            reader.apply(Command::TogglePlay, Instant::now());
        }
    })));
}

/// Ce qu'a fait la validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Rien n'a changé : rien ne se recharge.
    Unchanged,
    /// Le texte vidé : le document est gardé, rien ne se recharge.
    KeptEmpty,
    /// Le texte modifié remplace le document.
    Reopened,
}

/// Applique une modification : `draft` remplace `origin` sous `source`.
/// Rien ne bloque : l'ouverture part dans la file du lecteur, puis, dans la
/// même file (elle s'applique donc au nouveau document), la reprise à
/// `resume_sentence(previous, phrases du nouveau texte)` et la voix remise
/// en route si `play`.
pub fn apply(
    session: &Session,
    origin: &str,
    draft: &str,
    source: &str,
    previous: usize,
    play: bool,
) -> Outcome {
    let empty = draft.trim().is_empty();
    if draft == origin || empty {
        if play {
            play_if_paused(session);
        }
        return if draft == origin {
            Outcome::Unchanged
        } else {
            Outcome::KeptEmpty
        };
    }
    session.send(Request::OpenText {
        markdown: draft.to_string(),
        source: source.to_string(),
    });
    session.send(Request::Ask(Box::new(move |reader| {
        let count = reader.session().map_or(0, |app| app.doc().sentences.len());
        let now = Instant::now();
        if let Some(sentence) = resume_sentence(previous, count) {
            reader.apply(Command::SeekTo(sentence), now);
        }
        let playing = dysflow::reader::view::snapshot(reader).playing;
        if play != playing {
            let command = if play {
                Command::TogglePlay
            } else {
                Command::Pause
            };
            reader.apply(command, now);
        }
    })));
    Outcome::Reopened
}

/// Ce que l'éditeur demande à la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorEvent {
    /// Échap, ⌘↩ ou « Terminé » : la modification s'applique.
    Done,
    /// « Annuler » : la modification s'oublie.
    Cancel,
}

/// La police de lecture, reprise dans le champ.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorFont {
    pub family: SharedString,
    pub size: f32,
    pub line_height: f32,
}

pub struct TextEditor {
    session: Arc<Session>,
    input: Entity<TextareaState>,
    /// Le texte tel qu'il était à l'ouverture de l'éditeur.
    origin: String,
    source: String,
    /// La révision du document modifié : un autre document arrivé entre-temps
    /// rend la modification caduque.
    revision: u64,
    /// La voix lisait à l'ouverture de l'éditeur : elle repartira.
    resume: bool,
    font: EditorFont,
    /// Les boutons « Annuler » et « Terminé », atteints au clavier : Tab
    /// quitte le texte pour « Annuler », puis « Terminé », puis revient.
    cancel_focus: FocusHandle,
    done_focus: FocusHandle,
    _input: gpui::Subscription,
}

impl EventEmitter<EditorEvent> for TextEditor {}

impl TextEditor {
    pub fn new(session: Arc<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, |_, _, event, _, cx| {
            // ⌘↩ (Ctrl+↩ ailleurs) valide, comme dans l'app Mac ; Entrée seule
            // va à la ligne.
            if let InputEvent::PressEnter {
                secondary: true, ..
            } = event
            {
                cx.emit(EditorEvent::Done);
            }
        });
        TextEditor {
            session,
            input,
            origin: String::new(),
            source: String::new(),
            revision: 0,
            resume: false,
            font: EditorFont {
                family: "Literata".into(),
                size: 20.0,
                line_height: 32.0,
            },
            cancel_focus: cx.focus_handle(),
            done_focus: cx.focus_handle(),
            _input: subscription,
        }
    }

    /// Prépare l'éditeur sur `draft` et lui donne le focus, curseur au début.
    /// La révision suivie est celle du texte (`Draft::revision`).
    pub fn begin(
        &mut self,
        draft: Draft,
        resume: bool,
        font: EditorFont,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.origin = draft.markdown;
        self.source = draft.source;
        self.revision = draft.revision;
        self.resume = resume;
        self.font = font;
        let text = self.origin.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.set_selected_range(0..0, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// La révision du document en cours de modification.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Le texte tel qu'il est écrit.
    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Remplace le texte écrit (les essais, comme `draft` dans ceux de l'app
    /// Mac).
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// La source sous laquelle le texte se rouvrira.
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// Le focus du bouton « Annuler ».
    pub fn cancel_focus(&self) -> &FocusHandle {
        &self.cancel_focus
    }

    /// Le focus du bouton « Terminé ».
    pub fn done_focus(&self) -> &FocusHandle {
        &self.done_focus
    }

    /// Le focus est dans l'éditeur : le texte ou un bouton de sa barre.
    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle(cx).is_focused(window)
            || self.cancel_focus.is_focused(window)
            || self.done_focus.is_focused(window)
    }

    /// Un bouton de la barre a le focus.
    fn on_bar(&self, window: &Window) -> bool {
        self.cancel_focus.is_focused(window) || self.done_focus.is_focused(window)
    }

    /// Les touches de la barre de l'éditeur (F6, puis Tab, Maj+Tab, Échap
    /// sur ses boutons). `true` si la touche est prise.
    fn bar_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let on_bar = self.on_bar(window);
        match key {
            // F6 : du texte à « Annuler », d'un bouton au texte.
            "f6" if on_bar => self.focus(window, cx),
            "f6" if self.focus_handle(cx).is_focused(window) => self.cancel_focus.focus(window, cx),
            // Tab, Maj+Tab : d'un bouton à l'autre (ils ne sont que deux).
            "tab" if self.cancel_focus.is_focused(window) => self.done_focus.focus(window, cx),
            "tab" if self.done_focus.is_focused(window) => self.cancel_focus.focus(window, cx),
            // Échap sur un bouton : retour au texte, sans valider.
            "escape" if on_bar => self.focus(window, cx),
            _ => return false,
        }
        true
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Valide : le texte écrit remplace le document, reprise à `previous`.
    /// `resume` faux : la voix reste en pause.
    pub fn finish(&mut self, previous: usize, resume: bool, cx: &mut Context<Self>) -> Outcome {
        let draft = self.text(cx);
        let outcome = apply(
            &self.session,
            &self.origin,
            &draft,
            &self.source,
            previous,
            resume && self.resume,
        );
        self.resume = false;
        outcome
    }

    /// Annule : rien ne change, la voix repart si elle lisait.
    pub fn cancel(&mut self) {
        if self.resume {
            play_if_paused(&self.session);
        }
        self.resume = false;
    }
}

/// La marge du champ (`TextEditingView.swift`) : elle aligne son texte sur
/// celui de la lecture.
const FIELD_PAD: f32 = 8.0;
/// Le bord du champ, depuis celui du lecteur.
const EDGE: f32 = 22.0;

impl Render for TextEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::colors(cx);
        use dysflow::tr;
        let font = self.font.clone();
        let keycap = |label: &'static str| kit::keycap(p, label.into());
        div()
            .id("editor")
            .debug_selector(|| "editor".to_string())
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            // Le cadre est celui du texte : la colonne de `reading::column`,
            // sur la largeur de l'éditeur à chaque mise en page (jamais celle
            // de la dernière image de la lecture, qui n'est plus peinte). La
            // marge et la largeur la plus grande de la colonne, élargies de
            // celle du champ.
            // Le champ du Mac va d'une marge du lecteur à l'autre (22,
            // `PanelGeometry.horizontalPadding`), juste sous le filet.
            .px(px(EDGE))
            .bg(p.background())
            // Échap : le champ le laisse passer, l'éditeur le prend et valide
            // (« la saisie se valide », comme l'app Mac).
            .on_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(EditorEvent::Done)))
            // ⌘↩ : le champ émet `PressEnter` puis laisse passer la touche ;
            // non arrêtée, la plateforme la taperait ensuite comme du texte.
            // Entrée seule ne remonte pas : le champ y va à la ligne.
            .on_action(cx.listener(|_, _: &Enter, _, _| {}))
            // F6 (du texte à la barre et retour), Tab et Maj+Tab entre ses
            // boutons, Échap sur un bouton (retour au texte). Dans le texte,
            // Tab et Maj+Tab restent au champ, qui indente. Entrée et Espace
            // pressent le bouton focalisé (gpui-component, au relâchement).
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let m = event.keystroke.modifiers;
                if m.control || m.alt || m.platform || m.function {
                    return;
                }
                if this.bar_key(&event.keystroke.key, window, cx) {
                    // Arrêtée : jamais tapée ensuite comme du texte.
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .max_w(px(reading::COLUMN_MAX + 2.0 * (reading::SIDE - EDGE)))
                    .mx_auto()
                    .gap(px(12.0))
                    .child(
                        div()
                            .debug_selector(|| "editor-text".to_string())
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .child(
                                Textarea::new(&self.input)
                                    .h_full()
                                    .w_full()
                                    .bordered(false)
                                    // Les marges internes du champ, les plus
                                    // petites (4 de côté, 0 en haut) : le
                                    // reste vient d'ici, mesuré sur le Mac
                                    // (le texte à 14 du bord du champ, son
                                    // haut à 16,5 ; la ligne de GPUI centre
                                    // l'interligne, le Mac le pose dessous).
                                    .xsmall()
                                    .pl(px(FIELD_PAD + 1.0))
                                    // À droite, le champ garde déjà 10 hors
                                    // du retour à la ligne (`RIGHT_MARGIN`
                                    // de gpui-component) : 4 + 10, les 14 du
                                    // Mac.
                                    .pr(px(0.0))
                                    .pt(px(1.5))
                                    .pb(px(FIELD_PAD))
                                    .rounded(px(8.0))
                                    // En édition, le fond se teinte : on voit
                                    // qu'on écrit.
                                    .bg(p.editing())
                                    .font_family(font.family)
                                    .text_size(px(font.size))
                                    .line_height(px(font.line_height))
                                    .text_color(p.text())
                                    .aria_label(tr!("Text to edit", "Texte à modifier")),
                            ),
                    )
                    .child(
                        self.bar(cx)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(keycap(tr!("Esc", "Échap")))
                                    .child(tr!("confirm", "valider"))
                                    .child(keycap("F6"))
                                    .child(tr!("buttons", "boutons")),
                            )
                            .child(
                                div().debug_selector(|| "editor-cancel".to_string()).child(
                                    kit::button(
                                        "editor-cancel",
                                        kit::Kind::Plain,
                                        true,
                                        crate::theme::colors(cx),
                                        cx,
                                    )
                                    .label(tr!("Cancel", "Annuler"))
                                    .track_focus(&self.cancel_focus)
                                    .tooltip(format!(
                                        "{} ({})",
                                        tr!("Forget the changes", "Oublier les modifications"),
                                        tr!("F6, then Enter", "F6, puis Entrée")
                                    ))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(EditorEvent::Cancel)),
                                    ),
                                ),
                            )
                            .child(
                                div().debug_selector(|| "editor-done".to_string()).child(
                                    kit::button(
                                        "editor-done",
                                        kit::Kind::Primary,
                                        true,
                                        crate::theme::colors(cx),
                                        cx,
                                    )
                                    .label(tr!("Done", "Terminé"))
                                    .track_focus(&self.done_focus)
                                    .tooltip(format!(
                                        "{} ({} {} {})",
                                        tr!("Apply the changes", "Appliquer les modifications"),
                                        tr!("Esc", "Échap"),
                                        tr!("or", "ou"),
                                        crate::inputs::command_label("↩")
                                    ))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(EditorEvent::Done)),
                                    ),
                                ),
                            ),
                    ),
            )
    }
}

impl TextEditor {
    /// La barre sous le texte (`EditingBar`) : en 13, « ✎ Modification du
    /// texte » à `chrome`, puis la place laissée ; les touches et les
    /// boutons suivent.
    fn bar(&self, cx: &App) -> gpui::Div {
        let p = theme::colors(cx);
        use dysflow::tr;
        div()
            .debug_selector(|| "editor-bar".to_string())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .w_full()
            .text_size(px(13.0))
            .text_color(p.chrome())
            // `Label` du Mac : l'icône près de son libellé (le 10 de la
            // rangée, moins la marge de la boîte du dessin).
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.5))
                    .child(
                        // `pencil` du Mac, à la taille du libellé (13 sur 15 dans
                        // l'en-tête, où sa boîte fait 21).
                        Icon::empty()
                            .path(kit::icon_path(kit::EDIT_ICON.name))
                            .with_size(px(kit::EDIT_ICON.width * 13.0 / 15.0))
                            .text_color(p.chrome()),
                    )
                    .child(tr!("Editing the text", "Modification du texte")),
            )
            .child(div().flex_1().min_w(px(8.0)))
    }
}

impl Focusable for TextEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}
