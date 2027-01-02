use super::*;
use git_console::{GitConsoleContentType, GitConsoleLine, GitConsoleSink};
use gpui::TestAppContext;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;

fn console_error_output(receiver: &async_channel::Receiver<GitConsoleLine>) -> Vec<String> {
    std::iter::from_fn(|| receiver.try_recv().ok())
        .flat_map(|line| line.chunks)
        .filter(|chunk| chunk.content_type == GitConsoleContentType::ErrorOutput)
        .map(|chunk| chunk.text.to_string())
        .collect()
}

fn assert_push_output(output: &RemoteCommandOutput) {
    assert_eq!(
        output.stderr,
        "Writing objects: 100% (2/2), done.\nTo origin\n   abc..def  main -> main\n"
    );
}

fn assert_console_stderr(console_stderr: &[String]) {
    assert_eq!(
        console_stderr,
        [
            "Writing objects: 100% (2/2), done.",
            "To origin",
            "   abc..def  main -> main",
        ]
    );
}

#[gpui::test]
async fn test_push_progress_arrives_while_git_is_still_running(cx: &mut TestAppContext) {
    use futures::StreamExt as _;

    const FAKE_GIT_PUSH: &str = r#"#!/bin/sh
case " $* " in *" push "*) printf 'Writing objects:  50%% (1/2)\r' >&2 ;; *) exit 1 ;; esac
attempts=0
while [ ! -e "$RELEASE_FILE" ]; do
    attempts=$((attempts + 1))
    if [ "$attempts" -gt 1000 ]; then
        echo 'fatal: no progress was reported while git was running' >&2
        exit 1
    fi
    sleep 0.01
done
printf 'Writing objects: 100%% (2/2), done.\nTo origin\n   abc..def  main -> main\n' >&2
"#;

    cx.executor().allow_parking();
    let temp_dir = tempfile::tempdir().unwrap();
    let dot_git = temp_dir.path().join("repository").join(".git");
    fs::create_dir_all(&dot_git).unwrap();
    let fake_git = temp_dir.path().join("fake-git");
    fs::write(&fake_git, FAKE_GIT_PUSH).unwrap();
    fs::set_permissions(&fake_git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let release_file = temp_dir.path().join("release");
    let release_path = release_file.to_string_lossy().into_owned();
    let mut env = test_commit_envs();
    env.insert("RELEASE_FILE".to_string(), release_path);
    let repository = RealGitRepository::new(&dot_git, None, Some(fake_git), cx.executor()).unwrap();
    let (console_sender, console_receiver) = async_channel::unbounded();
    repository.set_console(GitConsoleSink::new(console_sender));
    let (progress_sender, mut progress_receiver) = futures::channel::mpsc::unbounded();

    let push = repository.push(
        "main".to_string(),
        "main".to_string(),
        "origin".to_string(),
        None,
        noop_askpass(cx),
        Some(progress_sender),
        Arc::new(env),
        cx.to_async(),
    );
    let first_update_then_release = async {
        let first_update = progress_receiver.next().await;
        fs::write(&release_file, "").unwrap();
        first_update
    };
    let (output, first_update) = futures::future::join(push, first_update_then_release).await;
    let output = output.unwrap();
    let first_update = first_update.unwrap();
    let later_updates = progress_receiver.collect::<Vec<_>>().await;

    assert_eq!(first_update.details, "Writing objects:  50% (1/2)");
    assert!(
        (first_update.fraction - 0.55).abs() < 1e-6,
        "{first_update:?}"
    );
    let [final_update] = later_updates.as_slice() else {
        panic!("expected exactly one more update, got {later_updates:?}");
    };
    assert_eq!(final_update.details, "Writing objects: 100% (2/2), done.");
    assert!(
        (final_update.fraction - 0.95).abs() < 1e-6,
        "{final_update:?}"
    );
    assert_push_output(&output);
    let console_stderr = console_error_output(&console_receiver);
    assert_console_stderr(&console_stderr);
}
