use std::path::PathBuf;

use gpui::{AnyElement, App, ElementId, WeakEntity};
use menu::Confirm;
use ui::Tooltip;
use ui::prelude::*;

use super::Inspector;

/// "1 Note" or "3 Notes": the tooltip of a file's note count.
pub(super) fn notes_label(count: usize) -> String {
    if count == 1 {
        "1 Note".to_string()
    } else {
        format!("{count} Notes")
    }
}

/// The small icon with the number of notes a file has, shared by the file's
/// header in the diff and its row in the changed files list. It is a tab
/// stop; activating it (click or Enter/Space) shows the Changes tab and
/// goes to the file's first note in the diff, unfolding it if needed.
pub(super) fn note_count_badge(
    id: ElementId,
    selector: String,
    count: usize,
    path: PathBuf,
    inspector: WeakEntity<Inspector>,
    cx: &App,
) -> AnyElement {
    let focus = cx.focus_handle().tab_index(0isize).tab_stop(true);
    let focus_for_button = focus.clone();
    let inspector_for_click = inspector.clone();
    let click_path = path.clone();
    let button = Button::new(id, count.to_string())
        .style(ButtonStyle::Ghost)
        .size(ButtonSize::Compact)
        .color(Color::Muted)
        .label_size(LabelSize::Small)
        .start_icon(Icon::new(IconName::Chat).size(IconSize::XSmall))
        .track_focus(&focus_for_button)
        .tab_index(0isize)
        .tooltip(Tooltip::text(notes_label(count)))
        .on_click(move |_, _window, cx| {
            cx.stop_propagation();
            let path = click_path.clone();
            if let Some(inspector) = inspector_for_click.upgrade() {
                _window.defer(cx, move |window, cx| {
                    inspector.update(cx, |inspector, cx| {
                        inspector.show_first_note(&path, window, cx);
                    });
                });
            }
        });
    h_flex()
        .flex_none()
        .track_focus(&focus)
        .debug_selector(move || selector)
        .on_action(move |_: &Confirm, window, cx| {
            cx.stop_propagation();
            let path = path.clone();
            if let Some(inspector) = inspector.upgrade() {
                window.defer(cx, move |window, cx| {
                    inspector.update(cx, |inspector, cx| {
                        inspector.show_first_note(&path, window, cx);
                    });
                });
            }
        })
        .child(button)
        .into_any_element()
}
