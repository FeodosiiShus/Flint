use super::*;

mod sides;

use gpui::TaskExt as _;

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
