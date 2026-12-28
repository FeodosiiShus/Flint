#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1153 lines")
)]
use std::path::Path;
use std::rc::Rc;

use collections::HashMap;
use file_icons::FileIcons;
use git::status::FileStatus;
use gpui::{
    Action, AnyElement, App, AvailableSpace, Bounds, ClickEvent, ClipboardItem, ContentMask,
    CursorStyle, DefiniteLength, Entity, Focusable as _, Hitbox, HitboxBehavior, Hsla, IntoElement,
    Length, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels,
    ShapedLine, SharedString, Styled, TextAlign, Window, div, fill, point, px, size,
};
use language::language_settings::ShowWhitespaceSetting;
use multi_buffer::{Anchor, ExcerptBoundaryInfo, MultiBuffer};
use project::Entry;
use settings::{RelativeLineNumbers, Settings};
use smallvec::SmallVec;
use sum_tree::Bias;
use text::BufferId;
use theme::ActiveTheme;
use ui::{
    ButtonLike, ContextMenu, DiffStat, Disclosure, GLASS_RADIUS_MEDIUM, KeyBinding, Tooltip,
    keyboard_focus_ring, prelude::*, raised_fill, right_click_menu, separator_color,
    text_for_keystroke, utils::WithRemSize, window_fills,
};
use util::ResultExt;
use workspace::{ItemHandle, ItemSettings, OpenInTerminal, OpenTerminal, RevealInProjectPanel};

pub(crate) use super::header_parts::{
    BufferHeaderGeometry, buffer_header_geometry, header_jump_data,
};
use super::{
    BlockLayout, EditorElement, EditorLayout, LineWithInvisibles, layout_line,
    render_breadcrumb_text,
};
use crate::{
    DisplayRow, Editor, EditorSettings, EditorSnapshot, FILE_HEADER_HEIGHT, GutterDimensions,
    JumpData, MULTI_BUFFER_EXCERPT_HEADER_HEIGHT, OpenExcerpts, Point, RowExt, SelectionEffects,
    StickyHeaderExcerpt, ToPoint, ToggleFold, ToggleFoldAll,
    display_map::ToDisplayPoint,
    scroll::{Autoscroll, ScrollOffset, ScrollPixelOffset},
};

pub(crate) struct StickyHeader {
    sticky_row: DisplayRow,
    pub(crate) start_point: Point,
    pub(crate) offset: ScrollOffset,
}

pub(super) struct StickyHeaders {
    pub(super) lines: Vec<StickyHeaderLine>,
    gutter_background: Hsla,
    content_background: Hsla,
    gutter_right_padding: Pixels,
    pub(super) whitespace_setting: ShowWhitespaceSetting,
}

pub(super) struct StickyHeaderLine {
    row: DisplayRow,
    pub(super) offset: Pixels,
    pub(super) line: Rc<LineWithInvisibles>,
    line_number: Option<ShapedLine>,
    elements: SmallVec<[AnyElement; 1]>,
    available_text_width: Pixels,
    hitbox: Hitbox,
}

impl EditorElement {
    pub(crate) fn sticky_headers(editor: &Editor, snapshot: &EditorSnapshot) -> Vec<StickyHeader> {
        let scroll_top = snapshot.scroll_position().y;

        let mut end_rows = Vec::<DisplayRow>::new();
        let mut rows = Vec::<StickyHeader>::new();

        for item in editor.sticky_headers.iter().flatten() {
            let item_start_row = item.range.start.to_point(snapshot.buffer_snapshot()).row;
            let end_point = item.range.end.to_point(snapshot.buffer_snapshot());
            if item_start_row == end_point.row {
                continue;
            }

            let selection_start = item
                .selection_range
                .start
                .to_point(snapshot.buffer_snapshot());
            let source_text_start = item
                .source_range_for_text
                .start
                .to_point(snapshot.buffer_snapshot());
            let start_column = if source_text_start.row == selection_start.row {
                source_text_start.column
            } else {
                0
            };
            let start_point = Point::new(selection_start.row, start_column);

            let sticky_row = snapshot
                .display_snapshot
                .point_to_display_point(start_point, Bias::Left)
                .row();
            if rows
                .last()
                .is_some_and(|last| last.sticky_row == sticky_row)
            {
                continue;
            }

            let end_row = snapshot
                .display_snapshot
                .point_to_display_point(end_point, Bias::Left)
                .row();
            let max_sticky_row = end_row.previous_row();
            if max_sticky_row <= sticky_row {
                continue;
            }

            while end_rows
                .last()
                .is_some_and(|&last_end| last_end <= sticky_row)
            {
                end_rows.pop();
            }
            let depth = end_rows.len();
            let adjusted_scroll_top = scroll_top + depth as f64;

            if sticky_row.as_f64() >= adjusted_scroll_top || end_row.as_f64() <= adjusted_scroll_top
            {
                continue;
            }

            let max_scroll_offset = max_sticky_row.as_f64() - scroll_top;
            let offset = (depth as f64).min(max_scroll_offset);

            end_rows.push(end_row);
            rows.push(StickyHeader {
                sticky_row,
                start_point,
                offset,
            });
        }

        rows
    }

