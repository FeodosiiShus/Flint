use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use fs::Fs;
use gpui::{App, AppContext as _, Context, Entity, SharedString, Subscription, Task};

use super::{FolderChanges, Refresh};
use crate::{
    AgentSession, AgentsWindow,
    thread::{BranchChangeSet, ChangesState, FolderChangeSet, working_folder::WorkingFolder},
    thread_store::ThreadId,
    worktree::{self, FolderRepository},
};

const MAX_FOLLOWED_FOLDERS: usize = 64;

#[derive(Default)]
pub(crate) struct FollowedFolders {
    folders: Vec<FollowedFolder>,
    running_searches: usize,
}

struct FollowedFolder {
    folder: PathBuf,
    state: FolderState,
    _opening: Task<()>,
}

enum FolderState {
    Opening,
    NoRepository,
    Failed(SharedString),
    Open {
        changes: Entity<FolderChanges>,
        _subscription: Subscription,
    },
}

impl FollowedFolder {
    fn changes(&self) -> Option<&Entity<FolderChanges>> {
        match &self.state {
            FolderState::Open { changes, .. } => Some(changes),
            FolderState::Opening | FolderState::NoRepository | FolderState::Failed(_) => None,
        }
    }
}

impl FollowedFolders {
    #[cfg(feature = "bench-support")]
    pub(crate) fn leave_unread(&mut self, folder: PathBuf) {
        self.folders = vec![FollowedFolder {
            folder,
            state: FolderState::Opening,
            _opening: Task::ready(()),
        }];
    }

    fn repositories(&self) -> impl Iterator<Item = &Entity<FolderChanges>> {
        self.folders.iter().filter_map(FollowedFolder::changes)
    }

    pub(crate) fn repository_of(&self, folder: &Path) -> Option<&Entity<FolderChanges>> {
        self.folders
            .iter()
            .find(|followed| followed.folder == folder)?
            .changes()
    }

    fn has_known_counts(&self, cx: &App) -> bool {
        self.running_searches == 0
            && !self.folders.is_empty()
            && self.folders.iter().all(|followed| match &followed.state {
                FolderState::NoRepository => true,
                FolderState::Opening | FolderState::Failed(_) => false,
                FolderState::Open { changes, .. } => changes.read(cx).has_known_counts(),
            })
    }

    fn is_outside_git(&self, folder: &Path) -> bool {
        self.folders.iter().any(|followed| {
            followed.folder == folder && matches!(followed.state, FolderState::NoRepository)
        })
    }

    /// The reading state and uncommitted file count of `folder`'s own repository
    /// alone, for the commit button: what other followed folders hold must not
    /// enable a commit in this folder, and this folder's changes must not be
    /// hidden by another folder's state.
    pub(crate) fn commit_state_of(&self, folder: &Path, cx: &App) -> (ChangesState, usize) {
        let followed = self.folders.iter().find(|f| f.folder == folder);
        match followed.map(|f| &f.state) {
            None | Some(FolderState::Opening) => (ChangesState::Reading, 0),
            Some(FolderState::NoRepository) => (ChangesState::NoRepository, 0),
            Some(FolderState::Failed(error)) => (ChangesState::Failed(error.clone()), 0),
            Some(FolderState::Open { changes, .. }) => {
                let changes = changes.read(cx);
                let state = match changes.error() {
                    Some(error) => ChangesState::Failed(error.clone()),
                    None if changes.is_read() => ChangesState::Read,
                    None => ChangesState::Reading,
                };
                (state, changes.files().len())
            }
        }
    }

