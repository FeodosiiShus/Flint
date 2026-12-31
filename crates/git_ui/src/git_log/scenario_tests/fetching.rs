use super::*;
use crate::branch_operations::smart_operation::SmartOperationDialog;

#[gpui::test]
async fn fetching_from_the_branches_pane_shows_the_new_remote_commits(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remote = repository_with_remote(&sandbox);
    let repository = remote.repository.clone();
    let local = head(&repository);
    let publisher = remote.publisher.clone();
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    scenario.center_of(&format!("COMMIT_ROW-{local}")).await;
    scenario
        .center_of("BRANCH_ROW-refs/remotes/origin/main")
        .await;
    let published = commit_file(&publisher, "p.txt", "published\n", "published work");
    git(&publisher, &["push", "-q", "origin", "main"]);

    let fetch = scenario.center_of("ICON-Fetch").await;
    scenario
        .wait_for("the fetch", |scenario| {
            scenario.cx.simulate_click(fetch, Modifiers::none());
            scenario.cx.run_until_parked();
            git(&repository, &["rev-parse", "refs/remotes/origin/main"]) == published
        })
        .await;
    scenario.center_of(&format!("COMMIT_ROW-{published}")).await;
    assert_eq!(head(&repository), local);
    assert_eq!(
        git(&repository, &["rev-parse", "refs/remotes/origin/main"]),
        published
    );
}

/// The branches whose rows have the icon of the current branch.
fn marked_as_current(scenario: &mut Scenario) -> Vec<String> {
    let icons = scenario
        .cx
        .debug_bounds_with_prefix("BRANCH_ICON-CurrentBranch");
    scenario
        .cx
        .debug_bounds_with_prefix("BRANCH_ROW-refs/")
        .into_iter()
        .filter(|(_, row)| icons.iter().any(|(_, icon)| row.contains(&icon.center())))
        .filter_map(|(name, _)| name.strip_prefix("BRANCH_ROW-").map(ToOwned::to_owned))
        .collect()
}

#[gpui::test]
async fn external_git_checkout_moves_the_mark_of_the_current_branch(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let repository = history.repository.clone();
    let mut scenario = Scenario::open(cx, sandbox, &[&repository]).await;
    scenario.center_of("BRANCH_ROW-refs/heads/feature").await;
    scenario
        .wait_for("the mark of main", |scenario| {
            marked_as_current(scenario) == ["refs/heads/main"]
        })
        .await;

    git(&repository, &["checkout", "-q", "feature"]);
    scenario
        .wait_for("the mark of feature", |scenario| {
            marked_as_current(scenario) == ["refs/heads/feature"]
        })
        .await;

    git(&repository, &["checkout", "-q", "-b", "made-outside"]);
    scenario
        .wait_for("the mark of the new branch", |scenario| {
            marked_as_current(scenario) == ["refs/heads/made-outside"]
        })
        .await;
}

#[gpui::test]
async fn external_git_checkout_in_a_linked_worktree_moves_the_mark_of_the_current_branch(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let history = branched_history(&sandbox);
    let linked = sandbox.root.join("linked");
    let linked_text = linked.to_str().expect("the temporary path is UTF-8");
    git(
        &history.repository,
        &["worktree", "add", "-q", "-b", "linked", linked_text, "main"],
    );
    let mut scenario = Scenario::open(cx, sandbox, &[&linked]).await;
    scenario.center_of("BRANCH_ROW-refs/heads/linked").await;
    scenario
        .wait_for("the mark of linked", |scenario| {
            marked_as_current(scenario) == ["refs/heads/linked"]
        })
        .await;

    git(&linked, &["checkout", "-q", "-b", "made-outside"]);
    scenario
        .wait_for("the mark of the new branch", |scenario| {
            marked_as_current(scenario) == ["refs/heads/made-outside"]
        })
        .await;
}

async fn open_file(scenario: &mut Scenario, root: &Path, name: &str) {
    let path = root.join(name);
    scenario
        .workspace
        .update_in(&mut scenario.cx, |workspace, window, cx| {
            workspace.open_abs_path(path, workspace::OpenOptions::default(), window, cx)
        })
        .await
        .expect("the file opens");
    scenario.cx.run_until_parked();
}

