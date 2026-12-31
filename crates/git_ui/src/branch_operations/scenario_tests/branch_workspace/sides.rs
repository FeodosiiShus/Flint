use super::*;

use crate::branch_operations::branch_workspace::restored_message;
use editor::Editor;
use gpui::{Focusable as _, VisualContext as _};
use workspace::{Pane, SplitRight, TogglePinTab};
use zed_actions::git::ViewUncommittedChanges;

/// One side of the editor area as the user sees it: the tab names in order,
/// how many of the leading tabs are pinned, which tab is active, and whether
/// this side is the active pane.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PaneTabs {
    tabs: Vec<String>,
    pinned_count: usize,
    active_tab: Option<String>,
    is_active_pane: bool,
}

fn panes_tabs(fixture: &mut GitFixture) -> Vec<PaneTabs> {
    let panes = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.panes().to_vec());
    panes
        .iter()
        .map(|pane_handle| {
            let is_active_pane = fixture.workspace.read_with(&fixture.cx, |workspace, _| {
                workspace.active_pane() == pane_handle
            });
            pane_handle.read_with(&fixture.cx, |pane, cx| {
                let active = pane.active_item_index();
                PaneTabs {
                    tabs: pane
                        .items()
                        .map(|item| item.tab_content_text(0, cx).to_string())
                        .collect(),
                    pinned_count: pane.pinned_count(),
                    active_tab: pane
                        .items()
                        .nth(active)
                        .map(|item| item.tab_content_text(0, cx).to_string()),
                    is_active_pane,
                }
            })
        })
        .collect()
}

fn focus_pane(fixture: &mut GitFixture, pane: &Entity<Pane>) {
    pane.update_in(&mut fixture.cx, |pane, window, cx| {
        let focus_handle = pane.focus_handle(cx);
        window.focus(&focus_handle, cx);
    });
    fixture.cx.run_until_parked();
}

fn pane_with_active_tab(fixture: &mut GitFixture, name: &str) -> Entity<Pane> {
    let panes = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.panes().to_vec());
    for pane in &panes {
        let active = pane.read_with(&fixture.cx, |pane, cx| {
            pane.active_item()
                .and_then(|item| item.project_path(cx))
                .map(|path| path.path.as_unix_str().to_string())
        });
        if active.as_deref() == Some(name) {
            return pane.clone();
        }
    }
    panic!(
        "no pane has {name} active: {panes:?}",
        panes = panes_tabs(fixture)
    );
}

fn activate_tab(fixture: &mut GitFixture, pane: &Entity<Pane>, name: &str) {
    focus_pane(fixture, pane);
    pane.update_in(&mut fixture.cx, |pane, window, cx| {
        let index = pane
            .items()
            .position(|item| item.tab_content_text(0, cx).as_ref() == name)
            .unwrap_or_else(|| panic!("no tab {name} in this pane"));
        pane.activate_item(index, true, true, window, cx);
    });
    fixture.cx.run_until_parked();
}

/// Splits the active pane to the right like ⌘\ does: the active tab is
/// cloned into the new right pane, which becomes the active pane.
fn split_active_pane(fixture: &mut GitFixture) -> Entity<Pane> {
    let before = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.panes().to_vec());
    let active = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.active_pane().clone());
    focus_pane(fixture, &active);
    fixture.cx.dispatch_action(SplitRight::default());
    fixture.cx.run_until_parked();
    let panes = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.panes().to_vec());
    assert_eq!(panes.len(), before.len() + 1, "{:?}", panes_tabs(fixture));
    panes
        .into_iter()
        .find(|pane| !before.contains(pane))
        .expect("the split made a new pane")
}

async fn give_workspace_a_database_id(fixture: &mut GitFixture) {
    let db = fixture
        .cx
        .update(|_, cx| workspace::WorkspaceDb::global(cx));
    let workspace_id = db.next_id().await.expect("a workspace id");
    fixture.workspace.update(&mut fixture.cx, |workspace, _| {
        workspace.set_database_id(workspace_id);
    });
}

