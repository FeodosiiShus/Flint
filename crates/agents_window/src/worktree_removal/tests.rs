//! All of these run the real Git in a temporary folder.

use std::fs;

use gpui::TestAppContext;
use tempfile::TempDir;

use super::*;
use crate::usage::SystemCommandRunner;

struct Repository {
    commands: SystemCommandRunner,
    main: PathBuf,
    worktree: PathBuf,
    _folder: TempDir,
}

fn run(directory: &Path, arguments: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(directory)
        .args(arguments)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("git prints text")
}

impl Repository {
    /// A clone with the pushed branch `feature` checked out in a worktree.
    fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().expect("a temporary folder");
        let base = folder.path().canonicalize().expect("it exists");
        run(&base, &["init", "--bare", "-b", "main", "remote.git"]);
        run(&base, &["clone", "remote.git", "main"]);
        let main = base.join("main");
        for (key, value) in [
            ("user.name", "test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.excludesFile", ""),
        ] {
            run(&main, &["config", key, value]);
        }
        run(&main, &["checkout", "-B", "main"]);
        fs::write(main.join("a.txt"), "a\n").expect("written");
        fs::write(main.join(".gitignore"), ".env\ntarget/\n").expect("written");
        run(&main, &["add", "."]);
        run(&main, &["commit", "-m", "First"]);
        run(&main, &["push", "-u", "origin", "main"]);
        let worktree = base.join("my feature");
        run(
            &main,
            &["worktree", "add", "-b", "feature", "../my feature"],
        );
        fs::write(worktree.join("b.txt"), "b\n").expect("written");
        run(&worktree, &["add", "."]);
        run(&worktree, &["commit", "-m", "Second"]);
        run(&worktree, &["push", "-u", "origin", "feature"]);
        Self {
            commands: SystemCommandRunner::new(cx.executor()),
            main,
            worktree,
            _folder: folder,
        }
    }

    async fn inspect(&self) -> Result<Removal, Obstacle> {
        inspect(&self.commands, &self.worktree)
            .await
            .expect("git answers")
    }

    async fn obstacle(&self) -> Obstacle {
        self.inspect().await.expect_err("the worktree has to stay")
    }

    fn has_branch(&self, name: &str) -> bool {
        !run(&self.main, &["branch", "--list", name])
            .trim()
            .is_empty()
    }
}

#[gpui::test]
async fn a_pushed_worktree_goes_with_its_branch(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    let removal = repository.inspect().await.expect("nothing is lost");
    assert_eq!(removal.branch, BranchFate::Deleted("feature".into()));
    assert_eq!(removal.ignored, Vec::<String>::new());
    let outcome = remove(&repository.commands, &removal)
        .await
        .expect("it is removed");
    assert_eq!(
        outcome,
        Outcome::Removed {
            branch_problem: None
        }
    );
    assert!(!repository.worktree.exists());
    assert!(!repository.has_branch("feature"));
    assert!(repository.main.join("a.txt").exists());
}

#[gpui::test]
async fn ignored_files_are_named_before_they_go(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    fs::create_dir(repository.worktree.join("target")).expect("created");
    fs::write(repository.worktree.join("target/app"), "").expect("written");
    fs::write(repository.worktree.join(".env"), "KEY=1").expect("written");
    let removal = repository.inspect().await.expect("Git would let it go");
    assert_eq!(removal.ignored, [".env", "target/"]);
    let description = removal.description();
    assert!(description.contains("• .env\n• target/"), "{description}");
    assert!(description.contains("feature is deleted"), "{description}");
}

#[gpui::test]
async fn a_worktree_that_changed_since_is_left_alone(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    let agreed = repository.inspect().await.expect("nothing is lost");
    fs::write(repository.worktree.join(".env"), "KEY=1").expect("written");
    let outcome = remove(&repository.commands, &agreed)
        .await
        .expect("git answers");
    let Outcome::Changed(found) = outcome else {
        panic!("the user has not seen .env: {outcome:?}");
    };
    assert_eq!(found.expect("it may go").ignored, [".env"]);
    assert!(repository.worktree.join(".env").exists());
    assert!(repository.has_branch("feature"));
}

