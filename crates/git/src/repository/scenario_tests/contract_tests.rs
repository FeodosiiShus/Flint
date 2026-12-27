use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    SwitchToLocalBranch,
    SwitchToRemoteBranch,
    SwitchInsideWorktree,
    SwitchIgnoringOtherWorktrees { force: bool },
    CheckOutDetached,
    ForceCheckout,
    CreateBranch,
    CreateBranchAndCheckOut { overwrite: bool },
    ResetAndCheckOutIgnoringOtherWorktrees { force: bool },
    MergeByFastForward,
    Merge,
    RebaseOnto,
    RebaseOtherBranch,
    CherryPick,
    Revert,
    ResetKeep,
    ResetHard,
    ResetToUpstream,
    Pull { rebase: bool },
    ApplyStash,
    PopStash { restore_index: bool },
}

impl Operation {
    fn starts_on(self) -> &'static str {
        match self {
            Self::MergeByFastForward | Self::ResetKeep => "behind",
            Self::SwitchToLocalBranch
            | Self::SwitchToRemoteBranch
            | Self::SwitchInsideWorktree
            | Self::SwitchIgnoringOtherWorktrees { .. }
            | Self::CheckOutDetached
            | Self::ForceCheckout
            | Self::CreateBranch
            | Self::CreateBranchAndCheckOut { .. }
            | Self::ResetAndCheckOutIgnoringOtherWorktrees { .. }
            | Self::Merge
            | Self::RebaseOnto
            | Self::RebaseOtherBranch
            | Self::CherryPick
            | Self::Revert
            | Self::ResetHard
            | Self::ResetToUpstream
            | Self::Pull { .. }
            | Self::ApplyStash
            | Self::PopStash { .. } => "main",
        }
    }

    async fn run(
        self,
        repository: &RealGitRepository,
        directory: &Path,
        cx: &TestAppContext,
    ) -> Result<()> {
        let env = environment();
        match self {
            Self::SwitchToLocalBranch => repository.change_branch("feature".into()).await,
            Self::SwitchToRemoteBranch => repository.change_branch("origin/shared".into()).await,
            Self::SwitchInsideWorktree => {
                repository
                    .checkout_branch_in_worktree("feature".into(), directory.to_path_buf(), false)
                    .await
            }
            Self::SwitchIgnoringOtherWorktrees { force } => {
                repository
                    .checkout_ignoring_other_worktrees("feature".into(), force)
                    .await
            }
            Self::CheckOutDetached => repository.checkout_detached("feature".into()).await,
            Self::ForceCheckout => repository.checkout_force("feature".into()).await,
            Self::CreateBranch => {
                repository
                    .create_branch("created".into(), Some("feature".into()))
                    .await
            }
            Self::CreateBranchAndCheckOut { overwrite } => {
                let name = if overwrite { "behind" } else { "created" };
                repository
                    .create_branch_at(name.into(), "feature".into(), true, overwrite)
                    .await
            }
            Self::ResetAndCheckOutIgnoringOtherWorktrees { force } => {
                repository
                    .reset_and_checkout_ignoring_other_worktrees(
                        "behind".into(),
                        "feature".into(),
                        force,
                    )
                    .await
            }
            Self::MergeByFastForward | Self::Merge => {
                match repository.merge("feature".into(), env).await? {
                    MergeOutcome::Merged { .. } | MergeOutcome::AlreadyUpToDate => Ok(()),
                    MergeOutcome::Conflicted { output } | MergeOutcome::Uncommitted { output } => {
                        Err(anyhow!(output))
                    }
                }
            }
            Self::RebaseOnto | Self::RebaseOtherBranch => {
                let action = RebaseAction::Start {
                    upstream: "feature".into(),
                    branch: (self == Self::RebaseOtherBranch).then(|| "side".into()),
                    fork_point: false,
                };
                match repository.rebase(action, env).await? {
                    RebaseOutcome::Completed { .. } => Ok(()),
                    RebaseOutcome::Conflicted { output } | RebaseOutcome::Stopped { output } => {
                        Err(anyhow!(output))
                    }
                    RebaseOutcome::Aborted => Err(anyhow!("aborted")),
                }
            }
            Self::CherryPick => {
                let commit = oid(&tip(directory, "feature"));
                match repository.cherry_pick(vec![commit], env).await? {
                    CherryPickOutcome::Completed { .. } => Ok(()),
                    CherryPickOutcome::Conflicted { output }
                    | CherryPickOutcome::Empty { output } => Err(anyhow!(output)),
                }
            }
            Self::Revert => {
                let commit = oid(&tip(directory, "untracked-settings"));
                match repository.revert_commits(vec![commit], env).await? {
                    RevertOutcome::Completed { .. } => Ok(()),
                    RevertOutcome::Conflicted { output } | RevertOutcome::Empty { output } => {
                        Err(anyhow!(output))
                    }
                }
            }
            Self::ResetKeep => {
                repository
                    .reset("feature".into(), ResetMode::Keep, env)
                    .await
            }
            Self::ResetHard => {
                repository
                    .reset("feature".into(), ResetMode::Hard, env)
                    .await
            }
            Self::ResetToUpstream => repository.reset_hard("feature".into(), env).await,
            Self::Pull { rebase } => {
                repository
                    .pull(
                        Some("feature".into()),
                        "origin".into(),
                        rebase,
                        askpass(cx),
                        env,
                        cx.to_async(),
                    )
                    .await?;
                Ok(())
            }
            Self::ApplyStash => repository.stash_apply(Some(0), env).await,
            Self::PopStash { restore_index } => {
                repository.stash_pop(Some(0), restore_index, env).await
            }
        }
    }

    fn git_arguments(self) -> &'static [&'static str] {
        match self {
            Self::SwitchToLocalBranch
            | Self::SwitchInsideWorktree
            | Self::SwitchIgnoringOtherWorktrees { force: false } => &["checkout", "feature"],
            Self::SwitchIgnoringOtherWorktrees { force: true } | Self::ForceCheckout => {
                &["checkout", "--force", "feature"]
            }
            Self::SwitchToRemoteBranch => &["checkout", "shared"],
            Self::CheckOutDetached => &["checkout", "--detach", "feature"],
            Self::CreateBranch | Self::CreateBranchAndCheckOut { overwrite: false } => {
                &["checkout", "-b", "created", "feature"]
            }
            Self::CreateBranchAndCheckOut { overwrite: true }
            | Self::ResetAndCheckOutIgnoringOtherWorktrees { force: false } => {
                &["checkout", "-B", "behind", "feature"]
            }
            Self::ResetAndCheckOutIgnoringOtherWorktrees { force: true } => {
                &["checkout", "--force", "-B", "behind", "feature"]
            }
            Self::MergeByFastForward | Self::Merge => &["merge", "--no-edit", "feature"],
            Self::RebaseOnto => &["rebase", "feature"],
            Self::RebaseOtherBranch => &["rebase", "feature", "side"],
            Self::CherryPick => &["cherry-pick", "feature"],
            Self::Revert => &["revert", "--no-edit", "untracked-settings"],
            Self::ResetKeep => &["reset", "--keep", "feature"],
            Self::ResetHard | Self::ResetToUpstream => &["reset", "--hard", "feature"],
            Self::Pull { rebase: false } => &["pull", "--no-rebase", "origin", "feature"],
            Self::Pull { rebase: true } => &["pull", "--rebase", "origin", "feature"],
            Self::ApplyStash => &["stash", "apply"],
            Self::PopStash {
                restore_index: false,
            } => &["stash", "pop"],
            Self::PopStash {
                restore_index: true,
            } => &["stash", "pop", "--index"],
        }
    }
}

