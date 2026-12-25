#![allow(clippy::disallowed_methods)]

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::{Command, Output},
    rc::Rc,
    time::Duration,
};

use anyhow::Result;
use askpass::AskPassDelegate;
use buffer_diff::{BufferDiff, BufferDiffSnapshot};
use file_content::decode_text;
use fs::RealFs;
use git::{
    Oid,
    repository::{
        CommitOptions, CreateWorktreeTarget, FetchOptions, MergeOutcome, PushOptions, RebaseAction,
        RebaseOutcome, Remote, RemoteCommandOutput, ResetMode, repo_path,
    },
    status::{DiffStat, FileStatus, StatusCode, TrackedStatus},
};
use gpui::{Entity, Subscription, Task, TestAppContext, UpdateGlobal as _};
use language::{Buffer, OffsetRangeExt as _, Point};
use pretty_assertions::assert_eq;
use project::{
    Project,
    git_store::{GitStoreEvent, MissingStash, Repository, RepositoryEvent},
};
use settings::SettingsStore;
use tempfile::TempDir;
use worktree::{Worktree, WorktreeModelHandle as _};

const UNTOUCHED: &str = "one\ntwo\nthree\nfour\nfive\n";
const FIRST_CHANGED: &str = "ONE\ntwo\nthree\nfour\nfive\n";
const SECOND_CHANGED: &str = "one\ntwo\nthree\nfour\nFIVE\n";
const BOTH_CHANGED: &str = "ONE\ntwo\nthree\nfour\nFIVE\n";

fn git_output(directory: &Path, arguments: &[&str]) -> Output {
    Command::new("git")
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@zed.dev")
        .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00Z")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@zed.dev")
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
        .args(arguments)
        .output()
        .expect("git should run")
}

#[track_caller]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = git_output(directory, arguments);
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string()
}

fn configure(directory: &Path) {
    for (key, value) in [
        ("user.name", "test"),
        ("user.email", "test@zed.dev"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", ".git/hooks"),
        ("merge.conflictstyle", "merge"),
        ("merge.ff", "true"),
        ("pull.rebase", "false"),
        ("push.default", "simple"),
        ("rebase.autoStash", "false"),
    ] {
        git(directory, &["config", key, value]);
    }
}

fn write(directory: &Path, file: &str, contents: &str) {
    std::fs::write(directory.join(file), contents).expect("file should be written");
}

fn read(directory: &Path, file: &str) -> Option<String> {
    std::fs::read_to_string(directory.join(file)).ok()
}

fn commit_file(directory: &Path, file: &str, contents: &str, message: &str) -> String {
    write(directory, file, contents);
    git(directory, &["add", "--", file]);
    git(directory, &["commit", "-q", "-m", message]);
    git(directory, &["rev-parse", "HEAD"])
}

fn init_repository(directory: &Path) {
    std::fs::create_dir_all(directory).expect("repository directory should be created");
    git(directory, &["init", "-q", "-b", "main"]);
    configure(directory);
}

fn temporary_root() -> (TempDir, PathBuf) {
    let directory = tempfile::tempdir().expect("temporary directory should be created");
    let path = directory
        .path()
        .canonicalize()
        .expect("temporary directory should resolve");
    (directory, path)
}

fn local_repository() -> (TempDir, PathBuf, PathBuf) {
    let (directory, root) = temporary_root();
    let main = root.join("main");
    init_repository(&main);
    commit_file(&main, "a.txt", UNTOUCHED, "Initial commit");
    (directory, root, main)
}

struct RemoteSetup {
    _directory: TempDir,
    root: PathBuf,
    remote: PathBuf,
    local: PathBuf,
    other: PathBuf,
}

fn repository_with_remote() -> RemoteSetup {
    let (directory, root) = temporary_root();
    let remote = root.join("remote.git");
    std::fs::create_dir_all(&remote).expect("remote directory should be created");
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let local = root.join("local");
    init_repository(&local);
    commit_file(&local, "a.txt", UNTOUCHED, "Initial commit");
    git(&local, &["remote", "add", "origin", "../remote.git"]);
    git(&local, &["push", "-q", "-u", "origin", "main"]);
    let other = root.join("other");
    git(&root, &["clone", "-q", "remote.git", "other"]);
    configure(&other);
    RemoteSetup {
        _directory: directory,
        root,
        remote,
        local,
        other,
    }
}

fn publish_from_other(setup: &RemoteSetup, file: &str, contents: &str) -> String {
    let commit = commit_file(&setup.other, file, contents, "Remote change");
    git(&setup.other, &["push", "-q", "origin", "HEAD:main"]);
    commit
}

struct Checkout {
    project: Entity<Project>,
    repository: Entity<Repository>,
}

async fn open(directory: &Path, cx: &mut TestAppContext) -> Checkout {
    crate::init_test(cx);
    cx.executor().allow_parking();
    let (project, _tree, repository) = crate::open_real_git_project(directory, cx).await;
    Checkout {
        project,
        repository,
    }
}

async fn open_roots(roots: &[&Path], cx: &mut TestAppContext) -> Entity<Project> {
    crate::init_test(cx);
    cx.executor().allow_parking();
    let project = Project::test(RealFs::new(None, cx.executor()), roots.iter().copied(), cx).await;
    refresh_project(&project, cx).await;
    project
}

async fn refresh_project(project: &Entity<Project>, cx: &mut TestAppContext) {
    let trees = project.read_with(cx, |project, cx| project.worktrees(cx).collect::<Vec<_>>());
    for tree in trees {
        tree.flush_fs_events(cx).await;
    }
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.executor().run_until_parked();
}

fn repository_at(
    project: &Entity<Project>,
    work_directory: &Path,
    cx: &mut TestAppContext,
) -> Entity<Repository> {
    project.read_with(cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .find(|repository| {
                repository.read(cx).work_directory_abs_path.as_ref() == work_directory
            })
            .cloned()
            .unwrap_or_else(|| panic!("no repository at {work_directory:?}"))
    })
}

async fn drain(repository: &Entity<Repository>, cx: &mut TestAppContext) {
    cx.executor().run_until_parked();
    repository
        .update(cx, |repository, _| repository.barrier())
        .await
        .expect("git job queue should stay alive");
    cx.executor().run_until_parked();
}

async fn wait_until(
    checkout: &Checkout,
    cx: &mut TestAppContext,
    expectation: &str,
    condition: impl Fn(&Repository) -> bool,
) {
    for _ in 0..200 {
        refresh_project(&checkout.project, cx).await;
        drain(&checkout.repository, cx).await;
        if checkout
            .repository
            .read_with(cx, |repository, _| condition(repository))
        {
            return;
        }
        cx.executor().timer(Duration::from_millis(50)).await;
    }
    let snapshot = checkout
        .repository
        .read_with(cx, |repository, _| repository.snapshot());
    panic!("never observed: {expectation}: {snapshot:#?}");
}

fn head(repository: &Repository) -> Option<String> {
    repository
        .head_commit
        .as_ref()
        .map(|commit| commit.sha.to_string())
}

fn current_branch(repository: &Repository) -> Option<String> {
    repository
        .branch
        .as_ref()
        .map(|branch| branch.ref_name.to_string())
}

fn ahead_behind(repository: &Repository) -> Option<(u32, u32)> {
    let status = repository
        .branch
        .as_ref()?
        .upstream
        .as_ref()?
        .tracking
        .status()?;
    Some((status.ahead, status.behind))
}

fn upstream(repository: &Repository) -> Option<String> {
    Some(
        repository
            .branch
            .as_ref()?
            .upstream
            .as_ref()?
            .ref_name
            .to_string(),
    )
}

fn lists_ref(repository: &Repository, ref_name: &str) -> bool {
    repository
        .branch_list
        .iter()
        .any(|branch| branch.ref_name.as_ref() == ref_name)
}

fn changed_paths(repository: &Repository) -> Vec<String> {
    repository
        .cached_status()
        .map(|entry| entry.repo_path.as_unix_str().to_string())
        .collect()
}

fn status(repository: &Repository, path: &str) -> Option<FileStatus> {
    repository
        .status_for_path(&repo_path(path))
        .map(|entry| entry.status)
}

fn is_staged(repository: &Repository, path: &str) -> bool {
    status(repository, path).is_some_and(|status| status.staging().is_fully_staged())
}

fn stash_messages(repository: &Repository) -> Vec<String> {
    repository
        .cached_stash()
        .entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect()
}

fn linked_paths(repository: &Repository) -> Vec<PathBuf> {
    repository
        .linked_worktrees()
        .iter()
        .map(|worktree| worktree.path.clone())
        .collect()
}

fn index_contents(directory: &Path, file: &str) -> Option<String> {
    let output = git_output(directory, &["cat-file", "blob", &format!(":{file}")]);
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn askpass(cx: &mut gpui::Context<Repository>) -> AskPassDelegate {
    AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {})
}

async fn fetch(checkout: &Checkout, cx: &mut TestAppContext) -> Result<RemoteCommandOutput> {
    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.fetch(FetchOptions::All, delegate, cx)
        })
        .await
        .expect("fetch job should finish")
}

async fn pull(
    checkout: &Checkout,
    rebase: bool,
    cx: &mut TestAppContext,
) -> Result<RemoteCommandOutput> {
    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.pull(Some("main".into()), "origin".into(), rebase, delegate, cx)
        })
        .await
        .expect("pull job should finish")
}

async fn push(
    checkout: &Checkout,
    branch: &str,
    remote_branch: &str,
    options: Option<PushOptions>,
    cx: &mut TestAppContext,
) -> Result<RemoteCommandOutput> {
    let branch = branch.to_string();
    let remote_branch = remote_branch.to_string();
    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.push(
                branch.into(),
                remote_branch.into(),
                "origin".into(),
                options,
                delegate,
                None,
                cx,
            )
        })
        .await
        .expect("push job should finish")
}

async fn commit(
    repository: &Entity<Repository>,
    message: &'static str,
    options: CommitOptions,
    author: Option<(&'static str, &'static str)>,
    cx: &mut TestAppContext,
) -> Result<()> {
    repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.commit(
                message.into(),
                author.map(|(name, email)| (name.into(), email.into())),
                options,
                delegate,
                cx,
            )
        })
        .await
        .expect("commit job should finish")
}

async fn create_worktree(
    checkout: &Checkout,
    target: CreateWorktreeTarget,
    path: &Path,
    cx: &mut TestAppContext,
) -> Result<()> {
    checkout
        .repository
        .update(cx, |repository, _| {
            repository.create_worktree(target, path.to_path_buf())
        })
        .await
        .expect("worktree job should finish")
}

async fn remove_worktree(
    checkout: &Checkout,
    path: &Path,
    force: bool,
    cx: &mut TestAppContext,
) -> Result<()> {
    checkout
        .repository
        .update(cx, |repository, _| {
            repository.remove_worktree(path.to_path_buf(), force)
        })
        .await
        .expect("worktree job should finish")
}

async fn change_branch(checkout: &Checkout, name: &str, cx: &mut TestAppContext) -> Result<()> {
    checkout
        .repository
        .update(cx, |repository, _| {
            repository.change_branch(name.to_string())
        })
        .await
        .expect("checkout job should finish")
}

async fn reset(checkout: &Checkout, commit: &str, mode: ResetMode, cx: &mut TestAppContext) {
    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.reset(commit.to_string(), mode, cx)
        })
        .await
        .expect("reset job should finish")
        .expect("reset should succeed");
}

#[gpui::test]
async fn a_new_worktree_branch_from_a_remote_ref_starts_there_without_tracking(
    cx: &mut TestAppContext,
) {
    let setup = repository_with_remote();
    let remote_tip = publish_from_other(&setup, "remote.txt", "remote\n");
    git(&setup.local, &["fetch", "-q", "origin"]);
    let checkout = open(&setup.local, cx).await;
    let path = setup.root.join("feature");

    create_worktree(
        &checkout,
        CreateWorktreeTarget::NewBranch {
            branch_name: "feature".into(),
            base_sha: Some("refs/remotes/origin/main".into()),
        },
        &path,
        cx,
    )
    .await
    .unwrap();

    assert_eq!(git(&path, &["rev-parse", "HEAD"]), remote_tip);
    assert_eq!(git(&path, &["symbolic-ref", "HEAD"]), "refs/heads/feature");
    assert!(
        !git_output(&path, &["rev-parse", "--abbrev-ref", "feature@{upstream}"])
            .status
            .success()
    );
    wait_until(&checkout, cx, "the new worktree and branch", |repository| {
        linked_paths(repository) == vec![path.clone()]
            && lists_ref(repository, "refs/heads/feature")
    })
    .await;
}

#[gpui::test]
async fn a_worktree_for_an_existing_branch_checks_out_that_branch_tip(cx: &mut TestAppContext) {
    let (_directory, root, main) = local_repository();
    git(&main, &["switch", "-q", "-c", "topic"]);
    let topic = commit_file(&main, "topic.txt", "topic\n", "Topic");
    git(&main, &["switch", "-q", "main"]);
    let checkout = open(&main, cx).await;
    let path = root.join("topic-worktree");

    create_worktree(
        &checkout,
        CreateWorktreeTarget::ExistingBranch {
            branch_name: "topic".into(),
        },
        &path,
        cx,
    )
    .await
    .unwrap();

    assert_eq!(git(&path, &["rev-parse", "HEAD"]), topic);
    assert_eq!(git(&path, &["symbolic-ref", "HEAD"]), "refs/heads/topic");
    assert_eq!(git(&main, &["symbolic-ref", "HEAD"]), "refs/heads/main");
}

#[gpui::test]
async fn a_detached_worktree_stays_at_the_requested_commit(cx: &mut TestAppContext) {
    let (_directory, root, main) = local_repository();
    let first = git(&main, &["rev-parse", "HEAD"]);
    commit_file(&main, "b.txt", "b\n", "Second");
    let checkout = open(&main, cx).await;
    let path = root.join("detached");

    create_worktree(
        &checkout,
        CreateWorktreeTarget::Detached {
            base_sha: Some(first.clone()),
        },
        &path,
        cx,
    )
    .await
    .unwrap();

    assert_eq!(git(&path, &["rev-parse", "HEAD"]), first);
    assert!(
        !git_output(&path, &["symbolic-ref", "-q", "HEAD"])
            .status
            .success()
    );
    let worktrees = checkout
        .repository
        .update(cx, |repository, _| repository.worktrees())
        .await
        .unwrap()
        .unwrap();
    let detached = worktrees
        .iter()
        .find(|worktree| worktree.path == path)
        .unwrap();
    assert_eq!((detached.ref_name.clone(), detached.is_main), (None, false));
}