#[gpui::test]
async fn changed_staged_and_new_files_keep_the_worktree(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    // Settings that hide new files from the user hide them from nobody else.
    run(
        &repository.main,
        &["config", "status.showUntrackedFiles", "no"],
    );
    fs::create_dir(repository.worktree.join("new")).expect("created");
    fs::write(repository.worktree.join("new/file name.txt"), "").expect("written");
    assert_eq!(
        repository.obstacle().await,
        Obstacle::Uncommitted(vec!["new/file name.txt".into()])
    );
    fs::remove_dir_all(repository.worktree.join("new")).expect("removed");

    fs::write(repository.worktree.join("a.txt"), "changed\n").expect("written");
    assert_eq!(
        repository.obstacle().await,
        Obstacle::Uncommitted(vec!["a.txt".into()])
    );
    run(&repository.worktree, &["checkout", "a.txt"]);

    run(&repository.worktree, &["mv", "a.txt", "c.txt"]);
    assert_eq!(
        repository.obstacle().await,
        Obstacle::Uncommitted(vec!["c.txt".into()])
    );
}

#[gpui::test]
async fn changes_git_does_not_report_keep_the_worktree(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    for (flag, undo) in [
        ("--assume-unchanged", "--no-assume-unchanged"),
        ("--skip-worktree", "--no-skip-worktree"),
    ] {
        run(&repository.worktree, &["update-index", flag, "a.txt"]);
        fs::write(repository.worktree.join("a.txt"), "local\n").expect("written");
        assert_eq!(
            repository.obstacle().await,
            Obstacle::Unreported(vec!["a.txt".into()])
        );
        run(&repository.worktree, &["update-index", undo, "a.txt"]);
        run(&repository.worktree, &["checkout", "a.txt"]);
    }
}

#[gpui::test]
async fn a_branch_with_unpushed_commits_stays(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    fs::write(repository.worktree.join("b.txt"), "more\n").expect("written");
    run(&repository.worktree, &["commit", "-am", "Only here"]);
    let removal = repository.inspect().await.expect("the branch keeps it");
    let BranchFate::KeptUnpushed { branch, commits } = &removal.branch else {
        panic!("the branch has to stay: {removal:?}");
    };
    assert_eq!(branch, "feature");
    assert_eq!(commits.len(), 1);
    assert!(commits[0].ends_with(" Only here"), "{commits:?}");
    assert!(removal.description().contains("Only here"));

    remove(&repository.commands, &removal)
        .await
        .expect("it is removed");
    assert!(!repository.worktree.exists());
    assert_eq!(
        run(&repository.main, &["log", "-1", "--format=%s", "feature"]).trim(),
        "Only here"
    );
}

#[gpui::test]
async fn commits_on_no_branch_keep_the_worktree(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    run(&repository.worktree, &["checkout", "--detach"]);
    assert_eq!(
        repository.inspect().await.expect("nothing is lost").branch,
        BranchFate::Detached
    );
    fs::write(repository.worktree.join("b.txt"), "more\n").expect("written");
    run(&repository.worktree, &["commit", "-am", "Adrift"]);
    let Obstacle::DetachedCommits(commits) = repository.obstacle().await else {
        panic!("the commit would be lost");
    };
    assert!(commits[0].ends_with(" Adrift"), "{commits:?}");
}

#[gpui::test]
async fn the_repository_itself_and_locked_worktrees_stay(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    assert_eq!(
        inspect(&repository.commands, &repository.main)
            .await
            .expect("git answers"),
        Err(Obstacle::MainWorktree)
    );
    run(&repository.main, &["worktree", "lock", "../my feature"]);
    assert_eq!(repository.obstacle().await, Obstacle::Locked);
}

#[gpui::test]
async fn a_worktree_with_another_one_inside_stays(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    // Git ignores the folder, so that its status says nothing about the changes there.
    let inner = repository.worktree.join("target/inner");
    run(
        &repository.worktree,
        &["worktree", "add", "-b", "inner", "target/inner"],
    );
    assert_eq!(
        repository.obstacle().await,
        Obstacle::ContainsWorktree(inner)
    );
}

#[gpui::test]
async fn an_unfinished_merge_keeps_the_worktree(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    fs::write(repository.main.join("c.txt"), "c\n").expect("written");
    run(&repository.main, &["add", "."]);
    run(&repository.main, &["commit", "-m", "Third"]);
    run(
        &repository.worktree,
        &["merge", "--no-commit", "--no-ff", "main"],
    );
    assert_eq!(
        repository.obstacle().await,
        Obstacle::UnfinishedOperation("merge")
    );
}

#[gpui::test]
async fn the_default_branch_stays(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    run(&repository.main, &["checkout", "-b", "aside"]);
    run(&repository.worktree, &["checkout", "main"]);
    assert_eq!(
        repository.inspect().await.expect("nothing is lost").branch,
        BranchFate::KeptDefault("main".into())
    );
}
