#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3098 lines")
)]
mod contract_tests;

use super::*;
use crate::status::DiffStat;
use gpui::TestAppContext;
use std::fs;
use tempfile::TempDir;

struct Sandbox {
    root: PathBuf,
    _directory: TempDir,
}

impl Sandbox {
    fn new(cx: &TestAppContext) -> Self {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().unwrap();
        Self {
            root: fs::canonicalize(directory.path()).unwrap(),
            _directory: directory,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn repository(&self) -> PathBuf {
        let path = self.path("repository");
        init_repository(&path);
        path
    }

    fn remotes(&self) -> Remotes {
        let seed = self.path("seed");
        init_repository(&seed);
        git(&self.root, &["clone", "--bare", "seed", "remote.git"]);
        git(&self.root, &["clone", "remote.git", "local"]);
        git(&self.root, &["clone", "remote.git", "teammate"]);
        configure_test_repository(
            &self.path("remote.git"),
            "Test Committer",
            "committer@example.com",
        );
        configure_test_repository(
            &self.path("local").join(".git"),
            "Test Committer",
            "committer@example.com",
        );
        configure_test_repository(
            &self.path("teammate").join(".git"),
            "Test Committer",
            "committer@example.com",
        );
        Remotes {
            remote: self.path("remote.git"),
            local: self.path("local"),
            teammate: self.path("teammate"),
        }
    }
}

struct Remotes {
    remote: PathBuf,
    local: PathBuf,
    teammate: PathBuf,
}

fn scenario_git_envs() -> HashMap<String, String> {
    HashMap::from_iter([
        ("GIT_CONFIG_GLOBAL".to_string(), String::new()),
        ("GIT_CONFIG_SYSTEM".to_string(), String::new()),
        ("GIT_AUTHOR_NAME".to_string(), "Test Author".to_string()),
        (
            "GIT_AUTHOR_EMAIL".to_string(),
            "author@example.com".to_string(),
        ),
        (
            "GIT_AUTHOR_DATE".to_string(),
            "2024-01-01T00:00:00Z".to_string(),
        ),
        (
            "GIT_COMMITTER_NAME".to_string(),
            "Test Committer".to_string(),
        ),
        (
            "GIT_COMMITTER_EMAIL".to_string(),
            "committer@example.com".to_string(),
        ),
        (
            "GIT_COMMITTER_DATE".to_string(),
            "2024-01-01T00:00:00Z".to_string(),
        ),
    ])
}

#[allow(clippy::disallowed_methods)]
fn run_git(directory: &Path, arguments: &[&str]) -> Output {
    std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .envs(scenario_git_envs())
        .output()
        .unwrap()
}

#[track_caller]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = run_git(directory, arguments);
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_string()
}

#[track_caller]
fn git_refuses(directory: &Path, arguments: &[&str]) {
    let output = run_git(directory, arguments);
    assert!(
        !output.status.success(),
        "git {arguments:?} succeeded: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

fn write(directory: &Path, file: &str, contents: &str) {
    let path = directory.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn read(directory: &Path, file: &str) -> String {
    fs::read_to_string(directory.join(file)).unwrap()
}

fn commit_file(directory: &Path, file: &str, contents: &str, message: &str) -> String {
    write(directory, file, contents);
    git(directory, &["add", "--", file]);
    git(directory, &["commit", "-m", message]);
    head(directory)
}

fn init_repository(path: &Path) {
    fs::create_dir_all(path).unwrap();
    git(path, &["init", "-b", "main"]);
    configure_test_repository(
        &path.join(".git"),
        "Test Committer",
        "committer@example.com",
    );
    commit_file(path, "file.txt", "base\n", "base");
}

fn head(directory: &Path) -> String {
    git(directory, &["rev-parse", "HEAD"])
}

fn tip(directory: &Path, revision: &str) -> String {
    git(directory, &["rev-parse", revision])
}

fn current_ref(directory: &Path) -> String {
    git(directory, &["symbolic-ref", "HEAD"])
}

fn porcelain(directory: &Path) -> String {
    git(
        directory,
        &["status", "--porcelain", "--untracked-files=all"],
    )
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn oid(sha: &str) -> Oid {
    sha.parse().unwrap()
}

fn add_worktree(repository: &Path, path: &Path, branch: &str) {
    git(repository, &["worktree", "add", "-b", branch, text(path)]);
}

fn open(directory: &Path, cx: &TestAppContext) -> RealGitRepository {
    let repository = RealGitRepository::new(
        &directory.join(".git"),
        None,
        Some("git".into()),
        cx.executor(),
    )
    .unwrap();
    configure_test_repository(
        &repository.common_dir,
        "Test Committer",
        "committer@example.com",
    );
    repository
}

fn environment() -> Arc<HashMap<String, String>> {
    let mut env = scenario_git_envs();
    env.insert("GIT_ASKPASS".to_string(), "false".to_string());
    Arc::new(env)
}

fn askpass(cx: &TestAppContext) -> AskPassDelegate {
    AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {})
}

fn new_branch(name: &str, start_point: Option<&str>) -> CreateWorktreeTarget {
    CreateWorktreeTarget::NewBranch {
        branch_name: name.to_string(),
        base_sha: start_point.map(str::to_string),
    }
}

async fn listed_worktree(repository: &RealGitRepository, path: &Path) -> Option<Worktree> {
    repository
        .worktrees()
        .await
        .unwrap()
        .into_iter()
        .find(|worktree| worktree.path == path)
}

async fn push(
    repository: &RealGitRepository,
    branch: &str,
    remote: &str,
    options: Option<PushOptions>,
    cx: &TestAppContext,
) -> Result<RemoteCommandOutput> {
    repository
        .push(
            branch.to_string(),
            branch.to_string(),
            remote.to_string(),
            options,
            askpass(cx),
            None,
            environment(),
            cx.to_async(),
        )
        .await
}

async fn pull(
    repository: &RealGitRepository,
    rebase: bool,
    cx: &TestAppContext,
) -> Result<RemoteCommandOutput> {
    repository
        .pull(
            Some("main".to_string()),
            "origin".to_string(),
            rebase,
            askpass(cx),
            environment(),
            cx.to_async(),
        )
        .await
}

async fn fetch(
    repository: &RealGitRepository,
    options: FetchOptions,
    cx: &TestAppContext,
) -> Result<RemoteCommandOutput> {
    repository
        .fetch(options, askpass(cx), environment(), cx.to_async())
        .await
}

fn origin() -> FetchOptions {
    FetchOptions::Remote(Remote {
        name: "origin".into(),
    })
}

async fn commit(
    repository: &RealGitRepository,
    message: &str,
    author: Option<(&str, &str)>,
    options: CommitOptions,
    cx: &TestAppContext,
) -> Result<()> {
    repository
        .commit(
            message.to_string().into(),
            author.map(|(name, email)| (name.to_string().into(), email.to_string().into())),
            options,
            askpass(cx),
            environment(),
        )
        .await
}

async fn branch_named(repository: &RealGitRepository, ref_name: &str) -> Branch {
    repository
        .branches()
        .await
        .unwrap()
        .branches
        .into_iter()
        .find(|branch| branch.ref_name.as_str() == ref_name)
        .unwrap()
}

async fn statuses(
    repository: &RealGitRepository,
    prefixes: &[RepoPath],
) -> Vec<(String, FileStatus)> {
    repository
        .status(prefixes)
        .await
        .unwrap()
        .entries
        .iter()
        .map(|(path, status)| (path.as_unix_str().to_string(), *status))
        .collect()
}

async fn graph_length(repository: &RealGitRepository, source: LogSource) -> usize {
    let (request_tx, request_rx) = async_channel::unbounded();
    repository
        .initial_graph_data(source, LogOrder::DateOrder, request_tx)
        .await
        .unwrap();
    let mut length = 0;
    while let Ok(commits) = request_rx.try_recv() {
        length += commits.len();
    }
    length
}

#[gpui::test]
async fn a_worktree_from_a_commit_or_annotated_tag_starts_at_the_commit_from_a_linked_checkout(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let base = head(&main);
    git(&main, &["tag", "-a", "v1", "-m", "release"]);
    commit_file(&main, "file.txt", "later\n", "later");
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "linked");
    commit_file(&linked, "linked.txt", "linked\n", "linked");
    let repository = open(&linked, cx);

    for (name, start_point) in [("from-sha", base.as_str()), ("from-tag", "refs/tags/v1")] {
        let path = sandbox.path(name);
        repository
            .create_worktree(new_branch(name, Some(start_point)), path.clone())
            .await
            .unwrap();

        assert_eq!(head(&path), base);
        assert_eq!(current_ref(&path), format!("refs/heads/{name}"));
        assert_eq!(read(&path, "file.txt"), "base\n");
    }
}

#[gpui::test]
async fn a_detached_worktree_has_no_branch_and_defaults_to_the_current_checkout_head(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let base = head(&main);
    commit_file(&main, "file.txt", "main\n", "main");
    let linked = sandbox.path("linked");
    git(
        &main,
        &["worktree", "add", "-b", "linked", text(&linked), &base],
    );
    let linked_head = commit_file(&linked, "linked.txt", "linked\n", "linked");
    let repository = open(&linked, cx);

    let from_head = sandbox.path("from-head");
    repository
        .create_worktree(
            CreateWorktreeTarget::Detached { base_sha: None },
            from_head.clone(),
        )
        .await
        .unwrap();
    let from_commit = sandbox.path("from-commit");
    repository
        .create_worktree(
            CreateWorktreeTarget::Detached {
                base_sha: Some(base.clone()),
            },
            from_commit.clone(),
        )
        .await
        .unwrap();

    assert_eq!(head(&from_head), linked_head);
    assert_eq!(head(&from_commit), base);
    let listed = listed_worktree(&repository, &from_commit).await.unwrap();
    assert_eq!(listed.ref_name, None);
    assert_eq!(listed.sha.as_str(), base);
}

#[gpui::test]
async fn an_existing_branch_is_checked_out_in_the_new_worktree(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "topic"]);
    let topic = commit_file(&main, "topic.txt", "topic\n", "topic");
    git(&main, &["checkout", "main"]);
    let repository = open(&main, cx);
    let path = sandbox.path("topic-tree");

    repository
        .create_worktree(
            CreateWorktreeTarget::ExistingBranch {
                branch_name: "topic".to_string(),
            },
            path.clone(),
        )
        .await
        .unwrap();

    assert_eq!(current_ref(&path), "refs/heads/topic");
    assert_eq!(head(&path), topic);
    assert_eq!(current_ref(&main), "refs/heads/main");
    assert!(!main.join("topic.txt").exists());
}

#[gpui::test]
async fn a_worktree_is_refused_for_a_checked_out_or_already_existing_branch(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["branch", "taken"]);
    let taken = tip(&main, "taken");
    commit_file(&main, "file.txt", "main\n", "main");
    let repository = open(&main, cx);