const SETTINGS: &str = "local.env";

fn prepare(sandbox: &Sandbox, name: &str, operation: Operation) -> PathBuf {
    let path = sandbox.path(name);
    init_repository(&path);
    commit_file(&path, SETTINGS, "tracked once\n", "add settings");
    git(&path, &["rm", "--quiet", SETTINGS]);
    git(&path, &["commit", "-m", "remove settings"]);
    git(&path, &["tag", "untracked-settings"]);
    commit_file(&path, "other.txt", "other\n", "other");
    git(&path, &["branch", "behind"]);
    git(&path, &["checkout", "-b", "feature"]);
    commit_file(&path, SETTINGS, "template\n", "template");
    git(
        &path,
        &["update-ref", "refs/remotes/origin/feature", "HEAD"],
    );
    git(&path, &["update-ref", "refs/remotes/origin/shared", "HEAD"]);
    git(&path, &["remote", "add", "origin", "."]);
    git(&path, &["checkout", "-b", "side", "main"]);
    commit_file(&path, "side.txt", "side\n", "side");
    git(&path, &["checkout", "main"]);
    commit_file(&path, "main.txt", "main\n", "main");
    write(&path, SETTINGS, "stashed\n");
    write(&path, "file.txt", "stashed\n");
    git(&path, &["add", "."]);
    git(&path, &["stash", "push"]);
    git(&path, &["checkout", operation.starts_on()]);
    path
}

fn ignore_settings(directory: &Path) {
    write(directory, ".git/info/exclude", SETTINGS);
}

fn working_tree(directory: &Path) -> Vec<(String, String)> {
    let mut files = git(
        directory,
        &["ls-files", "-z", "--cached", "--others", "--deduplicate"],
    )
    .split_terminator('\0')
    .map(|file| {
        let contents =
            fs::read_to_string(directory.join(file)).unwrap_or_else(|_| "missing".to_string());
        (file.to_string(), contents)
    })
    .collect::<Vec<_>>();
    files.sort();
    files
}

fn state(directory: &Path) -> String {
    let queries: [&[&str]; 5] = [
        &["rev-parse", "--symbolic-full-name", "HEAD"],
        &[
            "for-each-ref",
            "--format=%(refname) %(objectname) %(upstream)",
        ],
        &["rev-parse", "HEAD"],
        &["ls-files", "--stage"],
        &["status", "--porcelain", "--untracked-files=all"],
    ];
    let mut state = queries
        .iter()
        .map(|query| format!("{query:?}\n{}\n", git(directory, query)))
        .collect::<String>();
    state.push_str(&git(directory, &["stash", "list", "--format=%H %s"]));
    for (file, contents) in working_tree(directory) {
        state.push_str(&format!("\n{file}: {contents:?}"));
    }
    for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"] {
        state.push_str(&format!(
            "\n{marker}: {}",
            directory.join(".git").join(marker).exists()
        ));
    }
    state.push_str(&format!(
        "\nrebase: {}",
        directory.join(".git/rebase-merge").exists()
    ));
    state
}

