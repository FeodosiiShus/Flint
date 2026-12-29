//! What a session shows when its agent works in another worktree or folder than it started in.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use fs::{FakeFs, Fs as _, RemoveOptions};
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use crate::{
    AgentsWindow, CloseSession,
    acp::tests::{FakeAgentHandle, FakeLauncher},
    harness::Harness,
    sidebar::tests::silent_agent,
    tests::window::{add_session, init, open},
    thread::working_folder::{WorkEvidence, WorkingFolder, locate},
    thread_store::ThreadId,
};

const WORKTREE: &str = "/code/trees/fix-login";
const FOLDER: &str = "/code/app";

type Change = (&'static str, Option<&'static str>, &'static str);

mod moving_worktree_tests;

pub(crate) struct Checkout {
    pub(crate) fs: Arc<FakeFs>,
    launcher: Arc<FakeLauncher>,
    pub(crate) view: Entity<AgentsWindow>,
    pub(crate) cx: VisualTestContext,
}

impl Checkout {
    pub(crate) async fn new(committed: &[(&str, &str)], cx: &mut TestAppContext) -> Self {
        let app_state = init(cx);
        cx.update(|cx| crate::AppState::set_global(app_state.clone(), cx));
        let fs = app_state.fs.as_fake();
        fs.insert_tree(FOLDER, json!({".git": {}})).await;
        let launcher = silent_agent();
        let (view, cx) = open(app_state, Vec::new(), launcher.clone(), cx);
        let this = Self {
            fs,
            launcher,
            view,
            cx,
        };
        this.commit(committed, "first");
        for (path, text) in committed {
            this.write(path, text).await;
        }
        this
    }

    fn commit(&self, files: &[(&str, &str)], sha: &str) {
        let dot_git = Path::new(FOLDER).join(".git");
        let files = files
            .iter()
            .map(|(path, text)| (*path, text.to_string()))
            .collect::<Vec<_>>();
        self.fs.set_head_and_index_for_repo(&dot_git, &files);
        self.fs.set_head_for_repo(&dot_git, &files, sha);
    }

    async fn write(&self, path: &str, text: &str) {
        let path = Path::new(FOLDER).join(path);
        self.fs.insert_file(path, text.as_bytes().to_vec()).await;
    }

    pub(crate) fn start(&mut self, harness: Harness) -> ThreadId {
        add_session(&self.view, harness, "go on", &mut self.cx)
    }

    pub(crate) fn agent(&self) -> FakeAgentHandle {
        self.launcher.agent()
    }

    pub(crate) fn edit(&mut self, call: &str, path: &str, old_text: &str, new_text: &str) {
        self.agent().update(
            "s",
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Edit",
                "kind": "edit", "status": "completed",
                "content": [{"type": "diff", "path": Path::new(FOLDER).join(path),
                    "oldText": old_text, "newText": new_text}]}),
        );
        self.cx.run_until_parked();
    }

    pub(crate) fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.executor().advance_clock(Duration::from_secs(4));
        self.cx.run_until_parked();
        self.cx.run_until_parked();
    }

    #[track_caller]
    pub(crate) fn assert_changes(&mut self, id: ThreadId, expected: &[Change]) {
        self.settle();
        let mut shown = self.view.read_with(&self.cx, |this, cx| {
            let session = this.session(id).expect("the session is there");
            session.thread.read(cx).changed_diffs().to_vec()
        });
        shown.sort_by(|one, other| one.path().cmp(other.path()));
        let shown = shown
            .iter()
            .map(|file| {
                let path = file.path().strip_prefix(FOLDER).unwrap_or(file.path());
                (
                    path.to_str().expect("the path is text"),
                    file.file.old_text.as_deref(),
                    file.file.new_text.as_str(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(shown, expected);
    }
}

/// A session folder on `main` with a linked worktree on `topic` beside it.
async fn repository(cx: &mut TestAppContext) -> Checkout {
    let checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    let fs = &checkout.fs;
    let dot_git = Path::new("/code/app/.git");
    fs.set_branch_name(dot_git, Some("main"));
    fs.insert_tree(WORKTREE, json!({"a.rs": "one\n"})).await;
    fs.add_linked_worktree_for_repo(
        dot_git,
        true,
        git::repository::Worktree {
            path: PathBuf::from(WORKTREE),
            ref_name: Some("refs/heads/topic".into()),
            sha: "deadbeef".into(),
            is_main: false,
            is_bare: false,
        },
    )
    .await;
    let committed = [("a.rs", "one\n".to_string())];
    let dot_git = Path::new(WORKTREE).join(".git");
    fs.set_head_and_index_for_repo(&dot_git, &committed);
    fs.set_head_for_repo(&dot_git, &committed, "first");
    checkout
}

fn report(checkout: &mut Checkout, call: &str, fields: Value) {
    let mut update = json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "run",
        "kind": "execute", "status": "completed"});
    if let (Some(update), Some(fields)) = (update.as_object_mut(), fields.as_object()) {
        update.extend(fields.clone());
    }
    checkout.agent().update("s", update);
    checkout.settle();
}

fn codex_command(checkout: &mut Checkout, call: &str, folder: &str) {
    report(
        checkout,
        call,
        json!({"rawInput": {"command": "ls", "cwd": folder}}),
    );
}

fn claude_tool(checkout: &mut Checkout, call: &str, tool: &str, response: Value) {
    report(checkout, call, json!({"kind": "other"}));
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
            "_meta": {"claudeCode": {"toolName": tool, "toolResponse": response}}}),
    );
    checkout.settle();
}

