use super::*;
use project::git_store::{RepositoryId, RepositorySnapshot};
use worktree::Snapshot;

struct VisibleEntriesBuilder {
    state: State,
    old_ancestors: HashMap<ProjectEntryId, FoldedAncestors>,
    temporary_unfolded_pending_state: Option<TemporaryUnfoldedPendingState>,
    settings: ProjectPanelSettings,
    hide_root: bool,
    max_width_item: Option<(ProjectEntryId, WorktreeId, usize)>,
}

struct WorktreeBuildState<'a> {
    snapshot: &'a Snapshot,
    visible_worktree_entries: Vec<GitEntry>,
    auto_folded_ancestors: Vec<ProjectEntryId>,
    new_entry_parent_id: Option<ProjectEntryId>,
    new_entry_kind: EntryKind,
}

impl WorktreeBuildState<'_> {
    fn push_new_entry(&mut self, entry: GitEntryRef) {
        self.visible_worktree_entries
            .push(ProjectPanel::create_new_git_entry(
                entry.entry,
                entry.git_summary,
                self.new_entry_kind,
            ));
    }
}

struct BuiltVisibleEntries {
    state: State,
    old_ancestors: HashMap<ProjectEntryId, FoldedAncestors>,
    new_selected_entry: Option<(WorktreeId, ProjectEntryId)>,
    update_duration: Duration,
}

