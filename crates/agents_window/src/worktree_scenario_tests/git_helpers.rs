//! Git helpers shared by the worktree scenario tests.

use super::*;

pub(super) fn configure(repository: &Path, default_branch: &str, hooks: &Path) {
    git(
        repository,
        &["config", "init.defaultBranch", default_branch],
    );
    // The app's own git runs without these env vars, so the repository itself
    // must carry the identity a commit needs.
    git(repository, &["config", "user.name", "test"]);
    git(repository, &["config", "user.email", "test@zed.dev"]);
    git(repository, &["config", "core.hooksPath", text(hooks)]);
    git(repository, &["config", "fetch.prune", "false"]);
}

pub(super) fn rev(repository: &Path, revision: &str) -> String {
    git(repository, &["rev-parse", revision])
}

pub(super) fn commit(repository: &Path, message: &str) -> String {
    git(repository, &["commit", "--allow-empty", "-m", message]);
    rev(repository, "HEAD")
}

pub(super) fn upstream_of(repository: &Path, branch: &str) -> String {
    git(
        repository,
        &[
            "for-each-ref",
            "--format=%(upstream)",
            &format!("refs/heads/{branch}"),
        ],
    )
}

pub(super) fn local_branch_exists(repository: &Path, branch: &str) -> bool {
    !git(repository, &["branch", "--list", branch]).is_empty()
}

pub(super) fn write_executable(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(path.parent().expect("the script has a folder"))
        .expect("the folder is made");
    std::fs::write(path, script).expect("the script is written");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("the script is executable");
}