async fn assert_refuses_to_overwrite_local_file(
    operation: Operation,
    is_ignored: bool,
    cx: &TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let directory = prepare(&sandbox, "repository", operation);
    let repository = open(&directory, cx);
    if is_ignored {
        ignore_settings(&directory);
    }
    write(&directory, SETTINGS, "personal\n");
    let before = state(&directory);

    let error = operation
        .run(&repository, &directory, cx)
        .await
        .expect_err("the operation reported success over a file git has no copy of");

    assert_eq!(read(&directory, SETTINGS), "personal\n");
    assert!(format!("{error:#}").contains(SETTINGS), "{error:#}");
    let after = state(&directory);
    let after = if operation == Operation::SwitchToRemoteBranch {
        git(&directory, &["branch", "-D", "shared"]);
        state(&directory)
    } else {
        after
    };
    pretty_assertions::assert_eq!(after, before);
}

async fn assert_ends_where_git_ends(
    operation: Operation,
    make_local_changes: impl Fn(&Path),
    cx: &TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let expected = prepare(&sandbox, "expected", operation);
    let actual = prepare(&sandbox, "actual", operation);
    make_local_changes(&expected);
    make_local_changes(&actual);
    let repository = open(&actual, cx);
    open(&expected, cx);

    let git_succeeds = run_git(&expected, operation.git_arguments())
        .status
        .success();
    let result = operation.run(&repository, &actual, cx).await;

    assert_eq!(result.is_ok(), git_succeeds, "{result:?}");
    let actual_state = state(&actual);
    if operation == Operation::SwitchToRemoteBranch && !git_succeeds {
        return;
    }
    pretty_assertions::assert_eq!(actual_state, state(&expected));
}

fn change_unrelated_files(directory: &Path) {
    write(directory, "other.txt", "staged\n");
    git(directory, &["add", "other.txt"]);
    write(directory, "other.txt", "unstaged\n");
    write(directory, "draft.txt", "staged draft\n");
    git(directory, &["add", "draft.txt"]);
    write(directory, "notes.txt", "untracked\n");
}

macro_rules! operation_contracts {
    ($($name:ident: $operation:expr;)*) => {
        $(
            mod $name {
                use super::*;

                #[gpui::test]
                async fn never_overwrites_an_ignored_file(cx: &mut TestAppContext) {
                    assert_refuses_to_overwrite_local_file($operation, true, cx).await;
                }

                #[gpui::test]
                async fn never_overwrites_an_untracked_file(cx: &mut TestAppContext) {
                    assert_refuses_to_overwrite_local_file($operation, false, cx).await;
                }

                #[gpui::test]
                async fn ends_where_git_ends(cx: &mut TestAppContext) {
                    assert_ends_where_git_ends($operation, |_| {}, cx).await;
                }

                #[gpui::test]
                async fn ends_where_git_ends_with_local_changes(cx: &mut TestAppContext) {
                    assert_ends_where_git_ends($operation, change_unrelated_files, cx).await;
                }
            }
        )*
    };
}

operation_contracts! {
    switch_to_local_branch: Operation::SwitchToLocalBranch;
    switch_to_remote_branch: Operation::SwitchToRemoteBranch;
    switch_inside_worktree: Operation::SwitchInsideWorktree;
    switch_ignoring_other_worktrees: Operation::SwitchIgnoringOtherWorktrees { force: false };
    force_switch_ignoring_other_worktrees: Operation::SwitchIgnoringOtherWorktrees { force: true };
    check_out_detached: Operation::CheckOutDetached;
    force_checkout: Operation::ForceCheckout;
    create_branch: Operation::CreateBranch;
    create_and_check_out: Operation::CreateBranchAndCheckOut { overwrite: false };
    overwrite_and_check_out: Operation::CreateBranchAndCheckOut { overwrite: true };
    reset_and_check_out: Operation::ResetAndCheckOutIgnoringOtherWorktrees { force: false };
    force_reset_and_check_out: Operation::ResetAndCheckOutIgnoringOtherWorktrees { force: true };
    merge_by_fast_forward: Operation::MergeByFastForward;
    merge: Operation::Merge;
    rebase_onto: Operation::RebaseOnto;
    rebase_other_branch: Operation::RebaseOtherBranch;
    cherry_pick: Operation::CherryPick;
    revert: Operation::Revert;
    reset_keep: Operation::ResetKeep;
    reset_hard: Operation::ResetHard;
    reset_to_upstream: Operation::ResetToUpstream;
    pull_with_merge: Operation::Pull { rebase: false };
    pull_with_rebase: Operation::Pull { rebase: true };
    apply_stash: Operation::ApplyStash;
    pop_stash: Operation::PopStash { restore_index: false };
    pop_stash_with_index: Operation::PopStash { restore_index: true };
}

#[gpui::test]
async fn a_merge_conflict_never_replaces_an_ignored_file(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, SETTINGS, "tracked once\n", "add settings");
    git(&main, &["checkout", "-b", "feature"]);
    commit_file(&main, SETTINGS, "changed\n", "change settings");
    git(&main, &["checkout", "main"]);
    git(&main, &["rm", "--quiet", SETTINGS]);
    git(&main, &["commit", "-m", "remove settings"]);
    ignore_settings(&main);
    write(&main, SETTINGS, "personal\n");

    open(&main, cx)
        .merge("feature".into(), environment())
        .await
        .unwrap_err();

    assert_eq!(read(&main, SETTINGS), "personal\n");
    assert!(!main.join(".git/MERGE_HEAD").exists());
}

