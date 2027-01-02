use super::*;
use project::git_store::{RepositoryId, RepositorySnapshot};
use worktree::Snapshot;
struct VisibleEntriesBuilder {
    state: State,
    old_ancestors: HashMap<ProjectEntryId, FoldedAncestors>,
    pending_state: Option<TemporaryUnfoldedPendingState>,
    settings: ProjectPanelSettings,
    hide_root: bool,
    max_width_item: Option<(ProjectEntryId, WorktreeId, usize)>,
}
struct WorktreeBuildState<'a> {
    snapshot: &'a Snapshot,
    entries: Vec<GitEntry>,
    folded: Vec<ProjectEntryId>,
    parent_id: Option<ProjectEntryId>,
    kind: EntryKind,
}
impl WorktreeBuildState<'_> {
    fn push_new_entry(&mut self, entry: GitEntryRef) {
        self.entries.push(ProjectPanel::create_new_git_entry(
            entry.entry,
            entry.git_summary,
            self.kind,
        ));
    }
}
struct BuiltVisibleEntries {
    state: State,
    old_ancestors: HashMap<ProjectEntryId, FoldedAncestors>,
    selected_entry: Option<(WorktreeId, ProjectEntryId)>,
    update_duration: Duration,
}
impl VisibleEntriesBuilder {
    fn build_worktree<'a>(
        &mut self,
        snapshot: &'a Snapshot,
        repo_snapshots: &'a HashMap<RepositoryId, RepositorySnapshot>,
    ) {
        let worktree_id = snapshot.id();
        let mut parent = None;
        let mut kind = EntryKind::Dir;
        if let Some(edit_state) = &self.state.edit_state
            && edit_state.worktree_id == worktree_id
            && edit_state.is_new_entry()
        {
            parent = Some(edit_state.entry_id);
            kind = if edit_state.is_dir {
                EntryKind::Dir
            } else {
                EntryKind::File
            };
        }
        let mut tree = WorktreeBuildState {
            snapshot,
            entries: Vec::new(),
            folded: Vec::new(),
            parent_id: parent,
            kind,
        };
        let mut iter = GitTraversal::new(repo_snapshots, snapshot.entries(true, 0));
        while let Some(entry) = iter.entry() {
            self.visit_entry(&mut tree, &mut iter, entry);
        }
        par_sort_worktree_entries(
            &mut tree.entries,
            self.settings.sort_mode,
            self.settings.sort_order,
        );
        self.state
            .visible_entries
            .push(VisibleEntriesForWorktree::new(worktree_id, tree.entries));
    }
    fn visit_entry<'a>(
        &mut self,
        tree: &mut WorktreeBuildState<'a>,
        iter: &mut GitTraversal<'a>,
        entry: GitEntryRef<'a>,
    ) {
        if self.hide_root && Some(entry.entry) == tree.snapshot.root_entry() {
            if tree.parent_id == Some(entry.id) {
                tree.push_new_entry(entry);
                tree.parent_id = None;
            }
            iter.advance();
            return;
        }
        if self.handle_auto_collapsed_dir(tree, entry) {
            iter.advance();
            return;
        }
        tree.folded.clear();
        self.append_visible_entry(tree, entry);
        let Some((depth, chars)) = self.entry_depth_and_chars(tree, entry) else {
            iter.advance();
            return;
        };
        self.update_max_width_item(
            entry.id,
            tree.snapshot.id(),
            item_width_estimate(depth, chars, entry.canonical_path.is_some()),
        );
        if !self.is_expanded_dir_entry(tree, entry.id) && iter.advance_to_sibling() {
            return;
        }
        iter.advance();
    }
    fn handle_auto_collapsed_dir(
        &mut self,
        tree: &mut WorktreeBuildState,
        entry: GitEntryRef,
    ) -> bool {
        if !self.settings.auto_fold_dirs || !entry.kind.is_dir() {
            return false;
        }
        tree.folded.push(entry.id);
        if self.should_fold_single_child(tree, entry) {
            return true;
        }
        let pending_depth = self.pending_state.as_ref().and_then(|state| {
            (state.previously_focused_leaf_entry.worktree_id == tree.snapshot.id()
                && state.previously_focused_leaf_entry.entry_id == entry.id)
                .then(|| {
                    tree.folded
                        .iter()
                        .rev()
                        .position(|id| *id == state.temporarily_unfolded_active_entry_id)
                })
                .flatten()
        });
        let depth = pending_depth
            .unwrap_or_else(|| {
                self.old_ancestors
                    .get(&entry.id)
                    .map(|a| a.current_ancestor_depth)
                    .unwrap_or_default()
            })
            .min(tree.folded.len());
        if let Some(edit_state) = &mut self.state.edit_state
            && edit_state.entry_id == entry.id
        {
            edit_state.depth = depth;
        }
        let mut ancestors = std::mem::take(&mut tree.folded);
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
        false
    }
    fn should_fold_single_child(&self, tree: &WorktreeBuildState, entry: GitEntryRef) -> bool {
        if self.state.is_unfolded(&entry.id) {
            return false;
        }
        let Some(root) = tree.snapshot.root_entry() else {
            return false;
        };
        let mut children = tree.snapshot.child_entries(&entry.path);
        let Some(child) = children.next() else {
            return false;
        };
        entry.path != root.path && children.next().is_none() && child.kind.is_dir()
    }
    fn append_visible_entry(&self, tree: &mut WorktreeBuildState, entry: GitEntryRef) {
        let is_visible = (!self.settings.hide_gitignore || !entry.is_ignored)
            && (!self.settings.hide_hidden || !entry.is_hidden);
        if is_visible {
            tree.entries.push(entry.to_owned());
        }
        let precedes = tree.parent_id.is_some_and(|parent| {
            entry.id == parent
                || self
                    .state
                    .ancestors
                    .get(&entry.id)
                    .is_some_and(|a| a.ancestors.contains(&parent))
        });
        if precedes && is_visible {
            tree.push_new_entry(entry);
        }
    }
    fn entry_depth_and_chars(
        &self,
        tree: &WorktreeBuildState,
        entry: GitEntryRef,
    ) -> Option<(usize, usize)> {
        if Some(entry.entry) == tree.snapshot.root_entry() {
            let name = tree.snapshot.abs_path().file_name()?;
            return Some((0, name.to_string_lossy().chars().count()));
        }
        if entry.is_file() {
            let name = entry
                .path
                .file_name()
                .with_context(|| format!("Non-root entry has no file name: {entry:?}"))
                .log_err()?;
            return Some((
                entry.path.ancestors().count().saturating_sub(1),
                name.chars().count(),
            ));
        }
        let path = self.folded_display_path(tree, entry);
        Some((
            path.components().count(),
            path.as_unix_str().chars().count(),
        ))
    }
    fn folded_display_path(&self, tree: &WorktreeBuildState, entry: GitEntryRef) -> RelPathBuf {
        self.state
            .ancestors
            .get(&entry.id)
            .and_then(|ancestors| {
                let outermost = ancestors.ancestors.last()?;
                let root = tree.snapshot.entry_for_id(*outermost)?.path.as_ref();
                let name = RelPath::from_unix_str(root.file_name()?).log_err()?;
                let suffix = match entry.path.strip_prefix(root) {
                    Ok(suffix) => suffix,
                    Err(error) => {
                        log::error!("failed to strip prefix {root:?}: {error:?}");
                        return None;
                    }
                };
                Some(name.join(suffix))
            })
            .or_else(|| {
                entry.path.file_name().and_then(|name| {
                    RelPath::from_unix_str(name)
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
        tree: &WorktreeBuildState,
        entry_id: ProjectEntryId,
    ) -> bool {
        let expanded = match self.state.expanded_dir_ids.entry(tree.snapshot.id()) {
            hash_map::Entry::Occupied(e) => e.into_mut(),
            hash_map::Entry::Vacant(e) => {
                if let Some(root) = tree.snapshot.root_entry() {
                    e.insert(vec![root.id]).as_slice()
                } else {
                    &[]
                }
            }
        };
        expanded.binary_search(&entry_id).is_ok()
    }
    fn apply_max_width_item(&mut self) {
        let Some((entry_id, worktree_id, _)) = self.max_width_item else {
            return;
        };
        let mut offset = 0;
        let index = self.state.visible_entries.iter().find_map(|visible| {
            if worktree_id == visible.worktree_id {
                visible.index.by_id.get(&entry_id).copied()
            } else {
                offset += visible.entries.len();
                None
            }
        });
        if let Some(index) = index {
            self.state.max_width_item_index = Some(offset + index);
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
    let pending_state = panel.state.temporarily_unfolded_pending_state.take();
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
        pending_state,
        settings,
        hide_root: settings.hide_root && visible_worktrees.len() == 1,
        max_width_item: None,
    };
    let started_at = cx.background_executor().now();
    let task = cx.spawn_in(window, async move |this, cx| {
        let built = cx
            .background_spawn(async move {
                for snapshot in &visible_worktrees {
                    builder.build_worktree(snapshot, &repo_snapshots);
                }
                builder.apply_max_width_item();
                BuiltVisibleEntries {
                    state: builder.state,
                    old_ancestors: builder.old_ancestors,
                    selected_entry: None,
                    update_duration: Duration::ZERO,
                }
            })
            .await;
        this.update_in(cx, move |this, window, cx| {
            apply_built_visible_entries(
                this,
                BuiltVisibleEntries {
                    update_duration: cx.background_executor().now() - started_at,
                    selected_entry: request.new_selected_entry,
                    ..built
                },
                window,
                cx,
            );
        })
        .log_err();
    });
    panel.update_visible_entries_task = UpdateVisibleEntriesTask {
        _visible_entries_task: task,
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
        selected_entry,
        update_duration,
    } = apply;
    panel.update_visible_entries_task.is_running = false;
    let mut old_state = std::mem::replace(&mut panel.state, state);
    panel
        .state
        .keep_changes_made_during_update(&mut old_state, &old_ancestors);
    // Freeing the entries of a large expanded tree takes longer than a frame.
    cx.background_spawn(async move { drop(old_state) }).detach();
    if let Some((worktree_id, entry_id)) = selected_entry {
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
