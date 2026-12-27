//! What someone else does with Git, as an agent or a terminal does, shows in the open project.
#![allow(clippy::disallowed_methods)]

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    time::Duration,
};

use git::{repository::repo_path, status::FileStatus};
use gpui::{Entity, TestAppContext};
use project::{
    Project,
    git_store::{Repository, RepositoryEvent, RepositorySnapshot},
};
use tempfile::TempDir;
use worktree::Worktree;

use crate::remote_reset::open_real_git_project;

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
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn text(path: &Path) -> &str {
    path.to_str().expect("temporary paths are unicode")
}

/// A clone with two commits, a worktree beside it and the repository it was cloned from.
struct Checkouts {
    _directory: TempDir,
    origin: PathBuf,
    main: PathBuf,
    linked: PathBuf,
}

impl Checkouts {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory
            .path()
            .canonicalize()
            .expect("the directory exists");
        let (origin, main, linked) = (root.join("origin"), root.join("main"), root.join("linked"));
        std::fs::create_dir(&origin).expect("the folder is made");
        git(&origin, &["init", "-b", "main"]);
        for content in ["one\n", "two\n"] {
            std::fs::write(origin.join("a.txt"), content).expect("the file is written");
            git(&origin, &["add", "a.txt"]);
            git(&origin, &["commit", "-m", content.trim()]);
        }
        git(&root, &["clone", text(&origin), "main"]);
        git(&main, &["worktree", "add", "-b", "linked", text(&linked)]);
        Self {
            _directory: directory,
            origin,
            main,
            linked,
        }
    }
}

struct OpenProject {
    _project: Entity<Project>,
    _tree: Entity<Worktree>,
    repository: Entity<Repository>,
}

impl OpenProject {
    async fn new(folder: &Path, cx: &mut TestAppContext) -> Self {
        crate::init_test(cx);
        cx.executor().allow_parking();
        let (project, tree, repository) = open_real_git_project(folder, cx).await;
        Self {
            _project: project,
            _tree: tree,
            repository,
        }
    }

    /// Waits in real time too, which the events of the file system take.
    async fn wait(
        &self,
        expectation: &str,
        cx: &mut TestAppContext,
        done: impl Fn(&RepositorySnapshot) -> bool,
    ) {
        for _ in 0..1000 {
            cx.run_until_parked();
            if self
                .repository
                .read_with(cx, |repository, _| done(&repository.snapshot()))
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
            cx.executor().timer(Duration::from_millis(10)).await;
        }
        panic!("never shown: {expectation}");
    }

    async fn wait_for_branch(&self, ref_name: &str, is_listed: bool, cx: &mut TestAppContext) {
        let expectation = format!("{ref_name} is listed: {is_listed}");
        self.wait(&expectation, cx, |snapshot| {
            snapshot
                .branch_list
                .iter()
                .any(|branch| branch.ref_name.as_ref() == ref_name)
                == is_listed
        })
        .await;
    }
}

async fn a_commit_taken_back_shows(folder: &Path, take_back: &[&str], cx: &mut TestAppContext) {
    let open = OpenProject::new(folder, cx).await;
    let before = git(folder, &["rev-parse", "HEAD~1"]);

    git(folder, take_back);

    open.wait("the first commit is the last one", cx, |snapshot| {
        snapshot
            .head_commit
            .as_ref()
            .is_some_and(|commit| commit.sha.as_ref() == before)
    })
    .await;
    open.wait("the file is changed again", cx, |snapshot| {
        snapshot
            .status_for_path(&repo_path("a.txt"))
            .is_some_and(|entry| matches!(entry.status, FileStatus::Tracked(_)))
    })
    .await;
}

const SOFT_RESET: [&str; 3] = ["reset", "--soft", "HEAD~1"];
const REF_UPDATE: [&str; 3] = ["update-ref", "HEAD", "HEAD~1"];

#[gpui::test]
async fn external_git_soft_reset_shows(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    a_commit_taken_back_shows(&checkouts.main, &SOFT_RESET, cx).await;
}

#[gpui::test]
async fn external_git_soft_reset_shows_in_a_linked_worktree(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    a_commit_taken_back_shows(&checkouts.linked, &SOFT_RESET, cx).await;
}

#[gpui::test]
async fn external_git_ref_update_shows(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    a_commit_taken_back_shows(&checkouts.main, &REF_UPDATE, cx).await;
}

#[gpui::test]
async fn external_git_ref_update_shows_in_a_linked_worktree(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    a_commit_taken_back_shows(&checkouts.linked, &REF_UPDATE, cx).await;
}

