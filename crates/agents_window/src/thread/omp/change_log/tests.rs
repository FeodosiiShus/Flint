use std::{path::PathBuf, sync::Arc};

use async_compression::futures::bufread::GzipEncoder;
use fs::{FakeFs, Fs as _};
use futures::AsyncReadExt as _;
use gpui::{Entity, TestAppContext};
use serde_json::{Value, json};

use super::{CHANGE_LOG, READ_INTERVAL, TEXTS_DIRECTORY, with_hunks};
use crate::{
    acp::{
        AgentLauncher as _,
        tests::{FakeLauncher, method},
    },
    thread::{
        AgentThread,
        omp::tests::{omp_agent, session_id, start_omp},
    },
};

const MAIN: &str = "acp:main";

struct Session {
    fs: Arc<FakeFs>,
    directory: PathBuf,
    log: String,
}

impl Session {
    async fn new(launcher: &FakeLauncher, cx: &mut TestAppContext) -> Self {
        let fs = FakeFs::new(cx.executor());
        let directory = launcher
            .home_directory()
            .join(".omp/agent/sessions/-code-app")
            .join(format!("2026-01-01_{}", session_id()));
        fs.create_dir(&directory.join(TEXTS_DIRECTORY))
            .await
            .unwrap();
        Self {
            fs,
            directory,
            log: String::new(),
        }
    }

    async fn keep_text(&self, name: &str, text: &str) {
        let mut compressed = Vec::new();
        GzipEncoder::new(text.as_bytes())
            .read_to_end(&mut compressed)
            .await
            .unwrap();
        self.fs
            .insert_file(self.directory.join(TEXTS_DIRECTORY).join(name), compressed)
            .await;
    }

    async fn record(&mut self, agent: &str, tool: &str, path: &str, change: Value) {
        let mut record = json!({"type": "change", "at": 1, "agent": agent, "tool": tool,
            "path": path, "sum": "0"});
        if agent != MAIN {
            record["parent"] = MAIN.into();
        }
        for (key, value) in change.as_object().unwrap() {
            record[key] = value.clone();
        }
        self.log.push_str(&format!("{record}\n"));
        self.fs
            .insert_file(
                self.directory.join(CHANGE_LOG),
                self.log.clone().into_bytes(),
            )
            .await;
    }
}

fn finish_tool(launcher: &FakeLauncher, id: &str, name: &str, content: Value) {
    launcher.agent().update(
        &session_id(),
        json!({"sessionUpdate": "tool_call", "toolCallId": id, "name": name, "title": name,
            "kind": "edit", "status": "completed", "content": content}),
    );
}

fn changes(
    thread: &Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> Vec<(String, Option<String>, String)> {
    cx.executor().advance_clock(READ_INTERVAL);
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        thread
            .changed_files()
            .into_iter()
            .map(|file| {
                (
                    file.path.display().to_string(),
                    file.old_text,
                    file.new_text,
                )
            })
            .collect()
    })
}