    pub(super) fn should_show_buffer_headers(&self) -> bool {
        self.split_side.is_none()
    }

    pub(super) fn layout_sticky_buffer_header(
        &self,
        StickyHeaderExcerpt { excerpt }: StickyHeaderExcerpt<'_>,
        scroll_position: gpui::Point<ScrollOffset>,
        line_height: Pixels,
        right_margin: Pixels,
        snapshot: &EditorSnapshot,
        hitbox: &Hitbox,
        selected_buffer_ids: &[BufferId],
        blocks: &[BlockLayout],
        latest_selection_anchors: &HashMap<BufferId, Anchor>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let jump_data = header_jump_data(
            snapshot,
            DisplayRow(scroll_position.y as u32),
            FILE_HEADER_HEIGHT + MULTI_BUFFER_EXCERPT_HEADER_HEIGHT,
            excerpt,
            latest_selection_anchors,
        );

        let editor_bg_color = cx.theme().colors().editor_background;

        let selected = selected_buffer_ids.contains(&excerpt.buffer_id());

        let available_width = hitbox.bounds.size.width - right_margin;
        let header_geometry =
            buffer_header_geometry(&self.editor, snapshot, excerpt.buffer_id(), line_height, cx);
        let backdrop = div()
            .w(available_width)
            .h(header_geometry.height)
            .absolute()
            .top_0();
        let backdrop = if window.on_glass_surface() {
            backdrop.child(ui::island_cover_layer())
        } else {
            backdrop.bg(editor_bg_color)
        };

        let mut header = v_flex()
            .w_full()
            .relative()
            .child(backdrop)
            .child(
                render_buffer_header(
                    &self.editor,
                    excerpt,
                    false,
                    selected,
                    jump_data,
                    window,
                    cx,
                )
                .into_any_element(),
            )
            .into_any_element();

        let mut origin = hitbox.origin;
        // Move floating header up to avoid colliding with the next buffer header.
        for block in blocks.iter() {
            if !block.is_buffer_header {
                continue;
            }

            let Some(display_row) = block.row.filter(|row| row.0 > scroll_position.y as u32) else {
                continue;
            };

            let max_row = display_row.0.saturating_sub(FILE_HEADER_HEIGHT);
            let offset = scroll_position.y - max_row as f64;

            if offset > 0.0 {
                origin.y -= Pixels::from(offset * ScrollPixelOffset::from(line_height));
            }
            break;
        }

        let size = size(
            AvailableSpace::Definite(available_width),
            AvailableSpace::MinContent,
        );

        header.prepaint_as_root(origin, size, window, cx);

        header
    }

