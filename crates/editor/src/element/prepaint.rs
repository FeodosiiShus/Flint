pub(super) mod layout;
use super::*;
use crate::scroll::Autoscroll;

struct SnapshotUpdate<'a> {
    bounds: Bounds<Pixels>,
    gutter_dimensions: &'a GutterDimensions,
    line_height: Pixels,
    editor_width: Pixels,
    em_advance: Pixels,
    em_layout_width: Pixels,
}

fn prepaint_vertical_scrollbar_width(
    element: &EditorElement,
    settings: &EditorSettings,
    cx: &mut App,
) -> Pixels {
    let scrollbars_shown = settings.scrollbar.show != ShowScrollbar::Never;
    (scrollbars_shown
        && settings.scrollbar.axes.vertical
        && element.editor.read(cx).show_scrollbars.vertical)
        .then_some(element.style.scrollbar_width)
        .unwrap_or_default()
}

fn prepaint_configure_snapshot(
    element: &EditorElement,
    snapshot: EditorSnapshot,
    update: SnapshotUpdate<'_>,
    window: &mut Window,
    cx: &mut App,
) -> EditorSnapshot {
    element.editor.update(cx, |editor, cx| {
        editor.last_bounds = Some(update.bounds);
        editor.gutter_dimensions = *update.gutter_dimensions;
        editor.set_visible_line_count(
            (update.bounds.size.height / update.line_height) as f64,
            window,
            cx,
        );
        editor.set_visible_column_count(f64::from(update.editor_width / update.em_advance));

        if matches!(editor.mode, EditorMode::AutoHeight { .. }) {
            snapshot
        } else {
            let wrap_width = calculate_wrap_width(
                editor.soft_wrap_mode(cx),
                update.editor_width,
                update.em_layout_width,
            );

            if editor.set_wrap_width(wrap_width, cx) {
                editor.snapshot(window, cx)
            } else {
                snapshot
            }
        }
    })
}

struct ScrollInfo {
    scroll_beyond_last_line: ScrollBeyondLastLine,
    max_scroll_top: f64,
}

fn prepaint_scroll_info(
    element: &EditorElement,
    max_row: f64,
    height_in_lines: f64,
    cx: &mut App,
) -> ScrollInfo {
    let scroll_beyond_last_line = element.editor.read(cx).scroll_beyond_last_line(cx);
    let max_scroll_top = match scroll_beyond_last_line {
        ScrollBeyondLastLine::OnePage => max_row,
        ScrollBeyondLastLine::Off => (max_row - height_in_lines + 1.).max(0.),
        ScrollBeyondLastLine::VerticalScrollMargin => {
            let settings = EditorSettings::get_global(cx);
            (max_row - height_in_lines + 1. + settings.vertical_scroll_margin).max(0.)
        }
    };
    ScrollInfo {
        scroll_beyond_last_line,
        max_scroll_top,
    }
}

struct AutoscrollInput {
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    max_scroll_top: f64,
}

struct AutoscrollOutput {
    snapshot: EditorSnapshot,
    autoscroll_request: Option<(Autoscroll, bool)>,
    autoscroll_containing_element: bool,
    needs_horizontal_autoscroll: bool,
}

fn prepaint_autoscroll(
    element: &EditorElement,
    snapshot: EditorSnapshot,
    input: AutoscrollInput,
    window: &mut Window,
    cx: &mut App,
) -> AutoscrollOutput {
    let (autoscroll_request, autoscroll_containing_element, needs_horizontal_autoscroll) =
        element.editor.update(cx, |editor, cx| {
            let autoscroll_request = editor.scroll_manager.take_autoscroll_request();

            let autoscroll_containing_element =
                autoscroll_request.is_some() || editor.has_pending_selection();

            let (needs_horizontal_autoscroll, was_scrolled) = editor.autoscroll_vertically(
                input.bounds,
                input.line_height,
                input.max_scroll_top,
                autoscroll_request,
                window,
                cx,
            );
            if was_scrolled.0 {
                snapshot = editor.snapshot(window, cx);
            }
            (
                autoscroll_request,
                autoscroll_containing_element,
                needs_horizontal_autoscroll.0,
            )
        });
    AutoscrollOutput {
        snapshot,
        autoscroll_request,
        autoscroll_containing_element,
        needs_horizontal_autoscroll,
    }
}