#[gpui::test]
async fn creating_a_worktree_for_the_checked_out_branch_changes_nothing(cx: &mut TestAppContext) {
    let (_directory, root, main) = local_repository();
    let checkout = open(&main, cx).await;
    let path = root.join("second-main");

    let result = create_worktree(
        &checkout,
        CreateWorktreeTarget::ExistingBranch {
            branch_name: "main".into(),
        },
        &path,
        cx,
    )
    .await;

    assert!(result.is_err());
    assert!(!path.join("a.txt").exists());
    assert_eq!(
        git(&main, &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
}

#[gpui::test]
async fn removing_a_clean_worktree_keeps_its_branch(cx: &mut TestAppContext) {
    let (_directory, root, main) = local_repository();
    let path = root.join("feature");
    git(
        &main,
        &["worktree", "add", "-q", "-b", "feature", "../feature"],
    );
    let checkout = open(&main, cx).await;
    wait_until(&checkout, cx, "the existing worktree", |repository| {
        linked_paths(repository) == vec![path.clone()]
    })
    .await;

    remove_worktree(&checkout, &path, false, cx).await.unwrap();

    assert!(!path.exists());
    git(&main, &["rev-parse", "--verify", "refs/heads/feature"]);
    wait_until(&checkout, cx, "no linked worktree", |repository| {
        linked_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn removing_a_dirty_worktree_needs_force(cx: &mut TestAppContext) {
    let (_directory, root, main) = local_repository();
    let path = root.join("feature");
    git(
        &main,
        &["worktree", "add", "-q", "-b", "feature", "../feature"],
    );
    write(&path, "a.txt", "unsaved work\n");
    let checkout = open(&main, cx).await;

    let refused = remove_worktree(&checkout, &path, false, cx).await;

    assert!(refused.is_err());
    assert_eq!(read(&path, "a.txt").as_deref(), Some("unsaved work\n"));

    remove_worktree(&checkout, &path, true, cx).await.unwrap();

    assert!(!path.exists());
    assert_eq!(
        git(&main, &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
}

#[gpui::test]
async fn a_renamed_worktree_keeps_its_files_and_is_listed_at_the_new_path(cx: &mut TestAppContext) {
    let (_directory, root, main) = local_repository();
    let old_path = root.join("old");
    let new_path = root.join("new");
    git(&main, &["worktree", "add", "-q", "-b", "feature", "../old"]);
    write(&old_path, "draft.txt", "draft\n");
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.rename_worktree(old_path.clone(), new_path.clone())
        })
        .await
        .unwrap()
        .unwrap();

    assert!(!old_path.exists());
    assert_eq!(read(&new_path, "draft.txt").as_deref(), Some("draft\n"));
    wait_until(&checkout, cx, "the moved worktree", |repository| {
        linked_paths(repository) == vec![new_path.clone()]
    })
    .await;
}

#[gpui::test]
async fn worktrees_added_and_removed_in_a_terminal_appear_in_the_snapshot(cx: &mut TestAppContext) {
    let (_directory, root, main) = local_repository();
    let checkout = open(&main, cx).await;
    let path = root.join("outside");

    git(
        &main,
        &["worktree", "add", "-q", "-b", "outside", "../outside"],
    );
    wait_until(&checkout, cx, "the added worktree", |repository| {
        linked_paths(repository) == vec![path.clone()]
    })
    .await;

    git(&main, &["worktree", "remove", "../outside"]);
    wait_until(&checkout, cx, "the removed worktree", |repository| {
        linked_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn switching_branches_updates_the_snapshot_and_keeps_unrelated_edits(
    cx: &mut TestAppContext,
) {
    let (_directory, _root, main) = local_repository();
    git(&main, &["switch", "-q", "-c", "topic"]);
    let topic = commit_file(&main, "topic.txt", "topic\n", "Topic");
    git(&main, &["switch", "-q", "main"]);
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;

    change_branch(&checkout, "topic", cx).await.unwrap();

    assert_eq!(read(&main, "a.txt").as_deref(), Some(BOTH_CHANGED));
    wait_until(&checkout, cx, "topic as head", |repository| {
        current_branch(repository).as_deref() == Some("refs/heads/topic")
            && head(repository) == Some(topic.clone())
            && changed_paths(repository) == ["a.txt"]
    })
    .await;
}

#[gpui::test]
async fn a_checkout_that_would_overwrite_edits_fails_and_keeps_them(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    git(&main, &["switch", "-q", "-c", "topic"]);
    commit_file(&main, "a.txt", "topic version\n", "Topic");
    git(&main, &["switch", "-q", "main"]);
    write(&main, "a.txt", "precious edit\n");
    let checkout = open(&main, cx).await;

    let result = change_branch(&checkout, "topic", cx).await;

    assert!(result.is_err());
    assert_eq!(read(&main, "a.txt").as_deref(), Some("precious edit\n"));
    assert_eq!(git(&main, &["symbolic-ref", "HEAD"]), "refs/heads/main");
}

#[gpui::test]
async fn switching_to_a_remote_branch_creates_a_tracking_local_branch(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    git(&setup.other, &["switch", "-q", "-c", "shared"]);
    let shared = commit_file(&setup.other, "shared.txt", "shared\n", "Shared");
    git(&setup.other, &["push", "-q", "origin", "shared"]);
    git(&setup.local, &["fetch", "-q", "origin"]);
    let checkout = open(&setup.local, cx).await;

    change_branch(&checkout, "origin/shared", cx).await.unwrap();

    assert_eq!(
        git(&setup.local, &["symbolic-ref", "HEAD"]),
        "refs/heads/shared"
    );
    wait_until(&checkout, cx, "a tracking branch", |repository| {
        head(repository) == Some(shared.clone())
            && upstream(repository).as_deref() == Some("refs/remotes/origin/shared")
            && ahead_behind(repository) == Some((0, 0))
    })
    .await;
}

#[gpui::test]
async fn a_branch_switch_and_commit_in_a_terminal_update_the_snapshot(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let checkout = open(&main, cx).await;

    git(&main, &["switch", "-q", "-c", "terminal"]);
    let commit = commit_file(&main, "terminal.txt", "terminal\n", "Terminal");

    wait_until(&checkout, cx, "the terminal commit", |repository| {
        current_branch(repository).as_deref() == Some("refs/heads/terminal")
            && head(repository) == Some(commit.clone())
            && lists_ref(repository, "refs/heads/terminal")
            && changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn a_branch_created_from_a_base_is_checked_out_at_that_base(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let first = git(&main, &["rev-parse", "HEAD"]);
    commit_file(&main, "b.txt", "b\n", "Second");
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.create_branch("from-first".into(), Some(first.clone()))
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&main, &["rev-parse", "HEAD"]), first);
    wait_until(&checkout, cx, "the new branch as head", |repository| {
        current_branch(repository).as_deref() == Some("refs/heads/from-first")
            && head(repository) == Some(first.clone())
    })
    .await;
}

#[gpui::test]
async fn renaming_the_current_branch_keeps_it_current(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.rename_branch("main".into(), "trunk".into())
        })
        .await
        .unwrap()
        .unwrap();

    wait_until(&checkout, cx, "trunk as head", |repository| {
        current_branch(repository).as_deref() == Some("refs/heads/trunk")
            && !lists_ref(repository, "refs/heads/main")
    })
    .await;
}

#[gpui::test]
async fn deleting_an_unmerged_branch_needs_force(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    git(&main, &["switch", "-q", "-c", "unmerged"]);
    commit_file(&main, "u.txt", "u\n", "Unmerged");
    git(&main, &["switch", "-q", "main"]);
    let checkout = open(&main, cx).await;

    let refused = checkout
        .repository
        .update(cx, |repository, _| {
            repository.delete_branch(false, "unmerged".into(), false)
        })
        .await
        .unwrap();

    assert!(refused.is_err());
    git(&main, &["rev-parse", "--verify", "refs/heads/unmerged"]);

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.delete_branch(false, "unmerged".into(), true)
        })
        .await
        .unwrap()
        .unwrap();

    wait_until(&checkout, cx, "the branch gone", |repository| {
        !lists_ref(repository, "refs/heads/unmerged")
    })
    .await;
}

#[gpui::test]
async fn checking_out_a_commit_detaches_head(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let first = git(&main, &["rev-parse", "HEAD"]);
    commit_file(&main, "b.txt", "b\n", "Second");
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.checkout_detached(first.clone())
        })
        .await
        .unwrap()
        .unwrap();

    wait_until(&checkout, cx, "a detached head", |repository| {
        current_branch(repository).is_none() && head(repository) == Some(first.clone())
    })
    .await;
}

#[gpui::test]
async fn creating_a_branch_without_checkout_leaves_head_where_it_is(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let first = git(&main, &["rev-parse", "HEAD"]);
    let second = commit_file(&main, "b.txt", "b\n", "Second");
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.create_branch_at("bookmark".into(), first.clone(), false, false)
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&main, &["rev-parse", "refs/heads/bookmark"]), first);
    wait_until(&checkout, cx, "the listed bookmark", |repository| {
        lists_ref(repository, "refs/heads/bookmark")
            && current_branch(repository).as_deref() == Some("refs/heads/main")
            && head(repository) == Some(second.clone())
    })
    .await;
}

#[gpui::test]
async fn fetching_updates_the_behind_count_without_moving_head(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let local_head = git(&setup.local, &["rev-parse", "HEAD"]);
    publish_from_other(&setup, "remote.txt", "remote\n");
    git(&setup.other, &["switch", "-q", "-c", "published"]);
    git(&setup.other, &["push", "-q", "origin", "published"]);
    let checkout = open(&setup.local, cx).await;

    fetch(&checkout, cx).await.unwrap();

    wait_until(&checkout, cx, "one commit behind", |repository| {
        ahead_behind(repository) == Some((0, 1))
            && head(repository) == Some(local_head.clone())
            && lists_ref(repository, "refs/remotes/origin/published")
    })
    .await;
}

#[gpui::test]
async fn a_fetch_in_a_terminal_updates_the_behind_count(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    publish_from_other(&setup, "remote.txt", "remote\n");
    let checkout = open(&setup.local, cx).await;

    git(&setup.local, &["fetch", "-q", "origin"]);

    wait_until(&checkout, cx, "one commit behind", |repository| {
        ahead_behind(repository) == Some((0, 1))
    })
    .await;
}

#[gpui::test]
async fn pulling_brings_the_branch_to_the_remote_tip(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let remote_tip = publish_from_other(&setup, "remote.txt", "remote\n");
    let checkout = open(&setup.local, cx).await;

    pull(&checkout, false, cx).await.unwrap();

    assert_eq!(git(&setup.local, &["rev-parse", "HEAD"]), remote_tip);
    assert_eq!(
        read(&setup.local, "remote.txt").as_deref(),
        Some("remote\n")
    );
    wait_until(&checkout, cx, "the pulled head", |repository| {
        head(repository) == Some(remote_tip.clone()) && ahead_behind(repository) == Some((0, 0))
    })
    .await;
}

#[gpui::test]
async fn a_rebasing_pull_replays_local_commits_on_the_remote_tip(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let remote_tip = publish_from_other(&setup, "remote.txt", "remote\n");
    commit_file(&setup.local, "local.txt", "local\n", "Local change");
    let checkout = open(&setup.local, cx).await;

    pull(&checkout, true, cx).await.unwrap();

    assert_eq!(git(&setup.local, &["rev-parse", "HEAD^"]), remote_tip);
    assert_eq!(
        git(&setup.local, &["log", "-1", "--format=%s"]),
        "Local change"
    );
    wait_until(&checkout, cx, "one commit ahead", |repository| {
        ahead_behind(repository) == Some((1, 0))
    })
    .await;
}

#[gpui::test]
async fn a_merging_pull_records_both_histories(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let remote_tip = publish_from_other(&setup, "remote.txt", "remote\n");
    let local_tip = commit_file(&setup.local, "local.txt", "local\n", "Local change");
    let checkout = open(&setup.local, cx).await;

    pull(&checkout, false, cx).await.unwrap();

    assert_eq!(
        git(&setup.local, &["rev-parse", "HEAD^1", "HEAD^2"]),
        format!("{local_tip}\n{remote_tip}")
    );
    wait_until(&checkout, cx, "two commits ahead", |repository| {
        ahead_behind(repository) == Some((2, 0))
    })
    .await;
}

#[gpui::test]
async fn a_conflicting_pull_reports_the_conflicted_file(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    publish_from_other(&setup, "a.txt", "theirs\n");
    commit_file(&setup.local, "a.txt", "ours\n", "Local change");
    let checkout = open(&setup.local, cx).await;

    let result = pull(&checkout, false, cx).await;

    assert!(result.is_err());
    wait_until(&checkout, cx, "a conflicted file", |repository| {
        status(repository, "a.txt").is_some_and(FileStatus::is_conflicted)
    })
    .await;
}

#[gpui::test]
async fn pushing_publishes_head_and_clears_the_ahead_count(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let local_tip = commit_file(&setup.local, "local.txt", "local\n", "Local change");
    let checkout = open(&setup.local, cx).await;
    wait_until(&checkout, cx, "one commit ahead", |repository| {
        ahead_behind(repository) == Some((1, 0))
    })
    .await;

    push(&checkout, "main", "main", None, cx).await.unwrap();

    assert_eq!(git(&setup.remote, &["rev-parse", "main"]), local_tip);
    wait_until(&checkout, cx, "nothing ahead", |repository| {
        ahead_behind(repository) == Some((0, 0))
    })
    .await;
}

#[gpui::test]
async fn pushing_a_new_branch_with_set_upstream_tracks_it(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    git(&setup.local, &["switch", "-q", "-c", "feature"]);
    let tip = commit_file(&setup.local, "f.txt", "f\n", "Feature");
    let checkout = open(&setup.local, cx).await;

    push(
        &checkout,
        "feature",
        "feature",
        Some(PushOptions::SetUpstream),
        cx,
    )
    .await
    .unwrap();

    assert_eq!(git(&setup.remote, &["rev-parse", "feature"]), tip);
    wait_until(&checkout, cx, "a tracked upstream", |repository| {
        upstream(repository).as_deref() == Some("refs/remotes/origin/feature")
            && ahead_behind(repository) == Some((0, 0))
    })
    .await;
}

#[gpui::test]
async fn pushing_to_a_differently_named_branch_leaves_main_alone(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let published_main = git(&setup.remote, &["rev-parse", "main"]);
    let tip = commit_file(&setup.local, "local.txt", "local\n", "Local change");
    let checkout = open(&setup.local, cx).await;

    push(&checkout, "main", "review", None, cx).await.unwrap();

    assert_eq!(git(&setup.remote, &["rev-parse", "review"]), tip);
    assert_eq!(git(&setup.remote, &["rev-parse", "main"]), published_main);
}

#[gpui::test]
async fn a_rejected_push_leaves_the_remote_unchanged(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let remote_tip = publish_from_other(&setup, "remote.txt", "remote\n");
    commit_file(&setup.local, "local.txt", "local\n", "Local change");
    let checkout = open(&setup.local, cx).await;

    let result = push(&checkout, "main", "main", None, cx).await;

    assert!(result.is_err());
    assert_eq!(git(&setup.remote, &["rev-parse", "main"]), remote_tip);
}

#[gpui::test]
async fn a_forced_push_replaces_the_remote_branch_after_an_amend(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    git(
        &setup.local,
        &["commit", "-q", "--amend", "-m", "Rewritten"],
    );
    let rewritten = git(&setup.local, &["rev-parse", "HEAD"]);
    let checkout = open(&setup.local, cx).await;

    push(&checkout, "main", "main", Some(PushOptions::Force), cx)
        .await
        .unwrap();

    assert_eq!(git(&setup.remote, &["rev-parse", "main"]), rewritten);
}

#[gpui::test]
async fn a_push_in_a_terminal_clears_the_ahead_count(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    commit_file(&setup.local, "local.txt", "local\n", "Local change");
    let checkout = open(&setup.local, cx).await;
    wait_until(&checkout, cx, "one commit ahead", |repository| {
        ahead_behind(repository) == Some((1, 0))
    })
    .await;

    git(&setup.local, &["push", "-q", "origin", "main"]);

    wait_until(&checkout, cx, "nothing ahead", |repository| {
        ahead_behind(repository) == Some((0, 0))
    })
    .await;
}

#[gpui::test]
async fn adding_and_removing_a_remote_updates_the_snapshot(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.create_remote("origin".into(), "../elsewhere.git".into())
        })
        .await
        .unwrap()
        .unwrap();

    wait_until(&checkout, cx, "the new origin", |repository| {
        repository.remote_origin_url.as_deref() == Some("../elsewhere.git")
    })
    .await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.remove_remote("origin".into())
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&main, &["remote"]), "");
    wait_until(&checkout, cx, "no origin", |repository| {
        repository.remote_origin_url.is_none()
    })
    .await;
}

#[gpui::test]
async fn a_fetch_from_a_single_remote_leaves_the_others_alone(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    git(&setup.local, &["remote", "add", "mirror", "../remote.git"]);
    publish_from_other(&setup, "remote.txt", "remote\n");
    let checkout = open(&setup.local, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.fetch(
                FetchOptions::Remote(Remote {
                    name: "mirror".into(),
                }),
                delegate,
                cx,
            )
        })
        .await
        .unwrap()
        .unwrap();

    git(&setup.local, &["rev-parse", "--verify", "mirror/main"]);
    wait_until(&checkout, cx, "only the mirror fetched", |repository| {
        lists_ref(repository, "refs/remotes/mirror/main")
            && ahead_behind(repository) == Some((0, 0))
    })
    .await;
}

