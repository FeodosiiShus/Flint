use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Style, Styled, Window, div,
    point, px, relative, size,
};

/// The words of a side's row and `⋯` after them. `⋯` takes room only while a tool window is
/// hidden or the words don't fit, and both are known within the same frame: its own room never
/// changes what this element takes from the row, so it can't come and go by turns.
pub(crate) struct ToolWindowWords {
    words: AnyElement,
    more: AnyElement,
    more_width: Pixels,
    has_hidden: bool,
    /// Set while the row is placed: whether the words don't fit.
    cut: Rc<Cell<bool>>,
    natural_width: Pixels,
    shows_more: bool,
}

impl ToolWindowWords {
    pub(crate) fn new(
        words: impl IntoElement,
        more: impl IntoElement,
        more_width: Pixels,
        has_hidden: bool,
        cut: Rc<Cell<bool>>,
    ) -> Self {
        Self {
            // Placed as a root of its own, the row of words takes the width it is given only
            // from a parent of that width.
            words: div()
                .flex()
                .flex_col()
                .size_full()
                .child(words)
                .into_any_element(),
            more: more.into_any_element(),
            more_width,
            has_hidden,
            cut,
            natural_width: Pixels::ZERO,
            shows_more: false,
        }
    }
}

impl IntoElement for ToolWindowWords {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for ToolWindowWords {
    type RequestLayoutState = ();
    type PrepaintState = ();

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
        let unbounded = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        self.natural_width = self.words.layout_as_root(unbounded, window, cx).width;
        let mut width = self.natural_width;
        if self.has_hidden {
            width += self.more_width;
        }
        let mut style = Style::default();
        style.size.width = width.into();
        style.size.height = relative(1.).into();
        style.min_size.width = self.more_width.into();
        style.flex_shrink = 1.;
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
    ) {
        let room = bounds.size.width;
        let taken = if self.has_hidden {
            self.more_width
        } else {
            Pixels::ZERO
        };
        // Half a pixel is what rounding the layout can take away.
        let cut = self.natural_width + taken > room + px(0.5);
        self.cut.set(cut);
        self.shows_more = self.has_hidden || cut;
        let words_width = if self.shows_more {
            self.natural_width
                .min(room - self.more_width)
                .max(Pixels::ZERO)
        } else {
            room
        };
        let space = size(
            AvailableSpace::Definite(words_width),
            AvailableSpace::Definite(bounds.size.height),
        );
        self.words.layout_as_root(space, window, cx);
        self.words.prepaint_at(bounds.origin, window, cx);
        if self.shows_more {
            let unbounded = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let more = self.more.layout_as_root(unbounded, window, cx);
            let top = (bounds.size.height - more.height) / 2.;
            self.more
                .prepaint_at(bounds.origin + point(words_width, top), window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.words.paint(window, cx);
        if self.shows_more {
            self.more.paint(window, cx);
        }
    }
}
