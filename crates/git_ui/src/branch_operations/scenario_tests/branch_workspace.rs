use super::*;

use gpui::{Focusable as _, TaskExt as _, VisualContext as _};
use workspace::{Pane, SplitRight, TogglePinTab};
use zed_actions::git::ViewUncommittedChanges;

async fn open_file(fixture: &mut GitFixture, root: &Path, name: &str) {
    let path = root.join(name);
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            workspace.open_abs_path(path, workspace::OpenOptions::default(), window, cx)
        })
        .await
        .expect("the file opens");
    fixture.cx.run_until_parked();
}

fn close_file(fixture: &mut GitFixture, name: &str) {
    let name = name.to_string();
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            for pane in workspace.panes().to_vec() {
                let item_id = pane.read(cx).items().find_map(|item| {
                    let path = item.project_path(cx)?;
                    (path.path.as_unix_str() == name).then(|| item.item_id())
                });
                if let Some(item_id) = item_id {
                    pane.update(cx, |pane, cx| {
                        pane.close_item_by_id(item_id, workspace::SaveIntent::Close, window, cx)
                            .detach_and_log_err(cx)
                    });
                }
            }
        });
    fixture.cx.run_until_parked();
}

fn open_file_names(fixture: &mut GitFixture) -> Vec<String> {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .items(cx)
            .filter_map(|item| item.project_path(cx))
            .map(|path| path.path.as_unix_str().to_string())
            .collect()
    })
}

async fn wait_for_branch(fixture: &mut GitFixture, name: &str) {
    fixture
        .wait_for("the branch to change", |fixture| {
            fixture
                .context
                .repository
                .read_with(&fixture.cx, |repository, _| {
                    repository
                        .branch
                        .as_ref()
                        .is_some_and(|branch| branch.name() == name)
                })
        })
        .await;
}

async fn wait_for_tabs(fixture: &mut GitFixture, expected: &[&str]) {
    let expected: Vec<String> = expected.iter().map(|name| name.to_string()).collect();
    fixture
        .wait_for("the open files", |fixture| {
            open_file_names(fixture) == expected
        })
        .await;
}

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
        .read_with(&fixture.cx, |workspace, _| workspace.panes().len());
    let active = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.active_pane().clone());
    focus_pane(fixture, &active);
    fixture.cx.dispatch_action(SplitRight::default());
    fixture.cx.run_until_parked();
    let panes = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.panes().to_vec());
    assert_eq!(panes.len(), before + 1, "{:?}", panes_tabs(fixture));
    panes
        .into_iter()
        .find(|pane| pane.entity_id() != active.entity_id())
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

async fn wait_for_panes(fixture: &mut GitFixture, expected: &[PaneTabs]) {
    let expected = expected.to_vec();
    // Settle like the other waits do, then compare once: tabs are reopened
    // one by one, so a snapshot taken mid-restore must not be mistaken for
    // the restored sides. The restored notice is shown after the reopening.
    fixture
        .wait_for("the restored notice", |fixture| {
            restored_notice_shown(fixture)
        })
        .await;
    scans_complete(fixture).await;
    assert_eq!(panes_tabs(fixture), expected);
}

fn restored_notice_shown(fixture: &mut GitFixture) -> bool {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| {
                view.downcast::<crate::branch_operations::branch_notification::BranchNotification>()
                    .ok()
            })
            .any(|notification| {
                notification
                    .read(cx)
                    .notice()
                    .message
                    .contains("has been restored")
            })
    })
}

async fn checkout_branch(fixture: &mut GitFixture, branch: &str) {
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

async fn scans_complete(fixture: &mut GitFixture) {
    let project = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.project().clone());
    project
        .update(&mut fixture.cx, |project, cx| {
            project.git_scans_complete(cx)
        })
        .await;
    fixture.cx.run_until_parked();
}