#[gpui::test]
async fn a_commit_contains_only_the_staged_changes(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    write(&main, "staged.txt", "staged\n");
    git(&main, &["add", "staged.txt"]);
    let checkout = open(&main, cx).await;

    commit(
        &checkout.repository,
        "Only staged",
        CommitOptions::default(),
        None,
        cx,
    )
    .await
    .unwrap();

    assert_eq!(
        git(&main, &["show", "--name-only", "--format=%s", "HEAD"]),
        "Only staged\n\nstaged.txt"
    );
    let commit = git(&main, &["rev-parse", "HEAD"]);
    wait_until(
        &checkout,
        cx,
        "the unstaged change remaining",
        |repository| {
            head(repository) == Some(commit.clone()) && changed_paths(repository) == ["a.txt"]
        },
    )
    .await;
}

#[gpui::test]
async fn committing_nothing_fails_without_moving_head(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let before = git(&main, &["rev-parse", "HEAD"]);
    let checkout = open(&main, cx).await;

    let result = commit(
        &checkout.repository,
        "Empty",
        CommitOptions::default(),
        None,
        cx,
    )
    .await;

    assert!(result.is_err());
    assert_eq!(git(&main, &["rev-parse", "HEAD"]), before);
}

#[gpui::test]
async fn amending_replaces_the_last_commit(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let first = git(&main, &["rev-parse", "HEAD"]);
    commit_file(&main, "b.txt", "b\n", "To amend");
    write(&main, "b.txt", "amended\n");
    git(&main, &["add", "b.txt"]);
    let checkout = open(&main, cx).await;

    commit(
        &checkout.repository,
        "Amended",
        CommitOptions {
            amend: true,
            ..CommitOptions::default()
        },
        None,
        cx,
    )
    .await
    .unwrap();

    assert_eq!(git(&main, &["rev-parse", "HEAD^"]), first);
    assert_eq!(git(&main, &["show", "HEAD:b.txt"]), "amended");
    let amended = git(&main, &["rev-parse", "HEAD"]);
    wait_until(&checkout, cx, "the amended head", |repository| {
        head(repository) == Some(amended.clone()) && changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn a_commit_records_the_chosen_author_and_signoff(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    git(&main, &["add", "a.txt"]);
    let checkout = open(&main, cx).await;

    commit(
        &checkout.repository,
        "Signed",
        CommitOptions {
            signoff: true,
            ..CommitOptions::default()
        },
        Some(("Someone Else", "else@zed.dev")),
        cx,
    )
    .await
    .unwrap();

    assert_eq!(
        git(&main, &["log", "-1", "--format=%an <%ae>"]),
        "Someone Else <else@zed.dev>"
    );
    let committer = git(&main, &["log", "-1", "--format=%cn <%ce>"]);
    assert_eq!(
        git(&main, &["log", "-1", "--format=%B"]),
        format!("Signed\n\nSigned-off-by: {committer}")
    );
}

#[gpui::test]
async fn a_commit_issued_right_after_staging_includes_the_file(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;

    let staged = checkout.repository.update(cx, |repository, cx| {
        repository.stage_entries(vec![repo_path("a.txt")], cx)
    });
    let committed = commit(
        &checkout.repository,
        "Quick commit",
        CommitOptions::default(),
        None,
        cx,
    )
    .await;

    staged.await.unwrap();
    committed.unwrap();
    assert_eq!(git(&main, &["show", "HEAD:a.txt"]), BOTH_CHANGED.trim_end());
}

#[gpui::test]
async fn a_commit_issued_while_staging_saves_the_buffer_includes_the_edit(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", FIRST_CHANGED);
    let checkout = open(&main, cx).await;
    let buffer = open_buffer(&checkout, &main.join("a.txt"), cx).await;
    buffer.update(cx, |buffer, cx| buffer.set_text(BOTH_CHANGED, cx));

    let staged = checkout.repository.update(cx, |repository, cx| {
        repository.stage_entries(vec![repo_path("a.txt")], cx)
    });
    let committed = commit(
        &checkout.repository,
        "Quick commit",
        CommitOptions::default(),
        None,
        cx,
    )
    .await;

    staged.await.unwrap();
    committed.unwrap();
    assert_eq!(git(&main, &["show", "HEAD:a.txt"]), BOTH_CHANGED.trim_end());
}

#[gpui::test]
async fn stashing_the_index_right_after_staging_takes_the_staged_file(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;

    let staged = checkout.repository.update(cx, |repository, cx| {
        repository.stage_entries(vec![repo_path("a.txt")], cx)
    });
    let stashed = checkout
        .repository
        .update(cx, |repository, cx| repository.stash_staged(None, cx));

    staged.await.unwrap();
    stashed.await.unwrap();
    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert_eq!(
        git(&main, &["show", "stash@{0}:a.txt"]),
        BOTH_CHANGED.trim_end()
    );
}

#[gpui::test]
async fn branch_operations_issued_back_to_back_run_in_order(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let checkout = open(&main, cx).await;

    let (created, renamed, switched) = checkout.repository.update(cx, |repository, _| {
        (
            repository.create_branch_at("first".into(), "HEAD".into(), false, false),
            repository.rename_branch("first".into(), "second".into()),
            repository.change_branch("second".into()),
        )
    });

    created.await.unwrap().unwrap();
    renamed.await.unwrap().unwrap();
    switched.await.unwrap().unwrap();
    assert_eq!(git(&main, &["symbolic-ref", "HEAD"]), "refs/heads/second");
}

fn diverged_repository(topic_contents: &str, main_contents: &str) -> (TempDir, PathBuf, String) {
    let (directory, _root, main) = local_repository();
    git(&main, &["switch", "-q", "-c", "topic"]);
    let topic = commit_file(&main, "a.txt", topic_contents, "Topic");
    git(&main, &["switch", "-q", "main"]);
    commit_file(&main, "main.txt", main_contents, "Main");
    (directory, main, topic)
}

fn conflicted_repository() -> (TempDir, PathBuf, String) {
    let (directory, _root, main) = local_repository();
    git(&main, &["switch", "-q", "-c", "topic"]);
    let topic = commit_file(&main, "a.txt", "theirs\n", "Topic");
    git(&main, &["switch", "-q", "main"]);
    commit_file(&main, "a.txt", "ours\n", "Main");
    (directory, main, topic)
}

async fn merge(checkout: &Checkout, reference: &str, cx: &mut TestAppContext) -> MergeOutcome {
    checkout
        .repository
        .update(cx, |repository, _| repository.merge(reference.to_string()))
        .await
        .expect("merge job should finish")
        .expect("merge should run")
}

async fn rebase(
    checkout: &Checkout,
    action: RebaseAction,
    cx: &mut TestAppContext,
) -> RebaseOutcome {
    checkout
        .repository
        .update(cx, |repository, _| repository.rebase(action))
        .await
        .expect("rebase job should finish")
        .expect("rebase should run")
}

#[gpui::test]
async fn merging_a_descendant_fast_forwards_the_snapshot(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    git(&main, &["switch", "-q", "-c", "topic"]);
    let topic = commit_file(&main, "topic.txt", "topic\n", "Topic");
    git(&main, &["switch", "-q", "main"]);
    let checkout = open(&main, cx).await;

    merge(&checkout, "topic", cx).await;

    assert_eq!(git(&main, &["rev-parse", "HEAD"]), topic);
    wait_until(&checkout, cx, "the merged head", |repository| {
        head(repository) == Some(topic.clone())
    })
    .await;
}

#[gpui::test]
async fn aborting_a_conflicted_merge_restores_the_branch(cx: &mut TestAppContext) {
    let (_directory, main, _topic) = conflicted_repository();
    let before = git(&main, &["rev-parse", "HEAD"]);
    let checkout = open(&main, cx).await;

    let outcome = merge(&checkout, "topic", cx).await;

    assert!(matches!(outcome, MergeOutcome::Conflicted { .. }));
    wait_until(&checkout, cx, "the conflict", |repository| {
        status(repository, "a.txt").is_some_and(FileStatus::is_conflicted)
    })
    .await;

    checkout
        .repository
        .update(cx, |repository, _| repository.merge_abort())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&main, &["rev-parse", "HEAD"]), before);
    assert_eq!(read(&main, "a.txt").as_deref(), Some("ours\n"));
    wait_until(&checkout, cx, "a clean tree", |repository| {
        changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn committing_a_resolved_merge_records_both_parents(cx: &mut TestAppContext) {
    let (_directory, main, topic) = conflicted_repository();
    let before = git(&main, &["rev-parse", "HEAD"]);
    let checkout = open(&main, cx).await;
    merge(&checkout, "topic", cx).await;
    write(&main, "a.txt", "resolved\n");

    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.mark_conflicts_resolved(vec![repo_path("a.txt")], Vec::new(), cx)
        })
        .await
        .unwrap();
    checkout
        .repository
        .update(cx, |repository, cx| repository.commit_merge(cx))
        .await
        .unwrap();

    assert_eq!(
        git(&main, &["rev-parse", "HEAD^1", "HEAD^2"]),
        format!("{before}\n{topic}")
    );
    assert_eq!(git(&main, &["show", "HEAD:a.txt"]), "resolved");
    let merged = git(&main, &["rev-parse", "HEAD"]);
    wait_until(&checkout, cx, "the merge commit", |repository| {
        head(repository) == Some(merged.clone()) && changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn rebasing_replays_the_branch_on_the_new_base(cx: &mut TestAppContext) {
    let (_directory, main, topic) = diverged_repository("topic\n", "main\n");
    let checkout = open(&main, cx).await;

    let outcome = rebase(
        &checkout,
        RebaseAction::Start {
            upstream: "topic".into(),
            branch: None,
            fork_point: false,
        },
        cx,
    )
    .await;

    assert!(matches!(outcome, RebaseOutcome::Completed { .. }));
    assert_eq!(git(&main, &["rev-parse", "HEAD^"]), topic);
    let rebased = git(&main, &["rev-parse", "HEAD"]);
    wait_until(&checkout, cx, "the rebased head", |repository| {
        head(repository) == Some(rebased.clone())
    })
    .await;
}

#[gpui::test]
async fn aborting_a_conflicted_rebase_restores_head(cx: &mut TestAppContext) {
    let (_directory, main, _topic) = conflicted_repository();
    let before = git(&main, &["rev-parse", "HEAD"]);
    let checkout = open(&main, cx).await;

    let outcome = rebase(
        &checkout,
        RebaseAction::Start {
            upstream: "topic".into(),
            branch: None,
            fork_point: false,
        },
        cx,
    )
    .await;
    assert!(matches!(outcome, RebaseOutcome::Conflicted { .. }));

    rebase(&checkout, RebaseAction::Abort, cx).await;

    assert_eq!(git(&main, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(git(&main, &["rev-parse", "HEAD"]), before);
    wait_until(&checkout, cx, "main again", |repository| {
        current_branch(repository).as_deref() == Some("refs/heads/main")
            && head(repository) == Some(before.clone())
            && changed_paths(repository).is_empty()
    })
    .await;
}

fn repository_with_two_commits() -> (TempDir, PathBuf, String) {
    let (directory, _root, main) = local_repository();
    let first = git(&main, &["rev-parse", "HEAD"]);
    commit_file(&main, "a.txt", BOTH_CHANGED, "Second");
    (directory, main, first)
}

#[gpui::test]
async fn a_soft_reset_keeps_the_undone_changes_staged(cx: &mut TestAppContext) {
    let (_directory, main, first) = repository_with_two_commits();
    let checkout = open(&main, cx).await;

    reset(&checkout, &first, ResetMode::Soft, cx).await;

    assert_eq!(git(&main, &["rev-parse", "HEAD"]), first);
    assert_eq!(
        index_contents(&main, "a.txt").as_deref(),
        Some(BOTH_CHANGED)
    );
    wait_until(&checkout, cx, "a staged change", |repository| {
        head(repository) == Some(first.clone()) && is_staged(repository, "a.txt")
    })
    .await;
}

#[gpui::test]
async fn a_mixed_reset_keeps_the_undone_changes_unstaged(cx: &mut TestAppContext) {
    let (_directory, main, first) = repository_with_two_commits();
    let checkout = open(&main, cx).await;

    reset(&checkout, &first, ResetMode::Mixed, cx).await;

    assert_eq!(index_contents(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert_eq!(read(&main, "a.txt").as_deref(), Some(BOTH_CHANGED));
    wait_until(&checkout, cx, "an unstaged change", |repository| {
        status(repository, "a.txt").is_some_and(|status| status.staging().is_fully_unstaged())
    })
    .await;
}

#[gpui::test]
async fn a_hard_reset_discards_the_undone_changes(cx: &mut TestAppContext) {
    let (_directory, main, first) = repository_with_two_commits();
    let checkout = open(&main, cx).await;

    reset(&checkout, &first, ResetMode::Hard, cx).await;

    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    wait_until(
        &checkout,
        cx,
        "a clean tree at the first commit",
        |repository| {
            head(repository) == Some(first.clone()) && changed_paths(repository).is_empty()
        },
    )
    .await;
}

#[gpui::test]
async fn a_keep_reset_preserves_uncommitted_work_in_other_files(cx: &mut TestAppContext) {
    let (_directory, main, first) = repository_with_two_commits();
    write(&main, "draft.txt", "draft\n");
    let checkout = open(&main, cx).await;

    reset(&checkout, &first, ResetMode::Keep, cx).await;

    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert_eq!(read(&main, "draft.txt").as_deref(), Some("draft\n"));
    wait_until(&checkout, cx, "only the draft", |repository| {
        head(repository) == Some(first.clone()) && changed_paths(repository) == ["draft.txt"]
    })
    .await;
}

#[gpui::test]
async fn cherry_picking_adds_the_commit_to_the_current_branch(cx: &mut TestAppContext) {
    let (_directory, main, topic) = diverged_repository("picked\n", "main\n");
    let checkout = open(&main, cx).await;
    let commit: Oid = topic.parse().unwrap();

    checkout
        .repository
        .update(cx, |repository, _| repository.cherry_pick(vec![commit]))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(read(&main, "a.txt").as_deref(), Some("picked\n"));
    let picked = git(&main, &["rev-parse", "HEAD"]);
    wait_until(&checkout, cx, "the picked head", |repository| {
        head(repository) == Some(picked.clone()) && changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn reverting_a_commit_restores_the_previous_contents(cx: &mut TestAppContext) {
    let (_directory, main, _first) = repository_with_two_commits();
    let second: Oid = git(&main, &["rev-parse", "HEAD"]).parse().unwrap();
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| repository.revert_commits(vec![second]))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    let reverted = git(&main, &["rev-parse", "HEAD"]);
    wait_until(&checkout, cx, "the revert commit", |repository| {
        head(repository) == Some(reverted.clone())
    })
    .await;
}

fn dirty_repository() -> (TempDir, PathBuf) {
    let (directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    write(&main, "new.txt", "new\n");
    (directory, main)
}

async fn stash_everything(checkout: &Checkout, cx: &mut TestAppContext) {
    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.stash_all(Some("saved work".into()), cx)
        })
        .await
        .expect("stash should succeed");
    wait_until(checkout, cx, "the stash entry", |repository| {
        stash_messages(repository).len() == 1 && changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn stashing_everything_and_popping_restores_the_work(cx: &mut TestAppContext) {
    let (_directory, main) = dirty_repository();
    let checkout = open(&main, cx).await;
    stash_everything(&checkout, cx).await;
    assert_eq!(read(&main, "new.txt"), None);
    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));

    checkout
        .repository
        .update(cx, |repository, cx| repository.stash_pop(None, cx))
        .await
        .unwrap();

    assert_eq!(read(&main, "new.txt").as_deref(), Some("new\n"));
    assert_eq!(read(&main, "a.txt").as_deref(), Some(BOTH_CHANGED));
    assert_eq!(git(&main, &["stash", "list"]), "");
    wait_until(&checkout, cx, "the restored changes", |repository| {
        stash_messages(repository).is_empty() && changed_paths(repository) == ["a.txt", "new.txt"]
    })
    .await;
}

fn stash_commit(directory: &Path, revision: &str) -> Oid {
    git(directory, &["rev-parse", revision]).parse().unwrap()
}

#[gpui::test]
async fn applying_a_stash_keeps_the_entry(cx: &mut TestAppContext) {
    let (_directory, main) = dirty_repository();
    let checkout = open(&main, cx).await;
    stash_everything(&checkout, cx).await;
    let stash = stash_commit(&main, "stash@{0}");

    checkout
        .repository
        .update(cx, |repository, cx| repository.stash_apply(Some(stash), cx))
        .await
        .unwrap();

    assert_eq!(read(&main, "a.txt").as_deref(), Some(BOTH_CHANGED));
    assert_eq!(git(&main, &["stash", "list"]).lines().count(), 1);
}

#[gpui::test]
async fn dropping_an_older_stash_keeps_the_newer_one(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", "older\n");
    git(&main, &["stash", "push", "-q", "-m", "older"]);
    write(&main, "a.txt", "newer\n");
    git(&main, &["stash", "push", "-q", "-m", "newer"]);
    let older = stash_commit(&main, "stash@{1}");
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| repository.stash_drop(Some(older), cx))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        git(&main, &["stash", "list", "--format=%s"]),
        "On main: newer"
    );
    wait_until(&checkout, cx, "one stash left", |repository| {
        stash_messages(repository).len() == 1
            && stash_messages(repository)
                .iter()
                .all(|message| message.contains("newer"))
    })
    .await;
}

#[gpui::test]
async fn dropping_a_shown_stash_spares_one_made_after_it_was_shown(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", "shown\n");
    git(&main, &["stash", "push", "-q", "-m", "shown"]);
    let shown = stash_commit(&main, "stash@{0}");
    let checkout = open(&main, cx).await;
    write(&main, "a.txt", "made later\n");
    git(&main, &["stash", "push", "-q", "-m", "made later"]);

    checkout
        .repository
        .update(cx, |repository, cx| repository.stash_drop(Some(shown), cx))
        .await
        .unwrap()
        .unwrap();
    let dropped_again = checkout
        .repository
        .update(cx, |repository, cx| repository.stash_drop(Some(shown), cx))
        .await
        .unwrap();

    assert!(dropped_again.is_err_and(|error| error.is::<MissingStash>()));
    assert_eq!(
        git(&main, &["stash", "list", "--format=%s"]),
        "On main: made later"
    );
}

#[gpui::test]
async fn stashing_staged_changes_leaves_the_unstaged_ones(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", FIRST_CHANGED);
    git(&main, &["add", "a.txt"]);
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| repository.stash_staged(None, cx))
        .await
        .unwrap();

    assert_eq!(read(&main, "a.txt").as_deref(), Some(SECOND_CHANGED));
    assert_eq!(index_contents(&main, "a.txt").as_deref(), Some(UNTOUCHED));
}

#[gpui::test]
async fn stashing_tracked_changes_leaves_new_files_in_place(cx: &mut TestAppContext) {
    let (_directory, main) = dirty_repository();
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| repository.stash_tracked(None, cx))
        .await
        .unwrap();

    assert_eq!(read(&main, "new.txt").as_deref(), Some("new\n"));
    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));
}

#[gpui::test]
async fn a_stash_made_in_a_terminal_is_listed(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;

    git(&main, &["stash", "push", "-q", "-m", "from terminal"]);

    wait_until(&checkout, cx, "the terminal stash", |repository| {
        stash_messages(repository)
            .iter()
            .any(|message| message.contains("from terminal"))
            && changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn a_conflicting_stash_pop_keeps_the_entry(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", "stashed\n");
    git(&main, &["stash", "push", "-q"]);
    commit_file(&main, "a.txt", "committed\n", "Conflicting");
    let checkout = open(&main, cx).await;

    let result = checkout
        .repository
        .update(cx, |repository, cx| repository.stash_pop(None, cx))
        .await;

    assert!(result.is_err());
    assert_eq!(git(&main, &["stash", "list"]).lines().count(), 1);
    wait_until(
        &checkout,
        cx,
        "a conflict and the kept stash",
        |repository| {
            status(repository, "a.txt").is_some_and(FileStatus::is_conflicted)
                && stash_messages(repository).len() == 1
        },
    )
    .await;
}

#[gpui::test]
async fn creating_and_deleting_a_tag_announce_a_ref_change(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let checkout = open(&main, cx).await;
    let announcements = Rc::new(Cell::new(0));
    let _subscription = cx.update(|cx| {
        let announcements = announcements.clone();
        cx.subscribe(
            &checkout.repository,
            move |_, event: &RepositoryEvent, _| {
                if matches!(event, RepositoryEvent::BranchListChanged) {
                    announcements.set(announcements.get() + 1);
                }
            },
        )
    });

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.create_tag("v1".into(), "HEAD".into())
        })
        .await
        .unwrap()
        .unwrap();
    wait_until(&checkout, cx, "the announced tag", |_| {
        announcements.get() == 1
    })
    .await;

    checkout
        .repository
        .update(cx, |repository, _| repository.delete_tag("v1".into()))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&main, &["tag"]), "");
    wait_until(&checkout, cx, "the announced deletion", |_| {
        announcements.get() == 2
    })
    .await;
}

async fn open_buffer(checkout: &Checkout, path: &Path, cx: &mut TestAppContext) -> Entity<Buffer> {
    checkout
        .project
        .update(cx, |project, cx| project.open_local_buffer(path, cx))
        .await
        .expect("buffer should open")
}

struct Staging {
    _directory: TempDir,
    main: PathBuf,
    checkout: Checkout,
    buffer: Entity<Buffer>,
    diff: Entity<BufferDiff>,
}

async fn staging(head: &str, index: &str, worktree: &str, cx: &mut TestAppContext) -> Staging {
    let (directory, root) = temporary_root();
    let main = root.join("main");
    init_repository(&main);
    commit_file(&main, "a.txt", head, "Initial commit");
    write(&main, "a.txt", index);
    git(&main, &["add", "a.txt"]);
    write(&main, "a.txt", worktree);
    let checkout = open(&main, cx).await;
    open_staging(directory, main, checkout, "a.txt", cx).await
}

async fn open_staging(
    directory: TempDir,
    main: PathBuf,
    checkout: Checkout,
    file: &str,
    cx: &mut TestAppContext,
) -> Staging {
    let buffer = open_buffer(&checkout, &main.join(file), cx).await;
    let diff = checkout
        .project
        .update(cx, |project, cx| {
            project.open_uncommitted_diff(buffer.clone(), cx)
        })
        .await
        .expect("diff should open");
    drain(&checkout.repository, cx).await;
    Staging {
        _directory: directory,
        main,
        checkout,
        buffer,
        diff,
    }
}

async fn settle(staging: &Staging, cx: &mut TestAppContext) {
    for _ in 0..5 {
        refresh_project(&staging.checkout.project, cx).await;
        drain(&staging.checkout.repository, cx).await;
    }
}

#[derive(Clone, Copy)]
enum Operation {
    StageFile,
    UnstageFile,
    StageSecondHunk,
    UnstageFirstHunk,
    StageAll,
    UnstageAll,
}

fn line_range(
    staging: &Staging,
    row: u32,
    cx: &mut TestAppContext,
) -> std::ops::Range<text::Anchor> {
    staging.buffer.read_with(cx, |buffer, _| {
        buffer.anchor_before(Point::new(row, 0))..buffer.anchor_before(Point::new(row + 1, 0))
    })
}

fn issue(
    staging: &Staging,
    operation: Operation,
    cx: &mut TestAppContext,
) -> Option<Task<Result<()>>> {
    let repository = &staging.checkout.repository;
    match operation {
        Operation::StageFile => Some(repository.update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("a.txt")], cx)
        })),
        Operation::UnstageFile => Some(repository.update(cx, |repository, cx| {
            repository.unstage_entries(vec![repo_path("a.txt")], cx)
        })),
        Operation::StageAll => {
            Some(repository.update(cx, |repository, cx| repository.stage_all(cx)))
        }
        Operation::UnstageAll => {
            Some(repository.update(cx, |repository, cx| repository.unstage_all(cx)))
        }
        Operation::StageSecondHunk => {
            stage_hunk_at(staging, 4, cx);
            None
        }
        Operation::UnstageFirstHunk => {
            unstage_hunk_at(staging, 0, cx);
            None
        }
    }
}

