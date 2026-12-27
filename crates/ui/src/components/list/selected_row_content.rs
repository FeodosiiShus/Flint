use std::cell::Cell;

use gpui::{Bounds, GlobalElementId, InspectorElementId, LayoutId};

use crate::prelude::*;

/// Read instead of observed, so that a row that is drawn notifies nobody.
#[derive(Default)]
struct InSelectedRow(Cell<bool>);

impl gpui::Global for InSelectedRow {}

/// Whether what is being laid out stands on the fill of a selected row.
pub(crate) fn in_selected_row(cx: &App) -> bool {
    cx.try_global::<InSelectedRow>()
        .is_some_and(|in_selected_row| in_selected_row.0.get())
}

/// Tells the keys inside `content` that they stand on the fill of a selected row, where the
/// placeholder colour is too faint to read. It takes no part in the layout.
pub struct SelectedRowContent {
    content: AnyElement,
}

impl SelectedRowContent {
    pub fn new(content: impl IntoElement) -> Self {
        Self {
            content: content.into_any_element(),
        }
    }
}

impl IntoElement for SelectedRowContent {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for SelectedRowContent {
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
        if !cx.has_global::<InSelectedRow>() {
            cx.set_global(InSelectedRow::default());
        }
        let outside = cx.global::<InSelectedRow>().0.replace(true);
        let layout = self.content.request_layout(window, cx);
        cx.global::<InSelectedRow>().0.set(outside);
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.content.prepaint(window, cx);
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
        self.content.paint(window, cx);
    }
}