    pub(super) fn layout_sticky_headers(
        &self,
        snapshot: &EditorSnapshot,
        editor_width: Pixels,
        is_row_soft_wrapped: impl Copy + Fn(usize) -> bool,
        line_height: Pixels,
        scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
        content_origin: gpui::Point<Pixels>,
        gutter_dimensions: &GutterDimensions,
        gutter_hitbox: &Hitbox,
        text_hitbox: &Hitbox,
        relative_line_numbers: RelativeLineNumbers,
        relative_to: Option<DisplayRow>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<StickyHeaders> {
        let show_line_numbers = snapshot
            .show_line_numbers
            .unwrap_or_else(|| EditorSettings::get_global(cx).gutter.line_numbers);

        let rows = Self::sticky_headers(self.editor.read(cx), snapshot);

        let mut lines = Vec::<StickyHeaderLine>::new();

        for StickyHeader {
            sticky_row,
            start_point,
            offset,
        } in rows.into_iter().rev()
        {
            let mut line = layout_line(
                sticky_row,
                snapshot,
                &self.style,
                editor_width,
                is_row_soft_wrapped,
                window,
                cx,
            );

            let line_number = show_line_numbers.then(|| {
                let start_display_row = start_point.to_display_point(snapshot).row();
                let relative_number = relative_to
                    .filter(|_| relative_line_numbers != RelativeLineNumbers::Disabled)
                    .map(|base| {
                        snapshot.relative_line_delta(
                            base,
                            start_display_row,
                            relative_line_numbers == RelativeLineNumbers::Wrapped,
                        )
                    });
                let number = relative_number
                    .filter(|&delta| delta != 0)
                    .map(|delta| delta.unsigned_abs() as u32)
                    .unwrap_or(start_point.row + 1);
                let color = cx.theme().colors().editor_line_number;
                self.shape_line_number(SharedString::from(number.to_string()), color, window)
            });

            self.populate_point_diagnostics(
                snapshot,
                sticky_row..sticky_row.next_row(),
                std::slice::from_mut(&mut line),
            );

            lines.push(StickyHeaderLine::new(
                sticky_row,
                line_height * offset as f32,
                line,
                line_number,
                line_height,
                self.style.text.text_align,
                scroll_pixel_position,
                content_origin,
                gutter_hitbox,
                text_hitbox,
                window,
                cx,
            ));
        }

        lines.reverse();
        if lines.is_empty() {
            return None;
        }

        Some(StickyHeaders {
            lines,
            gutter_background: cx.theme().colors().editor_gutter_background,
            content_background: self.style.background,
            gutter_right_padding: gutter_dimensions.right_padding,
            whitespace_setting: self.editor.read(cx).show_whitespaces_setting(cx),
        })
    }

    pub(super) fn paint_sticky_headers(
        &mut self,
        layout: &mut EditorLayout,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(mut sticky_headers) = layout.sticky_headers.take() else {
            return;
        };

        let Some(last_line_offset) = sticky_headers.lines.last().map(|line| line.offset) else {
            layout.sticky_headers = Some(sticky_headers);
            return;
        };

        let whitespace_setting = sticky_headers.whitespace_setting;
        sticky_headers.paint(layout, whitespace_setting, window, cx);

        let sticky_header_hitboxes: Vec<Hitbox> = sticky_headers
            .lines
            .iter()
            .map(|line| line.hitbox.clone())
            .collect();
        let hovered_hitbox = sticky_header_hitboxes
            .iter()
            .find_map(|hitbox| hitbox.is_hovered(window).then_some(hitbox.id));

        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _cx| {
            if !phase.bubble() {
                return;
            }

            let current_hover = sticky_header_hitboxes
                .iter()
                .find_map(|hitbox| hitbox.is_hovered(window).then_some(hitbox.id));
            if hovered_hitbox != current_hover {
                window.refresh();
            }
        });

        let position_map = layout.position_map.clone();

        for (line_index, line) in sticky_headers.lines.iter().enumerate() {
            let editor = self.editor.clone();
            let hitbox = line.hitbox.clone();
            let row = line.row;
            let line_layout = line.line.clone();
            let position_map = position_map.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }

                if event.button == MouseButton::Left && hitbox.is_hovered(window) {
                    let point_for_position =
                        position_map.point_for_position_on_line(event.position, row, &line_layout);

                    editor.update(cx, |editor, cx| {
                        let snapshot = editor.snapshot(window, cx);
                        let anchor = snapshot
                            .display_snapshot
                            .display_point_to_anchor(point_for_position.nearest_valid, Bias::Left);
                        editor.change_selections(
                            SelectionEffects::scroll(Autoscroll::top_relative(
                                line_index as ScrollOffset,
                            )),
                            window,
                            cx,
                            |selections| {
                                selections.clear_disjoint();
                                selections.set_pending_anchor_range(
                                    anchor..anchor,
                                    crate::SelectMode::Character,
                                );
                            },
                        );
                        cx.stop_propagation();
                    });
                }
            });
        }

        let text_bounds = layout.position_map.text_hitbox.bounds;
        let border_top = text_bounds.top() + last_line_offset + layout.position_map.line_height;
        let separator_height = px(1.);
        let border_bounds = window.pixel_snap_bounds(Bounds::from_corners(
            point(layout.hitbox.bounds.left(), border_top),
            point(layout.hitbox.bounds.right(), border_top + separator_height),
        ));
        window.paint_quad(fill(border_bounds, separator_color(cx)));

        layout.sticky_headers = Some(sticky_headers);
    }
}