#[track_caller]
fn assert_shown(checkout: &Checkout, id: ThreadId, folder: &str, branch: &str, worktree: bool) {
    let words = checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        let composer_area = session.view.read(cx).composer_area.clone();
        composer_area.read(cx).footer_texts(cx)
    });
    let words = words.iter().map(|word| word.as_ref()).collect::<Vec<_>>();
    assert_eq!(&words[..2], &[folder, branch]);
    assert_eq!(words.contains(&"Worktree"), worktree, "{words:?}");
}

#[gpui::test]
async fn the_folder_of_a_codex_command_is_shown(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();
    assert_shown(&checkout, id, "app", "main", false);

    codex_command(&mut checkout, "there", WORKTREE);
    assert_shown(&checkout, id, "fix-login", "topic", true);

    codex_command(&mut checkout, "back", "/code/app");
    assert_shown(&checkout, id, "app", "main", false);
}

#[gpui::test]
async fn claude_entering_and_leaving_a_worktree_is_shown(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.settle();

    claude_tool(
        &mut checkout,
        "enter",
        "EnterWorktree",
        json!({"worktreePath": WORKTREE, "message": "Entered"}),
    );
    assert_shown(&checkout, id, "fix-login", "topic", true);

    // Claude gives the terminal of each command the session's folder, wherever its shell is.
    report(
        &mut checkout,
        "command",
        json!({"rawInput": {"command": "ls", "cwd": "/code/app"}}),
    );
    assert_shown(&checkout, id, "fix-login", "topic", true);

    claude_tool(
        &mut checkout,
        "exit",
        "ExitWorktree",
        json!({"originalCwd": "/code/app", "worktreePath": WORKTREE}),
    );
    assert_shown(&checkout, id, "app", "main", false);
}

#[gpui::test]
async fn omp_names_the_folder_of_its_commands(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::Omp);
    checkout.settle();

    report(
        &mut checkout,
        "moved",
        json!({"rawOutput": {"details": {"flintCwd": WORKTREE}}}),
    );
    assert_shown(&checkout, id, "fix-login", "topic", true);

    report(
        &mut checkout,
        "cd",
        json!({"rawOutput": {"details": {"cwd": "/code/app", "flintCwd": WORKTREE}}}),
    );
    assert_shown(&checkout, id, "app", "main", false);
}

