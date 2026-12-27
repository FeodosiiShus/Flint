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
    thread::DiffState,
    thread_store::ThreadId,
};

const FOLDER: &str = "/code/app";

/// A repository in which agents work.
pub(crate) struct Checkout {
    pub(crate) fs: Arc<FakeFs>,
    pub(crate) launcher: Arc<FakeLauncher>,
    pub(crate) view: Entity<AgentsWindow>,
    pub(crate) cx: VisualTestContext,
}

type Change = (&'static str, Option<&'static str>, &'static str);

impl Checkout {
    pub(crate) async fn new(committed: &[(&str, &str)], cx: &mut TestAppContext) -> Self {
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

    pub(crate) fn start(&mut self, harness: Harness) -> ThreadId {
        add_session(&self.view, harness, "go on", &mut self.cx)
    }

    pub(crate) fn agent(&self) -> FakeAgentHandle {
        self.launcher.agent()
    }

    pub(crate) fn start_turn(&mut self, id: ThreadId) {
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

    /// Announces a subagent of Claude Code or Codex that runs in `folder`.
    fn start_subagent(&mut self, folder: &str) {
        self.agent().update(
            "s",
            json!({"sessionUpdate": "subagent_update", "sessionId": "child", "cwd": folder,
                "state": {"state": "running"}}),
        );
        self.settle();
    }

    fn finish_subagent(&mut self) {
        self.agent().update(
            "s",
            json!({"sessionUpdate": "subagent_update", "sessionId": "child",
                "state": {"state": "idle", "stopReason": "end_turn"}}),
        );
    }

    /// Reports a command that a subagent has run.
    fn run_subagent_command(&mut self, harness: Harness, call: &str) {
        let (session, meta) = match harness {
            Harness::KiroCli => ("s", json!({"kiro": {"agentSubtaskId": "child"}})),
            Harness::ClaudeCode | Harness::Codex | Harness::Omp => ("child", json!({})),
        };
        let agent = self.agent();
        agent.update(
            session,
            json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "make",
                "kind": "execute", "status": "in_progress", "_meta": meta}),
        );
        agent.update(
            session,
            json!({"sessionUpdate": "tool_call_update", "toolCallId": call,
                "status": "completed", "_meta": meta}),
        );
    }

    pub(crate) fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.executor().advance_clock(Duration::from_secs(4));
        self.cx.run_until_parked();
    }

    #[track_caller]
    pub(crate) fn assert_changes(&mut self, id: ThreadId, expected: &[Change]) {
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
            ("new.rs", None, "new\n"),
            ("sed.rs", Some("one\ntwo\n"), "one\nTWO\n"),
            ("there.rs", Some("moved\n"), "moved\n"),
        ],
    );
    assert_eq!(checkout.shown_lines(id), (3, 2));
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

/// A turn in which a command takes back an edit and removes a new file, neither of them committed.
async fn take_back_uncommitted_work(cx: &mut TestAppContext) -> (Checkout, ThreadId) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    checkout.write("a.rs", "one\nmine\n").await;
    checkout.write("notes.txt", "note\n").await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("a.rs", "one\n").await;
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    fs.remove_file(
        &Path::new(FOLDER).join("notes.txt"),
        RemoveOptions::default(),
    )
    .await
    .expect("the file is there");
    checkout.run_command("git checkout -- . && git clean -fd");
    (checkout, id)
}

const TAKEN_BACK: [Change; 2] = [
    ("a.rs", Some("one\nmine\n"), "one\n"),
    ("notes.txt", Some("note\n"), ""),
];

#[gpui::test]
async fn uncommitted_work_that_a_command_takes_back_stays_in_the_changes(cx: &mut TestAppContext) {
    let (mut checkout, id) = take_back_uncommitted_work(cx).await;
    checkout.assert_changes(id, &TAKEN_BACK);
    end_turn(&checkout.agent());
    checkout.assert_changes(id, &TAKEN_BACK);
    checkout.start_turn(id);
    checkout.run_command("make");
    end_turn(&checkout.agent());
    checkout.assert_changes(id, &TAKEN_BACK);

    checkout.commit(&[("a.rs", "one\n")], "second");
    checkout.run_command("git commit --allow-empty");
    checkout.assert_changes(id, &[]);
}