#[gpui::test]
async fn an_ignored_file_that_a_merge_does_not_touch_does_not_block_it(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, SETTINGS, "tracked once\n", "add settings");
    git(&main, &["checkout", "-b", "feature"]);
    commit_file(&main, "feature.txt", "feature\n", "feature");
    git(&main, &["checkout", "main"]);
    git(&main, &["rm", "--quiet", SETTINGS]);
    git(&main, &["commit", "-m", "remove settings"]);
    ignore_settings(&main);
    write(&main, SETTINGS, "personal\n");

    let outcome = open(&main, cx)
        .merge("feature".into(), environment())
        .await
        .unwrap();

    assert!(matches!(outcome, MergeOutcome::Merged { .. }));
    assert_eq!(read(&main, SETTINGS), "personal\n");
    assert_eq!(read(&main, "feature.txt"), "feature\n");
}

#[gpui::test]
async fn a_rebase_with_nothing_to_do_ignores_local_files(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, SETTINGS, "tracked once\n", "add settings");
    git(&main, &["branch", "base"]);
    git(&main, &["rm", "--quiet", SETTINGS]);
    git(&main, &["commit", "-m", "remove settings"]);
    ignore_settings(&main);
    write(&main, SETTINGS, "personal\n");
    let before = head(&main);

    let action = RebaseAction::Start {
        upstream: "base".into(),
        branch: None,
        fork_point: false,
    };
    open(&main, cx).rebase(action, environment()).await.unwrap();

    assert_eq!(head(&main), before);
    assert_eq!(read(&main, SETTINGS), "personal\n");
}

#[gpui::test]
async fn ignored_files_survive_a_file_and_folder_swap(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "file-instead-of-folder"]);
    commit_file(&main, "build", "file\n", "build is a file");
    git(&main, &["checkout", "-b", "folder-instead-of-file", "main"]);
    commit_file(
        &main,
        "output/result.txt",
        "tracked\n",
        "output is a folder",
    );
    git(&main, &["checkout", "main"]);
    write(&main, ".git/info/exclude", "*.log\noutput\n");
    write(&main, "build/local.log", "personal\n");
    write(&main, "output", "personal\n");
    let repository = open(&main, cx);

    for (branch, file) in [
        ("file-instead-of-folder", "build/local.log"),
        ("folder-instead-of-file", "output"),
    ] {
        repository.change_branch(branch.into()).await.unwrap_err();
        repository.checkout_force(branch.into()).await.unwrap_err();
        repository
            .merge(branch.into(), environment())
            .await
            .unwrap_err();
        assert_eq!(read(&main, file), "personal\n");
        assert_eq!(current_ref(&main), "refs/heads/main");
    }
}

#[gpui::test]
async fn stashing_selected_paths_leaves_other_staged_work_out_of_the_stash(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "other.txt", "other\n", "other");
    commit_file(&main, "deleted.txt", "deleted\n", "deleted");
    write(&main, "file.txt", "selected and staged\n");
    git(&main, &["add", "file.txt"]);
    write(&main, "file.txt", "selected\n");
    write(&main, "new.txt", "private\n");
    git(&main, &["add", "new.txt"]);
    write(&main, "new.txt", "later\n");
    write(&main, "other.txt", "staged\n");
    git(&main, &["add", "other.txt"]);
    write(&main, "other.txt", "unstaged\n");
    git(&main, &["rm", "--quiet", "deleted.txt"]);
    let repository = open(&main, cx);

    repository
        .stash_paths(vec![repo_path("file.txt")], None, environment())
        .await
        .unwrap();

    assert_eq!(
        git(
            &main,
            &["stash", "show", "--name-status", "--include-untracked"]
        ),
        "M\tfile.txt"
    );
    assert_eq!(porcelain(&main), "D  deleted.txt\nAM new.txt\nMM other.txt");
    assert_eq!(git(&main, &["show", ":new.txt"]), "private");
    assert_eq!(git(&main, &["show", ":other.txt"]), "staged");
    assert_eq!(read(&main, "file.txt"), "base\n");
    assert_eq!(read(&main, "new.txt"), "later\n");
    assert_eq!(read(&main, "other.txt"), "unstaged\n");

    git(&main, &["add", "--all"]);
    git(&main, &["commit", "-m", "the work that was not stashed"]);
    repository
        .stash_pop(None, true, environment())
        .await
        .unwrap();
    assert_eq!(porcelain(&main), "MM file.txt");
    assert_eq!(git(&main, &["show", ":file.txt"]), "selected and staged");
    assert_eq!(read(&main, "file.txt"), "selected\n");
}

#[gpui::test]
async fn stashing_a_staged_deletion_and_a_staged_new_file_brings_both_back(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "deleted.txt", "deleted\n", "deleted");
    git(&main, &["rm", "--quiet", "deleted.txt"]);
    write(&main, "new.txt", "new\n");
    git(&main, &["add", "new.txt"]);
    write(&main, "untouched.txt", "untracked\n");
    let repository = open(&main, cx);

    repository
        .stash_paths(
            vec![repo_path("deleted.txt"), repo_path("new.txt")],
            None,
            environment(),
        )
        .await
        .unwrap();
    assert_eq!(porcelain(&main), "?? untouched.txt");
    assert_eq!(read(&main, "deleted.txt"), "deleted\n");

    repository
        .stash_pop(None, false, environment())
        .await
        .unwrap();
    assert!(!main.join("deleted.txt").exists());
    assert_eq!(read(&main, "new.txt"), "new\n");
}

