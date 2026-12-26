//! What a session shows when its agent works in another worktree or folder than it started in.

use std::path::{Path, PathBuf};

use fs::{Fs as _, RemoveOptions};
use gpui::TestAppContext;
use serde_json::{Value, json};

use crate::{command_changes_tests::Checkout, harness::Harness, thread_store::ThreadId};

const WORKTREE: &str = "/code/trees/fix-login";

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
