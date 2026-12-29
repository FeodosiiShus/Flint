use super::worktree_service_tests::init_service_test;
use super::*;
use fs::Fs;
use gpui::TestAppContext;
use project::trusted_worktrees::{PathTrust, TrustedWorktrees};
use std::process::Command;
use util::test::TempTree;

fn git(directory: &Path, arguments: &[&str]) -> String {
    #[expect(clippy::disallowed_methods, reason = "a test runs git before the app")]
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "")
        .env("GIT_CONFIG_SYSTEM", "")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn repository_with_hook(root: &Path, name: &str, hook: &str) -> PathBuf {
    let directory = root.join(name);
    std::fs::create_dir(&directory).expect("the folder can be created");
    git(&directory, &["init", "-b", "main"]);
    std::fs::write(directory.join("a.txt"), "a\n").expect("the file can be written");
    git(&directory, &["add", "a.txt"]);
    git(&directory, &["commit", "-m", "initial"]);
    let path = directory.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(directory.join(".git/hooks")).expect("the folder can be created");
    std::fs::write(&path, format!("#!/bin/sh\n{hook}\n")).expect("the hook can be written");
    #[cfg(unix)]
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("the hook can run");
    directory
}

fn linked_worktrees(repository: &Path) -> Vec<PathBuf> {
    git(repository, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .skip(1)
        .map(PathBuf::from)
        .collect()
}

/// Git hooks run only in a trusted repository.
fn trust_project(project: &Entity<Project>, cx: &mut TestAppContext) {
    let worktree_store = project.read_with(cx, |project, _| project.worktree_store());
    let paths = worktree_store.read_with(cx, |store, cx| {
        store
            .worktrees()
            .map(|worktree| PathTrust::Worktree(worktree.read(cx).id()))
            .collect::<HashSet<_>>()
    });
    cx.update(|cx| {
        let trusted_worktrees = TrustedWorktrees::try_get_global(cx).expect("initialized");
        trusted_worktrees.update(cx, |trusted_worktrees, cx| {
            trusted_worktrees.trust(&worktree_store, paths, cx)
        });
    });
}

/// Creates a worktree of two repositories, where the hook of the second one fails.
async fn create_worktree_that_fails(
    first_hook: &str,
    cx: &mut TestAppContext,
) -> (TempTree, PathBuf, PathBuf, String) {
    cx.executor().allow_parking();
    init_service_test(cx);
    cx.update(|cx| project::trusted_worktrees::init(Default::default(), cx));
    let tree = TempTree::new(serde_json::json!({}));
    let first = repository_with_hook(tree.path(), "alpha", first_hook);
    let second = repository_with_hook(tree.path(), "beta", "exit 1");

    let fs: Arc<dyn Fs> = fs::RealFs::new(None, cx.executor());
    cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
    let project =
        Project::test_with_worktree_trust(fs, [first.as_path(), second.as_path()], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    trust_project(&project, cx);
    cx.run_until_parked();
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let task = workspace.update_in(cx, |workspace, window, cx| {
        create_worktree_workspace_inner(
            workspace,
            &zed_actions::CreateWorktree {
                worktree_name: Some("feature".to_string()),
                branch_target: NewWorktreeBranchTarget::CurrentBranch,
            },
            window,
            None,
            RemoteBranchFetchMode::Fetch,
            WorktreeCreationScope::default(),
            cx,
        )
    });
    let error = format!("{:#}", task.await.expect_err("a hook failed"));
    (tree, first, second, error)
}

#[gpui::test]
async fn a_failed_creation_removes_what_it_created(cx: &mut TestAppContext) {
    let (_tree, first, second, error) = create_worktree_that_fails("exit 0", cx).await;

    assert!(error.starts_with("Failed to create worktree"), "{error}");
    assert!(!error.contains("Failed to clean up"), "{error}");
    assert_eq!(linked_worktrees(&first), Vec::<PathBuf>::new());
    assert_eq!(linked_worktrees(&second), Vec::<PathBuf>::new());
}

#[gpui::test]
async fn a_worktree_git_refuses_to_remove_is_kept_and_reported(cx: &mut TestAppContext) {
    let (_tree, first, second, error) =
        create_worktree_that_fails("git worktree lock \"$PWD\"", cx).await;

    let kept = linked_worktrees(&first);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        std::fs::read_to_string(kept[0].join("a.txt")).ok(),
        Some("a\n".to_string()),
        "{error}"
    );
    assert!(
        error.contains("Failed to clean up") && error.contains("locked working tree"),
        "{error}"
    );
    assert_eq!(linked_worktrees(&second), Vec::<PathBuf>::new());
}