impl StickyHeaders {
    fn paint(
        &mut self,
        layout: &mut EditorLayout,
        whitespace_setting: ShowWhitespaceSetting,
        window: &mut Window,
        cx: &mut App,
    ) {
        let line_height = layout.position_map.line_height;
        let hover_fill = window_fills(cx).hover;

        for line in self.lines.iter_mut().rev() {
            let layer_bounds = Bounds::new(
                layout.gutter_hitbox.origin + point(Pixels::ZERO, line.offset),
                size(line.hitbox.size.width, line_height),
            );
            let gutter_bounds = Bounds::new(
                layout.gutter_hitbox.origin + point(Pixels::ZERO, line.offset),
                size(layout.gutter_hitbox.size.width, line_height),
            );
            let text_bounds = Bounds::new(
                layout.position_map.text_hitbox.origin + point(Pixels::ZERO, line.offset),
                size(line.available_text_width, line_height),
            );

            if window.on_glass_surface() {
                ui::paint_island_cover(layer_bounds, window, cx);
            } else {
                window.paint_layer(layer_bounds, |window| {
                    window.paint_quad(fill(gutter_bounds, self.gutter_background));
                    window.paint_quad(fill(text_bounds, self.content_background));
                });

                let image_area = ui::window_background_image_area(window);
                ui::paint_background_image(
                    gutter_bounds,
                    image_area,
                    ui::BackgroundImageTarget::EditorAndTools,
                    self.gutter_background,
                    true,
                    gpui::Corners::default(),
                    window,
                    cx,
                );
                ui::paint_background_image(
                    text_bounds,
                    image_area,
                    ui::BackgroundImageTarget::EditorAndTools,
                    self.content_background,
                    true,
                    gpui::Corners::default(),
                    window,
                    cx,
                );
            }

            window.paint_layer(layer_bounds, |window| {
                if line.hitbox.is_hovered(window) {
                    window.paint_quad(fill(gutter_bounds, hover_fill));
                    window.paint_quad(fill(text_bounds, hover_fill));
                }

                line.paint(
                    layout,
                    self.gutter_right_padding,
                    line.available_text_width,
                    layout.content_origin,
                    line_height,
                    whitespace_setting,
                    window,
                    cx,
                );
            });

            window.set_cursor_style(CursorStyle::IBeam, &line.hitbox);
        }
    }
}

impl StickyHeaderLine {
    fn new(
        row: DisplayRow,
        offset: Pixels,
        mut line: LineWithInvisibles,
        line_number: Option<ShapedLine>,
        line_height: Pixels,
        text_align: TextAlign,
        scroll_pixel_position: gpui::Point<ScrollPixelOffset>,
        content_origin: gpui::Point<Pixels>,
        gutter_hitbox: &Hitbox,
        text_hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let mut elements = SmallVec::<[AnyElement; 1]>::new();
        line.prepaint_with_custom_offset(
            line_height,
            scroll_pixel_position,
            content_origin,
            offset,
            text_align,
            text_hitbox.size.width,
            &mut elements,
            window,
            cx,
        );

        let hitbox_bounds = Bounds::new(
            gutter_hitbox.origin + point(Pixels::ZERO, offset),
            size(text_hitbox.right() - gutter_hitbox.left(), line_height),
        );
        let available_text_width =
            (hitbox_bounds.size.width - gutter_hitbox.size.width).max(Pixels::ZERO);

        Self {
            row,
            offset,
            line: Rc::new(line),
            line_number,
            elements,
            available_text_width,
            hitbox: window.insert_hitbox(hitbox_bounds, HitboxBehavior::BlockMouseExceptScroll),
        }
    }

    fn paint(
        &mut self,
        layout: &EditorLayout,
        gutter_right_padding: Pixels,
        available_text_width: Pixels,
        content_origin: gpui::Point<Pixels>,
        line_height: Pixels,
        whitespace_setting: ShowWhitespaceSetting,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(
            Some(ContentMask {
                bounds: Bounds::new(
                    layout.position_map.text_hitbox.bounds.origin
                        + point(Pixels::ZERO, self.offset),
                    size(available_text_width, line_height),
                ),
                ..Default::default()
            }),
            |window| {
                self.line.draw_with_custom_offset(
                    layout,
                    self.row,
                    content_origin,
                    self.offset,
                    whitespace_setting,
                    &[],
                    window,
                    cx,
                );
                for element in &mut self.elements {
                    element.paint(window, cx);
                }
            },
        );

        if let Some(line_number) = &self.line_number {
            let gutter_origin = layout.gutter_hitbox.origin + point(Pixels::ZERO, self.offset);
            let gutter_width = layout.gutter_hitbox.size.width;
            let origin = point(
                gutter_origin.x + gutter_width - gutter_right_padding - line_number.width,
                gutter_origin.y,
            );
            line_number
                .paint(origin, line_height, TextAlign::Left, None, window, cx)
                .log_err();
        }
    }
}