struct DiffHunkHighlightInput<'a> {
    start_row: DisplayRow,
    row_infos: &'a [RowInfo],
    highlighted_rows: &'a mut BTreeMap<DisplayRow, LineHighlight>,
}

fn prepaint_diff_hunk_highlights(
    element: &EditorElement,
    input: DiffHunkHighlightInput<'_>,
    cx: &mut App,
) {
    struct DiffHunkHighlightColors {
        filled_background: Hsla,
        hollow_background: Hsla,
        hollow_border: Hsla,
    }

    let colors = cx.theme().colors();
    let added_diff_hunk_colors = DiffHunkHighlightColors {
        filled_background: colors.editor_diff_hunk_added_background,
        hollow_background: colors.editor_diff_hunk_added_hollow_background,
        hollow_border: colors.editor_diff_hunk_added_hollow_border,
    };
    let deleted_diff_hunk_colors = DiffHunkHighlightColors {
        filled_background: colors.editor_diff_hunk_deleted_background,
        hollow_background: colors.editor_diff_hunk_deleted_hollow_background,
        hollow_border: colors.editor_diff_hunk_deleted_hollow_border,
    };

    for (ix, row_info) in input.row_infos.iter().enumerate() {
        let Some(diff_status) = row_info.diff_status else {
            continue;
        };

        let diff_hunk_colors = match diff_status.kind {
            DiffHunkStatusKind::Added => &added_diff_hunk_colors,
            DiffHunkStatusKind::Deleted => &deleted_diff_hunk_colors,
            DiffHunkStatusKind::Modified => {
                debug_panic!("modified diff status for row info");
                continue;
            }
        };

        let hollow_highlight = LineHighlight {
            background: diff_hunk_colors.hollow_background.into(),
            border: Some(diff_hunk_colors.hollow_border),
            include_gutter: true,
            type_id: None,
        };

        let filled_highlight = LineHighlight {
            background: solid_background(diff_hunk_colors.filled_background),
            border: None,
            include_gutter: true,
            type_id: None,
        };

        let background = if element.diff_hunk_hollow(diff_status, cx) {
            hollow_highlight
        } else {
            filled_highlight
        };

        let base_display_point = DisplayPoint::new(input.start_row + DisplayRow(ix as u32), 0);

        input
            .highlighted_rows
            .entry(base_display_point.row())
            .or_insert(background);
    }
}

struct SelectionInput<'a> {
    snapshot: &'a EditorSnapshot,
    start_anchor: Anchor,
    end_anchor: Anchor,
}

struct SelectionData {
    local_selections: Vec<Selection<Point>>,
    selected_buffer_ids: Vec<BufferId>,
    latest_selection_anchors: HashMap<BufferId, Anchor>,
}

fn prepaint_selected_buffer_ids(
    editor: &mut Editor,
    snapshot: &EditorSnapshot,
    cx: &mut Context<Editor>,
) -> Vec<BufferId> {
    let is_singleton = editor.buffer_kind(cx) == ItemBufferKind::Singleton;
    if is_singleton {
        return Vec::new();
    }
    let all_selections = editor.selections.all::<Point>(&snapshot.display_snapshot);
    let mut selected_buffer_ids = Vec::with_capacity(all_selections.len());

    for selection in all_selections {
        for buffer_id in snapshot
            .buffer_snapshot()
            .buffer_ids_for_range(selection.range())
        {
            if selected_buffer_ids.last() != Some(&buffer_id) {
                selected_buffer_ids.push(buffer_id);
            }
        }
    }

    selected_buffer_ids
}

