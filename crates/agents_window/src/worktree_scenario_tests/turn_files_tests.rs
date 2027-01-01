//! What a turn changed, remembered when the turn ends.

use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use serde_json::json;

use super::{AgentsTest, Fixture, text};
use crate::thread::ComputedDiff;

impl AgentsTest {
    /// The thread takes its filesystem from the global app state, which the
    /// app always has; the scenario tests that need real git set it up too.
    fn with_global_app_state(&mut self) {
        let app_state = self
            .view
            .read_with(&self.cx, |this, _| this.app_state.clone());
        self.cx
            .update(|_, cx| crate::AppState::set_global(app_state, cx));
    }

    /// The files of every turn so far, in turn order.
    fn remembered_turn_files(&mut self) -> Vec<Vec<ComputedDiff>> {
        let mut turns: Vec<(usize, Vec<ComputedDiff>)> = Vec::new();
        self.view.read_with(&self.cx, |this, cx| {
            let thread = this
                .active_session()
                .expect("a session is active")
                .thread
                .read(cx);
            for index in 0..thread.entries.len() {
                let files = thread.turn_files(index).1;
                if !files.is_empty() {
                    turns.push((index, files.to_vec()));
                }
            }
        });
        turns.sort_by_key(|(index, _)| *index);
        turns.into_iter().map(|(_, files)| files).collect()
    }

