//! The project folder and the repository that the title bar names.

use std::path::Path;

use gpui::{App, Entity};

use crate::TitleBar;

pub(crate) fn linked_worktree_name_anchor<'a>(
    main_worktree_path: Option<&'a Path>,
    repository_identity_path: Option<&'a Path>,
    is_linked_worktree: bool,
) -> Option<&'a Path> {
    main_worktree_path.or_else(|| {
        is_linked_worktree
            .then_some(repository_identity_path)
            .flatten()
    })
}

impl TitleBar {
    /// Returns the worktree to display in the title bar.
    /// - Prefer the worktree owning the project's active repository
    /// - Fall back to the first visible worktree
    pub fn effective_active_worktree(&self, cx: &App) -> Option<Entity<project::Worktree>> {
        let project = self.project.read(cx);

        if let Some(repo) = project.active_repository(cx) {
            let repo = repo.read(cx);
            let repo_path = &repo.work_directory_abs_path;

            let worktrees = || project.visible_worktrees(cx);
            let folder = worktrees()
                .find(|worktree| worktree.read(cx).abs_path().starts_with(repo_path.as_ref()))
                .or_else(|| {
                    worktrees().find(|tree| repo_path.starts_with(tree.read(cx).abs_path()))
                });
            if folder.is_some() {
                return folder;
            }
        }

        project.visible_worktrees(cx).next()
    }

    pub(super) fn get_repository_for_worktree(
        &self,
        worktree: &Entity<project::Worktree>,
        cx: &App,
    ) -> Option<Entity<project::git_store::Repository>> {
        let project = self.project.read(cx);
        let git_store = project.git_store().read(cx);
        let worktree_path = worktree.read(cx).abs_path();

        // The Git actions work on the active repository, also one nested in the folder.
        if let Some(active) = git_store.active_repository()
            && active
                .read(cx)
                .work_directory_abs_path
                .starts_with(&worktree_path)
        {
            return Some(active);
        }

        git_store
            .repositories()
            .values()
            .filter(|repo| {
                let repo_path = &repo.read(cx).work_directory_abs_path;
                worktree_path == *repo_path || worktree_path.starts_with(repo_path.as_ref())
            })
            .max_by_key(|repo| repo.read(cx).work_directory_abs_path.as_os_str().len())
            .cloned()
    }
}