fn close_file(scenario: &mut Scenario, name: &str) {
    let name = name.to_string();
    scenario
        .workspace
        .update_in(&mut scenario.cx, |workspace, window, cx| {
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
    scenario.cx.run_until_parked();
}

fn open_file_names(scenario: &mut Scenario) -> Vec<String> {
    scenario.workspace.read_with(&scenario.cx, |workspace, cx| {
        workspace
            .items(cx)
            .filter_map(|item| item.project_path(cx))
            .map(|path| path.path.as_unix_str().to_string())
            .collect()
    })
}

fn known_branch(scenario: &Scenario) -> Option<String> {
    scenario.project.read_with(&scenario.cx, |project, cx| {
        let repository = project.active_repository(cx)?;
        let branch = repository.read(cx).branch.as_ref()?;
        Some(branch.name().to_string())
    })
}

async fn checkout_branch_from_log(
    scenario: &mut Scenario,
    history: &History,
    name: &str,
    expected_tabs: &[&str],
) {
    // The branch is on disk before the operation that made it has finished. Its dialog is still
    // open then, and a click on the log would only reach the dialog's backdrop.
    scenario
        .wait_for("the dialog to close", |scenario| !scenario.modal_is_open())
        .await;
    // Flint learns about the new branch from a scan after that. Until then the commit menu takes
    // the branch that was left for the current one and doesn't offer to check it out.
    let on_disk = checked_out_branch(&history.repository);
    scenario
        .wait_for("Flint to notice the current branch", |scenario| {
            known_branch(scenario).as_deref().unwrap_or("HEAD") == on_disk
        })
        .await;
    scenario.activate_log();
    scenario.right_click_commit(&history.third).await;
    scenario.hover_menu_entry("Checkout").await;
    scenario.choose(name).await;
    let repository = history.repository.clone();
    let name = name.to_string();
    let expected_tabs: Vec<String> = expected_tabs.iter().map(|tab| tab.to_string()).collect();
    scenario
        .wait_for("the branch checkout", move |scenario| {
            checked_out_branch(&repository) == name && open_file_names(scenario) == expected_tabs
        })
        .await;
}

/// Switches to `feature` and back through the log's Checkout submenu,
/// leaving `main` with `a.txt` open and `feature` remembered with `f.txt`.
async fn remember_both_workspaces(scenario: &mut Scenario, history: &History) {
    let repository = history.repository.clone();
    open_file(scenario, &repository, "a.txt").await;
    scenario.activate_log();
    scenario.right_click_commit(&history.feature_second).await;
    scenario.hover_menu_entry("Checkout").await;
    scenario.choose("feature").await;
    scenario
        .wait_for("the checkout of feature", |_| {
            checked_out_branch(&repository) == "feature"
        })
        .await;
    close_file(scenario, "a.txt");
    open_file(scenario, &repository, "f.txt").await;
    checkout_branch_from_log(scenario, history, "main", &["a.txt"]).await;
}

#[gpui::test]
async fn branch_workspace_git_log_checkout_revision_saves_and_restores_open_files(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;
    let repository = history.repository.clone();
    remember_both_workspaces(&mut scenario, &history).await;

    open_file(&mut scenario, &repository, "b.txt").await;

    scenario.activate_log();
    scenario.right_click_commit(&history.first).await;
    scenario.choose_starting_with("Checkout Revision").await;
    scenario
        .wait_for("the detached checkout", |_| {
            head(&repository) == history.first
        })
        .await;
    assert_eq!(checked_out_branch(&repository), "HEAD");
    close_file(&mut scenario, "b.txt");

    checkout_branch_from_log(&mut scenario, &history, "main", &["a.txt", "b.txt"]).await;
    scenario
        .wait_for("the main workspace to come back", |scenario| {
            open_file_names(scenario) == vec!["a.txt".to_string(), "b.txt".to_string()]
        })
        .await;
    assert_eq!(
        open_file_names(&mut scenario),
        vec!["a.txt".to_string(), "b.txt".to_string()]
    );
}

#[gpui::test]
async fn branch_workspace_git_log_new_branch_with_checkout_saves_and_restores_open_files(
    cx: &mut TestAppContext,
) {
    let (mut scenario, history) = open_branched(cx).await;
    let repository = history.repository.clone();
    remember_both_workspaces(&mut scenario, &history).await;

    open_file(&mut scenario, &repository, "b.txt").await;

    scenario.activate_log();
    scenario.right_click_commit(&history.first).await;
    scenario.choose("New Branch…").await;
    scenario.wait_for_modal().await;
    scenario.cx.simulate_input("from-first");
    scenario.cx.dispatch_action(menu::Confirm);
    scenario
        .wait_for("the new branch", |_| {
            checked_out_branch(&repository) == "from-first"
        })
        .await;
    close_file(&mut scenario, "b.txt");

    checkout_branch_from_log(&mut scenario, &history, "main", &["a.txt", "b.txt"]).await;
    scenario
        .wait_for("the main workspace to come back", |scenario| {
            open_file_names(scenario) == vec!["a.txt".to_string(), "b.txt".to_string()]
        })
        .await;
    assert_eq!(
        open_file_names(&mut scenario),
        vec!["a.txt".to_string(), "b.txt".to_string()]
    );
}

pub(super) async fn wait_for_stash_offer(scenario: &mut Scenario) {
    scenario
        .wait_for("the offer to stash", |scenario| {
            scenario.workspace.read_with(&scenario.cx, |workspace, cx| {
                workspace.active_modal::<SmartOperationDialog>(cx).is_some()
            })
        })
        .await;
}
