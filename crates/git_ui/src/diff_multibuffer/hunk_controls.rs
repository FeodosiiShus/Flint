use buffer_diff::DiffHunkStatus;
use editor::{
    Direction, Editor, ToPoint as _,
    actions::{GoToHunk, GoToPreviousHunk},
};
use gpui::{AnyElement, App, Entity, Focusable, Pixels};
use std::ops::Range;
use ui::{Tooltip, prelude::*};

const HUNK_PLATE_HEIGHT: Pixels = px(26.);
const HUNK_PLATE_INSET: Pixels = px(2.);
const HUNK_PLATE_GAP: Pixels = px(2.);
const HUNK_PLATE_EDGE_MARGIN: Pixels = px(2.);

pub(crate) fn hunk_controls(
    line_height: Pixels,
    cx: &App,
    children: Vec<AnyElement>,
) -> AnyElement {
    h_flex()
        .h(line_height)
        .mr(HUNK_PLATE_EDGE_MARGIN)
        .items_start()
        .justify_end()
        .block_mouse_except_scroll()
        .child(
            h_flex()
                .h(HUNK_PLATE_HEIGHT)
                .p(HUNK_PLATE_INSET)
                .gap(HUNK_PLATE_GAP)
                .tooltip_surface(cx)
                .children(children),
        )
        .into_any_element()
}

pub(crate) fn stage_toggle_button(
    stage: bool,
    row: u32,
    status: &DiffHunkStatus,
    hunk_range: Range<editor::Anchor>,
    editor: &Entity<Editor>,
) -> AnyElement {
    let hunk_range = hunk_range.start..hunk_range.start;
    let (id, label, tooltip) = if stage {
        (("stage", row as u64), "Stage", "Stage Hunk")
    } else {
        (("unstage", row as u64), "Unstage", "Unstage Hunk")
    };
    let selector = if stage { "stage" } else { "unstage" };
    div()
        .debug_selector(move || format!("{selector}-hunk-{row}"))
        .child(
            Button::new(id, label)
                .loading(status.is_pending())
                .tooltip(Tooltip::text(tooltip))
                .on_click({
                    let editor = editor.clone();
                    move |_event, window, cx| {
                        editor.update(cx, |editor, cx| {
                            editor.stage_or_unstage_diff_hunks(
                                stage,
                                vec![hunk_range.clone()],
                                window,
                                cx,
                            );
                        });
                    }
                }),
        )
        .into_any_element()
}

pub(crate) fn restore_hunk_button(
    row: u32,
    status: &DiffHunkStatus,
    hunk_range: Range<editor::Anchor>,
    is_created_file: bool,
    editor: &Entity<Editor>,
) -> AnyElement {
    div()
        .debug_selector(move || format!("restore-hunk-{row}"))
        .child(
            Button::new(("restore", row as u64), "Restore")
                .loading(status.is_pending())
                .tooltip(Tooltip::text("Restore Hunk"))
                .on_click({
                    let editor = editor.clone();
                    move |_event, window, cx| {
                        editor.update(cx, |editor, cx| {
                            let snapshot = editor.buffer().read(cx).snapshot(cx);
                            let hunks: Vec<_> = editor
                                .diff_hunks_in_ranges(std::slice::from_ref(&hunk_range), &snapshot)
                                .collect();
                            if !hunks.is_empty() {
                                editor.apply_restore(hunks, window, cx);
                            }
                        });
                    }
                })
                .disabled(is_created_file),
        )
        .into_any_element()
}

pub(crate) fn previous_hunk_button(
    row: u32,
    hunk_range: Range<editor::Anchor>,
    editor: &Entity<Editor>,
    cx: &App,
) -> AnyElement {
    let focus_handle = editor.focus_handle(cx);
    IconButton::new(("prev-hunk", row as u64), IconName::ArrowUp)
        .icon_size(IconSize::Small)
        .tooltip(Tooltip::for_action_title_in(
            "Previous Hunk",
            &GoToPreviousHunk,
            &focus_handle,
        ))
        .on_click({
            let editor = editor.clone();
            move |_event, window, cx| {
                editor.update(cx, |editor, cx| {
                    let snapshot = editor.snapshot(window, cx);
                    let point = hunk_range.start.to_point(&snapshot.buffer_snapshot());
                    editor.go_to_hunk_before_or_after_position(
                        &snapshot,
                        point,
                        Direction::Prev,
                        true,
                        window,
                        cx,
                    );
                    editor.expand_selected_diff_hunks(cx);
                });
            }
        })
        .into_any_element()
}

pub(crate) fn next_hunk_button(
    row: u32,
    hunk_range: Range<editor::Anchor>,
    editor: &Entity<Editor>,
    cx: &App,
) -> AnyElement {
    let focus_handle = editor.focus_handle(cx);
    IconButton::new(("next-hunk", row as u64), IconName::ArrowDown)
        .icon_size(IconSize::Small)
        .tooltip(Tooltip::for_action_title_in(
            "Next Hunk",
            &GoToHunk,
            &focus_handle,
        ))
        .on_click({
            let editor = editor.clone();
            move |_event, window, cx| {
                editor.update(cx, |editor, cx| {
                    let snapshot = editor.snapshot(window, cx);
                    let position = hunk_range.end.to_point(&snapshot.buffer_snapshot());
                    editor.go_to_hunk_before_or_after_position(
                        &snapshot,
                        position,
                        Direction::Next,
                        true,
                        window,
                        cx,
                    );
                    editor.expand_selected_diff_hunks(cx);
                });
            }
        })
        .into_any_element()
}