#[gpui::test]
async fn a_failed_path_stash_leaves_index_and_files_alone(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "deleted.txt", "deleted\n", "deleted");
    git(&main, &["rm", "--quiet", "deleted.txt"]);
    write(&main, "file.txt", "staged\n");
    git(&main, &["add", "file.txt"]);
    write(&main, "file.txt", "unstaged\n");
    write(&main, ".git/refs/stash.lock", "");
    let before = state(&main);

    open(&main, cx)
        .stash_paths(
            vec![repo_path("deleted.txt"), repo_path("file.txt")],
            None,
            environment(),
        )
        .await
        .unwrap_err();

    pretty_assertions::assert_eq!(state(&main), before);
}

#[gpui::test]
async fn git_output_is_english_whatever_the_language_of_the_user(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let repository = open(&main, cx);
    repository.set_trusted(true);
    let hooks = sandbox.path("hooks");
    write(
        &hooks,
        "pre-commit",
        "#!/bin/sh\nprintf '%s|%s' \"$LC_ALL\" \"$LANGUAGE\" > locale.txt\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(hooks.join("pre-commit"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(&main, &["config", "core.hooksPath", text(&hooks)]);
    write(&main, "file.txt", "changed\n");
    git(&main, &["add", "file.txt"]);
    let mut env = environment().as_ref().clone();
    env.insert("LC_ALL".into(), "uk_UA.UTF-8".into());
    env.insert("LANGUAGE".into(), "uk".into());

    repository
        .commit(
            "changed".into(),
            None,
            CommitOptions::default(),
            askpass(cx),
            Arc::new(env),
        )
        .await
        .unwrap();

    assert_eq!(read(&main, "locale.txt"), format!("{ENGLISH_UTF8_LOCALE}|"));
}

#[gpui::test]
async fn staging_and_unstaging_accept_more_paths_than_one_command_line_holds(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "file.txt", "changed\n");
    let repository = open(&main, cx);
    let mut paths = (0..11_500)
        .map(|index| repo_path(&format!("{}/{index}", "long-folder-name".repeat(12))))
        .collect::<Vec<_>>();
    paths.push(repo_path("file.txt"));

    repository
        .stage_paths(paths.clone(), environment())
        .await
        .unwrap();
    assert_eq!(porcelain(&main), "M  file.txt");

    repository
        .unstage_paths(paths, environment())
        .await
        .unwrap();
    assert_eq!(porcelain(&main), " M file.txt");
}

#[gpui::test]
async fn worktrees_with_unusual_names_are_listed_by_their_exact_path(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let repository = open(&main, cx);
    for (branch, folder) in [("space", "trailing space "), ("line", "line\nbreak")] {
        let path = sandbox.path(folder);
        add_worktree(&main, &path, branch);
        let worktree = listed_worktree(&repository, &path).await.unwrap();
        assert_eq!(worktree.branch_name(), Some(branch));
    }
}

fn failure_kind(error: &anyhow::Error) -> Option<&GitFailureKind> {
    error
        .downcast_ref::<GitFailure>()
        .map(|failure| &failure.kind)
}

fn install_hook(sandbox: &Sandbox, repository: &Path, name: &str, script: &str) {
    let hooks = sandbox.path("hooks");
    write(&hooks, name, script);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(hooks.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(repository, &["config", "core.hooksPath", text(&hooks)]);
}

fn diverge(main: &Path, file: &str) {
    git(main, &["checkout", "-b", "topic"]);
    commit_file(main, file, "topic\n", "topic");
    git(main, &["checkout", "main"]);
    commit_file(main, "main.txt", "main\n", "main");
}

#[gpui::test]
async fn stashing_refuses_to_erase_an_unfinished_merge(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    diverge(&main, "topic.txt");
    git(&main, &["merge", "--no-commit", "topic"]);
    write(&main, "file.txt", "local\n");
    let repository = open(&main, cx);
    let before = state(&main);

    let attempts = [
        repository
            .stash_paths(Vec::new(), None, environment())
            .await,
        repository
            .stash_paths(vec![repo_path("file.txt")], None, environment())
            .await,
        repository
            .stash_all_except_untracked(None, environment())
            .await,
        repository.stash_staged(None, environment()).await,
    ];

    for attempt in attempts {
        assert_eq!(
            failure_kind(&attempt.unwrap_err()),
            Some(&GitFailureKind::OperationInProgress {
                operation: RepositoryOperation::Merge
            })
        );
    }
    pretty_assertions::assert_eq!(state(&main), before);
}

#[gpui::test]
async fn deleting_a_remote_branch_never_touches_a_tag_of_the_same_name(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    git(&remotes.local, &["branch", "v1.0"]);
    git(&remotes.local, &["push", "origin", "refs/heads/v1.0"]);
    git(&remotes.local, &["tag", "v1.0"]);
    git(&remotes.local, &["push", "origin", "refs/tags/v1.0"]);
    let repository = open(&remotes.local, cx);
    let delete = || {
        repository.delete_remote_branch(
            "origin".into(),
            "v1.0".into(),
            askpass(cx),
            environment(),
            cx.to_async(),
        )
    };

    delete().await.unwrap();
    git_refuses(
        &remotes.remote,
        &["rev-parse", "--verify", "refs/heads/v1.0"],
    );

    git(
        &remotes.local,
        &["update-ref", "refs/remotes/origin/v1.0", "HEAD"],
    );
    delete().await.unwrap();
    git(
        &remotes.remote,
        &["rev-parse", "--verify", "refs/tags/v1.0"],
    );
    git_refuses(
        &remotes.local,
        &["rev-parse", "--verify", "refs/remotes/origin/v1.0"],
    );
}

#[gpui::test]
async fn a_merge_that_a_hook_refuses_is_reported_as_uncommitted(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    diverge(&main, "topic.txt");
    let repository = open(&main, cx);
    repository.set_trusted(true);
    install_hook(
        &sandbox,
        &main,
        "commit-msg",
        "#!/bin/sh\necho 'tests failed' >&2\nexit 1\n",
    );
    let before = head(&main);

    let outcome = repository
        .merge("topic".into(), environment())
        .await
        .unwrap();

    let MergeOutcome::Uncommitted { output } = outcome else {
        panic!("unexpected outcome: {outcome:?}");
    };
    assert!(output.contains("tests failed"), "{output}");
    assert_eq!(head(&main), before);
    assert!(main.join(".git/MERGE_HEAD").exists());
}

#[gpui::test]
async fn a_rebase_that_is_still_running_is_never_reported_as_completed(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["branch", "base"]);
    commit_file(&main, "one.txt", "one\n", "one");
    commit_file(&main, "two.txt", "two\n", "two");
    #[allow(clippy::disallowed_methods)]
    let started = std::process::Command::new("git")
        .args(["rebase", "--interactive", "base"])
        .current_dir(&main)
        .envs(scenario_git_envs())
        .env("GIT_SEQUENCE_EDITOR", "perl -pi -e s/^pick/edit/")
        .output()
        .unwrap();
    assert!(started.status.success(), "{started:?}");
    let repository = open(&main, cx);

    let outcome = repository
        .rebase(RebaseAction::Continue, environment())
        .await
        .unwrap();
    assert!(
        matches!(outcome, RebaseOutcome::Stopped { .. }),
        "{outcome:?}"
    );

    let outcome = repository
        .rebase(RebaseAction::Continue, environment())
        .await
        .unwrap();
    assert!(
        matches!(outcome, RebaseOutcome::Completed { .. }),
        "{outcome:?}"
    );
}

