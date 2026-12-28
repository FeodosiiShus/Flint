use editor::Editor;
use gpui::{Action, App, Entity, FocusHandle, Window};
use settings::Settings;

use super::SearchEverywhereDelegate;

fn active_editor(delegate: &SearchEverywhereDelegate, cx: &App) -> Option<Entity<Editor>> {
    delegate
        .workspace
        .upgrade()?
        .read(cx)
        .active_item_as::<Editor>(cx)
}

pub(super) fn toggle_state(
    delegate: &SearchEverywhereDelegate,
    action: &dyn Action,
    cx: &App,
) -> Option<bool> {
    match action.name() {
        "editor::ToggleSoftWrap" => active_editor(delegate, cx).map(|editor| {
            let editor = editor.read(cx);
            !matches!(
                editor.soft_wrap_mode(cx),
                editor::SoftWrap::None | editor::SoftWrap::GitDiff
            )
        }),
        "editor::ToggleLineNumbers" => {
            active_editor(delegate, cx).map(|editor| editor.read(cx).line_numbers_enabled(cx))
        }
        "editor::ToggleRelativeLineNumbers" => active_editor(delegate, cx).map(|editor| {
            !matches!(
                editor.read(cx).relative_line_numbers(cx),
                settings::RelativeLineNumbers::Disabled
            )
        }),
        "editor::ToggleBreadcrumb" => {
            active_editor(delegate, cx).map(|editor| editor.read(cx).breadcrumbs_visible())
        }
        "editor::ToggleTabBar" => Some(workspace::TabBarSettings::get_global(cx).show),
        "workspace::ToggleLeftDock" => delegate
            .workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).left_dock().read(cx).is_open()),
        "workspace::ToggleRightDock" => delegate
            .workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).right_dock().read(cx).is_open()),
        "workspace::ToggleBottomDock" => delegate
            .workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).bottom_dock().read(cx).is_open()),
        "search_everywhere::ToggleNonProjectItems" => Some(delegate.include_non_project_items),
        _ => None,
    }
}

pub(super) fn dispatch_toggle(
    action: &dyn Action,
    previous_focus_handle: &FocusHandle,
    query_focus_handle: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    previous_focus_handle.dispatch_action(action, window, cx);
    query_focus_handle.focus(window, cx);
}
