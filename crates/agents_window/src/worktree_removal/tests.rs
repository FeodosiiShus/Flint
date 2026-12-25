//! All of these run the real Git in a temporary folder.

use std::{collections::BTreeMap, fs, sync::Arc};

use async_trait::async_trait;
use gpui::{Entity, TestAppContext, VisualTestContext};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::{
    NewAgentSession,
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    tests::window::{init, open},
    thread::StartOptions,
    usage::SystemCommandRunner,
};

/// The real Git, and a `gh` that gives a prepared answer, so that no test asks GitHub.
struct GitAndGitHub {
    git: SystemCommandRunner,
    gh: Mutex<Result<String, String>>,
}

#[async_trait]
impl CommandRunner for GitAndGitHub {
    async fn run(&self, program: &str, _: &[&str], _: Duration) -> Result<String> {
        anyhow::bail!("{program} needs a folder")
    }

    async fn run_in(
        &self,
        directory: &Path,
        program: &str,
        arguments: &[&str],
        timeout: Duration,
    ) -> Result<String> {
        match program {
            "git" => {
                self.git
                    .run_in(directory, program, arguments, timeout)
                    .await
            }
            "gh" => self.gh.lock().clone().map_err(anyhow::Error::msg),
            _ => anyhow::bail!("unexpected {program}"),
        }
    }
}

