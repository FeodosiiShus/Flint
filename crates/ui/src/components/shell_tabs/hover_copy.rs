use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Position, Style, px, relative,
};

use crate::prelude::*;

/// Where its tab stands, told by a canvas that is laid under the whole tab.
pub(super) type TabBounds = Rc<Cell<Bounds<Pixels>>>;

/// The shortened name of a tab whose cross lies over it. Only the tab under the mouse, or with its
/// menu open, shows it, so only that one builds it: the row would otherwise build and lay out
/// every name twice. The mouse is read while the frame is placed, so the copy is there in the
/// frame that hides the whole name.
pub(super) struct HoverCopy {
    render: Box<dyn Fn(&mut Window, &mut App) -> AnyElement>,
    tab: TabBounds,
    menu_open: bool,
    group: &'static str,
    /// How much of the name's end, or of its start, the cross takes.
    give_way: Pixels,
    at_start: bool,
}

impl HoverCopy {
    pub(super) fn new(
        render: Box<dyn Fn(&mut Window, &mut App) -> AnyElement>,
        tab: TabBounds,
        menu_open: bool,
        group: &'static str,
        (give_way, at_start): (Pixels, bool),
    ) -> Self {
        Self {
            render,
            tab,
            menu_open,
            group,
            give_way,
            at_start,
        }
    }
}

impl IntoElement for HoverCopy {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for HoverCopy {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.position = Position::Absolute;
        style.inset.top = px(0.).into();
        style.inset.bottom = px(0.).into();
        let (left, right) = if self.at_start {
            (self.give_way, px(0.))
        } else {
            (px(0.), self.give_way)
        };
        style.inset.left = left.into();
        style.inset.right = right.into();
        style.min_size.width = relative(0.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if !self.menu_open && !self.tab.get().contains(&window.mouse_position()) {
            return None;
        }
        let mut copy = div()
            .size_full()
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .when(!self.menu_open, |this| this.visible_on_hover(self.group))
            .child((self.render)(window, cx))
            .into_any_element();
        copy.layout_as_root(bounds.size.map(AvailableSpace::Definite), window, cx);
        copy.prepaint_at(bounds.origin, window, cx);
        Some(copy)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        copy: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(copy) = copy {
            copy.paint(window, cx);
        }
    }
}
