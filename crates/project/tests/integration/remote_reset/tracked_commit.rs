use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use askpass::AskPassDelegate;
use git::{repository::CommitOptions, status::StageStatus};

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

/// Waits until the client shows the host's change, as it does when a person commits.
async fn wait_for_status(remote: &RemoteProject, staging: StageStatus, cx: &mut TestAppContext) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        cx.executor().run_until_parked();
        let shown = remote.repository.read_with(cx, |repository, _| {
            repository
                .cached_status()
                .any(|entry| entry.status.staging() == staging)
        });
        if shown {
            return;
        }
        assert!(Instant::now() < deadline, "the client never saw the change");
        cx.executor().timer(Duration::from_millis(20)).await;
    }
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
    wait_for_status(&remote, StageStatus::PartiallyStaged, cx).await;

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
    wait_for_status(&remote, StageStatus::Unstaged, cx).await;

    commit_tracked(&remote, cx)
        .await
        .expect("commit should succeed");

    assert_eq!(git(directory, &["show", "HEAD:a.txt"]), "unstaged");
    assert_eq!(git(directory, &["status", "--porcelain"]), "?? new.txt");
}