    let checked_out = sandbox.path("checked-out");
    repository
        .create_worktree(
            CreateWorktreeTarget::ExistingBranch {
                branch_name: "main".to_string(),
            },
            checked_out.clone(),
        )
        .await
        .unwrap_err();
    let duplicate = sandbox.path("duplicate");
    repository
        .create_worktree(new_branch("taken", Some("HEAD")), duplicate.clone())
        .await
        .unwrap_err();

    assert!(!checked_out.exists());
    assert!(!duplicate.exists());
    assert_eq!(tip(&main, "taken"), taken);
    assert_eq!(repository.worktrees().await.unwrap().len(), 1);
}

#[gpui::test]
async fn a_worktree_over_a_non_empty_directory_is_refused_and_keeps_its_files(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let occupied = sandbox.path("occupied");
    write(&occupied, "file.txt", "precious\n");
    let repository = open(&main, cx);

    repository
        .create_worktree(new_branch("topic", Some("HEAD")), occupied.clone())
        .await
        .unwrap_err();

    assert_eq!(read(&occupied, "file.txt"), "precious\n");
    assert!(!occupied.join(".git").exists());
    assert_eq!(repository.worktrees().await.unwrap().len(), 1);
}

#[gpui::test]
async fn a_worktree_path_with_spaces_and_non_ascii_names_is_listed_moved_and_removed(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let repository = open(&main, cx);
    let created = sandbox.path("деревья ветки/ветка два");
    let moved = sandbox.path("деревья ветки/ветка три");

    repository
        .create_worktree(new_branch("feature/ветка", None), created.clone())
        .await
        .unwrap();
    let listed = listed_worktree(&repository, &created).await.unwrap();
    assert_eq!(listed.branch_name(), Some("feature/ветка"));

    repository
        .rename_worktree(created.clone(), moved.clone())
        .await
        .unwrap();
    assert!(listed_worktree(&repository, &moved).await.is_some());
    assert!(!created.exists());

    repository
        .remove_worktree(moved.clone(), false)
        .await
        .unwrap();
    assert!(!moved.exists());
    assert_eq!(repository.worktrees().await.unwrap().len(), 1);
}

#[gpui::test]
async fn a_worktree_whose_directory_was_deleted_stays_listed_until_it_is_removed(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let path = sandbox.path("gone");
    add_worktree(&main, &path, "gone");
    fs::remove_dir_all(&path).unwrap();
    let repository = open(&main, cx);

    assert!(listed_worktree(&repository, &path).await.is_some());
    repository
        .change_branch("gone".to_string())
        .await
        .unwrap_err();

    repository
        .remove_worktree(path.clone(), false)
        .await
        .unwrap();

    assert!(listed_worktree(&repository, &path).await.is_none());
    repository.change_branch("gone".to_string()).await.unwrap();
    assert_eq!(current_ref(&main), "refs/heads/gone");
}

#[gpui::test]
async fn a_locked_worktree_survives_forced_removal_and_moving(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let path = sandbox.path("locked");
    add_worktree(&main, &path, "locked");
    write(&path, "draft.txt", "draft\n");
    git(&main, &["worktree", "lock", text(&path)]);
    let repository = open(&main, cx);

    repository
        .remove_worktree(path.clone(), true)
        .await
        .unwrap_err();
    repository
        .rename_worktree(path.clone(), sandbox.path("elsewhere"))
        .await
        .unwrap_err();

    assert_eq!(read(&path, "draft.txt"), "draft\n");
    assert!(listed_worktree(&repository, &path).await.is_some());
}

#[gpui::test]
async fn the_main_worktree_cannot_be_removed_from_a_linked_one(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "linked");

    open(&linked, cx)
        .remove_worktree(main.clone(), true)
        .await
        .unwrap_err();

    assert_eq!(read(&main, "file.txt"), "base\n");
    assert!(main.join(".git").is_dir());
}

#[gpui::test]
async fn removing_a_worktree_keeps_its_branch_and_commits(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let path = sandbox.path("topic");
    add_worktree(&main, &path, "topic");
    let topic = commit_file(&path, "topic.txt", "topic\n", "topic");

    open(&main, cx)
        .remove_worktree(path.clone(), false)
        .await
        .unwrap();

    assert!(!path.exists());
    assert_eq!(tip(&main, "refs/heads/topic"), topic);
}

#[gpui::test]
async fn moving_a_dirty_worktree_keeps_its_staged_unstaged_and_untracked_changes(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let path = sandbox.path("before");
    let moved = sandbox.path("after");
    add_worktree(&main, &path, "topic");
    write(&path, "staged.txt", "staged\n");
    git(&path, &["add", "staged.txt"]);
    write(&path, "file.txt", "unstaged\n");
    write(&path, "new.txt", "untracked\n");
    let status = porcelain(&path);

    open(&main, cx)
        .rename_worktree(path.clone(), moved.clone())
        .await
        .unwrap();

    assert!(!path.exists());
    assert_eq!(porcelain(&moved), status);
    assert_eq!(read(&moved, "new.txt"), "untracked\n");
}

#[gpui::test]
async fn repairing_reconnects_worktrees_after_the_repository_was_moved(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "linked");
    let relocated = sandbox.path("relocated");
    fs::rename(&main, &relocated).unwrap();
    git_refuses(&linked, &["status"]);

    open(&relocated, cx).repair_worktrees().await.unwrap();

    assert_eq!(current_ref(&linked), "refs/heads/linked");
    assert_eq!(porcelain(&linked), "");
}

#[gpui::test]
async fn switching_a_branch_inside_a_worktree_leaves_the_main_checkout_alone(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "two"]);
    let two = commit_file(&main, "two.txt", "two\n", "two");
    git(&main, &["checkout", "main"]);
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "one");
    let repository = open(&main, cx);

    repository
        .checkout_branch_in_worktree("two".to_string(), linked.clone(), false)
        .await
        .unwrap();
    assert_eq!(current_ref(&linked), "refs/heads/two");
    assert_eq!(head(&linked), two);

    repository
        .checkout_branch_in_worktree("three".to_string(), linked.clone(), true)
        .await
        .unwrap();
    assert_eq!(current_ref(&linked), "refs/heads/three");
    assert_eq!(tip(&main, "three"), two);
    assert_eq!(current_ref(&main), "refs/heads/main");
    assert!(!main.join("two.txt").exists());
}

#[gpui::test]
async fn an_archived_worktree_is_restored_with_staged_unstaged_and_untracked_changes(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let original_head = commit_file(&main, "unstaged.txt", "committed\n", "unstaged file");
    let path = sandbox.path("archived");
    add_worktree(&main, &path, "topic");
    write(&path, "staged.txt", "staged\n");
    git(&path, &["add", "staged.txt"]);
    write(&path, "unstaged.txt", "modified\n");
    write(&path, "untracked.txt", "untracked\n");
    let status = porcelain(&path);
    let repository = open(&main, cx);

    let (staged, unstaged) = open(&path, cx).create_archive_checkpoint().await.unwrap();
    assert_eq!(porcelain(&path), status);
    assert_eq!(head(&path), original_head);
    repository
        .remove_worktree(path.clone(), true)
        .await
        .unwrap();
    repository
        .create_worktree(
            CreateWorktreeTarget::Detached {
                base_sha: Some(original_head),
            },
            path.clone(),
        )
        .await
        .unwrap();
    open(&path, cx)
        .restore_archive_checkpoint(staged, unstaged)
        .await
        .unwrap();

    assert_eq!(porcelain(&path), status);
    assert_eq!(read(&path, "staged.txt"), "staged\n");
    assert_eq!(read(&path, "unstaged.txt"), "modified\n");
    assert_eq!(read(&path, "untracked.txt"), "untracked\n");
}

#[gpui::test]
async fn branches_report_the_head_and_how_far_each_upstream_is(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.teammate, &["checkout", "-b", "topic"]);
    commit_file(&remotes.teammate, "topic.txt", "topic\n", "topic");
    git(&remotes.teammate, &["push", "origin", "topic"]);
    git(&remotes.local, &["fetch", "origin"]);
    git(
        &remotes.local,
        &["branch", "--track", "orphaned", "origin/topic"],
    );
    git(&remotes.teammate, &["push", "origin", "--delete", "topic"]);
    git(&remotes.teammate, &["checkout", "main"]);
    commit_file(&remotes.teammate, "teammate.txt", "teammate\n", "teammate");
    git(&remotes.teammate, &["push", "origin", "main"]);
    commit_file(&remotes.local, "local.txt", "local\n", "local");
    git(&remotes.local, &["fetch", "--prune", "origin"]);
    git(&remotes.local, &["branch", "level", "origin/main"]);
    let repository = open(&remotes.local, cx);

    let main = branch_named(&repository, "refs/heads/main").await;
    assert!(main.is_head);
    assert_eq!(
        main.upstream,
        Some(Upstream {
            slashed_remote: None,
            ref_name: "refs/remotes/origin/main".into(),
            tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus {
                ahead: 1,
                behind: 1
            }),
        })
    );
    let level = branch_named(&repository, "refs/heads/level").await;
    assert!(!level.is_head);
    assert_eq!(
        level.tracking_status(),
        Some(UpstreamTrackingStatus {
            ahead: 0,
            behind: 0
        })
    );
    let orphaned = branch_named(&repository, "refs/heads/orphaned").await;
    assert_eq!(
        orphaned.upstream.map(|upstream| upstream.tracking),
        Some(UpstreamTracking::Gone)
    );
}

#[gpui::test]
async fn a_branch_with_slashes_and_non_ascii_letters_keeps_its_full_name(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let repository = open(&main, cx);

    repository
        .create_branch("feature/deep/ветка-два".to_string(), None)
        .await
        .unwrap();

    let branch = branch_named(&repository, "refs/heads/feature/deep/ветка-два").await;
    assert!(branch.is_head);
    assert_eq!(branch.name(), "feature/deep/ветка-два");
    assert_eq!(current_ref(&main), "refs/heads/feature/deep/ветка-два");
}

#[gpui::test]
async fn an_unborn_repository_lists_its_branch_as_the_head(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let path = sandbox.path("empty");
    fs::create_dir_all(&path).unwrap();
    git(&path, &["init", "-b", "trunk"]);

    let branches = open(&path, cx).branches().await.unwrap().branches;

    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].ref_name.as_str(), "refs/heads/trunk");
    assert!(branches[0].is_head);
    assert_eq!(branches[0].most_recent_commit, None);
}