async fn wait_for_panes(fixture: &mut GitFixture, branch: &str, expected: &[PaneTabs]) {
    let expected = expected.to_vec();
    // Settle like the other waits do, then compare once: tabs are reopened
    // one by one, so a snapshot taken mid-restore must not be mistaken for
    // the restored sides. The restored notice is shown after the reopening.
    fixture
        .wait_for("the restored notice", |fixture| {
            restored_notice_shown(fixture, branch)
        })
        .await;
    scans_complete(fixture).await;
    assert_eq!(panes_tabs(fixture), expected);
}

fn restored_notice_shown(fixture: &mut GitFixture, branch: &str) -> bool {
    let message = restored_message(branch);
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| {
                view.downcast::<crate::branch_operations::branch_notification::BranchNotification>()
                    .ok()
            })
            .any(|notification| notification.read(cx).notice().message.contains(&message))
    })
}

async fn checkout_branch(fixture: &mut GitFixture, branch: &str) {
    // A notice left by an earlier switch must not satisfy a wait of this one.
    fixture.workspace.update(&mut fixture.cx, |workspace, cx| {
        workspace.clear_all_notifications(cx);
    });
    menu(fixture, MenuAction::Checkout, RefTarget::local(branch));
    reported(fixture, &format!("Checked out {branch}")).await;
    let expected_branch = branch.to_string();
    fixture
        .wait_for("the branch to change", |fixture| {
            fixture
                .context
                .repository
                .read_with(&fixture.cx, |repository, _| {
                    repository
                        .branch
                        .as_ref()
                        .is_some_and(|current| current.name() == expected_branch)
                })
        })
        .await;
    scans_complete(fixture).await;
}

/// A sandbox with `numbers.txt`, `crlf.txt` and `greet.ts` from the report
/// committed on `main`.
async fn split_files_sandbox(cx: &mut TestAppContext) -> Sandbox {
    let sandbox = both_files_sandbox(cx).await;
    let root = sandbox.root.clone();
    commit_file(&root, "numbers.txt", "numbers").await;
    commit_file(&root, "crlf.txt", "crlf\n").await;
    commit_file(&root, "greet.ts", "greet").await;
    sandbox
}

/// Leaves `file.txt` open on `main` in one side and `topic.txt` open on
/// `topic` in one side, so both branches have a remembered workspace.
async fn remember_single_pane_workspaces(fixture: &mut GitFixture, root: &Path) {
    open_file(fixture, root, "file.txt").await;
    checkout_branch(fixture, "topic").await;
    close_file(fixture, "file.txt");
    open_file(fixture, root, "topic.txt").await;
    checkout_branch(fixture, "main").await;
    wait_for_tabs(fixture, &["file.txt"]).await;
}

/// The report's setup on `main`: `numbers.txt` pinned first, `crlf.txt`
/// second, then ⌘\ splits with `greet.ts` cloned to the right side. The
/// left copy of `greet.ts` is closed, so each file is in one side only and
/// the right side is the active pane.
async fn split_main_like_the_report(fixture: &mut GitFixture, root: &Path) {
    close_file(fixture, "file.txt");
    open_file(fixture, root, "numbers.txt").await;
    open_file(fixture, root, "crlf.txt").await;
    open_file(fixture, root, "greet.ts").await;
    let left = pane_with_active_tab(fixture, "greet.ts");
    activate_tab(fixture, &left, "numbers.txt");
    fixture.cx.dispatch_action(TogglePinTab);
    fixture.cx.run_until_parked();
    activate_tab(fixture, &left, "greet.ts");
    let right = split_active_pane(fixture);
    // The clone in the right side is the same file; close the left copy by
    // its tab in the left pane only.
    left.update_in(&mut fixture.cx, |pane, window, cx| {
        let item_id = pane
            .items()
            .find(|item| item.tab_content_text(0, cx).as_ref() == "greet.ts")
            .map(|item| item.item_id())
            .expect("the left side has greet.ts");
        pane.close_item_by_id(item_id, workspace::SaveIntent::Close, window, cx)
            .detach_and_log_err(cx);
    });
    fixture.cx.run_until_parked();
    activate_tab(fixture, &left, "crlf.txt");
    activate_tab(fixture, &right, "greet.ts");
}