struct Repository {
    commands: Arc<GitAndGitHub>,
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
            commands: Arc::new(GitAndGitHub {
                git: SystemCommandRunner::new(cx.executor()),
                gh: Mutex::new(Err("running gh: No such file or directory".into())),
            }),
            main,
            worktree,
            _folder: folder,
        }
    }

    async fn inspect(&self) -> Result<Removal, Obstacle> {
        inspect(self.commands.as_ref(), &self.worktree)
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
    let outcome = remove(repository.commands.as_ref(), &removal)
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
    let outcome = remove(repository.commands.as_ref(), &agreed)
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
async fn unpushed_commits_keep_the_worktree(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    fs::write(repository.worktree.join("b.txt"), "more\n").expect("written");
    run(&repository.worktree, &["commit", "-am", "Only here"]);
    let obstacle = repository.obstacle().await;
    let Obstacle::Unpushed { branch, commits } = &obstacle else {
        panic!("the commit is only here: {obstacle:?}");
    };
    assert_eq!(branch, "feature");
    assert_eq!(commits.len(), 1);
    assert!(commits[0].ends_with(" Only here"), "{commits:?}");
    assert!(obstacle.description().contains("Only here"));

    run(&repository.worktree, &["push"]);
    assert!(repository.inspect().await.is_ok());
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
        inspect(repository.commands.as_ref(), &repository.main)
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

impl Repository {
    /// The pull request was squashed, its branch deleted and that fetched. Returns its last
    /// commit, which no remote branch has any more.
    fn squash_merge(&self) -> String {
        let commit = run(&self.worktree, &["rev-parse", "HEAD"]);
        run(&self.main, &["push", "origin", "--delete", "feature"]);
        run(&self.main, &["fetch", "--prune"]);
        commit.trim().to_string()
    }

    fn github_says(&self, state: &str, head: &str) {
        *self.commands.gh.lock() = Ok(json!({
            "number": 7, "title": "Second", "url": "https://github.com/o/r/pull/7",
            "state": state, "isDraft": false, "headRefOid": head, "statusCheckRollup": [],
        })
        .to_string());
    }
}

#[gpui::test]
async fn a_merged_pull_request_with_the_same_commit_lets_the_worktree_go(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    let commit = repository.squash_merge();
    repository.github_says("MERGED", &commit);
    let removal = repository.inspect().await.expect("GitHub has everything");
    assert_eq!(
        removal.branch,
        BranchFate::KeptMerged {
            branch: "feature".into(),
            pull_request: 7
        }
    );
    let description = removal.description();
    assert!(
        description.contains("Pull request #7 is merged"),
        "{description}"
    );
    remove(repository.commands.as_ref(), &removal)
        .await
        .expect("it is removed");
    assert!(!repository.worktree.exists());
    assert_eq!(
        run(&repository.main, &["rev-parse", "feature"]).trim(),
        commit,
        "the local branch stays"
    );
}

#[gpui::test]
async fn without_a_clear_answer_from_github_the_worktree_stays(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    let commit = repository.squash_merge();
    let parent = run(&repository.worktree, &["rev-parse", "HEAD~"]);
    let refused = async |case: &str| {
        assert!(
            matches!(repository.inspect().await, Err(Obstacle::Unpushed { .. })),
            "{case}"
        );
    };
    refused("gh is not installed").await;
    *repository.commands.gh.lock() = Err("error connecting to api.github.com".into());
    refused("there is no connection").await;
    *repository.commands.gh.lock() = Err("no pull requests found for branch \"feature\"".into());
    refused("there is no pull request").await;
    for answer in [
        "",
        "null",
        "{}",
        "<html>Sign in</html>",
        r#"{"state":"MERGED"}"#,
    ] {
        *repository.commands.gh.lock() = Ok(answer.into());
        refused(answer).await;
    }
    repository.github_says("SOMETHING_NEW", &commit);
    refused("the state is unknown").await;
    repository.github_says("OPEN", &commit);
    refused("it is open").await;
    repository.github_says("CLOSED", &commit);
    refused("it was closed without a merge").await;
    repository.github_says("MERGED", parent.trim());
    refused("the last commit is another one").await;
    repository.github_says("MERGED", &commit[..12]);
    refused("the commit is not named in full").await;
    repository.github_says("MERGED", "");
    refused("no commit is named").await;
}

#[gpui::test]
async fn a_merged_pull_request_outweighs_no_other_obstacle(cx: &mut TestAppContext) {
    let repository = Repository::new(cx);
    let commit = repository.squash_merge();
    repository.github_says("MERGED", &commit);
    let agreed = repository.inspect().await.expect("GitHub has everything");

    // Offline by the time of the yes.
    let answer = std::mem::replace(
        &mut *repository.commands.gh.lock(),
        Err("error connecting to api.github.com".into()),
    );
    let outcome = remove(repository.commands.as_ref(), &agreed)
        .await
        .expect("git answers");
    assert!(matches!(outcome, Outcome::Changed(_)), "{outcome:?}");
    *repository.commands.gh.lock() = answer;

    fs::write(repository.worktree.join("new.txt"), "x").expect("written");
    assert_eq!(
        repository.obstacle().await,
        Obstacle::Uncommitted(vec!["new.txt".into()])
    );
    run(&repository.worktree, &["add", "new.txt"]);
    run(&repository.worktree, &["commit", "-m", "After the merge"]);
    let Obstacle::Unpushed { commits, .. } = repository.obstacle().await else {
        panic!("GitHub does not have the new commit");
    };
    assert!(commits[0].ends_with(" After the merge"), "{commits:?}");
    assert!(repository.worktree.join("new.txt").exists());
}

/// Everything in the worktree and every commit of the repository.
fn everything(repository: &Repository) -> (BTreeMap<PathBuf, Vec<u8>>, String) {
    fn collect(directory: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(directory).expect("the folder is there") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                collect(&path, files);
            } else {
                files.insert(path.clone(), fs::read(&path).expect("a file"));
            }
        }
    }
    let mut files = BTreeMap::new();
    collect(&repository.worktree, &mut files);
    let head = run(&repository.worktree, &["rev-parse", "HEAD"]);
    (files, head)
}