/// Switches to `topic` and back in Flint, leaving `main` with `file.txt`
/// open and `topic` remembered with `topic.txt` open. Both files exist on
/// both branches, so a restore can always reopen them.
async fn remember_both_workspaces(fixture: &mut GitFixture, root: &Path) {
    open_file(fixture, root, "file.txt").await;
    menu(fixture, MenuAction::Checkout, RefTarget::local("topic"));
    reported(fixture, "Checked out topic").await;
    wait_for_branch(fixture, "topic").await;
    close_file(fixture, "file.txt");
    open_file(fixture, root, "topic.txt").await;
    menu(fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(fixture, "Checked out main").await;
    wait_for_branch(fixture, "main").await;
    scans_complete(fixture).await;
    wait_for_tabs(fixture, &["file.txt"]).await;
}

/// A sandbox where `topic.txt` and `main.txt` exist on both branches, so a
/// restore to either branch can always reopen them.
async fn both_files_sandbox(cx: &mut TestAppContext) -> Sandbox {
    let sandbox = branches_ahead_of_main(cx).await;
    let root = sandbox.root.clone();
    commit_file(&root, "main.txt", "main").await;
    commit_file(&root, "topic.txt", "topic").await;
    sandbox
}

#[gpui::test]
async fn branch_workspace_checkout_and_rebase_saves_and_restores_open_files(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = both_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    remember_both_workspaces(&mut fixture, &root).await;

    open_file(&mut fixture, &root, "main.txt").await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "main.txt".to_string()]
    );

    menu(
        &mut fixture,
        MenuAction::CheckoutAndRebase,
        RefTarget::local("topic"),
    );
    wait_for_branch(&mut fixture, "topic").await;
    scans_complete(&mut fixture).await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    assert_eq!(current(&root).await, "topic");

    menu(&mut fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(&mut fixture, "Checked out main").await;
    wait_for_branch(&mut fixture, "main").await;
    scans_complete(&mut fixture).await;
    wait_for_tabs(&mut fixture, &["file.txt", "main.txt"]).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "main.txt".to_string()]
    );
}

#[gpui::test]
async fn branch_workspace_external_checkout_saves_the_branch_it_leaves(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = both_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    remember_both_workspaces(&mut fixture, &root).await;

    open_file(&mut fixture, &root, "topic.txt").await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "topic.txt".to_string()]
    );

    git(&root, &["switch", "-q", "topic"]).await;
    wait_for_branch(&mut fixture, "topic").await;
    git_jobs_finished(&mut fixture).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "topic.txt".to_string()],
        "an outside checkout closed or replaced the open files"
    );

    // Close a tab on `topic`, so the tabs on return can only be right if
    // leaving `main` outside Flint saved them.
    close_file(&mut fixture, "topic.txt");
    assert_eq!(open_file_names(&mut fixture), vec!["file.txt".to_string()]);

    menu(&mut fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(&mut fixture, "Checked out main").await;
    wait_for_branch(&mut fixture, "main").await;
    scans_complete(&mut fixture).await;
    wait_for_tabs(&mut fixture, &["file.txt", "topic.txt"]).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "topic.txt".to_string()]
    );
}

#[gpui::test]
async fn branch_workspace_external_commit_and_detached_head_close_nothing(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = both_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    remember_both_workspaces(&mut fixture, &root).await;
    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Checked out topic").await;
    wait_for_branch(&mut fixture, "topic").await;
    scans_complete(&mut fixture).await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;
    open_file(&mut fixture, &root, "file.txt").await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["topic.txt".to_string(), "file.txt".to_string()]
    );

    let head_before = fixture
        .context
        .repository
        .read_with(&fixture.cx, |repository, _| {
            repository
                .head_commit
                .as_ref()
                .map(|commit| commit.sha.to_string())
        });
    commit_file(&root, "outside.txt", "outside").await;
    fixture
        .wait_for("Flint to notice the commit", |fixture| {
            fixture
                .context
                .repository
                .read_with(&fixture.cx, |repository, _| {
                    repository
                        .head_commit
                        .as_ref()
                        .map(|commit| commit.sha.to_string())
                })
                != head_before
        })
        .await;
    git_jobs_finished(&mut fixture).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["topic.txt".to_string(), "file.txt".to_string()],
        "a commit outside Flint changed the open files"
    );

    git(&root, &["checkout", "-q", "HEAD~1"]).await;
    fixture
        .wait_for("the detached HEAD", |fixture| {
            fixture
                .context
                .repository
                .read_with(&fixture.cx, |repository, _| repository.branch.is_none())
        })
        .await;
    git_jobs_finished(&mut fixture).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["topic.txt".to_string(), "file.txt".to_string()],
        "a detached HEAD outside Flint changed the open files"
    );

    git(&root, &["switch", "-q", "topic"]).await;
    wait_for_branch(&mut fixture, "topic").await;
    git_jobs_finished(&mut fixture).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["topic.txt".to_string(), "file.txt".to_string()],
        "returning to the branch changed the open files"
    );

    menu(&mut fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(&mut fixture, "Checked out main").await;
    wait_for_branch(&mut fixture, "main").await;
    wait_for_tabs(&mut fixture, &["file.txt"]).await;
    assert_eq!(open_file_names(&mut fixture), vec!["file.txt".to_string()]);
}

