use git::repository::RepoPath;
use gpui::{AnyElement, App, FocusHandle, SharedString};
use ui::{KeyBinding, prelude::*};
use workspace::CloseActiveItem;

/// What the diff says when it has nothing to show. A changed file that can't be opened as text,
/// such as a binary one, is named instead of claiming that nothing changed.
pub(super) fn empty_state(
    empty_label: SharedString,
    not_shown: &[RepoPath],
    remote_button: Option<AnyElement>,
    keybinding_focus_handle: FocusHandle,
    cx: &App,
) -> impl IntoElement {
    let (label, selector) = if not_shown.is_empty() {
        (empty_label, "diff_no_changes")
    } else {
        let names = not_shown
            .iter()
            .map(|path| path.as_unix_str())
            .collect::<Vec<_>>()
            .join(", ");
        (
            format!("Changed, but can't be shown as text: {names}").into(),
            "diff_changes_not_shown",
        )
    };
    v_flex()
        .gap_1()
        .child(
            h_flex()
                .justify_around()
                .debug_selector(move || selector.to_string())
                .child(Label::new(label)),
        )
        .map(|el| match remote_button {
            Some(button) => el.child(h_flex().justify_around().child(button)),
            None => el.child(
                h_flex()
                    .justify_around()
                    .child(Label::new("Remote up to date")),
            ),
        })
        .child(
            h_flex().justify_around().mt_1().child(
                Button::new("project-diff-close-button", "Close")
                    .key_binding(KeyBinding::for_action_in(
                        &CloseActiveItem::default(),
                        &keybinding_focus_handle,
                        cx,
                    ))
                    .on_click(move |_, window, cx| {
                        window.focus(&keybinding_focus_handle, cx);
                        window.dispatch_action(Box::new(CloseActiveItem::default()), cx);
                    }),
            ),
        )
}