fn stage_hunk_at(staging: &Staging, row: u32, cx: &mut TestAppContext) {
    let range = line_range(staging, row, cx);
    staging
        .checkout
        .project
        .update(cx, |project, cx| {
            let unstaged = staging
                .diff
                .read(cx)
                .secondary_diff()
                .expect("uncommitted diff has an unstaged diff");
            project.stage_hunks(staging.buffer.clone(), unstaged, vec![range], cx)
        })
        .expect("hunk staging should be accepted");
}

fn unstage_hunk_at(staging: &Staging, row: u32, cx: &mut TestAppContext) {
    let range = line_range(staging, row, cx);
    staging
        .checkout
        .project
        .update(cx, |project, cx| {
            project.unstage_uncommitted_hunks(
                staging.buffer.clone(),
                staging.diff.clone(),
                vec![range],
                cx,
            )
        })
        .expect("hunk unstaging should be accepted");
}

async fn assert_succession(
    staging: Staging,
    first: Operation,
    second: Operation,
    expected: &str,
    cx: &mut TestAppContext,
) {
    let first_task = issue(&staging, first, cx);
    let second_task = issue(&staging, second, cx);
    for task in [first_task, second_task].into_iter().flatten() {
        task.await.expect("staging operation should succeed");
    }
    settle(&staging, cx).await;

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(expected)
    );
    assert_eq!(read(&staging.main, "a.txt").as_deref(), Some(BOTH_CHANGED));
}

macro_rules! quick_successions {
    ($($name:ident: $first:ident then $second:ident leaves $expected:ident;)*) => {
        $(
            #[gpui::test]
            async fn $name(cx: &mut TestAppContext) {
                let staging = staging(UNTOUCHED, FIRST_CHANGED, BOTH_CHANGED, cx).await;
                assert_succession(
                    staging,
                    Operation::$first,
                    Operation::$second,
                    $expected,
                    cx,
                )
                .await;
            }
        )*
    };
}

quick_successions! {
    stage_file_then_stage_file: StageFile then StageFile leaves BOTH_CHANGED;
    stage_file_then_unstage_file: StageFile then UnstageFile leaves UNTOUCHED;
    stage_file_then_stage_hunk: StageFile then StageSecondHunk leaves BOTH_CHANGED;
    stage_file_then_unstage_hunk: StageFile then UnstageFirstHunk leaves SECOND_CHANGED;
    stage_file_then_stage_all: StageFile then StageAll leaves BOTH_CHANGED;
    stage_file_then_unstage_all: StageFile then UnstageAll leaves UNTOUCHED;
    unstage_file_then_stage_file: UnstageFile then StageFile leaves BOTH_CHANGED;
    unstage_file_then_unstage_file: UnstageFile then UnstageFile leaves UNTOUCHED;
    unstage_file_then_stage_hunk: UnstageFile then StageSecondHunk leaves SECOND_CHANGED;
    unstage_file_then_unstage_hunk: UnstageFile then UnstageFirstHunk leaves UNTOUCHED;
    unstage_file_then_stage_all: UnstageFile then StageAll leaves BOTH_CHANGED;
    unstage_file_then_unstage_all: UnstageFile then UnstageAll leaves UNTOUCHED;
    stage_hunk_then_stage_file: StageSecondHunk then StageFile leaves BOTH_CHANGED;
    stage_hunk_then_unstage_file: StageSecondHunk then UnstageFile leaves UNTOUCHED;
    stage_hunk_then_stage_hunk: StageSecondHunk then StageSecondHunk leaves BOTH_CHANGED;
    stage_hunk_then_unstage_hunk: StageSecondHunk then UnstageFirstHunk leaves SECOND_CHANGED;
    stage_hunk_then_stage_all: StageSecondHunk then StageAll leaves BOTH_CHANGED;
    stage_hunk_then_unstage_all: StageSecondHunk then UnstageAll leaves UNTOUCHED;
    unstage_hunk_then_stage_file: UnstageFirstHunk then StageFile leaves BOTH_CHANGED;
    unstage_hunk_then_unstage_file: UnstageFirstHunk then UnstageFile leaves UNTOUCHED;
    unstage_hunk_then_stage_hunk: UnstageFirstHunk then StageSecondHunk leaves SECOND_CHANGED;
    unstage_hunk_then_unstage_hunk: UnstageFirstHunk then UnstageFirstHunk leaves UNTOUCHED;
    unstage_hunk_then_stage_all: UnstageFirstHunk then StageAll leaves BOTH_CHANGED;
    unstage_hunk_then_unstage_all: UnstageFirstHunk then UnstageAll leaves UNTOUCHED;
    stage_all_then_stage_file: StageAll then StageFile leaves BOTH_CHANGED;
    stage_all_then_unstage_file: StageAll then UnstageFile leaves UNTOUCHED;
    stage_all_then_stage_hunk: StageAll then StageSecondHunk leaves BOTH_CHANGED;
    stage_all_then_unstage_hunk: StageAll then UnstageFirstHunk leaves SECOND_CHANGED;
    stage_all_then_stage_all: StageAll then StageAll leaves BOTH_CHANGED;
    stage_all_then_unstage_all: StageAll then UnstageAll leaves UNTOUCHED;
    unstage_all_then_stage_file: UnstageAll then StageFile leaves BOTH_CHANGED;
    unstage_all_then_unstage_file: UnstageAll then UnstageFile leaves UNTOUCHED;
    unstage_all_then_stage_hunk: UnstageAll then StageSecondHunk leaves SECOND_CHANGED;
    unstage_all_then_unstage_hunk: UnstageAll then UnstageFirstHunk leaves UNTOUCHED;
    unstage_all_then_stage_all: UnstageAll then StageAll leaves BOTH_CHANGED;
    unstage_all_then_unstage_all: UnstageAll then UnstageAll leaves UNTOUCHED;
}

#[gpui::test]
async fn a_first_hunk_staged_right_before_unstage_all_is_unstaged(cx: &mut TestAppContext) {
    let staging = staging(UNTOUCHED, UNTOUCHED, BOTH_CHANGED, cx).await;
    assert_succession(
        staging,
        Operation::StageSecondHunk,
        Operation::UnstageAll,
        UNTOUCHED,
        cx,
    )
    .await;
}

#[gpui::test]
async fn a_hunk_unstaged_right_before_stage_all_is_staged_again(cx: &mut TestAppContext) {
    let staging = staging(UNTOUCHED, BOTH_CHANGED, BOTH_CHANGED, cx).await;
    assert_succession(
        staging,
        Operation::UnstageFirstHunk,
        Operation::StageAll,
        BOTH_CHANGED,
        cx,
    )
    .await;
}

#[gpui::test]
async fn staging_a_file_with_unsaved_edits_saves_and_stages_them(cx: &mut TestAppContext) {
    let staging = staging(UNTOUCHED, UNTOUCHED, FIRST_CHANGED, cx).await;
    staging
        .buffer
        .update(cx, |buffer, cx| buffer.set_text(BOTH_CHANGED, cx));

    issue(&staging, Operation::StageFile, cx)
        .unwrap()
        .await
        .unwrap();

    assert_eq!(read(&staging.main, "a.txt").as_deref(), Some(BOTH_CHANGED));
    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(BOTH_CHANGED)
    );
}

#[gpui::test]
async fn staging_never_saves_a_buffer_over_a_newer_file_on_disk(cx: &mut TestAppContext) {
    let staging = staging(UNTOUCHED, UNTOUCHED, FIRST_CHANGED, cx).await;
    staging
        .buffer
        .update(cx, |buffer, cx| buffer.set_text("buffer edit\n", cx));
    write(&staging.main, "a.txt", "disk edit\n");
    for _ in 0..200 {
        refresh_project(&staging.checkout.project, cx).await;
        if staging
            .buffer
            .read_with(cx, |buffer, _| buffer.has_conflict())
        {
            break;
        }
        cx.executor().timer(Duration::from_millis(50)).await;
    }

    issue(&staging, Operation::StageFile, cx)
        .unwrap()
        .await
        .unwrap();

    assert_eq!(read(&staging.main, "a.txt").as_deref(), Some("disk edit\n"));
    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some("disk edit\n")
    );
}