#[gpui::test]
async fn work_that_is_put_back_leaves_the_changes(cx: &mut TestAppContext) {
    let (mut checkout, id) = take_back_uncommitted_work(cx).await;
    end_turn(&checkout.agent());
    checkout.assert_changes(id, &TAKEN_BACK);
    checkout.write("a.rs", "one\nmine\n").await;
    checkout.write("notes.txt", "note\n").await;
    checkout.run_command("git stash pop");
    checkout.assert_changes(id, &[]);
}

#[gpui::test]
async fn an_edit_that_is_taken_back_and_put_back_leaves_the_changes(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    checkout.write("a.rs", "one\nmine\n").await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("a.rs", "one\n").await;
    checkout.edit("a", "a.rs", "mine", "MINE");
    checkout.run_command("git checkout -- .");
    end_turn(&checkout.agent());
    checkout.assert_changes(id, &[("a.rs", Some("one\nmine\n"), "one\n")]);

    checkout.write("a.rs", "one\nmine\n").await;
    checkout.run_command("git stash pop");
    checkout.assert_changes(id, &[]);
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

#[gpui::test]
async fn a_whole_file_write_that_shortens_a_file_is_not_committed(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\ntwo\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("a.rs", "one\n").await;
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "write", "title": "Write",
            "kind": "edit", "status": "completed",
            "content": [{"type": "diff", "path": Path::new(FOLDER).join("a.rs"),
                "newText": "one\n"}]}),
    );
    end_turn(&checkout.agent());
    checkout.assert_changes(id, &[("a.rs", None, "one\n")]);
}

#[gpui::test]
async fn edits_of_files_with_tabs_or_crlf_are_not_commands_changes(cx: &mut TestAppContext) {
    let committed = [
        ("a.go", "\tone()\n\ttwo()\n\tthree()\n"),
        ("b.txt", "one\r\ntwo\r\nthree\r\n"),
    ];
    let mut checkout = Checkout::new(&committed, cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout
        .write("a.go", "\tone()\n\tTWO()\n\tthree()\n")
        .await;
    checkout.edit(
        "a",
        "a.go",
        "  one()\n  two()\n  three()",
        "  one()\n  TWO()\n  three()",
    );
    checkout.write("b.txt", "one\r\nTWO\r\nthree\r\n").await;
    checkout.edit("b", "b.txt", "one\ntwo\nthree", "one\nTWO\nthree");
    checkout.run_command("make");
    checkout.assert_changes(
        id,
        &[
            (
                "a.go",
                Some("  one()\n  two()\n  three()"),
                "  one()\n  TWO()\n  three()",
            ),
            ("b.txt", Some("one\ntwo\nthree"), "one\nTWO\nthree"),
        ],
    );
}

#[gpui::test]
async fn an_empty_file_a_command_makes_or_removes_is_a_change(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("empty.txt", "")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    let path = Path::new(FOLDER).join("empty.txt");
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    fs.remove_file(&path, RemoveOptions::default())
        .await
        .expect("the file is there");
    checkout.write("made.txt", "").await;
    checkout.run_command("make");
    checkout.assert_changes(id, &[("empty.txt", Some(""), ""), ("made.txt", None, "")]);
}

#[gpui::test]
async fn a_command_change_whose_commit_is_taken_back_comes_back(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("a.rs", "one\ntwo\n").await;
    checkout.run_command("make");
    let changed = [("a.rs", Some("one\n"), "one\ntwo\n")];
    checkout.assert_changes(id, &changed);
    checkout.commit(&[("a.rs", "one\ntwo\n")], "second");
    checkout.run_command("git commit");
    checkout.assert_changes(id, &[]);

    checkout.commit(&[("a.rs", "one\n")], "first");
    checkout.run_command("git reset --soft HEAD~1");
    checkout.assert_changes(id, &changed);
}

#[gpui::test]
async fn a_committed_command_change_is_not_kept(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("a.rs", "one\ntwo\n").await;
    checkout.run_command("make");
    checkout.settle();
    let view = checkout.view.clone();
    let count = |cx: &mut VisualTestContext| {
        view.read_with(cx, |this, cx| {
            let session = this.session(id).expect("the session is there");
            session.thread.read(cx).command_change_count()
        })
    };
    assert_eq!(count(&mut checkout.cx), 1);
    checkout.commit(&[("a.rs", "one\ntwo\n")], "second");
    checkout.run_command("git commit");
    checkout.settle();
    assert_eq!(count(&mut checkout.cx), 0);
}

#[gpui::test]
async fn edits_of_subagents_and_of_theirs_are_in_the_changes(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    for harness in [Harness::ClaudeCode, Harness::Codex] {
        let id = checkout.start(harness);
        checkout.start_subagent(FOLDER);
        let agent = checkout.agent();
        agent.update(
            "child",
            json!({"sessionUpdate": "subagent_update", "sessionId": "inner",
                "state": {"state": "running"}}),
        );
        checkout.write("a.rs", "one\ntwo\n").await;
        agent.update(
            "inner",
            json!({"sessionUpdate": "tool_call", "toolCallId": "inner-edit", "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": Path::new(FOLDER).join("a.rs"),
                    "oldText": "one\n", "newText": "one\ntwo\n"}]}),
        );
        checkout.assert_changes(id, &[("a.rs", Some("one\n"), "one\ntwo\n")]);
        end_turn(&checkout.agent());
        checkout.settle();
        checkout.write("a.rs", "one\n").await;
    }
}