async fn branches_and_tags_show(folder: &Path, cx: &mut TestAppContext) {
    let open = OpenProject::new(folder, cx).await;
    // A slash makes a folder in `refs/heads`.
    git(folder, &["branch", "topic/one"]);
    open.wait_for_branch("refs/heads/topic/one", true, cx).await;
    git(folder, &["branch", "topic/two"]);
    open.wait_for_branch("refs/heads/topic/two", true, cx).await;
    git(folder, &["branch", "-m", "topic/two", "renamed"]);
    open.wait_for_branch("refs/heads/renamed", true, cx).await;
    open.wait_for_branch("refs/heads/topic/two", false, cx)
        .await;
    git(folder, &["pack-refs", "--all"]);
    git(folder, &["branch", "-D", "topic/one"]);
    open.wait_for_branch("refs/heads/topic/one", false, cx)
        .await;

    // Tags are read where they are shown, when this event asks for it.
    let ref_list_changes = Rc::new(Cell::new(0));
    let _subscription = cx.update(|cx| {
        let ref_list_changes = ref_list_changes.clone();
        cx.subscribe(&open.repository, move |_, event: &RepositoryEvent, _| {
            if matches!(event, RepositoryEvent::BranchListChanged) {
                ref_list_changes.set(ref_list_changes.get() + 1);
            }
        })
    });
    for tag in [["tag", "v1"].as_slice(), &["tag", "-d", "v1"]] {
        let before = ref_list_changes.get();
        git(folder, tag);
        open.wait(&format!("{tag:?}"), cx, |_| ref_list_changes.get() > before)
            .await;
    }
}

#[gpui::test]
async fn external_git_branches_and_tags_show(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    branches_and_tags_show(&checkouts.main, cx).await;
}

#[gpui::test]
async fn external_git_branches_and_tags_show_in_a_linked_worktree(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    branches_and_tags_show(&checkouts.linked, cx).await;
}

async fn a_fetch_shows(folder: &Path, checkouts: &Checkouts, cx: &mut TestAppContext) {
    let open = OpenProject::new(folder, cx).await;
    git(&checkouts.origin, &["branch", "published"]);
    git(folder, &["fetch", "origin"]);
    open.wait_for_branch("refs/remotes/origin/published", true, cx)
        .await;

    git(
        &checkouts.origin,
        &["commit", "--allow-empty", "-m", "three"],
    );
    let new_tip = git(&checkouts.origin, &["rev-parse", "main"]);
    git(folder, &["fetch", "origin"]);
    open.wait("the new commit of origin/main", cx, |snapshot| {
        snapshot.branch_list.iter().any(|branch| {
            branch.ref_name.as_ref() == "refs/remotes/origin/main"
                && branch
                    .most_recent_commit
                    .as_ref()
                    .is_some_and(|commit| commit.sha.as_ref() == new_tip)
        })
    })
    .await;

    // A new remote has a folder of its own in `refs/remotes`.
    git(folder, &["remote", "add", "other", text(&checkouts.origin)]);
    git(folder, &["fetch", "other"]);
    open.wait_for_branch("refs/remotes/other/published", true, cx)
        .await;
}

#[gpui::test]
async fn external_git_fetch_shows(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    a_fetch_shows(&checkouts.main, &checkouts, cx).await;
}

#[gpui::test]
async fn external_git_fetch_shows_in_a_linked_worktree(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    a_fetch_shows(&checkouts.linked, &checkouts, cx).await;
}

/// Works in `folder` on worktrees other than its own.
async fn worktrees_show(folder: &Path, other: &Path, cx: &mut TestAppContext) {
    let open = OpenProject::new(folder, cx).await;
    let is_on = |snapshot: &RepositorySnapshot, path: &Path, branch: Option<&str>| {
        snapshot
            .linked_worktrees
            .iter()
            .any(|worktree| worktree.path == path && worktree.branch_name() == branch)
    };
    git(other, &["checkout", "-b", "moved"]);
    open.wait("the branch of the other worktree", cx, |snapshot| {
        is_on(snapshot, other, Some("moved"))
    })
    .await;

    let added = folder.with_file_name("added");
    // Without a branch nothing in `refs` changes.
    git(folder, &["worktree", "add", "--detach", text(&added)]);
    open.wait("the added worktree", cx, |snapshot| {
        is_on(snapshot, &added, None)
    })
    .await;
    git(&added, &["checkout", "-b", "in-added"]);
    open.wait("the branch of the added worktree", cx, |snapshot| {
        is_on(snapshot, &added, Some("in-added"))
    })
    .await;
    git(&added, &["checkout", "--detach"]);
    open.wait("the detached HEAD of the added worktree", cx, |snapshot| {
        is_on(snapshot, &added, None)
    })
    .await;
    git(folder, &["worktree", "remove", text(&added)]);
    open.wait("the added worktree is gone", cx, |snapshot| {
        snapshot
            .linked_worktrees
            .iter()
            .all(|worktree| worktree.path != added)
    })
    .await;
}

#[gpui::test]
async fn external_git_worktrees_show(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    worktrees_show(&checkouts.main, &checkouts.linked, cx).await;
}

#[gpui::test]
async fn external_git_worktrees_show_in_a_linked_worktree(cx: &mut TestAppContext) {
    let checkouts = Checkouts::new();
    worktrees_show(&checkouts.linked, &checkouts.main, cx).await;
}
