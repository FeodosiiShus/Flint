//! What a stash holds beside the diff of its commit.

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::TestAppContext;

    use crate::repository::{GitRepository as _, RealGitRepository, repo_path};

    #[allow(clippy::disallowed_methods)]
    fn git(directory: &Path, arguments: &[&str]) {
        let output = std::process::Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("GIT_CONFIG_GLOBAL", "")
            .env("GIT_CONFIG_SYSTEM", "")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[gpui::test]
    async fn a_stash_shows_the_untracked_files_it_holds(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory.path();
        git(root, &["init", "-b", "main"]);
        std::fs::write(root.join("tracked.txt"), "one\n").expect("the file is written");
        git(root, &["add", "tracked.txt"]);
        git(root, &["commit", "-m", "first"]);
        std::fs::write(root.join("tracked.txt"), "one\ntwo\n").expect("the file is written");
        std::fs::write(root.join("untracked.txt"), "new\n").expect("the file is written");
        git(root, &["stash", "push", "--include-untracked", "-m", "all"]);

        let repository =
            RealGitRepository::new(&root.join(".git"), None, Some("git".into()), cx.executor())
                .expect("the repository opens");
        let diff = repository
            .load_commit("stash@{0}".to_string(), false, cx.to_async())
            .await
            .expect("the stash loads");

        let files: Vec<_> = diff
            .files
            .iter()
            .map(|file| {
                (
                    file.path.clone(),
                    file.old_content.clone(),
                    file.new_content.clone(),
                )
            })
            .collect();
        assert_eq!(
            files,
            vec![
                (
                    repo_path("tracked.txt"),
                    Some(b"one\n".to_vec()),
                    Some(b"one\ntwo\n".to_vec())
                ),
                (repo_path("untracked.txt"), None, Some(b"new\n".to_vec())),
            ]
        );
    }
}