#[gpui::test]
async fn commands_of_subagents_change_files_while_the_turn_runs(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    for harness in [Harness::ClaudeCode, Harness::Codex, Harness::KiroCli] {
        checkout.write("a.rs", "one\n").await;
        let id = checkout.start(harness);
        if harness != Harness::KiroCli {
            checkout.start_subagent(FOLDER);
        }
        checkout.write("a.rs", "one\ntwo\n").await;
        checkout.run_subagent_command(harness, "make");
        checkout.assert_changes(id, &[("a.rs", Some("one\n"), "one\ntwo\n")]);
        end_turn(&checkout.agent());
        checkout.settle();
    }
}

#[gpui::test]
async fn subagents_in_the_background_change_files_after_the_turn(cx: &mut TestAppContext) {
    let committed = [("a.rs", "one\n"), ("b.rs", "one\n"), ("c.rs", "one\n")];
    let mut checkout = Checkout::new(&committed, cx).await;
    for harness in [Harness::ClaudeCode, Harness::Codex] {
        for (path, text) in committed {
            checkout.write(path, text).await;
        }
        let id = checkout.start(harness);
        checkout.start_subagent(FOLDER);
        end_turn(&checkout.agent());
        checkout.settle();

        checkout.write("a.rs", "one\ntwo\n").await;
        checkout.run_subagent_command(harness, "make");
        let first = ("a.rs", Some("one\n"), "one\ntwo\n");
        checkout.assert_changes(id, &[first]);

        // Nothing tells of this one but the next turn of the main agent.
        checkout.write("b.rs", "one\ntwo\n").await;
        checkout.start_turn(id);
        let second = ("b.rs", Some("one\n"), "one\ntwo\n");
        checkout.assert_changes(id, &[first, second]);
        end_turn(&checkout.agent());
        checkout.settle();

        checkout.write("c.rs", "one\ntwo\n").await;
        checkout.finish_subagent();
        let third = ("c.rs", Some("one\n"), "one\ntwo\n");
        checkout.assert_changes(id, &[first, second, third]);
    }
}

#[gpui::test]
async fn commands_of_a_subagent_in_its_own_worktree_change_files(cx: &mut TestAppContext) {
    let worktree = Path::new("/code/worktree");
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    checkout
        .fs
        .insert_tree(worktree, json!({".git": {}, "a.rs": "one\n"}))
        .await;
    let committed = [("a.rs", "one\n".to_string())];
    let dot_git = worktree.join(".git");
    checkout
        .fs
        .set_head_and_index_for_repo(&dot_git, &committed);
    checkout.fs.set_head_for_repo(&dot_git, &committed, "first");
    for harness in [Harness::ClaudeCode, Harness::Codex] {
        checkout
            .fs
            .insert_file(worktree.join("a.rs"), b"one\n".to_vec())
            .await;
        let id = checkout.start(harness);
        checkout.start_subagent("/code/worktree");
        checkout
            .fs
            .insert_file(worktree.join("a.rs"), b"one\ntwo\n".to_vec())
            .await;
        checkout.run_subagent_command(harness, "make");
        checkout.assert_changes(id, &[("/code/worktree/a.rs", Some("one\n"), "one\ntwo\n")]);
        end_turn(&checkout.agent());
        checkout.settle();
    }
}

