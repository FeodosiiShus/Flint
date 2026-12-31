use std::{any::TypeId, collections::HashMap, sync::Arc};

use anyhow::Result;
use editor::{
    Inlay,
    display_map::{Crease, FoldPlaceholder},
};
use git::repository::RepoPath;
use gpui::{App, Context, Entity, Window};
use language::{Anchor, Buffer, BufferId, OffsetRangeExt as _, Point};
use project::{ConflictSet, InlayId, git_store::diff_buffer_list::DiffBase};
use ui::prelude::*;
use workspace::notifications::NotifyTaskExt;

use super::DiffMultibuffer;

/// Tag of the folds that stand in for a file with no lines to show, so one
/// refresh can take the previous file's fold away without touching folding
/// the user (or another feature) asked for.
pub(super) struct NoTextChangeFold;

/// Where the reason text of one file lives in the editor: an inlay carrying
/// the words, and in a unified view also a fold whose placeholder shows
/// them above the folded file.
pub(super) struct ReasonState {
    inlay_id: InlayId,
}

const REASON_INLAY_BASE: usize = 900_000_000;

fn reason_inlay_id(buffer_id: BufferId) -> InlayId {
    // A peer can supply a BufferId whose proto value is near u64::MAX; the
    // addition must not overflow (a panic in debug builds, a silent wrap to
    // a real LSP hint id in release ones). Fall back to the raw proto value.
    let proto = buffer_id.to_proto() as usize;
    let id = REASON_INLAY_BASE.checked_add(proto).unwrap_or(proto);
    InlayId::Hint(id)
}

/// Shows `reason` where a changed file's text would be. The file's excerpt
/// is the whole file; an inlay before its first line carries the reason, so
/// the words are part of what the editor shows in both view styles. In a
/// unified view the file is also folded behind the reason; in a split view
/// folds do not apply and its lines show under the reason.
pub(super) fn show_reason(
    diff: &DiffMultibuffer,
    display_buffer: &Entity<Buffer>,
    reason: &str,
    window: &mut Window,
    cx: &mut Context<DiffMultibuffer>,
) -> ReasonState {
    let buffer_id = display_buffer.read(cx).remote_id();
    let reason_text = format!("{reason}\n");
    let inlay_id = reason_inlay_id(buffer_id);
    let is_split = diff.editor().read(cx).is_split();
    diff.editor().update(cx, |editor, cx| {
        editor.rhs_editor().update(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let (Some(range), Some(start_point)) = (
                snapshot.range_for_buffer(buffer_id),
                range_start(&snapshot, buffer_id),
            ) else {
                return;
            };
            let crease_range =
                snapshot.anchor_after(start_point)..snapshot.anchor_before(range.end);
            editor.splice_inlays(
                &[],
                vec![Inlay::plain_text(
                    inlay_id,
                    crease_range.start,
                    reason_text.as_str(),
                )],
                cx,
            );
            if !is_split {
                let reason = SharedString::from(reason.to_string());
                let placeholder = FoldPlaceholder {
                    render: Arc::new({
                        let reason = reason.clone();
                        move |fold_id, _range, cx| {
                            FoldPlaceholder::fold_element_with(fold_id, reason.clone(), cx)
                        }
                    }),
                    constrain_width: false,
                    merge_adjacent: false,
                    type_tag: Some(TypeId::of::<NoTextChangeFold>()),
                    collapsed_text: Some(reason),
                };
                editor.fold_creases(
                    vec![Crease::simple(crease_range, placeholder)],
                    false,
                    window,
                    cx,
                );
            }
        });
    });
    ReasonState { inlay_id }
}

fn range_start(snapshot: &multi_buffer::MultiBufferSnapshot, buffer_id: BufferId) -> Option<Point> {
    snapshot
        .range_for_buffer(buffer_id)
        .map(|range| range.start)
}