#[gpui::test]
async fn staging_an_unsaved_hunk_leaves_the_file_on_disk_alone(cx: &mut TestAppContext) {
    let staging = staging(UNTOUCHED, UNTOUCHED, UNTOUCHED, cx).await;
    staging
        .buffer
        .update(cx, |buffer, cx| buffer.set_text(SECOND_CHANGED, cx));
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(&staging, cx).await;

    issue(&staging, Operation::StageSecondHunk, cx);
    settle(&staging, cx).await;

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(SECOND_CHANGED)
    );
    assert_eq!(read(&staging.main, "a.txt").as_deref(), Some(UNTOUCHED));
}

#[gpui::test]
async fn staging_a_whole_crlf_file_keeps_crlf_in_the_index(cx: &mut TestAppContext) {
    let staging = staging("one\r\ntwo\r\n", "one\r\ntwo\r\n", "ONE\r\ntwo\r\n", cx).await;

    issue(&staging, Operation::StageFile, cx)
        .unwrap()
        .await
        .unwrap();

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some("ONE\r\ntwo\r\n")
    );
}

#[gpui::test]
async fn staging_a_hunk_of_a_crlf_file_keeps_crlf_in_the_index(cx: &mut TestAppContext) {
    let original = "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n";
    let changed = "ONE\r\ntwo\r\nthree\r\nfour\r\nFIVE\r\n";
    let staging = staging(original, original, changed, cx).await;

    issue(&staging, Operation::StageSecondHunk, cx);
    settle(&staging, cx).await;

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some("one\r\ntwo\r\nthree\r\nfour\r\nFIVE\r\n")
    );
}

#[gpui::test]
async fn staging_a_hunk_keeps_the_byte_order_mark(cx: &mut TestAppContext) {
    let original = "\u{feff}one\ntwo\nthree\nfour\nfive\n";
    let changed = "\u{feff}ONE\ntwo\nthree\nfour\nFIVE\n";
    let staging = staging(original, original, changed, cx).await;

    issue(&staging, Operation::StageSecondHunk, cx);
    settle(&staging, cx).await;

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some("\u{feff}one\ntwo\nthree\nfour\nFIVE\n")
    );
}

async fn open_trusted(directory: &Path, cx: &mut TestAppContext) -> Checkout {
    crate::init_test(cx);
    cx.executor().allow_parking();
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.session.get_or_insert_default().trust_all_worktrees = Some(true);
            });
        });
        project::trusted_worktrees::init(project::trusted_worktrees::DbTrustedPaths::default(), cx);
    });
    let (project, _tree, repository) = crate::open_real_git_project(directory, cx).await;
    Checkout {
        project,
        repository,
    }
}

fn reported_index_errors(
    checkout: &Checkout,
    cx: &mut TestAppContext,
) -> (Rc<RefCell<Vec<String>>>, Subscription) {
    let reported = Rc::new(RefCell::new(Vec::new()));
    let git_store = checkout
        .project
        .read_with(cx, |project, _| project.git_store().clone());
    let subscription = cx.update(|cx| {
        let reported = reported.clone();
        cx.subscribe(&git_store, move |_, event: &GitStoreEvent, _| {
            if let GitStoreEvent::IndexWriteError(error) = event {
                reported.borrow_mut().push(error.to_string());
            }
        })
    });
    (reported, subscription)
}

fn hunk_count(diff: &Entity<BufferDiff>, staging: &Staging, cx: &mut TestAppContext) -> usize {
    let buffer = staging
        .buffer
        .read_with(cx, |buffer, _| buffer.text_snapshot());
    diff.read_with(cx, |diff, cx| diff.snapshot(cx).hunks(&buffer).count())
}

fn assert_no_hunks(staging: &Staging, cx: &mut TestAppContext) {
    let unstaged = staging.diff.read_with(cx, |diff, _| {
        diff.secondary_diff()
            .expect("uncommitted diff has an unstaged diff")
    });
    assert_eq!(hunk_count(&staging.diff, staging, cx), 0);
    assert_eq!(hunk_count(&unstaged, staging, cx), 0);
}

async fn edit_buffer(staging: &Staging, text: &str, cx: &mut TestAppContext) {
    staging
        .buffer
        .update(cx, |buffer, cx| buffer.set_text(text, cx));
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(staging, cx).await;
}

fn index_mode(directory: &Path, file: &str) -> Option<String> {
    git(directory, &["ls-files", "--stage", "--", file])
        .split_whitespace()
        .next()
        .map(str::to_string)
}

#[gpui::test]
async fn hunks_of_a_file_with_a_decomposed_name_are_staged_one_at_a_time(cx: &mut TestAppContext) {
    let name = "\u{438}\u{306}.txt";
    let (directory, root) = temporary_root();
    let main = root.join("main");
    init_repository(&main);
    commit_file(&main, name, UNTOUCHED, "Initial commit");
    write(&main, name, BOTH_CHANGED);
    let checkout = open(&main, cx).await;
    let staging = open_staging(directory, main, checkout, name, cx).await;

    stage_hunk_at(&staging, 4, cx);
    settle(&staging, cx).await;
    assert_eq!(
        index_contents(&staging.main, name).as_deref(),
        Some(SECOND_CHANGED)
    );

    unstage_hunk_at(&staging, 4, cx);
    settle(&staging, cx).await;
    assert_eq!(
        index_contents(&staging.main, name).as_deref(),
        Some(UNTOUCHED)
    );
    assert_eq!(
        git(&staging.main, &["diff", "--cached", "--name-status"]),
        ""
    );
}

#[gpui::test]
async fn a_filtered_file_is_compared_with_its_checked_out_form(cx: &mut TestAppContext) {
    let checked_out = "checkout\ntwo\nthree\nfour\nfive\n";
    let (directory, root) = temporary_root();
    let main = root.join("main");
    init_repository(&main);
    git(
        &main,
        &["config", "filter.swap.clean", "sed s/checkout/stored/"],
    );
    git(
        &main,
        &["config", "filter.swap.smudge", "sed s/stored/checkout/"],
    );
    commit_file(&main, ".gitattributes", "a.txt filter=swap\n", "Filter");
    commit_file(&main, "a.txt", checked_out, "Initial commit");
    assert_eq!(
        index_contents(&main, "a.txt").as_deref(),
        Some("stored\ntwo\nthree\nfour\nfive\n")
    );
    let checkout = open_trusted(&main, cx).await;
    let staging = open_staging(directory, main, checkout, "a.txt", cx).await;
    settle(&staging, cx).await;
    assert_no_hunks(&staging, cx);

    edit_buffer(&staging, "EDITED\ntwo\nthree\nfour\nFIVE\n", cx).await;
    let buffer = staging
        .buffer
        .read_with(cx, |buffer, _| buffer.text_snapshot());
    let restored = staging.diff.read_with(cx, |diff, cx| {
        let snapshot = diff.snapshot(cx);
        let base = snapshot.base_text_string().expect("diff has a base text");
        snapshot
            .hunks(&buffer)
            .next()
            .map(|hunk| base[hunk.diff_base_byte_range].to_string())
    });
    assert_eq!(restored.as_deref(), Some("checkout\n"));

    stage_hunk_at(&staging, 4, cx);
    settle(&staging, cx).await;
    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some("stored\ntwo\nthree\nfour\nFIVE\n")
    );
}

#[gpui::test]
async fn a_checked_out_crlf_file_is_unchanged_and_stages_one_line(cx: &mut TestAppContext) {
    let (directory, _root, main) = local_repository();
    git(&main, &["config", "core.autocrlf", "true"]);
    std::fs::remove_file(main.join("a.txt")).unwrap();
    git(&main, &["checkout", "--", "a.txt"]);
    assert_eq!(read(&main, "a.txt"), Some(UNTOUCHED.replace('\n', "\r\n")));
    let checkout = open_trusted(&main, cx).await;
    let staging = open_staging(directory, main, checkout, "a.txt", cx).await;
    settle(&staging, cx).await;
    assert_no_hunks(&staging, cx);

    edit_buffer(&staging, BOTH_CHANGED, cx).await;
    stage_hunk_at(&staging, 4, cx);
    settle(&staging, cx).await;

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(SECOND_CHANGED)
    );
}

#[gpui::test]
async fn staging_a_hunk_of_a_crlf_blob_changes_one_line_with_input_conversion(
    cx: &mut TestAppContext,
) {
    let (directory, root) = temporary_root();
    let main = root.join("main");
    init_repository(&main);
    commit_file(
        &main,
        "a.txt",
        &UNTOUCHED.replace('\n', "\r\n"),
        "Initial commit",
    );
    git(&main, &["config", "core.autocrlf", "input"]);
    write(&main, "a.txt", &BOTH_CHANGED.replace('\n', "\r\n"));
    let checkout = open_trusted(&main, cx).await;
    let staging = open_staging(directory, main, checkout, "a.txt", cx).await;

    stage_hunk_at(&staging, 4, cx);
    settle(&staging, cx).await;

    assert_eq!(
        git(&staging.main, &["diff", "--cached", "--numstat"]),
        "1\t1\ta.txt"
    );
}

#[gpui::test]
async fn a_hunk_of_a_conflicted_file_is_neither_staged_nor_unstaged(cx: &mut TestAppContext) {
    let (directory, _root, main) = local_repository();
    git(&main, &["checkout", "-q", "-b", "topic"]);
    commit_file(&main, "a.txt", FIRST_CHANGED, "Topic change");
    git(&main, &["checkout", "-q", "main"]);
    commit_file(
        &main,
        "a.txt",
        "uno\ntwo\nthree\nfour\nfive\n",
        "Main change",
    );
    assert!(!git_output(&main, &["merge", "topic"]).status.success());
    let index_before = git(&main, &["ls-files", "--stage"]);
    let checkout = open(&main, cx).await;
    let staging = open_staging(directory, main, checkout, "a.txt", cx).await;
    let (reported, _subscription) = reported_index_errors(&staging.checkout, cx);

    stage_hunk_at(&staging, 0, cx);
    settle(&staging, cx).await;
    unstage_hunk_at(&staging, 0, cx);
    settle(&staging, cx).await;

    assert_eq!(reported.borrow().len(), 2, "{:?}", reported.borrow());
    assert!(
        reported
            .borrow()
            .iter()
            .all(|error| error.contains("has merge conflicts")),
        "{:?}",
        reported.borrow()
    );
    assert_ne!(git(&staging.main, &["ls-files", "--unmerged"]), "");
    assert_eq!(git(&staging.main, &["ls-files", "--stage"]), index_before);
    let buffer = staging
        .buffer
        .read_with(cx, |buffer, _| buffer.text_snapshot());
    staging.diff.read_with(cx, |diff, cx| {
        assert!(
            diff.snapshot(cx)
                .hunks(&buffer)
                .all(|hunk| !hunk.status().is_pending())
        );
    });
}

#[gpui::test]
async fn staging_a_hunk_of_a_file_made_non_executable_keeps_the_index_mode(
    cx: &mut TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt as _;

    let (directory, _root, main) = local_repository();
    let file = main.join("a.txt");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&main, &["commit", "-q", "-a", "-m", "Executable"]);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;
    let staging = open_staging(directory, main, checkout, "a.txt", cx).await;

    stage_hunk_at(&staging, 4, cx);
    settle(&staging, cx).await;

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(SECOND_CHANGED)
    );
    assert_eq!(
        index_mode(&staging.main, "a.txt").as_deref(),
        Some("100755")
    );
}

#[gpui::test]
async fn hunk_actions_on_a_symlink_stage_and_unstage_the_whole_link(cx: &mut TestAppContext) {
    use std::os::unix::fs::symlink;

    let (directory, _root, main) = local_repository();
    write(&main, "first.txt", "first\n");
    write(&main, "second.txt", "second\n");
    symlink("first.txt", main.join("link")).unwrap();
    git(&main, &["add", "--all"]);
    git(&main, &["commit", "-q", "-m", "Link"]);
    std::fs::remove_file(main.join("link")).unwrap();
    symlink("second.txt", main.join("link")).unwrap();
    git(&main, &["add", "link"]);
    let checkout = open(&main, cx).await;
    let staging = open_staging(directory, main, checkout, "link", cx).await;

    unstage_hunk_at(&staging, 0, cx);
    settle(&staging, cx).await;
    assert_eq!(index_mode(&staging.main, "link").as_deref(), Some("120000"));
    assert_eq!(
        index_contents(&staging.main, "link").as_deref(),
        Some("first.txt")
    );

    stage_hunk_at(&staging, 0, cx);
    settle(&staging, cx).await;
    assert_eq!(index_mode(&staging.main, "link").as_deref(), Some("120000"));
    assert_eq!(
        index_contents(&staging.main, "link").as_deref(),
        Some("second.txt")
    );
}

#[gpui::test]
async fn staging_and_unstaging_a_deletion(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    std::fs::remove_file(main.join("a.txt")).unwrap();
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("a.txt")], cx)
        })
        .await
        .unwrap();
    assert_eq!(index_contents(&main, "a.txt"), None);

    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.unstage_entries(vec![repo_path("a.txt")], cx)
        })
        .await
        .unwrap();
    assert_eq!(index_contents(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert!(!main.join("a.txt").exists());
}

#[gpui::test]
async fn staging_and_unstaging_an_untracked_file_in_an_untracked_folder(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    std::fs::create_dir(main.join("docs and notes")).unwrap();
    write(&main, "docs and notes/zażółć.txt", "new\n");
    let checkout = open(&main, cx).await;
    let file = "docs and notes/zażółć.txt";

    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path(file)], cx)
        })
        .await
        .unwrap();
    assert_eq!(index_contents(&main, file).as_deref(), Some("new\n"));

    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.unstage_entries(vec![repo_path(file)], cx)
        })
        .await
        .unwrap();
    assert_eq!(index_contents(&main, file), None);
    assert_eq!(read(&main, file).as_deref(), Some("new\n"));
}

#[gpui::test]
async fn unstage_all_after_a_rename_in_a_terminal_restores_the_index(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    let checkout = open(&main, cx).await;
    git(&main, &["mv", "a.txt", "renamed.txt"]);
    wait_until(&checkout, cx, "the staged rename", |repository| {
        is_staged(repository, "a.txt") && is_staged(repository, "renamed.txt")
    })
    .await;

    checkout
        .repository
        .update(cx, |repository, cx| repository.unstage_all(cx))
        .await
        .unwrap();

    assert_eq!(index_contents(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert_eq!(index_contents(&main, "renamed.txt"), None);
    assert_eq!(read(&main, "renamed.txt").as_deref(), Some(UNTOUCHED));
}

fn lock_index(directory: &Path) -> PathBuf {
    let lock = directory.join(".git/index.lock");
    std::fs::write(&lock, "").expect("index lock should be created");
    lock
}

#[gpui::test]
async fn staging_fails_while_the_index_is_locked_and_works_afterwards(cx: &mut TestAppContext) {
    let staging = staging(UNTOUCHED, UNTOUCHED, BOTH_CHANGED, cx).await;
    let lock = lock_index(&staging.main);

    let refused = issue(&staging, Operation::StageFile, cx).unwrap().await;

    assert!(refused.is_err());
    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(UNTOUCHED)
    );

    std::fs::remove_file(lock).unwrap();
    issue(&staging, Operation::StageFile, cx)
        .unwrap()
        .await
        .unwrap();

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(BOTH_CHANGED)
    );
    wait_until(&staging.checkout, cx, "the staged file", |repository| {
        is_staged(repository, "a.txt")
    })
    .await;
}

#[gpui::test]
async fn a_hunk_refused_by_a_locked_index_is_reported_and_can_be_retried(cx: &mut TestAppContext) {
    let staging = staging(UNTOUCHED, UNTOUCHED, BOTH_CHANGED, cx).await;
    let failures = Rc::new(Cell::new(0));
    let git_store = staging
        .checkout
        .project
        .read_with(cx, |project, _| project.git_store().clone());
    let _subscription = cx.update(|cx| {
        let failures = failures.clone();
        cx.subscribe(&git_store, move |_, event: &GitStoreEvent, _| {
            if matches!(event, GitStoreEvent::IndexWriteError(_)) {
                failures.set(failures.get() + 1);
            }
        })
    });
    let lock = lock_index(&staging.main);

    issue(&staging, Operation::StageSecondHunk, cx);
    settle(&staging, cx).await;

    assert_eq!(failures.get(), 1);
    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(UNTOUCHED)
    );

    std::fs::remove_file(lock).unwrap();
    issue(&staging, Operation::StageSecondHunk, cx);
    settle(&staging, cx).await;

    assert_eq!(
        index_contents(&staging.main, "a.txt").as_deref(),
        Some(SECOND_CHANGED)
    );
    assert_eq!(failures.get(), 1);
}

