//! Les boutons de barre dans la barre de titre, en headless (plateforme de
//! test de GPUI, aucune fenêtre réelle).
//!
//! Sous Windows, toute la rangée de `gpui_component::TitleBar` est une zone
//! de déplacement (`WindowControlArea::Drag`) : GPUI répond `HTCAPTION` dès
//! que cette zone est sous la souris, sans qu'un élément au-dessus la
//! bloque. Windows prend alors l'appui pour un déplacement de la fenêtre et
//! le bouton ne reçoit jamais son clic (la roue des réglages ne faisait
//! rien). Un élément de la barre (`kit::in_title_bar`) cache donc ce qui est
//! sous lui.

use std::cell::Cell;
use std::rc::Rc;

use dysflow_app::kit;
use gpui::{
    div, point, px, Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Render,
    StatefulInteractiveElement, Styled, TestAppContext, Window,
};

/// Une zone (comme celle du déplacement) qui note si la souris la survole,
/// et un bouton de barre posé dessus.
struct Probe {
    hovered: Rc<Cell<bool>>,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hovered = Rc::clone(&self.hovered);
        div()
            .id("under")
            .size_full()
            .flex()
            .items_start()
            .on_hover(move |over, _, _| hovered.set(*over))
            .child(
                kit::in_title_bar(kit::glyph_button("settings", "gearshape", false, cx))
                    .debug_selector(|| "gear".to_string()),
            )
    }
}

#[gpui::test]
fn a_bar_button_hides_the_drag_area_under_it(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let hovered = Rc::new(Cell::new(false));
    let probe = Rc::clone(&hovered);
    let (_, cx) = cx.add_window_view(move |_, _| Probe { hovered: probe });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let gear = cx.debug_bounds("gear").expect("le bouton");

    // À côté du bouton, la zone est bien sous la souris…
    cx.simulate_mouse_move(
        point(gear.right() + px(40.), gear.center().y),
        None,
        Modifiers::none(),
    );
    assert!(hovered.get(), "la zone seule est survolée");

    // … sur le bouton, elle ne l'est plus : Windows n'y voit pas de zone de
    // déplacement, et le clic va au bouton.
    cx.simulate_mouse_move(gear.center(), None, Modifiers::none());
    assert!(!hovered.get(), "le bouton cache la zone de déplacement");
}
