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

    // Fetch ignores clicks until the remotes are loaded, which the branch rows don't
    // wait for. Update is only drawn once they are.
    scenario.center_of("ICON-VcsUpdate").await;
    scenario.click("ICON-Fetch", Modifiers::none()).await;

    scenario
        .wait_for("the fetch", |_| {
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
