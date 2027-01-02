use std::{path::Path, sync::Arc};

use async_lock::Semaphore;
use fs::Fs;
use futures::{
    FutureExt as _,
    channel::{mpsc, oneshot},
    future::Shared,
};
use git::{
    DOT_GIT,
    repository::{GitRepository, RepoPath},
};
use git_console::GitConsoleSink;
use gpui::{Context, SharedString, Task, WeakEntity};
use util::{paths::PathStyle, rel_path::RelPath};

use super::{
    CommitDataHandlerState, GitStore, LocalRepositoryState, MAX_CONCURRENT_OBJECT_READS,
    Repository, RepositoryId, RepositorySnapshot, RepositoryState, UnshallowState, job_debug_queue,
};
use crate::ProjectEnvironment;

const FOLDER_REPOSITORY_ID: RepositoryId = RepositoryId(0);

type SharedLocalState = Shared<Task<Result<LocalRepositoryState, String>>>;

pub(super) struct RepositoryLocation {
    pub(super) work_directory_abs_path: Arc<Path>,
    pub(super) repository_dir_abs_path: Arc<Path>,
    pub(super) common_dir_abs_path: Arc<Path>,
    pub(super) dot_git_abs_path: Arc<Path>,
}

impl Repository {
    pub fn default_branch_for_remote(
        &mut self,
        remote: String,
    ) -> oneshot::Receiver<anyhow::Result<Option<SharedString>>> {
        self.send_job("default_branch", None, move |state, _| async move {
            match state {
                RepositoryState::Local(LocalRepositoryState { backend, .. }) => {
                    backend.default_branch_for_remote(&remote).await
                }
                RepositoryState::Remote(_) => Ok(None),
            }
        })
    }

    pub fn for_folder(
        backend: Arc<dyn GitRepository>,
        work_directory_abs_path: Arc<Path>,
        fs: Arc<dyn Fs>,
        cx: &mut Context<Self>,
    ) -> Self {
        let location = RepositoryLocation {
            repository_dir_abs_path: backend.path().into(),
            common_dir_abs_path: backend.main_repository_path().into(),
            dot_git_abs_path: work_directory_abs_path.join(DOT_GIT).into(),
            work_directory_abs_path,
        };
        let mut repository = Self::without_worker(
            FOLDER_REPOSITORY_ID,
            location,
            None,
            WeakEntity::new_invalid(),
            Arc::new(Semaphore::new(MAX_CONCURRENT_OBJECT_READS)),
            cx,
        );
        let state = LocalRepositoryState {
            fs,
            backend,
            environment: Arc::default(),
        };
        repository.start_local_worker(Task::ready(Ok(state)).shared(), cx);
        repository
    }

    pub fn refresh_everything(&mut self, cx: &mut Context<Self>) {
        self.schedule_scan(None, cx);
    }

    pub fn refresh_files(&mut self, cx: &mut Context<Self>) {
        self.paths_changed(vec![RepoPath::from_rel_path(RelPath::empty())], None, cx);
    }

    pub(super) fn respawn_local_worker(
        &mut self,
        project_environment: WeakEntity<ProjectEnvironment>,
        fs: Arc<dyn Fs>,
        is_trusted: bool,
        cx: &mut Context<Self>,
    ) {
        let work_directory_abs_path = self.snapshot.work_directory_abs_path.clone();
        let dot_git_abs_path = self.snapshot.dot_git_abs_path.clone();
        let console = self.console.clone();

        let state = cx
            .spawn(async move |_, cx| {
                LocalRepositoryState::new(
                    work_directory_abs_path,
                    dot_git_abs_path,
                    project_environment,
                    fs,
                    is_trusted,
                    console,
                    cx,
                )
                .await
                .map_err(|err| err.to_string())
            })
            .shared();
        self.start_local_worker(state, cx);
    }

    fn start_local_worker(&mut self, state: SharedLocalState, cx: &mut Context<Self>) {
        self.job_sender.close_channel();
        self._worker_task = Task::ready(());
        self.active_jobs.clear();
        self.job_debug_queue
            .mark_unfinished_complete(job_debug_queue::CompletedJobStatus::Skipped);
        cx.notify();

        let (job_sender, worker_task) = Repository::spawn_local_git_worker(state.clone(), cx);
        self.job_sender = job_sender;
        self._worker_task = worker_task;
        self.repository_state = cx
            .spawn(async move |_, _| {
                let state = state.await?;
                Ok(RepositoryState::Local(state))
            })
            .shared();
    }

    pub(super) fn local(
        id: RepositoryId,
        location: RepositoryLocation,
        project_environment: WeakEntity<ProjectEnvironment>,
        fs: Arc<dyn Fs>,
        is_trusted: bool,
        console: GitConsoleSink,
        git_store: WeakEntity<GitStore>,
        object_read_limiter: Arc<Semaphore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut repository = Self::without_worker(
            id,
            location,
            Some(console),
            git_store,
            object_read_limiter,
            cx,
        );
        repository.respawn_local_worker(project_environment, fs, is_trusted, cx);
        repository
    }

    fn without_worker(
        id: RepositoryId,
        location: RepositoryLocation,
        console: Option<GitConsoleSink>,
        git_store: WeakEntity<GitStore>,
        object_read_limiter: Arc<Semaphore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let snapshot = RepositorySnapshot::empty(
            id,
            location.work_directory_abs_path,
            Some(location.repository_dir_abs_path),
            Some(location.dot_git_abs_path),
            Some(location.common_dir_abs_path),
            PathStyle::local(),
        );
        cx.subscribe_self(Self::handle_subscribe_self).detach();
        Repository {
            this: cx.weak_entity(),
            git_store,
            object_read_limiter,
            console,
            snapshot,
            unshallow_state: UnshallowState::default(),
            pending_ops: Default::default(),
            last_pending_op_ids: Default::default(),
            repository_state: Task::ready(Err("not yet initialized".into())).shared(),
            _worker_task: Task::ready(()),
            commit_message_buffer: None,
            askpass_delegates: Default::default(),
            paths_needing_status_update: Default::default(),
            latest_askpass_id: 0,
            job_sender: mpsc::unbounded().0,
            job_id: 0,
            active_jobs: Default::default(),
            job_debug_queue: job_debug_queue::GitJobDebugQueue::new(),
            initial_graph_data: Default::default(),
            scanned_tags: Vec::new(),
            reported_scan_error: None,
            commit_data: Default::default(),
            commit_data_handler: CommitDataHandlerState::Closed,
        }
    }
}
