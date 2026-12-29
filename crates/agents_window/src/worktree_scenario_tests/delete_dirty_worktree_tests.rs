use super::*;

async fn deleting_asks_in_history(test: &mut AgentsTest, id: ThreadId) -> (String, String) {
    test.click("toggle-agents-history");
    test.hover(&format!("agents-history-row-{id}"));
    test.click(&format!("agents-history-delete-{id}"));
    test.wait_for_prompt().await
}

#[gpui::test]
async fn deleting_a_session_names_it_in_the_question(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let mut test = AgentsTest::open(&fixture.app, cx).await;
    test.write_task("fix the build");
    test.start().await;
    let id = test.active_id();
    test.wait("the session is stored", |this, cx| {
        this.store.read(cx).entry(id).is_some()
    })
    .await;
    test.view.update(&mut test.cx, |this, cx| {
        this.rename_session(id, "Release checklist".into(), cx);
    });
    test.cx.run_until_parked();

    let (message, _) = deleting_asks_in_history(&mut test, id).await;
    assert!(
        message.contains("Release checklist"),
        "the question names the session: {message}"
    );
    test.cx.simulate_prompt_answer("Cancel");
    test.cx.run_until_parked();
    assert!(
        test.stored(id).is_some(),
        "the session stays when the deletion is cancelled"
    );
}

#[gpui::test]
async fn deleting_the_last_session_of_a_dirty_worktree_says_it_stays(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    std::fs::write(fixture.app.join(".git/info/exclude"), ".env\n")
        .expect("the exclude file is written");
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    let changed = worktree.join("packages/web/index.ts");
    std::fs::write(&changed, "export const changed = true;\n")
        .expect("the tracked file is changed");
    std::fs::write(worktree.join(".env"), "secret").expect("the ignored file is written");

    deleting_asks_in_history(&mut test, id).await;
    test.cx.simulate_prompt_answer("Delete");
    test.cx.run_until_parked();

    let (message, detail) = test.wait_for_prompt().await;
    assert_eq!(message, "This session is the only one in this worktree");
    assert!(
        detail.contains(worktree.to_str().expect("the path is unicode")),
        "{detail}"
    );
    assert!(
        detail.contains("\n.env"),
        "the ignored file is named: {detail}"
    );
    let lowered = detail.to_lowercase();
    assert!(
        lowered.contains("uncommitted changes"),
        "the question warns about uncommitted changes: {detail}"
    );
    assert!(
        lowered.contains("stays") || lowered.contains("commit") || lowered.contains("discard"),
        "the question says the worktree stays or what to do first: {detail}"
    );
    test.cx.simulate_prompt_answer("Keep");
    test.cx.run_until_parked();
    test.expect_no_prompt().await;

    assert_eq!(test.stored(id), None, "the session is deleted");
    assert_eq!(test.bounds("agents-history-problem"), None);
    assert!(worktree.exists(), "the worktree stays");
    assert_eq!(
        std::fs::read_to_string(&changed).expect("the change is still there"),
        "export const changed = true;\n"
    );
    assert!(worktree.join(".env").exists());
    assert!(
        local_branch_exists(&fixture.app, "agent"),
        "the branch stays"
    );
}

#[gpui::test]
async fn a_worktree_changed_before_deletion_is_kept_with_a_plain_reason(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;

    deleting_asks_in_history(&mut test, id).await;
    test.cx.simulate_prompt_answer("Delete");
    test.cx.run_until_parked();

    let (message, detail) = test.wait_for_prompt().await;
    assert_eq!(message, "This session is the only one in this worktree");
    assert!(detail.contains("branch stays"), "{detail}");

    let unfinished = worktree.join("unfinished.txt");
    std::fs::write(&unfinished, "not committed yet\n").expect("the file is written");
    test.cx.simulate_prompt_answer("Delete Worktree");
    test.cx.run_until_parked();

    let problem = test.wait_for_history_problem().await;
    assert!(
        problem.contains(worktree.to_str().expect("the path is unicode")),
        "{problem}"
    );
    let lowered = problem.to_lowercase();
    assert!(
        lowered.contains("uncommitted changes"),
        "the reason says the worktree has uncommitted changes: {problem}"
    );
    assert!(
        lowered.contains("kept") || lowered.contains("stays"),
        "the reason says the worktree stayed: {problem}"
    );
    assert!(
        !lowered.contains("--force"),
        "the reason does not tell the user to use git --force: {problem}"
    );
    assert!(
        !lowered.contains("fatal"),
        "the reason is not Git's own error: {problem}"
    );
    assert!(
        test.bounds("agents-history-problem").is_some(),
        "the reason is shown in the history"
    );
    assert_eq!(test.stored(id), None, "the session is deleted");
    assert!(worktree.exists(), "the worktree stays");
    assert_eq!(
        std::fs::read_to_string(&unfinished).expect("the file is still there"),
        "not committed yet\n"
    );
    assert!(
        local_branch_exists(&fixture.app, "agent"),
        "the branch stays"
    );
}