#[gpui::test]
async fn a_detached_head_marks_no_branch_as_current(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let base = head(&main);
    commit_file(&main, "file.txt", "later\n", "later");
    let repository = open(&main, cx);

    repository.checkout_detached(base.clone()).await.unwrap();

    let branches = repository.branches().await.unwrap().branches;
    assert!(branches.iter().all(|branch| !branch.is_head));
    assert_eq!(repository.head_sha().await, Some(base));
    assert_eq!(read(&main, "file.txt"), "base\n");
}

#[gpui::test]
async fn switching_to_a_branch_that_shares_its_name_with_a_tag_attaches_to_the_branch(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["tag", "release"]);
    git(&main, &["checkout", "-b", "release"]);
    let branch_tip = commit_file(&main, "release.txt", "release\n", "release");
    git(&main, &["checkout", "main"]);

    open(&main, cx)
        .change_branch("release".to_string())
        .await
        .unwrap();

    assert_eq!(current_ref(&main), "refs/heads/release");
    assert_eq!(head(&main), branch_tip);
}

#[gpui::test]
async fn switching_branches_carries_changes_that_do_not_conflict(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "topic"]);
    commit_file(&main, "topic.txt", "topic\n", "topic");
    git(&main, &["checkout", "main"]);
    write(&main, "file.txt", "modified\n");
    write(&main, "new.txt", "untracked\n");

    open(&main, cx)
        .change_branch("topic".to_string())
        .await
        .unwrap();

    assert_eq!(current_ref(&main), "refs/heads/topic");
    assert_eq!(read(&main, "file.txt"), "modified\n");
    assert_eq!(read(&main, "new.txt"), "untracked\n");
}

#[gpui::test]
async fn a_new_branch_starts_at_its_base_and_an_existing_name_is_refused(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["branch", "base-branch"]);
    let base = head(&main);
    commit_file(&main, "file.txt", "later\n", "later");
    let repository = open(&main, cx);

    repository
        .create_branch("topic".to_string(), Some("base-branch".to_string()))
        .await
        .unwrap();
    assert_eq!(current_ref(&main), "refs/heads/topic");
    assert_eq!(head(&main), base);

    repository
        .create_branch("main".to_string(), None)
        .await
        .unwrap_err();
    assert_eq!(current_ref(&main), "refs/heads/topic");
    assert_ne!(tip(&main, "main"), base);
}

#[gpui::test]
async fn renaming_the_current_branch_keeps_head_and_upstream(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();

    open(&remotes.local, cx)
        .rename_branch("main".to_string(), "trunk".to_string())
        .await
        .unwrap();

    assert_eq!(current_ref(&remotes.local), "refs/heads/trunk");
    assert_eq!(
        git(&remotes.local, &["rev-parse", "--abbrev-ref", "trunk@{u}"]),
        "origin/main"
    );
}

#[gpui::test]
async fn renaming_a_branch_onto_an_existing_one_is_refused(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "other"]);
    let other = commit_file(&main, "other.txt", "other\n", "other");
    git(&main, &["checkout", "main"]);
    let main_tip = head(&main);

    open(&main, cx)
        .rename_branch("main".to_string(), "other".to_string())
        .await
        .unwrap_err();

    assert_eq!(tip(&main, "refs/heads/main"), main_tip);
    assert_eq!(tip(&main, "refs/heads/other"), other);
}

#[gpui::test]
async fn renaming_a_branch_used_by_a_linked_worktree_moves_that_worktree_along(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "old");

    open(&main, cx)
        .rename_branch("old".to_string(), "new".to_string())
        .await
        .unwrap();

    assert_eq!(current_ref(&linked), "refs/heads/new");
    assert_eq!(current_ref(&main), "refs/heads/main");
}

#[gpui::test]
async fn a_branch_checked_out_in_any_worktree_cannot_be_deleted_even_with_force(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "used");
    let repository = open(&main, cx);

    for branch in ["main", "used"] {
        let error = repository
            .delete_branch(false, branch.to_string(), true)
            .await
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<GitFailure>().unwrap().kind,
            GitFailureKind::BranchCheckedOutInWorktree { .. }
        ));
        git(&main, &["rev-parse", "--verify", branch]);
    }
}

#[gpui::test]
async fn deleting_a_remote_tracking_branch_leaves_the_remote_and_local_branch(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();

    open(&remotes.local, cx)
        .delete_branch(true, "origin/main".to_string(), true)
        .await
        .unwrap();

    git_refuses(
        &remotes.local,
        &["rev-parse", "--verify", "refs/remotes/origin/main"],
    );
    git(
        &remotes.local,
        &["rev-parse", "--verify", "refs/heads/main"],
    );
    git(
        &remotes.remote,
        &["rev-parse", "--verify", "refs/heads/main"],
    );
}

#[gpui::test]
async fn branches_containing_a_commit_list_local_ones_before_remote_ones(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let published = head(&remotes.local);
    let unpublished = commit_file(&remotes.local, "local.txt", "local\n", "local");
    let repository = open(&remotes.local, cx);

    assert_eq!(
        repository
            .branches_containing_commit(oid(&published))
            .await
            .unwrap(),
        ["main", "origin/main"]
    );
    assert_eq!(
        repository
            .branches_containing_commit(oid(&unpublished))
            .await
            .unwrap(),
        ["main"]
    );
}

#[gpui::test]
async fn a_first_push_with_set_upstream_publishes_the_commits_and_tracks_the_remote(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.local, &["checkout", "-b", "topic"]);
    let topic = commit_file(&remotes.local, "topic.txt", "topic\n", "topic");
    let repository = open(&remotes.local, cx);

    push(
        &repository,
        "topic",
        "origin",
        Some(PushOptions::SetUpstream),
        cx,
    )
    .await
    .unwrap();

    assert_eq!(tip(&remotes.remote, "refs/heads/topic"), topic);
    assert_eq!(
        git(&remotes.local, &["rev-parse", "--abbrev-ref", "topic@{u}"]),
        "origin/topic"
    );
}

#[gpui::test]
async fn a_non_fast_forward_push_is_rejected_and_leaves_the_remote_alone(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let ours = commit_file(&remotes.local, "ours.txt", "ours\n", "ours");

    push(&open(&remotes.local, cx), "main", "origin", None, cx)
        .await
        .unwrap_err();

    assert_eq!(tip(&remotes.remote, "refs/heads/main"), theirs);
    assert_eq!(head(&remotes.local), ours);
}

#[gpui::test]
async fn a_force_push_is_refused_after_an_unseen_foreign_push_and_allowed_after_fetching_it(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let ours = commit_file(&remotes.local, "ours.txt", "ours\n", "ours");
    let repository = open(&remotes.local, cx);

    push(&repository, "main", "origin", Some(PushOptions::Force), cx)
        .await
        .unwrap_err();
    assert_eq!(tip(&remotes.remote, "refs/heads/main"), theirs);

    fetch(&repository, origin(), cx).await.unwrap();
    push(&repository, "main", "origin", Some(PushOptions::Force), cx)
        .await
        .unwrap();
    assert_eq!(tip(&remotes.remote, "refs/heads/main"), ours);
}

#[gpui::test]
async fn a_push_from_a_linked_worktree_publishes_that_worktrees_branch(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let linked = sandbox.path("linked");
    add_worktree(&remotes.local, &linked, "topic");
    let topic = commit_file(&linked, "topic.txt", "topic\n", "topic");
    let main_before = tip(&remotes.remote, "refs/heads/main");

    push(&open(&linked, cx), "topic", "origin", None, cx)
        .await
        .unwrap();

    assert_eq!(tip(&remotes.remote, "refs/heads/topic"), topic);
    assert_eq!(tip(&remotes.remote, "refs/heads/main"), main_before);
}

#[gpui::test]
async fn fetching_updates_tracking_refs_and_tags_without_touching_local_branches(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["tag", "v2"]);
    git(&remotes.teammate, &["push", "origin", "main", "v2"]);
    let local_main = head(&remotes.local);

    fetch(&open(&remotes.local, cx), origin(), cx)
        .await
        .unwrap();

    assert_eq!(tip(&remotes.local, "refs/remotes/origin/main"), theirs);
    assert_eq!(tip(&remotes.local, "refs/tags/v2"), theirs);
    assert_eq!(head(&remotes.local), local_main);
    assert!(!remotes.local.join("theirs.txt").exists());
}

#[gpui::test]
async fn fetching_all_remotes_updates_every_remote(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&sandbox.root, &["clone", "--bare", "seed", "backup.git"]);
    git(
        &remotes.local,
        &["remote", "add", "backup", "../backup.git"],
    );
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);

    fetch(&open(&remotes.local, cx), FetchOptions::All, cx)
        .await
        .unwrap();

    assert_eq!(tip(&remotes.local, "refs/remotes/origin/main"), theirs);
    git(
        &remotes.local,
        &["rev-parse", "--verify", "refs/remotes/backup/main"],
    );
}

#[gpui::test]
async fn unshallowing_fetches_the_missing_history(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let url = format!("file://{}", text(&remotes.remote));
    git(&sandbox.root, &["clone", "--depth", "1", &url, "shallow"]);
    let shallow = sandbox.path("shallow");
    assert_eq!(git(&shallow, &["rev-list", "--count", "HEAD"]), "1");

    fetch(&open(&shallow, cx), FetchOptions::Unshallow, cx)
        .await
        .unwrap();

    assert_eq!(git(&shallow, &["rev-list", "--count", "HEAD"]), "2");
}

#[gpui::test]
async fn pulling_merges_diverged_history_when_the_repository_prefers_merging(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.local, &["config", "pull.rebase", "false"]);
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let ours = commit_file(&remotes.local, "ours.txt", "ours\n", "ours");

    pull(&open(&remotes.local, cx), false, cx).await.unwrap();

    assert_eq!(tip(&remotes.local, "HEAD^1"), ours);
    assert_eq!(tip(&remotes.local, "HEAD^2"), theirs);
    assert_eq!(read(&remotes.local, "theirs.txt"), "theirs\n");
}

#[gpui::test]
async fn pulling_diverged_history_without_a_preference_merges(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let ours = commit_file(&remotes.local, "ours.txt", "ours\n", "ours");

    pull(&open(&remotes.local, cx), false, cx).await.unwrap();

    assert_eq!(tip(&remotes.local, "HEAD^1"), ours);
    assert_eq!(tip(&remotes.local, "HEAD^2"), theirs);
}