impl VisibleEntriesBuilder {
    fn build_worktree<'a>(
        &mut self,
        worktree_snapshot: &'a Snapshot,
        repo_snapshots: &'a HashMap<RepositoryId, RepositorySnapshot>,
    ) {
        let worktree_id = worktree_snapshot.id();
        let mut new_entry_parent_id = None;
        let mut new_entry_kind = EntryKind::Dir;
        if let Some(edit_state) = &self.state.edit_state
            && edit_state.worktree_id == worktree_id
            && edit_state.is_new_entry()
        {
            new_entry_parent_id = Some(edit_state.entry_id);
            new_entry_kind = if edit_state.is_dir {
                EntryKind::Dir
            } else {
                EntryKind::File
            };
        }

        let mut worktree = WorktreeBuildState {
            snapshot: worktree_snapshot,
            visible_worktree_entries: Vec::new(),
            auto_folded_ancestors: vec![],
            new_entry_parent_id,
            new_entry_kind,
        };
        let mut entry_iter = GitTraversal::new(repo_snapshots, worktree_snapshot.entries(true, 0));
        while let Some(entry) = entry_iter.entry() {
            self.visit_entry(&mut worktree, &mut entry_iter, entry);
        }

        par_sort_worktree_entries(
            &mut worktree.visible_worktree_entries,
            self.settings.sort_mode,
            self.settings.sort_order,
        );
        self.state
            .visible_entries
            .push(VisibleEntriesForWorktree::new(
                worktree_id,
                worktree.visible_worktree_entries,
            ));
    }

    fn visit_entry<'a>(
        &mut self,
        worktree: &mut WorktreeBuildState<'a>,
        entry_iter: &mut GitTraversal<'a>,
        entry: GitEntryRef<'a>,
    ) {
        if self.handle_hidden_root(worktree, entry_iter, entry) {
            return;
        }
        if self.handle_auto_collapsed_dir(worktree, entry_iter, entry) {
            return;
        }

        worktree.auto_folded_ancestors.clear();
        self.append_visible_entry(worktree, entry);

        let Some((depth, chars)) = self.entry_depth_and_chars(worktree, entry) else {
            entry_iter.advance();
            return;
        };
        let width_estimate = item_width_estimate(depth, chars, entry.canonical_path.is_some());
        self.update_max_width_item(entry.id, worktree.snapshot.id(), width_estimate);

        if !self.is_expanded_dir_entry(worktree, entry.id) && entry_iter.advance_to_sibling() {
            return;
        }
        entry_iter.advance();
    }

    fn handle_hidden_root<'a>(
        &mut self,
        worktree: &mut WorktreeBuildState<'a>,
        entry_iter: &mut GitTraversal<'a>,
        entry: GitEntryRef<'a>,
    ) -> bool {
        if !(self.hide_root && Some(entry.entry) == worktree.snapshot.root_entry()) {
            return false;
        }
        if worktree.new_entry_parent_id == Some(entry.id) {
            worktree.push_new_entry(entry);
            worktree.new_entry_parent_id = None;
        }
        entry_iter.advance();
        true
    }

    fn handle_auto_collapsed_dir<'a>(
        &mut self,
        worktree: &mut WorktreeBuildState<'a>,
        entry_iter: &mut GitTraversal<'a>,
        entry: GitEntryRef<'a>,
    ) -> bool {
        if !self.settings.auto_fold_dirs || !entry.kind.is_dir() {
            return false;
        }
        worktree.auto_folded_ancestors.push(entry.id);
        if self.should_fold_single_child(worktree, entry) {
            entry_iter.advance();
            return true;
        }
        let depth = self.auto_folded_depth(worktree, entry);
        if let Some(edit_state) = &mut self.state.edit_state
            && edit_state.entry_id == entry.id
        {
            edit_state.depth = depth;
        }
        self.record_folded_ancestors(worktree, entry, depth);
        false
    }

    fn should_fold_single_child(&self, worktree: &WorktreeBuildState, entry: GitEntryRef) -> bool {
        if self.state.is_unfolded(&entry.id) {
            return false;
        }
        let Some(root_path) = worktree.snapshot.root_entry() else {
            return false;
        };
        let mut child_entries = worktree.snapshot.child_entries(&entry.path);
        let Some(child) = child_entries.next() else {
            return false;
        };
        entry.path != root_path.path && child_entries.next().is_none() && child.kind.is_dir()
    }

    fn auto_folded_depth(&self, worktree: &WorktreeBuildState, entry: GitEntryRef) -> usize {
        self.temporary_unfolded_pending_state
            .as_ref()
            .and_then(|state| {
                if state.previously_focused_leaf_entry.worktree_id == worktree.snapshot.id()
                    && state.previously_focused_leaf_entry.entry_id == entry.id
                {
                    worktree
                        .auto_folded_ancestors
                        .iter()
                        .rev()
                        .position(|id| *id == state.temporarily_unfolded_active_entry_id)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| {
                self.old_ancestors
                    .get(&entry.id)
                    .map(|ancestor| ancestor.current_ancestor_depth)
                    .unwrap_or_default()
            })
            .min(worktree.auto_folded_ancestors.len())
    }

    fn record_folded_ancestors(
        &mut self,
        worktree: &mut WorktreeBuildState,
        entry: GitEntryRef,
        depth: usize,
    ) {
        let mut ancestors = std::mem::take(&mut worktree.auto_folded_ancestors);
        if ancestors.len() > 1 {
            ancestors.reverse();
            self.state.ancestors.insert(
                entry.id,
                FoldedAncestors {
                    current_ancestor_depth: depth,
                    ancestors,
                },
            );
        }
    }

    fn append_visible_entry(&self, worktree: &mut WorktreeBuildState, entry: GitEntryRef) {
        let is_visible = (!self.settings.hide_gitignore || !entry.is_ignored)
            && (!self.settings.hide_hidden || !entry.is_hidden);
        if is_visible {
            worktree.visible_worktree_entries.push(entry.to_owned());
        }
        let precedes_new_entry = worktree.new_entry_parent_id.is_some_and(|new_entry_id| {
            entry.id == new_entry_id
                || self
                    .state
                    .ancestors
                    .get(&entry.id)
                    .is_some_and(|entries| entries.ancestors.contains(&new_entry_id))
        });
        if precedes_new_entry && is_visible {
            worktree.push_new_entry(entry);
        }
    }

    fn entry_depth_and_chars(
        &self,
        worktree: &WorktreeBuildState,
        entry: GitEntryRef,
    ) -> Option<(usize, usize)> {
        if Some(entry.entry) == worktree.snapshot.root_entry() {
            let worktree_abs_path = worktree.snapshot.abs_path();
            let Some(path_name) = worktree_abs_path.file_name() else {
                return None;
            };
            return Some((0, path_name.to_string_lossy().chars().count()));
        }
        if entry.is_file() {
            let Some(path_name) = entry
                .path
                .file_name()
                .with_context(|| format!("Non-root entry has no file name: {entry:?}"))
                .log_err()
            else {
                return None;
            };
            let depth = entry.path.ancestors().count().saturating_sub(1);
            return Some((depth, path_name.chars().count()));
        }
        let path = self.folded_display_path(worktree, entry);
        let depth = path.components().count();
        Some((depth, path.as_unix_str().chars().count()))
    }

    fn folded_display_path(&self, worktree: &WorktreeBuildState, entry: GitEntryRef) -> RelPathBuf {
        self.state
            .ancestors
            .get(&entry.id)
            .and_then(|ancestors| {
                let outermost_ancestor = ancestors.ancestors.last()?;
                let root_folded_entry = worktree
                    .snapshot
                    .entry_for_id(*outermost_ancestor)?
                    .path
                    .as_ref();
                let suffix = match entry.path.strip_prefix(root_folded_entry) {
                    Ok(suffix) => suffix,
                    Err(error) => {
                        log::error!("failed to strip prefix {root_folded_entry:?}: {error:?}");
                        return None;
                    }
                };
                Some(
                    RelPath::from_unix_str(root_folded_entry.file_name()?)
                        .log_err()?
                        .join(suffix),
                )
            })
            .or_else(|| {
                entry.path.file_name().and_then(|file_name| {
                    RelPath::from_unix_str(file_name)
                        .log_err()
                        .map(|path| path.to_owned())
                })
            })
            .unwrap_or_else(|| entry.path.to_rel_path_buf())
    }

    fn update_max_width_item(
        &mut self,
        entry_id: ProjectEntryId,
        worktree_id: WorktreeId,
        width_estimate: usize,
    ) {
        match self.max_width_item.as_mut() {
            Some((id, item_worktree_id, width)) => {
                if *width < width_estimate {
                    *id = entry_id;
                    *item_worktree_id = worktree_id;
                    *width = width_estimate;
                }
            }
            None => self.max_width_item = Some((entry_id, worktree_id, width_estimate)),
        }
    }

    fn is_expanded_dir_entry(
        &mut self,
        worktree: &WorktreeBuildState,
        entry_id: ProjectEntryId,
    ) -> bool {
        let expanded_dir_ids = match self.state.expanded_dir_ids.entry(worktree.snapshot.id()) {
            hash_map::Entry::Occupied(e) => e.into_mut(),
            hash_map::Entry::Vacant(e) => {
                // The first time a worktree's root entry becomes available,
                // mark that root entry as expanded.
                if let Some(entry) = worktree.snapshot.root_entry() {
                    e.insert(vec![entry.id]).as_slice()
                } else {
                    &[]
                }
            }
        };
        expanded_dir_ids.binary_search(&entry_id).is_ok()
    }

    fn apply_max_width_item(&mut self) {
        let Some((project_entry_id, worktree_id, _)) = self.max_width_item else {
            return;
        };
        let mut visited_worktrees_length = 0;
        let index = self
            .state
            .visible_entries
            .iter()
            .find_map(|visible_entries| {
                if worktree_id == visible_entries.worktree_id {
                    visible_entries.index.by_id.get(&project_entry_id).copied()
                } else {
                    visited_worktrees_length += visible_entries.entries.len();
                    None
                }
            });
        if let Some(index) = index {
            self.state.max_width_item_index = Some(visited_worktrees_length + index);
        }
    }
}

pub(super) struct VisibleEntriesUpdateRequest {
    pub(super) new_selected_entry: Option<(WorktreeId, ProjectEntryId)>,
    pub(super) focus_filename_editor: bool,
    pub(super) autoscroll: bool,
}

pub(super) fn update_visible_entries(
    panel: &mut ProjectPanel,
    request: VisibleEntriesUpdateRequest,
    window: &mut Window,
    cx: &mut Context<ProjectPanel>,
) {
    let settings = *ProjectPanelSettings::get_global(cx);
    let project = panel.project.read(cx);
    let repo_snapshots = project.git_store().read(cx).repo_snapshots(cx);
    let old_ancestors = panel.state.ancestors.clone();
    let temporary_unfolded_pending_state = panel.state.temporarily_unfolded_pending_state.take();
    let mut new_state = State::derive(&panel.state);
    new_state.last_worktree_root_id = project
        .visible_worktrees(cx)
        .next_back()
        .and_then(|worktree| worktree.read(cx).root_entry())
        .map(|entry| entry.id);
    let visible_worktrees: Vec<_> = project
        .visible_worktrees(cx)
        .map(|worktree| worktree.read(cx).snapshot())
        .collect();
    let mut builder = VisibleEntriesBuilder {
        state: new_state,
        old_ancestors,
        temporary_unfolded_pending_state,
        settings,
        hide_root: settings.hide_root && visible_worktrees.len() == 1,
        max_width_item: None,
    };
    let started_at = cx.background_executor().now();
    let visible_entries_task = cx.spawn_in(window, async move |this, cx| {
        let built = cx
            .background_spawn(async move {
                for worktree_snapshot in &visible_worktrees {
                    builder.build_worktree(worktree_snapshot, &repo_snapshots);
                }
                builder.apply_max_width_item();
                BuiltVisibleEntries {
                    state: builder.state,
                    old_ancestors: builder.old_ancestors,
                    new_selected_entry: None,
                    update_duration: Duration::ZERO,
                }
            })
            .await;
        this.update_in(cx, move |this, window, cx| {
            apply_built_visible_entries(
                this,
                BuiltVisibleEntries {
                    update_duration: cx.background_executor().now() - started_at,
                    new_selected_entry: request.new_selected_entry,
                    ..built
                },
                window,
                cx,
            );
        })
        .log_err();
    });
    panel.update_visible_entries_task = UpdateVisibleEntriesTask {
        _visible_entries_task: visible_entries_task,
        is_running: true,
        needs_refresh: false,
        focus_filename_editor: request.focus_filename_editor
            || panel.update_visible_entries_task.focus_filename_editor,
        autoscroll: request.autoscroll || panel.update_visible_entries_task.autoscroll,
    };
}

fn apply_built_visible_entries(
    panel: &mut ProjectPanel,
    apply: BuiltVisibleEntries,
    window: &mut Window,
    cx: &mut Context<ProjectPanel>,
) {
    let BuiltVisibleEntries {
        state,
        old_ancestors,
        new_selected_entry,
        update_duration,
    } = apply;
    panel.update_visible_entries_task.is_running = false;
    let mut old_state = std::mem::replace(&mut panel.state, state);
    panel
        .state
        .keep_changes_made_during_update(&mut old_state, &old_ancestors);
    // Freeing the entries of a large expanded tree takes longer than a frame.
    cx.background_spawn(async move { drop(old_state) }).detach();
    if let Some((worktree_id, entry_id)) = new_selected_entry {
        panel.selection = Some(SelectedEntry {
            worktree_id,
            entry_id,
        });
    }
    if panel.update_visible_entries_task.focus_filename_editor {
        panel.update_visible_entries_task.focus_filename_editor = false;
        panel.filename_editor.update(cx, |editor, cx| {
            window.focus(&editor.focus_handle(cx), cx);
        });
    }
    if panel.update_visible_entries_task.autoscroll {
        panel.update_visible_entries_task.autoscroll = false;
        panel.autoscroll(cx);
    }
    panel.refresh_scanning(cx);
    cx.notify();
    if panel.update_visible_entries_task.needs_refresh {
        panel.update_visible_entries_after(update_duration.min(MAX_REFRESH_DELAY), window, cx);
    }
}
