use std::cell::Cell;

use gpui::{Bounds, GlobalElementId, InspectorElementId, LayoutId};

use crate::{bar_is_glass, prelude::*};

/// Read instead of observed, so that a row that is drawn notifies nobody.
#[derive(Default)]
struct InSelectedRow(Cell<bool>);

impl gpui::Global for InSelectedRow {}

/// The colour of keys where they are being laid out. The placeholder colour is too faint to read
/// on the fill of a selected row, and without glass that fill is stronger still.
pub(crate) fn keys_color(cx: &App) -> Color {
    let in_selected_row = cx
        .try_global::<InSelectedRow>()
        .is_some_and(|in_selected_row| in_selected_row.0.get());
    match (
        in_selected_row,
        bar_is_glass(cx),
        cx.theme().appearance().is_light(),
    ) {
        (false, _, _) => Color::Placeholder,
        (true, true, true) => Color::Muted,
        _ => Color::Default,
    }
}

/// The content of a row, whose keys can be read also while the row is selected. `ListItem` does
/// this itself; a row that is drawn by hand has to.
pub fn row_content(selected: bool, content: impl IntoElement) -> AnyElement {
    if selected {
        SelectedRowContent::new(content).into_any_element()
    } else {
        content.into_any_element()
    }
}

/// Takes no part in the layout.
struct SelectedRowContent {
    content: AnyElement,
}

impl SelectedRowContent {
    fn new(content: impl IntoElement) -> Self {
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
