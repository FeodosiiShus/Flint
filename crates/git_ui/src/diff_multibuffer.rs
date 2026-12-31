#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1076 lines")
)]
mod empty_state;
pub(crate) mod hunk_controls;
pub(crate) use no_text_changes::WholeFileStageAction;
mod no_text_changes;
mod retained;
mod scroll_reset;
mod sorting;

use crate::{
    commit_modal::ForceMode, conflict_view, git_panel::GitPanel,
    git_panel_settings::GitPanelSettings,
};
use anyhow::Result;
use buffer_diff::BufferDiff;
use collections::{HashMap, HashSet};
use editor::{
    EditorEvent, EditorSettings, SelectionEffects, SplittableEditor,
    actions::{GoToHunk, Redo, Undo},
    multibuffer_context_lines,
    scroll::Autoscroll,
};
use futures::{FutureExt as _, StreamExt as _, stream};
use futures_lite::future::yield_now;
use git::{
    Amend, Commit, Restore, StageAll, StageAndNext, ToggleStaged, UnstageAll, UnstageAndNext,
    repository::RepoPath, status::FileStatus,
};
use gpui::{
    App, AppContext as _, AsyncWindowContext, Entity, EventEmitter, FocusHandle, Focusable, Render,
    SharedString, Subscription, Task, WeakEntity,
};
use language::{Buffer, BufferId, Capability};
use multi_buffer::{MultiBuffer, PathKey};
use project::{
    ConflictSet, Project, ProjectPath,
    git_store::{
        Repository,
        diff_buffer_list::{self, BranchDiffEvent, DiffBase},
    },
};
use retained::RetainedBuffer;
use settings::{Settings, SettingsStore};
use sorting::{CONFLICT_SORT_PREFIX, project_diff_path_key};
use std::{collections::BTreeMap, sync::Arc};
use theme::ActiveTheme;
use ui::{Spinner, prelude::*};
use util::ResultExt as _;
use workspace::{
    ItemNavHistory, Workspace,
    item::{Item, SaveOptions},
};
use ztracing::instrument;

/// Loading every changed file at once makes the first one land no sooner than the
/// last, leaving a large diff on a spinner. Throughput flattens past this point.
const MAX_CONCURRENT_BUFFER_LOADS: usize = 16;
struct BufferSubscriptions {
    _diff: Entity<BufferDiff>,
    display_buffer: Entity<Buffer>,
    repo_path: RepoPath,
    path_key: PathKey,
    _diff_subscription: Subscription,
    _conflict_set: Option<Entity<ConflictSet>>,
    _conflict_set_subscription: Option<Subscription>,
}

pub struct DiffMultibuffer {
    multibuffer: Entity<MultiBuffer>,
    branch_diff: Entity<diff_buffer_list::DiffBufferList>,
    editor: Entity<SplittableEditor>,
    buffer_subscriptions: HashMap<RepoPath, BufferSubscriptions>,
    /// Files removed from the view whose edits are still undoable, in the
    /// order they left, so the most recent removal can be evicted last.
    retained_buffers: Vec<RetainedBuffer>,
    project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    pending_scroll: Option<PathKey>,
    auto_anchor: Option<multi_buffer::Anchor>,
    empty_label: SharedString,
    /// Changed files that couldn't be opened as text.
    not_shown: Vec<RepoPath>,
    /// The fold or block carrying the reason for each file that has no lines
    /// to show, by its display buffer, so a refresh can replace or remove it.
    no_text_reasons: no_text_changes::ReasonsByBuffer,
    /// The task of the last refresh is still running when it asks for the last redraw.
    loaded: bool,
    _task: Task<Result<()>>,
    _subscription: Subscription,
}

