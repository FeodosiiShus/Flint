use std::sync::Arc;

use askpass::AskPassDelegate;
use git::repository::CommitOptions;

use super::*;

/// Commits tracked changes the way a client does when it believes nothing is staged.
async fn commit_tracked(remote: &RemoteProject, cx: &mut TestAppContext) -> Result<()> {
    let askpass = AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {});
    remote
        .repository
        .update(cx, |repository, cx| {
            repository.commit(
                "from the client".into(),
                None,
                CommitOptions {
                    include_tracked_changes: true,
                    ..Default::default()
                },
                askpass,
                cx,
            )
        })
        .await
        .expect("commit job should finish")
}

async fn remote_project_with_identity(cx: &mut TestAppContext) -> RemoteProject {
    let remote = remote_project(Server::Current, cx).await;
    git(&remote.work_directory, &["config", "user.name", "test"]);
    git(
        &remote.work_directory,
        &["config", "user.email", "test@zed.dev"],
    );
    remote
}

fn write(directory: &Path, contents: &str) {
    std::fs::write(directory.join("a.txt"), contents).expect("file should be written");
}

#[gpui::test]
async fn a_remote_commit_keeps_the_hosts_staged_change_apart(cx: &mut TestAppContext) {
    let remote = remote_project_with_identity(cx).await;
    let directory: Arc<Path> = remote.work_directory.as_path().into();
    write(&directory, "staged");
    git(&directory, &["add", "a.txt"]);
    write(&directory, "unstaged");

    commit_tracked(&remote, cx)
        .await
        .expect("commit should succeed");

    assert_eq!(git(&directory, &["show", "HEAD:a.txt"]), "staged");
    assert_eq!(git(&directory, &["status", "--porcelain"]), " M a.txt");
}

#[gpui::test]
async fn a_remote_commit_with_an_empty_index_takes_every_tracked_change(cx: &mut TestAppContext) {
    let remote = remote_project_with_identity(cx).await;
    let directory = &remote.work_directory;
    write(directory, "unstaged");
    std::fs::write(directory.join("new.txt"), "new").expect("file should be written");

    commit_tracked(&remote, cx)
        .await
        .expect("commit should succeed");

    assert_eq!(git(directory, &["show", "HEAD:a.txt"]), "unstaged");
    assert_eq!(git(directory, &["status", "--porcelain"]), "?? new.txt");
}