#[gpui::test]
async fn pulling_a_branch_named_like_a_remote_tag_takes_the_commits_of_the_branch(
    cx: &mut TestAppContext,
) {
    for rebase in [false, true] {
        let sandbox = Sandbox::new(cx);
        let remotes = sandbox.remotes();
        git(&remotes.teammate, &["tag", "release"]);
        git(&remotes.teammate, &["switch", "-c", "release"]);
        let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
        git(
            &remotes.teammate,
            &["push", "origin", "refs/heads/release", "refs/tags/release"],
        );
        git(
            &remotes.local,
            &["switch", "--no-track", "-c", "release", "main"],
        );

        open(&remotes.local, cx)
            .pull(
                Some("release".to_string()),
                "origin".to_string(),
                rebase,
                askpass(cx),
                environment(),
                cx.to_async(),
            )
            .await
            .unwrap();

        assert_eq!(head(&remotes.local), theirs, "rebase: {rebase}");
    }
}

#[gpui::test]
async fn a_plain_pull_rebases_when_the_repository_asks_for_it(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.local, &["config", "pull.rebase", "true"]);
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    commit_file(&remotes.local, "ours.txt", "ours\n", "ours");

    pull(&open(&remotes.local, cx), false, cx).await.unwrap();

    assert_eq!(tip(&remotes.local, "HEAD^"), theirs);
    assert_eq!(git(&remotes.local, &["log", "-1", "--format=%s"]), "ours");
}

#[gpui::test]
async fn a_plain_pull_refuses_diverged_history_when_only_fast_forwards_are_allowed(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.local, &["config", "pull.ff", "only"]);
    commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let ours = commit_file(&remotes.local, "ours.txt", "ours\n", "ours");

    pull(&open(&remotes.local, cx), false, cx)
        .await
        .unwrap_err();

    assert_eq!(head(&remotes.local), ours);
    assert_eq!(porcelain(&remotes.local), "");
}

fn rename_on_the_remote(remotes: &Remotes, from: &str, to: &str) {
    git(&remotes.remote, &["branch", "-m", from, to]);
}

async fn fetch_branch(
    repository: &RealGitRepository,
    branch: &str,
    cx: &TestAppContext,
) -> Result<RemoteCommandOutput> {
    fetch(
        repository,
        FetchOptions::RemoteBranch {
            remote: Remote {
                name: "origin".into(),
            },
            branch: branch.to_string().into(),
        },
        cx,
    )
    .await
}

#[gpui::test]
async fn fetching_a_live_branch_brings_its_newest_commit(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(
        &remotes.teammate,
        &["checkout", "-b", "feature/it's\"new\""],
    );
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(
        &remotes.teammate,
        &["push", "origin", "feature/it's\"new\""],
    );

    fetch_branch(&open(&remotes.local, cx), "feature/it's\"new\"", cx)
        .await
        .unwrap();

    assert_eq!(
        tip(&remotes.local, "refs/remotes/origin/feature/it's\"new\""),
        theirs
    );
}

#[gpui::test]
async fn fetching_a_renamed_default_branch_fails_and_makes_the_new_name_the_default(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    rename_on_the_remote(&remotes, "main", "master");
    git(&sandbox.root, &["clone", "remote.git", "cloned"]);
    let cloned = sandbox.path("cloned");
    let stale = tip(&cloned, "refs/remotes/origin/master");
    rename_on_the_remote(&remotes, "master", "develop");
    let repository = open(&cloned, cx);

    let error = fetch_branch(&repository, "master", cx).await.unwrap_err();

    assert_eq!(
        error.to_string(),
        "origin no longer has a branch named master"
    );
    assert_eq!(
        git(&cloned, &["symbolic-ref", "refs/remotes/origin/HEAD"]),
        "refs/remotes/origin/develop"
    );
    assert_eq!(tip(&cloned, "refs/remotes/origin/master"), stale);
    assert_eq!(
        repository.default_branch(true).await.unwrap().as_deref(),
        Some("origin/develop")
    );
}

#[gpui::test]
async fn fetching_a_default_branch_deleted_on_the_remote_stops_treating_it_as_default(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.remote, &["branch", "develop", "main"]);
    git(&remotes.remote, &["branch", "-D", "main"]);

    fetch_branch(&open(&remotes.local, cx), "main", cx)
        .await
        .unwrap_err();

    git_refuses(
        &remotes.local,
        &["symbolic-ref", "refs/remotes/origin/HEAD"],
    );
}

#[gpui::test]
async fn a_worktree_tracks_a_remote_branch_only_when_it_checks_that_branch_out(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.teammate, &["push", "origin", "main:team/review"]);
    git(&remotes.local, &["fetch", "origin"]);
    let repository = open(&remotes.local, cx);

    for (name, start_point, upstream) in [
        (
            "team/review",
            "refs/remotes/origin/team/review",
            "refs/remotes/origin/team/review",
        ),
        ("review", "refs/remotes/origin/team/review", ""),
        ("task", "refs/remotes/origin/main", ""),
    ] {
        repository
            .create_worktree(
                new_branch(name, Some(start_point)),
                sandbox.path(&name.replace('/', "-")),
            )
            .await
            .unwrap();

        assert_eq!(
            git(
                &remotes.local,
                &[
                    "for-each-ref",
                    "--format=%(upstream)",
                    &format!("refs/heads/{name}"),
                ],
            ),
            upstream,
            "{name}"
        );
    }
}

#[gpui::test]
async fn a_worktree_checks_out_a_remote_branch_that_no_fetch_refspec_covers(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.teammate, &["push", "origin", "main:review"]);
    git(&remotes.local, &["fetch", "origin"]);
    git(
        &remotes.local,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/main:refs/remotes/origin/main",
        ],
    );
    let worktree = sandbox.path("review");

    open(&remotes.local, cx)
        .create_worktree(
            new_branch("review", Some("refs/remotes/origin/review")),
            worktree.clone(),
        )
        .await
        .unwrap();

    assert_eq!(git(&worktree, &["branch", "--show-current"]), "review");
}

#[gpui::test]
async fn fetching_a_deleted_branch_keeps_the_default_of_the_remote(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.teammate, &["push", "origin", "main:topic"]);
    git(&remotes.local, &["fetch", "origin"]);
    git(&remotes.teammate, &["push", "origin", "--delete", "topic"]);

    let error = fetch_branch(&open(&remotes.local, cx), "topic", cx)
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "origin no longer has a branch named topic"
    );
    assert_eq!(
        git(
            &remotes.local,
            &["symbolic-ref", "refs/remotes/origin/HEAD"]
        ),
        "refs/remotes/origin/main"
    );
}

#[gpui::test]
async fn fetching_a_branch_outside_the_refspec_reports_that_it_was_not_updated(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main", "main:other"]);
    git(
        &remotes.local,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/other:refs/remotes/origin/other",
        ],
    );
    let repository = open(&remotes.local, cx);

    let checked_out_upstream = fetch_branch(&repository, "main", cx).await;
    git(&remotes.local, &["checkout", "--detach"]);
    let unrelated = fetch_branch(&repository, "main", cx).await;

    for result in [checked_out_upstream, unrelated] {
        assert_eq!(
            result.unwrap_err().to_string(),
            "git fetch origin did not update origin/main"
        );
    }
    assert_eq!(
        git(
            &remotes.local,
            &["symbolic-ref", "refs/remotes/origin/HEAD"]
        ),
        "refs/remotes/origin/main"
    );
}

#[gpui::test]
async fn a_linked_worktree_checks_its_own_fetch_result(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let linked = sandbox.path("linked");
    add_worktree(&remotes.local, &linked, "topic");
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let repository = open(&linked, cx);

    fetch_branch(&repository, "main", cx).await.unwrap();
    assert_eq!(tip(&remotes.local, "refs/remotes/origin/main"), theirs);

    rename_on_the_remote(&remotes, "main", "trunk");
    assert_eq!(
        fetch_branch(&repository, "main", cx)
            .await
            .unwrap_err()
            .to_string(),
        "origin no longer has a branch named main"
    );
}

#[gpui::test]
async fn remotes_are_listed_in_gits_order_without_duplicates(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    for name in ["zulu", "origin", "alpha", "mike", "bravo", "yankee"] {
        git(&main, &["remote", "add", name, "../elsewhere.git"]);
    }
    git(
        &main,
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            "mike",
            "../mirror.git",
        ],
    );
    git(
        &main,
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            "mike",
            "../second.git",
        ],
    );

    let remotes = open(&main, cx).get_all_remotes().await.unwrap();

    assert_eq!(
        remotes
            .iter()
            .map(|remote| remote.name.to_string())
            .collect::<Vec<_>>(),
        git(&main, &["remote"]).lines().collect::<Vec<_>>()
    );
}

#[gpui::test]
async fn pulling_with_rebase_replays_local_commits_on_the_remote_tip(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    commit_file(&remotes.local, "ours.txt", "ours\n", "ours");

    pull(&open(&remotes.local, cx), true, cx).await.unwrap();

    assert_eq!(tip(&remotes.local, "HEAD^"), theirs);
    assert_eq!(git(&remotes.local, &["log", "-1", "--format=%s"]), "ours");
    assert_eq!(read(&remotes.local, "ours.txt"), "ours\n");
}

#[gpui::test]
async fn pulling_never_overwrites_uncommitted_changes(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    commit_file(&remotes.teammate, "file.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    write(&remotes.local, "file.txt", "uncommitted\n");
    let before = head(&remotes.local);

    pull(&open(&remotes.local, cx), false, cx)
        .await
        .unwrap_err();

    assert_eq!(head(&remotes.local), before);
    assert_eq!(read(&remotes.local, "file.txt"), "uncommitted\n");
}

#[gpui::test]
async fn a_triangular_branch_pushes_to_its_push_remote_and_fetches_from_its_upstream(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&sandbox.root, &["clone", "--bare", "seed", "fork.git"]);
    git(&remotes.local, &["remote", "add", "fork", "../fork.git"]);
    git(
        &remotes.local,
        &["config", "branch.main.pushRemote", "fork"],
    );
    let repository = open(&remotes.local, cx);

    let push_remote = repository
        .get_push_remote("main".to_string())
        .await
        .unwrap();
    let fetch_remote = repository
        .get_branch_remote("main".to_string())
        .await
        .unwrap();

    assert_eq!(
        push_remote,
        Some(Remote {
            name: "fork".into()
        })
    );
    assert_eq!(
        fetch_remote,
        Some(Remote {
            name: "origin".into()
        })
    );
}

#[gpui::test]
async fn the_default_push_remote_applies_to_a_branch_that_was_never_pushed(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.local, &["remote", "add", "fork", "../fork.git"]);
    git(&remotes.local, &["config", "remote.pushDefault", "fork"]);
    git(&remotes.local, &["checkout", "-b", "topic"]);

    let remote = open(&remotes.local, cx)
        .get_push_remote("topic".to_string())
        .await
        .unwrap();

    assert_eq!(
        remote,
        Some(Remote {
            name: "fork".into()
        })
    );
}

