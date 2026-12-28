use git::repository::RepoPath;
use gpui::{AnyElement, App, FocusHandle, SharedString};
use project::git_store::diff_buffer_list::DiffBase;
use ui::{EmptyState, IconName, KeyBinding, prelude::*};
use workspace::CloseActiveItem;

/// What the diff says when it has nothing to show. A changed file that can't be opened as text,
/// such as a binary one, is named instead of claiming that nothing changed.
pub(super) fn empty_state(
    empty_label: SharedString,
    not_shown: &[RepoPath],
    is_error: bool,
    diff_base: &DiffBase,
    remote_button: Option<AnyElement>,
    keybinding_focus_handle: FocusHandle,
    cx: &App,
) -> impl IntoElement {
    let compares_with_head_index_or_staged = matches!(
        diff_base,
        DiffBase::Head | DiffBase::Index | DiffBase::Staged
    );
    let detail = (!is_error && compares_with_head_index_or_staged && remote_button.is_none())
        .then(|| SharedString::from("Remote up to date"));
    let (label, selector, icon) = if not_shown.is_empty() {
        let icon = if is_error {
            IconName::Warning
        } else {
            IconName::GitCommit
        };
        (empty_label, "diff_no_changes", icon)
    } else {
        let names = not_shown
            .iter()
            .map(|path| path.as_unix_str())
            .collect::<Vec<_>>()
            .join(", ");
        (
            format!("Changed, but can't be shown as text: {names}").into(),
            "diff_changes_not_shown",
            IconName::Image,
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
    let state = EmptyState::new(icon, label)
        .when(is_error, |state| state.icon_color(Color::Warning))
        .action(close_button);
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
