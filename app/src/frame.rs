//! Le cadre de la fenêtre du lecteur, repris de l'app Mac : sa taille et sa
//! place à l'ouverture (`WindowPlacements.swift`), ses marges
//! (`PanelContent.swift`, `ReaderView.swift`), la largeur où l'en-tête
//! passe aux icônes seules, et le fil d'Ariane qui lui sert de titre
//! (`SectionMarkers.swift`). De la géométrie pure : rien ici ne dessine.

use dysflow::reader::view::DocView;
use gpui::{
    point, px, size, Bounds, Pixels, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};

/// La plus petite fenêtre (`ReaderPlacement.minimumSize`).
pub const MIN_SIZE: (f32, f32) = (420.0, 260.0);
/// Le rayon du cadre (`PanelContent.swift:26-31`).
pub const PANEL_RADIUS: f32 = 20.0;
/// Les marges de côté du lecteur (`PanelGeometry.horizontalPadding`).
pub const PANEL_PAD: f32 = 22.0;
/// La marge au-dessus de l'en-tête.
pub const HEADER_TOP: f32 = 18.0;
/// L'espacement de la pile : en-tête, filet, corps, barre
/// (`ReaderView.swift:11`).
pub const STACK_GAP: f32 = 12.0;
/// La marge sous les lignes d'état.
pub const BOTTOM_PAD: f32 = 10.0;

/// La fenêtre à l'ouverture, sans cadre retenu : au plus 760 × 560, et
/// jamais plus de 60 % de l'écran ; centrée, le haut au cinquième de l'écran
/// (`ReaderPlacement.defaultFrame`), en points entiers.
pub fn initial_bounds(display: Bounds<Pixels>) -> Bounds<Pixels> {
    let (dw, dh) = (
        f32::from(display.size.width),
        f32::from(display.size.height),
    );
    let w = 760f32.min(dw * 0.6).floor();
    let h = 560f32.min(dh * 0.6).floor();
    let x = f32::from(display.origin.x) + ((dw - w) / 2.0).floor();
    let y = f32::from(display.origin.y) + (dh * 0.2).floor();
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// Les options de la fenêtre du lecteur : la barre de titre dessinée par
/// l'app (`gpui_component::TitleBar`), les feux du Mac centrés sur la rangée
/// des boutons de l'en-tête, la taille minimale, et le cadre propre à chaque
/// système (transparent sur le Mac, où l'app dessine son rectangle arrondi ;
/// décoré par le client sous Linux). `display` : la partie visible de
/// l'écran ; sans écran connu, 760 × 560.
pub fn window_options(display: Option<Bounds<Pixels>>) -> WindowOptions {
    let mut base = gpui_component::TitleBar::window_options();
    let titlebar = base.titlebar.take().map(|mut t| {
        // 18 de marge, puis la moitié d'une rangée de 32 : 34, moins la
        // moitié des feux (14).
        t.traffic_light_position = Some(point(px(16.), px(27.)));
        t
    });
    let bounds = display
        .map(initial_bounds)
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(760.), px(560.))));
    WindowOptions {
        titlebar,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        window_background: if cfg!(target_os = "macos") {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        },
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        window_decorations: Some(gpui::WindowDecorations::Client),
        ..base
    }
}

/// La place que prennent Réduire, Agrandir et Fermer, quand la barre de
/// titre les dessine (Windows, Linux décoré par le client) : trois cases de
/// la hauteur de la barre de gpui-component.
pub const CAPTION_BUTTONS: f32 = 3.0 * 34.0;

/// La largeur de l'en-tête, pour `header_compact` : la fenêtre moins ses
/// deux marges, et moins les boutons du système quand ils y sont.
pub fn header_width(window_width: f32, caption_buttons: bool) -> f32 {
    let caption = if caption_buttons {
        CAPTION_BUTTONS
    } else {
        0.0
    };
    (window_width - 2.0 * PANEL_PAD - caption).max(0.0)
}

/// Sous cette largeur d'en-tête, les boutons perdent leurs intitulés ; le
/// champ de recherche ouvert en demande 210 de plus
/// (`ReaderHeader.compact`). Une largeur nulle (pas encore mesurée) ne
/// compte pas.
pub fn header_compact(header_width: f32, searching: bool) -> bool {
    header_width > 0.0 && header_width < 660.0 + if searching { 210.0 } else { 0.0 }
}

/// Le titre de l'en-tête : la section lue et ses parents, joints par « ▸ »
/// (`SectionMarkers.breadcrumb`). La section implicite (niveau 0) n'est le
/// parent d'aucun titre. Sans section trouvée, le titre du document.
pub fn breadcrumb(doc: &DocView, section: Option<usize>) -> String {
    let Some(index) = section.and_then(|id| doc.sections.iter().position(|s| s.id == id)) else {
        return doc.title.clone();
    };
    let mut trail = vec![doc.sections[index].title.as_str()];
    let mut level = doc.sections[index].level;
    for s in doc.sections[..index].iter().rev() {
        if s.level < level && s.level > 0 {
            trail.insert(0, &s.title);
            level = s.level;
        }
    }
    trail.join(" ▸ ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dysflow::reader::view::SectionView;

    fn screen(w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(w), px(h)))
    }

    #[test]
    fn initial_bounds_follow_the_mac() {
        let b = initial_bounds(screen(1440., 900.));
        assert_eq!(b.size, size(px(760.), px(540.)));
        assert_eq!(b.origin, point(px(340.), px(180.)));
        let b = initial_bounds(screen(1000., 700.));
        assert_eq!(b.size, size(px(600.), px(420.)));
        assert_eq!(b.origin, point(px(200.), px(140.)));
    }

    #[test]
    fn header_compacts_like_the_mac() {
        assert!(header_compact(659., false));
        assert!(!header_compact(660., false));
        assert!(header_compact(869., true));
        assert!(!header_compact(0., false));
    }

    /// Le document `SECTIONS` de `tests/search_contents.rs`, construit à la
    /// main : « # Premier », « ## Sous-partie », « # Second », derrière la
    /// section implicite du début.
    fn sections() -> DocView {
        let section = |id, level, title: &str| SectionView {
            id,
            level,
            title: title.into(),
            first_sentence: Some(id),
        };
        DocView {
            title: "Le document".into(),
            complete: true,
            sentence_count: 6,
            sections: vec![
                section(0, 0, ""),
                section(1, 1, "Premier"),
                section(2, 2, "Sous-partie"),
                section(3, 1, "Second"),
            ],
            blocks: Vec::new(),
        }
    }

    #[test]
    fn breadcrumb_walks_up_the_levels() {
        let doc = sections();
        assert_eq!(breadcrumb(&doc, Some(2)), "Premier ▸ Sous-partie");
        assert_eq!(breadcrumb(&doc, Some(3)), "Second");
        assert_eq!(breadcrumb(&doc, Some(1)), "Premier");
        assert_eq!(breadcrumb(&doc, None), "Le document");
        assert_eq!(breadcrumb(&doc, Some(99)), "Le document");
    }
}
