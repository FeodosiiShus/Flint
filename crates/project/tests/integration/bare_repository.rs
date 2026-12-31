use pretty_assertions::assert_eq;

use super::*;

#[gpui::test]
async fn test_bare_repository_inside_project_is_not_a_working_repository(
    cx: &mut gpui::TestAppContext,
) {
    init_test(cx);
    cx.executor().allow_parking();

    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/project"),
        json!({
            ".git": {
                "HEAD": "ref: refs/heads/main\n",
                "config": "[core]\n\tbare = false\n",
            },
            "src": { "main.rs": "fn main() {}\n" },
            ".qa": {
                "remote.git": {
                    "HEAD": "ref: refs/heads/main\n",
                    "config": "[core]\n\tbare = true\n",
                    "objects": {},
                    "refs": {},
                },
            },
        }),
    )
    .await;

    let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
    let tree = project.read_with(cx, |project, cx| project.worktrees(cx).next().unwrap());
    tree.flush_fs_events(cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.executor().run_until_parked();

    // The bare repository inside the project is not a repository to work
    // in: it is not listed and it is not chosen as the active repository.
    project.read_with(cx, |project, cx| {
        let mut work_directories = project
            .repositories(cx)
            .values()
            .map(|repository| repository.read(cx).snapshot().work_directory_abs_path)
            .collect::<Vec<_>>();
        work_directories.sort();
        assert_eq!(
            work_directories,
            [Arc::from(Path::new(path!("/project")))],
            "repositories: {work_directories:?}"
        );
        let active = project
            .active_repository(cx)
            .expect("the project repository");
        assert_eq!(
            active.read(cx).snapshot().work_directory_abs_path.as_ref(),
            Path::new(path!("/project")),
        );
    });

    // A bare repository created after the project was opened does not
    // become a working repository either.
    fs.create_dir(path!("/project/.qa/late.git").as_ref())
        .await
        .unwrap();
    fs.write(
        path!("/project/.qa/late.git/config").as_ref(),
        b"[core]\n\tbare = true\n",
    )
    .await
    .unwrap();
    fs.write(
        path!("/project/.qa/late.git/HEAD").as_ref(),
        b"ref: refs/heads/main\n",
    )
    .await
    .unwrap();
    fs.emit_fs_event(
        path!("/project/.qa/late.git/HEAD"),
        Some(PathEventKind::Changed),
    );
    tree.flush_fs_events(cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.executor().run_until_parked();

    project.read_with(cx, |project, cx| {
        assert_eq!(project.repositories(cx).len(), 1);
    });
}

#[gpui::test]
async fn test_opening_a_bare_repository_project_shows_no_repository(cx: &mut gpui::TestAppContext) {
    init_test(cx);
    cx.executor().allow_parking();

    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/remote.git"),
        json!({
            "HEAD": "ref: refs/heads/main\n",
            "config": "[core]\n\tbare = true\n",
            "objects": {},
            "refs": {},
        }),
    )
    .await;

    let project = Project::test(fs.clone(), [path!("/remote.git").as_ref()], cx).await;
    let tree = project.read_with(cx, |project, cx| project.worktrees(cx).next().unwrap());
    tree.flush_fs_events(cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.executor().run_until_parked();

    project.read_with(cx, |project, cx| {
        assert!(
            project.repositories(cx).is_empty(),
            "repositories: {:?}",
            project.repositories(cx).keys().collect::<Vec<_>>()
        );
        assert!(project.active_repository(cx).is_none());
    });
}

#[cfg(any())]
#[allow(clippy::disallowed_methods)]
#[track_caller]
pub(super) fn git_rev_parse(rev: &str, work_dir: &Path) -> String {
    let output = git_cmd(work_dir)
        .args(["rev-parse", rev])
        .output()
        .expect("Failed to run git rev-parse");
    assert!(
        output.status.success(),
        "git rev-parse failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

#[cfg(any())]
#[allow(clippy::disallowed_methods)]
#[track_caller]
pub(super) fn git_cherry_pick_expect_conflict(commit: &str, work_dir: &Path) {
    let output = git_cmd(work_dir)
        .args(["cherry-pick", "--no-commit", commit])
        .output()
        .expect("Failed to run git cherry-pick");
    assert!(
        !output.status.success(),
        "git cherry-pick unexpectedly succeeded"
    );
}

#[cfg(any())]
#[allow(clippy::disallowed_methods)]
#[track_caller]
pub(super) fn git_status(work_dir: &Path) -> collections::HashMap<String, String> {
    let output = git_cmd(work_dir)
        .args(["status", "--porcelain=v1"])
        .output()
        .expect("Failed to run git status");
    assert!(
        output.status.success(),
        "git status failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let status = line[..2].to_string();
            let path = line[3..].to_string();
            (path, status)
        })
        .collect()
}