fn main_split_like_the_report() -> Vec<PaneTabs> {
    vec![
        PaneTabs {
            tabs: vec!["numbers.txt".to_string(), "crlf.txt".to_string()],
            pinned_count: 1,
            active_tab: Some("crlf.txt".to_string()),
            is_active_pane: false,
        },
        PaneTabs {
            tabs: vec!["greet.ts".to_string()],
            pinned_count: 0,
            active_tab: Some("greet.ts".to_string()),
            is_active_pane: true,
        },
    ]
}

#[gpui::test]
async fn switching_branches_and_back_keeps_the_sides_of_a_split_editor(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    split_main_like_the_report(&mut fixture, &root).await;
    assert_eq!(panes_tabs(&mut fixture), main_split_like_the_report());

    checkout_branch(&mut fixture, "topic").await;
    wait_for_panes(
        &mut fixture,
        "topic",
        &[PaneTabs {
            tabs: vec!["topic.txt".to_string()],
            pinned_count: 0,
            active_tab: Some("topic.txt".to_string()),
            is_active_pane: true,
        }],
    )
    .await;

    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &main_split_like_the_report()).await;
}

#[gpui::test]
async fn a_file_open_in_both_sides_stays_in_both_sides_after_switching_branches(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    close_file(&mut fixture, "file.txt");

    open_file(&mut fixture, &root, "numbers.txt").await;
    open_file(&mut fixture, &root, "greet.ts").await;
    let left = pane_with_active_tab(&mut fixture, "greet.ts");
    let right = split_active_pane(&mut fixture);
    // Open `numbers.txt` on the right as well, then close the `greet.ts`
    // clone there, so `greet.ts` stays only on the left and `numbers.txt`
    // is in both sides.
    let numbers = root.join("numbers.txt");
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            let project_path = workspace
                .project()
                .read(cx)
                .find_project_path(&numbers, cx)
                .expect("numbers.txt belongs to the project");
            workspace.open_path(project_path, Some(right.downgrade()), true, window, cx)
        })
        .await
        .expect("numbers.txt opens on the right");
    fixture.cx.run_until_parked();
    right.update_in(&mut fixture.cx, |pane, window, cx| {
        let item_id = pane
            .items()
            .find(|item| item.tab_content_text(0, cx).as_ref() == "greet.ts")
            .map(|item| item.item_id())
            .expect("the right side has the clone");
        pane.close_item_by_id(item_id, workspace::SaveIntent::Close, window, cx)
            .detach_and_log_err(cx);
    });
    fixture.cx.run_until_parked();
    activate_tab(&mut fixture, &right, "numbers.txt");
    activate_tab(&mut fixture, &left, "greet.ts");

    let expected = vec![
        PaneTabs {
            tabs: vec!["numbers.txt".to_string(), "greet.ts".to_string()],
            pinned_count: 0,
            active_tab: Some("greet.ts".to_string()),
            is_active_pane: true,
        },
        PaneTabs {
            tabs: vec!["numbers.txt".to_string()],
            pinned_count: 0,
            active_tab: Some("numbers.txt".to_string()),
            is_active_pane: false,
        },
    ];
    assert_eq!(panes_tabs(&mut fixture), expected);

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &expected).await;
}

#[gpui::test]
async fn a_branch_without_a_split_gets_one_side_and_the_split_returns_after_it(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    split_main_like_the_report(&mut fixture, &root).await;
    assert_eq!(panes_tabs(&mut fixture), main_split_like_the_report());

    checkout_branch(&mut fixture, "topic").await;
    wait_for_panes(
        &mut fixture,
        "topic",
        &[PaneTabs {
            tabs: vec!["topic.txt".to_string()],
            pinned_count: 0,
            active_tab: Some("topic.txt".to_string()),
            is_active_pane: true,
        }],
    )
    .await;
    assert_eq!(panes_tabs(&mut fixture).len(), 1);

    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &main_split_like_the_report()).await;
    assert_side_closes_itself(&mut fixture, "greet.ts");
}

