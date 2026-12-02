//! La frise de la barre de lecture, reprise du lecteur Mac (`Timeline`,
//! `SeekableTimeline`, `PlayerBar.swift:13-39`, `BarControls.swift:180-205`) :
//! sur une cible de 20 de haut, une capsule de 6 (la part à lire), la part
//! lue par-dessus, à la couleur du trait sous la ligne lue, et les repères de
//! section, de petites encoches à la couleur de la page. Pas de pouce : un
//! clic, ou un glisser, mène à la phrase sous le pointeur, au relâchement.
//!
//! Le même élément, avec un pouce, fait le curseur du volume
//! (`VolumeSlider`, `BarControls.swift:300-360`).
//!
//! La frise ne prend jamais le focus : les touches restent à la lecture.
//! Le curseur du volume, lui, se règle aussi au clavier : c'est la vue qui
//! le porte qui tient son focus, la frise n'en peint que l'anneau autour
//! du pouce (`focused`).

use std::rc::Rc;

use dysflow::reader::view::DocView;
use gpui::{
    fill, point, px, relative, size, App, Bounds, CursorStyle, DispatchPhase, Element, ElementId,
    Entity, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Style, Window,
};

use crate::theme;

/// La hauteur de la cible : plus haute que le trait, facile à viser.
pub const HEIGHT: f32 = 20.0;
/// L'épaisseur du trait.
pub const TRACK: f32 = 6.0;
/// La largeur d'un repère de section.
pub const MARK: f32 = 2.0;
/// L'anneau du focus autour du pouce : son trait, et l'écart au pouce.
const RING: f32 = 2.0;
const RING_GAP: f32 = 1.0;

/// Les repères de section, en part de la frise : la première phrase de
/// chaque section qui en a une, sur le nombre de phrases
/// (`SectionMarkers.swift:7-10`).
pub fn section_marks(doc: &DocView) -> Vec<f32> {
    let total = doc.sentence_count.max(1) as f32;
    doc.sections
        .iter()
        .filter_map(|s| s.first_sentence.map(|first| first as f32 / total))
        .collect()
}

/// Où se peint la frise, sur une largeur donnée.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineGeometry {
    /// La largeur de la part lue.
    pub played: f32,
    /// Le bord gauche de chaque repère, de `MARK` de large, centré sur sa
    /// position.
    pub marks: Vec<f32>,
}

/// La part lue (bornée à 0…1, 0 si elle n'a pas de sens) et la place des
/// repères.
pub fn timeline_geometry(width: f32, progress: f32, marks: &[f32]) -> TimelineGeometry {
    TimelineGeometry {
        played: width * clamped(progress),
        marks: marks
            .iter()
            .map(|&m| width * if m.is_finite() { m } else { 0.0 } - MARK / 2.0)
            .collect(),
    }
}

/// La part de la frise sous le pointeur, bornée à 0…1 ; 0 sans largeur.
pub fn fraction(x: f32, width: f32) -> f32 {
    if width <= 0.0 || !width.is_finite() || !x.is_finite() {
        return 0.0;
    }
    (x / width).clamp(0.0, 1.0)
}