/// Every kind of work that exists nowhere else, on its own and with each of the others. The
/// removal is tried with what the user agreed to before the work was there, which is the worst
/// moment for it to appear.
#[gpui::test]
async fn no_work_is_ever_lost(cx: &mut TestAppContext) {
    const KINDS: usize = 5;
    let make = |repository: &Repository, kind: usize| {
        let worktree = &repository.worktree;
        match kind {
            0 => {
                fs::write(worktree.join("pushed later.txt"), "x").expect("written");
                run(worktree, &["add", "pushed later.txt"]);
                run(worktree, &["commit", "-m", "Not pushed"]);
            }
            1 => fs::write(worktree.join("a.txt"), "changed\n").expect("written"),
            2 => {
                fs::write(worktree.join("staged.txt"), "x").expect("written");
                run(worktree, &["add", "staged.txt"]);
            }
            3 => fs::write(worktree.join("new.txt"), "x").expect("written"),
            4 => {
                run(worktree, &["update-index", "--skip-worktree", "b.txt"]);
                fs::write(worktree.join("b.txt"), "local\n").expect("written");
            }
            _ => unreachable!(),
        }
    };
    for first in 0..KINDS {
        for second in first..KINDS {
            let repository = Repository::new(cx);
            let agreed = repository.inspect().await.expect("nothing is lost yet");
            make(&repository, first);
            if second != first {
                make(&repository, second);
            }
            let before = everything(&repository);
            let outcome = remove(repository.commands.as_ref(), &agreed)
                .await
                .expect("git answers");
            let Outcome::Changed(found) = outcome else {
                panic!("{first} and {second} are lost");
            };
            assert!(found.is_err(), "{first} and {second} keep the worktree");
            assert_eq!(everything(&repository), before, "{first} and {second}");
        }
    }
}

/// A window with a session in the worktree of a real repository.
struct Desk {
    repository: Repository,
    view: Entity<AgentsWindow>,
    session: ThreadId,
}

/// Finishes "quick" prompts at once, and works on the others until it is stopped.
fn answer(message: &Value, agent: &FakeAgentHandle) {
    let id = &message["id"];
    match method(message) {
        Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
        Some("session/new") => agent.respond(id, json!({"sessionId": "s"})),
        Some("session/prompt") => {
            let prompt = message["params"]["prompt"][0]["text"].as_str();
            if prompt.is_some_and(|prompt| prompt.contains("quick")) {
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
        }
        Some("session/cancel") => {
            let prompt = agent
                .received
                .lock()
                .iter()
                .rfind(|message| method(message) == Some("session/prompt"))
                .map(|message| message["id"].clone());
            if let Some(prompt) = prompt {
                agent.respond(&prompt, json!({"stopReason": "cancelled"}));
            }
        }
        _ => {}
    }
}

impl Desk {
    fn new(prompt: &str, cx: &mut TestAppContext) -> (Self, VisualTestContext) {
        let repository = Repository::new(cx);
        let app_state = init(cx);
        let (view, mut cx) = open(
            app_state,
            vec![repository.main.clone()],
            Arc::new(FakeLauncher::new(answer)),
            cx,
        );
        view.update(&mut cx, |this, _| {
            this.services.commands = repository.commands.clone();
        });
        let session = start(&view, &repository, prompt, &mut cx);
        let desk = Self {
            repository,
            view,
            session,
        };
        (desk, cx)
    }

    /// Chooses the command in the menu of the session's row.
    fn choose_delete(&self, cx: &mut VisualTestContext) {
        draw(cx);
        let row = String::leak(format!("agent-session-row-{}", self.session));
        let row = cx.debug_bounds(row).expect("the session is listed");
        cx.simulate_mouse_down(
            row.center(),
            gpui::MouseButton::Right,
            gpui::Modifiers::none(),
        );
        cx.run_until_parked();
        draw(cx);
        let entry = cx
            .debug_bounds("MENU_ITEM-Close and Delete Worktree…")
            .expect("the menu offers it");
        cx.simulate_click(entry.center(), gpui::Modifiers::none());
    }

    fn is_listed(&self, cx: &mut VisualTestContext) -> bool {
        self.view.read_with(cx, |this, cx| {
            this.sidebar.read(cx).summary(self.session).is_some()
        })
    }
}

fn start(
    view: &Entity<AgentsWindow>,
    repository: &Repository,
    prompt: &str,
    cx: &mut VisualTestContext,
) -> ThreadId {
    let id = view.update_in(cx, |this, window, cx| {
        let thread = this.start_thread(
            StartOptions {
                harness: Harness::Omp,
                command: AgentCommand {
                    program: PathBuf::from("/bin/omp"),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                },
                directory: repository.worktree.clone(),
                model: None,
                client_version: "0.0.0".to_string(),
            },
            Some(prompt.to_string()),
            cx,
        );
        this.add_session(
            NewAgentSession {
                harness: Harness::Omp,
                project: repository.main.clone(),
                directory: repository.worktree.clone(),
                branch: Some("feature".into()),
                is_linked_worktree: true,
                thread,
            },
            window,
            cx,
        );
        this.active_session.expect("the new session is active")
    });
    cx.run_until_parked();
    id
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// Waits for Git, which is a real program here, and then for the next question or message.
async fn next_prompt(cx: &mut VisualTestContext) -> (String, String) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if let Some(prompt) = cx.pending_prompt() {
            return prompt;
        }
        cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("nothing was asked or said");
}

async fn wait_until_gone(folder: &Path, cx: &mut VisualTestContext) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if !folder.exists() {
            return;
        }
        cx.executor().timer(Duration::from_millis(10)).await;
    }
    panic!("{} is still there", folder.display());
}

