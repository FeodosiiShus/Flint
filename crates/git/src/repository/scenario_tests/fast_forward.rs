use super::*;

async fn update_topic(repository: &Path, cx: &TestAppContext) -> Result<RemoteCommandOutput> {
    open(repository, cx)
        .fast_forward_branch(
            "origin".to_string(),
            "topic".to_string(),
            "topic".to_string(),
            askpass(cx),
            environment(),
            cx.to_async(),
        )
        .await
}

fn publish_topic(remotes: &Remotes, file: &str) -> String {
    git(&remotes.teammate, &["fetch", "origin"]);
    git(
        &remotes.teammate,
        &["checkout", "-B", "topic", "origin/topic"],
    );
    let theirs = commit_file(&remotes.teammate, file, "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "topic"]);
    theirs
}

fn worktree_on_topic(sandbox: &Sandbox) -> (Remotes, PathBuf) {
    let remotes = sandbox.remotes();
    let linked = sandbox.path("linked");
    add_worktree(&remotes.local, &linked, "topic");
    git(&linked, &["push", "-u", "origin", "topic"]);
    (remotes, linked)
}

#[gpui::test]
async fn a_branch_open_in_another_worktree_is_updated_there(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let (remotes, linked) = worktree_on_topic(&sandbox);
    let theirs = publish_topic(&remotes, "theirs.txt");

    update_topic(&remotes.local, cx).await.unwrap();

    assert_eq!(tip(&remotes.local, "refs/heads/topic"), theirs);
    assert_eq!(read(&linked, "theirs.txt"), "theirs\n");
    assert_eq!(porcelain(&linked), "");
    assert_eq!(current_ref(&remotes.local), "refs/heads/main");
}

#[gpui::test]
async fn a_diverged_branch_of_another_worktree_stays_as_it_is(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let (remotes, linked) = worktree_on_topic(&sandbox);
    publish_topic(&remotes, "theirs.txt");
    let ours = commit_file(&linked, "ours.txt", "ours\n", "ours");

    update_topic(&remotes.local, cx).await.unwrap_err();

    assert_eq!(head(&linked), ours);
    assert_eq!(porcelain(&linked), "");
}

#[gpui::test]
async fn updating_another_worktree_keeps_its_ignored_file(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let (remotes, linked) = worktree_on_topic(&sandbox);
    write(&remotes.local, ".git/info/exclude", "theirs.txt\n");
    write(&linked, "theirs.txt", "only here\n");
    publish_topic(&remotes, "theirs.txt");

    update_topic(&remotes.local, cx).await.unwrap_err();

    assert_eq!(read(&linked, "theirs.txt"), "only here\n");
}

#[gpui::test]
async fn a_linked_worktree_checks_its_own_fetch_result(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    let linked = sandbox.path("linked");
    add_worktree(&remotes.local, &linked, "topic");
    let theirs = commit_file(&remotes.teammate, "theirs.txt", "theirs\n", "theirs");
    git(&remotes.teammate, &["push", "origin", "main"]);
    let repository = open(&linked, cx);

    fetch_branch(&repository, "main", cx).await.unwrap();
    assert_eq!(tip(&remotes.local, "refs/remotes/origin/main"), theirs);

    rename_on_the_remote(&remotes, "main", "trunk");
    assert_eq!(
        fetch_branch(&repository, "main", cx)
            .await
            .unwrap_err()
            .to_string(),
        "origin no longer has a branch named main"
    );
}