impl DiffMultibuffer {
    pub(crate) fn new(
        branch_diff: Entity<diff_buffer_list::DiffBufferList>,
        multibuffer_capability: Capability,
        empty_label: impl Into<SharedString>,
        configure_editor: impl FnOnce(&mut SplittableEditor, &mut Context<SplittableEditor>) + 'static,
        project: Entity<Project>,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let multibuffer = cx.new(|cx| {
            let mut multibuffer = MultiBuffer::new(multibuffer_capability);
            multibuffer.set_all_diff_hunks_expanded(cx);
            multibuffer
        });
        let editor = cx.new(|cx| {
            let mut diff_display_editor = SplittableEditor::new(
                EditorSettings::get_global(cx).diff_view_style,
                multibuffer.clone(),
                project.clone(),
                workspace.clone(),
                window,
                cx,
            );
            configure_editor(&mut diff_display_editor, cx);
            diff_display_editor
        });
        let editor_subscription = cx.subscribe_in(&editor, window, Self::handle_editor_event);
        let multibuffer_subscription =
            cx.subscribe(&multibuffer, |this, _, event: &multi_buffer::Event, cx| {
                this.handle_multibuffer_event(event, cx);
            });

        let branch_diff_subscription = cx.subscribe_in(
            &branch_diff,
            window,
            move |this, _git_store, event, window, cx| match event {
                BranchDiffEvent::FileListChanged => {
                    this._task = window.spawn(cx, {
                        let this = cx.weak_entity();
                        async |cx| Self::refresh(this, cx).await
                    })
                }
                BranchDiffEvent::DiffBaseChanged => {
                    this.pending_scroll.take();
                    this._task = window.spawn(cx, {
                        let this = cx.weak_entity();
                        async |cx| Self::refresh(this, cx).await
                    })
                }
            },
        );

        let mut was_sort_by = GitPanelSettings::get_global(cx).sort_by;
        let mut was_group_by = GitPanelSettings::get_global(cx).group_by;
        let mut was_tree_view = GitPanelSettings::get_global(cx).tree_view;
        let mut was_collapse_untracked_diff =
            GitPanelSettings::get_global(cx).collapse_untracked_diff;
        cx.observe_global_in::<SettingsStore>(window, move |this, window, cx| {
            let settings = GitPanelSettings::get_global(cx);
            let sort_by = settings.sort_by;
            let group_by = settings.group_by;
            let tree_view = settings.tree_view;
            let is_collapse_untracked_diff = settings.collapse_untracked_diff;
            if sort_by != was_sort_by
                || group_by != was_group_by
                || tree_view != was_tree_view
                || is_collapse_untracked_diff != was_collapse_untracked_diff
            {
                this._task = {
                    window.spawn(cx, {
                        let this = cx.weak_entity();
                        async |cx| Self::refresh(this, cx).await
                    })
                }
            }
            was_sort_by = sort_by;
            was_group_by = group_by;
            was_tree_view = tree_view;
            was_collapse_untracked_diff = is_collapse_untracked_diff;
        })
        .detach();

        let task = window.spawn(cx, {
            let this = cx.weak_entity();
            async |cx| Self::refresh(this, cx).await
        });

        Self {
            project,
            workspace: workspace.downgrade(),
            branch_diff,
            focus_handle,
            editor,
            multibuffer,
            buffer_subscriptions: Default::default(),
            retained_buffers: Vec::new(),
            pending_scroll: None,
            auto_anchor: None,
            empty_label: empty_label.into(),
            not_shown: Vec::new(),
            no_text_reasons: Default::default(),
            loaded: false,
            _task: task,
            _subscription: Subscription::join(
                Subscription::join(branch_diff_subscription, editor_subscription),
                multibuffer_subscription,
            ),
        }
    }

    pub(crate) fn diff_base<'a>(&'a self, cx: &'a App) -> &'a DiffBase {
        self.branch_diff.read(cx).diff_base()
    }

    pub(crate) fn branch_diff(&self) -> &Entity<diff_buffer_list::DiffBufferList> {
        &self.branch_diff
    }

    pub(crate) fn repo(&self, cx: &App) -> Option<Entity<Repository>> {
        self.branch_diff.read(cx).repo().cloned()
    }

    pub(crate) fn set_repo(&mut self, repo: Option<Entity<Repository>>, cx: &mut Context<Self>) {
        // Buffers retained from another repository must not be readmitted
        // (or saved) in this one, and neither must their reason rows.
        self.retained_buffers.clear();
        self.no_text_reasons.clear();
        self.branch_diff.update(cx, |branch_diff, cx| {
            branch_diff.set_repo(repo, cx);
        });
    }

    pub(crate) fn can_stage_all(&self, cx: &App) -> bool {
        self.repo(cx)
            .is_some_and(|repository| GitPanel::repository_can_stage_all(repository.read(cx)))
    }

    pub(crate) fn can_unstage_all(&self, cx: &App) -> bool {
        self.repo(cx)
            .is_some_and(|repository| GitPanel::repository_can_unstage_all(repository.read(cx)))
    }