#[gpui::test]
async fn the_menu_closes_the_session_and_deletes_its_worktree(cx: &mut TestAppContext) {
    let (desk, mut cx) = Desk::new("quick fix", cx);
    let cx = &mut cx;
    fs::write(desk.repository.worktree.join(".env"), "KEY=1").expect("written");

    desk.choose_delete(cx);
    let (_, detail) = next_prompt(cx).await;
    assert!(detail.contains("• .env"), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(desk.repository.worktree.join(".env").exists());
    assert!(desk.is_listed(cx));

    desk.choose_delete(cx);
    next_prompt(cx).await;
    cx.simulate_prompt_answer("Delete Worktree");
    wait_until_gone(&desk.repository.worktree, cx).await;
    assert!(!desk.is_listed(cx));
}

#[gpui::test]
async fn the_user_reads_why_a_worktree_with_changes_stays(cx: &mut TestAppContext) {
    let (desk, mut cx) = Desk::new("quick fix", cx);
    let cx = &mut cx;
    fs::write(desk.repository.worktree.join("new.txt"), "x").expect("written");
    let before = everything(&desk.repository);
    desk.choose_delete(cx);
    let (title, detail) = next_prompt(cx).await;
    assert_eq!(title, "The worktree was not deleted");
    assert_eq!(detail, "It has changes that are not committed:\n• new.txt");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!(everything(&desk.repository), before);
    assert!(desk.is_listed(cx));
}

#[gpui::test]
async fn work_that_appears_behind_the_question_survives_the_yes(cx: &mut TestAppContext) {
    let (desk, mut cx) = Desk::new("quick fix", cx);
    let cx = &mut cx;
    desk.choose_delete(cx);
    next_prompt(cx).await;
    fs::write(desk.repository.worktree.join("new.txt"), "x").expect("written");
    let before = everything(&desk.repository);
    cx.simulate_prompt_answer("Delete Worktree");
    let (title, detail) = next_prompt(cx).await;
    assert_eq!(title, "The worktree was not deleted");
    assert!(detail.contains("• new.txt"), "{detail}");
    assert_eq!(everything(&desk.repository), before);
    assert!(desk.is_listed(cx), "the session comes back to the list");
}

#[gpui::test]
async fn a_worktree_that_another_session_uses_stays(cx: &mut TestAppContext) {
    let (desk, mut cx) = Desk::new("quick fix", cx);
    let cx = &mut cx;
    let other = start(&desk.view, &desk.repository, "quick look", cx);
    desk.choose_delete(cx);
    let (_, detail) = next_prompt(cx).await;
    assert_eq!(detail, "The session “quick look” works there too.");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert!(desk.repository.worktree.exists());

    desk.view.update_in(cx, |this, window, cx| {
        this.archive_session(other, window, cx)
    });
    cx.run_until_parked();
    desk.choose_delete(cx);
    next_prompt(cx).await;
    cx.simulate_prompt_answer("Delete Worktree");
    wait_until_gone(&desk.repository.worktree, cx).await;
}

#[gpui::test]
async fn a_working_agent_is_stopped_only_after_a_question(cx: &mut TestAppContext) {
    let (desk, mut cx) = Desk::new("long task", cx);
    let cx = &mut cx;
    let is_running = |cx: &mut VisualTestContext| {
        desk.view.read_with(cx, |this, cx| {
            this.session(desk.session)
                .is_some_and(|session| session.thread.read(cx).status.is_running())
        })
    };
    desk.choose_delete(cx);
    let (title, _) = next_prompt(cx).await;
    assert_eq!(title, "Stop “long task”?");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(is_running(cx));

    desk.choose_delete(cx);
    next_prompt(cx).await;
    cx.simulate_prompt_answer("Stop Agent");
    let (title, _) = next_prompt(cx).await;
    assert_eq!(title, "Close “long task” and delete its worktree?");
    assert!(!is_running(cx));
    assert!(desk.repository.worktree.exists());
    cx.simulate_prompt_answer("Delete Worktree");
    wait_until_gone(&desk.repository.worktree, cx).await;
}

/// A code window with the worktree open. Its files are those of the app's fake disk.
async fn open_in_editor(
    desk: &Desk,
    cx: &mut VisualTestContext,
) -> (Entity<workspace::Workspace>, Entity<project::Project>) {
    let app_state = desk.view.read_with(cx, |this, _| this.app_state.clone());
    let worktree = &desk.repository.worktree;
    app_state
        .fs
        .as_fake()
        .insert_tree(worktree, json!({"a.txt": "a\n"}))
        .await;
    cx.update(|_, cx| workspace::init(app_state.clone(), cx));
    let project = project::Project::test(app_state.fs.clone(), [worktree.as_path()], cx).await;
    let window = cx.cx.add_window({
        let project = project.clone();
        |window, cx| MultiWorkspace::test_new(project, window, cx)
    });
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the code window is open");
    cx.run_until_parked();
    (workspace, project)
}

#[gpui::test]
async fn unsaved_changes_in_the_editor_keep_the_worktree(cx: &mut TestAppContext) {
    let (desk, mut cx) = Desk::new("quick fix", cx);
    let cx = &mut cx;
    let (_, project) = open_in_editor(&desk, cx).await;
    let file = desk.repository.worktree.join("a.txt");
    let buffer = project
        .update(cx, |project, cx| project.open_local_buffer(&file, cx))
        .await
        .expect("the file opens");
    buffer.update(cx, |buffer, cx| buffer.edit([(0..0, "unsaved ")], None, cx));
    desk.choose_delete(cx);
    let (_, detail) = next_prompt(cx).await;
    assert_eq!(
        detail,
        format!("The editor has unsaved changes to:\n• {}", file.display())
    );
    assert!(desk.repository.worktree.exists());
}

#[gpui::test]
async fn an_agent_in_a_terminal_keeps_the_worktree(cx: &mut TestAppContext) {
    let (desk, mut cx) = Desk::new("quick fix", cx);
    let cx = &mut cx;
    let (workspace, _) = open_in_editor(&desk, cx).await;
    cx.update(|_, cx| {
        cx.update_default_global::<workspace::AgentActivity, _>(|activity, _| {
            let agent = activity.register_workspace_session(workspace.entity_id());
            activity.session_working(agent);
        })
    });
    desk.choose_delete(cx);
    let (_, detail) = next_prompt(cx).await;
    assert_eq!(detail, "An agent works there in the terminal.");
    assert!(desk.repository.worktree.exists());
}
