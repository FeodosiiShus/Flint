use std::path::Path;

use gpui::{Context, Entity};
use language::Buffer;

use super::GitStore;
#[cfg(feature = "test-support")]
use super::ParkedRepository;
use crate::ProjectItem as _;

impl GitStore {
    pub(super) fn activate_parked_repositories_under(
        &mut self,
        work_directory_abs_path: &Path,
        cx: &mut Context<Self>,
    ) {
        self.activate_parked_repositories(
            |parked| {
                parked
                    .work_directory_abs_path
                    .starts_with(work_directory_abs_path)
            },
            cx,
        );
    }

    #[cfg(feature = "test-support")]
    pub fn parked_repositories(&self) -> &[ParkedRepository] {
        &self.parked_repositories
    }

    #[cfg(feature = "test-support")]
    pub fn activate_all_parked_repositories(&mut self, cx: &mut Context<Self>) {
        self.activate_parked_repositories(|_| true, cx);
    }

    pub(super) fn activate_parked_repositories_for_buffer(
        &mut self,
        buffer: &Entity<Buffer>,
        cx: &mut Context<Self>,
    ) {
        if self.parked_repositories.is_empty() {
            return;
        }
        if let Some(abs_path) = buffer
            .read(cx)
            .project_path(cx)
            .and_then(|project_path| self.worktree_store.read(cx).absolutize(&project_path, cx))
        {
            self.activate_parked_repositories_for_path(&abs_path, cx);
        }
    }

    pub fn activate_parked_repositories_for_path(
        &mut self,
        abs_path: &Path,
        cx: &mut Context<Self>,
    ) {
        self.activate_parked_repositories(
            |parked| abs_path.starts_with(&parked.work_directory_abs_path),
            cx,
        );
    }
}