#[gpui::test]
async fn a_branch_name_with_dots_resolves_its_remote(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(
        &remotes.local,
        &["checkout", "-b", "release/1.2.x", "--track", "origin/main"],
    );

    let remote = open(&remotes.local, cx)
        .get_branch_remote("release/1.2.x".to_string())
        .await
        .unwrap();

    assert_eq!(
        remote,
        Some(Remote {
            name: "origin".into()
        })
    );
}

#[gpui::test]
async fn removing_a_remote_drops_its_tracking_refs_and_upstreams(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let repository = open(&remotes.local, cx);

    repository
        .create_remote("backup".to_string(), "../backup.git".to_string())
        .await
        .unwrap();
    assert_eq!(
        repository.remote_url("backup").await.as_deref(),
        Some("../backup.git")
    );
    assert_eq!(repository.get_all_remotes().await.unwrap().len(), 2);

    repository
        .remove_remote("origin".to_string())
        .await
        .unwrap();

    assert_eq!(
        repository.get_all_remotes().await.unwrap(),
        [Remote {
            name: "backup".into()
        }]
    );
    git_refuses(
        &remotes.local,
        &["rev-parse", "--verify", "refs/remotes/origin/main"],
    );
    git_refuses(&remotes.local, &["rev-parse", "--verify", "main@{u}"]);
}

#[gpui::test]
async fn stashing_selected_paths_takes_only_them_including_untracked_ones(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "other.txt", "other\n", "other");
    write(&main, "file.txt", "selected\n");
    write(&main, "new.txt", "selected new\n");
    write(&main, "other.txt", "kept\n");
    let repository = open(&main, cx);

    repository
        .stash_paths(
            vec![repo_path("file.txt"), repo_path("new.txt")],
            Some("selection".to_string()),
            environment(),
        )
        .await
        .unwrap();

    assert_eq!(read(&main, "file.txt"), "base\n");
    assert!(!main.join("new.txt").exists());
    assert_eq!(read(&main, "other.txt"), "kept\n");
    let stash = repository.stash_entries().await.unwrap();
    assert_eq!(stash.entries.len(), 1);
    assert_eq!(stash.entries[0].index, 0);
    assert_eq!(stash.entries[0].message, "selection");
    assert_eq!(stash.entries[0].branch.as_deref(), Some("main"));
    assert_eq!(stash.entries[0].oid, oid(&tip(&main, "stash@{0}")));
}

#[gpui::test]
async fn a_staged_only_stash_leaves_unstaged_changes_in_place(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "other.txt", "other\n", "other");
    write(&main, "file.txt", "staged\n");
    git(&main, &["add", "file.txt"]);
    write(&main, "other.txt", "unstaged\n");
    let repository = open(&main, cx);

    repository.stash_staged(None, environment()).await.unwrap();
    assert_eq!(read(&main, "file.txt"), "base\n");
    assert_eq!(read(&main, "other.txt"), "unstaged\n");

    repository
        .stash_pop(None, false, environment())
        .await
        .unwrap();
    assert_eq!(read(&main, "file.txt"), "staged\n");
    assert_eq!(read(&main, "other.txt"), "unstaged\n");
}

fn stash_three(main: &Path) {
    for (file, message) in [("one", "first"), ("two", "second"), ("three", "third")] {
        write(main, file, message);
        git(
            main,
            &["stash", "push", "--include-untracked", "-m", message],
        );
    }
}

async fn stash_messages(repository: &RealGitRepository) -> Vec<String> {
    repository
        .stash_entries()
        .await
        .unwrap()
        .entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect()
}

#[gpui::test]
async fn popping_an_older_stash_restores_exactly_that_one(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    stash_three(&main);
    let repository = open(&main, cx);

    repository
        .stash_pop(Some(1), false, environment())
        .await
        .unwrap();

    assert!(main.join("two").exists());
    assert!(!main.join("one").exists());
    assert!(!main.join("three").exists());
    assert_eq!(stash_messages(&repository).await, ["third", "first"]);
}

#[gpui::test]
async fn applying_keeps_the_stash_and_dropping_removes_the_chosen_entry(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    stash_three(&main);
    let repository = open(&main, cx);

    repository
        .stash_apply(Some(2), environment())
        .await
        .unwrap();
    assert!(main.join("one").exists());
    assert_eq!(
        stash_messages(&repository).await,
        ["third", "second", "first"]
    );

    repository.stash_drop(Some(1), environment()).await.unwrap();
    assert_eq!(stash_messages(&repository).await, ["third", "first"]);

    repository.stash_drop(None, environment()).await.unwrap();
    assert_eq!(stash_messages(&repository).await, ["first"]);
}

#[gpui::test]
async fn a_conflicting_pop_keeps_the_stash_and_marks_the_conflict(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "file.txt", "stashed\n");
    git(&main, &["stash", "push"]);
    commit_file(&main, "file.txt", "committed\n", "committed");
    let repository = open(&main, cx);

    repository
        .stash_pop(None, false, environment())
        .await
        .unwrap_err();

    assert!(repository.has_unmerged_paths().await.unwrap());
    assert!(read(&main, "file.txt").contains("stashed"));
    assert!(read(&main, "file.txt").contains("committed"));
    assert_eq!(stash_messages(&repository).await.len(), 1);
}

#[gpui::test]
async fn a_pop_over_local_changes_fails_without_losing_either(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "file.txt", "stashed\n");
    git(&main, &["stash", "push"]);
    write(&main, "file.txt", "local\n");
    let repository = open(&main, cx);

    repository
        .stash_pop(None, false, environment())
        .await
        .unwrap_err();

    assert_eq!(read(&main, "file.txt"), "local\n");
    assert_eq!(git(&main, &["show", "stash@{0}:file.txt"]), "stashed");
}

#[gpui::test]
async fn a_stash_made_in_a_linked_worktree_can_be_applied_in_the_main_one(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "topic");
    write(&linked, "file.txt", "from linked\n");
    write(&main, "untouched.txt", "main\n");

    open(&linked, cx)
        .stash_paths(vec![repo_path("file.txt")], None, environment())
        .await
        .unwrap();
    assert_eq!(read(&linked, "file.txt"), "base\n");
    assert_eq!(read(&main, "untouched.txt"), "main\n");

    let repository = open(&main, cx);
    let stash = repository.stash_entries().await.unwrap();
    assert_eq!(stash.entries[0].branch.as_deref(), Some("topic"));
    repository
        .stash_pop(None, false, environment())
        .await
        .unwrap();

    assert_eq!(read(&main, "file.txt"), "from linked\n");
    assert_eq!(read(&linked, "file.txt"), "base\n");
}

#[gpui::test]
async fn committing_records_only_the_staged_changes(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "staged.txt", "staged\n");
    git(&main, &["add", "staged.txt"]);
    write(&main, "file.txt", "unstaged\n");
    let parent = head(&main);

    commit(
        &open(&main, cx),
        "add staged",
        None,
        CommitOptions::default(),
        cx,
    )
    .await
    .unwrap();

    assert_eq!(tip(&main, "HEAD^"), parent);
    assert_eq!(
        git(&main, &["diff", "--name-only", "HEAD^", "HEAD"]),
        "staged.txt"
    );
    assert_eq!(porcelain(&main), " M file.txt");
}

#[gpui::test]
async fn amending_replaces_the_tip_and_keeps_its_parent(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let parent = head(&main);
    let replaced = commit_file(&main, "first.txt", "first\n", "typo");
    write(&main, "second.txt", "second\n");
    git(&main, &["add", "second.txt"]);

    commit(
        &open(&main, cx),
        "fixed",
        None,
        CommitOptions {
            amend: true,
            ..CommitOptions::default()
        },
        cx,
    )
    .await
    .unwrap();

    assert_ne!(head(&main), replaced);
    assert_eq!(tip(&main, "HEAD^"), parent);
    assert_eq!(git(&main, &["log", "-1", "--format=%s"]), "fixed");
    assert_eq!(
        git(&main, &["diff", "--name-only", "HEAD^", "HEAD"]),
        "first.txt\nsecond.txt"
    );
}

#[gpui::test]
async fn an_author_override_keeps_the_committer_and_sign_off_names_the_committer(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "file.txt", "changed\n");
    git(&main, &["add", "file.txt"]);

    commit(
        &open(&main, cx),
        "change",
        Some(("Somebody Else", "else@example.com")),
        CommitOptions {
            signoff: true,
            ..CommitOptions::default()
        },
        cx,
    )
    .await
    .unwrap();

    assert_eq!(
        git(&main, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"]),
        "Somebody Else <else@example.com>|Test Committer <committer@example.com>"
    );
    assert_eq!(
        git(&main, &["log", "-1", "--format=%b"]),
        "Signed-off-by: Test Committer <committer@example.com>"
    );
}

#[gpui::test]
async fn a_commit_in_a_linked_worktree_advances_only_its_branch(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let base = head(&main);
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "topic");
    write(&linked, "file.txt", "topic\n");
    write(&main, "file.txt", "main dirty\n");
    let repository = open(&linked, cx);

    repository
        .stage_paths(vec![repo_path("file.txt")], environment())
        .await
        .unwrap();
    commit(
        &repository,
        "topic change",
        None,
        CommitOptions::default(),
        cx,
    )
    .await
    .unwrap();

    assert_eq!(tip(&main, "topic^"), base);
    assert_eq!(head(&main), base);
    assert_eq!(porcelain(&main), " M file.txt");
}

#[cfg(unix)]
#[gpui::test]
async fn skipping_hooks_commits_past_a_failing_pre_commit_hook(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let hook = main.join(".git/hooks/pre-commit");
    write(&main, ".git/hooks/pre-commit", "#!/bin/sh\nexit 1\n");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    write(&main, "file.txt", "changed\n");
    git(&main, &["add", "file.txt"]);
    let before = head(&main);
    let repository = open(&main, cx);
    repository.set_trusted(true);

    commit(&repository, "change", None, CommitOptions::default(), cx)
        .await
        .unwrap_err();
    assert_eq!(head(&main), before);
    assert_eq!(porcelain(&main), "M  file.txt");

    commit(
        &repository,
        "change",
        None,
        CommitOptions {
            no_verify: true,
            ..CommitOptions::default()
        },
        cx,
    )
    .await
    .unwrap();
    assert_eq!(tip(&main, "HEAD^"), before);
}