#[gpui::test]
async fn the_changed_files_are_those_of_omp_and_all_its_subagents(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
    });
    let thread = start_omp(&launcher, cx);
    let mut session = Session::new(&launcher, cx).await;
    let fs = session.fs.clone();
    thread.update(cx, |thread, _| thread.fs = Some(fs));
    let file = |path: &str, old_text: Option<&str>, new_text: &str| {
        (
            path.to_string(),
            old_text.map(str::to_string),
            new_text.to_string(),
        )
    };

    session.keep_text("large", "one\ntwo\nthree\n").await;
    session
        .record(
            MAIN,
            "edit",
            "/code/app/large.rs",
            json!({"base": "large", "edit": [[1, 1, ["TWO"]]]}),
        )
        .await;
    finish_tool(&launcher, "large", "edit", json!([]));
    assert_eq!(
        changes(&thread, cx),
        [file(
            "/code/app/large.rs",
            Some("one\ntwo\nthree\n"),
            "one\nTWO\nthree\n"
        )],
        "omp sends no texts with an edit of a large file"
    );

    session.keep_text("created", "fn new() {}\n").await;
    session.keep_text("gone", "old\n").await;
    session.keep_text("same", "kept\n").await;
    session.keep_text("scratch", "print()\n").await;
    for (tool, path, change) in [
        (
            "edit",
            "/code/app/large.rs",
            json!({"gap": [[0, 1, ["ONE"]]], "edit": [[3, 0, ["four"]]]}),
        ),
        (
            "write",
            "/code/app/new.rs",
            json!({"base": null, "edit": "created"}),
        ),
        (
            "bash",
            "/code/app/gone.rs",
            json!({"base": "gone", "edit": null}),
        ),
        (
            "edit",
            "/code/app/same.rs",
            json!({"base": "same", "edit": [[0, 1, ["changed"]]]}),
        ),
        (
            "edit",
            "/code/app/same.rs",
            json!({"edit": [[0, 1, ["kept"]]]}),
        ),
        (
            "bash",
            "/tmp/scratch.py",
            json!({"base": null, "edit": "scratch"}),
        ),
        (
            "write",
            "/code/other/notes.md",
            json!({"base": null, "edit": "scratch"}),
        ),
        (
            "edit",
            "/code/app/unreadable.rs",
            json!({"base": "missing", "edit": [[0, 1, ["x"]]]}),
        ),
    ] {
        session.record("Editor", tool, path, change).await;
    }
    finish_tool(
        &launcher,
        "small",
        "edit",
        json!([
            {"type": "diff", "path": "/code/app/new.rs", "oldText": "stale\n", "newText": "stale 2\n"},
            {"type": "diff", "path": "/code/app/unreadable.rs", "oldText": "a\n", "newText": "x\n"},
        ]),
    );
    let mut expected = vec![
        file(
            "/code/app/large.rs",
            Some("one\ntwo\nthree\n"),
            "ONE\nTWO\nthree\nfour\n",
        ),
        file("/code/app/new.rs", None, "fn new() {}\n"),
        file("/code/app/gone.rs", Some("old\n"), ""),
        file("/code/other/notes.md", None, "print()\n"),
        file("/code/app/unreadable.rs", Some("a\n"), "x\n"),
    ];
    assert_eq!(changes(&thread, cx), expected);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.changed_file_writes().collect::<Vec<_>>(),
            [2, 1, 1, 1, 1]
        );
        let large = &thread.changed_diffs()[0];
        assert_eq!((large.added, large.removed), (3, 2));
    });

    session
        .record(
            "Editor",
            "edit",
            "/code/app/new.rs",
            json!({"edit": [[1, 0, ["fn newer() {}"]]]}),
        )
        .await;
    assert_eq!(
        changes(&thread, cx),
        expected,
        "nothing tells of the change yet"
    );
    thread.update(cx, |thread, cx| thread.send("go on".into(), cx));
    expected[1] = file("/code/app/new.rs", None, "fn new() {}\nfn newer() {}\n");
    assert_eq!(changes(&thread, cx), expected, "the end of a turn does");
}