    async fn wait_for_turn_files(&mut self, turns: usize) -> Vec<Vec<ComputedDiff>> {
        for _ in 0..500 {
            self.cx.run_until_parked();
            let remembered = self.remembered_turn_files();
            if remembered.len() == turns {
                return remembered;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        panic!(
            "the files of {turns} turn(s) are not remembered; remembered: {:?}",
            self.remembered_turn_files()
                .iter()
                .map(|files| files
                    .iter()
                    .map(|file| file.path().to_string_lossy().into_owned())
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
    }

    /// Waits until the agent has the prompt and the opening checkpoint of
    /// the turn has been taken, so the edits made afterwards are the turn's.
    async fn wait_for_turn(&mut self) {
        // The opening checkpoint itself runs real git on real threads, so
        // the executor has to be allowed to park and wait for it, as the
        // other real-git helpers here do.
        self.cx.executor().allow_parking();
        for _attempt in 0..500 {
            self.cx.run_until_parked();
            let ready = self.view.read_with(&self.cx, |this, cx| {
                let thread = this
                    .active_session()
                    .expect("a session is active")
                    .thread
                    .read(cx);
                thread.turn_files_opening_ready_for_test()
            });
            let prompted = self
                .launcher
                .agent()
                .received
                .lock()
                .iter()
                .any(|message| message["method"] == "session/prompt");
            if (prompted && ready) || (prompted && !self.folder_is_a_repository()) {
                return;
            }
            self.cx.executor().timer(Duration::from_millis(10)).await;
        }
        panic!("the turn did not start");
    }

    fn folder_is_a_repository(&self) -> bool {
        self.view.read_with(&self.cx, |this, cx| {
            let thread = this
                .active_session()
                .expect("a session is active")
                .thread
                .read(cx);
            thread.working_directory().join(".git").exists()
                || thread
                    .working_directory()
                    .ancestors()
                    .any(|ancestor| ancestor.join(".git").exists())
        })
    }

    fn last_prompt(&mut self) -> serde_json::Value {
        let agent = self.launcher.agent();
        agent
            .received
            .lock()
            .iter()
            .rev()
            .find(|message| message["method"] == "session/prompt")
            .map(|message| message["id"].clone())
            .expect("the agent received a prompt")
    }

    /// Ends the turn that the fake agent is answering, as `end_turn` does.
    fn respond_end_turn(&mut self, stop_reason: &str) {
        let prompt = self.last_prompt();
        self.launcher
            .agent()
            .respond(&prompt, json!({"stopReason": stop_reason}));
        self.cx.run_until_parked();
    }

    fn report_edit(&mut self, id: &str, path: &Path, old_text: &str, new_text: &str) {
        let path = text(path);
        self.launcher.agent().update(
            "session-1",
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Edit",
                "kind": "edit", "status": "completed", "content": [{"type": "diff",
                    "path": path, "oldText": old_text, "newText": new_text}]}),
        );
        self.cx.run_until_parked();
    }
}

fn described(
    rows: &[ComputedDiff],
    root: &Path,
) -> Vec<(String, Option<String>, String, usize, usize)> {
    rows.iter()
        .map(|row| {
            (
                row.path()
                    .strip_prefix(root)
                    .unwrap_or(row.path())
                    .to_string_lossy()
                    .into_owned(),
                row.file.old_text.clone(),
                row.file.new_text.clone(),
                row.added,
                row.removed,
            )
        })
        .collect()
}

#[gpui::test]
async fn a_turn_remembers_only_the_files_it_edits_in_a_repository(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    // Two untracked files from before the turn.
    std::fs::write(app.join("before-one.txt"), "before one\n").expect("the file is written");
    std::fs::write(app.join("before-two.txt"), "before two\n").expect("the file is written");
    // One tracked file with a change that predates the turn; the turn edits
    // a different line of it.
    let tracked = app.join("packages/web/index.ts");
    std::fs::write(
        &tracked,
        "export {}\nexport const before = 1\nexport const two = 2\n",
    )
    .expect("the file is written");
    let edited = app.join("edited.ts");
    std::fs::write(&edited, "one\ntwo\n").expect("the file is written");
    let shell_edited = app.join("shell-edited.ts");
    std::fs::write(&shell_edited, "shell\n").expect("the file is written");

    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("edit two files");
    test.start().await;
    // The opening checkpoint is taken when the turn starts, so the edits are
    // made only after the prompt has gone out.
    test.wait_for_turn().await;

    let edited_new = "one\ntwo\nthree\n";
    std::fs::write(&edited, edited_new).expect("the file is written");
    test.report_edit("edit-one", &edited, "one\ntwo\n", edited_new);
    // A file changed by a shell command, not by an edit tool.
    std::fs::write(&shell_edited, "shell\nchanged\n").expect("the file is written");
    // And one more line of the tracked file.
    std::fs::write(
        &tracked,
        "export {}\nexport const before = 1\nexport const two = 22\n",
    )
    .expect("the file is written");
    test.respond_end_turn("end_turn");

    let turns = test.wait_for_turn_files(1).await;
    assert_eq!(turns.len(), 1);
    let rows = described(&turns[0], app);
    let names: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(
        names,
        ["edited.ts", "packages/web/index.ts", "shell-edited.ts"],
        "rows: {rows:?}"
    );
    assert_eq!(rows[0].1.as_deref(), Some("one\ntwo\n"));
    assert_eq!(rows[0].2, edited_new);
    assert_eq!((rows[0].3, rows[0].4), (1, 0));
    // Only the line this turn changed, not the one from before the turn: the
    // old text is the text at the start of the turn, `before` included.
    assert_eq!(
        rows[1].1.as_deref(),
        Some("export {}\nexport const before = 1\nexport const two = 2\n")
    );
    assert_eq!(
        rows[1].2,
        "export {}\nexport const before = 1\nexport const two = 22\n"
    );
    assert_eq!((rows[1].3, rows[1].4), (1, 1));
}

#[gpui::test]
async fn a_stopped_turn_remembers_the_files_it_changed(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    let file = app.join("stopped.ts");
    let new_text = "stopped\n";
    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("edit a file and stop");
    test.start().await;
    test.wait_for_turn().await;
    std::fs::write(&file, new_text).expect("the file is written");
    test.report_edit("edit-stopped", &file, "", new_text);
    test.respond_end_turn("cancelled");

    let turns = test.wait_for_turn_files(1).await;
    let rows = described(&turns[0], app);
    assert_eq!(rows.len(), 1, "rows: {rows:?}");
    assert!(rows[0].0.ends_with("stopped.ts"));
    assert_eq!(rows[0].1, None);
    assert_eq!(rows[0].2, new_text);
}

#[gpui::test]
async fn a_turn_ended_by_a_second_stop_remembers_the_files_it_changed(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    let file = app.join("stopped-twice.ts");
    let new_text = "stopped twice\n";
    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("edit a file and stop twice");
    test.start().await;
    test.wait_for_turn().await;
    std::fs::write(&file, new_text).expect("the file is written");
    test.report_edit("edit-stopped-twice", &file, "", new_text);

    // The agent ignores the first stop; only the second one ends it, through
    // the closing of the thread over the same turn.
    let thread = test.view.read_with(&test.cx, |this, _cx| {
        this.active_session()
            .expect("a session is active")
            .thread
            .clone()
    });
    thread.update(&mut test.cx, |thread, cx| thread.cancel(cx));
    test.cx.run_until_parked();
    test.cx.executor().advance_clock(Duration::from_secs(10));
    test.cx.run_until_parked();
    thread.update(&mut test.cx, |thread, cx| thread.cancel(cx));
    test.cx.run_until_parked();

    let turns = test.wait_for_turn_files(1).await;
    let rows = described(&turns[0], app);
    assert_eq!(rows.len(), 1, "rows: {rows:?}");
    assert!(rows[0].0.ends_with("stopped-twice.ts"));
    assert_eq!(rows[0].2, new_text);
}

#[gpui::test]
async fn a_failed_turn_remembers_the_files_it_changed(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    let file = app.join("failed.ts");
    let new_text = "failed\n";
    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("edit a file and fail");
    test.start().await;
    test.wait_for_turn().await;
    std::fs::write(&file, new_text).expect("the file is written");
    test.report_edit("edit-failed", &file, "", new_text);
    let prompt = test.last_prompt();
    test.launcher.agent().fail(&prompt, "overloaded");
    test.cx.run_until_parked();

    let turns = test.wait_for_turn_files(1).await;
    let rows = described(&turns[0], app);
    assert_eq!(rows.len(), 1, "rows: {rows:?}");
    assert!(rows[0].0.ends_with("failed.ts"));
    assert_eq!(rows[0].2, new_text);
}

#[gpui::test]
async fn a_turn_remembers_added_deleted_and_renamed_files(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    let renamed_from = app.join("старое имя.txt");
    let renamed_to = app.join("новое 😀.txt");
    let deleted = app.join("deleted.txt");
    std::fs::write(&renamed_from, "same\n").expect("the file is written");
    std::fs::write(&deleted, "gone\n").expect("the file is written");

    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("add, delete and rename");
    test.start().await;
    test.wait_for_turn().await;
    let added = app.join("added.txt");
    std::fs::write(&added, "new\n").expect("the file is written");
    std::fs::remove_file(&deleted).expect("the file is removed");
    std::fs::rename(&renamed_from, &renamed_to).expect("the file is renamed");
    test.respond_end_turn("end_turn");

    let turns = test.wait_for_turn_files(1).await;
    let rows = &turns[0];
    let names: Vec<String> = rows
        .iter()
        .map(|row| {
            row.path()
                .strip_prefix(app)
                .unwrap_or(row.path())
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert!(
        names.iter().any(|name| name == "added.txt"),
        "rows: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "deleted.txt"),
        "rows: {names:?}"
    );
    assert!(
        names.iter().any(|name| name == "новое 😀.txt"),
        "rows: {names:?}"
    );
    let renamed = rows
        .iter()
        .find(|row| row.path().ends_with("новое 😀.txt"))
        .expect("the renamed file is listed");
    assert_eq!(
        renamed
            .renamed_from
            .as_deref()
            .map(|path| path.to_string_lossy().into_owned()),
        Some(format!("{}", renamed_from.display()))
    );
    let added_row = rows
        .iter()
        .find(|row| row.path().ends_with("added.txt"))
        .expect("the added file is listed");
    assert!(added_row.file.old_text.is_none());
    assert_eq!((added_row.added, added_row.removed), (1, 0));
    let deleted_row = rows
        .iter()
        .find(|row| row.path().ends_with("deleted.txt"))
        .expect("the deleted file is listed");
    assert_eq!(deleted_row.file.new_text, "");
    assert_eq!((deleted_row.added, deleted_row.removed), (0, 1));
}

#[gpui::test]
async fn a_turn_without_a_repository_remembers_the_reported_edits(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let folder = directory.path().to_path_buf();
    let file = folder.join("reported.ts");
    let new_text = "one\ntwo\n";
    let mut test = AgentsTest::open(&folder, cx).await;
    test.with_global_app_state();
    test.write_task("edit reported");
    test.start().await;
    test.wait_for_turn().await;
    test.report_edit("edit-reported", &file, "one\n", new_text);
    test.report_edit("edit-reported-again", &file, new_text, "one\ntwo\nthree\n");
    test.respond_end_turn("end_turn");

    let turns = test.wait_for_turn_files(1).await;
    let rows = described(&turns[0], &folder);
    assert_eq!(rows.len(), 1, "rows: {rows:?}");
    assert!(rows[0].0.ends_with("reported.ts"));
    assert_eq!(rows[0].1.as_deref(), Some("one\n"));
    assert_eq!(rows[0].2, "one\ntwo\nthree\n");
    assert_eq!((rows[0].3, rows[0].4), (2, 0));
}

#[gpui::test]
async fn a_later_turn_and_a_commit_do_not_change_an_earlier_turn(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    let first_file = app.join("first.ts");
    std::fs::write(&first_file, "first\n").expect("the file is written");
    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("edit first");
    test.start().await;
    test.wait_for_turn().await;
    std::fs::write(&first_file, "first\nsecond\n").expect("the file is written");
    test.report_edit("edit-first", &first_file, "", "first\nsecond\n");
    test.respond_end_turn("end_turn");
    let first_turns = test.wait_for_turn_files(1).await;
    assert_eq!(described(&first_turns[0], app).len(), 1);

    // A later edit by hand does not change it either.
    std::fs::write(&first_file, "edited by hand\n").expect("the file is written");
    test.cx.run_until_parked();
    let remembered = test.remembered_turn_files();
    assert_eq!(remembered.len(), 1, "rows: {remembered:?}");
    assert_eq!(
        described(&remembered[0], app),
        described(&first_turns[0], app)
    );
}

#[gpui::test]
async fn a_turn_that_changed_nothing_has_no_files(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("change nothing");
    test.start().await;
    test.wait_for_turn().await;
    test.respond_end_turn("end_turn");
    test.cx.executor().advance_clock(Duration::from_millis(500));
    test.cx.run_until_parked();
    assert!(test.remembered_turn_files().is_empty());
}

#[gpui::test]
async fn a_file_back_to_its_old_text_is_not_remembered(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let app = &fixture.app;
    let file = app.join("packages/web/index.ts");
    let original = std::fs::read_to_string(&file).expect("the file is read");
    let mut test = AgentsTest::open(app, cx).await;
    test.with_global_app_state();
    test.write_task("edit and undo");
    test.start().await;
    test.wait_for_turn().await;
    std::fs::write(&file, "changed\n").expect("the file is written");
    std::fs::write(&file, &original).expect("the file is restored");
    test.respond_end_turn("end_turn");
    test.cx.executor().advance_clock(Duration::from_millis(500));
    test.cx.run_until_parked();
    assert!(test.remembered_turn_files().is_empty());
}
