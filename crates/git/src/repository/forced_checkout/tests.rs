use std::path::Path;
use std::sync::Arc;

use gpui::TestAppContext;

use super::ForcedCheckout as _;
use crate::repository::{GitBinary, RealGitRepository, RepoPath};

async fn git(cx: &mut TestAppContext, root: &Path, arguments: &[&str]) -> String {
    GitBinary::new(
        "git".into(),
        root.to_path_buf(),
        root.join(".git"),
        cx.executor(),
        true,
    )
    .run_raw(arguments)
    .await
    .expect("git succeeds")
}

fn write(root: &Path, name: &str, content: &str) {
    std::fs::write(root.join(name), content).expect("the file is written");
}

fn read(root: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(root.join(name)).ok()
}

async fn repository(cx: &mut TestAppContext, root: &Path) -> RealGitRepository {
    cx.executor().allow_parking();
    git(cx, root, &["init", "-q", "-b", "main"]).await;
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.autocrlf", "true"),
    ] {
        git(cx, root, &["config", key, value]).await;
    }
    RealGitRepository::new(&root.join(".git"), None, Some("git".into()), cx.executor())
        .expect("the repository opens")
}

fn paths(names: &[&str]) -> Vec<RepoPath> {
    names
        .iter()
        .map(|name| RepoPath::new(name).expect("a relative path"))
        .collect()
}

/// Every kind of change a checkout can list, and `f1`, which `f[1]` would match as a pattern.
async fn changed_files(cx: &mut TestAppContext, root: &Path) -> Vec<RepoPath> {
    for name in ["both", "deleted", "removed", "renamed", "f1", "f[1]"] {
        write(root, name, &format!("{name}\n"));
    }
    git(cx, root, &["add", "."]).await;
    git(cx, root, &["commit", "-q", "-m", "base"]).await;
    write(root, "both", "staged\n");
    git(cx, root, &["add", "both"]).await;
    write(root, "both", "unstaged\n");
    write(root, "added", "added\n");
    git(cx, root, &["add", "added"]).await;
    git(cx, root, &["rm", "-q", "deleted"]).await;
    std::fs::remove_file(root.join("removed")).expect("the file is removed");
    git(cx, root, &["mv", "renamed", "moved"]).await;
    write(root, "f1", "keep\n");
    write(root, "f[1]", "discard\n");
    paths(&[
        "both", "added", "deleted", "removed", "renamed", "moved", "f[1]",
    ])
}

#[gpui::test]
async fn discarding_touches_only_the_listed_files_and_restoring_undoes_it(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path();
    let repository = repository(cx, root).await;
    let files = changed_files(cx, root).await;
    let status = git(cx, root, &["status", "--porcelain"]).await;

    let discarded = repository
        .discard(files.clone(), Arc::default())
        .await
        .expect("the changes are discarded");

    assert_eq!(git(cx, root, &["status", "--porcelain"]).await, " M f1\n");
    assert_eq!(read(root, "f1").as_deref(), Some("keep\n"));

    let restored = repository
        .restore(discarded, Arc::default())
        .await
        .expect("the changes come back");
    assert!(restored);

    assert_eq!(git(cx, root, &["status", "--porcelain"]).await, status);
    // Line feeds only, although `core.autocrlf` would have git write CRLF.
    assert_eq!(read(root, "both").as_deref(), Some("unstaged\n"));
    assert_eq!(read(root, "f[1]").as_deref(), Some("discard\n"));
    assert_eq!(git(cx, root, &["show", ":both"]).await, "staged\n");
    assert_eq!(git(cx, root, &["stash", "list"]).await, "");
}

#[gpui::test]
async fn nothing_is_restored_once_head_has_moved(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path();
    let repository = repository(cx, root).await;
    let files = changed_files(cx, root).await;

    let discarded = repository
        .discard(files, Arc::default())
        .await
        .expect("the changes are discarded");
    git(cx, root, &["switch", "-q", "-c", "elsewhere"]).await;
    let restored = repository
        .restore(discarded, Arc::default())
        .await
        .expect("git answers");

    assert!(!restored);
    assert_eq!(git(cx, root, &["status", "--porcelain"]).await, " M f1\n");
    assert_eq!(git(cx, root, &["stash", "list"]).await, "");
}

#[gpui::test]
async fn forgetting_drops_only_its_own_stash(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path();
    let repository = repository(cx, root).await;
    let files = changed_files(cx, root).await;

    let discarded = repository
        .discard(files, Arc::default())
        .await
        .expect("the changes are discarded");
    git(cx, root, &["stash", "push", "-q", "-m", "someone else's"]).await;
    repository
        .forget(discarded, Arc::default())
        .await
        .expect("the stash is dropped");

    let stashes = git(cx, root, &["stash", "list"]).await;
    assert_eq!(stashes.lines().count(), 1, "{stashes}");
    assert!(stashes.contains("someone else's"), "{stashes}");
}

#[gpui::test]
async fn a_submodule_cannot_be_discarded(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path();
    let repository = repository(cx, root).await;
    write(root, "file", "file\n");
    git(cx, root, &["add", "file"]).await;
    git(cx, root, &["commit", "-q", "-m", "base"]).await;
    let head = git(cx, root, &["rev-parse", "HEAD"]).await;
    let cache_info = format!("160000,{},module", head.trim());
    git(
        cx,
        root,
        &["update-index", "--add", "--cacheinfo", &cache_info],
    )
    .await;

    let can_discard = |names: &[&str]| repository.can_discard(paths(names));
    assert!(can_discard(&["file"]).await.expect("git lists the files"));
    assert!(
        !can_discard(&["file", "module"])
            .await
            .expect("git lists the files")
    );
}