#[gpui::test]
async fn a_relative_commit_template_is_read_from_the_worktree(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "topic");
    git(&main, &["config", "commit.template", ".template"]);
    write(&main, ".template", "main template\n");
    write(&linked, ".template", "linked template\n");

    let template = open(&linked, cx).load_commit_template().await.unwrap();

    assert_eq!(
        template.map(|template| template.template),
        Some("linked template\n".to_string())
    );
}

fn conflicting_linked_worktree(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "feature"]);
    commit_file(&main, "file.txt", "feature\n", "feature change");
    git(&main, &["checkout", "main"]);
    commit_file(&main, "file.txt", "main\n", "main change");
    let linked = sandbox.path("linked");
    git(&main, &["worktree", "add", text(&linked), "feature"]);
    (main, linked)
}

#[gpui::test]
async fn a_merge_conflict_in_a_linked_worktree_is_reported_only_there_and_aborts_cleanly(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let (main, linked) = conflicting_linked_worktree(&sandbox);
    let main_head = head(&main);
    let feature_head = head(&linked);
    let main_repository = open(&main, cx);
    let repository = open(&linked, cx);

    let outcome = repository
        .merge("main".to_string(), environment())
        .await
        .unwrap();

    assert!(matches!(outcome, MergeOutcome::Conflicted { .. }));
    assert_eq!(
        repository.operation_in_progress().await.unwrap(),
        Some(RepositoryOperation::Merge)
    );
    assert_eq!(main_repository.operation_in_progress().await.unwrap(), None);
    assert!(repository.merge_message().await.unwrap().contains("main"));
    assert_eq!(main_repository.merge_message().await, None);

    repository.merge_abort(environment()).await.unwrap();

    assert_eq!(repository.operation_in_progress().await.unwrap(), None);
    assert_eq!(head(&linked), feature_head);
    assert_eq!(read(&linked, "file.txt"), "feature\n");
    assert_eq!(head(&main), main_head);
    assert_eq!(porcelain(&main), "");
}

#[gpui::test]
async fn a_rebase_conflict_in_a_linked_worktree_is_resolved_and_continued_there(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let (main, linked) = conflicting_linked_worktree(&sandbox);
    let main_head = head(&main);
    let main_repository = open(&main, cx);
    let repository = open(&linked, cx);
    let start = RebaseAction::Start {
        upstream: "main".to_string(),
        branch: None,
        fork_point: false,
    };

    let outcome = repository.rebase(start, environment()).await.unwrap();

    assert!(matches!(outcome, RebaseOutcome::Conflicted { .. }));
    assert_eq!(
        repository.operation_in_progress().await.unwrap(),
        Some(RepositoryOperation::Rebase)
    );
    assert_eq!(main_repository.operation_in_progress().await.unwrap(), None);
    assert_eq!(
        repository.rebased_branch().await.unwrap().as_deref(),
        Some("feature")
    );
    assert_eq!(main_repository.rebased_branch().await.unwrap(), None);

    let unresolved = repository
        .rebase(RebaseAction::Continue, environment())
        .await
        .unwrap();
    assert!(matches!(unresolved, RebaseOutcome::Conflicted { .. }));
    assert_eq!(
        repository.operation_in_progress().await.unwrap(),
        Some(RepositoryOperation::Rebase)
    );

    write(&linked, "file.txt", "resolved\n");
    git(&linked, &["add", "file.txt"]);
    let outcome = repository
        .rebase(RebaseAction::Continue, environment())
        .await
        .unwrap();

    assert!(matches!(outcome, RebaseOutcome::Completed { .. }));
    assert_eq!(current_ref(&linked), "refs/heads/feature");
    assert_eq!(tip(&linked, "HEAD^"), main_head);
    assert_eq!(read(&linked, "file.txt"), "resolved\n");
    assert_eq!(head(&main), main_head);
}

#[gpui::test]
async fn rebasing_onto_a_branch_that_shares_its_name_with_a_tag_uses_the_branch(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["tag", "release"]);
    git(&main, &["checkout", "-b", "release"]);
    let release = commit_file(&main, "release.txt", "release\n", "release");
    git(&main, &["checkout", "-b", "topic", "main"]);
    commit_file(&main, "topic.txt", "topic\n", "topic");

    open(&main, cx)
        .rebase(
            RebaseAction::Start {
                upstream: "release".to_string(),
                branch: None,
                fork_point: false,
            },
            environment(),
        )
        .await
        .unwrap();

    assert_eq!(tip(&main, "HEAD^"), release);
    assert_eq!(current_ref(&main), "refs/heads/topic");
}

#[gpui::test]
async fn a_cherry_pick_conflict_in_a_linked_worktree_leaves_the_main_checkout_untouched(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let (main, linked) = conflicting_linked_worktree(&sandbox);
    let main_head = head(&main);
    let feature_head = head(&linked);
    let repository = open(&linked, cx);

    let outcome = repository
        .cherry_pick(vec![oid(&main_head)], environment())
        .await
        .unwrap();

    assert!(matches!(outcome, CherryPickOutcome::Conflicted { .. }));
    assert_eq!(open(&main, cx).operation_in_progress().await.unwrap(), None);

    repository
        .abort_operation(RepositoryOperation::CherryPick, environment())
        .await
        .unwrap();

    assert_eq!(head(&linked), feature_head);
    assert_eq!(porcelain(&linked), "");
    assert_eq!(head(&main), main_head);
}

#[gpui::test]
async fn cherry_picking_several_commits_applies_them_oldest_first(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "topic"]);
    let first = commit_file(&main, "topic.txt", "one\n", "first");
    let second = commit_file(&main, "topic.txt", "two\n", "second");
    git(&main, &["checkout", "main"]);
    commit_file(&main, "main.txt", "main\n", "main");

    let outcome = open(&main, cx)
        .cherry_pick(vec![oid(&second), oid(&first)], environment())
        .await
        .unwrap();

    assert!(matches!(outcome, CherryPickOutcome::Completed { .. }));
    assert_eq!(read(&main, "topic.txt"), "two\n");
    assert_eq!(
        git(&main, &["log", "-3", "--format=%s"]),
        "second\nfirst\nmain"
    );
}

#[gpui::test]
async fn cherry_picking_records_the_origin_only_for_published_commits(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "topic"]);
    let published = commit_file(&main, "published.txt", "published\n", "published");
    git(
        &main,
        &["update-ref", "refs/remotes/origin/main", &published],
    );
    let private = commit_file(&main, "private.txt", "private\n", "private");
    git(&main, &["checkout", "main"]);
    commit_file(&main, "main.txt", "main\n", "main");
    let repository = open(&main, cx);

    repository
        .cherry_pick(vec![oid(&published)], environment())
        .await
        .unwrap();
    assert!(
        git(&main, &["log", "-1", "--format=%b"])
            .contains(&format!("(cherry picked from commit {published})"))
    );

    repository
        .cherry_pick(vec![oid(&private)], environment())
        .await
        .unwrap();
    assert_eq!(git(&main, &["log", "-1", "--format=%b"]), "");
}

#[gpui::test]
async fn reverting_several_commits_undoes_them_newest_first(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let first = commit_file(&main, "file.txt", "one\n", "first");
    let second = commit_file(&main, "file.txt", "two\n", "second");

    let outcome = open(&main, cx)
        .revert_commits(vec![oid(&second), oid(&first)], environment())
        .await
        .unwrap();

    assert!(matches!(outcome, RevertOutcome::Completed { .. }));
    assert_eq!(read(&main, "file.txt"), "base\n");
    assert_eq!(tip(&main, "HEAD~2"), second);
}

#[gpui::test]
async fn a_conflicting_revert_is_finished_by_resolving_and_committing(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let first = commit_file(&main, "file.txt", "one\n", "first");
    let second = commit_file(&main, "file.txt", "two\n", "second");
    let repository = open(&main, cx);

    let outcome = repository
        .revert_commits(vec![oid(&first)], environment())
        .await
        .unwrap();
    assert!(matches!(outcome, RevertOutcome::Conflicted { .. }));
    assert_eq!(
        repository.operation_in_progress().await.unwrap(),
        Some(RepositoryOperation::Revert)
    );

    write(&main, "file.txt", "resolved\n");
    repository
        .mark_conflicts_resolved(vec![repo_path("file.txt")], Vec::new(), environment())
        .await
        .unwrap();
    commit(
        &repository,
        "Revert first",
        None,
        CommitOptions::default(),
        cx,
    )
    .await
    .unwrap();

    assert_eq!(repository.operation_in_progress().await.unwrap(), None);
    assert_eq!(tip(&main, "HEAD^"), second);
    assert_eq!(read(&main, "file.txt"), "resolved\n");
}

#[gpui::test]
async fn reverting_a_merge_commit_fails_without_changing_anything(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "feature"]);
    commit_file(&main, "feature.txt", "feature\n", "feature");
    git(&main, &["checkout", "main"]);
    git(&main, &["merge", "--no-ff", "-m", "merge", "feature"]);
    let merge = head(&main);
    let repository = open(&main, cx);

    repository
        .revert_commits(vec![oid(&merge)], environment())
        .await
        .unwrap_err();

    assert_eq!(head(&main), merge);
    assert_eq!(porcelain(&main), "");
    assert_eq!(repository.operation_in_progress().await.unwrap(), None);
}

#[gpui::test]
async fn soft_and_mixed_resets_keep_the_working_tree(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let base = head(&main);
    let changed = commit_file(&main, "file.txt", "changed\n", "changed");
    let repository = open(&main, cx);

    repository
        .reset(base.clone(), ResetMode::Soft, environment())
        .await
        .unwrap();
    assert_eq!(head(&main), base);
    assert_eq!(porcelain(&main), "M  file.txt");

    git(&main, &["reset", "--hard", &changed]);
    repository
        .reset(base.clone(), ResetMode::Mixed, environment())
        .await
        .unwrap();
    assert_eq!(head(&main), base);
    assert_eq!(porcelain(&main), " M file.txt");
    assert_eq!(read(&main, "file.txt"), "changed\n");
}

#[gpui::test]
async fn a_keep_reset_preserves_unrelated_changes_and_refuses_to_overwrite_others(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "other.txt", "other\n", "other");
    let base = head(&main);
    let changed = commit_file(&main, "file.txt", "changed\n", "changed");
    write(&main, "file.txt", "dirty\n");
    let repository = open(&main, cx);

    repository
        .reset(base.clone(), ResetMode::Keep, environment())
        .await
        .unwrap_err();
    assert_eq!(head(&main), changed);
    assert_eq!(read(&main, "file.txt"), "dirty\n");

    git(&main, &["checkout", "--", "file.txt"]);
    write(&main, "other.txt", "dirty\n");
    repository
        .reset(base.clone(), ResetMode::Keep, environment())
        .await
        .unwrap();
    assert_eq!(head(&main), base);
    assert_eq!(read(&main, "other.txt"), "dirty\n");
    assert_eq!(read(&main, "file.txt"), "base\n");
}