fn prepaint_latest_selection_anchors(
    editor: &mut Editor,
    snapshot: &EditorSnapshot,
    cx: &mut Context<Editor>,
) -> HashMap<BufferId, Anchor> {
    let is_singleton = editor.buffer_kind(cx) == ItemBufferKind::Singleton;
    if is_singleton {
        let head = editor.selections.newest_anchor().head();
        return snapshot
            .buffer_snapshot()
            .anchor_to_buffer_anchor(head)
            .map(|(text_anchor, _)| (text_anchor.buffer_id, head))
            .into_iter()
            .collect();
    }

    let all_anchor_selections = editor.selections.all_anchors(&snapshot.display_snapshot);
    let mut anchors_by_buffer: HashMap<BufferId, (usize, Anchor)> = HashMap::default();
    for selection in all_anchor_selections.iter() {
        let head = selection.head();
        if let Some((text_anchor, _)) = snapshot.buffer_snapshot().anchor_to_buffer_anchor(head) {
            anchors_by_buffer
                .entry(text_anchor.buffer_id)
                .and_modify(|(latest_id, latest_anchor)| {
                    if selection.id > *latest_id {
                        *latest_id = selection.id;
                        *latest_anchor = head;
                    }
                })
                .or_insert((selection.id, head));
        }
    }
    anchors_by_buffer
        .into_iter()
        .map(|(buffer_id, (_, anchor))| (buffer_id, anchor))
        .collect()
}

fn prepaint_selection_data(
    element: &EditorElement,
    input: SelectionInput<'_>,
    cx: &mut App,
) -> SelectionData {
    element.editor.update(cx, |editor, cx| {
        let selected_buffer_ids = prepaint_selected_buffer_ids(editor, input.snapshot, cx);

        let mut selections = editor.selections.disjoint_in_row_range(
            input.start_anchor..input.end_anchor,
            &input.snapshot.display_snapshot,
        );
        selections.extend(editor.selections.pending(&input.snapshot.display_snapshot));

        let latest_selection_anchors =
            prepaint_latest_selection_anchors(editor, input.snapshot, cx);

        SelectionData {
            local_selections: selections,
            selected_buffer_ids,
            latest_selection_anchors,
        }
    })
}

fn prepaint_breakpoint_rows(
    element: &EditorElement,
    active_rows: &mut BTreeMap<DisplayRow, LineHighlightSpec>,
    range: Range<DisplayRow>,
    window: &mut Window,
    cx: &mut App,
) -> HashMap<DisplayRow, (Anchor, Breakpoint, Option<BreakpointSessionState>)> {
    let start_row = range.start;
    let end_row = range.end;
    let breakpoint_rows = element.editor.update(cx, |editor, cx| {
        editor.active_breakpoints(start_row..end_row, window, cx)
    });

    for (display_row, (_, bp, state)) in &breakpoint_rows {
        if bp.is_enabled() && state.is_none_or(|s| s.verified) {
            active_rows.entry(*display_row).or_default().breakpoint = true;
        }
    }

    breakpoint_rows
}

struct BlameWidthInput<'a> {
    snapshot: &'a EditorSnapshot,
    em_advance: Pixels,
}

fn prepaint_longest_line_blame_width(
    element: &EditorElement,
    input: BlameWidthInput<'_>,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let style = &element.style;
    element
        .editor
        .update(cx, |editor, cx| {
            if !editor.show_git_blame_inline {
                return None;
            }
            let blame = editor.blame.as_ref()?;
            let (_, blame_entry) = blame
                .update(cx, |blame, cx| {
                    let row_infos = input
                        .snapshot
                        .row_infos(input.snapshot.longest_row())
                        .next()?;
                    blame.blame_for_rows(&[row_infos], cx).next()
                })
                .flatten()?;
            let mut element = render_inline_blame_entry(blame_entry, style, cx)?;
            let inline_blame_padding =
                ProjectSettings::get_global(cx).git.inline_blame.padding as f32 * input.em_advance;
            Some(
                element
                    .layout_as_root(AvailableSpace::min_size(), window, cx)
                    .width
                    + inline_blame_padding,
            )
        })
        .unwrap_or(Pixels::ZERO)
}

fn prepaint_inline_target(
    newest_selection_head: Option<DisplayPoint>,
    visible_row_range: Range<DisplayRow>,
    row_block_types: &HashMap<DisplayRow, bool>,
) -> Option<DisplayRow> {
    let newest_selection_head = newest_selection_head?;
    let display_row = newest_selection_head.row();
    if visible_row_range.contains(&display_row) && !row_block_types.contains_key(&display_row) {
        Some(display_row)
    } else {
        None
    }
}