#[gpui::test]
async fn checking_out_a_local_branch_switches_head_to_it(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = sandbox(cx).await;
    git(&root, &["switch", "-q", "-c", "topic"]).await;
    commit_file(&root, "topic.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::Checkout,
        RefTarget::local("topic"),
    );
    reported(&mut fixture, "Checked out topic").await;

    assert_eq!(current(&root).await, "topic");
    assert!(root.join("topic.txt").exists());
    assert_eq!(stashes(&root).await, "");
}

#[gpui::test]
async fn branch_workspace_same_head_checkout_then_external_switch_saves_the_branch_it_leaves(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = both_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    remember_both_workspaces(&mut fixture, &root).await;

    open_file(&mut fixture, &root, "main.txt").await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "main.txt".to_string()]
    );

    // Overwriting the branch that is already checked out, with checkout,
    // leaves HEAD on `main`: no scan reports a new head, so the mark this
    // checkout leaves behind must be taken here, not by a later scan.
    menu(
        &mut fixture,
        MenuAction::NewBranchFrom,
        RefTarget::local("main"),
    );
    fixture.cx.simulate_input("main");
    fixture.cx.run_until_parked();
    click(&mut fixture, "NEW_BRANCH_OVERWRITE");
    fixture.cx.dispatch_action(menu::Confirm);
    reported(&mut fixture, "Checked out new branch main from main").await;
    wait_for_branch(&mut fixture, "main").await;
    scans_complete(&mut fixture).await;
    wait_for_tabs(&mut fixture, &["file.txt", "main.txt"]).await;

    open_file(&mut fixture, &root, "topic.txt").await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec![
            "file.txt".to_string(),
            "main.txt".to_string(),
            "topic.txt".to_string()
        ]
    );

    git(&root, &["switch", "-q", "topic"]).await;
    wait_for_branch(&mut fixture, "topic").await;
    git_jobs_finished(&mut fixture).await;

    // Close a tab on `topic`, so the tabs on return can only be right if
    // leaving `main` outside Flint saved them.
    close_file(&mut fixture, "topic.txt");
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "main.txt".to_string()]
    );

    menu(&mut fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(&mut fixture, "Checked out main").await;
    wait_for_branch(&mut fixture, "main").await;
    scans_complete(&mut fixture).await;
    wait_for_tabs(&mut fixture, &["file.txt", "main.txt", "topic.txt"]).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec![
            "file.txt".to_string(),
            "main.txt".to_string(),
            "topic.txt".to_string()
        ]
    );
}

async fn commit_conflicting_change(root: &Path) {
    commit_content(root, "shared.txt", BASE, "shared").await;
    git(root, &["switch", "-q", "topic"]).await;
    commit_content(root, "shared.txt", FIRST_LINE_CHANGED, "theirs").await;
    git(root, &["switch", "-q", "main"]).await;
    commit_content(root, "shared.txt", FIRST_LINE_OTHER, "ours").await;
}