async fn rewrite_index(
    checkout: &Checkout,
    directory: &Path,
    index: &[u8],
    cx: &mut TestAppContext,
) {
    let scanned = checkout
        .repository
        .read_with(cx, |repository, _| repository.scan_id);
    std::fs::write(directory.join(".git/index"), index).expect("index should be written");
    wait_until(checkout, cx, "another scan", |repository| {
        repository.scan_id > scanned
    })
    .await;
}

#[gpui::test]
async fn a_failing_status_keeps_the_listed_changes_and_is_reported_once(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    let checkout = open(&main, cx).await;
    wait_until(&checkout, cx, "the change", |repository| {
        changed_paths(repository) == ["a.txt"]
    })
    .await;
    let reported = Rc::new(RefCell::new(Vec::new()));
    let git_store = checkout
        .project
        .read_with(cx, |project, _| project.git_store().clone());
    let _subscription = cx.update(|cx| {
        let reported = reported.clone();
        cx.subscribe(&git_store, move |_, event: &GitStoreEvent, _| {
            if let GitStoreEvent::IndexWriteError(error) = event {
                reported.borrow_mut().push(error.to_string());
            }
        })
    });
    let intact_index = std::fs::read(main.join(".git/index")).expect("index should be read");

    rewrite_index(&checkout, &main, b"damaged", cx).await;
    rewrite_index(&checkout, &main, b"damaged again", cx).await;

    assert_eq!(
        checkout
            .repository
            .read_with(cx, |repository, _| changed_paths(repository)),
        ["a.txt"]
    );
    assert_eq!(reported.borrow().len(), 1, "{:?}", reported.borrow());
    assert!(
        reported.borrow()[0].contains("index file smaller than expected"),
        "{:?}",
        reported.borrow()
    );

    rewrite_index(&checkout, &main, &intact_index, cx).await;
    rewrite_index(&checkout, &main, b"damaged", cx).await;

    assert_eq!(reported.borrow().len(), 2, "{:?}", reported.borrow());
}

#[gpui::test]
async fn a_commit_refused_by_a_locked_index_keeps_the_staged_changes(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", BOTH_CHANGED);
    git(&main, &["add", "a.txt"]);
    let before = git(&main, &["rev-parse", "HEAD"]);
    let checkout = open(&main, cx).await;
    let lock = lock_index(&main);

    let refused = commit(
        &checkout.repository,
        "Locked",
        CommitOptions::default(),
        None,
        cx,
    )
    .await;

    assert!(refused.is_err());
    assert_eq!(git(&main, &["rev-parse", "HEAD"]), before);
    std::fs::remove_file(lock).unwrap();
    commit(
        &checkout.repository,
        "Unlocked",
        CommitOptions::default(),
        None,
        cx,
    )
    .await
    .unwrap();
    assert_eq!(git(&main, &["show", "HEAD:a.txt"]), BOTH_CHANGED.trim_end());
}

#[gpui::test]
async fn a_checkout_refused_by_a_locked_index_stays_on_the_branch(cx: &mut TestAppContext) {
    let (_directory, main, _topic) = diverged_repository("topic\n", "main\n");
    let checkout = open(&main, cx).await;
    let lock = lock_index(&main);

    let refused = change_branch(&checkout, "topic", cx).await;

    assert!(refused.is_err());
    assert_eq!(git(&main, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    std::fs::remove_file(lock).unwrap();
    change_branch(&checkout, "topic", cx).await.unwrap();
    wait_until(&checkout, cx, "topic as head", |repository| {
        current_branch(repository).as_deref() == Some("refs/heads/topic")
    })
    .await;
}

fn repository_with_nested_repository() -> (TempDir, PathBuf, PathBuf) {
    let (directory, _root, main) = local_repository();
    let nested = main.join("vendor");
    init_repository(&nested);
    commit_file(&nested, "lib.txt", "lib\n", "Library");
    write(&nested, "lib.txt", "changed\n");
    (directory, main, nested)
}

#[gpui::test]
async fn staging_in_a_nested_repository_leaves_the_outer_index_alone(cx: &mut TestAppContext) {
    let (_directory, main, nested) = repository_with_nested_repository();
    let project = open_roots(&[&main], cx).await;
    let inner = repository_at(&project, &nested, cx);
    let outer_index = git(&main, &["ls-files", "--stage"]);

    inner
        .update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("lib.txt")], cx)
        })
        .await
        .unwrap();

    assert_eq!(
        index_contents(&nested, "lib.txt").as_deref(),
        Some("changed\n")
    );
    assert_eq!(git(&main, &["ls-files", "--stage"]), outer_index);
}

#[gpui::test]
async fn the_active_repository_follows_the_innermost_repository_of_a_file(cx: &mut TestAppContext) {
    let (_directory, main, nested) = repository_with_nested_repository();
    let project = open_roots(&[&main], cx).await;
    let active_directory = |project: &Entity<Project>, cx: &mut TestAppContext| {
        project.read_with(cx, |project, cx| {
            project
                .active_repository(cx)
                .map(|repository| repository.read(cx).work_directory_abs_path.to_path_buf())
        })
    };

    for (file, expected) in [
        (nested.join("lib.txt"), nested.clone()),
        (main.join("a.txt"), main.clone()),
    ] {
        project.update(cx, |project, cx| {
            let project_path = project.find_project_path(&file, cx).unwrap();
            project.git_store().clone().update(cx, |git_store, cx| {
                git_store.set_active_repo_for_path(&project_path, cx)
            });
        });
        assert_eq!(active_directory(&project, cx), Some(expected));
    }
}

#[gpui::test]
async fn a_submodule_commit_made_in_the_app_can_be_staged_in_the_superproject(
    cx: &mut TestAppContext,
) {
    let (_directory, root, main) = local_repository();
    let library = root.join("library");
    init_repository(&library);
    commit_file(&library, "lib.txt", "lib\n", "Library");
    git(
        &main,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            "../library",
            "lib",
        ],
    );
    git(&main, &["commit", "-q", "-m", "Add submodule"]);
    let submodule = main.join("lib");
    configure_submodule(&submodule);
    let project = open_roots(&[&main], cx).await;
    let inner = repository_at(&project, &submodule, cx);
    let outer = repository_at(&project, &main, cx);
    drain(&outer, cx).await;
    assert!(outer.read_with(cx, |repository, _| status(repository, "lib").is_none()));
    write(&submodule, "lib.txt", "changed\n");

    inner
        .update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("lib.txt")], cx)
        })
        .await
        .unwrap();
    commit(&inner, "Change library", CommitOptions::default(), None, cx)
        .await
        .unwrap();

    assert_eq!(git(&submodule, &["show", "HEAD:lib.txt"]), "changed");
    let outer_checkout = Checkout {
        project,
        repository: outer.clone(),
    };
    wait_until(
        &outer_checkout,
        cx,
        "the new submodule commit",
        |repository| status(repository, "lib").is_some(),
    )
    .await;
    outer
        .update(cx, |repository, cx| {
            repository.stage_entries(vec![repo_path("lib")], cx)
        })
        .await
        .unwrap();

    let submodule_head = git(&submodule, &["rev-parse", "HEAD"]);
    assert!(git(&main, &["ls-files", "--stage", "lib"]).contains(&submodule_head));
}

fn configure_submodule(directory: &Path) {
    for (key, value) in [
        ("user.name", "test"),
        ("user.email", "test@zed.dev"),
        ("commit.gpgsign", "false"),
    ] {
        git(directory, &["config", key, value]);
    }
}

#[gpui::test]
async fn a_project_in_a_subfolder_stages_and_commits_at_the_repository_root(
    cx: &mut TestAppContext,
) {
    let (_directory, _root, main) = local_repository();
    std::fs::create_dir(main.join("app")).unwrap();
    commit_file(&main, "app/code.txt", "code\n", "App");
    write(&main, "app/code.txt", "changed\n");
    write(&main, "a.txt", BOTH_CHANGED);
    let project = open_roots(&[&main.join("app")], cx).await;
    let repository = repository_at(&project, &main, cx);
    drain(&repository, cx).await;

    repository
        .update(cx, |repository, cx| repository.stage_all(cx))
        .await
        .unwrap();
    commit(
        &repository,
        "From the subfolder",
        CommitOptions::default(),
        None,
        cx,
    )
    .await
    .unwrap();

    assert_eq!(
        git(
            &main,
            &["diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD"]
        ),
        "a.txt\napp/code.txt"
    );
}

#[gpui::test]
async fn ignoring_a_path_from_a_subfolder_project_writes_the_root_gitignore(
    cx: &mut TestAppContext,
) {
    let (_directory, _root, main) = local_repository();
    std::fs::create_dir(main.join("app")).unwrap();
    write(&main, "app/secret.env", "secret\n");
    let project = open_roots(&[&main.join("app")], cx).await;
    let repository = repository_at(&project, &main, cx);

    repository
        .update(cx, |repository, _| {
            repository.add_path_to_gitignore(&repo_path("app/secret.env"), false)
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        read(&main, ".gitignore").as_deref(),
        Some("app/secret.env\n")
    );
    git(&main, &["check-ignore", "-q", "app/secret.env"]);
}

#[gpui::test]
async fn ignoring_a_file_ignores_exactly_that_file(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    std::fs::create_dir_all(main.join("app/[id]")).unwrap();
    std::fs::create_dir(main.join("sub")).unwrap();
    let files = [
        "#notes#",
        "!keep",
        "app/[id]/page.tsx",
        "config.json",
        "trailing ",
    ];
    for file in files {
        write(&main, file, "content\n");
    }
    write(&main, "sub/config.json", "content\n");
    let project = open_roots(&[&main], cx).await;
    let repository = repository_at(&project, &main, cx);

    for file in files {
        repository
            .update(cx, |repository, _| {
                repository.add_path_to_gitignore(&repo_path(file), false)
            })
            .await
            .unwrap()
            .unwrap();
    }

    for file in files {
        git(&main, &["check-ignore", "-q", "--no-index", "--", file]);
    }
    assert!(
        !git_output(&main, &["check-ignore", "-q", "sub/config.json"])
            .status
            .success(),
        "a file of the same name in another folder is not ignored"
    );
}

fn repository_with_linked_worktree() -> (TempDir, PathBuf, PathBuf) {
    let (directory, root, main) = local_repository();
    git(
        &main,
        &["worktree", "add", "-q", "-b", "feature", "../linked"],
    );
    (directory, main, root.join("linked"))
}

#[gpui::test]
async fn work_in_a_linked_worktree_does_not_touch_the_main_checkout(cx: &mut TestAppContext) {
    let (_directory, main, linked) = repository_with_linked_worktree();
    write(&linked, "a.txt", BOTH_CHANGED);
    let main_head = git(&main, &["rev-parse", "HEAD"]);
    let project = open_roots(&[&main, &linked], cx).await;
    let linked_repository = repository_at(&project, &linked, cx);
    drain(&linked_repository, cx).await;

    linked_repository
        .update(cx, |repository, cx| repository.stage_all(cx))
        .await
        .unwrap();
    assert_eq!(index_contents(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    commit(
        &linked_repository,
        "Linked work",
        CommitOptions::default(),
        None,
        cx,
    )
    .await
    .unwrap();

    assert_eq!(git(&main, &["rev-parse", "main"]), main_head);
    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert_eq!(
        git(&main, &["show", "feature:a.txt"]),
        BOTH_CHANGED.trim_end()
    );
}

#[gpui::test]
async fn a_terminal_commit_in_a_linked_worktree_updates_only_that_repository(
    cx: &mut TestAppContext,
) {
    let (_directory, main, linked) = repository_with_linked_worktree();
    let main_head = git(&main, &["rev-parse", "HEAD"]);
    let project = open_roots(&[&main, &linked], cx).await;
    let main_repository = repository_at(&project, &main, cx);
    let linked_repository = repository_at(&project, &linked, cx);

    let commit = commit_file(&linked, "linked.txt", "linked\n", "Linked");

    for _ in 0..200 {
        refresh_project(&project, cx).await;
        drain(&linked_repository, cx).await;
        if linked_repository.read_with(cx, |repository, _| head(repository)) == Some(commit.clone())
        {
            break;
        }
        cx.executor().timer(Duration::from_millis(50)).await;
    }
    assert_eq!(
        linked_repository.read_with(cx, |repository, _| head(repository)),
        Some(commit)
    );
    assert_eq!(
        main_repository.read_with(cx, |repository, _| head(repository)),
        Some(main_head)
    );
}

#[gpui::test]
async fn discarding_a_file_restores_it_and_leaves_other_changes(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    commit_file(&main, "b.txt", "b\n", "Second");
    write(&main, "a.txt", BOTH_CHANGED);
    write(&main, "b.txt", "kept\n");
    git(&main, &["add", "a.txt"]);
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| {
            repository.checkout_files("HEAD", vec![repo_path("a.txt")], cx)
        })
        .await
        .unwrap();

    assert_eq!(read(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert_eq!(index_contents(&main, "a.txt").as_deref(), Some(UNTOUCHED));
    assert_eq!(read(&main, "b.txt").as_deref(), Some("kept\n"));
}

#[gpui::test]
async fn a_forced_checkout_discards_edits_and_moves_to_the_branch(cx: &mut TestAppContext) {
    let (_directory, main, topic) = diverged_repository("topic version\n", "main\n");
    write(&main, "a.txt", "discarded\n");
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.checkout_force("topic".into())
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&main, &["rev-parse", "HEAD"]), topic);
    assert_eq!(read(&main, "a.txt").as_deref(), Some("topic version\n"));
    wait_until(&checkout, cx, "a clean topic", |repository| {
        current_branch(repository).as_deref() == Some("refs/heads/topic")
            && changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn changing_and_removing_the_upstream_updates_the_snapshot(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    let checkout = open(&setup.local, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.set_upstream("main".into(), None)
        })
        .await
        .unwrap()
        .unwrap();
    wait_until(&checkout, cx, "no upstream", |repository| {
        upstream(repository).is_none()
    })
    .await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.set_upstream("main".into(), Some("origin/main".into()))
        })
        .await
        .unwrap()
        .unwrap();
    wait_until(&checkout, cx, "the upstream again", |repository| {
        upstream(repository).as_deref() == Some("refs/remotes/origin/main")
    })
    .await;
}

#[gpui::test]
async fn deleting_a_remote_branch_removes_it_from_the_remote_and_the_list(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    git(&setup.local, &["push", "-q", "origin", "main:obsolete"]);
    let checkout = open(&setup.local, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.delete_remote_branch("origin".into(), "obsolete".into(), delegate, cx)
        })
        .await
        .unwrap()
        .unwrap();

    assert!(
        !git_output(&setup.remote, &["rev-parse", "--verify", "obsolete"])
            .status
            .success()
    );
    wait_until(&checkout, cx, "the unlisted branch", |repository| {
        !lists_ref(repository, "refs/remotes/origin/obsolete")
    })
    .await;
}

#[gpui::test]
async fn fast_forwarding_another_branch_leaves_the_checkout_alone(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    git(&setup.local, &["switch", "-q", "-c", "work"]);
    let work = git(&setup.local, &["rev-parse", "HEAD"]);
    let remote_tip = publish_from_other(&setup, "remote.txt", "remote\n");
    let checkout = open(&setup.local, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.fast_forward_branch(
                "origin".into(),
                "main".into(),
                "main".into(),
                delegate,
                cx,
            )
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&setup.local, &["rev-parse", "main"]), remote_tip);
    assert_eq!(git(&setup.local, &["rev-parse", "HEAD"]), work);
    assert_eq!(read(&setup.local, "remote.txt"), None);
}

