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
        // L'app_id de Wayland (la classe sous X11) : le `StartupWMClass` de
        // l'entrée du bureau, qui relie la fenêtre à son icône.
        app_id: Some(crate::hotkey::portal::APP_ID.to_string()),
        ..base
    }
}

/// Les options de la fenêtre des réglages (`ReglagesView`, sa fenêtre à
/// elle) : 880 × 640 à l'ouverture, 860 × 520 au moins, centrée sur
/// l'écran ; sur le Mac, la barre de titre transparente, son titre caché, le
/// bouton Fermer seul (`prepare_settings_window` masque les deux autres) ;
/// ailleurs, la barre de gpui-component (`SettingsWindow`), décorée par le
/// client sous Linux. Opaque partout : la page se peint jusqu'aux bords.
pub fn settings_window_options(display: Option<Bounds<Pixels>>, title: &str) -> WindowOptions {
    use crate::settings::{WINDOW_MIN, WINDOW_SIZE};
    let mut base = gpui_component::TitleBar::window_options();
    let titlebar = base.titlebar.take().map(|mut t| {
        t.title = Some(title.to_string().into());
        // Les feux du Mac à leur place par défaut.
        t.traffic_light_position = None;
        t
    });
    let (w, h) = WINDOW_SIZE;
    let bounds = match display {
        Some(d) => {
            let (dw, dh) = (f32::from(d.size.width), f32::from(d.size.height));
            let (w, h) = (w.min(dw), h.min(dh));
            Bounds::new(
                point(
                    px(f32::from(d.origin.x) + ((dw - w) / 2.0).floor()),
                    px(f32::from(d.origin.y) + ((dh - h) / 3.0).floor()),
                ),
                size(px(w), px(h)),
            )
        }
        None => Bounds::new(point(px(0.), px(0.)), size(px(w), px(h))),
    };
    WindowOptions {
        titlebar,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(WINDOW_MIN.0), px(WINDOW_MIN.1))),
        is_minimizable: false,
        // Sur le Mac, AppKit déplace la fenêtre par sa barre de titre : rien
        // n'y est dessiné par l'app.
        app_owns_titlebar_drag: !cfg!(target_os = "macos"),
        window_background: WindowBackgroundAppearance::Opaque,
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        window_decorations: Some(gpui::WindowDecorations::Client),
        // L'app_id de Wayland (la classe sous X11) : le `StartupWMClass` de
        // l'entrée du bureau, qui relie la fenêtre à son icône.
        app_id: Some(crate::hotkey::portal::APP_ID.to_string()),
        ..base
    }
}

/// La fenêtre des réglages vient de s'ouvrir : sur le Mac, Réduire et
/// Agrandir se masquent, comme dans l'app Mac (seul Fermer reste).
pub fn prepare_settings_window(window: &mut gpui::Window) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSView, NSWindowButton};
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = HasWindowHandle::window_handle(&*window) else {
            return;
        };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return;
        };
        // SAFETY : le pointeur est la vue de contenu de la fenêtre, vivante
        // tant que la fenêtre l'est ; on ne fait que la lire sur le fil
        // principal (celui où GPUI rend la fenêtre).
        let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
        if let Some(ns_window) = view.window() {
            for button in [
                NSWindowButton::MiniaturizeButton,
                NSWindowButton::ZoomButton,
            ] {
                if let Some(button) = ns_window.standardWindowButton(button) {
                    button.setHidden(true);
                }
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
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
