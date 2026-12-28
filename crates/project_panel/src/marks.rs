use super::*;
use std::cell::OnceCell;

#[derive(Default, Debug, Clone)]
pub(super) struct Marks {
    entries: Vec<SelectedEntry>,
    counts: HashMap<SelectedEntry, usize>,
    snapshot: OnceCell<Arc<[SelectedEntry]>>,
}

impl Marks {
    pub(super) fn contains(&self, entry: &SelectedEntry) -> bool {
        self.counts.contains_key(entry)
    }

    pub(super) fn snapshot(&self) -> Arc<[SelectedEntry]> {
        self.snapshot
            .get_or_init(|| Arc::from(self.entries.clone()))
            .clone()
    }

    fn invalidate_snapshot(&mut self) {
        self.snapshot = OnceCell::new();
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.counts.clear();
        self.invalidate_snapshot();
    }

    pub(super) fn push(&mut self, entry: SelectedEntry) {
        self.entries.push(entry);
        *self.counts.entry(entry).or_insert(0) += 1;
        self.invalidate_snapshot();
    }

    pub(super) fn insert_unique(&mut self, entry: SelectedEntry) {
        if !self.counts.contains_key(&entry) {
            self.counts.insert(entry, 1);
            self.entries.push(entry);
            self.invalidate_snapshot();
        }
    }

    pub(super) fn insert_unique_iter(&mut self, iter: impl IntoIterator<Item = SelectedEntry>) {
        let mut changed = false;
        for entry in iter {
            if !self.counts.contains_key(&entry) {
                self.counts.insert(entry, 1);
                self.entries.push(entry);
                changed = true;
            }
        }
        if changed {
            self.invalidate_snapshot();
        }
    }

    pub(super) fn toggle(&mut self, entry: SelectedEntry) {
        if let Some(index) = self.entries.iter().position(|marked| *marked == entry) {
            self.entries.remove(index);
            let remaining = self.counts.get_mut(&entry).map(|count| {
                *count -= 1;
                *count
            });
            if remaining == Some(0) {
                self.counts.remove(&entry);
            }
        } else {
            self.counts.insert(entry, 1);
            self.entries.push(entry);
        }
        self.invalidate_snapshot();
    }

    pub(super) fn retain(&mut self, keep: impl FnMut(&SelectedEntry) -> bool) {
        let len = self.entries.len();
        self.entries.retain(keep);
        if self.entries.len() != len {
            self.counts.clear();
            for entry in &self.entries {
                *self.counts.entry(*entry).or_insert(0) += 1;
            }
            self.invalidate_snapshot();
        }
    }
}