#[gpui::test]
async fn pushing_and_deleting_a_remote_tag_changes_the_remote(cx: &mut TestAppContext) {
    let setup = repository_with_remote();
    git(&setup.local, &["tag", "v1"]);
    let tagged = git(&setup.local, &["rev-parse", "v1"]);
    let checkout = open(&setup.local, cx).await;

    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.push_tag("origin".into(), "v1".into(), delegate, cx)
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(git(&setup.remote, &["rev-parse", "v1"]), tagged);

    checkout
        .repository
        .update(cx, |repository, cx| {
            let delegate = askpass(cx);
            repository.delete_remote_tag("origin".into(), "v1".into(), tagged.clone(), delegate)
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(git(&setup.remote, &["tag"]), "");
    assert_eq!(git(&setup.local, &["tag"]), "v1");
}

#[gpui::test]
async fn excluding_a_path_keeps_it_out_of_the_statuses(cx: &mut TestAppContext) {
    let (_directory, _root, main) = local_repository();
    write(&main, "scratch.log", "noise\n");
    let checkout = open(&main, cx).await;

    checkout
        .repository
        .update(cx, |repository, _| {
            repository.add_path_to_git_info_exclude(&repo_path("scratch.log"), false)
        })
        .await
        .unwrap()
        .unwrap();

    git(&main, &["check-ignore", "-q", "scratch.log"]);
    assert_eq!(read(&main, ".gitignore"), None);
    wait_until(&checkout, cx, "no untracked file", |repository| {
        changed_paths(repository).is_empty()
    })
    .await;
}

#[gpui::test]
async fn the_main_checkout_cannot_switch_to_a_branch_held_by_a_linked_worktree(
    cx: &mut TestAppContext,
) {
    let (_directory, main, _linked) = repository_with_linked_worktree();
    let checkout = open(&main, cx).await;

    let refused = change_branch(&checkout, "feature", cx).await;

    assert!(refused.is_err());
    assert_eq!(git(&main, &["symbolic-ref", "HEAD"]), "refs/heads/main");
}

fn write_file_bytes(directory: &Path, path: &str, contents: &[u8]) {
    let path = directory.join(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent directory should be created");
    }
    std::fs::write(&path, contents).expect("file should be written");
}

fn decode_and_normalize(bytes: Vec<u8>) -> Option<String> {
    let decoded = decode_text(bytes).ok()?;
    let mut text = decoded.text;
    text::LineEnding::normalize(&mut text);
    Some(text)
}

fn cat_file_filters(directory: &Path, revision: &str) -> Option<Vec<u8>> {
    let output = git_output(directory, &["cat-file", "--filters", revision]);
    output.status.success().then_some(output.stdout)
}

struct GitTexts {
    head: Option<String>,
    index: Option<String>,
    disk: String,
}

fn git_texts_for_path(directory: &Path, path: &str) -> Option<GitTexts> {
    let head = match cat_file_filters(directory, &format!("HEAD:{}", path)) {
        Some(bytes) => Some(decode_and_normalize(bytes)?),
        None => None,
    };
    let index = match cat_file_filters(directory, &format!(":{}", path)) {
        Some(bytes) => Some(decode_and_normalize(bytes)?),
        None => None,
    };
    let disk = match std::fs::read(directory.join(path)) {
        Ok(bytes) => decode_and_normalize(bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => panic!("failed to read {path}: {error}"),
    };
    Some(GitTexts { head, index, disk })
}

fn head_reference(directory: &Path) -> String {
    let output = git_output(directory, &["rev-parse", "--verify", "HEAD"]);
    if output.status.success() {
        return String::from_utf8(output.stdout)
            .expect("head sha is utf-8")
            .trim()
            .to_string();
    }
    let output = git_output(directory, &["hash-object", "-t", "tree", "--stdin"]);
    assert!(
        output.status.success(),
        "hash-object failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("empty tree sha is utf-8")
        .trim()
        .to_string()
}

fn git_numstat(directory: &Path, arguments: &[&str]) -> BTreeMap<String, Option<DiffStat>> {
    let output = git_output(directory, arguments);
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut entries = BTreeMap::new();
    for record in output.stdout.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let mut fields = record.splitn(3, |byte| *byte == b'\t');
        let added = fields.next().expect("added field");
        let deleted = fields.next().expect("deleted field");
        let path_bytes = fields.next().expect("path field");
        let path = std::str::from_utf8(path_bytes)
            .expect("numstat path is utf-8")
            .to_string();
        let stat = if added == b"-" && deleted == b"-" {
            None
        } else {
            let added = std::str::from_utf8(added)
                .expect("added field is utf-8")
                .parse::<u32>()
                .expect("added field is a number");
            let deleted = std::str::from_utf8(deleted)
                .expect("deleted field is utf-8")
                .parse::<u32>()
                .expect("deleted field is a number");
            Some(DiffStat { added, deleted })
        };
        entries.insert(path, stat);
    }
    entries
}

fn numeric_stats(entries: &BTreeMap<String, Option<DiffStat>>) -> BTreeMap<String, DiffStat> {
    entries
        .iter()
        .filter_map(|(path, stat)| stat.map(|stat| (path.clone(), stat)))
        .collect()
}

fn status_code_from_byte(byte: u8) -> StatusCode {
    match byte {
        b' ' | b'.' => StatusCode::Unmodified,
        b'M' => StatusCode::Modified,
        b'T' => StatusCode::TypeChanged,
        b'A' => StatusCode::Added,
        b'D' => StatusCode::Deleted,
        b'R' => StatusCode::Renamed,
        b'C' => StatusCode::Copied,
        other => panic!("unexpected git status byte {}", other as char),
    }
}

fn insert_reference_status(
    statuses: &mut BTreeMap<String, FileStatus>,
    path: String,
    status: FileStatus,
) {
    const DELETED_IN_INDEX: FileStatus = FileStatus::index(StatusCode::Deleted);
    let deleted_in_index_and_added_in_worktree = FileStatus::Tracked(TrackedStatus {
        index_status: StatusCode::Deleted,
        worktree_status: StatusCode::Added,
    });
    match statuses.get_mut(&path) {
        None => {
            statuses.insert(path, status);
        }
        Some(existing) => {
            if *existing == DELETED_IN_INDEX && status == FileStatus::Untracked {
                *existing = deleted_in_index_and_added_in_worktree;
            } else if *existing == FileStatus::Untracked && status == DELETED_IN_INDEX {
                *existing = deleted_in_index_and_added_in_worktree;
            } else if *existing != status {
                panic!("unexpected duplicate git status for {path}: {existing:?} and {status:?}");
            }
        }
    }
}

fn reference_statuses(directory: &Path) -> BTreeMap<String, FileStatus> {
    let output = git_output(
        directory,
        &["status", "--porcelain=v2", "-z", "--untracked-files=all"],
    );
    assert!(
        output.status.success(),
        "git status failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut statuses = BTreeMap::new();
    let mut records = output.stdout.split(|byte| *byte == 0);
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        let record = std::str::from_utf8(record).expect("git status record is utf-8");
        if let Some(rest) = record.strip_prefix("1 ") {
            let mut fields = rest.splitn(8, ' ');
            let xy = fields.next().expect("status field");
            let skipped = fields.by_ref().take(6).count();
            assert_eq!(skipped, 6);
            let path = fields.next().expect("path field");
            let bytes = xy.as_bytes();
            let status = FileStatus::Tracked(TrackedStatus {
                index_status: status_code_from_byte(bytes[0]),
                worktree_status: status_code_from_byte(bytes[1]),
            });
            insert_reference_status(&mut statuses, path.to_string(), status);
        } else if let Some(rest) = record.strip_prefix("2 ") {
            let mut fields = rest.splitn(9, ' ');
            let xy = fields.next().expect("status field");
            let skipped = fields.by_ref().take(7).count();
            assert_eq!(skipped, 7);
            let new_path = fields.next().expect("path field");
            let old_record = records.next().expect("rename source path");
            let old_path = std::str::from_utf8(old_record).expect("rename path is utf-8");
            let bytes = xy.as_bytes();
            let index_byte = bytes[0];
            let worktree_byte = bytes[1];
            if index_byte == b'R' {
                insert_reference_status(
                    &mut statuses,
                    old_path.to_string(),
                    FileStatus::Tracked(TrackedStatus {
                        index_status: StatusCode::Deleted,
                        worktree_status: StatusCode::Unmodified,
                    }),
                );
            }
            let new_index_status = match index_byte {
                b'R' | b'C' => StatusCode::Added,
                other => status_code_from_byte(other),
            };
            insert_reference_status(
                &mut statuses,
                new_path.to_string(),
                FileStatus::Tracked(TrackedStatus {
                    index_status: new_index_status,
                    worktree_status: status_code_from_byte(worktree_byte),
                }),
            );
        } else if let Some(path) = record.strip_prefix("? ") {
            if !path.ends_with('/') {
                insert_reference_status(&mut statuses, path.to_string(), FileStatus::Untracked);
            }
        } else if record.starts_with("! ") || record.starts_with("# ") {
            continue;
        } else {
            panic!("unexpected git status record: {record:?}");
        }
    }
    statuses
}

fn record_map_differences<T: PartialEq + std::fmt::Debug>(
    label: &str,
    expected: &BTreeMap<String, T>,
    actual: &BTreeMap<String, T>,
    mismatches: &mut Vec<String>,
) {
    let paths: BTreeSet<&String> = expected.keys().chain(actual.keys()).collect();
    for path in paths {
        if expected.get(path) != actual.get(path) {
            mismatches.push(format!(
                "{label} {path}: git={:?}, flint={:?}",
                expected.get(path),
                actual.get(path)
            ));
        }
    }
}

fn flint_statuses(
    repository: &Entity<Repository>,
    cx: &mut TestAppContext,
) -> BTreeMap<String, FileStatus> {
    repository.read_with(cx, |repository, _| {
        repository
            .cached_status()
            .map(|entry| (entry.repo_path.as_unix_str().to_string(), entry.status))
            .collect()
    })
}

fn status_mismatches(
    repository: &Entity<Repository>,
    directory: &Path,
    cx: &mut TestAppContext,
) -> Vec<String> {
    let expected = reference_statuses(directory);
    let actual = flint_statuses(repository, cx);
    let mut mismatches = Vec::new();
    record_map_differences("status", &expected, &actual, &mut mismatches);
    mismatches
}

fn apply_diff_hunks(diff: &BufferDiffSnapshot) -> String {
    let base = diff.base_text_string().unwrap_or_default();
    let buffer = diff.buffer_snapshot();
    let mut result = String::new();
    let mut cursor = 0;
    for hunk in diff.hunks(buffer) {
        result.push_str(&base[cursor..hunk.diff_base_byte_range.start]);
        let range = hunk.buffer_range.to_offset(buffer);
        result.push_str(&buffer.text_for_range(range).collect::<String>());
        cursor = hunk.diff_base_byte_range.end;
    }
    result.push_str(&base[cursor..]);
    result
}

fn diff_snapshot_mismatches(
    label: &str,
    snapshot: &BufferDiffSnapshot,
    expected_base: &Option<String>,
    disk: &str,
) -> Vec<String> {
    let mut mismatches = Vec::new();
    if snapshot.base_text_exists() != expected_base.is_some() {
        mismatches.push(format!(
            "{label} base exists: git={}, flint={}",
            expected_base.is_some(),
            snapshot.base_text_exists()
        ));
    }
    let actual_base = snapshot.base_text_string();
    if &actual_base != expected_base {
        mismatches.push(format!(
            "{label} base text: git={expected_base:?}, flint={actual_base:?}"
        ));
    }
    let applied = apply_diff_hunks(snapshot);
    if applied != disk {
        mismatches.push(format!(
            "{label} hunks applied to base: git disk={disk:?}, flint={applied:?}"
        ));
    }
    mismatches
}

fn open_diffs_mismatches(
    texts: &GitTexts,
    uncommitted: &Entity<BufferDiff>,
    unstaged: &Entity<BufferDiff>,
    cx: &mut TestAppContext,
) -> Vec<String> {
    let mut mismatches = Vec::new();
    let uncommitted_snapshot = uncommitted.read_with(cx, |diff, cx| diff.snapshot(cx));
    mismatches.extend(diff_snapshot_mismatches(
        "uncommitted",
        &uncommitted_snapshot,
        &texts.head,
        &texts.disk,
    ));
    let unstaged_snapshot = unstaged.read_with(cx, |diff, cx| diff.snapshot(cx));
    mismatches.extend(diff_snapshot_mismatches(
        "unstaged",
        &unstaged_snapshot,
        &texts.index,
        &texts.disk,
    ));
    mismatches
}

async fn compare_repository_against_git(
    project: &Entity<Project>,
    repository: &Entity<Repository>,
    work_dir: &Path,
    cx: &mut TestAppContext,
) -> Vec<String> {
    let expected_statuses = reference_statuses(work_dir);
    let flint_statuses = flint_statuses(repository, cx);
    let mut mismatches = Vec::new();
    record_map_differences(
        "status",
        &expected_statuses,
        &flint_statuses,
        &mut mismatches,
    );

    let head = head_reference(work_dir);
    let expected_head_to_worktree = numeric_stats(&git_numstat(
        work_dir,
        &["diff", "--numstat", "--no-renames", "-z", &head],
    ));
    let expected_head_to_index = numeric_stats(&git_numstat(
        work_dir,
        &["diff", "--numstat", "--no-renames", "--cached", "-z", &head],
    ));
    let expected_index_to_worktree = numeric_stats(&git_numstat(
        work_dir,
        &["diff", "--numstat", "--no-renames", "-z"],
    ));

    let (flint_head_to_worktree, flint_head_to_index, flint_index_to_worktree) = repository
        .read_with(cx, |repository, _| {
            let mut head_to_worktree = BTreeMap::new();
            let mut head_to_index = BTreeMap::new();
            let mut index_to_worktree = BTreeMap::new();
            for entry in repository.cached_status() {
                let path = entry.repo_path.as_unix_str().to_string();
                if let Some(stat) = entry.diff_stat {
                    head_to_worktree.insert(path.clone(), stat);
                }
                if let Some(stat) = entry.staged_diff_stat {
                    head_to_index.insert(path.clone(), stat);
                }
                if let Some(stat) = entry.unstaged_diff_stat {
                    index_to_worktree.insert(path, stat);
                }
            }
            (head_to_worktree, head_to_index, index_to_worktree)
        });

    record_map_differences(
        "diff stat HEAD..worktree",
        &expected_head_to_worktree,
        &flint_head_to_worktree,
        &mut mismatches,
    );
    record_map_differences(
        "diff stat HEAD..index",
        &expected_head_to_index,
        &flint_head_to_index,
        &mut mismatches,
    );
    record_map_differences(
        "diff stat index..worktree",
        &expected_index_to_worktree,
        &flint_index_to_worktree,
        &mut mismatches,
    );

    let paths: BTreeSet<String> = expected_statuses
        .keys()
        .chain(flint_statuses.keys())
        .cloned()
        .collect();
    for path in paths {
        let absolute = work_dir.join(&path);
        if let Ok(metadata) = std::fs::symlink_metadata(&absolute) {
            if metadata.file_type().is_symlink() || metadata.is_dir() {
                continue;
            }
        }
        let Some(texts) = git_texts_for_path(work_dir, &path) else {
            continue;
        };
        let buffer = match project
            .update(cx, |project, cx| {
                project.open_local_buffer(absolute.clone(), cx)
            })
            .await
        {
            Ok(buffer) => buffer,
            Err(error) => {
                mismatches.push(format!("{path}: opening buffer failed: {error:#}"));
                continue;
            }
        };
        let uncommitted = match project
            .update(cx, |project, cx| {
                project.open_uncommitted_diff(buffer.clone(), cx)
            })
            .await
        {
            Ok(diff) => diff,
            Err(error) => {
                mismatches.push(format!(
                    "{path}: opening uncommitted diff failed: {error:#}"
                ));
                continue;
            }
        };
        let unstaged = match project
            .update(cx, |project, cx| {
                project.open_unstaged_diff(buffer.clone(), cx)
            })
            .await
        {
            Ok(diff) => diff,
            Err(error) => {
                mismatches.push(format!("{path}: opening unstaged diff failed: {error:#}"));
                continue;
            }
        };
        let buffer_text = buffer.read_with(cx, |buffer, _| buffer.text());
        if buffer_text != texts.disk {
            mismatches.push(format!(
                "{path}: buffer text={buffer_text:?}, disk={:?}",
                texts.disk
            ));
        }
        for message in open_diffs_mismatches(&texts, &uncommitted, &unstaged, cx) {
            mismatches.push(format!("{path}: {message}"));
        }
    }
    mismatches
}

fn utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

async fn settle_external_change(
    project: &Entity<Project>,
    tree: &Entity<Worktree>,
    cx: &mut TestAppContext,
) {
    tree.flush_fs_events(cx).await;
    tree.flush_fs_events_in_root_git_repository(cx).await;
    cx.executor().run_until_parked();
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.executor().run_until_parked();
}

async fn repository_after_scan(
    project: &Entity<Project>,
    work_directory: &Path,
    cx: &mut TestAppContext,
) -> Entity<Repository> {
    for _ in 0..20 {
        refresh_project(project, cx).await;
        cx.executor().run_until_parked();
        let found = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref() == work_directory
                })
                .cloned()
        });
        if let Some(repository) = found {
            return repository;
        }
    }
    repository_at(project, work_directory, cx)
}