struct InlineBlameRows<'a> {
    display_row: DisplayRow,
    start_row: DisplayRow,
    row_infos: &'a [RowInfo],
    line_layouts: &'a [LineWithInvisibles],
    crease_trailers: &'a [Option<CreaseTrailerLayout>],
    code_vision: &'a HashMap<DisplayRow, CodeVisionLayout>,
}

struct InlineBlameText {
    em_width: Pixels,
    content_origin: gpui::Point<Pixels>,
    scroll_position: gpui::Point<ScrollOffset>,
    scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
    line_height: Pixels,
}

fn prepaint_inline_blame_layout(
    element: &EditorElement,
    rows: InlineBlameRows<'_>,
    text: InlineBlameText,
    window: &mut Window,
    cx: &mut App,
) -> Option<InlineBlameLayout> {
    let line_ix = rows.display_row.minus(rows.start_row) as usize;
    if let (Some(row_info), Some(line_layout), Some(crease_trailer)) = (
        rows.row_infos.get(line_ix),
        rows.line_layouts.get(line_ix),
        rows.crease_trailers.get(line_ix),
    ) {
        let crease_trailer_layout = crease_trailer.as_ref();
        element.layout_inline_blame(
            rows.display_row,
            row_info,
            line_layout,
            crease_trailer_layout,
            rows.code_vision
                .get(&rows.display_row)
                .map(|layout| layout.right),
            text.em_width,
            text.content_origin,
            text.scroll_position,
            text.scroll_pixel_position,
            text.line_height,
            window,
            cx,
        )
    } else {
        log::error!(
            "bug: line_ix {} is out of bounds - row_infos.len(): {}, \
        line_layouts.len(): {}, \
        crease_trailers.len(): {}",
            line_ix,
            rows.row_infos.len(),
            rows.line_layouts.len(),
            rows.crease_trailers.len(),
        );
        None
    }
}

struct GutterHoverInput<'a> {
    breakpoint_rows: &'a HashMap<DisplayRow, (Anchor, Breakpoint, Option<BreakpointSessionState>)>,
    bookmark_rows: &'a HashSet<DisplayRow>,
    show_bookmarks: bool,
    show_breakpoints: bool,
}

fn prepaint_gutter_hover_button_row(
    element: &EditorElement,
    input: GutterHoverInput<'_>,
    cx: &mut App,
) -> Option<DisplayRow> {
    let row = element
        .editor
        .read(cx)
        .gutter_hover_button
        .0
        .filter(|phantom| phantom.is_active)
        .map(|phantom| phantom.display_row)?;
    if !input.breakpoint_rows.contains_key(&row)
        && !input.bookmark_rows.contains(&row)
        && (input.show_bookmarks
            || input.show_breakpoints
            || element.editor.read(cx).custom_gutter_hover_button.is_some())
    {
        Some(row)
    } else {
        None
    }
}

struct StickyHeaderHeightInput<'a> {
    sticky_headers: Option<&'a super::header::StickyHeaders>,
    sticky_buffer_header: Option<&'a AnyElement>,
    sticky_header_excerpt_id: Option<BufferId>,
    blocks: &'a [BlockLayout],
    scroll_position: gpui::Point<ScrollOffset>,
    line_height: Pixels,
}

fn prepaint_sticky_header_height(
    input: StickyHeaderHeightInput<'_>,
    window: &mut Window,
) -> Pixels {
    let sticky_scroll_header_height = input
        .sticky_headers
        .as_ref()
        .and_then(|headers| headers.lines.last())
        .map_or(Pixels::ZERO, |last| last.offset + input.line_height);

    let has_sticky_buffer_header =
        input.sticky_buffer_header.is_some() || input.sticky_header_excerpt_id.is_some();
    if has_sticky_buffer_header {
        let full_height = FILE_HEADER_HEIGHT as f32 * input.line_height;
        let display_row = input
            .blocks
            .iter()
            .filter(|block| block.is_buffer_header)
            .find_map(|block| {
                block
                    .row
                    .filter(|row| row.0 > input.scroll_position.y as u32)
            });
        let offset = match display_row {
            Some(display_row) => {
                let max_row = display_row.0.saturating_sub(FILE_HEADER_HEIGHT);
                let offset = (input.scroll_position.y - max_row as f64).max(0.0);
                let slide_up = Pixels::from(offset * ScrollPixelOffset::from(input.line_height));

                (full_height - slide_up).max(Pixels::ZERO)
            }
            None => full_height,
        };
        let header_bottom_padding = BUFFER_HEADER_PADDING.to_pixels(window.rem_size());
        sticky_scroll_header_height + offset - header_bottom_padding
    } else {
        sticky_scroll_header_height
    }
}

