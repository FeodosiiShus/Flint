use anyhow::Result;
use git::repository::{
    ConflictSide, RepoPath, UnmergedStagePresence, split_conflicts_for_resolution,
};
use gpui::{App, Entity, Task};
use project::{Project, git_store::Repository};

use crate::merge_tool::conflicts_dialog::{FileText, write_file_text};
use crate::merge_tool::merge_window::MergeResult;

pub(super) struct AppliedMerge {
    pub(super) project: Entity<Project>,
    pub(super) repository: Entity<Repository>,
    pub(super) repo_path: RepoPath,
    pub(super) presence: UnmergedStagePresence,
    pub(super) reversed: bool,
    pub(super) mode_conflict: bool,
    pub(super) result: MergeResult,
    pub(super) content: FileText,
}

pub(super) fn conflict_side_for_result(
    result: MergeResult,
    reversed: bool,
) -> Option<ConflictSide> {
    match result {
        MergeResult::Left => Some(ConflictSide::for_accepted_version(false, reversed)),
        MergeResult::Right => Some(ConflictSide::for_accepted_version(true, reversed)),
        MergeResult::Resolved | MergeResult::Cancel => None,
    }
}

pub(super) fn apply_merge_result(applied: AppliedMerge, cx: &mut App) -> Task<Result<()>> {
    let AppliedMerge {
        project,
        repository,
        repo_path,
        presence,
        reversed,
        mode_conflict,
        result,
        content,
    } = applied;
    if mode_conflict && matches!(result, MergeResult::Left | MergeResult::Right) {
        return repository.update(cx, |repository, cx| {
            repository.accept_conflict_side(
                vec![(repo_path, presence)],
                result == MergeResult::Right,
                reversed,
                cx,
            )
        });
    }
    let write = write_file_text(project, repository.clone(), repo_path.clone(), content, cx);
    cx.spawn(async move |cx| {
        write.await?;
        let side = conflict_side_for_result(result, reversed);
        let (to_add, to_remove) = split_conflicts_for_resolution(&[(repo_path, presence)], side);
        repository
            .update(cx, |repository, cx| {
                repository.mark_conflicts_resolved(to_add, to_remove, cx)
            })
            .await
    })
}