async fn check_open_diffs_after(
    _project: &Entity<Project>,
    repository: &Entity<Repository>,
    buffer: &Entity<Buffer>,
    uncommitted: &Entity<BufferDiff>,
    unstaged: &Entity<BufferDiff>,
    work_dir: &Path,
    path: &str,
    step: &str,
    mismatches: &mut Vec<String>,
    cx: &mut TestAppContext,
) {
    for message in status_mismatches(repository, work_dir, cx) {
        mismatches.push(format!("{step}: {message}"));
    }
    let Some(texts) = git_texts_for_path(work_dir, path) else {
        mismatches.push(format!("{step}: {path} is not text"));
        return;
    };
    let buffer_text = buffer.read_with(cx, |buffer, _| buffer.text());
    if buffer_text != texts.disk {
        mismatches.push(format!(
            "{step}: buffer text={buffer_text:?}, disk={:?}",
            texts.disk
        ));
    }
    for message in open_diffs_mismatches(&texts, uncommitted, unstaged, cx) {
        mismatches.push(format!("{step}: {message}"));
    }
}

#[gpui::test]
#[cfg(unix)]
async fn working_tree_state_matches_git_and_open_diffs_match_disk(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    crate::init_test(cx);
    cx.executor().allow_parking();
    let (_main_directory, root) = temporary_root();
    let main = root.join("main");
    init_repository(&main);

    for (key, value) in [
        ("filter.swap.clean", "sed s/checkout/stored/"),
        ("filter.swap.smudge", "sed s/stored/checkout/"),
        ("diff.textconv.textconv", "cat"),
        ("diff.algorithm", "histogram"),
        ("color.ui", "always"),
        ("color.diff", "always"),
        ("core.quotePath", "true"),
        ("diff.noprefix", "true"),
        ("diff.external", "false"),
    ] {
        git(&main, &["config", key, value]);
    }

    write_file_bytes(
        &main,
        ".gitattributes",
        b"*.eol text eol=crlf\n*.u16 working-tree-encoding=UTF-16\nfiltered.txt filter=swap\ntextconv.txt diff=textconv\n",
    );
    write_file_bytes(&main, "modified.txt", b"one\ntwo\nthree\n");
    write_file_bytes(&main, "staged.txt", b"one\ntwo\nthree\n");
    write_file_bytes(&main, "staged_then_modified.txt", b"one\ntwo\nthree\n");
    write_file_bytes(&main, "deleted_in_worktree.txt", b"delete me\nline two\n");
    write_file_bytes(
        &main,
        "deleted_in_index.txt",
        b"remove from index\nline two\n",
    );
    write_file_bytes(
        &main,
        "deleted_only_in_index.txt",
        b"still on disk\nline two\n",
    );
    write_file_bytes(&main, "rename_old.txt", b"one\ntwo\n");
    write_file_bytes(&main, "noeol_before.txt", b"one\ntwo");
    write_file_bytes(&main, "noeol_after.txt", b"one\ntwo\n");
    write_file_bytes(&main, "noeol_both.txt", b"one\ntwo");
    write_file_bytes(&main, "empty_to_content.txt", b"");
    write_file_bytes(&main, "content_to_empty.txt", b"some\ncontent\n");
    write_file_bytes(&main, "crlf_file.txt", b"one\r\ntwo\r\n");
    write_file_bytes(&main, "eol_clean.eol", b"one\ntwo\n");
    write_file_bytes(&main, "eol_modified.eol", b"one\ntwo\n");
    write_file_bytes(&main, "bom.txt", b"\xef\xbb\xbfone\ntwo\n");
    write_file_bytes(&main, "text.u16", &utf16le_with_bom("one\ntwo\n"));
    write_file_bytes(&main, "filtered.txt", b"checkout\ntwo\n");
    write_file_bytes(&main, "textconv.txt", b"one\ntwo\n");
    write_file_bytes(&main, "binary.bin", b"\x00\x01\x02binary");
    write_file_bytes(&main, "executable.txt", b"executable\n");
    write_file_bytes(&main, "spaces \"quotes\" 'and' ж.txt", b"one\ntwo\n");
    write_file_bytes(&main, "target_one.txt", b"target one\n");
    write_file_bytes(&main, "target_two.txt", b"target two\n");
    std::os::unix::fs::symlink("target_one.txt", main.join("link"))
        .expect("symlink should be created");
    git(&main, &["add", "."]);
    git(&main, &["commit", "-q", "-m", "base"]);

    write_file_bytes(&main, "eol_clean.eol", b"one\r\ntwo\r\n");
    write_file_bytes(&main, "eol_modified.eol", b"one\r\nTWO\r\n");
    write_file_bytes(&main, "crlf_file.txt", b"one\r\nTWO\r\n");
    write_file_bytes(&main, "bom.txt", b"\xef\xbb\xbfone\nTWO\n");
    write_file_bytes(&main, "text.u16", &utf16le_with_bom("one\nTWO\n"));
    write_file_bytes(&main, "filtered.txt", b"checkout\nTWO\n");
    write_file_bytes(&main, "textconv.txt", b"one\nTWO\n");
    write_file_bytes(&main, "binary.bin", b"\x00\x01\x02changed");
    write_file_bytes(&main, "modified.txt", b"one\nTWO\nthree\n");
    write_file_bytes(&main, "staged.txt", b"ONE\ntwo\nthree\n");
    git(&main, &["add", "staged.txt"]);
    write_file_bytes(&main, "staged_then_modified.txt", b"ONE\ntwo\nthree\n");
    git(&main, &["add", "staged_then_modified.txt"]);
    write_file_bytes(
        &main,
        "staged_then_modified.txt",
        b"ONE\nTWO\nthree\nfour\n",
    );
    write_file_bytes(&main, "added.txt", b"added\nline two\n");
    git(&main, &["add", "added.txt"]);
    write_file_bytes(&main, "untracked.txt", b"untracked\n");
    std::fs::remove_file(main.join("deleted_in_worktree.txt")).expect("file should be removed");
    git(&main, &["rm", "-q", "deleted_in_index.txt"]);
    git(
        &main,
        &["rm", "--cached", "-q", "deleted_only_in_index.txt"],
    );
    git(&main, &["mv", "rename_old.txt", "rename_new.txt"]);
    write_file_bytes(&main, "noeol_before.txt", b"one\ntwo\n");
    write_file_bytes(&main, "noeol_after.txt", b"one\ntwo");
    write_file_bytes(&main, "noeol_both.txt", b"one\nTWO");
    write_file_bytes(&main, "empty_to_content.txt", b"now\ncontent\n");
    write_file_bytes(&main, "content_to_empty.txt", b"");
    write_file_bytes(&main, "spaces \"quotes\" 'and' ж.txt", b"one\nTWO\n");
    let executable = main.join("executable.txt");
    let mut permissions = std::fs::metadata(&executable)
        .expect("executable metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&executable, permissions).expect("executable bit should be set");
    std::fs::remove_file(main.join("link")).expect("old symlink should be removed");
    std::os::unix::fs::symlink("target_two.txt", main.join("link"))
        .expect("symlink should be retargeted");

    let nested = main.join("vendor").join("nested");
    std::fs::create_dir_all(&nested).expect("nested repository directory should be created");
    init_repository(&nested);
    commit_file(&nested, "lib.txt", "nested base\n", "nested base");
    write_file_bytes(&nested, "lib.txt", b"nested changed\n");

    let checkout = open_trusted(&main, cx).await;
    refresh_project(&checkout.project, cx).await;
    cx.executor().run_until_parked();
    let main_repository = repository_after_scan(&checkout.project, &main, cx).await;
    let nested_repository = repository_after_scan(&checkout.project, &nested, cx).await;
    let mut mismatches =
        compare_repository_against_git(&checkout.project, &main_repository, &main, cx).await;
    mismatches.extend(
        compare_repository_against_git(&checkout.project, &nested_repository, &nested, cx).await,
    );

    let (_unborn_directory, unborn_root) = temporary_root();
    let unborn = unborn_root.join("unborn");
    init_repository(&unborn);
    write_file_bytes(&unborn, "staged.txt", b"staged\ncontent\n");
    git(&unborn, &["add", "staged.txt"]);
    write_file_bytes(&unborn, "staged_then_modified.txt", b"staged version\n");
    git(&unborn, &["add", "staged_then_modified.txt"]);
    write_file_bytes(
        &unborn,
        "staged_then_modified.txt",
        b"worktree version\nmore\n",
    );
    write_file_bytes(&unborn, "untracked.txt", b"untracked\n");
    let (unborn_project, _unborn_tree, unborn_active_repository) =
        crate::open_real_git_project(&unborn, cx).await;
    let unborn_repository = repository_after_scan(&unborn_project, &unborn, cx).await;
    assert_eq!(unborn_active_repository, unborn_repository);
    mismatches.extend(
        compare_repository_against_git(&unborn_project, &unborn_repository, &unborn, cx).await,
    );

    if !mismatches.is_empty() {
        panic!("Flint disagrees with Git:\n{}", mismatches.join("\n"));
    }
}

#[gpui::test]
async fn open_diffs_settle_on_git_after_external_git_commands(cx: &mut TestAppContext) {
    crate::init_test(cx);
    cx.executor().allow_parking();
    let (_directory, _root, main) = local_repository();
    write(&main, "a.txt", FIRST_CHANGED);
    let checkout = open(&main, cx).await;
    let tree = checkout.project.read_with(cx, |project, cx| {
        project.worktrees(cx).next().expect("worktree should exist")
    });
    let buffer = open_buffer(&checkout, &main.join("a.txt"), cx).await;
    let uncommitted = checkout
        .project
        .update(cx, |project, cx| {
            project.open_uncommitted_diff(buffer.clone(), cx)
        })
        .await
        .expect("uncommitted diff should open");
    let unstaged = checkout
        .project
        .update(cx, |project, cx| {
            project.open_unstaged_diff(buffer.clone(), cx)
        })
        .await
        .expect("unstaged diff should open");
    cx.executor().run_until_parked();

    let mut mismatches = Vec::new();
    check_open_diffs_after(
        &checkout.project,
        &checkout.repository,
        &buffer,
        &uncommitted,
        &unstaged,
        &main,
        "a.txt",
        "initial",
        &mut mismatches,
        cx,
    )
    .await;

    git(&main, &["add", "a.txt"]);
    settle_external_change(&checkout.project, &tree, cx).await;
    check_open_diffs_after(
        &checkout.project,
        &checkout.repository,
        &buffer,
        &uncommitted,
        &unstaged,
        &main,
        "a.txt",
        "after git add",
        &mut mismatches,
        cx,
    )
    .await;

    git(&main, &["commit", "-q", "-m", "terminal commit"]);
    settle_external_change(&checkout.project, &tree, cx).await;
    check_open_diffs_after(
        &checkout.project,
        &checkout.repository,
        &buffer,
        &uncommitted,
        &unstaged,
        &main,
        "a.txt",
        "after git commit",
        &mut mismatches,
        cx,
    )
    .await;

    write(&main, "a.txt", BOTH_CHANGED);
    settle_external_change(&checkout.project, &tree, cx).await;
    check_open_diffs_after(
        &checkout.project,
        &checkout.repository,
        &buffer,
        &uncommitted,
        &unstaged,
        &main,
        "a.txt",
        "after external write",
        &mut mismatches,
        cx,
    )
    .await;

    git(&main, &["checkout", "--", "a.txt"]);
    settle_external_change(&checkout.project, &tree, cx).await;
    check_open_diffs_after(
        &checkout.project,
        &checkout.repository,
        &buffer,
        &uncommitted,
        &unstaged,
        &main,
        "a.txt",
        "after git checkout",
        &mut mismatches,
        cx,
    )
    .await;

    git(&main, &["reset", "--mixed", "HEAD~1"]);
    settle_external_change(&checkout.project, &tree, cx).await;
    check_open_diffs_after(
        &checkout.project,
        &checkout.repository,
        &buffer,
        &uncommitted,
        &unstaged,
        &main,
        "a.txt",
        "after git reset",
        &mut mismatches,
        cx,
    )
    .await;

    if !mismatches.is_empty() {
        panic!("Flint disagrees with Git:\n{}", mismatches.join("\n"));
    }
}

#[gpui::test]
async fn an_edit_of_more_files_than_fit_on_a_command_line_updates_their_status(
    cx: &mut TestAppContext,
) {
    const FILE_COUNT: usize = 3_000;

    let (_directory, root) = temporary_root();
    let main = root.join("main");
    init_repository(&main);
    let folder = ('a'..='h')
        .map(|name| name.to_string().repeat(120))
        .collect::<Vec<_>>()
        .join("/");
    std::fs::create_dir_all(main.join(&folder)).unwrap();
    let files = (0..FILE_COUNT)
        .map(|index| format!("{folder}/{index}.txt"))
        .collect::<Vec<_>>();
    for file in &files {
        write(&main, file, "before\n");
    }
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "Initial commit"]);
    let checkout = open(&main, cx).await;
    checkout.repository.read_with(cx, |repository, _| {
        assert_eq!(changed_paths(repository), Vec::<String>::new());
    });

    for file in &files {
        write(&main, file, "changed\nby a formatter\n");
    }
    for _ in 0..20 {
        refresh_project(&checkout.project, cx).await;
        drain(&checkout.repository, cx).await;
    }

    checkout.repository.read_with(cx, |repository, _| {
        assert_eq!(repository.cached_status().count(), FILE_COUNT);
        assert_eq!(
            repository.diff_stat_for_path(&repo_path(&files[FILE_COUNT - 1])),
            Some(DiffStat {
                added: 2,
                deleted: 1,
            })
        );
    });

    for file in &files[1..] {
        write(&main, file, "before\n");
    }
    wait_until(
        &checkout,
        cx,
        "the files changed back are no longer listed",
        |repository| changed_paths(repository) == [files[0].clone()],
    )
    .await;
}

#[gpui::test]
async fn changed_files_with_unusual_names_are_listed_in_updates_of_any_size(
    cx: &mut TestAppContext,
) {
    let (_directory, _root, main) = local_repository();
    let mut names = [
        "two words.txt",
        "файл.txt",
        "star*.txt",
        "[ab].txt",
        "a.txt",
    ]
    .map(str::to_string)
    .to_vec();
    for name in &names {
        write(&main, name, UNTOUCHED);
    }
    for index in 0..200 {
        write(&main, &format!("{index}.txt"), UNTOUCHED);
    }
    // Two of the names above match these if Git reads them as patterns.
    write(&main, "starred.txt", UNTOUCHED);
    write(&main, "b.txt", UNTOUCHED);
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "Files"]);
    let checkout = open(&main, cx).await;

    let expect = async |names: &[String], cx: &mut TestAppContext| {
        let mut expected = names.to_vec();
        expected.sort();
        wait_until(&checkout, cx, "the changed files", |repository| {
            let mut changed = changed_paths(repository);
            changed.sort();
            changed == expected
        })
        .await;
    };
    for name in &names {
        write(&main, name, FIRST_CHANGED);
    }
    expect(&names, cx).await;
    for name in &names {
        write(&main, name, UNTOUCHED);
    }
    expect(&[], cx).await;

    names.extend((0..200).map(|index| format!("{index}.txt")));
    for name in &names {
        write(&main, name, FIRST_CHANGED);
    }
    expect(&names, cx).await;
}
