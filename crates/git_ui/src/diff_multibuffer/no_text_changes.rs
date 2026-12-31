use std::{any::TypeId, collections::HashMap, sync::Arc};

use anyhow::Result;
use editor::{
    Inlay,
    display_map::{Crease, FoldPlaceholder},
};
use git::{repository::RepoPath, status::StageStatus};
use gpui::{App, Context, Entity, Window};
use language::{Anchor, Buffer, BufferId, OffsetRangeExt as _, Point};
use project::{ConflictSet, InlayId, git_store::diff_buffer_list::DiffBase};
use ui::prelude::*;
use util::ResultExt as _;
use workspace::notifications::NotifyTaskExt;

use crate::git_panel::GitPanel;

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

/// The repo path of the file at the cursor, if that file is shown. `None` when
/// the selection contains hunks: they belong to the editor's hunk actions, also
/// when the selection ends in a file without changed lines.
fn repo_path_at_cursor(diff: &DiffMultibuffer, cx: &App) -> Option<RepoPath> {
    let (has_selection, ranges) = diff.selected_ranges(cx);
    if has_selection {
        let snapshot = diff.multibuffer.read(cx).snapshot(cx);
        let editor = diff.editor().read(cx).rhs_editor().read(cx);
        if editor
            .diff_hunks_in_ranges(&ranges, &snapshot)
            .next()
            .is_some()
        {
            return None;
        }
    }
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

/// Whether `repo_path` has no hunks to show in this view (a file with hunks
/// or conflicts keeps the editor's hunk actions). The excerpt ranges come
/// from the primary diff only; the secondary (unstaged) side only annotates
/// those hunks. So a primary-empty file has no lines to show even when its
/// secondary side has hunks (a change staged, then the worktree file put
/// back to HEAD), and whole-file stage/restore must take over there too.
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

/// The staging state `repo_path` is effectively in: the last stage or
/// unstage job this repository ran for it wins over the status snapshot,
/// which only catches up when git status runs again. Without that, a
/// second Toggle Staged on a row staged a moment ago reads the stale
/// snapshot, decides to stage again, and does nothing visible. The same
/// `GitPanel::pending_stage_status` decides the panel's checkboxes, so a
/// Restore registers as unstaged here too.
fn effective_staging(
    diff: &DiffMultibuffer,
    repo_path: &RepoPath,
    status: git::status::FileStatus,
    cx: &App,
) -> StageStatus {
    let Some(repository) = diff.repo(cx) else {
        return status.staging();
    };
    GitPanel::pending_stage_status(repo_path, repository.read(cx))
        .unwrap_or_else(|| status.staging())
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
    let staging = effective_staging(diff, repo_path, entry.status, cx);
    match diff.diff_base(cx) {
        DiffBase::Head => {
            if staging.has_unstaged() {
                Some(WholeFileStageAction::Stage)
            } else if staging.has_staged() {
                Some(WholeFileStageAction::Unstage)
            } else {
                None
            }
        }
        DiffBase::Index => staging
            .has_unstaged()
            .then_some(WholeFileStageAction::Stage),
        DiffBase::Staged => (staging.has_staged() && !staging.has_unstaged())
            .then_some(WholeFileStageAction::Unstage),
        DiffBase::Merge { .. } | DiffBase::WorkingTree { .. } => None,
    }
}

/// Whether restoring [`restore_file_at_cursor`] would discard the whole
/// file at `repo_path` in this view. Only Uncommitted Changes (the `Head`
/// base) restores a file that shows no lines: it brings the file back to
/// HEAD, staged, unstaged or both, like Restore does for hunks there. In
/// every other view such a row has nothing to restore from disk (the
/// Staged view shows the index's content, a branch diff is read-only), and
/// a file with unsaved edits is never discarded under the user.
pub(super) fn whole_file_restore_action(
    diff: &DiffMultibuffer,
    repo_path: &RepoPath,
    cx: &App,
) -> bool {
    if !matches!(diff.diff_base(cx), DiffBase::Head) {
        return false;
    }
    let Some(subscriptions) = is_without_hunks(diff, repo_path, cx) else {
        return false;
    };
    let changed = diff.repo(cx).is_some_and(|repo| {
        repo.read(cx)
            .status_for_path(repo_path)
            .is_some_and(|entry| entry.status.has_changes())
    });
    changed && !subscriptions.has_unsaved_edits(cx)
}

pub(super) type ReasonsByBuffer = HashMap<BufferId, ReasonState>;

/// Why a changed file has no lines to show, if it has none: the words the
/// Changes tab of the Agents window uses, decided from its normalized base
/// text and, for line endings, from the stored line ending of its committed
/// or staged text (both bases were normalized before they were compared, so
/// a line-ending-only change looks unchanged to the text alone).
///
/// A reason is only ever returned for a file the view shows nothing else
/// for: the primary diff has no hunks — the excerpt ranges come from it
/// alone, so nothing else is shown — and no conflicts (the caller checks
/// conflicts by only applying a reason to an excerpt it built from the
/// whole file). In particular a purely staged file in the Uncommitted
/// view has primary hunks, so its empty secondary (unstaged) side never
/// folds it behind "No text changes".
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
    let base_line_endings = git_store.read(cx).base_line_endings(buffer_id, cx);
    let buffer_line_ending = snapshot.text.line_ending();
    let line_endings_changed = base_line_endings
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

/// The lines git counts for a file that shows no lines in this view, for the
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
    let diff_snapshot = subscriptions._diff.read(cx).snapshot(cx);
    if !diff_snapshot.is_empty() {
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

/// The entities that belong to one registered buffer: everything
/// [`excerpt_ranges_and_reason`] and `register_buffer`'s subscriptions need
/// from the caller, passed as one value instead of a fence of arguments.
pub(super) struct RegisteredBuffer {
    pub(super) display_buffer: Entity<Buffer>,
    pub(super) main_buffer: Entity<Buffer>,
    pub(super) diff: Entity<buffer_diff::BufferDiff>,
    pub(super) conflict_set: Option<Entity<ConflictSet>>,
}

/// The excerpt ranges for one registered buffer, and its reason if it has
/// none to show: the file's hunks, or — when it has none and a reason
/// explains why — the whole file, which [`apply_reason`] then folds behind
/// the reason once the excerpt exists. A reason is only ever shown on that
/// whole-file excerpt: a file with hunks or conflicts keeps them visible,
/// never folded behind a reason that belongs to the other side of the view.
/// The previous reason of the file (inlay and fold) is taken away here, so
/// a file that gained lines loses its reason row.
pub(super) fn excerpt_ranges_and_reason(
    diff: &mut DiffMultibuffer,
    buffer: &RegisteredBuffer,
    repo_path: &RepoPath,
    cx: &mut Context<DiffMultibuffer>,
) -> (Vec<std::ops::Range<Point>>, Option<&'static str>) {
    let snapshot = buffer.display_buffer.read(cx).snapshot();
    let diff_snapshot = buffer.diff.read(cx).snapshot(cx);
    let buffer_id = snapshot.remote_id();

    let conflict_ranges = buffer.conflict_set.as_ref().and_then(|conflict_set| {
        let conflicts = conflict_set.read(cx).snapshot();
        let conflicts = conflicts
            .conflicts
            .iter()
            .map(|conflict| conflict.range.to_point(&snapshot))
            .collect::<Vec<_>>();
        (!conflicts.is_empty()).then_some(conflicts)
    });
    let has_conflicts = conflict_ranges.is_some();
    let hunks: Vec<_> = conflict_ranges.unwrap_or_else(|| {
        diff_snapshot
            .hunks_intersecting_range(Anchor::min_max_range_for_buffer(buffer_id), &snapshot)
            .map(|diff_hunk| diff_hunk.buffer_range.to_point(&snapshot))
            .collect()
    });

    let reason = reason_for_file(
        diff,
        repo_path,
        &snapshot,
        &diff_snapshot,
        &buffer.main_buffer,
        cx,
    )
    .filter(|_| !has_conflicts);
    let excerpt_ranges = if hunks.is_empty() && reason.is_some() {
        vec![Point::zero()..snapshot.max_point()]
    } else {
        hunks
    };

    if let Some(previous) = diff.no_text_reasons.remove(&buffer_id) {
        clear_reason(diff, &buffer.display_buffer, &previous, cx);
    }
    let reason = reason.filter(|_| excerpt_ranges.len() == 1);
    (excerpt_ranges, reason)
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

    /// Restores the whole file at the cursor back to HEAD, when it has no
    /// hunks to restore and this view is Uncommitted Changes. Returns
    /// whether it acted, so the caller can keep the action from bubbling
    /// to the editor.
    pub(super) fn restore_file_at_cursor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(repo_path) = repo_path_at_cursor(self, cx) else {
            return false;
        };
        if !whole_file_restore_action(self, &repo_path, cx) {
            return false;
        }
        let Some(repository) = self.repo(cx) else {
            return false;
        };
        self.restore_file_from_head(repo_path, repository, window, cx);
        true
    }

    fn restore_file_from_head(
        &mut self,
        repo_path: RepoPath,
        repository: Entity<project::git_store::Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reload = self
            .buffer_subscriptions
            .get(&repo_path)
            .map(|subscription| subscription.display_buffer.clone());
        let workspace = self.workspace.clone();
        cx.spawn_in(window, async move |this, cx| -> Result<()> {
            // The checkout waits on the repository's git queue, so the
            // unsaved-edits check at dispatch is not enough: an edit typed
            // (or an external change) since then must not be overwritten.
            // Re-check and enqueue in one foreground update, so nothing can
            // run between the two. The queue wait itself stays unguarded;
            // the reload below preserves conflicts instead of discarding.
            let checkout = this.update(cx, |this, cx| {
                if whole_file_restore_action(this, &repo_path, cx) {
                    Some(repository.update(cx, |repository, cx| {
                        // `git checkout HEAD -- <path>` also resets the
                        // index entry for a purely staged file, so this one
                        // spelling restores a file whether its change is
                        // staged, unstaged or both.
                        repository.checkout_files("HEAD", vec![repo_path], cx)
                    }))
                } else {
                    None
                }
            });
            let Some(Some(checkout)) = checkout.log_err() else {
                return Ok(());
            };
            checkout.await?;
            // A released diff entity (the view was closed mid-restore)
            // leaves nothing to reload; log it instead of dropping it.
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
            });
            if let Some(Some(reload_task)) = reload_task.log_err() {
                reload_task.await??;
            }
            Ok(())
        })
        .detach_and_notify_err(workspace, window, cx);
    }
}