#[expect(clippy::too_many_lines, reason = "Has to be split")]
pub(crate) fn render_buffer_header(
    editor: &Entity<Editor>,
    for_excerpt: &ExcerptBoundaryInfo,
    is_folded: bool,
    is_selected: bool,
    jump_data: JumpData,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let buffer_id = for_excerpt.buffer_id();
    let header_hovered_state = window.use_keyed_state(
        ("buffer-header-hovered", buffer_id.to_proto()),
        cx,
        |_, _| false,
    );
    let header_hovered = *header_hovered_state.read(cx);
    let editor_read = editor.read(cx);
    let multi_buffer = editor_read.buffer.read(cx);
    let is_read_only = editor_read.read_only(cx);
    let editor_handle: &dyn ItemHandle = editor;
    let multibuffer_snapshot = multi_buffer.snapshot(cx);
    let buffer = for_excerpt.buffer(&multibuffer_snapshot);
    let header_geometry = BufferHeaderGeometry::new(
        multi_buffer.all_diff_hunks_expanded()
            && multibuffer_snapshot.diff_for_buffer_id(buffer_id).is_some(),
        window.line_height(),
    );

    let breadcrumbs = if is_selected {
        editor_read.breadcrumbs_inner(cx)
    } else {
        None
    };

    let file_status = multi_buffer
        .all_diff_hunks_expanded()
        .then(|| editor_read.status_for_buffer_id(buffer_id, cx))
        .flatten();
    let diff_stat = multi_buffer
        .all_diff_hunks_expanded()
        .then(|| multibuffer_snapshot.diff_for_buffer_id(buffer_id))
        .flatten()
        .map(|diff| diff.changed_row_counts())
        .filter(|(added, removed)| *added > 0 || *removed > 0);
    let indicator = multi_buffer.buffer(buffer_id).and_then(|buffer| {
        let buffer = buffer.read(cx);
        let indicator_color = match (buffer.has_conflict(), buffer.is_dirty()) {
            (true, _) => Some(Color::Warning),
            (_, true) => Some(Color::Muted),
            (false, false) => None,
        };
        indicator_color.map(|indicator_color| {
            div()
                .flex_none()
                .size(px(8.))
                .rounded_full()
                .bg(indicator_color.color(cx))
        })
    });

    let include_root = editor_read
        .project
        .as_ref()
        .map(|project| project.read(cx).visible_worktrees(cx).count() > 1)
        .unwrap_or_default();
    let file = buffer.file();
    let can_open_excerpts = file.is_none_or(|file| file.can_open());
    let path_style = file.map(|file| file.path_style(cx));
    let relative_path = buffer.resolve_file_path(include_root, cx);
    let (parent_path, filename) = if let Some(path) = &relative_path {
        if let Some(path_style) = path_style {
            let (dir, file_name) = path_style.split(path);
            (dir.map(|dir| dir.to_owned()), Some(file_name.to_owned()))
        } else {
            (None, Some(path.clone()))
        }
    } else {
        (None, None)
    };
    let focus_handle = editor_read.focus_handle(cx);
    let colors = cx.theme().colors();
    // On transparent windows, only render an opaque `editor_subheader_background` so it masks
    // the editor content beneath it without creating a darker bar. Sticky shadows still require
    // an opaque window to avoid rendering as a halo.
    let fills = window_fills(cx);
    let is_folded_focused = is_selected && is_folded && focus_handle.contains_focused(window, cx);

    let show_open_file_button =
        can_open_excerpts && relative_path.is_some() && (is_selected || header_hovered);

    let header = div()
        .id(("buffer-header", buffer_id.to_proto()))
        .on_hover(move |hovered, _window, cx| {
            header_hovered_state.update(cx, |state, cx| {
                if *state != *hovered {
                    *state = *hovered;
                    cx.notify();
                }
            });
        })
        .px(px(8.))
        .py(header_geometry.padding_y)
        .w_full()
        .h(header_geometry.height)
        .child(
            h_flex()
                .group("buffer-header-group")
                .size_full()
                .flex_basis(Length::Definite(DefiniteLength::Fraction(0.667)))
                .px(px(8.))
                .gap(px(8.))
                .rounded(GLASS_RADIUS_MEDIUM)
                .bg(raised_fill(cx))
                .when(is_folded_focused, |s| {
                    s.shadow(vec![keyboard_focus_ring(colors.border_focused)])
                })
                .hover(|s| s.bg(fills.open))
                .map(|header| {
                    let editor = editor.clone();
                    let buffer_id = for_excerpt.buffer_id();

                    header.child(
                        div().flex_none().w(px(16.)).flex().justify_center().child(
                            Disclosure::new("toggle-buffer-fold", !is_folded)
                                .tooltip({
                                    let focus_handle = focus_handle.clone();
                                    let is_folded_for_tooltip = is_folded;
                                    move |_window, cx| {
                                        Tooltip::with_meta_in(
                                            if is_folded_for_tooltip {
                                                "Unfold Excerpt"
                                            } else {
                                                "Fold Excerpt"
                                            },
                                            Some(&ToggleFold),
                                            format!(
                                                "{} to toggle all",
                                                text_for_keystroke(&Modifiers::alt(), "click", cx)
                                            ),
                                            &focus_handle,
                                            cx,
                                        )
                                    }
                                })
                                .on_click(move |event, window, cx| {
                                    if event.modifiers().alt {
                                        editor.update(cx, |editor, cx| {
                                            editor.toggle_fold_all(&ToggleFoldAll, window, cx);
                                        });
                                    } else {
                                        if is_folded {
                                            editor.update(cx, |editor, cx| {
                                                editor.unfold_buffer(buffer_id, cx);
                                            });
                                        } else {
                                            editor.update(cx, |editor, cx| {
                                                editor.fold_buffer(buffer_id, cx);
                                            });
                                        }
                                    }
                                }),
                        ),
                    )
                })
                .children(
                    editor_read
                        .addons
                        .values()
                        .filter_map(|addon| {
                            addon.render_buffer_header_controls(for_excerpt, buffer, window, cx)
                        })
                        .take(1),
                )
                .child(
                    h_flex()
                        .cursor_pointer()
                        .id("path_header_block")
                        .min_w_0()
                        .size_full()
                        .gap(px(8.))
                        .justify_between()
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .min_w_0()
                                .flex_grow_1()
                                .gap(px(8.))
                                .overflow_hidden()
                                .map(|path_header| {
                                    let filename = filename
                                        .map(SharedString::from)
                                        .unwrap_or_else(|| MultiBuffer::DEFAULT_TITLE.into());

                                    let full_path = match parent_path.as_deref() {
                                        Some(parent) if !parent.is_empty() => {
                                            format!("{}{}", parent, filename.as_str())
                                        }
                                        _ => filename.as_str().to_string(),
                                    };

                                    path_header
                                        .child(
                                            div()
                                                .min_w_0()
                                                .debug_selector(|| "buffer_header_filename".into())
                                                .child(ButtonLike::new("filename-button")
                                                .style(ButtonStyle::Transparent)
                                                .hug_content()
                                                .shrinkable()
                                                .child(
                                                    h_flex()
                                                        .debug_selector(|| {
                                                            "file-head-file-name".into()
                                                        })
                                                        .min_w_0()
                                                        .gap(px(8.))
                                                        .when(
                                                            ItemSettings::get_global(cx).file_icons,
                                                            |this| {
                                                                let path = std::path::Path::new(
                                                                    filename.as_str(),
                                                                );
                                                                let icon =
                                                                    FileIcons::get_icon(path, cx)
                                                                        .unwrap_or_default();

                                                                this.child(
                                                                    Icon::from_path(icon)
                                                                        .color(Color::Muted),
                                                                )
                                                            },
                                                        )
                                                        .child(
                                                            Label::new(filename)
                                                                .single_line()
                                                                .truncate()
                                                                .color(file_status_label_color(
                                                                    file_status,
                                                                ))
                                                                .when(
                                                                    file_status.is_some_and(|s| {
                                                                        s.is_deleted()
                                                                    }),
                                                                    |label| label.strikethrough(),
                                                                ),
                                                        ),
                                                )
                                                .tooltip(move |_, cx| {
                                                    Tooltip::with_meta(
                                                        "Open File",
                                                        None,
                                                        full_path.clone(),
                                                        cx,
                                                    )
                                                })
                                                .on_click(window.listener_for(editor, {
                                                    let jump_data = jump_data.clone();
                                                    move |editor, e: &ClickEvent, window, cx| {
                                                        editor.open_excerpts_common(
                                                            Some(jump_data.clone()),
                                                            e.modifiers().secondary(),
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                })),
                                        ),
                                        )
                                        // The name keeps its width: the path and what follows it get what is left.
                                        .child(
                                            h_flex()
                                                .w(px(0.))
                                                .flex_grow_1()
                                                .min_w_0()
                                                .gap(px(8.))
                                                .overflow_hidden()
                                                .when_some(parent_path, |then, path| {
                                            then.child(
                                                div().min_w_0().flex_shrink(1000.).child(
                                                    Label::new(path)
                                                        .size(LabelSize::Small)
                                                        .truncate()
                                                        .color(Color::Placeholder),
                                                ),
                                            )
                                        })
                                        .when(!is_read_only, |then| {
                                            then.when_some(indicator, |then, indicator| {
                                                then.child(indicator)
                                            })
                                        })
                                        .when(!buffer.capability.editable(), |el| {
                                            el.child(
                                                Icon::new(IconName::FileLock)
                                                    .size(header_geometry.lock_size)
                                                    .color(Color::Placeholder),
                                            )
                                        })
                                        .when_some(breadcrumbs, |then, breadcrumbs| {
                                            then.child(render_breadcrumb_text(
                                                breadcrumbs,
                                                None,
                                                editor_handle,
                                                true,
                                                window,
                                                cx,
                                            ))
                                        })
                                        )
                                }),
                        )
                        .child(
                            h_flex()
                                .min_w_0()
                                .flex_shrink(1000.)
                                .gap(px(8.))
                                .when_some(diff_stat, |this, (added, removed)| {
                                    let ui_font_size =
                                        theme_settings::ThemeSettings::get_global(cx)
                                            .ui_font_size(cx);
                                    this.child(WithRemSize::new(ui_font_size).child(DiffStat::new(
                                        ("buffer-header-diff-stat", buffer_id.to_proto()),
                                        added as usize,
                                        removed as usize,
                                    )))
                                })
                                .when(show_open_file_button, |this| {
                                    // Without room for all of it the button wraps out of
                                    // sight; the file name opens the file too.
                                    this.child(
                                        h_flex()
                                            .h(px(22.))
                                            .min_w_0()
                                            .flex_wrap()
                                            .overflow_hidden()
                                            .child(div().h(px(22.)))
                                            .child(
                                                Button::new("open-file-button", "Open File")
                                                    .style(ButtonStyle::Ghost)
                                                    .color(Color::Muted)
                                                    .when(is_selected, |this| {
                                                        this.key_binding(KeyBinding::for_action_in(
                                                            &OpenExcerpts,
                                                            &focus_handle,
                                                            cx,
                                                        ))
                                                    })
                                                    .on_click(window.listener_for(editor, {
                                                        let jump_data = jump_data.clone();
                                                        move |editor, e: &ClickEvent, window, cx| {
                                                            editor.open_excerpts_common(
                                                                Some(jump_data.clone()),
                                                                e.modifiers().secondary(),
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                    })),
                                            ),
                                    )
                                })
                                .children(
                                    editor_read
                                        .addons
                                        .values()
                                        .filter_map(|addon| {
                                            addon.render_buffer_header_trailing_controls(
                                                for_excerpt,
                                                buffer,
                                                window,
                                                cx,
                                            )
                                        })
                                        .take(1),
                                ),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(window.listener_for(editor, {
                            let buffer_id = for_excerpt.buffer_id();
                            move |editor, e: &ClickEvent, window, cx| {
                                if e.modifiers().alt {
                                    editor.toggle_fold_all(&ToggleFoldAll, window, cx);
                                    return;
                                }

                                if is_folded {
                                    editor.unfold_buffer(buffer_id, cx);
                                } else {
                                    editor.fold_buffer(buffer_id, cx);
                                }
                            }
                        })),
                ),
        );

    let file = buffer.file().cloned();
    let editor = editor.clone();
    let buffer_snapshot = buffer.clone();

    right_click_menu(("buffer-header-context-menu", buffer_id.to_proto()))
        .trigger(move |_, _, _| header)
        .menu(move |window, cx| {
            let menu_context = focus_handle.clone();
            let editor = editor.clone();
            let file = file.clone();
            let buffer_snapshot = buffer_snapshot.clone();
            ContextMenu::build(window, cx, move |mut menu, window, cx| {
                let (abs_path, relative_path, reveal_in_project_panel, parent_abs_path) =
                    if let Some(file) = file.as_ref() {
                        let local_abs_path = file.as_local().map(|local| local.abs_path(cx));
                        if let Some(project) = editor.read(cx).project()
                            && let Some(worktree) =
                                project.read(cx).worktree_for_id(file.worktree_id(cx), cx)
                        {
                            let path_style = file.path_style(cx);
                            let worktree = worktree.read(cx);
                            let relative_path = file.path();
                            let entry_for_path = worktree.entry_for_path(relative_path);
                            let abs_path = entry_for_path
                                .map(|e| {
                                    e.canonical_path.as_deref().map_or_else(
                                        || worktree.absolutize(relative_path),
                                        Path::to_path_buf,
                                    )
                                })
                                .or_else(|| local_abs_path.clone());
                            let has_relative_path =
                                worktree.root_entry().is_some_and(Entry::is_dir);
                            let parent_abs_path = abs_path
                                .as_ref()
                                .and_then(|abs_path| Some(abs_path.parent()?.to_path_buf()));
                            let relative_path = has_relative_path
                                .then(|| relative_path.display(path_style).to_string());
                            let visible_in_project_panel =
                                relative_path.is_some() && worktree.is_visible();
                            let reveal_in_project_panel = entry_for_path
                                .filter(|_| visible_in_project_panel)
                                .map(|entry| entry.id);
                            (
                                abs_path,
                                relative_path,
                                reveal_in_project_panel,
                                parent_abs_path,
                            )
                        } else {
                            let parent_abs_path = local_abs_path
                                .as_ref()
                                .and_then(|abs_path| Some(abs_path.parent()?.to_path_buf()));
                            (local_abs_path, None, None, parent_abs_path)
                        }
                    } else {
                        (None, None, None, None)
                    };

                menu = menu
                    .when_some(abs_path, |menu, abs_path| {
                        menu.entry(
                            "Copy Path",
                            Some(Box::new(zed_actions::workspace::CopyPath)),
                            window.handler_for(&editor, move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    abs_path.to_string_lossy().into_owned(),
                                ));
                            }),
                        )
                    })
                    .when_some(relative_path, |menu, relative_path| {
                        menu.entry(
                            "Copy Relative Path",
                            Some(Box::new(zed_actions::workspace::CopyRelativePath)),
                            window.handler_for(&editor, move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    relative_path.clone(),
                                ));
                            }),
                        )
                    })
                    .when(
                        reveal_in_project_panel.is_some() || parent_abs_path.is_some(),
                        |menu| menu.separator(),
                    )
                    .when_some(reveal_in_project_panel, |menu, entry_id| {
                        menu.entry(
                            "Reveal In Project Panel",
                            Some(Box::new(RevealInProjectPanel::default())),
                            window.handler_for(&editor, move |editor, _, cx| {
                                if let Some(project) = &mut editor.project {
                                    project.update(cx, |_, cx| {
                                        cx.emit(project::Event::RevealInProjectPanel(entry_id))
                                    });
                                }
                            }),
                        )
                    })
                    .when_some(parent_abs_path, |menu, parent_abs_path| {
                        menu.entry(
                            "Open in Terminal",
                            Some(Box::new(OpenInTerminal)),
                            window.handler_for(&editor, move |_, window, cx| {
                                window.dispatch_action(
                                    OpenTerminal {
                                        working_directory: parent_abs_path.clone(),
                                        local: false,
                                    }
                                    .boxed_clone(),
                                    cx,
                                );
                            }),
                        )
                    });

                menu = editor.update(cx, |editor, cx| {
                    let mut menu = menu;
                    for addon in editor.addons.values() {
                        menu = addon.extend_buffer_header_context_menu(
                            menu,
                            &buffer_snapshot,
                            window,
                            cx,
                        );
                    }
                    menu
                });

                menu.context(menu_context)
            })
        })
}

pub fn file_status_label_color(file_status: Option<FileStatus>) -> Color {
    file_status.map_or(Color::Default, |status| {
        if status.is_conflicted() {
            Color::Conflict
        } else if status.is_modified() {
            Color::Modified
        } else if status.is_deleted() {
            Color::Deleted
        } else if status.is_created() {
            Color::Created
        } else {
            Color::Default
        }
    })
}
