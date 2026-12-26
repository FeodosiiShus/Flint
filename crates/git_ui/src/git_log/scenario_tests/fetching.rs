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