    pub(crate) fn change_all_files_stage(&mut self, stage: bool, cx: &mut Context<Self>) {
        let Some(repository) = self.repo(cx) else {
            return;
        };
        self.workspace
            .update(cx, |workspace, cx| {
                if let Some(panel) = workspace.panel::<GitPanel>(cx) {
                    panel.update(cx, |panel, cx| {
                        panel.change_repository_stage(repository, stage, cx)
                    });
                }
            })
            .log_err();
    }

    fn commit_in_shown_repository(
        &mut self,
        force_mode: ForceMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).panel::<GitPanel>(cx));
        if let Some((panel, repository)) = panel.zip(self.repo(cx))
            && (panel.read(cx).active_repository.as_ref() != Some(&repository)
                || panel.read(cx).pending_commit_modal.is_some())
        {
            panel.update(cx, |panel, cx| {
                panel.open_commit_modal_for_repository(repository, force_mode, window, cx);
            });
        } else {
            cx.propagate();
        }
    }

    pub(crate) fn is_dirty(&self, cx: &App) -> bool {
        self.multibuffer.read(cx).is_dirty(cx)
    }

    pub(crate) fn has_conflict(&self, cx: &App) -> bool {
        self.multibuffer.read(cx).has_conflict(cx)
    }

    pub(crate) fn multibuffer(&self) -> &Entity<MultiBuffer> {
        &self.multibuffer
    }

    pub(crate) fn move_to_project_path(
        &mut self,
        project_path: &ProjectPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(git_repo) = self.branch_diff.read(cx).repo() else {
            return;
        };
        let Some(repo_path) = git_repo
            .read(cx)
            .project_path_to_repo_path(project_path, cx)
        else {
            return;
        };
        let status = git_repo
            .read(cx)
            .status_for_path(&repo_path)
            .map(|entry| entry.status)
            .unwrap_or(FileStatus::Untracked);
        let path_key = project_diff_path_key(&git_repo.read(cx), &repo_path, status, cx);
        self.move_to_path(path_key, window, cx)
    }

    pub(crate) fn move_to_beginning(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.rhs_editor().update(cx, |editor, cx| {
                editor.change_selections(Default::default(), window, cx, |s| {
                    s.select_ranges(vec![multi_buffer::Anchor::Min..multi_buffer::Anchor::Min]);
                });
            });
        });
    }

    pub(crate) fn move_to_path(
        &mut self,
        path_key: PathKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(position) = self.multibuffer.read(cx).location_for_path(&path_key, cx) {
            self.editor.update(cx, |editor, cx| {
                editor.rhs_editor().update(cx, |editor, cx| {
                    editor.change_selections(
                        SelectionEffects::scroll(Autoscroll::focused()),
                        window,
                        cx,
                        |s| {
                            s.select_ranges([position..position]);
                        },
                    )
                })
            });
        } else {
            self.pending_scroll = Some(path_key);
        }
    }

    pub(crate) fn calculate_changed_lines(&self, cx: &App) -> (u32, u32) {
        let (added, deleted) = self.multibuffer.read(cx).snapshot(cx).total_changed_lines();
        let (no_text_added, no_text_deleted) = self.no_text_changed_lines_total(cx);
        (
            added.saturating_add(no_text_added),
            deleted.saturating_add(no_text_deleted),
        )
    }

    /// Returns a reference to the splittable editor.
    pub(crate) fn editor(&self) -> &Entity<SplittableEditor> {
        &self.editor
    }

    pub(crate) fn selected_ranges(
        &self,
        cx: &App,
    ) -> (bool, Vec<std::ops::Range<multi_buffer::Anchor>>) {
        let editor = self.editor.read(cx).rhs_editor().read(cx);
        let snapshot = self.multibuffer.read(cx).snapshot(cx);
        let mut selection = true;
        let mut ranges = editor
            .selections
            .disjoint_anchor_ranges()
            .collect::<Vec<_>>();
        if !ranges.iter().any(|range| range.start != range.end) {
            selection = false;
            let anchor = editor.selections.newest_anchor().head();
            if let Some((_, excerpt_range)) = snapshot.excerpt_containing(anchor..anchor)
                && let Some(range) = snapshot
                    .anchor_in_buffer(excerpt_range.context.start)
                    .zip(snapshot.anchor_in_buffer(excerpt_range.context.end))
                    .map(|(start, end)| start..end)
            {
                ranges = vec![range];
            } else {
                ranges = Vec::default();
            };
        }

        (selection, ranges)
    }

    /// Ranges for a toolbar stage/unstage action: the selection, or the cursor
    /// (a zero-width range that resolves to the single hunk under it) when
    /// there is no selection. Unlike [`Self::selected_ranges`], this never
    /// widens to the whole excerpt, so actions affect one hunk at a time.
    fn hunk_action_ranges(&self, cx: &App) -> Vec<std::ops::Range<multi_buffer::Anchor>> {
        self.editor
            .read(cx)
            .rhs_editor()
            .read(cx)
            .selections
            .disjoint_anchor_ranges()
            .collect()
    }

    pub(crate) fn stage_or_unstage_selected_hunks(
        &mut self,
        stage: bool,
        move_to_next: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A file shown whole behind a reason has no hunk for the toolbar to
        // act on; its Stage/Unstage button stages or unstages the file.
        if self.whole_file_stage_matches(stage, cx) && self.toggle_staged_file_at_cursor(window, cx)
        {
            return;
        }
        let editor = self.editor.read(cx).rhs_editor().clone();
        let ranges = self.hunk_action_ranges(cx);
        // Route through the editor's delegated stage path, the same path taken
        // by the hunk buttons (on either side of a split) and the keyboard.
        // For staging, dirty buffers are saved first, exactly as they are when
        // staging from the uncommitted diff or a normal editor.
        editor.update(cx, |editor, cx| {
            editor.stage_or_unstage_diff_hunks(stage, ranges, window, cx);
        });
        if move_to_next {
            editor
                .focus_handle(cx)
                .dispatch_action(&GoToHunk, window, cx);
        }
    }

    pub(crate) fn restore_selected_hunks(
        &mut self,
        move_to_next: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A file shown whole behind a reason has no hunk to restore; in
        // Uncommitted Changes its Restore button restores the file to HEAD.
        if self.restore_file_at_cursor(window, cx) {
            return;
        }
        let editor = self.editor.read(cx).rhs_editor().clone();
        let ranges = self.hunk_action_ranges(cx);
        editor.update(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let hunks: Vec<_> = editor.diff_hunks_in_ranges(&ranges, &snapshot).collect();
            if !hunks.is_empty() {
                editor.apply_restore(hunks, window, cx);
            }
        });
        if move_to_next {
            editor
                .focus_handle(cx)
                .dispatch_action(&GoToHunk, window, cx);
        }
    }

    fn handle_editor_event(
        &mut self,
        editor: &Entity<SplittableEditor>,
        event: &EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::SelectionsChanged { local: true } => {
                scroll_reset::selection_changed(&mut self.auto_anchor, editor, cx);
                // Only follow the git panel selection from the view the user is
                // actually interacting with. Background (non-active) diff views
                // refresh on their own and must not hijack the panel selection.
                if !editor.focus_handle(cx).contains_focused(window, cx) {
                    return;
                }
                cx.emit(event.clone());
            }
            EditorEvent::ScrollPositionChanged {
                autoscroll: false, ..
            } => {
                self.auto_anchor = None;
            }
            EditorEvent::Saved => {
                self._task =
                    cx.spawn_in(window, async move |this, cx| Self::refresh(this, cx).await);
            }

            _ => {}
        }
        if editor.focus_handle(cx).contains_focused(window, cx)
            && self.multibuffer.read(cx).is_empty()
        {
            self.focus_handle.focus(window, cx)
        }
    }

    #[instrument(skip_all)]
    fn register_buffer(
        &mut self,
        repo_path: RepoPath,
        path_key: PathKey,
        file_status: FileStatus,
        display_buffer: Entity<Buffer>,
        main_buffer: Entity<Buffer>,
        diff: Entity<BufferDiff>,
        conflict_set: Option<Entity<ConflictSet>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<BufferId> {
        let diff_subscription = cx.subscribe_in(&diff, window, {
            let repo_path = repo_path.clone();
            let path_key = path_key.clone();
            let display_buffer = display_buffer.clone();
            let main_buffer = main_buffer.clone();
            let diff = diff.clone();
            let conflict_set = conflict_set.clone();
            move |this, _, event, window, cx| match event {
                buffer_diff::BufferDiffEvent::DiffChanged(_) => {
                    this.buffer_ranges_changed(
                        repo_path.clone(),
                        path_key.clone(),
                        file_status,
                        display_buffer.clone(),
                        main_buffer.clone(),
                        diff.clone(),
                        conflict_set.clone(),
                        window,
                        cx,
                    );
                }
                buffer_diff::BufferDiffEvent::BaseTextChanged => {}
            }
        });
        let conflict_set_subscription = conflict_set.as_ref().map(|conflict_set| {
            cx.subscribe_in(conflict_set, window, {
                let repo_path = repo_path.clone();
                let path_key = path_key.clone();
                let display_buffer = display_buffer.clone();
                let main_buffer = main_buffer.clone();
                let diff = diff.clone();
                let conflict_set = Some(conflict_set.clone());
                move |this, _, _, window, cx| {
                    this.buffer_ranges_changed(
                        repo_path.clone(),
                        path_key.clone(),
                        file_status,
                        display_buffer.clone(),
                        main_buffer.clone(),
                        diff.clone(),
                        conflict_set.clone(),
                        window,
                        cx,
                    )
                }
            })
        });
        self.buffer_subscriptions.insert(
            repo_path.clone(),
            BufferSubscriptions {
                _diff: diff.clone(),
                display_buffer: display_buffer.clone(),
                repo_path: repo_path.clone(),
                path_key: path_key.clone(),
                _diff_subscription: diff_subscription,
                _conflict_set: conflict_set.clone(),
                _conflict_set_subscription: conflict_set_subscription,
            },
        );

        let snapshot = display_buffer.read(cx).snapshot();
        let buffer_id = snapshot.remote_id();

        // A changed file can have no hunks to show, for example when only its
        // line endings or its permissions changed, or when both sides were
        // normalized to the same text. It still gets a row (the whole file,
        // folded behind the reason) so that it can be seen, staged and
        // restored in this view like every other changed file.
        let registered = no_text_changes::RegisteredBuffer {
            display_buffer: display_buffer.clone(),
            main_buffer: main_buffer.clone(),
            diff: diff.clone(),
            conflict_set: conflict_set.clone(),
        };
        let (excerpt_ranges, no_text_reason) =
            no_text_changes::excerpt_ranges_and_reason(self, &registered, &repo_path, cx);
        let mut needs_fold = false;

        let (was_empty, is_excerpt_newly_added) = self.editor.update(cx, |editor, cx| {
            let was_empty = editor.rhs_editor().read(cx).buffer().read(cx).is_empty();
            let is_newly_added = editor.update_excerpts_for_path(
                path_key.clone(),
                display_buffer.clone(),
                excerpt_ranges,
                multibuffer_context_lines(cx),
                diff,
                cx,
            );
            if let Some(conflict_set) = conflict_set {
                editor.rhs_editor().update(cx, |editor, cx| {
                    conflict_view::buffer_ranges_updated(editor, conflict_set, cx);
                });
            }
            (was_empty, is_newly_added)
        });
        no_text_changes::apply_reason(self, &display_buffer, no_text_reason, window, cx);

        let new_conflict =
            is_excerpt_newly_added && path_key.sort_prefix == Some(CONFLICT_SORT_PREFIX);
        scroll_reset::reset_if_automatic(self, was_empty, new_conflict, window, cx);
        if is_excerpt_newly_added
            && (file_status.is_deleted()
                || (file_status.is_untracked()
                    && GitPanelSettings::get_global(cx).collapse_untracked_diff))
        {
            needs_fold = true;
        }
        if self.multibuffer.read(cx).is_empty()
            && self
                .editor
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        {
            self.focus_handle.focus(window, cx);
        } else if self.focus_handle.is_focused(window) && !self.multibuffer.read(cx).is_empty() {
            self.editor.update(cx, |editor, cx| {
                editor.focus_handle(cx).focus(window, cx);
            });
        }
        if self.pending_scroll.as_ref() == Some(&path_key) {
            self.pending_scroll.take();
            self.move_to_path(path_key, window, cx);
        }

        needs_fold.then_some(buffer_id)
    }

    fn buffer_ranges_changed(
        &mut self,
        repo_path: RepoPath,
        path_key: PathKey,
        file_status: FileStatus,
        display_buffer: Entity<Buffer>,
        main_buffer: Entity<Buffer>,
        diff: Entity<BufferDiff>,
        conflict_set: Option<Entity<ConflictSet>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if display_buffer.read(cx).is_dirty() {
            return;
        }
        self.register_buffer(
            repo_path,
            path_key,
            file_status,
            display_buffer,
            main_buffer,
            diff,
            conflict_set,
            window,
            cx,
        );
    }

    #[instrument(skip(this, cx))]
    pub(crate) async fn refresh(this: WeakEntity<Self>, cx: &mut AsyncWindowContext) -> Result<()> {
        let entries = this.update(cx, |this, cx| {
            this.loaded = false;
            let (repo, buffers_to_load) = this.branch_diff.update(cx, |branch_diff, cx| {
                let load_buffers = branch_diff.load_buffers(cx);
                (branch_diff.repo().cloned(), load_buffers)
            });
            let mut previous_paths = this
                .multibuffer
                .read(cx)
                .snapshot(cx)
                .buffers_with_paths()
                .map(|(buffer_snapshot, path_key)| (path_key.clone(), buffer_snapshot.remote_id()))
                .collect::<HashMap<_, _>>();

            let mut entries = BTreeMap::new();
            let mut live_repo_paths = HashSet::default();
            if let Some(repo) = repo {
                let repo = repo.read(cx);
                for diff_buffer in buffers_to_load {
                    live_repo_paths.insert(diff_buffer.repo_path.clone());
                    let path_key = project_diff_path_key(
                        &repo,
                        &diff_buffer.repo_path,
                        diff_buffer.file_status,
                        cx,
                    );
                    previous_paths.remove(&path_key);
                    entries.insert(path_key, diff_buffer);
                }
            }

            let repo_path_by_display_id = this
                .buffer_subscriptions
                .iter()
                .map(|(repo_path, sub)| {
                    (sub.display_buffer.read(cx).remote_id(), repo_path.clone())
                })
                .collect::<HashMap<_, _>>();

            let mut to_retain: Vec<BufferSubscriptions> = Vec::new();
            this.editor.update(cx, |editor, cx| {
                for (path, buffer_id) in previous_paths {
                    if let Some(repo_path) = repo_path_by_display_id.get(&buffer_id) {
                        let left_the_diff = !live_repo_paths.contains(repo_path);
                        if left_the_diff
                            && this
                                .buffer_subscriptions
                                .get(repo_path)
                                .is_some_and(|subscription| subscription.has_unsaved_edits(cx))
                        {
                            continue;
                        }
                        if let Some(subscription) = this.buffer_subscriptions.remove(repo_path)
                            && left_the_diff
                        {
                            to_retain.push(subscription);
                        }
                    }
                    editor.rhs_editor().update(cx, |editor, cx| {
                        conflict_view::buffers_removed(editor, &[buffer_id], cx);
                    });
                    let _span = ztracing::info_span!("remove_excerpts_for_path");
                    _span.enter();
                    editor.remove_excerpts_for_path(path, cx);
                }
            });
            for subscription in to_retain {
                this.retain_buffer(subscription);
            }

            // An excerpt can also disappear by being re-registered with no
            // hunks (after a save the file matches the base again), without
            // the removal loop above seeing it. Retain those buffers too, so
            // their last edit stays undoable.
            let no_longer_live: Vec<RepoPath> = this
                .buffer_subscriptions
                .iter()
                .filter(|(repo_path, subscription)| {
                    !live_repo_paths.contains(*repo_path) && !subscription.has_unsaved_edits(cx)
                })
                .map(|(repo_path, _)| repo_path.clone())
                .collect();
            for repo_path in no_longer_live {
                if let Some(subscription) = this.buffer_subscriptions.remove(&repo_path) {
                    this.retain_buffer(subscription);
                }
            }

            entries
        })?;

        let mut buffers_to_fold = Vec::new();
        let mut not_shown = Vec::new();

        // Ordered, so excerpts don't shift under the reader as later files arrive.
        let mut loads = stream::iter(entries.into_iter().map(|(path_key, entry)| {
            let diff_buffer_list::DiffBuffer {
                repo_path,
                file_status,
                load,
            } = entry;
            load.map(move |loaded| (path_key, repo_path, file_status, loaded))
        }))
        .buffered(MAX_CONCURRENT_BUFFER_LOADS);

        while let Some((path_key, repo_path, file_status, loaded)) = loads.next().await {
            // Buffered loads can already be complete when we poll them, in which
            // case this loop never awaits and starves the foreground thread.
            yield_now().await;
            let Some(loaded_buffer) = loaded.log_err() else {
                not_shown.push(repo_path);
                continue;
            };
            cx.update(|window, cx| {
                this.update(cx, |this, cx| {
                    if let Some(buffer_id) = this.register_buffer(
                        repo_path,
                        path_key,
                        file_status,
                        loaded_buffer.display_buffer,
                        loaded_buffer.main_buffer,
                        loaded_buffer.diff,
                        loaded_buffer.conflict_set,
                        window,
                        cx,
                    ) {
                        buffers_to_fold.push(buffer_id);
                    }
                })
                .ok();
            })?;
        }
        this.update(cx, |this, cx| {
            if !buffers_to_fold.is_empty() {
                this.editor.update(cx, |editor, cx| {
                    editor
                        .rhs_editor()
                        .update(cx, |editor, cx| editor.fold_buffers(buffers_to_fold, cx));
                });
            }
            // Files that are back in the diff are shown from their live
            // buffers again. This runs after the loads above, so a retained
            // buffer is still alive while its file reloads and is reused
            // instead of being loaded as a new buffer with its own history.
            this.retained_buffers
                .retain(|buffer| !this.buffer_subscriptions.contains_key(&buffer.repo_path));
            this.prune_no_text_reasons(cx);
            this.pending_scroll.take();
            this.not_shown = not_shown;
            this.loaded = true;
            cx.notify();
        })?;

        Ok(())
    }

    pub(crate) fn active_project_path(&self, cx: &App) -> Option<ProjectPath> {
        let editor = self.editor.read(cx).focused_editor().read(cx);
        let focused_multibuffer = editor.buffer().read(cx);
        let position = editor.selections.newest_anchor().head();
        let focused_snapshot = focused_multibuffer.snapshot(cx);
        let (focused_anchor, _) = focused_snapshot.anchor_to_buffer_anchor(position)?;
        let path = focused_snapshot.path_for_buffer(focused_anchor.buffer_id)?;

        let multibuffer = self.multibuffer.read(cx);
        let position = multibuffer.location_for_path(path, cx)?;
        let snapshot = multibuffer.snapshot(cx);
        let (text_anchor, _) = snapshot.anchor_to_buffer_anchor(position)?;
        let buffer = multibuffer.buffer(text_anchor.buffer_id)?;
        let file = buffer.read(cx).file()?;
        Some(ProjectPath {
            worktree_id: file.worktree_id(cx),
            path: file.path().clone(),
        })
    }

    pub(crate) fn added_to_workspace(
        &mut self,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |editor, cx| {
            editor.added_to_workspace(workspace, window, cx)
        });
    }

    pub(crate) fn deactivated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.rhs_editor().update(cx, |primary_editor, cx| {
                primary_editor.deactivated(window, cx);
            })
        });
    }

    pub(crate) fn navigate(
        &mut self,
        data: Arc<dyn std::any::Any + Send>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.editor.update(cx, |editor, cx| {
            editor.rhs_editor().update(cx, |primary_editor, cx| {
                primary_editor.navigate(data, window, cx)
            })
        })
    }

    pub(crate) fn set_nav_history(&mut self, nav_history: ItemNavHistory, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.rhs_editor().update(cx, |primary_editor, _| {
                primary_editor.set_nav_history(Some(nav_history));
            })
        });
    }

    pub(crate) fn for_each_project_item(
        &self,
        cx: &App,
        f: &mut dyn FnMut(gpui::EntityId, &dyn project::ProjectItem),
    ) {
        self.editor
            .read(cx)
            .rhs_editor()
            .read(cx)
            .for_each_project_item(cx, f);
    }

    pub(crate) fn save(
        &mut self,
        options: SaveOptions,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.editor.update(cx, |editor, cx| {
            editor.rhs_editor().update(cx, |primary_editor, cx| {
                primary_editor.save(options, project, window, cx)
            })
        })
    }

    pub(crate) fn reload(
        &mut self,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.editor.update(cx, |editor, cx| {
            editor.rhs_editor().update(cx, |primary_editor, cx| {
                primary_editor.reload(project, window, cx)
            })
        })
    }
}

