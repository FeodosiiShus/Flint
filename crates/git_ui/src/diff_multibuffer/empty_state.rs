use git::repository::RepoPath;
use gpui::{AnyElement, App, FocusHandle, SharedString};
use ui::{EmptyState, IconName, KeyBinding, prelude::*};
use workspace::CloseActiveItem;

/// What the diff says when it has nothing to show. A changed file that can't be opened as text,
/// such as a binary one, is named instead of claiming that nothing changed.
pub(super) fn empty_state(
    empty_label: SharedString,
    not_shown: &[RepoPath],
    is_error: bool,
    remote_button: Option<AnyElement>,
    keybinding_focus_handle: FocusHandle,
    cx: &App,
) -> impl IntoElement {
    let (label, selector, icon, detail) = if not_shown.is_empty() {
        let detail = remote_button
            .is_none()
            .then(|| SharedString::from("Remote up to date"));
        let icon = if is_error {
            IconName::Warning
        } else {
            IconName::GitCommit
        };
        (empty_label, "diff_no_changes", icon, detail)
    } else {
        let names = not_shown
            .iter()
            .map(|path| path.as_unix_str())
            .collect::<Vec<_>>()
            .join(", ");
        let detail = remote_button
            .is_none()
            .then(|| SharedString::from("Remote up to date"));
        (
            format!("Changed, but can't be shown as text: {names}").into(),
            "diff_changes_not_shown",
            IconName::Image,
            detail,
        )
    };
    let close_button = Button::new("project-diff-close-button", "Close")
        .size(ButtonSize::Medium)
        .style(ButtonStyle::Secondary)
        .key_binding(KeyBinding::for_action_in(
            &CloseActiveItem::default(),
            &keybinding_focus_handle,
            cx,
        ))
        .on_click(move |_, window, cx| {
            window.focus(&keybinding_focus_handle, cx);
            window.dispatch_action(Box::new(CloseActiveItem::default()), cx);
        });
    let state = EmptyState::new(icon, label).action(close_button);
    let state = match detail {
        Some(detail) => state.detail(detail),
        None => state,
    };
    div()
        .debug_selector(move || selector.to_string())
        .relative()
        .size_full()
        .child(state)
        .when_some(remote_button, |this, button| {
            this.child(div().absolute().top(px(12.)).right(px(12.)).child(button))
        })
}