/// Takes the inlay and fold of [`show_reason`] away again, once the file
/// shows lines after all or leaves the view.
pub(super) fn clear_reason(
    diff: &DiffMultibuffer,
    display_buffer: &Entity<Buffer>,
    state: &ReasonState,
    cx: &mut Context<DiffMultibuffer>,
) {
    let buffer_id = display_buffer.read(cx).remote_id();
    diff.editor().update(cx, |editor, cx| {
        editor.rhs_editor().update(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            if let Some(range) = snapshot.range_for_buffer(buffer_id) {
                let unfold_range =
                    snapshot.anchor_after(range.start)..snapshot.anchor_before(range.end);
                editor.remove_folds_with_type(
                    &[unfold_range],
                    TypeId::of::<NoTextChangeFold>(),
                    false,
                    cx,
                );
            }
            editor.splice_inlays(&[state.inlay_id], Vec::new(), cx);
        });
    });
}

/// The repo path of the file at the cursor, if that file is shown.
fn repo_path_at_cursor(diff: &DiffMultibuffer, cx: &App) -> Option<RepoPath> {
    diff.active_project_path(cx).and_then(|project_path| {
        diff.repo(cx)
            .and_then(|repo| repo.read(cx).project_path_to_repo_path(&project_path, cx))
    })
}

/// What staging the whole file at the cursor means in this view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WholeFileStageAction {
    /// `git add` the file: it has unstaged changes in this view.
    Stage,
    /// `git reset` the file: it has only staged changes in this view.
    Unstage,
}

/// What restoring the whole file at the cursor means in this view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WholeFileRestoreAction {
    /// Restore the worktree file from the index (`git checkout --`): the
    /// Unstaged view, discarding only what the index has not taken.
    FromIndex,
    /// Restore the worktree file from HEAD: the Uncommitted view, when the
    /// file has no unstaged changes that a HEAD checkout would destroy.
    FromHead,
}

/// Whether `repo_path` has no hunks to show in this view (a file with hunks
/// or conflicts keeps the editor's hunk actions).
fn is_without_hunks<'a>(
    diff: &'a DiffMultibuffer,
    repo_path: &RepoPath,
    cx: &App,
) -> Option<&'a super::BufferSubscriptions> {
    let subscriptions = diff.buffer_subscriptions.get(repo_path)?;
    subscriptions
        ._diff
        .read(cx)
        .snapshot(cx)
        .is_empty()
        .then_some(subscriptions)
}

/// The whole-file stage action for `repo_path` in this view, or `None` when
/// the file has hunks, when its status is gone, or when this view does not
/// stage whole files (a branch diff is read-only).
pub(super) fn whole_file_stage_action(
    diff: &DiffMultibuffer,
    repo_path: &RepoPath,
    cx: &App,
) -> Option<WholeFileStageAction> {
    is_without_hunks(diff, repo_path, cx)?;
    let entry = diff.repo(cx)?.read(cx).status_for_path(repo_path)?;
    let staging = entry.status.staging();
    match diff.diff_base(cx) {
        DiffBase::Head | DiffBase::Index => staging
            .has_unstaged()
            .then_some(WholeFileStageAction::Stage),
        DiffBase::Staged => (staging.has_staged() && !staging.has_unstaged())
            .then_some(WholeFileStageAction::Unstage),
        DiffBase::Merge { .. } | DiffBase::WorkingTree { .. } => None,
    }
}

/// The whole-file restore action for `repo_path` in this view, or `None`
/// when the file has hunks, when its status is gone, when restoring would
/// discard unsaved edits or work the view does not show, or when this view
/// does not restore from disk (a branch diff, and the Staged view, whose
/// file content is the index's, not the worktree's).
pub(super) fn whole_file_restore_action(
    diff: &DiffMultibuffer,
    repo_path: &RepoPath,
    cx: &App,
) -> Option<WholeFileRestoreAction> {
    let subscriptions = is_without_hunks(diff, repo_path, cx)?;
    let entry = diff.repo(cx)?.read(cx).status_for_path(repo_path)?;
    let staging = entry.status.staging();
    match diff.diff_base(cx) {
        DiffBase::Head => (staging.has_staged()
            && !staging.has_unstaged()
            && !subscriptions.has_unsaved_edits(cx))
        .then_some(WholeFileRestoreAction::FromHead),
        DiffBase::Index => (staging.has_unstaged() && !subscriptions.has_unsaved_edits(cx))
            .then_some(WholeFileRestoreAction::FromIndex),
        DiffBase::Staged | DiffBase::Merge { .. } | DiffBase::WorkingTree { .. } => None,
    }
}

