use std::os::unix::fs::PermissionsExt as _;

use gpui::TestAppContext;
use serde_json::json;
use util::test::TempTree;

/// Makes git do what it does when it can't delete every file of a worktree: it drops the
/// worktree from its list, leaves the folder and fails.
#[gpui::test]
async fn a_folder_git_leaves_behind_is_deleted_and_nothing_else(cx: &mut TestAppContext) {
    crate::init_test(cx);
    cx.executor().allow_parking();
    let root = TempTree::new(json!({
        "main": { "a.txt": "a\n" },
        "bin": {},
    }));
    let main_dir = crate::git_init(&root.path().join("main"));
    crate::git_add("a.txt", &main_dir);
    crate::git_commit("Initial commit", &main_dir);
    let removed_dir = root.path().join("removed");
    crate::git_worktree_add("removed", &removed_dir, &main_dir);
    let kept_dir = root.path().join("kept");
    crate::git_worktree_add("kept", &kept_dir, &main_dir);

    let git = which::which("git").expect("git is installed");
    let wrapper = root.path().join("bin/git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\ncase \" $* \" in *\" worktree remove \"*)\n\
             rm -rf '{}'\necho 'error: failed to delete' >&2\nexit 255;;\nesac\n\
             exec '{}' \"$@\"\n",
            main_dir.join(".git/worktrees/removed").display(),
            git.display(),
        ),
    )
    .expect("the wrapper can be written");
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755))
        .expect("the wrapper can run");
    let path = std::env::var_os("PATH").expect("PATH is set");
    let path = std::env::join_paths(
        std::iter::once(root.path().join("bin")).chain(std::env::split_paths(&path)),
    )
    .expect("the folders can be listed in PATH");
    // SAFETY: nextest runs each test in a process of its own, and this one starts no thread that
    // reads the environment before this.
    unsafe { std::env::set_var("PATH", path) };

    let (_project, _tree, repository) = crate::open_real_git_project(&main_dir, cx).await;
    repository
        .update(cx, |repository, _| {
            repository.remove_worktree(removed_dir.clone(), true)
        })
        .await
        .expect("the job ran")
        .expect("the folder git left behind is deleted");

    assert!(!removed_dir.exists());
    assert!(kept_dir.join("a.txt").exists());
    assert!(main_dir.join("a.txt").exists());
}