#[gpui::test]
async fn a_rebase_with_fork_point_does_not_bring_back_commits_dropped_upstream(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let remotes = sandbox.remotes();
    commit_file(&remotes.teammate, "secret.txt", "secret\n", "add secret");
    git(&remotes.teammate, &["push", "origin", "main"]);
    git(&remotes.local, &["pull", "--no-rebase", "origin", "main"]);
    git(&remotes.local, &["fetch", "origin"]);
    commit_file(&remotes.local, "work.txt", "work\n", "my work");
    git(&remotes.teammate, &["reset", "--hard", "HEAD^"]);
    commit_file(&remotes.teammate, "clean.txt", "clean\n", "clean");
    git(&remotes.teammate, &["push", "--force", "origin", "main"]);
    git(&remotes.local, &["fetch", "origin"]);

    let action = RebaseAction::Start {
        upstream: "refs/remotes/origin/main".into(),
        branch: None,
        fork_point: true,
    };
    open(&remotes.local, cx)
        .rebase(action, environment())
        .await
        .unwrap();

    assert_eq!(
        git(&remotes.local, &["log", "--format=%s"]),
        "my work\nclean\nbase"
    );
}

#[gpui::test]
async fn continuing_a_cherry_pick_skips_an_empty_commit_and_applies_the_rest(
    cx: &mut TestAppContext,
) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "topic"]);
    commit_file(&main, "file.txt", "topic\n", "conflicting");
    commit_file(&main, "second.txt", "second\n", "second");
    git(&main, &["checkout", "main"]);
    commit_file(&main, "file.txt", "main\n", "main");
    git_refuses(&main, &["cherry-pick", "topic~1", "topic"]);
    git(&main, &["checkout", "--ours", "file.txt"]);
    git(&main, &["add", "file.txt"]);

    let outcome = open(&main, cx)
        .continue_cherry_pick(environment())
        .await
        .unwrap();

    assert!(
        matches!(outcome, CherryPickOutcome::Completed { .. }),
        "{outcome:?}"
    );
    assert_eq!(read(&main, "second.txt"), "second\n");
    assert_eq!(read(&main, "file.txt"), "main\n");
    assert!(!main.join(".git/CHERRY_PICK_HEAD").exists());
    assert!(!main.join(".git/sequencer").exists());
}

#[gpui::test]
async fn undoing_a_commit_refuses_when_another_commit_is_on_top(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let parent = head(&main);
    let undone = commit_file(&main, "undone.txt", "undone\n", "undone");
    let newer = commit_file(&main, "newer.txt", "newer\n", "newer");
    let repository = open(&main, cx);

    repository
        .undo_commit(undone.clone(), parent.clone(), environment())
        .await
        .unwrap_err();
    assert_eq!(head(&main), newer);

    repository
        .undo_commit(newer, undone.clone(), environment())
        .await
        .unwrap();
    assert_eq!(head(&main), undone);
    assert_eq!(porcelain(&main), "A  newer.txt");
    git(&main, &["tag", "main"]);
    assert_eq!(
        repository.current_branch().await.unwrap().as_deref(),
        Some("main")
    );
}