pub(super) type ReasonsByBuffer = HashMap<BufferId, ReasonState>;

/// Why a changed file has no lines to show, if it has none: the words the
/// Changes tab of the Agents window uses, decided from its normalized base
/// text and, for line endings, from the stored line ending of its committed
/// or staged text (both bases were normalized before they were compared, so
/// a line-ending-only change looks unchanged to the text alone).
///
/// A reason is only ever returned for a file the view shows nothing else
/// for: no primary-diff hunks and no conflicts (the caller checks conflicts
/// by only applying a reason to an excerpt it built from the whole file).
/// In particular a purely staged file in the Uncommitted view has primary
/// hunks, so the secondary (unstaged) side being empty must not fold it
/// behind "No text changes".
pub(super) fn reason_for_file(
    diff: &DiffMultibuffer,
    repo_path: &RepoPath,
    snapshot: &language::BufferSnapshot,
    diff_snapshot: &buffer_diff::BufferDiffSnapshot,
    main_buffer: &Entity<Buffer>,
    cx: &App,
) -> Option<&'static str> {
    if !diff_snapshot.is_empty() {
        return None;
    }
    // Only a file that still has changes against this view's base gets a row.
    // A file that matches its base again (its status is gone, or unmodified
    // in the relevant part) must leave the view empty, as before: giving it
    // a reason excerpt would keep it on screen forever.
    let repository = diff.repo(cx)?;
    let changed = repository
        .read(cx)
        .status_for_path(repo_path)
        .is_some_and(|entry| entry.status.has_changes());
    if !changed && !diff.branch_diff.read(cx).diff_base().uses_tree_diff() {
        return None;
    }
    let buffer_text = snapshot.text();
    let base_text = diff_snapshot.base_text_string();
    let git_store = diff.project.read(cx).git_store().clone();
    let buffer_id = main_buffer.read(cx).remote_id();
    let (head_line_ending, index_line_ending) = git_store.read(cx).base_line_endings(buffer_id, cx);
    let buffer_line_ending = snapshot.text.line_ending();
    let line_endings_changed = [head_line_ending, index_line_ending]
        .into_iter()
        .flatten()
        .any(|base| buffer_text.contains('\n') && base != buffer_line_ending);
    if line_endings_changed && base_text.as_deref() == Some(buffer_text.as_str()) {
        return Some(git_ui_core::no_text_change::ONLY_LINE_ENDINGS_CHANGED);
    }
    let secondary_base = diff_snapshot
        .secondary_diff()
        .and_then(|secondary| secondary.base_text_string());
    git_ui_core::no_text_change::no_text_change_reason(base_text.as_deref(), &buffer_text).or_else(
        || {
            git_ui_core::no_text_change::no_text_change_reason(
                secondary_base.as_deref(),
                &buffer_text,
            )
        },
    )
}

/// The lines git counts for a file that shows no hunks in this view, for the
/// header totals: a line-ending-only file counts every line as added and
/// removed, exactly as `git diff --numstat` counts it in the Changes list,
/// while a permission-only file counts nothing. Files with hunks contribute
/// nothing here; their lines are already in the multibuffer's own total.
pub(super) fn no_text_changed_lines(
    diff: &DiffMultibuffer,
    repo_path: &RepoPath,
    cx: &App,
) -> (u32, u32) {
    let Some(subscriptions) = diff.buffer_subscriptions.get(repo_path) else {
        return (0, 0);
    };
    if !subscriptions._diff.read(cx).snapshot(cx).is_empty() {
        return (0, 0);
    }
    let Some(repository) = diff.repo(cx) else {
        return (0, 0);
    };
    let Some(entry) = repository.read(cx).status_for_path(repo_path) else {
        return (0, 0);
    };
    let stat = match diff.diff_base(cx) {
        DiffBase::Staged => entry.staged_diff_stat,
        DiffBase::Index => entry.unstaged_diff_stat,
        DiffBase::Head | DiffBase::Merge { .. } | DiffBase::WorkingTree { .. } => entry.diff_stat,
    };
    stat.map(|stat| (stat.added, stat.deleted))
        .unwrap_or((0, 0))
}

