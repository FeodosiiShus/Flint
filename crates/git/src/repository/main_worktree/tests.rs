use gpui::TestAppContext;

use crate::repository::{GitBinary, GitRepository as _, RealGitRepository};

#[cfg(unix)]
#[gpui::test]
async fn a_folder_whose_git_directory_is_a_symlink_is_its_main_worktree(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory exists");
    for (folder, store) in [("app", "store"), ("other", "backup/.git")] {
        let (folder, store) = (root.join(folder), root.join(store));
        let dot_git = folder.join(".git");
        std::fs::create_dir_all(store.parent().expect("the store has a folder"))
            .expect("the folder is made");
        std::fs::create_dir(&folder).expect("the folder is made");
        GitBinary::new(
            "git".into(),
            folder.clone(),
            dot_git.clone(),
            cx.executor(),
            true,
        )
        .run_raw(&["init", "-q", "-b", "main"])
        .await
        .expect("git succeeds");
        std::fs::rename(&dot_git, &store).expect("the Git directory moves");
        std::os::unix::fs::symlink(&store, &dot_git).expect("the link is made");
        let repository = RealGitRepository::new(&dot_git, None, Some("git".into()), cx.executor())
            .expect("the repository opens");

        let worktrees = repository
            .worktrees()
            .await
            .expect("the worktrees are read");

        let found = worktrees
            .into_iter()
            .map(|worktree| (worktree.path, worktree.is_main))
            .collect::<Vec<_>>();
        assert_eq!(found, [(folder, true)]);
    }
}
