use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::{Hitbox, MouseMoveEvent, MouseUpEvent, Window};

#[derive(Clone, Default)]
pub(super) struct PaneAxisState {
    pub(super) dragged_handle: Rc<RefCell<Option<usize>>>,
    pub(super) hovered: Rc<Cell<bool>>,
}

pub(super) fn track_pointer_changes(
    hovered_handles: Vec<Hitbox>,
    hovered_state: Rc<Cell<bool>>,
    dragged_handle: Rc<RefCell<Option<usize>>>,
    window: &mut Window,
) {
    let hovered = hovered_handles
        .iter()
        .any(|hitbox| hitbox.is_hovered(window));
    hovered_state.set(hovered);
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _cx| {
        if phase.bubble() {
            let hovered = hovered_handles
                .iter()
                .any(|hitbox| hitbox.is_hovered(window));
            if hovered != hovered_state.get() {
                hovered_state.set(hovered);
                window.refresh();
            }
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _cx| {
        if phase.bubble() && dragged_handle.replace(None).is_some() {
            window.refresh();
        }
    });
}