/// The excerpt ranges for one registered buffer, and its reason if it has
/// none to show: the file's hunks, or — when it has none and a reason
/// explains why — the whole file, which [`apply_reason`] then folds behind
/// the reason once the excerpt exists. A reason is only ever shown on that
/// whole-file excerpt: a file with hunks or conflicts keeps them visible,
/// never folded behind a reason that belongs to the other side of the view.
/// The previous reason of the file (inlay and fold) is taken away here, so
/// a file that gained lines loses its reason row.
#[allow(
    clippy::too_many_arguments,
    reason = "registration of one buffer needs its entities and path"
)]
pub(super) fn excerpt_ranges_and_reason(
    diff: &mut DiffMultibuffer,
    display_buffer: &Entity<Buffer>,
    main_buffer: &Entity<Buffer>,
    diff_entity: &Entity<buffer_diff::BufferDiff>,
    repo_path: &RepoPath,
    conflict_set: &Option<Entity<ConflictSet>>,
    cx: &mut Context<DiffMultibuffer>,
) -> (Vec<std::ops::Range<Point>>, Option<&'static str>) {
    let snapshot = display_buffer.read(cx).snapshot();
    let diff_snapshot = diff_entity.read(cx).snapshot(cx);
    let buffer_id = snapshot.remote_id();

    let conflict_ranges = conflict_set.as_ref().and_then(|conflict_set| {
        let conflicts = conflict_set.read(cx).snapshot();
        let conflicts = conflicts
            .conflicts
            .iter()
            .map(|conflict| conflict.range.to_point(&snapshot))
            .collect::<Vec<_>>();
        (!conflicts.is_empty()).then_some(conflicts)
    });
    let hunks: Vec<_> = conflict_ranges.unwrap_or_else(|| {
        diff_snapshot
            .hunks_intersecting_range(Anchor::min_max_range_for_buffer(buffer_id), &snapshot)
            .map(|diff_hunk| diff_hunk.buffer_range.to_point(&snapshot))
            .collect()
    });

    let reason = reason_for_file(diff, repo_path, &snapshot, &diff_snapshot, main_buffer, cx)
        .filter(|_| conflict_ranges.is_none());
    let excerpt_ranges = if hunks.is_empty() && reason.is_some() {
        vec![Point::zero()..snapshot.max_point()]
    } else {
        hunks
    };

    if let Some(previous) = diff.no_text_reasons.remove(&buffer_id) {
        clear_reason(diff, display_buffer, &previous, cx);
    }
    (excerpt_ranges, reason.filter(|_| excerpt_ranges.len() == 1))
}

/// Shows `reason` on the whole-file excerpt of `display_buffer`, which the
/// caller has just registered. Must run after the excerpt exists in the
/// editor, or there is no range to carry the inlay.
pub(super) fn apply_reason(
    diff: &mut DiffMultibuffer,
    display_buffer: &Entity<Buffer>,
    reason: Option<&'static str>,
    window: &mut Window,
    cx: &mut Context<DiffMultibuffer>,
) {
    if let Some(reason) = reason {
        let buffer_id = display_buffer.read(cx).remote_id();
        let state = show_reason(diff, display_buffer, reason, window, cx);
        diff.no_text_reasons.insert(buffer_id, state);
    }
}

impl DiffMultibuffer {
    /// The whole-file stage action for the file at the cursor, for the
    /// toolbar buttons of the views wrapping this diff.
    pub(crate) fn whole_file_stage_action_at_cursor(
        &self,
        cx: &App,
    ) -> Option<WholeFileStageAction> {
        whole_file_stage_action(self, &repo_path_at_cursor(self, cx)?, cx)
    }

    /// The whole-file restore action for the file at the cursor, for the
    /// toolbar buttons of the views wrapping this diff.
    pub(crate) fn whole_file_restore_action_at_cursor(
        &self,
        cx: &App,
    ) -> Option<WholeFileRestoreAction> {
        whole_file_restore_action(self, &repo_path_at_cursor(self, cx)?, cx)
    }

    /// Whether the whole-file stage action at the cursor is the staging
    /// direction a toolbar button asked for (`true` to stage, `false` to
    /// unstage).
    pub(super) fn whole_file_stage_matches(&self, stage: bool, cx: &App) -> bool {
        matches!(
            (stage, self.whole_file_stage_action_at_cursor(cx)),
            (true, Some(WholeFileStageAction::Stage))
                | (false, Some(WholeFileStageAction::Unstage))
        )
    }