struct AnchorInput<'a> {
    snapshot: &'a EditorSnapshot,
    start_row: DisplayRow,
    end_row: DisplayRow,
    max_row: DisplayRow,
}

fn prepaint_anchors(input: AnchorInput<'_>) -> (Anchor, Anchor) {
    let start_anchor = if input.start_row == Default::default() {
        Anchor::Min
    } else {
        input.snapshot.buffer_snapshot().anchor_before(
            DisplayPoint::new(input.start_row, 0).to_offset(input.snapshot, Bias::Left),
        )
    };
    let end_anchor = if input.end_row > input.max_row {
        Anchor::Max
    } else {
        input.snapshot.buffer_snapshot().anchor_before(
            DisplayPoint::new(input.end_row, 0).to_offset(input.snapshot, Bias::Right),
        )
    };
    (start_anchor, end_anchor)
}

fn prepaint_renderer_widths_changed(
    element: &EditorElement,
    line_layouts: &[LineWithInvisibles],
    request_layout: &EditorRequestLayoutState,
    cx: &mut App,
) -> bool {
    let new_renderer_widths = line_layouts
        .iter()
        .flat_map(|layout| &layout.fragments)
        .filter_map(|fragment| {
            if let LineFragment::Element { id, size, .. } = fragment {
                Some((*id, size.width))
            } else {
                None
            }
        });
    request_layout.has_remaining_prepaint_depth()
        && element.editor.update(cx, |editor, cx| {
            editor.update_renderer_widths(new_renderer_widths, cx)
        })
}

struct ResizeBlocksInput {
    resized_blocks: Option<HashMap<CustomBlockId, u32>>,
    autoscroll_request: Option<(Autoscroll, bool)>,
}

fn prepaint_resize_blocks(
    element: &EditorElement,
    input: ResizeBlocksInput,
    request_layout: &EditorRequestLayoutState,
    cx: &mut App,
) -> bool {
    if let Some(resized_blocks) = input.resized_blocks {
        if request_layout.has_remaining_prepaint_depth() {
            element.editor.update(cx, |editor, cx| {
                editor.resize_blocks(
                    resized_blocks,
                    input.autoscroll_request.map(|(autoscroll, _)| autoscroll),
                    cx,
                )
            });
            return true;
        } else {
            debug_panic!(
                "dropping block resize because prepaint depth \
             limit was reached"
            );
        }
    }
    false
}

struct ScrollClampInput<'a> {
    scroll_position: gpui::Point<ScrollOffset>,
    scroll_max: gpui::Point<ScrollPixelOffset>,
    editor_width: Pixels,
    start_row: DisplayRow,
    scroll_width: Pixels,
    em_advance: Pixels,
    line_layouts: &'a [LineWithInvisibles],
    autoscroll_request: Option<(Autoscroll, bool)>,
    needs_horizontal_autoscroll: bool,
    em_layout_width: Pixels,
}

fn prepaint_clamp_scroll(
    element: &EditorElement,
    input: ScrollClampInput<'_>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Point<ScrollOffset> {
    let mut scroll_position = input.scroll_position;
    element.editor.update(cx, |editor, cx| {
        if editor
            .scroll_manager
            .clamp_scroll_left(input.scroll_max.x, cx)
        {
            scroll_position.x = input.scroll_max.x.min(scroll_position.x);
        }

        if input.needs_horizontal_autoscroll
            && let Some(new_scroll_position) = editor.autoscroll_horizontally(
                input.start_row,
                input.editor_width,
                input.scroll_width,
                input.em_advance,
                input.line_layouts,
                input.autoscroll_request,
                window,
                cx,
            )
        {
            scroll_position.x = new_scroll_position.x;
        }
    });

    if !input.em_layout_width.is_zero() {
        scroll_position.x = window
            .pixel_snap_f64(scroll_position.x * f64::from(input.em_layout_width))
            / f64::from(input.em_layout_width);
    }
    scroll_position
}