    fn state_of(&self, folder: &Path, cx: &App) -> ChangesState {
        for followed in &self.folders {
            let error = match &followed.state {
                FolderState::Failed(error) => Some(error.clone()),
                FolderState::Open { changes, .. } => changes.read(cx).error().cloned(),
                FolderState::Opening | FolderState::NoRepository => None,
            };
            if let Some(error) = error {
                return ChangesState::Failed(error);
            }
        }
        let state = self
            .folders
            .iter()
            .find(|followed| followed.folder == folder)
            .map(|followed| &followed.state);
        match state {
            None | Some(FolderState::Opening) => ChangesState::Reading,
            Some(FolderState::NoRepository) => ChangesState::NoRepository,
            Some(FolderState::Failed(error)) => ChangesState::Failed(error.clone()),
            Some(FolderState::Open { changes, .. }) => {
                let changes = changes.read(cx);
                match changes.error() {
                    Some(error) => ChangesState::Failed(error.clone()),
                    None if changes.is_read() => ChangesState::Read,
                    None => ChangesState::Reading,
                }
            }
        }
    }

    fn change_set(&self, home: &Path, cx: &App) -> FolderChangeSet {
        let mut listed_checkouts = HashSet::new();
        let mut diffs = Vec::new();
        let mut versions = Vec::new();
        for changes in self.repositories() {
            let changes = changes.read(cx);
            if !listed_checkouts.insert(changes.real_work_directory()) {
                continue;
            }
            for file in changes.files() {
                diffs.push(file.diff.clone());
                versions.push(file.version);
            }
        }
        FolderChangeSet {
            diffs,
            versions,
            state: self.state_of(home, cx),
        }
    }

    fn branch_changes(&self, cx: &App) -> BranchChangeSet {
        let mut listed_checkouts = HashSet::new();
        let mut diffs = Vec::new();
        let mut versions = Vec::new();
        let mut commits = 0;
        let mut branch = None;
        let mut without_commits = Vec::new();
        for entity in self.repositories() {
            let changes = entity.read(cx);
            if !listed_checkouts.insert(changes.real_work_directory()) {
                continue;
            }
            if branch.is_none() {
                branch = changes.branch().cloned();
            }
            let repo_commits = changes.branch_commit_count();
            commits += repo_commits;
            if repo_commits > 0 {
                for file in changes.branch_files() {
                    diffs.push(file.diff.clone());
                    versions.push(file.version);
                }
            } else if !changes.files().is_empty() {
                without_commits.push(entity.clone());
            }
        }
        if commits > 0 {
            for entity in without_commits {
                let changes = entity.read(cx);
                for file in changes.files() {
                    diffs.push(file.diff.clone());
                    versions.push(file.version);
                }
            }
        }
        BranchChangeSet {
            diffs,
            versions,
            commits,
            branch,
        }
    }
}

impl AgentsWindow {
    /// A folder trusted or restricted in the editor changes whether its
    /// repository here may run hooks and repo config.
    pub(crate) fn refresh_folder_trust(&mut self, cx: &mut Context<Self>) {
        for changes in self
            .folder_changes
            .values()
            .filter_map(|weak| weak.upgrade())
        {
            changes.update(cx, |changes, cx| changes.refresh_trust(cx));
        }
        for session in &self.sessions {
            for changes in session.followed.repositories() {
                changes.update(cx, |changes, cx| changes.refresh_trust(cx));
            }
        }
    }

    pub(crate) fn follow_folders(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let mut wanted = vec![session.directory.clone()];
        wanted.extend(
            session
                .working
                .as_ref()
                .map(|working| working.folder.clone()),
        );
        let thread = session.thread.read(cx);
        wanted.extend(thread.subagent_folders().cloned());
        if session.followed.is_outside_git(&session.directory) {
            wanted.extend(thread.edited_folders());
        }
        for changes in session.followed.repositories() {
            wanted.extend(changes.read(cx).nested_folders().iter().cloned());
        }
        let mut seen = HashSet::new();
        wanted.retain(|folder| seen.insert(folder.clone()));
        wanted.truncate(MAX_FOLLOWED_FOLDERS);

        let Some(session) = self.session_mut(id) else {
            return;
        };
        let mut known = std::mem::take(&mut session.followed.folders);
        let mut folders = Vec::with_capacity(wanted.len());
        for folder in wanted {
            let position = known.iter().position(|followed| followed.folder == folder);
            let followed = match position {
                Some(position) => known.swap_remove(position),
                None => FollowedFolder {
                    _opening: self.open_folder(id, folder.clone(), cx),
                    folder,
                    state: FolderState::Opening,
                },
            };
            folders.push(followed);
        }
        let has_dropped_folders = !known.is_empty();
        if let Some(session) = self.session_mut(id) {
            session.followed.folders = folders;
        }
        if has_dropped_folders {
            self.follow_folders(id, cx);
            self.show_folder_changes(id, cx);
        }
    }