impl Fixture {
    /// Gives the repository a submodule `sub` that ignores `*.local`.
    fn add_submodule(&self) {
        let library = self.root.join("library");
        git(&self.root, &["init", "-b", "main", "library"]);
        std::fs::write(library.join(".gitignore"), "*.local\n").expect("the file is written");
        git(&library, &["add", "."]);
        git(&library, &["commit", "-m", "library"]);
        git(&self.root, &["clone", "--bare", "library", "library.git"]);
        git(
            &self.seed,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                text(&self.root.join("library.git")),
                "sub",
            ],
        );
        git(&self.seed, &["commit", "-m", "submodule"]);
        git(&self.seed, &["push", "origin", self.default_branch]);
        git(&self.app, &["pull", "origin", self.default_branch]);
    }
}

fn init_submodules(worktree: &Path) {
    git(
        worktree,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "update",
            "--init",
            "--recursive",
        ],
    );
}

fn worktree_with_submodule(fixture: &Fixture) -> PathBuf {
    fixture.add_submodule();
    let worktree = fixture.linked_worktree("agent");
    init_submodules(&worktree);
    worktree
}

async fn delete_worktree(worktree: &Path, cx: &mut TestAppContext) -> anyhow::Result<()> {
    cx.executor().allow_parking();
    let fs = fs::RealFs::new(None, cx.executor());
    let git_binary = which::which("git").expect("git is installed");
    worktree::remove_worktree(fs.as_ref(), worktree, Some(&git_binary)).await
}

async fn assert_worktree_stays(worktree: &Path, reason: &str, cx: &mut TestAppContext) {
    let error = delete_worktree(worktree, cx)
        .await
        .expect_err("the worktree holds work");
    assert!(format!("{error:#}").contains(reason), "{error:#}");
    assert!(worktree.join("README.md").exists() || worktree.join("packages").exists());
}

#[gpui::test]
async fn a_clean_worktree_with_a_submodule_is_deleted(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    fixture.add_submodule();
    let (mut test, id, worktree) = start_in_new_worktree(&fixture.app, "fix the build", cx).await;
    init_submodules(&worktree);

    test.confirm_delete_in_history(id).await;
    test.wait_for_prompt().await;
    test.cx.simulate_prompt_answer("Delete Worktree");
    test.cx.run_until_parked();

    test.wait_until("the worktree is deleted", |_| !worktree.exists())
        .await;
    assert!(local_branch_exists(&fixture.app, "agent"));
}

#[gpui::test]
async fn a_file_that_was_not_committed_in_a_submodule_keeps_the_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let unfinished = worktree.join("sub/unfinished.txt");
    std::fs::write(&unfinished, "mine").expect("the file is written");

    assert_worktree_stays(&worktree, "submodule sub", cx).await;
    assert!(unfinished.exists());
}

#[gpui::test]
async fn an_ignored_file_in_a_submodule_keeps_the_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let secrets = worktree.join("sub/secrets.local");
    std::fs::write(&secrets, "mine").expect("the file is written");

    assert_worktree_stays(&worktree, "submodule sub", cx).await;
    assert!(secrets.exists());
}

#[gpui::test]
async fn a_commit_that_no_remote_has_in_a_submodule_keeps_the_worktree(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let submodule = worktree.join("sub");
    let recorded = rev(&submodule, "HEAD");
    commit(&submodule, "unpushed");
    // Only the reflog keeps the commit now, and the superproject is clean.
    git(&submodule, &["checkout", &recorded]);

    assert_worktree_stays(&worktree, "no remote", cx).await;
}

#[gpui::test]
async fn a_deinitialized_submodule_with_unpushed_commits_keeps_the_worktree(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let worktree = worktree_with_submodule(&fixture);
    let submodule = worktree.join("sub");
    let recorded = rev(&submodule, "HEAD");
    git(&submodule, &["checkout", "-b", "topic"]);
    commit(&submodule, "unpushed");
    git(&submodule, &["checkout", &recorded]);
    git(&worktree, &["submodule", "deinit", "--force", "sub"]);

    assert_worktree_stays(&worktree, "no remote", cx).await;
}