#[gpui::test]
async fn a_subagent_that_only_talks_does_not_compare_again(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n"), ("b.rs", "one\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    checkout.start_subagent(FOLDER);
    checkout.write("a.rs", "one\ntwo\n").await;
    checkout.run_subagent_command(Harness::ClaudeCode, "ls");
    let first = ("a.rs", Some("one\n"), "one\ntwo\n");
    checkout.assert_changes(id, &[first]);

    // Shows only if the checkout is compared once more.
    checkout.write("b.rs", "one\ntwo\n").await;
    checkout.agent().update(
        "child",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "Reading."}}),
    );
    checkout.assert_changes(id, &[first]);
}

#[gpui::test]
async fn a_subagent_folder_that_links_to_the_session_folder_lists_a_file_once(
    cx: &mut TestAppContext,
) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    fs.create_symlink(Path::new("/code/link"), FOLDER.into())
        .await
        .expect("the link is made");
    let id = checkout.start(Harness::ClaudeCode);
    checkout.start_subagent("/code/link");
    checkout.write("a.rs", "one\ntwo\n").await;
    checkout.run_subagent_command(Harness::ClaudeCode, "make");
    checkout.assert_changes(id, &[("a.rs", Some("one\n"), "one\ntwo\n")]);
}

#[gpui::test]
async fn a_subagent_in_a_repository_below_a_plain_folder_changes_files(cx: &mut TestAppContext) {
    let repository = Path::new("/code/worktree");
    let mut checkout = Checkout::new(&[], cx).await;
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    let recursive = RemoveOptions {
        recursive: true,
        ..Default::default()
    };
    fs.remove_dir(&Path::new(FOLDER).join(".git"), recursive)
        .await
        .expect("the folder is there");
    checkout
        .fs
        .insert_tree(repository, json!({".git": {}, "a.rs": "one\n"}))
        .await;
    let committed = [("a.rs", "one\n".to_string())];
    let dot_git = repository.join(".git");
    checkout
        .fs
        .set_head_and_index_for_repo(&dot_git, &committed);
    checkout.fs.set_head_for_repo(&dot_git, &committed, "first");
    let id = checkout.start(Harness::ClaudeCode);
    checkout.start_subagent("/code/worktree");
    checkout
        .fs
        .insert_file(repository.join("a.rs"), b"one\ntwo\n".to_vec())
        .await;
    checkout.run_subagent_command(Harness::ClaudeCode, "make");
    checkout.assert_changes(id, &[("/code/worktree/a.rs", Some("one\n"), "one\ntwo\n")]);
}

#[gpui::test]
async fn files_in_a_nested_repository_are_in_the_changes_until_committed_there(
    cx: &mut TestAppContext,
) {
    let nested = Path::new(FOLDER).join("nested");
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    checkout
        .fs
        .insert_tree(&nested, json!({".git": {}, "b.rs": "one\n"}))
        .await;
    let dot_git = nested.join(".git");
    let committed = [("b.rs", "one\n".to_string())];
    checkout
        .fs
        .set_head_and_index_for_repo(&dot_git, &committed);
    checkout.fs.set_head_for_repo(&dot_git, &committed, "first");
    let id = checkout.start(Harness::ClaudeCode);
    checkout.write("nested/b.rs", "one\ntwo\n").await;
    checkout.run_command("make");
    checkout.assert_changes(id, &[("nested/b.rs", Some("one\n"), "one\ntwo\n")]);

    let committed = [("b.rs", "one\ntwo\n".to_string())];
    checkout
        .fs
        .set_head_and_index_for_repo(&dot_git, &committed);
    checkout
        .fs
        .set_head_for_repo(&dot_git, &committed, "second");
    checkout.run_command("git -C nested commit -am second");
    checkout.assert_changes(id, &[]);
}