struct StickyHeadersInput<'a> {
    snapshot: &'a EditorSnapshot,
    is_singleton: bool,
    editor_width: Pixels,
    line_height: Pixels,
    scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
    content_origin: gpui::Point<Pixels>,
    gutter_dimensions: &'a GutterDimensions,
    gutter_hitbox: &'a Hitbox,
    text_hitbox: &'a Hitbox,
    current_selection_head: Option<DisplayRow>,
}

fn prepaint_sticky_headers<F: Fn(usize) -> bool + Copy>(
    element: &EditorElement,
    input: StickyHeadersInput<'_>,
    is_row_soft_wrapped: F,
    window: &mut Window,
    cx: &mut App,
) -> Option<super::header::StickyHeaders> {
    if input.is_singleton && EditorSettings::get_global(cx).sticky_scroll.enabled {
        let relative = element.editor.read(cx).relative_line_numbers(cx);
        element.layout_sticky_headers(
            input.snapshot,
            input.editor_width,
            is_row_soft_wrapped,
            input.line_height,
            input.scroll_pixel_position,
            input.content_origin,
            input.gutter_dimensions,
            input.gutter_hitbox,
            input.text_hitbox,
            relative,
            input.current_selection_head,
            window,
            cx,
        )
    } else {
        None
    }
}

struct IndentGuidesInput<'a> {
    snapshot: &'a EditorSnapshot,
    content_origin: gpui::Point<Pixels>,
    text_origin: gpui::Point<Pixels>,
    visible_buffer_range: Range<MultiBufferRow>,
    preliminary_scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
    scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
    line_height: Pixels,
    indent_guides: Option<Vec<IndentGuideLayout>>,
}

fn prepaint_indent_guides(
    element: &EditorElement,
    input: IndentGuidesInput<'_>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Vec<IndentGuideLayout>> {
    if input.scroll_pixel_position != input.preliminary_scroll_pixel_position {
        element.layout_indent_guides(
            input.content_origin,
            input.text_origin,
            input.visible_buffer_range,
            input.scroll_pixel_position,
            input.line_height,
            input.snapshot,
            window,
            cx,
        )
    } else {
        input.indent_guides
    }
}

struct InlineLayoutsOutput {
    inline_blame_layout: Option<InlineBlameLayout>,
    inline_code_actions: Option<AnyElement>,
}

struct InlineLayoutsText<'a> {
    newest_selection_head: Option<DisplayPoint>,
    start_row: DisplayRow,
    end_row: DisplayRow,
    row_block_types: &'a HashMap<DisplayRow, bool>,
    snapshot: &'a EditorSnapshot,
    content_origin: gpui::Point<Pixels>,
    scroll_position: gpui::Point<ScrollOffset>,
    scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
    line_height: Pixels,
    inline_diagnostics: &'a mut HashMap<DisplayRow, AnyElement>,
}

struct InlineLayoutsRows<'a> {
    row_infos: &'a [RowInfo],
    line_layouts: &'a [LineWithInvisibles],
    crease_trailers: &'a [Option<CreaseTrailerLayout>],
    code_vision: &'a HashMap<DisplayRow, CodeVisionLayout>,
    em_width: Pixels,
}

fn prepaint_inline_layouts(
    element: &EditorElement,
    mut input: InlineLayoutsText<'_>,
    rows: InlineLayoutsRows<'_>,
    window: &mut Window,
    cx: &mut App,
) -> InlineLayoutsOutput {
    let mut inline_blame_layout = None;
    let mut inline_code_actions = None;
    if let Some(newest_selection_head) = input.newest_selection_head
        && let Some(display_row) = prepaint_inline_target(
            newest_selection_head,
            input.start_row..input.end_row,
            input.row_block_types,
        )
    {
        inline_code_actions = element.layout_inline_code_actions(
            newest_selection_head,
            input.content_origin,
            input.scroll_position,
            input.scroll_pixel_position,
            input.line_height,
            input.snapshot,
            window,
            cx,
        );

        if let Some(layout) = prepaint_inline_blame_layout(
            element,
            InlineBlameRows {
                display_row,
                start_row: input.start_row,
                row_infos: rows.row_infos,
                line_layouts: rows.line_layouts,
                crease_trailers: rows.crease_trailers,
                code_vision: rows.code_vision,
            },
            InlineBlameText {
                em_width: rows.em_width,
                content_origin: input.content_origin,
                scroll_position: input.scroll_position,
                scroll_pixel_position: input.scroll_pixel_position,
                line_height: input.line_height,
            },
            window,
            cx,
        ) {
            inline_blame_layout = Some(layout);
            // Blame overrides inline diagnostics
            input.inline_diagnostics.remove(&display_row);
        }
    }
    InlineLayoutsOutput {
        inline_blame_layout,
        inline_code_actions,
    }
}

