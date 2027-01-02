use super::*;

pub(in crate::element) struct HoverButtonInput<'a, 'b> {
    pub(in crate::element) gutter: &'a Gutter<'b>,
    pub(in crate::element) snapshot: &'a EditorSnapshot,
    pub(in crate::element) breakpoint_rows:
        &'a HashMap<DisplayRow, (Anchor, Breakpoint, Option<BreakpointSessionState>)>,
    pub(in crate::element) bookmark_rows: &'a HashSet<DisplayRow>,
    pub(in crate::element) show_bookmarks: bool,
    pub(in crate::element) show_breakpoints: bool,
    pub(in crate::element) breakpoints: &'a mut Vec<AnyElement>,
}

pub(in crate::element) struct HoverButtonLayout {
    pub(in crate::element) bounds: Option<Bounds<Pixels>>,
    pub(in crate::element) line_number_row: Option<MultiBufferRow>,
}

pub(in crate::element) fn prepaint_gutter_hover_button(
    element: &EditorElement,
    input: HoverButtonInput<'_, '_>,
    window: &mut Window,
    cx: &mut App,
) -> HoverButtonLayout {
    let mut bounds = None;
    let mut line_number_row = None;
    if let Some(row) = prepaint_gutter_hover_button_row(
        element,
        GutterHoverInput {
            breakpoint_rows: input.breakpoint_rows,
            bookmark_rows: input.bookmark_rows,
            show_bookmarks: input.show_bookmarks,
            show_breakpoints: input.show_breakpoints,
        },
        cx,
    ) {
        let position = input
            .snapshot
            .display_point_to_anchor(DisplayPoint::new(row, 0), Bias::Right);
        if let Some((hover_button, button_bounds)) =
            element.layout_gutter_hover_button(input.gutter, position, row, window, cx)
        {
            input.breakpoints.push(hover_button);
            bounds = Some(button_bounds);
            line_number_row = Some(MultiBufferRow(
                DisplayPoint::new(row, 0).to_point(input.snapshot).row,
            ));
        }
    }
    HoverButtonLayout {
        bounds,
        line_number_row,
    }
}

pub(in crate::element) fn prepaint_diff_hunk_controls_enabled(
    element: &EditorElement,
    is_read_only: bool,
    cx: &mut App,
) -> bool {
    !is_read_only || element.editor.read(cx).diff_hunk_renderer.is_some()
}

pub(in crate::element) fn prepaint_visible_horizontal_scrollbar(
    scrollbars_layout: Option<&EditorScrollbars>,
) -> bool {
    scrollbars_layout.is_some_and(|scrollbars_layout| {
        scrollbars_layout.visible && scrollbars_layout.horizontal.is_some()
    })
}