#[gpui::test]
async fn files_a_background_command_writes_after_the_turn_are_in_the_changes(
    cx: &mut TestAppContext,
) {
    let mut checkout = Checkout::new(&[("a.rs", "one\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    let agent = checkout.agent();
    agent.update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "generate", "title": "generate",
            "kind": "execute", "status": "in_progress",
            "rawInput": {"command": "generate", "run_in_background": true}}),
    );
    agent.update(
        "s",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "generate",
            "status": "completed"}),
    );
    end_turn(&agent);
    checkout.assert_changes(id, &[]);

    checkout.write("gen.rs", "made\n").await;
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "generate",
            "_meta": {"terminal_exit": {"terminal_id": "generate", "exit_code": 0}}}),
    );
    checkout.assert_changes(id, &[("gen.rs", None, "made\n")]);
}

#[gpui::test]
async fn a_renamed_file_is_one_change_until_committed(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("big.rs", "one\ntwo\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    fs.rename(
        &Path::new(FOLDER).join("big.rs"),
        &Path::new(FOLDER).join("core.rs"),
        RenameOptions::default(),
    )
    .await
    .expect("the file is there");
    checkout.run_command("git mv big.rs core.rs");

    let renamed = [("core.rs", Some("one\ntwo\n"), "one\ntwo\n")];
    checkout.assert_changes(id, &renamed);
    assert_eq!(checkout.shown_lines(id), (0, 0));
    let renamed_from = checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        session
            .thread
            .read(cx)
            .changed_diffs()
            .iter()
            .map(|diff| diff.renamed_from.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(renamed_from, [Some(Path::new(FOLDER).join("big.rs"))]);

    end_turn(&checkout.agent());
    checkout.assert_changes(id, &renamed);
    checkout.commit(&[("core.rs", "one\ntwo\n")], "second");
    checkout.run_command("git commit -m rename");
    checkout.assert_changes(id, &[]);
}

async fn rename(checkout: &mut Checkout, from: &str, to: &str) {
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    fs.rename(
        &Path::new(FOLDER).join(from),
        &Path::new(FOLDER).join(to),
        RenameOptions::default(),
    )
    .await
    .expect("the file is there");
    checkout.run_command("git mv");
}

#[gpui::test]
async fn a_renamed_large_file_has_no_changed_lines(cx: &mut TestAppContext) {
    let text = "a line of a large file\n".repeat(70_000);
    let mut checkout = Checkout::new(&[("big.rs", text.as_str())], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    rename(&mut checkout, "big.rs", "core.rs").await;
    checkout.settle();

    let diffs = checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        session
            .thread
            .read(cx)
            .changed_diffs()
            .iter()
            .map(|diff| (diff.state, diff.added, diff.removed))
            .collect::<Vec<_>>()
    });
    assert_eq!(diffs, [(DiffState::Ready, 0, 0)]);
}

#[gpui::test]
async fn a_renamed_file_that_is_then_deleted_is_not_a_rename(cx: &mut TestAppContext) {
    let mut checkout = Checkout::new(&[("big.rs", "one\n")], cx).await;
    let id = checkout.start(Harness::ClaudeCode);
    rename(&mut checkout, "big.rs", "core.rs").await;
    end_turn(&checkout.agent());
    checkout.settle();

    checkout.start_turn(id);
    let fs: &dyn fs::Fs = checkout.fs.as_ref();
    fs.remove_file(&Path::new(FOLDER).join("core.rs"), RemoveOptions::default())
        .await
        .expect("the file is there");
    checkout.run_command("rm core.rs");
    // The new path left the list with its file, so what took it away is listed by itself.
    checkout.assert_changes(
        id,
        &[
            ("big.rs", Some("one\n"), ""),
            ("core.rs", Some("one\n"), ""),
        ],
    );
    let is_renamed = checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        session
            .thread
            .read(cx)
            .changed_diffs()
            .iter()
            .any(|diff| diff.renamed_from.is_some())
    });
    assert!(!is_renamed);
}