struct EffectiveScrollInput {
    scrollbar_layout_information: ScrollbarLayoutInformation,
    editor_width: Pixels,
}

struct EffectiveScroll {
    scrollbar_layout_information: ScrollbarLayoutInformation,
    editor_width: Pixels,
}

fn prepaint_effective_scroll(
    element: &EditorElement,
    input: EffectiveScrollInput,
    cx: &mut App,
) -> EffectiveScroll {
    let frozen_scroll_state = if element.editor.read(cx).search_results_hold.is_some() {
        let is_rewrapping = element
            .editor
            .read(cx)
            .display_map
            .read(cx)
            .is_rewrapping(cx);
        element.editor.update(cx, |editor, _| {
            editor.frozen_scroll_range(
                is_rewrapping,
                input.scrollbar_layout_information.scroll_range,
                input.editor_width,
                input.scrollbar_layout_information.editor_bounds.size,
            )
        })
    } else {
        None
    };
    let scrollbar_layout_information =
        frozen_scroll_state.map_or(input.scrollbar_layout_information, |settled| {
            ScrollbarLayoutInformation {
                scroll_range: settled.range,
                ..input.scrollbar_layout_information
            }
        });
    let editor_width =
        frozen_scroll_state.map_or(input.editor_width, |settled| settled.editor_width);
    EffectiveScroll {
        scrollbar_layout_information,
        editor_width,
    }
}

struct ContextMenuInput<'a> {
    newest_selection_head: Option<DisplayPoint>,
    start_row: DisplayRow,
    end_row: DisplayRow,
    line_height: Pixels,
    text_hitbox: &'a Hitbox,
    content_origin: gpui::Point<Pixels>,
    right_margin: Pixels,
    scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
    line_layouts: &'a [LineWithInvisibles],
}

fn prepaint_context_menu_layout(
    element: &EditorElement,
    input: ContextMenuInput<'_>,
    window: &mut Window,
    cx: &mut App,
) -> Option<ContextMenuLayout> {
    let newest_selection_head = input.newest_selection_head?;
    if (input.start_row..input.end_row).contains(&newest_selection_head.row()) {
        element.layout_cursor_popovers(
            input.line_height,
            input.text_hitbox,
            input.content_origin,
            input.right_margin,
            input.start_row,
            input.scroll_pixel_position,
            input.line_layouts,
            newest_selection_head,
            window,
            cx,
        )
    } else {
        None
    }
}

struct HoverPopoversInput<'a> {
    snapshot: &'a EditorSnapshot,
    hitbox: &'a Hitbox,
    start_row: DisplayRow,
    end_row: DisplayRow,
    content_origin: gpui::Point<Pixels>,
    scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
    line_layouts: &'a [LineWithInvisibles],
    line_height: Pixels,
    em_width: Pixels,
    context_menu_layout: Option<ContextMenuLayout>,
}

fn prepaint_hover_popovers(
    element: &EditorElement,
    input: HoverPopoversInput<'_>,
    window: &mut Window,
    cx: &mut App,
) {
    if !cx.has_active_drag() {
        element.layout_hover_popovers(
            input.snapshot,
            input.hitbox,
            input.start_row..input.end_row,
            input.content_origin,
            input.scroll_pixel_position,
            input.line_layouts,
            input.line_height,
            input.em_width,
            input.context_menu_layout,
            window,
            cx,
        );

        element.layout_blame_popover(input.snapshot, input.hitbox, input.line_height, window, cx);
    }
}