#[gpui::test]
async fn an_edit_in_another_worktree_is_shown_and_one_elsewhere_is_not(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    checkout
        .fs
        .insert_tree("/code/other", json!({".git": {}, "b.rs": "one\n"}))
        .await;
    let id = checkout.start(Harness::KiroCli);
    checkout.settle();

    checkout.edit("there", "/code/trees/fix-login/a.rs", "one\n", "two\n");
    checkout.settle();
    assert_shown(&checkout, id, "fix-login", "topic", true);

    checkout.edit("elsewhere", "/code/other/b.rs", "one\n", "two\n");
    checkout.settle();
    assert_shown(&checkout, id, "fix-login", "topic", true);

    checkout.edit("back", "a.rs", "one\n", "two\n");
    checkout.settle();
    assert_shown(&checkout, id, "app", "main", false);
}

#[gpui::test]
async fn a_command_in_the_session_folder_does_not_undo_an_edit_elsewhere(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();

    checkout.edit("there", "/code/trees/fix-login/a.rs", "one\n", "two\n");
    codex_command(&mut checkout, "status", "/code/app");

    assert_shown(&checkout, id, "fix-login", "topic", true);
}

#[gpui::test]
async fn a_folder_outside_git_is_shown_without_a_branch(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    checkout.fs.insert_tree("/code/plain", json!({})).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();

    codex_command(&mut checkout, "plain", "/code/plain");

    assert_shown(&checkout, id, "plain", "Local", false);
}

#[gpui::test]
async fn a_removed_worktree_is_no_longer_shown(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();
    codex_command(&mut checkout, "there", WORKTREE);

    checkout
        .fs
        .remove_dir(
            Path::new(WORKTREE),
            RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .expect("the worktree is removed");
    codex_command(&mut checkout, "after", WORKTREE);
    // A command reads the checkout at most every few seconds.
    checkout.settle();

    assert_shown(&checkout, id, "app", "main", false);
}

#[gpui::test]
async fn what_commands_change_in_the_worktree_is_in_the_changes(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();
    let command = json!({"sessionUpdate": "tool_call", "toolCallId": "make", "title": "make",
        "kind": "execute", "status": "in_progress",
        "rawInput": {"command": "make", "cwd": WORKTREE}});
    checkout.agent().update("s", command);
    checkout.settle();

    let file = Path::new(WORKTREE).join("a.rs");
    checkout.fs.insert_file(file, b"one\ntwo\n".to_vec()).await;
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "make", "status": "completed"}),
    );

    checkout.assert_changes(
        id,
        &[("/code/trees/fix-login/a.rs", Some("one\n"), "one\ntwo\n")],
    );
}

fn codex_report(checkout: &mut Checkout, call: &str, folder: &str, status: &str) {
    report(
        checkout,
        call,
        json!({"status": status, "rawInput": {"command": "ls", "cwd": folder}}),
    );
}

fn complete(checkout: &mut Checkout, call: &str) {
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed"}),
    );
    checkout.settle();
}

#[gpui::test]
async fn a_late_report_of_an_older_command_changes_nothing(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();
    codex_report(&mut checkout, "old", WORKTREE, "in_progress");
    codex_report(&mut checkout, "new", "/code/app", "completed");
    assert_shown(&checkout, id, "app", "main", false);

    complete(&mut checkout, "old");

    assert_shown(&checkout, id, "app", "main", false);
}

#[gpui::test]
async fn a_command_after_an_edit_in_the_session_folder_is_followed(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();
    codex_command(&mut checkout, "there", WORKTREE);
    checkout.edit("here", "a.rs", "one\n", "two\n");
    checkout.settle();
    assert_shown(&checkout, id, "app", "main", false);

    codex_command(&mut checkout, "still there", WORKTREE);

    assert_shown(&checkout, id, "fix-login", "topic", true);
}

#[gpui::test]
async fn edits_in_quick_succession_read_the_checkout_at_most_twice(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::KiroCli);
    checkout.settle();
    let reads = |checkout: &Checkout| {
        checkout.view.read_with(&checkout.cx, |this, _| {
            this.session(id)
                .expect("the session is there")
                .checkout_reads
        })
    };
    let before = reads(&checkout);

    for call in 0..10 {
        let call = format!("there-{call}");
        checkout.edit(&call, "/code/trees/fix-login/a.rs", "one\n", "two\n");
    }
    checkout.settle();

    assert_shown(&checkout, id, "fix-login", "topic", true);
    let reads = reads(&checkout) - before;
    assert!((1..=2).contains(&reads), "Git was asked {reads} times");
}

