use std::{cell::RefCell, rc::Rc};

use super::{ActiveTooltip, InteractiveElementState, clear_active_tooltip_if_not_hoverable};
use crate::{App, Bounds, EntityId, Pixels, TooltipId, Window};

pub(crate) fn press(
    active_tooltip: &Rc<RefCell<Option<ActiveTooltip>>>,
    tooltip_id: Option<TooltipId>,
    window: &Window,
    owner_view: EntityId,
    cx: &mut App,
) {
    if tooltip_id.is_some_and(|tooltip_id| tooltip_id.is_hovered(window)) {
        return;
    }
    let waiting = matches!(
        active_tooltip.borrow().as_ref(),
        Some(ActiveTooltip::WaitingForShow { .. })
    );
    if waiting {
        active_tooltip.borrow_mut().take();
    } else {
        clear_active_tooltip_if_not_hoverable(active_tooltip, owner_view, cx);
    }
}

pub(crate) fn clear_outside(
    element_state: &InteractiveElementState,
    bounds: Bounds<Pixels>,
    window: &Window,
) {
    let Some(active_tooltip) = element_state.active_tooltip.as_ref() else {
        return;
    };
    if element_state
        .long_press_tooltip_active
        .as_ref()
        .is_some_and(|active| active.get())
    {
        return;
    }
    if bounds.contains(&window.mouse_position()) {
        return;
    }
    let clear = matches!(
        active_tooltip.borrow().as_ref(),
        Some(ActiveTooltip::WaitingForShow { .. })
            | Some(ActiveTooltip::Visible {
                is_hoverable: false,
                ..
            })
    );
    if clear {
        active_tooltip.borrow_mut().take();
    }
}
