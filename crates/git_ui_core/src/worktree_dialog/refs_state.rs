use std::sync::Arc;

use gpui::{AppContext as _, Context, SharedString, Window};
use util::ResultExt as _;

use super::{BranchEntry, BranchMode, LoadedRefs, NewWorktreeForm, RefKind};

#[derive(Debug)]
pub(super) enum RefsState {
    NoRepository,
    Loading,
    Loaded(Arc<LoadedRefs>),
    Failed(SharedString),
}

impl RefsState {
    /// The refs, or why the form cannot ask for a worktree before they are read.
    pub(super) fn loaded(&self) -> Result<&Arc<LoadedRefs>, String> {
        match self {
            RefsState::Loaded(refs) => Ok(refs),
            RefsState::Loading => Err("Loading branches…".to_string()),
            RefsState::Failed(error) => Err(format!("Cannot read the branches: {error}")),
            RefsState::NoRepository => Err("Choose a repository".to_string()),
        }
    }
}

impl NewWorktreeForm {
    /// Reads the branches and worktrees again, as after a change outside the form, and keeps
    /// what is chosen and typed.
    pub fn refresh_refs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.clone() else {
            return;
        };
        if !matches!(self.refs, RefsState::Loaded(_)) {
            self.select_repository(repository, window, cx);
            return;
        }
        self.load_generation += 1;
        let generation = self.load_generation;
        let load = self.backend.load_refs(&repository, cx);
        self._load_refs = cx.spawn_in(window, async move |this, cx| {
            // What is shown stays until the next change if Git can't list the branches now.
            let Some(refs) = load.await.log_err() else {
                return;
            };
            let refs = cx
                .background_spawn(futures::future::lazy(move |_| LoadedRefs::new(refs)))
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.load_generation == generation {
                    this.apply_refreshed_refs(Arc::new(refs), window, cx);
                }
            })
            .log_err();
        });
    }

    fn apply_refreshed_refs(
        &mut self,
        refs: Arc<LoadedRefs>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chosen_base = still_listed(self.chosen_base.take(), BranchMode::New, &refs)
            .or_else(|| refs.default_base().cloned());
        self.chosen_checkout =
            still_listed(self.chosen_checkout.take(), BranchMode::Existing, &refs)
                .or_else(|| refs.default_checkout().cloned());
        self.refs = RefsState::Loaded(refs);
        self.show_mode_in_list(window, cx);
        self.follow_branch_with_folder_name(window, cx);
        cx.notify();
    }
}

fn still_listed(
    chosen: Option<BranchEntry>,
    mode: BranchMode,
    refs: &LoadedRefs,
) -> Option<BranchEntry> {
    let chosen = chosen?;
    if matches!(chosen.kind, RefKind::Other { .. }) {
        return Some(chosen);
    }
    refs.entries(mode)
        .iter()
        .find(|entry| entry.name == chosen.name && entry.kind == chosen.kind)
        .cloned()
}