#[gpui::test]
async fn a_removed_folder_of_the_worktree_leaves_the_worktree_shown(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let folder = Path::new(WORKTREE).join("src");
    checkout
        .fs
        .insert_tree(&folder, json!({"b.rs": "one\n"}))
        .await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();
    checkout.edit("there", "/code/trees/fix-login/src/b.rs", "one\n", "two\n");
    checkout.settle();

    checkout
        .fs
        .remove_dir(
            &folder,
            RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .expect("the folder is removed");
    codex_command(&mut checkout, "after", "/code/app");

    assert_shown(&checkout, id, "fix-login", "topic", true);
}

#[gpui::test]
async fn claudes_shell_folder_is_followed(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.settle();
    let file = checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        session
            .thread
            .read(cx)
            .shell_folder_file()
            .map(Path::to_path_buf)
    });
    let file = file.expect("Claude Code writes its folder somewhere");
    let asked = checkout.agent().received.lock().iter().any(|message| {
        let hooks = &message["params"]["_meta"]["claudeCode"]["options"]["settings"]["hooks"];
        hooks["PostToolUse"][0]["hooks"][0]["command"]
            .as_str()
            .is_some_and(|command| command.contains(&*file.to_string_lossy()))
    });
    assert!(asked, "the session asks for the hook");
    checkout
        .fs
        .create_dir(file.parent().expect("the file is in a folder"))
        .await
        .expect("the folder is made");

    checkout
        .fs
        .insert_file(&file, format!("{WORKTREE}\n").into_bytes())
        .await;
    report(&mut checkout, "cd", json!({}));
    assert_shown(&checkout, id, "fix-login", "topic", true);

    checkout
        .fs
        .insert_file(&file, b"/code/app\n".to_vec())
        .await;
    report(&mut checkout, "back", json!({}));
    assert_shown(&checkout, id, "app", "main", false);
}

#[gpui::test]
async fn each_session_shows_its_own_folder(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let first = checkout.start(Harness::Codex);
    checkout.settle();
    let first_agent = checkout.agent();
    let second = checkout.start(Harness::Codex);
    checkout.settle();

    first_agent.update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "there", "title": "ls",
            "kind": "execute", "status": "completed",
            "rawInput": {"command": "ls", "cwd": WORKTREE}}),
    );
    checkout.settle();

    assert_shown(&checkout, first, "fix-login", "topic", true);
    assert_shown(&checkout, second, "app", "main", false);
}

/// What the tooltips of the title and of the sidebar's row name.
#[track_caller]
fn assert_tooltips(checkout: &Checkout, id: ThreadId, title: &str, sidebar: Option<&str>) {
    let (shown_title, shown_sidebar) = checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        let summary = this.sidebar.read(cx).summary(id);
        let worktree = summary.and_then(|summary| summary.worktree.clone());
        (
            crate::session_subtitle(session),
            worktree.map(|worktree| match worktree.branch {
                Some(branch) => format!("{} / {branch}", worktree.name),
                None => worktree.name.to_string(),
            }),
        )
    });
    assert_eq!(shown_title, title);
    assert_eq!(shown_sidebar.as_deref(), sidebar);
}

#[gpui::test]
async fn the_tooltips_name_where_the_agent_works(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    checkout.fs.insert_tree("/code/plain", json!({})).await;
    let id = checkout.start(Harness::Codex);
    checkout.settle();
    assert_tooltips(&checkout, id, "app · main", None);

    codex_command(&mut checkout, "there", WORKTREE);
    assert_tooltips(
        &checkout,
        id,
        "fix-login · topic",
        Some("fix-login / topic"),
    );

    codex_command(&mut checkout, "plain", "/code/plain");
    assert_tooltips(&checkout, id, "plain", Some("plain"));
}

