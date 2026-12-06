//! La fenêtre de la pilule : ouverte sans jamais prendre le clavier
//! (`focus: false`), transparente autour de la carte, fixe, en bas de
//! l'écran.
//!
//! - Linux Wayland : une couche `Overlay` ancrée en bas
//!   (`KeyboardInteractivity::None`) ; GNOME, qui n'a pas la couche,
//!   reçoit une fenêtre `PopUp` (le compositeur la place).
//! - Linux X11 et Windows : une fenêtre `PopUp`, centrée en bas de l'écran
//!   principal (GPUI ne dit pas l'écran du pointeur) ; sous Windows, elle ne
//!   s'active pas au clic (`WS_EX_NOACTIVATE`).

use gpui::{
    point, px, App, AppContext, Bounds, Pixels, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions,
};

use crate::dictation::pill::{PillView, BOTTOM, MARGIN, WINDOW};

/// L'espace de la couche Wayland.
pub const NAMESPACE: &str = "dysflow-dictee";

/// La fenêtre dans la zone visible `visible` de l'écran : centrée, la carte
/// à `BOTTOM` du bas (la fenêtre en déborde de sa marge transparente).
pub fn placement(visible: Bounds<Pixels>) -> Bounds<Pixels> {
    let x = visible.origin.x + (visible.size.width - WINDOW.width) / 2.0;
    let y = visible.origin.y + visible.size.height - px(BOTTOM - MARGIN) - WINDOW.height;
    Bounds::new(point(x, y), WINDOW)
}

/// Les options de la pilule, de genre `kind`, dans la zone visible `visible`.
pub fn options(kind: WindowKind, visible: Option<Bounds<Pixels>>) -> WindowOptions {
    let bounds = visible
        .map(placement)
        .unwrap_or_else(|| Bounds::new(point(px(0.0), px(0.0)), WINDOW));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        window_decorations: Some(gpui::WindowDecorations::Client),
        ..Default::default()
    }
}

/// La couche Wayland : au-dessus de tout, ancrée en bas, la carte à
/// `BOTTOM` du bord, sans clavier.
#[cfg(target_os = "linux")]
pub fn layer() -> WindowKind {
    use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
    WindowKind::LayerShell(LayerShellOptions {
        namespace: NAMESPACE.to_string(),
        layer: Layer::Overlay,
        anchor: Anchor::BOTTOM,
        // Haut, droite, bas, gauche.
        margin: Some((px(0.0), px(0.0), px(BOTTOM - MARGIN), px(0.0))),
        keyboard_interactivity: KeyboardInteractivity::None,
        ..Default::default()
    })
}

fn build(_: &mut Window, cx: &mut App) -> gpui::Entity<PillView> {
    cx.new(PillView::new)
}

/// Ouvre la pilule pour ce système (voir l'en-tête du module).
pub fn open(cx: &mut App) -> Result<WindowHandle<PillView>, String> {
    let visible = cx.primary_display().map(|d| d.visible_bounds());
    #[cfg(target_os = "linux")]
    if cx.compositor_name() == "Wayland" {
        match cx.open_window(options(layer(), visible), build) {
            Ok(handle) => return Ok(handle),
            // GNOME : pas de couche, une fenêtre `PopUp`. Sous Wayland, le
            // `PopUp` de GPUI est une fenêtre de premier niveau ordinaire, et
            // `focus` n'y est pas lu : le compositeur peut lui donner le
            // clavier. La spec l'accepte (« non focalisable si le système le
            // permet » ; la pilule part avant tout collage, et rien n'est
            // collé dans ce lot) ; le cas est mesuré sur GNOME en tâche 10.
            // Voir docs/superpowers/specs/2026-11-28-dictee-linux-windows-design.md,
            // section « La pilule » (Ruling 15).
            Err(err)
                if err
                    .downcast_ref::<gpui::layer_shell::LayerShellNotSupportedError>()
                    .is_some() => {}
            Err(err) => return Err(format!("{err:#}")),
        }
    }
    let handle = cx
        .open_window(options(WindowKind::PopUp, visible), build)
        .map_err(|err| format!("{err:#}"))?;
    #[cfg(windows)]
    {
        let forbidden = handle
            .update(cx, |_, window, _| forbid_activation(window))
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        let framed = handle
            .update(cx, |_, window, _| {
                hwnd_of(window).and_then(crate::dictation::system::without_frame)
            })
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        if let Err(err) = framed {
            eprintln!("dysflow: le cadre de la pilule reste ({err})");
        }
        if let Err(err) = forbidden {
            // La pilule s'ouvre quand même : un clic pourrait alors lui
            // donner le clavier.
            eprintln!(
                "{}",
                dysflow::tr!(
                    en = "dysflow: the dictation pill may take the keyboard ({})",
                    fr = "dysflow : la pilule de la dictée peut prendre le clavier ({})",
                    err
                )
            );
        }
    }
    Ok(handle)
}

/// La pilule qui ne s'active jamais (`system::forbid_activation`), juste
/// après son ouverture.
#[cfg(windows)]
fn forbid_activation(window: &Window) -> Result<(), String> {
    hwnd_of(window).and_then(crate::dictation::system::forbid_activation)
}

/// Le `HWND` de la fenêtre.
#[cfg(windows)]
fn hwnd_of(window: &Window) -> Result<isize, String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Ok(win32.hwnd.get()),
        _ => Err("no Win32 window handle".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn the_pill_sits_centered_above_the_bottom_of_the_screen() {
        let visible = Bounds::new(point(px(0.0), px(25.0)), size(px(1440.0), px(875.0)));
        let at = placement(visible);
        assert_eq!(at.size, WINDOW);
        // Centrée : autant de place à gauche qu'à droite.
        assert_eq!(at.origin.x, px((1440.0 - 328.0) / 2.0));
        // La carte (sous sa marge de 14) à 24 du bas de la zone visible.
        let card_bottom = at.origin.y + at.size.height - px(MARGIN);
        assert_eq!(
            visible.origin.y + visible.size.height - card_bottom,
            px(BOTTOM)
        );
    }

    #[test]
    fn the_pill_window_never_takes_the_keyboard() {
        let o = options(WindowKind::PopUp, None);
        assert!(!o.focus, "focus: false");
        assert!(o.show && !o.is_movable && !o.is_resizable && !o.is_minimizable);
        assert!(o.titlebar.is_none());
        assert_eq!(o.window_background, WindowBackgroundAppearance::Transparent);
        assert!(matches!(o.window_bounds, Some(WindowBounds::Windowed(b)) if b.size == WINDOW));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_wayland_layer_has_no_keyboard() {
        use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer};
        let WindowKind::LayerShell(o) = layer() else {
            panic!("une couche");
        };
        assert_eq!(o.namespace, NAMESPACE);
        assert_eq!(o.layer, Layer::Overlay);
        assert_eq!(o.anchor, Anchor::BOTTOM);
        assert_eq!(o.keyboard_interactivity, KeyboardInteractivity::None);
        assert_eq!(
            o.margin,
            Some((px(0.0), px(0.0), px(BOTTOM - MARGIN), px(0.0)))
        );
    }
}
