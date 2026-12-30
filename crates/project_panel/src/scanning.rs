use gpui::{App, Context};
use settings::Settings as _;
use util::ResultExt;

use crate::{ProjectPanel, project_panel_settings::ProjectPanelSettings};

fn is_first_scan(scan_id: usize, completed_scan_id: usize) -> bool {
    completed_scan_id == 0 && scan_id > 0
}

impl ProjectPanel {
    fn scanning_worktree(&self, cx: &App) -> bool {
        let project = self.project.read(cx);
        self.state.visible_entries.iter().any(|visible| {
            project
                .worktree_for_id(visible.worktree_id, cx)
                .is_some_and(|worktree| {
                    let worktree = worktree.read(cx);
                    is_first_scan(worktree.scan_id(), worktree.completed_scan_id())
                })
        })
    }

    pub(super) fn shows_empty_folder(&self, cx: &App) -> bool {
        if self.scanning || self.scanning_worktree(cx) {
            return false;
        }
        let settings = ProjectPanelSettings::get_global(cx);
        let project = self.project.read(cx);
        self.state.visible_entries.iter().all(|visible| {
            project
                .worktree_for_id(visible.worktree_id, cx)
                .is_some_and(|worktree| {
                    let worktree = worktree.read(cx);
                    worktree.root_entry().is_some_and(|root| {
                        root.is_dir()
                            && visible.entries.len() <= 1
                            && visible
                                .entries
                                .first()
                                .is_none_or(|entry| entry.path.is_empty())
                            && worktree.child_entries(&root.path).all(|child| {
                                (settings.hide_gitignore && child.is_ignored)
                                    || (settings.hide_hidden && child.is_hidden)
                            })
                    })
                })
        })
    }

    pub(super) fn refresh_scanning(&mut self, cx: &mut Context<Self>) {
        let scanning = self.scanning_worktree(cx);
        if scanning == self.scanning && (!scanning || self.scan_wait_task.is_some()) {
            return;
        }
        if !scanning {
            self.scanning = false;
            self.scan_wait_task = None;
            cx.notify();
            return;
        }
        let scans = self.project.update(cx, |project, cx| {
            let worktrees = project.visible_worktrees(cx).collect::<Vec<_>>();
            worktrees
                .into_iter()
                .filter_map(|worktree| {
                    let scan_id = worktree.read(cx).scan_id();
                    let first_scan = {
                        let worktree = worktree.read(cx);
                        is_first_scan(scan_id, worktree.completed_scan_id())
                    };
                    first_scan.then(|| {
                        worktree.update(cx, |worktree, _| worktree.wait_for_snapshot(scan_id))
                    })
                })
                .collect::<Vec<_>>()
        });
        if scans.is_empty() {
            return;
        }
        self.scanning = true;
        self.scan_wait_task = Some(cx.spawn(async move |this, cx| {
            for scan in scans {
                scan.await.log_err();
            }
            this.update(cx, |this, cx| {
                this.scan_wait_task = None;
                this.refresh_scanning(cx);
            })
            .log_err();
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::is_first_scan;
    use crate::NewFile;
    use crate::project_panel_tests::{
        entry_row_bounds, find_project_entry, init_test, open_panel_with_tree,
    };
    use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
    use serde_json::json;

    #[test]
    fn the_loading_line_belongs_to_the_first_scan_only() {
        assert!(is_first_scan(1, 0));
        assert!(!is_first_scan(0, 0));
        assert!(!is_first_scan(2, 1));
        assert!(!is_first_scan(3, 1));
    }

    fn shown_text(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, cx| {
            let mut shown = Vec::new();
            for node in window.read_accessibility_tree(cx) {
                if let Some(label) = node.label() {
                    shown.push(label.to_string());
                }
                if let Some(value) = node.value() {
                    shown.push(value.to_string());
                }
            }
            shown
        })
    }

    #[gpui::test]
    async fn collapsing_a_non_empty_root_does_not_say_the_folder_is_empty(cx: &mut TestAppContext) {
        init_test(cx);
        {
            let (panel, mut cx) = open_panel_with_tree(
                json!({
                    "package.json": "",
                    "README.md": "",
                    "src": { "main.rs": "" },
                }),
                size(px(800.), px(300.)),
                cx,
            )
            .await;
            let cx = &mut cx;
            let root_id = find_project_entry(&panel, "root", cx).expect("the root is in the tree");
            assert!(
                shown_text(cx).iter().any(|text| text == "src"),
                "the panel shows the project files before the root header is clicked"
            );
            let root_bounds = panel.read_with(cx, |panel, _| entry_row_bounds(panel, root_id));
            cx.simulate_click(root_bounds.center(), Modifiers::none());
            cx.run_until_parked();
            assert!(
                !shown_text(cx)
                    .iter()
                    .any(|text| text == "This folder is empty"),
                "collapsing a non-empty root must not say the folder is empty"
            );
            let root_bounds = panel.read_with(cx, |panel, _| entry_row_bounds(panel, root_id));
            cx.simulate_click(root_bounds.center(), Modifiers::none());
            cx.run_until_parked();
            let shown = shown_text(cx);
            assert!(
                shown.iter().any(|text| text == "src")
                    && shown.iter().any(|text| text == "package.json")
                    && shown.iter().any(|text| text == "README.md"),
                "clicking the root header again shows the files again: {shown:?}"
            );
            assert!(
                !shown.iter().any(|text| text == "This folder is empty"),
                "an expanded non-empty root must not say the folder is empty: {shown:?}"
            );
        }
        {
            let (panel, mut cx) =
                open_panel_with_tree(json!({}), size(px(800.), px(300.)), cx).await;
            let cx = &mut cx;
            assert!(
                shown_text(cx)
                    .iter()
                    .any(|text| text == "This folder is empty"),
                "a truly empty folder still says it is empty"
            );
            panel.update_in(cx, |panel, window, cx| {
                panel.focus_handle.focus(window, cx);
            });
            cx.dispatch_action(NewFile);
            cx.run_until_parked();
            assert!(
                !shown_text(cx)
                    .iter()
                    .any(|text| text == "This folder is empty"),
                "starting a new file in an empty folder hides the empty message while the name field is open"
            );
        }
    }
}
