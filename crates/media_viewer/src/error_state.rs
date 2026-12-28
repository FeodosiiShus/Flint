use std::path::PathBuf;

use gpui::AnyElement;
use ui::{EmptyState, KeyBinding, prelude::*};

pub(crate) fn media_error_state(
    title: SharedString,
    reason: SharedString,
    path: Option<PathBuf>,
    warning_color: Color,
    action_id: &'static str,
    key_binding: Option<KeyBinding>,
) -> AnyElement {
    let mut state = EmptyState::new(IconName::XCircle, title)
        .icon_color(warning_color)
        .detail(reason);
    if let Some(path) = path {
        state = state.action(
            Button::new(action_id, "Open in Default App")
                .size(ButtonSize::Medium)
                .style(ButtonStyle::Secondary)
                .key_binding(key_binding)
                .on_click(move |_, _, cx| workspace::system_open::open_with_system(&path, cx)),
        );
    }
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .child(state)
        .into_any_element()
}
