//! What a row of the tree says about its entry.

use super::EntryDetails;
use git::status::GitSummary;
use gpui::{Div, Role, Stateful, StatefulInteractiveElement as _, Window};
use ui::{Color, prelude::*};

/// Tells assistive technology what the row stands for.
pub(super) fn describe(
    row: Stateful<Div>,
    details: &EntryDetails,
    is_selected: bool,
    window: &Window,
) -> Stateful<Div> {
    row.role(Role::TreeItem)
        .when(window.is_a11y_active(), |row| {
            row.aria_label(details.filename.clone())
        })
        .aria_selected(is_selected)
        .aria_level(details.depth + 1)
        .when(details.kind.is_dir(), |row| {
            row.aria_expanded(details.is_expanded)
        })
}

pub(super) fn git_status_indicator(git_status: GitSummary) -> Option<(&'static str, Color)> {
    if git_status.conflict > 0 {
        return Some(("!", Color::Conflict));
    }
    if git_status.untracked > 0 {
        return Some(("U", Color::Created));
    }
    if git_status.worktree.deleted > 0 {
        return Some(("D", Color::Deleted));
    }
    if git_status.worktree.modified > 0 {
        return Some(("M", Color::Modified));
    }
    if git_status.index.deleted > 0 {
        return Some(("D", Color::Deleted));
    }
    if git_status.index.modified > 0 {
        return Some(("M", Color::Modified));
    }
    if git_status.index.added > 0 {
        return Some(("A", Color::Created));
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::{ProjectPanel, project_panel_tests::*};
    use gpui::VisualTestContext;
    use project::{FakeFs, Project};
    use serde_json::json;
    use workspace::MultiWorkspace;

    #[gpui::test]
    async fn test_screen_readers_can_read_the_rows(cx: &mut gpui::TestAppContext) {
        init_test_with_editor(cx);

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/project_root",
            json!({ "folder": { "inside.rs": "" }, "closed": { "hidden.rs": "" }, "notes.txt": "" }),
        )
        .await;
        let project = Project::test(fs.clone(), ["/project_root".as_ref()], cx).await;
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(cx, |workspace, window, cx| {
            let panel = ProjectPanel::new(workspace, window, cx);
            workspace.add_panel(panel.clone(), window, cx);
            workspace.open_panel::<ProjectPanel>(window, cx);
            panel
        });
        cx.run_until_parked();
        toggle_expand_dir(&panel, "project_root/folder", cx);
        select_path(&panel, "project_root/notes.txt", cx);
        cx.run_until_parked();

        let rows = cx.update(|window, cx| {
            window
                .read_accessibility_tree(cx)
                .iter()
                .filter(|node| node.role() == gpui::Role::TreeItem)
                .map(|node| {
                    (
                        node.label().unwrap_or_default().to_string(),
                        node.is_expanded(),
                        node.is_selected() == Some(true),
                    )
                })
                .collect::<Vec<_>>()
        });
        for row in [
            ("closed", Some(false), false),
            ("folder", Some(true), false),
            ("inside.rs", None, false),
            ("notes.txt", None, true),
        ] {
            let (name, is_expanded, is_selected) = row;
            assert!(
                rows.contains(&(name.to_string(), is_expanded, is_selected)),
                "{row:?} is not in {rows:?}"
            );
        }
    }
}