fn clamped(p: f32) -> f32 {
    if p.is_finite() {
        p.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

type Gesture = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// La frise : un élément qui peint le trait, la part lue et les repères, et
/// suit le pointeur pendant un glisser.
pub struct Timeline {
    id: ElementId,
    progress: f32,
    marks: Vec<f32>,
    enabled: bool,
    knob: Option<f32>,
    focused: bool,
    on_change: Option<Gesture>,
    on_seek: Option<Gesture>,
}

impl Timeline {
    /// `id` garde l'état du geste d'une image à l'autre.
    pub fn new(id: impl Into<ElementId>, progress: f32) -> Self {
        Timeline {
            id: id.into(),
            progress,
            marks: Vec::new(),
            enabled: true,
            knob: None,
            focused: false,
            on_change: None,
            on_seek: None,
        }
    }

    /// Les repères de section (`section_marks`).
    pub fn marks(mut self, marks: Vec<f32>) -> Self {
        self.marks = marks;
        self
    }

    /// Désactivée : peinte, mais sourde au pointeur.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Un pouce rond de ce diamètre au bout de la part lue (le volume).
    pub fn knob(mut self, diameter: f32) -> Self {
        self.knob = Some(diameter);
        self
    }

    /// Focalisé au clavier : l'anneau du focus autour du pouce.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Pendant le geste, à chaque nouvelle part sous le pointeur.
    pub fn on_change(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Au relâchement d'un clic ou d'un glisser.
    pub fn on_seek(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_seek = Some(Rc::new(f));
        self
    }
}

/// Ce que la frise garde entre deux images.
pub struct Prepaint {
    hitbox: Hitbox,
    /// La part sous le pointeur pendant un geste.
    drag: Entity<Option<f32>>,
}

fn capsule(x: f32, y: f32, width: f32, height: f32, radius: f32) -> gpui::PaintQuad {
    let bounds = Bounds {
        origin: point(px(x), px(y)),
        size: size(px(width.max(0.0)), px(height)),
    };
    fill(bounds, gpui::transparent_black()).corner_radii(px(radius))
}

impl Element for Timeline {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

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
        style.size.height = px(HEIGHT).into();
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
    ) -> Prepaint {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let drag = window.use_keyed_state(self.id.clone(), cx, |_, _| None);
        Prepaint { hitbox, drag }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        state: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let p = theme::colors(cx);
        let left = f32::from(bounds.origin.x);
        let width = f32::from(bounds.size.width);
        let middle = f32::from(bounds.origin.y) + f32::from(bounds.size.height) / 2.0;
        let top = middle - TRACK / 2.0;
        // Pendant le geste, la part lue suit le pointeur.
        let shown = state.drag.read(cx).unwrap_or(self.progress);
        let g = timeline_geometry(width, shown, &self.marks);
        let radius = TRACK / 2.0;
        window.paint_quad(capsule(left, top, width, TRACK, radius).background(p.track()));
        window.paint_quad(capsule(left, top, g.played, TRACK, radius).background(p.line()));
        for x in &g.marks {
            window.paint_quad(
                capsule(left + x, top, MARK, TRACK, MARK / 2.0).background(p.background()),
            );
        }
        if let Some(d) = self.knob {
            let x = (g.played - d / 2.0).min(width - d).max(0.0);
            window.paint_quad(
                capsule(left + x, middle - d / 2.0, d, d, d / 2.0).background(p.line()),
            );
            if self.focused {
                let ring = d + 2.0 * (RING_GAP + RING);
                let o = RING_GAP + RING;
                window.paint_quad(
                    capsule(left + x - o, middle - ring / 2.0, ring, ring, ring / 2.0)
                        .border_widths(px(RING))
                        .border_color(p.focus()),
                );
            }
        }

        if !self.enabled {
            return;
        }
        window.set_cursor_style(CursorStyle::PointingHand, &state.hitbox);
        let at = move |position: gpui::Point<Pixels>| fraction(f32::from(position.x) - left, width);

        let hitbox = state.hitbox.clone();
        let drag = state.drag.clone();
        let change = self.on_change.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || event.button != MouseButton::Left
                || !hitbox.is_hovered(window)
            {
                return;
            }
            let f = at(event.position);
            set(&drag, Some(f), cx);
            if let Some(change) = &change {
                change(f, window, cx);
            }
        });

        let drag = state.drag.clone();
        let change = self.on_change.clone();
        let seek = self.on_seek.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            let Some(held) = *drag.read(cx) else {
                return;
            };
            if phase != DispatchPhase::Bubble {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                // Relâché hors de la fenêtre : le geste finit où il était.
                set(&drag, None, cx);
                if let Some(seek) = &seek {
                    seek(held, window, cx);
                }
                return;
            }
            let f = at(event.position);
            if f != held {
                set(&drag, Some(f), cx);
                if let Some(change) = &change {
                    change(f, window, cx);
                }
            }
        });

        let drag = state.drag.clone();
        let seek = self.on_seek.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || event.button != MouseButton::Left
                || drag.read(cx).is_none()
            {
                return;
            }
            set(&drag, None, cx);
            if let Some(seek) = &seek {
                seek(at(event.position), window, cx);
            }
        });
    }
}

/// Le geste change : la vue qui porte la frise se redessine.
fn set(drag: &Entity<Option<f32>>, value: Option<f32>, cx: &mut App) {
    drag.update(cx, |d, cx| {
        *d = value;
        cx.notify();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn geometry() {
        let g = timeline_geometry(200.0, 0.25, &[0.0, 0.5]);
        assert_eq!(g.played, 50.0);
        assert_eq!(g.marks, [-1.0, 99.0]);
        assert_eq!(timeline_geometry(200.0, f32::NAN, &[]).played, 0.0);
        assert_eq!(fraction(250.0, 200.0), 1.0);
        assert_eq!(fraction(10.0, 0.0), 0.0);
    }

    #[test]
    fn geometry_bounds_progress_and_marks() {
        assert_eq!(timeline_geometry(200.0, 2.0, &[]).played, 200.0);
        assert_eq!(timeline_geometry(200.0, -1.0, &[]).played, 0.0);
        assert_eq!(timeline_geometry(200.0, 0.0, &[f32::NAN]).marks, [-1.0]);
        assert_eq!(fraction(-5.0, 200.0), 0.0);
        assert_eq!(fraction(50.0, 200.0), 0.25);
    }

    /// Le document `SECTIONS` de `tests/search_contents.rs`, lu par le vrai
    /// lecteur : la section implicite du début n'a pas de phrase (le texte
    /// commence par un titre), elle n'a donc pas de repère. Le brief
    /// attendait `[0.0, 0.4, 0.6]` sur 5 phrases ; le cœur compte aussi les
    /// titres (lus à voix haute), d'où 8 phrases et `[0, 3/8, 5/8]`.
    #[test]
    fn section_marks_of_the_real_document() {
        const SECTIONS: &str = "# Premier\n\nUne phrase. Deux phrases.\n\n## Sous-partie\n\nTrois.\n\n# Second\n\nQuatre. Cinq.";
        let mut reader = dysflow::reader::build::silent_reader();
        reader.open_text(SECTIONS, "test", Instant::now());
        let doc = dysflow::reader::view::document(&reader);
        // Les titres se lisent : 8 phrases, dont les trois titres.
        assert_eq!(doc.sentence_count, 8);
        assert_eq!(section_marks(&doc), [0.0, 0.375, 0.625]);
    }

    #[test]
    fn section_marks_without_sentences() {
        assert!(section_marks(&DocView::default()).is_empty());
    }
}