#[gpui::test]
async fn a_failed_stash_pop_tells_conflicts_from_other_failures(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    let repository = open(&main, cx);
    write(&main, "file.txt", "stashed\n");
    write(&main, "new.txt", "stashed\n");
    git(&main, &["stash", "push", "--include-untracked"]);

    write(&main, "new.txt", "local\n");
    let error = repository
        .stash_pop(None, false, environment())
        .await
        .unwrap_err();
    assert_ne!(failure_kind(&error), Some(&GitFailureKind::StashConflicts));
    assert!(error.to_string().contains("new.txt"), "{error}");
    assert_eq!(read(&main, "new.txt"), "local\n");
    assert_eq!(stash_messages(&repository).await.len(), 1);

    git(&main, &["checkout", "--", "file.txt"]);
    fs::remove_file(main.join("new.txt")).unwrap();
    commit_file(&main, "file.txt", "committed\n", "committed");
    let error = repository
        .stash_pop(None, false, environment())
        .await
        .unwrap_err();
    assert_eq!(failure_kind(&error), Some(&GitFailureKind::StashConflicts));
    assert_eq!(stash_messages(&repository).await.len(), 1);
}

async fn stage_text(repository: &RealGitRepository, file: &str, contents: &str) -> Result<()> {
    repository
        .set_index_text(
            repo_path(file),
            Some(contents.as_bytes().to_vec()),
            environment(),
            false,
        )
        .await
}

#[cfg(unix)]
#[gpui::test]
async fn staging_a_part_of_a_file_keeps_its_mode_and_refuses_links(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    write(&main, "run.sh", "one\n");
    fs::set_permissions(main.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("file.txt", main.join("link")).unwrap();
    git(&main, &["add", "run.sh", "link"]);
    git(&main, &["commit", "-m", "script and link"]);
    let repository = open(&main, cx);

    stage_text(&repository, "run.sh", "two\n").await.unwrap();
    assert!(git(&main, &["ls-files", "--stage", "run.sh"]).starts_with("100755 "));

    git(&main, &["rm", "--cached", "--force", "--quiet", "run.sh"]);
    stage_text(&repository, "run.sh", "one\n").await.unwrap();
    assert!(git(&main, &["ls-files", "--stage", "run.sh"]).starts_with("100755 "));

    stage_text(&repository, "link", "other").await.unwrap_err();
    assert_eq!(git(&main, &["show", ":link"]), "file.txt");
}

#[gpui::test]
async fn staging_a_part_of_a_conflicted_file_is_refused(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["checkout", "-b", "topic"]);
    commit_file(&main, "file.txt", "topic\n", "topic");
    git(&main, &["checkout", "main"]);
    commit_file(&main, "file.txt", "main\n", "main");
    git_refuses(&main, &["merge", "topic"]);
    let before = state(&main);

    let error = stage_text(&open(&main, cx), "file.txt", "main\n")
        .await
        .unwrap_err();

    assert_eq!(failure_kind(&error), Some(&GitFailureKind::UnmergedFiles));
    pretty_assertions::assert_eq!(state(&main), before);
}

#[gpui::test]
async fn staging_a_part_of_a_crlf_file_changes_only_that_part(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "windows.txt", "one\r\ntwo\r\nthree\r\n", "windows");
    git(&main, &["config", "core.autocrlf", "input"]);

    stage_text(&open(&main, cx), "windows.txt", "one\r\nTWO\r\nthree\r\n")
        .await
        .unwrap();

    assert_eq!(
        git(&main, &["diff", "--cached", "--numstat"]),
        "1\t1\twindows.txt"
    );
}

#[cfg(unix)]
#[gpui::test]
async fn staging_everything_handles_a_folder_replaced_by_a_link_or_a_file(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "linked/a.txt", "a\n", "linked");
    commit_file(&main, "flat/b.txt", "b\n", "flat");
    fs::remove_dir_all(main.join("linked")).unwrap();
    fs::remove_dir_all(main.join("flat")).unwrap();
    std::os::unix::fs::symlink("file.txt", main.join("linked")).unwrap();
    write(&main, "flat", "flat\n");

    open(&main, cx)
        .stage_paths(
            ["flat", "flat/b.txt", "linked", "linked/a.txt"]
                .map(repo_path)
                .to_vec(),
            environment(),
        )
        .await
        .unwrap();

    assert_eq!(git(&main, &["diff", "--name-only"]), "");
    assert_eq!(git(&main, &["ls-files"]), "file.txt\nflat\nlinked");
}

#[gpui::test]
async fn committing_tracked_changes_keeps_the_index_when_a_hook_fails(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "deleted.txt", "deleted\n", "deleted");
    let repository = open(&main, cx);
    repository.set_trusted(true);
    install_hook(
        &sandbox,
        &main,
        "pre-commit",
        "#!/bin/sh\n! grep -q bad file.txt\n",
    );
    fs::remove_file(main.join("deleted.txt")).unwrap();
    write(&main, "untracked.txt", "untracked\n");
    write(&main, "file.txt", "bad\n");
    let before = state(&main);
    let options = CommitOptions {
        include_tracked_changes: true,
        ..CommitOptions::default()
    };

    commit(&repository, "#42 tracked", None, options, cx)
        .await
        .unwrap_err();
    pretty_assertions::assert_eq!(state(&main), before);

    write(&main, "file.txt", "good\n");
    commit(&repository, "#42 tracked\n\n# kept", None, options, cx)
        .await
        .unwrap();
    assert_eq!(git(&main, &["show", "HEAD:file.txt"]), "good");
    assert_eq!(
        git(&main, &["log", "-1", "--format=%B"]),
        "#42 tracked\n\n# kept"
    );
    assert_eq!(porcelain(&main), "?? untracked.txt");
}

