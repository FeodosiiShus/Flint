use super::*;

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