    pub(crate) fn changed_lines(&self, session: &AgentSession, cx: &App) -> Option<(usize, usize)> {
        session.followed.has_known_counts(cx).then(|| {
            let diffs = session.thread.read(cx).changed_diffs();
            diffs.iter().fold((0, 0), |(added, removed), diff| {
                (added + diff.added, removed + diff.removed)
            })
        })
    }

    pub(crate) fn note_folder_search(&mut self, id: ThreadId) {
        if let Some(session) = self.session_mut(id) {
            session.followed.running_searches += 1;
        }
    }

    pub(crate) fn finish_folder_search(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            session.followed.running_searches -= 1;
        }
        self.store_changed_lines(id, cx);
        self.sync_changed_session(id, cx);
    }

    pub(crate) fn refresh_folders(
        &mut self,
        id: ThreadId,
        refresh: Refresh,
        cx: &mut Context<Self>,
    ) {
        self.follow_folders(id, cx);
        let Some(session) = self.session(id) else {
            return;
        };
        let mut looked_up = Vec::new();
        for followed in &session.followed.folders {
            let is_looked_up = match &followed.state {
                FolderState::Open { changes, .. } => {
                    changes.update(cx, |changes, cx| changes.refresh(refresh, cx));
                    true
                }
                FolderState::NoRepository | FolderState::Failed(_) => true,
                FolderState::Opening => false,
            };
            if is_looked_up {
                looked_up.push(followed.folder.clone());
            }
        }
        for folder in looked_up {
            let opening = self.open_folder(id, folder.clone(), cx);
            if let Some(followed) = self.followed_folder(id, &folder) {
                followed._opening = opening;
            }
        }
    }

    pub(crate) fn sync_shown_folders(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .active_session
            .filter(|_| self.window_visible)
            .and_then(|id| self.session(id))
            .into_iter()
            .flat_map(|session| session.followed.repositories())
            .cloned()
            .collect::<HashSet<_>>();
        for session in &self.sessions {
            for changes in session.followed.repositories() {
                let is_shown = shown.contains(changes);
                changes.update(cx, |changes, cx| changes.set_shown(is_shown, cx));
            }
        }
    }

    fn open_folder(&self, id: ThreadId, folder: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        let fs = self.app_state.fs.clone();
        let git_binary = self.services.git_binary.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn({
                    let folder = folder.clone();
                    async move { find_checkout(fs, &folder, git_binary.as_deref()).await }
                })
                .await;
            this.update(cx, |this, cx| {
                this.show_opened_folder(id, &folder, found, cx)
            })
            .ok();
        })
    }

    fn show_opened_folder(
        &mut self,
        id: ThreadId,
        folder: &Path,
        found: Result<Option<(FolderRepository, PathBuf)>>,
        cx: &mut Context<Self>,
    ) {
        let shown = self
            .session(id)
            .and_then(|session| session.followed.repository_of(folder))
            .cloned();
        let state = match found {
            Ok(Some((found, real_work_directory))) => {
                let changes = self.changes_of(found, real_work_directory, cx);
                if shown.as_ref() == Some(&changes) {
                    return;
                }
                let subscription = cx.observe(&changes, move |this, _, cx| {
                    this.follow_folders(id, cx);
                    this.show_folder_changes(id, cx);
                });
                FolderState::Open {
                    changes,
                    _subscription: subscription,
                }
            }
            Ok(None) => FolderState::NoRepository,
            Err(error) => {
                log::warn!("opening the repository of {}: {error:#}", folder.display());
                if shown.is_some() {
                    return;
                }
                FolderState::Failed(format!("{error:#}").into())
            }
        };
        let Some(followed) = self.followed_folder(id, folder) else {
            return;
        };
        followed.state = state;
        self.sync_shown_folders(cx);
        self.follow_folders(id, cx);
        self.show_folder_changes(id, cx);
    }

    fn changes_of(
        &mut self,
        found: FolderRepository,
        real_work_directory: PathBuf,
        cx: &mut Context<Self>,
    ) -> Entity<FolderChanges> {
        self.folder_changes
            .retain(|_, changes| changes.upgrade().is_some());
        let known = self
            .folder_changes
            .get(&found.work_directory)
            .and_then(|changes| changes.upgrade())
            .filter(|changes| changes.read(cx).git_directory() == found.repository.path());
        if let Some(changes) = known {
            return changes;
        }
        let work_directory = found.work_directory.clone();
        let fs = self.app_state.fs.clone();
        let changes = cx.new(|cx| FolderChanges::new(found, real_work_directory, fs, cx));
        self.folder_changes
            .insert(work_directory, changes.downgrade());
        changes
    }

    fn followed_folder(&mut self, id: ThreadId, folder: &Path) -> Option<&mut FollowedFolder> {
        self.session_mut(id)?
            .followed
            .folders
            .iter_mut()
            .find(|followed| followed.folder == folder)
    }

    pub(crate) fn show_folder_changes(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let changes = session.followed.change_set(&session.directory, cx);
        let branch = session.followed.branch_changes(cx);
        let is_read = changes.state == ChangesState::Read;
        let checkout = is_read
            .then(|| session.followed.repository_of(&session.directory))
            .flatten()
            .map(|home| {
                let home = home.read(cx);
                let is_linked_worktree = home.repository().read(cx).is_linked_worktree();
                (home.branch().cloned(), is_linked_worktree)
            });
        let moved_working_folder = session.working.as_ref().and_then(|working| {
            let changes = session.followed.repository_of(&working.folder)?.read(cx);
            let current = WorkingFolder {
                folder: working.folder.clone(),
                branch: changes.branch().cloned(),
                is_linked_worktree: changes.repository().read(cx).is_linked_worktree(),
            };
            (changes.is_read() && *working != current).then_some(current)
        });
        let working_folder = session.thread.read(cx).working_directory().to_path_buf();
        let working = session.followed.commit_state_of(&working_folder, cx);
        let thread = session.thread.clone();
        thread.update(cx, |thread, cx| {
            thread.set_folder_changes(changes, cx);
            thread.set_branch_changes(branch, cx);
            thread.set_working_changes(working, cx);
        });
        if let Some((branch, is_linked_worktree)) = checkout {
            self.set_checkout(id, branch, is_linked_worktree, cx);
        }
        if moved_working_folder.is_some() {
            self.set_working_folder(id, moved_working_folder, cx);
        }
        self.store_changed_lines(id, cx);
        self.sync_changed_session(id, cx);
        if self.active_session == Some(id) {
            cx.notify();
        }
    }
}

pub(super) async fn find_checkout(
    fs: Arc<dyn Fs>,
    folder: &Path,
    git_binary: Option<&Path>,
) -> Result<Option<(FolderRepository, PathBuf)>> {
    if !fs.is_dir(folder).await {
        return Ok(None);
    }
    let Some(found) = worktree::repository_for_folder(fs.as_ref(), folder, git_binary).await?
    else {
        return Ok(None);
    };
    let real_work_directory = fs.canonicalize(&found.work_directory).await?;
    Ok(Some((found, real_work_directory)))
}