#[gpui::test]
async fn changes_of_a_background_subagent_are_read_after_the_turn(cx: &mut TestAppContext) {
    let launcher = omp_agent(|message, agent| {
        if method(message) == Some("session/prompt") {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "tool_call", "toolCallId": "task", "name": "task",
                "title": "task", "kind": "other", "status": "completed",
                "rawOutput": {"details": {
                    "async": {"state": "running", "jobId": "Scout", "type": "task"},
                    "progress": [{"id": "Scout", "status": "running"}],
                }}}),
            );
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
    });
    let thread = start_omp(&launcher, cx);
    let mut session = Session::new(&launcher, cx).await;
    let fs = session.fs.clone();
    thread.update(cx, |thread, cx| {
        thread.fs = Some(fs);
        thread.send("go".into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(changes(&thread, cx), []);

    session
        .record(
            "Scout",
            "write",
            "/code/app/new.rs",
            json!({"base": null, "edit": [[0, 0, ["fn new() {}", ""]]]}),
        )
        .await;
    assert_eq!(
        changes(&thread, cx),
        [(
            "/code/app/new.rs".to_string(),
            None,
            "fn new() {}\n".to_string()
        )]
    );
}

#[gpui::test]
async fn a_committed_file_comes_back_with_only_what_is_new(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    let mut session = Session::new(&launcher, cx).await;
    let fs = session.fs.clone();
    thread.update(cx, |thread, _| thread.fs = Some(fs));
    let path = "/code/app/large.rs";

    session.keep_text("large", "one\ntwo\n").await;
    session
        .record(
            MAIN,
            "edit",
            path,
            json!({"base": "large", "edit": [[1, 1, ["TWO"]]]}),
        )
        .await;
    finish_tool(&launcher, "first", "edit", json!([]));
    assert_eq!(changes(&thread, cx).len(), 1);

    thread.update(cx, |thread, cx| {
        let files = thread.uncommitted_files();
        thread.note_committed(files, cx);
    });
    assert_eq!(changes(&thread, cx), []);

    session
        .record(MAIN, "edit", path, json!({"edit": [[2, 0, ["three"]]]}))
        .await;
    finish_tool(&launcher, "second", "edit", json!([]));
    assert_eq!(
        changes(&thread, cx),
        [(
            path.to_string(),
            Some("one\nTWO\n".to_string()),
            "one\nTWO\nthree\n".to_string()
        )]
    );
}

#[gpui::test]
async fn a_stashed_file_comes_back_when_it_is_popped(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    let mut session = Session::new(&launcher, cx).await;
    let fs = session.fs.clone();
    thread.update(cx, |thread, _| thread.fs = Some(fs));
    let path = "/code/app/a.rs";

    session.keep_text("before", "one\n").await;
    session
        .record(
            MAIN,
            "edit",
            path,
            json!({"base": "before", "edit": [[1, 0, ["two"]]]}),
        )
        .await;
    finish_tool(&launcher, "edit", "edit", json!([]));
    let shown = changes(&thread, cx);
    assert_eq!(shown.len(), 1);

    thread.update(cx, |thread, cx| {
        let files = thread.uncommitted_files().into_iter();
        let stashed = files.map(|file| file.as_committed(Some("one\n"))).collect();
        thread.note_committed(stashed, cx);
    });
    assert_eq!(changes(&thread, cx), []);

    let read = |disk: &str, cx: &mut TestAppContext| {
        thread.update(cx, |thread, cx| {
            let files = thread.hidden_files().into_iter();
            let uncommitted = files
                .filter_map(|file| file.uncommitted_again(Some("one\n"), Some(disk)))
                .collect();
            thread.note_uncommitted(uncommitted, cx);
        });
        changes(&thread, cx)
    };
    assert_eq!(read("mine\n", cx), []);
    assert_eq!(read("one\ntwo\n", cx), shown);
}

#[gpui::test]
async fn a_file_changed_after_its_commit_shows_only_what_is_new(cx: &mut TestAppContext) {
    let launcher = omp_agent(|_, _| {});
    let thread = start_omp(&launcher, cx);
    let mut session = Session::new(&launcher, cx).await;
    let fs = session.fs.clone();
    thread.update(cx, |thread, _| thread.fs = Some(fs));
    let path = "/code/app/a.rs";

    // Both changes are in the log before anyone looks at the repository.
    session.keep_text("before", "one\n").await;
    for change in [
        json!({"base": "before", "edit": [[1, 0, ["two"]]]}),
        json!({"edit": [[2, 0, ["three"]]]}),
    ] {
        session.record(MAIN, "edit", path, change).await;
    }
    finish_tool(&launcher, "edits", "edit", json!([]));
    let shown = |old_text: &str| {
        [(
            path.to_string(),
            Some(old_text.to_string()),
            "one\ntwo\nthree\n".to_string(),
        )]
    };
    let commit = |text: &str, cx: &mut TestAppContext| {
        thread.update(cx, |thread, cx| {
            let files = thread.uncommitted_files().into_iter();
            let committed = files.filter_map(|file| file.committed_in(text)).collect();
            thread.note_committed(committed, cx);
        });
        changes(&thread, cx)
    };
    assert_eq!(commit("one\n", cx), shown("one\n"));
    assert_eq!(commit("one\ntwo\n", cx), shown("one\ntwo\n"));
    assert_eq!(commit("one\ntwo\n", cx), shown("one\ntwo\n"));
}

#[test]
fn hunks_replace_lines_and_reject_a_text_they_do_not_fit() {
    let hunk = |start, removed, added: &[&str]| {
        (
            start,
            removed,
            added
                .iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        with_hunks("a\nb\nc\nd", &[hunk(0, 1, &["A"]), hunk(3, 1, &["D", "E"])]).as_deref(),
        Some("A\nb\nc\nD\nE")
    );
    assert_eq!(
        with_hunks("", &[hunk(0, 0, &["a", ""])]).as_deref(),
        Some("a\n")
    );
    assert_eq!(with_hunks("a\nb", &[hunk(0, 2, &[])]).as_deref(), Some(""));
    assert_eq!(with_hunks("a", &[hunk(3, 1, &["x"])]), None);
    assert_eq!(
        with_hunks("a\nb\nc", &[hunk(2, 1, &["x"]), hunk(0, 1, &["y"])]),
        None
    );
}