    /// The `git diff --numstat` lines of the files that show no hunks,
    /// to add to [`Self::calculate_changed_lines`]: the header of a view
    /// counts a line-ending-only file the way git counts it in the Changes
    /// list, even though the diff itself normalizes the endings away.
    pub(crate) fn no_text_changed_lines_total(&self, cx: &App) -> (u32, u32) {
        let mut total: (u32, u32) = (0, 0);
        for repo_path in self.buffer_subscriptions.keys() {
            let (added, deleted) = no_text_changed_lines(self, repo_path, cx);
            total.0 = total.0.saturating_add(added);
            total.1 = total.1.saturating_add(deleted);
        }
        total
    }

    /// Drops the reasons of files that are not live in the view any more:
    /// retained buffers, and every buffer after a repository switch (the
    /// retaining path readmits by repo path, so a reason keyed by buffer id
    /// of another repository's buffer must not survive it).
    pub(super) fn prune_no_text_reasons(&mut self, cx: &App) {
        let live: std::collections::HashSet<BufferId> = self
            .buffer_subscriptions
            .values()
            .map(|subscription| subscription.display_buffer.read(cx).remote_id())
            .collect();
        self.no_text_reasons
            .retain(|buffer_id, _| live.contains(buffer_id));
    }

    /// Stages or unstages the whole file at the cursor, when it has no hunks
    /// to show and therefore no hunk for the editor's Toggle Staged to act
    /// on. Returns whether it acted, so the caller can keep the action from
    /// bubbling to the editor.
    pub(super) fn toggle_staged_file_at_cursor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(repo_path) = repo_path_at_cursor(self, cx) else {
            return false;
        };
        let Some(action) = whole_file_stage_action(self, &repo_path, cx) else {
            return false;
        };
        let Some(repository) = self.repo(cx) else {
            return false;
        };
        let task = repository.update(cx, |repository, cx| match action {
            WholeFileStageAction::Stage => repository.stage_entries(vec![repo_path], cx),
            WholeFileStageAction::Unstage => repository.unstage_entries(vec![repo_path], cx),
        });
        task.detach_and_notify_err(self.workspace.clone(), window, cx);
        true
    }

    /// Restores the whole file at the cursor from the view's own base, when
    /// it has no hunks to restore. Returns whether it acted, so the caller
    /// can keep the action from bubbling to the editor.
    pub(super) fn restore_file_at_cursor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(repo_path) = repo_path_at_cursor(self, cx) else {
            return false;
        };
        let Some(action) = whole_file_restore_action(self, &repo_path, cx) else {
            return false;
        };
        let Some(repository) = self.repo(cx) else {
            return false;
        };
        self.restore_file_from_disk(action, repo_path, repository, window, cx);
        true
    }

    fn restore_file_from_disk(
        &mut self,
        action: WholeFileRestoreAction,
        repo_path: RepoPath,
        repository: Entity<project::git_store::Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reload = self
            .buffer_subscriptions
            .get(&repo_path)
            .map(|subscription| subscription.display_buffer.clone());
        let task = repository.update(cx, |repository, cx| match action {
            WholeFileRestoreAction::FromIndex => {
                repository.checkout_index_files(vec![repo_path], cx)
            }
            WholeFileRestoreAction::FromHead => {
                repository.checkout_files("HEAD", vec![repo_path], cx)
            }
        });
        let workspace = self.workspace.clone();
        cx.spawn_in(window, async move |this, cx| -> Result<()> {
            task.await?;
            let reload_task = this.update(cx, |this, cx| {
                if let Some(display_buffer) = reload.as_ref()
                    && this
                        .buffer_subscriptions
                        .values()
                        .any(|subscription| subscription.display_buffer == *display_buffer)
                {
                    Some(display_buffer.update(cx, |buffer, cx| buffer.reload(cx)))
                } else {
                    None
                }
            })?;
            if let Some(reload_task) = reload_task {
                reload_task.await??;
            }
            Ok(())
        })
        .detach_and_notify_err(workspace, window, cx);
    }
}