#[gpui::test]
async fn rollback_brings_back_the_sides_and_pins_from_before_the_restore(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    split_main_like_the_report(&mut fixture, &root).await;
    assert_eq!(panes_tabs(&mut fixture), main_split_like_the_report());

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    // Change the sides on `topic` so the restore to `main` really replaces
    // them, and a rollback has sides of its own to bring back.
    open_file(&mut fixture, &root, "numbers.txt").await;
    let topic_pane = pane_with_active_tab(&mut fixture, "numbers.txt");
    activate_tab(&mut fixture, &topic_pane, "topic.txt");
    fixture.cx.dispatch_action(TogglePinTab);
    fixture.cx.run_until_parked();
    let topic_right = split_active_pane(&mut fixture);
    let _ = topic_right;
    let before_restore = panes_tabs(&mut fixture);

    checkout_branch(&mut fixture, "main").await;
    fixture
        .wait_for("the restore of main", |fixture| {
            fixture.reported("Workspace associated with branch 'main' has been restored")
        })
        .await;
    fixture.click_action(
        "Workspace associated with branch 'main' has been restored",
        "Rollback",
    );
    // Rollback closes the notice it was clicked in, so wait for the sides.
    fixture
        .wait_for("the sides from before the restore", |fixture| {
            panes_tabs(fixture) == before_restore
        })
        .await;
    scans_complete(&mut fixture).await;
    assert_eq!(panes_tabs(&mut fixture), before_restore);
}

#[gpui::test]
async fn tabs_that_are_not_files_stay_open_when_the_sides_are_restored(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    split_main_like_the_report(&mut fixture, &root).await;

    fixture.cx.focus(&fixture.workspace);
    fixture.cx.dispatch_action(ViewUncommittedChanges);
    fixture.cx.run_until_parked();
    let expected = panes_tabs(&mut fixture);
    assert!(
        expected
            .iter()
            .flat_map(|pane| pane.tabs.iter())
            .any(|tab| tab == "Uncommitted Changes"),
        "{expected:?}"
    );
    assert_eq!(
        expected
            .iter()
            .flat_map(|pane| pane.tabs.iter())
            .filter(|tab| *tab == "Uncommitted Changes")
            .count(),
        1,
        "{expected:?}"
    );

    checkout_branch(&mut fixture, "topic").await;
    fixture
        .wait_for("topic.txt to be restored", |fixture| {
            fixture.reported("Workspace associated with branch 'topic' has been restored")
                || panes_tabs(fixture)
                    .iter()
                    .flat_map(|pane| pane.tabs.iter())
                    .any(|tab| tab == "topic.txt")
        })
        .await;
    let away = panes_tabs(&mut fixture);
    assert!(
        away.iter()
            .flat_map(|pane| pane.tabs.iter())
            .any(|tab| tab == "Uncommitted Changes"),
        "Uncommitted Changes closed on topic: {away:?}"
    );

    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &expected).await;
}