impl EventEmitter<EditorEvent> for DiffMultibuffer {}

impl Focusable for DiffMultibuffer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.multibuffer.read(cx).is_empty() {
            self.focus_handle.clone()
        } else {
            self.editor.focus_handle(cx)
        }
    }
}

impl Render for DiffMultibuffer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_empty = self.multibuffer.read(cx).is_empty();
        let is_loading = self.branch_diff.read(cx).is_tree_base_loading()
            || (!self.loaded && !self._task.is_ready());
        let tree_diff_error = self.branch_diff.read(cx).tree_diff_error().is_some();
        let empty_label = if tree_diff_error {
            SharedString::from("Could not load diff")
        } else {
            self.empty_label.clone()
        };
        div()
            .track_focus(&self.focus_handle)
            // Keep the GitDiff context even when empty, so cmd-z still
            // reaches the retained-buffer undo below when the editor (and
            // its Editor context) is not rendered.
            .key_context(if is_empty {
                "GitDiff EmptyPane"
            } else {
                "GitDiff"
            })
            .on_action(cx.listener(|this, _: &StageAll, _, cx| {
                this.change_all_files_stage(true, cx);
            }))
            .on_action(cx.listener(|this, _: &UnstageAll, _, cx| {
                this.change_all_files_stage(false, cx);
            }))
            .on_action(cx.listener(|this, _: &Commit, window, cx| {
                this.commit_in_shown_repository(ForceMode::Commit, window, cx);
            }))
            // A file without hunks has no hunk for the editor's Toggle Staged
            // or Restore to act on; those actions stage or restore the whole
            // file instead, from the view's own base. For a file with hunks
            // they bubble to the editor, which stages the hunk at the cursor
            // as before.
            .capture_action(cx.listener(|this, _: &ToggleStaged, window, cx| {
                if this.toggle_staged_file_at_cursor(window, cx) {
                    cx.stop_propagation();
                }
            }))
            // The toolbar's Stage and Unstage buttons dispatch these; on a
            // row without hunks the editor would find nothing to stage, so
            // take the whole file here, as Toggle Staged does. With hunks
            // they bubble to the editor, which stages and moves on.
            .capture_action(cx.listener(|this, _: &StageAndNext, window, cx| {
                if this.whole_file_stage_matches(true, cx) {
                    this.stage_or_unstage_selected_hunks(true, true, window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &UnstageAndNext, window, cx| {
                if this.whole_file_stage_matches(false, cx) {
                    this.stage_or_unstage_selected_hunks(false, true, window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Restore, window, cx| {
                if this.restore_file_at_cursor(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &Amend, window, cx| {
                this.commit_in_shown_repository(ForceMode::Amend, window, cx);
            }))
            // Only the retained case is intercepted: a blocked transaction
            // is readmitted and undone here (or swallowed rather than
            // undoing an older edit). Everything else bubbles to the editor,
            // whose BufferEdited event starts the usual delayed autosave.
            .capture_action(cx.listener(|this, _: &Undo, window, cx| {
                if this.undo_or_redo_retained(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Redo, window, cx| {
                if this.undo_or_redo_retained(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .bg(cx.theme().colors().editor_background)
            .child(ui::background_image_layer(
                ui::BackgroundImageTarget::EditorAndTools,
                ui::BackgroundImageArea::Window,
                cx.theme().colors().editor_background,
                true,
                gpui::Corners::default(),
            ))
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .when(is_empty && is_loading, |el| {
                el.child(
                    h_flex()
                        .gap(px(8.))
                        .child(Spinner::new("diff-multibuffer-loading"))
                        .child(Label::new("Loading…").color(Color::Muted)),
                )
            })
            .when(is_empty && !is_loading, |el| {
                let remote_button = if let Some(panel) = self
                    .workspace
                    .upgrade()
                    .and_then(|workspace| workspace.read(cx).panel::<GitPanel>(cx))
                {
                    panel.read(cx).render_remote_button(cx)
                } else {
                    None
                };
                let keybinding_focus_handle = self.focus_handle(cx);
                el.child(empty_state::empty_state(
                    empty_label,
                    &self.not_shown,
                    tree_diff_error,
                    self.diff_base(cx),
                    remote_button,
                    keybinding_focus_handle,
                    cx,
                ))
            })
            .when(!is_empty, |el| el.child(self.editor.clone()))
    }
}