#[gpui::test]
async fn a_worktree_session_that_goes_to_the_main_checkout_names_it(cx: &mut TestAppContext) {
    let checkout = repository(cx).await;

    let working = locate(
        checkout.fs.as_ref(),
        Path::new(WORKTREE),
        None,
        Some(&WorkEvidence::Folder("/code/app".into())),
        None,
    )
    .await
    .expect("the folder is read");

    assert_eq!(
        working,
        Some(WorkingFolder {
            folder: "/code/app".into(),
            branch: Some("main".into()),
            is_linked_worktree: false,
        })
    );
}

/// A Claude Code session, the file its hook writes to, and the command of that hook.
async fn claude_with_hook(checkout: &mut Checkout) -> (ThreadId, PathBuf, String) {
    let id = checkout.start(Harness::ClaudeCode);
    checkout.settle();
    let file = checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        session
            .thread
            .read(cx)
            .shell_folder_file()
            .map(Path::to_path_buf)
    });
    let file = file.expect("Claude Code writes its folder somewhere");
    let command = checkout
        .agent()
        .received
        .lock()
        .iter()
        .find_map(|message| {
            let hooks = &message["params"]["_meta"]["claudeCode"]["options"]["settings"]["hooks"];
            let command = hooks["PostToolUse"][0]["hooks"][0]["command"].as_str()?;
            Some(command.to_string())
        })
        .expect("the session asks for the hook");
    checkout
        .fs
        .create_dir(file.parent().expect("the file is in a folder"))
        .await
        .expect("the folder is made");
    (id, file, command)
}

#[gpui::test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test runs the hook as a shell"
)]
async fn a_command_of_a_subagent_is_not_written_down(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let (_, file, command) = claude_with_hook(&mut checkout).await;
    let folder = tempfile::tempdir().expect("a folder");
    let run = |input: Value| {
        use std::io::Write as _;
        let mut hook = std::process::Command::new("sh")
            .args(["-c", &command])
            .current_dir(folder.path())
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("the hook starts");
        let mut stdin = hook.stdin.take().expect("the hook reads its input");
        stdin
            .write_all(input.to_string().as_bytes())
            .expect("the input is written");
        drop(stdin);
        assert!(hook.wait().expect("the hook ends").success());
    };

    run(json!({"agent_id": "a1", "tool_name": "Bash", "tool_input": {"command": "pwd"}}));
    assert!(!file.exists(), "a subagent's shell is not the agent's");

    // The words in a command of the agent itself don't make it a subagent's.
    run(json!({"tool_name": "Bash", "tool_input": {"command": "echo '\"agent_id\":'"}}));
    let written = std::fs::read_to_string(&file).expect("the folder is written");
    assert!(
        written.trim_end().ends_with(
            folder
                .path()
                .file_name()
                .and_then(|name| name.to_str())
                .expect("the folder has a name")
        )
    );
    std::fs::remove_file(&file).expect("the file is removed");
}

#[gpui::test]
async fn a_command_that_did_not_run_brings_no_old_folder_back(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let (id, file, _) = claude_with_hook(&mut checkout).await;
    checkout
        .fs
        .insert_file(&file, b"/code/app\n".to_vec())
        .await;
    report(&mut checkout, "ran", json!({}));
    claude_tool(
        &mut checkout,
        "enter",
        "EnterWorktree",
        json!({"worktreePath": WORKTREE, "message": "Entered"}),
    );
    assert_shown(&checkout, id, "fix-login", "topic", true);

    // A command that was rejected runs no hook.
    report(&mut checkout, "rejected", json!({"status": "failed"}));

    assert_shown(&checkout, id, "fix-login", "topic", true);
}

#[gpui::test]
async fn closing_a_session_removes_its_folder_file(cx: &mut TestAppContext) {
    let mut checkout = repository(cx).await;
    let (_, file, _) = claude_with_hook(&mut checkout).await;
    checkout
        .fs
        .insert_file(&file, b"/code/app\n".to_vec())
        .await;

    checkout.cx.dispatch_action(CloseSession);
    checkout.settle();
    checkout.cx.simulate_prompt_answer("Stop Agent");
    checkout.settle();

    assert!(!checkout.fs.is_file(&file).await);
}