#[gpui::test]
async fn filtered_revisions_are_what_git_checks_out(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["config", "filter.shout.clean", "tr A-Z a-z"]);
    git(&main, &["config", "filter.shout.smudge", "tr a-z A-Z"]);
    write(&main, ".gitattributes", "*.loud filter=shout\n");
    commit_file(&main, "voice.loud", "HELLO\n", "voice");
    let repository = open(&main, cx);
    commit_file(&main, "folder/nested.txt", "nested\n", "folder");
    write(&main, "untracked.txt", "untracked\n");
    let revisions = || {
        [
            "HEAD:voice.loud",
            ":voice.loud",
            "HEAD:missing.loud",
            ":missing.loud",
            "HEAD:untracked.txt",
            ":untracked.txt",
            "HEAD:folder",
        ]
        .map(str::to_string)
        .to_vec()
    };

    repository.set_trusted(true);
    let smudged = Some(b"HELLO\n".to_vec());
    assert_eq!(
        repository
            .load_revisions_filtered(revisions())
            .await
            .unwrap(),
        [smudged.clone(), smudged, None, None, None, None, None]
    );

    repository.set_trusted(false);
    let raw = Some(b"hello\n".to_vec());
    assert_eq!(
        repository
            .load_revisions_filtered(revisions())
            .await
            .unwrap(),
        [raw.clone(), raw, None, None, None, None, None]
    );
}

#[gpui::test]
async fn filtered_revisions_are_absent_before_the_first_commit(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let path = sandbox.path("empty");
    fs::create_dir_all(&path).unwrap();
    git(&path, &["init", "-b", "main"]);
    write(&path, "new.txt", "new\n");
    git(&path, &["add", "new.txt"]);

    let loaded = open(&path, cx)
        .load_revisions_filtered(vec!["HEAD:new.txt".into(), ":new.txt".into()])
        .await
        .unwrap();

    assert_eq!(loaded, [None, Some(b"new\n".to_vec())]);
}

#[cfg(target_os = "macos")]
#[gpui::test]
async fn a_file_name_in_decomposed_unicode_is_staged_like_any_other(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    const DECOMPOSED: &str = "\u{438}\u{306}.sh";

    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    git(&main, &["config", "core.precomposeUnicode", "true"]);
    write(&main, DECOMPOSED, "one\n");
    fs::set_permissions(main.join(DECOMPOSED), fs::Permissions::from_mode(0o755)).unwrap();
    git(&main, &["add", "--all"]);
    git(&main, &["commit", "-m", "decomposed"]);
    let repository = open(&main, cx);

    assert_eq!(
        repository
            .load_revisions_filtered(vec![format!("HEAD:{DECOMPOSED}"), format!(":{DECOMPOSED}")])
            .await
            .unwrap(),
        [Some(b"one\n".to_vec()), Some(b"one\n".to_vec())]
    );
    stage_text(&repository, DECOMPOSED, "two\n").await.unwrap();

    let entries = git(&main, &["ls-files", "--stage", "-z", "--", DECOMPOSED]);
    assert_eq!(entries.matches('\0').count(), 1, "{entries:?}");
    assert!(entries.starts_with("100755 "), "{entries:?}");
}

#[gpui::test]
async fn counting_changed_lines_never_locks_the_index(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let main = sandbox.repository();
    commit_file(&main, "changed.txt", "one\n", "second file");
    write(&main, "changed.txt", "one\ntwo\n");
    fs::File::options()
        .write(true)
        .open(main.join("file.txt"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
        .unwrap();
    let index = main.join(".git/index");
    let before = fs::read(&index).unwrap();
    let repository = open(&main, cx);

    for kind in [DiffStatType::HeadToWorktree, DiffStatType::IndexToWorktree] {
        let stat = repository.diff_stat(kind, &[]).await.unwrap();
        let paths: Vec<_> = stat.entries.iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(paths, [repo_path("changed.txt")]);
        assert!(
            fs::read(&index).unwrap() == before,
            "the index is rewritten"
        );
    }
}

#[gpui::test]
async fn every_way_to_stash_ends_where_git_ends(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new(cx);
    let prepare_changes = |name: &str| {
        let path = prepare(&sandbox, name, Operation::ApplyStash);
        change_unrelated_files(&path);
        write(&path, "folder/nested.txt", "untracked\n");
        path
    };

    let expected = prepare_changes("expected-all");
    let actual = prepare_changes("actual-all");
    let message = ["-m", "saved"];
    git(
        &expected,
        &[&["stash", "push", "--include-untracked"], &message[..]].concat(),
    );
    open(&actual, cx)
        .stash_paths(Vec::new(), Some("saved".into()), environment())
        .await
        .unwrap();
    pretty_assertions::assert_eq!(state(&actual), state(&expected));
    assert_eq!(porcelain(&actual), "");

    let expected = prepare_changes("expected-tracked");
    let actual = prepare_changes("actual-tracked");
    git(&expected, &[&["stash", "push"], &message[..]].concat());
    open(&actual, cx)
        .stash_all_except_untracked(Some("saved".into()), environment())
        .await
        .unwrap();
    pretty_assertions::assert_eq!(state(&actual), state(&expected));

    let expected = prepare_changes("expected-staged");
    let actual = prepare_changes("actual-staged");
    for path in [&expected, &actual] {
        write(path, "other.txt", "staged\n");
    }
    git(
        &expected,
        &[&["stash", "push", "--staged"], &message[..]].concat(),
    );
    open(&actual, cx)
        .stash_staged(Some("saved".into()), environment())
        .await
        .unwrap();
    pretty_assertions::assert_eq!(state(&actual), state(&expected));
}