#[gpui::test]
async fn branch_workspace_conflicting_checkout_and_rebase_restores_open_files(
    cx: &mut TestAppContext,
) {
    let Sandbox { directory, root } = both_files_sandbox(cx).await;
    commit_conflicting_change(&root).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    remember_both_workspaces(&mut fixture, &root).await;
    open_file(&mut fixture, &root, "main.txt").await;

    menu(
        &mut fixture,
        MenuAction::CheckoutAndRebase,
        RefTarget::local("topic"),
    );
    close_conflicts(&mut fixture).await;
    wait_for_tabs(&mut fixture, &["topic.txt"]).await;

    git(&root, &["rebase", "--abort"]).await;
    wait_for_branch(&mut fixture, "topic").await;
    git_jobs_finished(&mut fixture).await;
    menu(&mut fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(&mut fixture, "Checked out main").await;
    wait_for_tabs(&mut fixture, &["file.txt", "main.txt"]).await;
}

#[gpui::test]
async fn a_new_branch_dialog_stays_open_when_its_rebase_stops(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = both_files_sandbox(cx).await;
    git(&root, &["switch", "-q", "topic"]).await;
    commit_file(&root, "blocked.txt", "topic").await;
    git(&root, &["switch", "-q", "main"]).await;
    commit_file(&root, "later.txt", "later").await;
    // An untracked file in the way halts the rebase without a conflict to resolve.
    write(&root, "blocked.txt", "untracked");
    let mut fixture = GitFixture::open(cx, directory).await;

    menu(
        &mut fixture,
        MenuAction::NewBranchFrom,
        RefTarget::local("main"),
    );
    fixture.cx.simulate_input("topic");
    fixture.cx.run_until_parked();
    click(&mut fixture, "NEW_BRANCH_OVERWRITE");
    fixture.cx.dispatch_action(menu::Confirm);
    answer(&mut fixture, "Rebase onto Remote").await;
    reported(&mut fixture, "Rebase Error").await;
    git_jobs_finished(&mut fixture).await;

    assert!(has_modal(&mut fixture), "the dialog closed as a success");
}

#[gpui::test]
async fn branch_workspace_remote_checkout_and_rebase_saves_and_restores_open_files(
    cx: &mut TestAppContext,
) {
    let sandbox = remote_sandbox(cx).await;
    commit_file(&sandbox.root, "file_on_main.txt", "main").await;
    git(&sandbox.root, &["push", "-q", "origin", "main"]).await;
    git(&sandbox.other, &["pull", "-q"]).await;
    publish_branch(&sandbox, "feature", "feature.txt").await;
    let RemoteSandbox {
        directory, root, ..
    } = sandbox;
    let mut fixture = GitFixture::open(cx, directory).await;
    open_file(&mut fixture, &root, "file_on_main.txt").await;

    menu(
        &mut fixture,
        MenuAction::CheckoutAndRebase,
        RefTarget::remote("origin/feature"),
    );
    wait_for_branch(&mut fixture, "feature").await;
    scans_complete(&mut fixture).await;
    close_file(&mut fixture, "file_on_main.txt");
    open_file(&mut fixture, &root, "feature.txt").await;

    menu(&mut fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(&mut fixture, "Checked out main").await;
    wait_for_tabs(&mut fixture, &["file_on_main.txt"]).await;
}

#[gpui::test]
async fn branch_workspace_external_rebase_closes_nothing(cx: &mut TestAppContext) {
    let Sandbox { directory, root } = both_files_sandbox(cx).await;
    let mut fixture = GitFixture::open(cx, directory).await;
    remember_both_workspaces(&mut fixture, &root).await;
    open_file(&mut fixture, &root, "main.txt").await;

    git(&root, &["rebase", "-q", "main", "topic"]).await;
    wait_for_branch(&mut fixture, "topic").await;
    git_jobs_finished(&mut fixture).await;
    assert_eq!(
        open_file_names(&mut fixture),
        vec!["file.txt".to_string(), "main.txt".to_string()]
    );

    close_file(&mut fixture, "main.txt");
    menu(&mut fixture, MenuAction::Checkout, RefTarget::local("main"));
    reported(&mut fixture, "Checked out main").await;
    wait_for_tabs(&mut fixture, &["file.txt", "main.txt"]).await;
}

/// A sandbox where `numbers.txt`, `crlf.txt` and `greet.ts` from the report
/// exist on both branches, like `main.txt` and `topic.txt` already do.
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
        &[PaneTabs {
            tabs: vec!["topic.txt".to_string()],
            pinned_count: 0,
            active_tab: Some("topic.txt".to_string()),
            is_active_pane: true,
        }],
    )
    .await;

    checkout_branch(&mut fixture, "main").await;
    wait_for_panes(&mut fixture, &main_split_like_the_report()).await;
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
    wait_for_panes(&mut fixture, &expected).await;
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
    wait_for_panes(&mut fixture, &main_split_like_the_report()).await;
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
    wait_for_panes(&mut fixture, &before_restore).await;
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
    wait_for_panes(&mut fixture, &expected).await;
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
    wait_for_panes(&mut fixture, &restored).await;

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
    wait_for_panes(&mut fixture, &split).await;
}
