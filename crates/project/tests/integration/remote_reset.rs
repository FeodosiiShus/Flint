#![allow(clippy::disallowed_methods)]

mod loopback;
mod tracked_commit;

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::Result;
use fs::RealFs;
use git::repository::ResetMode;
use gpui::{AppContext as _, Entity, TestAppContext};
use project::{
    Project,
    buffer_store::BufferStore,
    git_store::{GitStore, Repository},
    worktree_store::{WorktreeIdCounter, WorktreeStore},
};
use rpc::AnyProtoClient;
use tempfile::TempDir;
use util::paths::PathStyle;
use worktree::{Worktree, WorktreeModelHandle as _};

use self::loopback::{Server, connect};

const PROJECT_ID: u64 = 1;

pub(crate) async fn open_real_git_project(
    dir: &Path,
    cx: &mut TestAppContext,
) -> (Entity<Project>, Entity<Worktree>, Entity<Repository>) {
    let project = Project::test(RealFs::new(None, cx.executor()), [dir], cx).await;
    let tree = project.read_with(cx, |project, cx| {
        project
            .worktrees(cx)
            .next()
            .expect("project should have a worktree")
    });
    tree.flush_fs_events(cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.executor().run_until_parked();
    let repository = project.read_with(cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("project should have a repository")
    });
    (project, tree, repository)
}

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@zed.dev")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@zed.dev")
        .args(arguments)
        .output()
        .expect("git should run");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string()
}

fn commit(directory: &Path, contents: &str) -> String {
    std::fs::write(directory.join("a.txt"), contents).expect("file should be written");
    git(directory, &["add", "a.txt"]);
    git(directory, &["commit", "-q", "-m", contents]);
    git(directory, &["rev-parse", "HEAD"])
}

struct RemoteProject {
    _directory: TempDir,
    work_directory: PathBuf,
    first: String,
    main_tip: String,
    feature_tip: String,
    repository: Entity<Repository>,
    _client_store: Entity<GitStore>,
    _server_project: Entity<Project>,
}

/// A client that shows `main`, connected to a server with the branches `main` and `feature`.
async fn remote_project(server_version: Server, cx: &mut TestAppContext) -> RemoteProject {
    crate::init_test(cx);
    cx.executor().allow_parking();

    let directory = tempfile::tempdir().expect("temporary directory should be created");
    let work_directory = directory
        .path()
        .canonicalize()
        .expect("temporary directory should resolve");
    git(&work_directory, &["init", "-q", "-b", "main"]);
    git(&work_directory, &["config", "commit.gpgsign", "false"]);
    let first = commit(&work_directory, "first");
    git(&work_directory, &["switch", "-q", "-c", "feature"]);
    let feature_tip = commit(&work_directory, "feature");
    git(&work_directory, &["switch", "-q", "main"]);
    let main_tip = commit(&work_directory, "main");

    let (server_project, _, _) = open_real_git_project(&work_directory, cx).await;
    let (client, server) = connect(server_version, cx);

    let client_store = cx.update(|cx| {
        let client: AnyProtoClient = client;
        let worktree_store = cx.new(|_| {
            WorktreeStore::remote(
                false,
                client.clone(),
                PROJECT_ID,
                PathStyle::local(),
                WorktreeIdCounter::default(),
            )
        });
        let buffer_store = cx
            .new(|cx| BufferStore::remote(worktree_store.clone(), client.clone(), PROJECT_ID, cx));
        let git_store = cx.new(|cx| {
            GitStore::remote(
                &worktree_store,
                buffer_store,
                client.clone(),
                PROJECT_ID,
                cx,
            )
        });
        GitStore::init(&client);
        client.subscribe_to_entity(PROJECT_ID, &git_store);
        git_store
    });

    let server_store = server_project.read_with(cx, |project, _| project.git_store().clone());
    GitStore::init(&server);
    server.subscribe_to_entity(PROJECT_ID, &server_store);
    server_store.update(cx, |store, cx| store.shared(PROJECT_ID, server, cx));
    cx.executor().run_until_parked();

    let repository = client_store.read_with(cx, |store, cx| {
        store
            .active_repository()
            .filter(|repository| repository.read(cx).branch.is_some())
            .expect("client should see the repository and its branch")
    });

    RemoteProject {
        _directory: directory,
        work_directory,
        first,
        main_tip,
        feature_tip,
        repository,
        _client_store: client_store,
        _server_project: server_project,
    }
}

