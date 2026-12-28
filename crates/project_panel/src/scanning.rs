use gpui::{App, Context};
use util::ResultExt;

use crate::ProjectPanel;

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
        if self.scanning {
            return false;
        }
        let project = self.project.read(cx);
        self.state.visible_entries.iter().all(|visible| {
            project
                .worktree_for_id(visible.worktree_id, cx)
                .is_some_and(|worktree| {
                    let worktree = worktree.read(cx);
                    worktree.root_entry().is_some_and(|root| root.is_dir())
                        && visible.entries.len() <= 1
                        && visible
                            .entries
                            .first()
                            .is_none_or(|entry| entry.path.is_empty())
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

    #[test]
    fn the_loading_line_belongs_to_the_first_scan_only() {
        assert!(is_first_scan(1, 0));
        assert!(!is_first_scan(0, 0));
        assert!(!is_first_scan(2, 1));
        assert!(!is_first_scan(3, 1));
    }
}