#[gpui::test]
async fn a_workspace_set_saved_by_an_older_version_is_still_restored(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;

    // What an older Flint saved for `main`: one flat list of files and the
    // active one, with no sides. Seed it while on `topic`, after leaving
    // `main`, so the checkout back to `main` is the one that reads it.
    let repository_path = fixture
        .context
        .repository
        .read_with(&fixture.cx, |repository, _| {
            repository.work_directory_abs_path.clone()
        });
    let key = format!("git_branch_workspace:{}:main", repository_path.display());
    let saved = serde_json::json!({
        "open_paths": [
            root.join("numbers.txt"),
            root.join("crlf.txt"),
            root.join("greet.ts"),
        ],
        "active_path": root.join("crlf.txt"),
    })
    .to_string();
    let store = fixture
        .cx
        .update(|_, cx| db::kvp::KeyValueStore::global(cx));
    store
        .write_kvp(key, saved)
        .await
        .expect("the older set is stored");

    checkout_branch(&mut fixture, "main").await;
    let restored = vec![PaneTabs {
        tabs: vec![
            "numbers.txt".to_string(),
            "crlf.txt".to_string(),
            "greet.ts".to_string(),
        ],
        pinned_count: 0,
        active_tab: Some("crlf.txt".to_string()),
        is_active_pane: true,
    }];
    wait_for_panes(&mut fixture, "main", &restored).await;

    // A set saved by this version then keeps its sides across another
    // round trip through `topic`.
    let left = fixture.workspace.read_with(&fixture.cx, |workspace, _| {
        workspace
            .panes()
            .first()
            .expect("the restored side is open")
            .clone()
    });
    activate_tab(&mut fixture, &left, "greet.ts");
    let right = split_active_pane(&mut fixture);
    left.update_in(&mut fixture.cx, |pane, window, cx| {
        let item_id = pane
            .items()
            .find(|item| item.tab_content_text(0, cx).as_ref() == "greet.ts")
            .map(|item| item.item_id())
            .expect("the left side has greet.ts");
        pane.close_item_by_id(item_id, workspace::SaveIntent::Close, window, cx)
            .detach_and_log_err(cx);
    });
    fixture.cx.run_until_parked();
    activate_tab(&mut fixture, &left, "crlf.txt");
    activate_tab(&mut fixture, &right, "greet.ts");
    let split = panes_tabs(&mut fixture);
    assert_eq!(split.len(), 2, "{split:?}");

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &split).await;
}

/// A sandbox like `split_files_sandbox` with untracked files, which stay on
/// disk over a checkout until a test deletes them.
async fn untracked_files_sandbox(cx: &mut TestAppContext, names: &[&str]) -> Sandbox {
    let sandbox = split_files_sandbox(cx).await;
    for name in names {
        std::fs::write(sandbox.root.join(name), "Заметка 🙂\n").expect("the file is written");
    }
    sandbox
}

async fn open_in_pane(fixture: &mut GitFixture, root: &Path, pane: &Entity<Pane>, name: &str) {
    let path = root.join(name);
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            let project_path = workspace
                .project()
                .read(cx)
                .find_project_path(&path, cx)
                .expect("the file belongs to the project");
            workspace.open_path(project_path, Some(pane.downgrade()), true, window, cx)
        })
        .await
        .expect("the file opens in the pane");
    fixture.cx.run_until_parked();
}

fn close_tab(fixture: &mut GitFixture, pane: &Entity<Pane>, name: &str) {
    pane.update_in(&mut fixture.cx, |pane, window, cx| {
        let item_id = pane
            .items()
            .find(|item| item.tab_content_text(0, cx).as_ref() == name)
            .map(|item| item.item_id())
            .expect("the tab is in this side");
        pane.close_item_by_id(item_id, workspace::SaveIntent::Close, window, cx)
            .detach_and_log_err(cx);
    });
    fixture.cx.run_until_parked();
}

/// Splits the active side and leaves only `name` in the new one.
async fn split_with(fixture: &mut GitFixture, root: &Path, name: &str) -> Entity<Pane> {
    let right = split_active_pane(fixture);
    let cloned = panes_tabs(fixture)
        .into_iter()
        .find(|pane| pane.is_active_pane)
        .and_then(|pane| pane.active_tab)
        .expect("the new side has the clone");
    open_in_pane(fixture, root, &right, name).await;
    close_tab(fixture, &right, &cloned);
    right
}

fn side(tabs: &[&str], pinned_count: usize, active_tab: &str, is_active_pane: bool) -> PaneTabs {
    PaneTabs {
        tabs: tabs.iter().map(|tab| tab.to_string()).collect(),
        pinned_count,
        active_tab: Some(active_tab.to_string()),
        is_active_pane,
    }
}