impl Deref for Marks {
    type Target = [SelectedEntry];
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl From<Vec<SelectedEntry>> for Marks {
    fn from(entries: Vec<SelectedEntry>) -> Self {
        let mut counts: HashMap<SelectedEntry, usize> =
            HashMap::with_capacity_and_hasher(entries.len(), Default::default());
        for entry in &entries {
            *counts.entry(*entry).or_insert(0) += 1;
        }
        Self {
            entries,
            counts,
            snapshot: OnceCell::new(),
        }
    }
}

impl From<Marks> for Arc<[SelectedEntry]> {
    fn from(marks: Marks) -> Self {
        Arc::from(marks.entries)
    }
}

#[cfg(test)]
std::thread_local! {
    static DETAILS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn record_details_built(count: usize) {
    DETAILS_BUILT.with(|built| built.set(built.get() + count));
}

impl State {
    pub(super) fn selections_in_range(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = SelectedEntry> + '_ {
        let mut offset = 0;
        self.visible_entries.iter().flat_map(move |visible| {
            let base = offset;
            let len = visible.entries.len();
            offset += len;
            let start = range.start.saturating_sub(base).min(len);
            let end = range.end.saturating_sub(base).min(len);
            let worktree_id = visible.worktree_id;
            visible.entries[start..end]
                .iter()
                .map(move |entry| SelectedEntry {
                    worktree_id,
                    entry_id: entry.id,
                })
        })
    }
}

impl ProjectPanel {
    pub(super) fn marks_snapshot(&self) -> Arc<[SelectedEntry]> {
        self.marked_entries.snapshot()
    }

    pub(super) fn clear_marks(&mut self) {
        self.marked_entries.clear();
    }

    pub(super) fn push_mark(&mut self, entry: SelectedEntry) {
        self.marked_entries.push(entry);
    }

    pub(super) fn insert_mark(&mut self, entry: SelectedEntry) {
        self.marked_entries.insert_unique(entry);
    }

    pub(super) fn toggle_mark(&mut self, entry: SelectedEntry) {
        self.marked_entries.toggle(entry);
    }

    pub(super) fn has_mark(&self, entry: &SelectedEntry) -> bool {
        self.marked_entries.contains(entry)
    }

    pub(super) fn retain_marks(&mut self, keep: impl FnMut(&SelectedEntry) -> bool) {
        self.marked_entries.retain(keep);
    }

    pub(super) fn mark_visible_range(&mut self, range: Range<usize>) {
        let Self {
            state,
            marked_entries,
            ..
        } = self;
        let selections = state.selections_in_range(range);
        marked_entries.insert_unique_iter(selections);
    }

    pub(super) fn file_abs_paths_to_diff(&self, cx: &Context<Self>) -> Option<(PathBuf, PathBuf)> {
        let mut selections_abs_path = self
            .marked_entries
            .iter()
            .filter_map(|entry| {
                let project = self.project.read(cx);
                let worktree = project.worktree_for_id(entry.worktree_id, cx)?;
                let entry = worktree.read(cx).entry_for_id(entry.entry_id)?;
                if !entry.is_file() {
                    return None;
                }
                Some(worktree.read(cx).absolutize(&entry.path))
            })
            .rev();

        let last_path = selections_abs_path.next()?;
        let previous_to_last = selections_abs_path.next()?;
        Some((previous_to_last, last_path))
    }

    pub(super) fn marked_neighbours(
        &self,
        entry_id: ProjectEntryId,
        worktree_id: WorktreeId,
    ) -> (bool, bool) {
        let Some((worktree_ix, entry_ix, _)) = self.index_for_entry(entry_id, worktree_id) else {
            return (false, false);
        };
        let Some(visible) = self.state.visible_entries.get(worktree_ix) else {
            return (false, false);
        };
        let is_marked_at = |ix: Option<usize>| {
            ix.and_then(|ix| visible.entries.get(ix))
                .is_some_and(|entry| {
                    self.has_mark(&SelectedEntry {
                        worktree_id,
                        entry_id: entry.id,
                    })
                })
        };
        (
            is_marked_at(entry_ix.checked_sub(1)),
            is_marked_at(entry_ix.checked_add(1)),
        )
    }

    pub(super) fn effective_entries(&self) -> BTreeSet<SelectedEntry> {
        if let Some(selection) = self.selection {
            let selection = SelectedEntry {
                entry_id: self.resolve_entry(selection.entry_id),
                worktree_id: selection.worktree_id,
            };

            // Default to using just the selected item when nothing is marked.
            if self.marked_entries.is_empty() {
                return BTreeSet::from([selection]);
            }

            // Allow operating on the selected item even when something else is marked,
            // making it easier to perform one-off actions without clearing a mark.
            if self.marked_entries.len() == 1 && !self.has_mark(&selection) {
                return BTreeSet::from([selection]);
            }
        }

        // Return only marked entries since we've already handled special cases where
        // only selection should take precedence. At this point, marked entries may or
        // may not include the current selection, which is intentional.
        self.marked_entries
            .iter()
            .map(|entry| SelectedEntry {
                entry_id: self.resolve_entry(entry.entry_id),
                worktree_id: entry.worktree_id,
            })
            .collect::<BTreeSet<_>>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_panel_tests::{
        find_project_entry, init_test, init_test_with_editor, select_path_with_mark,
    };
    use gpui::{TestAppContext, VisualTestContext};
    use project::FakeFs;
    use serde_json::json;
    use util::rel_path::rel_path;
    use workspace::{ItemHandle as _, MultiWorkspace};

    fn selected(entry_id: usize) -> SelectedEntry {
        SelectedEntry {
            worktree_id: WorktreeId::from_usize(1),
            entry_id: ProjectEntryId::from_usize(entry_id),
        }
    }

    async fn open_panel(
        tree: serde_json::Value,
        cx: &mut TestAppContext,
    ) -> (Entity<ProjectPanel>, VisualTestContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/root", tree).await;
        let project = Project::test(fs, [Path::new("/root")], cx).await;
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(&mut cx, |workspace, window, cx| {
            let panel = ProjectPanel::new(workspace, window, cx);
            workspace.add_panel(panel.clone(), window, cx);
            workspace.open_panel::<ProjectPanel>(window, cx);
            panel
        });
        cx.run_until_parked();
        (panel, cx)
    }

    #[test]
    fn mark_snapshot_is_shared_until_marks_change() {
        let mut marks = Marks::default();
        let first = selected(1);
        let second = selected(2);
        marks.insert_unique(first);
        marks.push(first);
        marks.insert_unique(second);
        assert_eq!(&marks[..], [first, first, second]);
        assert!(marks.contains(&first));
        let first_snapshot = marks.snapshot();
        let same_snapshot = marks.snapshot();
        assert!(Arc::ptr_eq(&first_snapshot, &same_snapshot));
        assert_eq!(&*first_snapshot, &marks[..]);
        marks.toggle(first);
        assert_eq!(&marks[..], [first, second]);
        assert!(marks.contains(&first));
        marks.toggle(first);
        assert_eq!(&marks[..], [second]);
        assert!(!marks.contains(&first));
        let changed_snapshot = marks.snapshot();
        assert!(!Arc::ptr_eq(&first_snapshot, &changed_snapshot));
    }

    #[gpui::test]
    async fn keyboard_marked_duplicates_keep_order_and_effective_selection(
        cx: &mut TestAppContext,
    ) {
        let (panel, mut cx) = open_panel(json!({"a.txt": ""}), cx).await;
        cx.simulate_modifiers_change(Modifiers {
            shift: true,
            ..Default::default()
        });
        panel.update_in(&mut cx, |panel, window, cx| {
            panel.select_first(&SelectFirst {}, window, cx);
            panel.select_first(&SelectFirst {}, window, cx);
        });
        let root = panel.read_with(&cx, |panel, _| panel.selection.unwrap());
        let marked = panel.read_with(&cx, |panel, _| panel.marked_entries.to_vec());
        assert_eq!(marked, [root, root]);
        cx.simulate_modifiers_change(Default::default());
        panel.update_in(&mut cx, |panel, window, cx| {
            panel.select_next(&SelectNext {}, window, cx)
        });
        panel.read_with(&cx, |panel, _| {
            assert_ne!(panel.selection.unwrap(), root);
            assert_eq!(panel.effective_entries(), BTreeSet::from([root]));
            assert_eq!(panel.marks_snapshot().len(), 2);
        });
    }

    fn reset_details_built() {
        DETAILS_BUILT.with(|built| built.set(0));
    }

    fn details_built() -> usize {
        DETAILS_BUILT.with(|built| built.get())
    }

    fn row_bounds(
        panel: &Entity<ProjectPanel>,
        index: usize,
        cx: &mut VisualTestContext,
    ) -> Bounds<Pixels> {
        panel.read_with(cx, |panel, _| {
            let row_height = panel.entry_row_height().expect("rows are measured");
            let viewport = panel.scroll_handle.viewport();
            let top = viewport.top() + panel.scroll_handle.offset().y + row_height * index;
            Bounds::new(
                point(viewport.left(), top),
                size(viewport.size.width, row_height),
            )
        })
    }

    #[gpui::test]
    async fn shift_click_across_worktrees_marks_range_without_building_entry_details(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.executor());
        let files = |prefix: &str| -> serde_json::Value {
            (0..1024)
                .map(|index| (format!("{prefix}_{index:04}.txt"), json!("")))
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        fs.insert_tree("/root1", files("a")).await;
        fs.insert_tree("/root2", files("b")).await;
        let project = Project::test(fs, [Path::new("/root1"), Path::new("/root2")], cx).await;
        let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(&mut cx, |workspace, window, cx| {
            let panel = ProjectPanel::new(workspace, window, cx);
            workspace.add_panel(panel.clone(), window, cx);
            workspace.open_panel::<ProjectPanel>(window, cx);
            panel
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        let target_index = 1400;
        let (first, target) = panel.read_with(&cx, |panel, _| {
            let first = &panel.state.visible_entries[0];
            let target = panel.entry_at_index(target_index).unwrap();
            (
                SelectedEntry {
                    worktree_id: first.worktree_id,
                    entry_id: first.entries[1].id,
                },
                SelectedEntry {
                    worktree_id: target.0,
                    entry_id: target.1.id,
                },
            )
        });
        assert_ne!(first.worktree_id, target.worktree_id);
        panel.update(&mut cx, |panel, _| panel.selection = Some(first));
        panel.update(&mut cx, |panel, cx| {
            panel
                .scroll_handle
                .scroll_to_item_strict(target_index, ScrollStrategy::Center);
            cx.notify();
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        let bounds = row_bounds(&panel, target_index, &mut cx);
        reset_details_built();
        cx.simulate_click(
            bounds.center(),
            Modifiers {
                shift: true,
                ..Default::default()
            },
        );
        let built = details_built();
        cx.run_until_parked();
        assert!(
            built < target_index / 2,
            "{built} entry details built for {target_index} selected rows"
        );
        panel.read_with(&cx, |panel, _| {
            assert_eq!(panel.selection, Some(target));
            assert_eq!(panel.marked_entries.len(), target_index);
            assert_eq!(panel.marked_entries[0], first);
            assert_eq!(*panel.marked_entries.last().unwrap(), target);
        });
    }

    #[gpui::test]
    async fn test_compare_selected_files(cx: &mut TestAppContext) {
        init_test_with_editor(cx);

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/root",
            json!({
                "file1.txt": "content of file1",
                "file2.txt": "content of file2",
                "dir1": {
                    "file3.txt": "content of file3"
                }
            }),
        )
        .await;

        let project = Project::test(fs.clone(), ["/root".as_ref()], cx).await;
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(cx, ProjectPanel::new);
        cx.run_until_parked();

        let file1_path = "root/file1.txt";
        let file2_path = "root/file2.txt";
        select_path_with_mark(&panel, file1_path, cx);
        select_path_with_mark(&panel, file2_path, cx);

        panel.update_in(cx, |panel, window, cx| {
            panel.compare_marked_files(&CompareMarkedFiles, window, cx);
        });
        cx.executor().run_until_parked();

        workspace.update_in(cx, |workspace, _, cx| {
            let active_items = workspace
                .panes()
                .iter()
                .filter_map(|pane| pane.read(cx).active_item())
                .collect::<Vec<_>>();
            assert_eq!(active_items.len(), 1);
            let diff_view = active_items
                .into_iter()
                .next()
                .unwrap()
                .downcast::<FileDiffView>()
                .expect("Open item should be an FileDiffView");
            assert_eq!(diff_view.tab_content_text(0, cx), "file1.txt ↔ file2.txt");
            assert_eq!(
                diff_view.tab_tooltip_text(cx).unwrap(),
                format!(
                    "{} ↔ {}",
                    rel_path(file1_path).display(PathStyle::local()),
                    rel_path(file2_path).display(PathStyle::local())
                )
            );
        });

        let file1_entry_id = find_project_entry(&panel, file1_path, cx).unwrap();
        let file2_entry_id = find_project_entry(&panel, file2_path, cx).unwrap();
        let worktree_id = panel.update(cx, |panel, cx| {
            panel
                .project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .id()
        });

        let expected_entries = [
            SelectedEntry {
                worktree_id,
                entry_id: file1_entry_id,
            },
            SelectedEntry {
                worktree_id,
                entry_id: file2_entry_id,
            },
        ];
        panel.update(cx, |panel, _cx| {
            let marked = &panel.marked_entries[..];
            assert_eq!(
                marked,
                &expected_entries[..],
                "Should keep marked entries after comparison"
            );
        });

        panel.update(cx, |panel, cx| {
            panel.project.update(cx, |_, cx| {
                cx.emit(project::Event::RevealInProjectPanel(file2_entry_id))
            })
        });

        panel.update(cx, |panel, _cx| {
            let marked = &panel.marked_entries[..];
            let message = "Marked entries should persist after focusing back on the project panel";
            assert_eq!(marked, &expected_entries[..], "{message}");
        });
    }
}