#[gpui::test]
async fn a_hard_reset_in_a_linked_worktree_moves_only_its_branch(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let base = head(&main);
    let main_tip = commit_file(&main, "file.txt", "main\n", "main");
    let linked = sandbox.path("linked");
    add_worktree(&main, &linked, "topic");
    write(&main, "file.txt", "main dirty\n");

    open(&linked, cx)
        .reset(base.clone(), ResetMode::Hard, environment())
        .await
        .unwrap();

    assert_eq!(head(&linked), base);
    assert_eq!(head(&main), main_tip);
    assert_eq!(read(&main, "file.txt"), "main dirty\n");
}

#[gpui::test]
async fn staging_records_deletions_renames_and_oddly_named_new_files(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "old name.txt", "renamed\n", "add");
    fs::rename(main.join("old name.txt"), main.join("новое имя.txt")).unwrap();
    fs::remove_file(main.join("file.txt")).unwrap();
    write(&main, "say \"hi\".txt", "quoted\n");
    write(&main, "pages/[id].tsx", "route\n");
    let repository = open(&main, cx);

    repository
        .stage_paths(
            [
                "old name.txt",
                "новое имя.txt",
                "file.txt",
                "say \"hi\".txt",
                "pages/[id].tsx",
            ]
            .map(repo_path)
            .to_vec(),
            environment(),
        )
        .await
        .unwrap();

    assert_eq!(git(&main, &["diff", "--name-only"]), "");
    let mut tracked = git(&main, &["ls-files", "-z"])
        .split_terminator('\0')
        .map(str::to_string)
        .collect::<Vec<_>>();
    tracked.sort();
    assert_eq!(
        tracked,
        ["pages/[id].tsx", "say \"hi\".txt", "новое имя.txt"]
    );
}

#[gpui::test]
async fn unstaging_before_the_first_commit_leaves_the_file_untracked(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let path = sandbox.path("empty");
    fs::create_dir_all(&path).unwrap();
    git(&path, &["init", "-b", "main"]);
    write(&path, "new.txt", "new\n");
    git(&path, &["add", "new.txt"]);

    open(&path, cx)
        .unstage_paths(vec![repo_path("new.txt")], environment())
        .await
        .unwrap();

    assert_eq!(porcelain(&path), "?? new.txt");
    assert_eq!(read(&path, "new.txt"), "new\n");
}

#[gpui::test]
async fn unstaging_a_deletion_leaves_the_file_deleted_on_disk(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["rm", "file.txt"]);

    open(&main, cx)
        .unstage_paths(vec![repo_path("file.txt")], environment())
        .await
        .unwrap();

    assert_eq!(porcelain(&main), " D file.txt");
    assert!(!main.join("file.txt").exists());
}

#[gpui::test]
async fn discarding_a_deleted_file_restores_it_and_keeps_other_changes(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "other.txt", "other\n", "other");
    fs::remove_file(main.join("file.txt")).unwrap();
    write(&main, "other.txt", "modified\n");

    open(&main, cx)
        .checkout_files(
            "HEAD".to_string(),
            vec![repo_path("file.txt")],
            environment(),
        )
        .await
        .unwrap();

    assert_eq!(read(&main, "file.txt"), "base\n");
    assert_eq!(read(&main, "other.txt"), "modified\n");
}

#[gpui::test]
async fn writing_index_text_stages_it_without_touching_the_file(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "file.txt", "working\n");
    let repository = open(&main, cx);

    repository
        .set_index_text(
            repo_path("file.txt"),
            Some(b"partially staged\n".to_vec()),
            environment(),
            true,
        )
        .await
        .unwrap();
    assert_eq!(git(&main, &["show", ":file.txt"]), "partially staged");
    assert!(git(&main, &["ls-files", "--stage", "file.txt"]).starts_with("100644 "));
    assert_eq!(read(&main, "file.txt"), "working\n");

    repository
        .set_index_text(repo_path("file.txt"), None, environment(), false)
        .await
        .unwrap();
    assert_eq!(git(&main, &["ls-files", "file.txt"]), "");
    assert_eq!(read(&main, "file.txt"), "working\n");
}

#[gpui::test]
async fn status_distinguishes_staged_unstaged_untracked_and_ignored_files(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "both.txt", "both\n", "both");
    commit_file(&main, "removed.txt", "removed\n", "removed");
    commit_file(&main, ".gitignore", "ignored.txt\n", "ignore");
    write(&main, "file.txt", "unstaged\n");
    write(&main, "both.txt", "staged\n");
    git(&main, &["add", "both.txt"]);
    write(&main, "both.txt", "unstaged\n");
    fs::remove_file(main.join("removed.txt")).unwrap();
    write(&main, "added.txt", "added\n");
    git(&main, &["add", "added.txt"]);
    write(&main, "новая папка/new file.txt", "new\n");
    write(&main, "ignored.txt", "ignored\n");

    assert_eq!(
        statuses(&open(&main, cx), &[]).await,
        [
            (
                "added.txt".to_string(),
                FileStatus::index(StatusCode::Added)
            ),
            (
                "both.txt".to_string(),
                TrackedStatus {
                    index_status: StatusCode::Modified,
                    worktree_status: StatusCode::Modified,
                }
                .into()
            ),
            (
                "file.txt".to_string(),
                FileStatus::worktree(StatusCode::Modified)
            ),
            (
                "removed.txt".to_string(),
                FileStatus::worktree(StatusCode::Deleted)
            ),
            (
                "новая папка/new file.txt".to_string(),
                FileStatus::Untracked
            ),
        ]
    );
}

#[gpui::test]
async fn status_limited_to_a_directory_reports_only_that_directory(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "inside/new.txt", "inside\n");
    write(&main, "outside.txt", "outside\n");

    assert_eq!(
        statuses(&open(&main, cx), &[repo_path("inside")]).await,
        [("inside/new.txt".to_string(), FileStatus::Untracked)]
    );
}

#[gpui::test]
async fn blame_attributes_committed_lines_and_skips_unsaved_ones(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let first = commit_file(&main, "lines.txt", "one\ntwo\n", "first");
    let second = commit_file(&main, "lines.txt", "one\nTWO\n", "second");

    let blame = open(&main, cx)
        .blame(
            repo_path("lines.txt"),
            Rope::from("unsaved\none\nTWO\n"),
            LineEnding::Unix,
        )
        .await
        .unwrap();

    assert_eq!(
        blame
            .entries
            .iter()
            .map(|entry| (entry.range.clone(), entry.sha))
            .collect::<Vec<_>>(),
        [(1..2, oid(&first)), (2..3, oid(&second))]
    );
    assert!(blame.messages[&oid(&second)].contains("second"));
}

/// Commits `file.txt` with an author and a message in Latin-1 that declare no encoding, as
/// repositories converted from other systems have them. `git commit` would convert the text.
fn commit_latin1(directory: &Path) -> String {
    write(directory, "file.txt", "base\nlatin\n");
    git(directory, &["add", "file.txt"]);
    let tree = git(directory, &["write-tree"]);
    let mut commit = format!("tree {tree}\nparent {}\n", head(directory)).into_bytes();
    for role in ["author", "committer"] {
        commit.extend_from_slice(role.as_bytes());
        commit.extend_from_slice(b" Ren\xe9 <rene@example.com> 1700000000 +0000\n");
    }
    commit.extend_from_slice(b"\ncaf\xe9 opened\n");
    let object = directory.join(".git").join("latin1-commit");
    fs::write(&object, commit).unwrap();
    let sha = git(
        directory,
        &["hash-object", "-t", "commit", "-w", text(&object)],
    );
    git(directory, &["reset", "--soft", &sha]);
    sha
}

#[gpui::test]
async fn blame_survives_a_commit_whose_author_is_not_utf8(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let base = head(&main);
    let latin1 = commit_latin1(&main);

    let blame = open(&main, cx)
        .blame(
            repo_path("file.txt"),
            Rope::from("base\nlatin\n"),
            LineEnding::Unix,
        )
        .await
        .unwrap();

    assert_eq!(
        blame
            .entries
            .iter()
            .map(|entry| (entry.range.clone(), entry.sha, entry.author.as_deref()))
            .collect::<Vec<_>>(),
        [
            (0..1, oid(&base), Some("Test Author")),
            (1..2, oid(&latin1), Some("Ren\u{fffd}")),
        ]
    );
}

#[gpui::test]
async fn a_head_commit_that_is_not_utf8_is_still_shown(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let latin1 = commit_latin1(&main);

    let details = open(&main, cx).show("HEAD".to_string()).await.unwrap();

    assert_eq!(details.sha.as_ref(), latin1);
    assert_eq!(details.author_name.as_ref(), "Ren\u{fffd}");
    assert_eq!(details.message.trim_end(), "caf\u{fffd} opened");
}

#[gpui::test]
async fn blame_of_an_untracked_or_unborn_file_is_empty(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "new.txt", "new\n");
    let unborn = sandbox.path("unborn");
    fs::create_dir_all(&unborn).unwrap();
    git(&unborn, &["init", "-b", "main"]);
    write(&unborn, "new.txt", "new\n");

    for directory in [main, unborn] {
        let blame = open(&directory, cx)
            .blame(repo_path("new.txt"), Rope::from("new\n"), LineEnding::Unix)
            .await
            .unwrap();
        assert!(blame.entries.is_empty());
    }
}

#[gpui::test]
async fn blame_and_history_follow_a_renamed_file(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let original = commit_file(&main, "before.txt", "one\ntwo\nthree\n", "create");
    git(&main, &["mv", "before.txt", "after.txt"]);
    git(&main, &["commit", "-m", "rename"]);
    let repository = open(&main, cx);

    let blame = repository
        .blame_at_revision(repo_path("after.txt"), oid(&head(&main)))
        .await
        .unwrap();

    assert_eq!(blame.entries.len(), 1);
    assert_eq!(blame.entries[0].sha, oid(&original));
    assert_eq!(blame.entries[0].filename, "before.txt");
    assert_eq!(
        graph_length(&repository, LogSource::Path(repo_path("after.txt"))).await,
        2
    );
}

#[gpui::test]
async fn file_history_lists_the_files_changed_together_newest_first(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "a.txt", "one\n");
    write(&main, "b.txt", "one\n");
    git(&main, &["add", "a.txt", "b.txt"]);
    git(&main, &["commit", "-m", "together"]);
    commit_file(&main, "a.txt", "two\n", "alone");

    let history = open(&main, cx)
        .file_history_changed_files(vec![repo_path("a.txt")], 10)
        .await
        .unwrap();

    assert_eq!(history.len(), 1);
    assert_eq!(
        history[0].file_sets,
        [
            vec![repo_path("a.txt")],
            vec![repo_path("a.txt"), repo_path("b.txt")]
        ]
    );
}