/// A side that a restore touched must close like any other when it empties.
fn assert_side_closes_itself(fixture: &mut GitFixture, name: &str) {
    let before = panes_tabs(fixture).len();
    let pane = pane_with_active_tab(fixture, name);
    close_tab(fixture, &pane, name);
    assert_eq!(
        panes_tabs(fixture).len(),
        before - 1,
        "{:?}",
        panes_tabs(fixture)
    );
}

#[gpui::test]
async fn a_missing_pinned_file_does_not_pin_the_next_one(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = untracked_files_sandbox(cx, &["notes.txt"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    close_file(&mut fixture, "file.txt");
    open_file(&mut fixture, &root, "notes.txt").await;
    fixture.cx.dispatch_action(TogglePinTab);
    fixture.cx.run_until_parked();
    open_file(&mut fixture, &root, "crlf.txt").await;
    split_with(&mut fixture, &root, "greet.ts").await;

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    std::fs::remove_file(root.join("notes.txt")).expect("the file is deleted");
    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(
        &mut fixture,
        "main",
        &[
            side(&["crlf.txt"], 0, "crlf.txt", false),
            side(&["greet.ts"], 0, "greet.ts", true),
        ],
    )
    .await;
    assert_side_closes_itself(&mut fixture, "greet.ts");
}

#[gpui::test]
async fn a_side_with_only_tabs_that_are_not_files_keeps_them(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    split_main_like_the_report(&mut fixture, &root).await;
    let right = pane_with_active_tab(&mut fixture, "greet.ts");
    fixture.cx.focus(&fixture.workspace);
    fixture.cx.dispatch_action(ViewUncommittedChanges);
    fixture.cx.run_until_parked();
    close_tab(&mut fixture, &right, "greet.ts");
    let expected = panes_tabs(&mut fixture);
    assert_eq!(
        expected.last(),
        Some(&side(
            &["Uncommitted Changes"],
            0,
            "Uncommitted Changes",
            true
        ))
    );

    checkout_branch(&mut fixture, "topic").await;
    wait_for_panes(
        &mut fixture,
        "topic",
        &[side(
            &["topic.txt", "Uncommitted Changes"],
            0,
            "topic.txt",
            true,
        )],
    )
    .await;
    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &expected).await;
}

#[gpui::test]
async fn sides_still_close_themselves_when_every_saved_file_is_gone(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = untracked_files_sandbox(cx, &["notes.txt", "todo.txt"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    close_file(&mut fixture, "file.txt");
    open_file(&mut fixture, &root, "notes.txt").await;
    split_with(&mut fixture, &root, "todo.txt").await;

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    std::fs::remove_file(root.join("notes.txt")).expect("the file is deleted");
    std::fs::remove_file(root.join("todo.txt")).expect("the file is deleted");
    checkout_branch(&mut fixture, "main").await;
    fixture
        .wait_for("the restored notice", |fixture| {
            restored_notice_shown(fixture, "main")
        })
        .await;
    assert_eq!(open_file_names(&mut fixture), Vec::<String>::new());
    assert_eq!(
        panes_tabs(&mut fixture).len(),
        1,
        "{:?}",
        panes_tabs(&mut fixture)
    );

    open_file(&mut fixture, &root, "crlf.txt").await;
    split_with(&mut fixture, &root, "greet.ts").await;
    // The first side is the one that was there during the restore.
    assert_side_closes_itself(&mut fixture, "crlf.txt");
}

#[gpui::test]
async fn a_side_whose_files_are_gone_disappears_and_the_active_side_stays(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = untracked_files_sandbox(cx, &["notes.txt"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    close_file(&mut fixture, "file.txt");
    open_file(&mut fixture, &root, "notes.txt").await;
    let middle = split_with(&mut fixture, &root, "numbers.txt").await;
    split_with(&mut fixture, &root, "crlf.txt").await;
    activate_tab(&mut fixture, &middle, "numbers.txt");

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    std::fs::remove_file(root.join("notes.txt")).expect("the file is deleted");
    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(
        &mut fixture,
        "main",
        &[
            side(&["numbers.txt"], 0, "numbers.txt", true),
            side(&["crlf.txt"], 0, "crlf.txt", false),
        ],
    )
    .await;
}

#[gpui::test]
async fn a_file_open_in_two_sides_elsewhere_is_not_doubled_on_return(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    split_main_like_the_report(&mut fixture, &root).await;

    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    open_file(&mut fixture, &root, "greet.ts").await;
    split_active_pane(&mut fixture);
    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &main_split_like_the_report()).await;
}

fn active_editor(fixture: &mut GitFixture) -> Entity<Editor> {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .active_item(cx)
            .and_then(|item| item.act_as::<Editor>(cx))
            .expect("an editor is active")
    })
}

#[gpui::test]
async fn an_editor_keeps_its_undo_history_over_a_switch_and_unsaved_changes_over_a_rollback(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    // The edited file has to be on both branches, so that git carries over
    // what Flint saves before a checkout.
    git(&root, &["switch", "-q", "topic"]).await;
    commit_file(&root, "numbers.txt", "numbers").await;
    git(&root, &["switch", "-q", "main"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    checkout_branch(&mut fixture, "topic").await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    open_file(&mut fixture, &root, "numbers.txt").await;
    checkout_branch(&mut fixture, "main").await;
    wait_for_tabs(&mut fixture, &["file.txt"]).await;
    split_main_like_the_report(&mut fixture, &root).await;
    let left = pane_with_active_tab(&mut fixture, "crlf.txt");
    activate_tab(&mut fixture, &left, "numbers.txt");
    let editor = active_editor(&mut fixture);
    editor.update_in(&mut fixture.cx, |editor, window, cx| {
        editor.insert("Ж🙂", window, cx);
    });
    fixture.cx.run_until_parked();
    let expected = panes_tabs(&mut fixture);

    checkout_branch(&mut fixture, "topic").await;
    fixture
        .wait_for("the restored notice", |fixture| {
            restored_notice_shown(fixture, "topic")
        })
        .await;
    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &expected).await;

    let restored = active_editor(&mut fixture);
    assert_eq!(restored.entity_id(), editor.entity_id());
    restored.update_in(&mut fixture.cx, |editor, window, cx| {
        assert!(editor.text(cx).contains("Ж🙂"), "{}", editor.text(cx));
        editor.undo(&editor::actions::Undo, window, cx);
        assert!(!editor.text(cx).contains("Ж🙂"), "{}", editor.text(cx));
        editor.insert("Ы", window, cx);
    });
    fixture.cx.run_until_parked();

    fixture.click_action(&restored_message("main"), "Rollback");
    fixture
        .wait_for("the side from before the restore", |fixture| {
            panes_tabs(fixture).len() == 1
        })
        .await;
    scans_complete(&mut fixture).await;
    let tabs = fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .items(cx)
            .filter_map(|item| item.act_as::<Editor>(cx))
            .collect::<Vec<_>>()
    });
    let kept = tabs
        .iter()
        .find(|tab| tab.entity_id() == editor.entity_id())
        .expect("the editor is still open");
    kept.read_with(&fixture.cx, |editor, cx| {
        assert!(editor.text(cx).contains('Ы'), "{}", editor.text(cx));
        assert!(editor.buffer().read(cx).is_dirty(cx));
    });
}

#[gpui::test]
async fn a_branch_change_outside_flint_saves_the_sides(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = split_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    give_workspace_a_database_id(&mut fixture).await;
    remember_single_pane_workspaces(&mut fixture, &root).await;
    split_main_like_the_report(&mut fixture, &root).await;

    git(&root, &["switch", "-q", "topic"]).await;
    wait_for_branch(&mut fixture, "topic").await;
    scans_complete(&mut fixture).await;
    let right = pane_with_active_tab(&mut fixture, "greet.ts");
    close_tab(&mut fixture, &right, "greet.ts");
    assert_eq!(panes_tabs(&mut fixture).len(), 1);

    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, "main", &main_split_like_the_report()).await;
}
