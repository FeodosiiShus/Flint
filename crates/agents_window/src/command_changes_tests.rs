//! What a session shows of files that commands change, such as a formatter, a generator or `rm`.

use std::{path::Path, sync::Arc, time::Duration};

use fs::{FakeFs, RemoveOptions, RenameOptions};
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use crate::{
    AgentsWindow,
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    harness::Harness,
    sidebar::tests::{end_turn, silent_agent},
    tests::window::{add_session, init, open},
    thread_store::ThreadId,
};

const FOLDER: &str = "/code/app";

/// A repository in which agents work.
struct Checkout {
    fs: Arc<FakeFs>,
    launcher: Arc<FakeLauncher>,
    view: Entity<AgentsWindow>,
    cx: VisualTestContext,
}

type Change = (&'static str, Option<&'static str>, &'static str);

impl Checkout {
    async fn new(committed: &[(&str, &str)], cx: &mut TestAppContext) -> Self {
        let app_state = init(cx);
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

    fn start(&mut self, harness: Harness) -> ThreadId {
        add_session(&self.view, harness, "go on", &mut self.cx)
    }

    fn agent(&self) -> FakeAgentHandle {
        self.launcher.agent()
    }

    fn start_turn(&mut self, id: ThreadId) {
        let thread = self.view.read_with(&self.cx, |this, _| {
            this.session(id)
                .expect("the session is there")
                .thread
                .clone()
        });
        thread.update(&mut self.cx, |thread, cx| thread.send("more".into(), cx));
        self.cx.run_until_parked();
    }

    /// Reports a command that has run.
    fn run_command(&mut self, call: &str) {
        let agent = self.agent();
        agent.update(
            "s",
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "make",
                "kind": "execute", "status": "in_progress"}),
        );
        agent.update(
            "s",
            json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                "status": "completed"}),
        );
    }

    fn edit(&mut self, call: &str, path: &str, old_text: &str, new_text: &str) {
        self.agent().update(
            "s",
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "Edit",
                "kind": "edit", "status": "completed",
                "content": [{"type": "diff", "path": Path::new(FOLDER).join(path),
                    "oldText": old_text, "newText": new_text}]}),
        );
        self.cx.run_until_parked();
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.executor().advance_clock(Duration::from_secs(4));
        self.cx.run_until_parked();
    }

    #[track_caller]
    fn assert_changes(&mut self, id: ThreadId, expected: &[Change]) {
        self.settle();
        let mut shown = self.view.read_with(&self.cx, |this, cx| {
            let session = this.session(id).expect("the session is there");
            session.thread.read(cx).changed_files()
        });
        shown.sort_by(|one, other| one.path.cmp(&other.path));
        let shown = shown
            .iter()
            .map(|file| {
                let path = file.path.strip_prefix(FOLDER).unwrap_or(&file.path);
                (
                    path.to_str().expect("the path is text"),
                    file.old_text.as_deref(),
                    file.new_text.as_str(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(shown, expected);
    }

    /// The numbers beside the session in the sidebar.
    fn shown_lines(&self, id: ThreadId) -> (usize, usize) {
        self.view.read_with(&self.cx, |this, cx| {
            let summary = this.sidebar.read(cx).summary(id);
            let summary = summary.expect("the session is in the sidebar");
            (summary.lines_added, summary.lines_removed)
        })
    }
}

fn last_prompt(agent: &FakeAgentHandle) -> Value {
    let received = agent.received.lock();
    let mut prompts = received
        .iter()
        .filter(|message| method(message) == Some("session/prompt"));
    prompts
        .next_back()
        .map(|message| message["id"].clone())
        .expect("the agent received a prompt")
}

#[gpui::test]
async fn files_that_commands_change_are_in_the_changes(cx: &mut TestAppContext) {
    let committed = [
        (".gitignore", "log.txt\n"),
        ("both.rs", "one\n"),
        ("gone.rs", "gone\n"),
        ("mine.rs", "one\n"),
        ("moved.rs", "moved\n"),
        ("sed.rs", "one\ntwo\n"),
    ];
    let mut checkout = Checkout::new(&committed, cx).await;
    // The user has changed these before the agent starts.
    checkout.write("both.rs", "one\nmine\n").await;
    checkout.write("mine.rs", "one\nmine\n").await;
    let id = checkout.start(Harness::ClaudeCode);

    checkout.write("both.rs", "one\nmine\nits\n").await;
    checkout.write("sed.rs", "one\nTWO\n").await;
    checkout.write("new.rs", "new\n").await;
    checkout.write("log.txt", "log\n").await;
    let path = |path: &str| Path::new(FOLDER).join(path);
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    fs.remove_file(&path("gone.rs"), RemoveOptions::default())
        .await
        .expect("the file is there");
    fs.rename(
        &path("moved.rs"),
        &path("there.rs"),
        RenameOptions::default(),
    )
    .await
    .expect("the file is there");
    checkout.run_command("make");

    checkout.assert_changes(
        id,
        &[
            ("both.rs", Some("one\nmine\n"), "one\nmine\nits\n"),
            ("gone.rs", Some("gone\n"), ""),
            ("moved.rs", Some("moved\n"), ""),
            ("new.rs", None, "new\n"),
            ("sed.rs", Some("one\ntwo\n"), "one\nTWO\n"),
            ("there.rs", None, "moved\n"),
        ],
    );
    assert_eq!(checkout.shown_lines(id), (4, 3));
}

#[gpui::test]
async fn commands_of_every_agent_change_files(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    for harness in [Harness::ClaudeCode, Harness::Codex, Harness::KiroCli] {
        checkout.write("a.rs", "one\n").await;
        let id = checkout.start(harness);
        checkout.write("a.rs", "one\ntwo\n").await;
        checkout.run_command("make");
        checkout.assert_changes(id, &[("a.rs", Some("one\n"), "one\ntwo\n")]);
        end_turn(&checkout.agent());
        checkout.settle();
    }
}

#[gpui::test]
async fn a_formatter_after_an_edit_leaves_one_difference(cx: &mut TestAppContext) {
    let committed = [("a.rs", "one\ntwo\nthree\n"), ("b.rs", "one\ntwo\n")];
    let mut checkout = Checkout::new(&committed, cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("a.rs", "one\ntwo {}\nthree\n").await;
    checkout.edit("a", "a.rs", "two\n", "two {}\n");
    checkout.write("b.rs", "one\nTWO\n").await;
    checkout.edit("b", "b.rs", "two\n", "TWO\n");
    checkout.write("a.rs", "one\ntwo {\n}\nthree\n").await;
    checkout.run_command("format");
    let edited = ("b.rs", Some("two\n"), "TWO\n");
    checkout.assert_changes(
        id,
        &[
            ("a.rs", Some("one\ntwo\nthree\n"), "one\ntwo {\n}\nthree\n"),
            edited,
        ],
    );

    // The next turn formats what this one leaves.
    checkout.write("a.rs", "one\n\ntwo {}\nthree\n").await;
    checkout.edit("a2", "a.rs", "one\ntwo {\n}\n", "one\n\ntwo {}\n");
    end_turn(&checkout.agent());
    checkout.settle();
    checkout.start_turn(id);
    checkout.write("a.rs", "one\n\ntwo {}\nthree();\n").await;
    checkout.run_command("format again");
    checkout.assert_changes(
        id,
        &[
            (
                "a.rs",
                Some("one\ntwo\nthree\n"),
                "one\n\ntwo {}\nthree();\n",
            ),
            edited,
        ],
    );
}

#[gpui::test]
async fn only_what_changes_during_a_turn_is_shown(cx: &mut TestAppContext) {
    let committed = [
        ("a.rs", "one\n"),
        ("b.rs", "one\n"),
        ("c.rs", "one\n"),
        ("d.rs", "one\n"),
    ];
    let mut checkout = Checkout::new(&committed, cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    // Nothing tells of this one but the end of the turn.
    checkout.write("a.rs", "one\ntwo\n").await;
    end_turn(&checkout.agent());
    let first = ("a.rs", Some("one\n"), "one\ntwo\n");
    checkout.assert_changes(id, &[first]);

    checkout.write("b.rs", "one\nmine\n").await;
    checkout.start_turn(id);
    checkout.write("c.rs", "one\ntwo\n").await;
    let agent = checkout.agent();
    agent.fail(&last_prompt(&agent), "out of tokens");
    let second = ("c.rs", Some("one\n"), "one\ntwo\n");
    checkout.assert_changes(id, &[first, second]);

    checkout.write("d.rs", "one\nmine\n").await;
    checkout.start_turn(id);
    checkout.write("a.rs", "one\ntwo\nthree\n").await;
    checkout.run_command("make");
    let third = ("a.rs", Some("one\n"), "one\ntwo\nthree\n");
    checkout.assert_changes(id, &[third, second]);
}

#[gpui::test]
async fn a_commit_takes_what_commands_changed(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n"), ("b.rs", "one\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("a.rs", "one\ntwo\n").await;
    checkout.edit("a", "a.rs", "one\n", "one\ntwo\n");
    checkout.write("a.rs", "one\nTWO\n").await;
    checkout.write("b.rs", "one\ntwo\n").await;
    checkout.run_command("make");
    let other = ("b.rs", Some("one\n"), "one\ntwo\n");
    checkout.assert_changes(id, &[("a.rs", Some("one\n"), "one\nTWO\n"), other]);

    checkout.commit(&[("a.rs", "one\nTWO\n"), ("b.rs", "one\n")], "second");
    checkout.run_command("git commit");
    checkout.assert_changes(id, &[other]);

    checkout.write("a.rs", "one\nTWO\nthree\n").await;
    checkout.run_command("make again");
    checkout.assert_changes(
        id,
        &[("a.rs", Some("one\nTWO\n"), "one\nTWO\nthree\n"), other],
    );
}