#[gpui::test]
async fn diff_stats_separate_staged_from_unstaged_changes(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "file.txt", "base\nstaged\n");
    git(&main, &["add", "file.txt"]);
    write(&main, "file.txt", "base\nstaged\nunstaged\nmore\n");
    let repository = open(&main, cx);

    for (kind, added) in [
        (DiffStatType::HeadToIndex, 1),
        (DiffStatType::IndexToWorktree, 2),
        (DiffStatType::HeadToWorktree, 3),
    ] {
        let stat = repository.diff_stat(kind, &[]).await.unwrap();
        assert_eq!(
            stat.entries.to_vec(),
            [(repo_path("file.txt"), DiffStat { added, deleted: 0 })]
        );
    }
}

#[cfg(unix)]
#[gpui::test]
#[allow(clippy::disallowed_methods)]
async fn a_file_name_that_is_not_utf8_keeps_the_diff_stats_of_other_files(cx: &mut TestAppContext) {
    use std::os::unix::ffi::OsStrExt as _;

    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let blob = tip(&main, "HEAD:file.txt");
    // macOS cannot create such a file, but a cloned repository can still contain it.
    let mut entry = format!("100644,{blob},").into_bytes();
    entry.extend_from_slice(b"caf\xe9.txt");
    let added = std::process::Command::new("git")
        .args(["update-index", "--add", "--cacheinfo"])
        .arg(OsStr::from_bytes(&entry))
        .current_dir(&main)
        .envs(scenario_git_envs())
        .status()
        .unwrap();
    assert!(added.success());
    git(&main, &["commit", "-m", "latin1 name"]);
    write(&main, "file.txt", "base\nmore\n");
    let repository = open(&main, cx);

    for kind in [DiffStatType::HeadToWorktree, DiffStatType::IndexToWorktree] {
        let stat = repository.diff_stat(kind, &[]).await.unwrap();
        assert!(
            stat.entries.contains(&(
                repo_path("file.txt"),
                DiffStat {
                    added: 1,
                    deleted: 0
                }
            )),
            "{:?}",
            stat.entries
        );
    }
}

#[gpui::test]
async fn diff_stats_work_without_head_and_with_user_diff_configuration(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.path("unborn");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-b", "main"]);
    configure_test_repository(
        &main.join(".git"),
        "Test Committer",
        "committer@example.com",
    );
    for (key, value) in [
        ("diff.external", "false"),
        ("color.diff", "always"),
        ("color.ui", "always"),
        ("core.quotePath", "true"),
        ("diff.noprefix", "true"),
    ] {
        git(&main, &["config", key, value]);
    }
    write(&main, "staged.txt", "one\ntwo\n");
    git(&main, &["add", "staged.txt"]);
    write(&main, "staged_then_modified.txt", "staged\n");
    git(&main, &["add", "staged_then_modified.txt"]);
    write(&main, "staged_then_modified.txt", "worktree\nmore\n");
    let repository = open(&main, cx);

    let head_to_worktree = repository
        .diff_stat(DiffStatType::HeadToWorktree, &[])
        .await
        .unwrap();
    let head_to_index = repository
        .diff_stat(DiffStatType::HeadToIndex, &[])
        .await
        .unwrap();
    let index_to_worktree = repository
        .diff_stat(DiffStatType::IndexToWorktree, &[])
        .await
        .unwrap();

    assert_eq!(
        head_to_worktree.entries.to_vec(),
        vec![
            (
                repo_path("staged.txt"),
                DiffStat {
                    added: 2,
                    deleted: 0
                }
            ),
            (
                repo_path("staged_then_modified.txt"),
                DiffStat {
                    added: 2,
                    deleted: 0
                }
            ),
        ]
    );
    assert_eq!(
        head_to_index.entries.to_vec(),
        vec![
            (
                repo_path("staged.txt"),
                DiffStat {
                    added: 2,
                    deleted: 0
                }
            ),
            (
                repo_path("staged_then_modified.txt"),
                DiffStat {
                    added: 1,
                    deleted: 0
                }
            ),
        ]
    );
    assert_eq!(
        index_to_worktree.entries.to_vec(),
        vec![(
            repo_path("staged_then_modified.txt"),
            DiffStat {
                added: 2,
                deleted: 1
            }
        )]
    );
}

#[gpui::test]
async fn a_merge_base_diff_shows_only_what_the_branch_changed(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "feature"]);
    commit_file(&main, "feature.txt", "from feature\n", "feature");
    git(&main, &["checkout", "main"]);
    commit_file(&main, "main.txt", "from main\n", "main");
    git(&main, &["checkout", "feature"]);
    write(&main, "file.txt", "uncommitted\n");

    let diff = open(&main, cx)
        .diff(DiffType::MergeBase {
            base_ref: "main".into(),
        })
        .await
        .unwrap();

    assert!(diff.contains("+from feature"), "{diff}");
    assert!(diff.contains("+uncommitted"), "{diff}");
    assert!(!diff.contains("from main"), "{diff}");
}

#[cfg(unix)]
fn write_executable(directory: &Path, file: &str, contents: &str) {
    use std::os::unix::fs::PermissionsExt as _;

    write(directory, file, contents);
    fs::set_permissions(directory.join(file), fs::Permissions::from_mode(0o755)).unwrap();
}

/// Waits at most 10 seconds, on real time, because it waits for another program.
#[cfg(unix)]
fn appears(path: &Path) -> bool {
    for _ in 0..100 {
        if path.exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

#[cfg(unix)]
#[gpui::test]
async fn git_ends_while_a_program_that_a_hook_started_still_runs(cx: &mut TestAppContext) {
    for (operation, hook) in [
        ("commit", "post-commit"),
        ("push", "pre-push"),
        ("pull", "post-merge"),
    ] {
        let sandbox = Sandbox::new(cx);
        let remotes = sandbox.remotes();
        let running = sandbox.path("running");
        let finished = sandbox.path("finished");
        fs::write(&running, "").unwrap();
        // The program gives up after 10 seconds, so that a Flint that waits for it fails the test
        // instead of hanging it.
        write_executable(
            &remotes.local,
            &format!(".git/hooks/{hook}"),
            &format!(
                "#!/bin/sh
echo 'printed by the hook' >&2
(
    for _ in $(seq 100); do
        [ -e '{running}' ] || break
        sleep 0.1
    done
    rm -f '{running}'
    echo 'printed later' >&2 && touch '{finished}'
) &
",
                running = text(&running),
                finished = text(&finished),
            ),
        );
        let repository = open(&remotes.local, cx);
        repository.set_trusted(true);

        match operation {
            "commit" => {
                write(&remotes.local, "file.txt", "changed\n");
                git(&remotes.local, &["add", "file.txt"]);
                commit(&repository, "change", None, CommitOptions::default(), cx)
                    .await
                    .unwrap();
                assert_eq!(git(&remotes.local, &["log", "-1", "--format=%s"]), "change");
            }
            "push" => {
                git(&remotes.local, &["commit", "--allow-empty", "-m", "ours"]);
                let output = push(&repository, "main", "origin", None, cx).await.unwrap();
                assert!(
                    output.stderr.contains("printed by the hook"),
                    "{}",
                    output.stderr
                );
                assert_eq!(tip(&remotes.remote, "main"), head(&remotes.local));
            }
            _ => {
                let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
                git(&remotes.teammate, &["push", "origin", "main"]);
                pull(&repository, false, cx).await.unwrap();
                assert_eq!(head(&remotes.local), theirs);
            }
        }

        assert!(
            running.exists(),
            "{operation} waited for the program that {hook} started"
        );
        fs::remove_file(&running).unwrap();
        assert!(
            appears(&finished),
            "the program that {hook} started did not survive {operation}"
        );
    }
}

/// Makes `local` reach its remote through a program that, like `ssh`, asks for the passphrase of
/// a key until it is right.
#[cfg(unix)]
fn environment_with_protected_key(sandbox: &Sandbox, remotes: &Remotes) -> HashMap<String, String> {
    let url = format!("ssh://server{}", text(&remotes.remote));
    git(&remotes.local, &["remote", "set-url", "origin", &url]);
    write_executable(
        &sandbox.root,
        "ssh",
        r#"#!/bin/sh
socket=$(sed -n 's/.*--askpass=\([^ ]*\).*/\1/p' "$SSH_ASKPASS")
eval "socket=$socket"
for _ in 1 2 3; do
    passphrase=$(perl -MIO::Socket::UNIX -e 'my $peer = IO::Socket::UNIX->new(Peer => $ARGV[0]) or exit 1; syswrite($peer, "Enter passphrase for key: \0"); local $/; print <$peer>' "$socket")
    if [ "$passphrase" = right ]; then
        eval "exec $2"
    fi
done
exit 1
"#,
    );
    let mut environment = scenario_git_envs();
    environment.insert(
        "GIT_SSH_COMMAND".to_string(),
        text(&sandbox.path("ssh")).to_string(),
    );
    environment.insert("GIT_SSH_VARIANT".to_string(), "simple".to_string());
    environment
}

#[cfg(unix)]
#[gpui::test]
async fn a_pull_asks_for_each_password_once(cx: &mut TestAppContext) {
    for (answers, rebase) in [
        (vec!["right"], false),
        (vec!["right"], true),
        (vec!["wrong", "right"], false),
    ] {
        let sandbox = Sandbox::new(cx);
        let remotes = sandbox.remotes();
        let environment = environment_with_protected_key(&sandbox, &remotes);
        let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
        git(&remotes.teammate, &["push", "origin", "main"]);
        let prompts = Arc::new(Mutex::new(Vec::new()));
        let delegate = AskPassDelegate::new(&mut cx.to_async(), {
            let prompts = prompts.clone();
            let answers = answers.clone();
            move |prompt, answer, _| {
                let mut prompts = prompts.lock();
                let typed = answers.get(prompts.len()).copied().unwrap_or("right");
                prompts.push(prompt);
                answer.send(typed.try_into().unwrap()).ok();
            }
        });

        open(&remotes.local, cx)
            .pull(
                Some("main".to_string()),
                "origin".to_string(),
                rebase,
                delegate,
                Arc::new(environment),
                cx.to_async(),
            )
            .await
            .unwrap();

        assert_eq!(head(&remotes.local), theirs);
        let prompts = prompts.lock();
        assert_eq!(
            prompts.len(),
            answers.len(),
            "the user would answer {answers:?} and was asked for {prompts:?}"
        );
    }
}
