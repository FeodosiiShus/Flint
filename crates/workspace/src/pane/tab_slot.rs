use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Size, Style, Window, px, relative, size,
};

const TAB_SHRUNK_MIN_WIDTH: Pixels = px(120.);

/// The flex item of the tab row. A tab gives way down to 120 px, or to its natural width if
/// that is less. No style says this, so the tab's natural size is asked for while the row is laid
/// out: known only after a frame, the tab would be drawn once at a width it then loses.
pub(super) struct TabSlot {
    tab: AnyElement,
    gives_way: bool,
    /// A name longer than the whole row is then cut off, so that the cross stays in view. Beside
    /// pinned tabs the rest of the row can be a sliver, so there the tab keeps its width and
    /// scrolls.
    has_the_row_to_itself: bool,
}

impl TabSlot {
    pub(super) fn new(tab: impl IntoElement, gives_way: bool, has_the_row_to_itself: bool) -> Self {
        Self {
            tab: tab.into_any_element(),
            gives_way,
            has_the_row_to_itself,
        }
    }
}

impl IntoElement for TabSlot {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for TabSlot {
    /// The natural size.
    type RequestLayoutState = Size<Pixels>;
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
    ) -> (LayoutId, Size<Pixels>) {
        let unbounded = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let natural = self.tab.layout_as_root(unbounded, window, cx);
        let mut style = Style::default();
        style.size.width = natural.width.into();
        style.size.height = natural.height.into();
        if self.gives_way {
            style.min_size.width = natural.width.min(TAB_SHRUNK_MIN_WIDTH).into();
            style.flex_shrink = 1.;
        } else {
            style.min_size.width = px(0.).into();
            style.flex_shrink = 0.;
        }
        if self.has_the_row_to_itself {
            style.max_size.width = relative(1.).into();
        }
        (window.request_layout(style, [], cx), natural)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        natural: &mut Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A tab placed at its natural size is already laid out. Laying every tab out twice
        // costs a sixth of a frame that opens or closes a side.
        if (bounds.size.width - natural.width).abs() >= px(0.5)
            || (bounds.size.height - natural.height).abs() >= px(0.5)
        {
            let space = bounds.size.map(AvailableSpace::Definite);
            self.tab.layout_as_root(space, window, cx);
        }
        self.tab.prepaint_at(bounds.origin, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Size<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.tab.paint(window, cx);
    }
}