async fn reset_main(
    remote: &RemoteProject,
    mode: ResetMode,
    cx: &mut TestAppContext,
) -> Result<()> {
    let target = remote.first.clone();
    remote
        .repository
        .update(cx, |repository, cx| {
            repository.reset_confirmed_head(target, mode, Some("main".into()), cx)
        })
        .await
        .expect("reset job should finish")
}

async fn assert_reset_of_a_switched_branch_is_refused(mode: ResetMode, cx: &mut TestAppContext) {
    let remote = remote_project(Server::Current, cx).await;
    let directory = &remote.work_directory;
    git(directory, &["switch", "-q", "feature"]);
    std::fs::write(directory.join("a.txt"), "uncommitted").expect("file should be written");

    let result = reset_main(&remote, mode, cx).await;

    assert_eq!(
        git(directory, &["rev-parse", "feature"]),
        remote.feature_tip
    );
    assert_eq!(git(directory, &["rev-parse", "main"]), remote.main_tip);
    assert_eq!(
        std::fs::read_to_string(directory.join("a.txt")).expect("file should be read"),
        "uncommitted"
    );
    let error = result.expect_err("the reset should be refused");
    assert_eq!(
        format!("{error:#}"),
        "Nothing was reset: HEAD moved from main to feature after you confirmed the reset."
    );
}

#[gpui::test]
async fn mixed_reset_leaves_a_branch_the_server_switched_to(cx: &mut TestAppContext) {
    assert_reset_of_a_switched_branch_is_refused(ResetMode::Mixed, cx).await;
}

#[gpui::test]
async fn hard_reset_leaves_a_branch_the_server_switched_to(cx: &mut TestAppContext) {
    assert_reset_of_a_switched_branch_is_refused(ResetMode::Hard, cx).await;
}

#[gpui::test]
async fn hard_reset_moves_the_confirmed_branch(cx: &mut TestAppContext) {
    let remote = remote_project(Server::Current, cx).await;

    reset_main(&remote, ResetMode::Hard, cx)
        .await
        .expect("reset should succeed");

    let directory = &remote.work_directory;
    assert_eq!(git(directory, &["rev-parse", "main"]), remote.first);
    assert_eq!(
        git(directory, &["rev-parse", "feature"]),
        remote.feature_tip
    );
}

#[gpui::test]
async fn a_server_without_the_confirmation_resets_nothing(cx: &mut TestAppContext) {
    let remote = remote_project(Server::WithoutConfirmedReset, cx).await;

    let error = reset_main(&remote, ResetMode::Hard, cx)
        .await
        .expect_err("the reset should be refused");

    assert_eq!(
        format!("{error:#}"),
        "Nothing was reset: the server is too old to check which branch you confirmed. \
         Update the server and try again."
    );
    let directory = &remote.work_directory;
    assert_eq!(git(directory, &["rev-parse", "main"]), remote.main_tip);
}

/// `Repository::reset` sends what an older client sends for every reset.
#[gpui::test]
async fn an_older_client_can_only_reset_softly(cx: &mut TestAppContext) {
    let remote = remote_project(Server::Current, cx).await;
    let directory = &remote.work_directory;

    for mode in [ResetMode::Mixed, ResetMode::Hard, ResetMode::Keep] {
        let error = reset_unconfirmed(&remote, mode, cx)
            .await
            .expect_err("the reset should be refused");
        assert_eq!(
            format!("{error:#}"),
            "Nothing was reset: your app did not say which branch you confirmed. \
             Update it and try again."
        );
        assert_eq!(git(directory, &["rev-parse", "main"]), remote.main_tip);
    }

    reset_unconfirmed(&remote, ResetMode::Soft, cx)
        .await
        .expect("a soft reset should still work");
    assert_eq!(git(directory, &["rev-parse", "main"]), remote.first);
}

async fn reset_unconfirmed(
    remote: &RemoteProject,
    mode: ResetMode,
    cx: &mut TestAppContext,
) -> Result<()> {
    let target = remote.first.clone();
    remote
        .repository
        .update(cx, |repository, cx| repository.reset(target, mode, cx))
        .await
        .expect("reset job should finish")
}
