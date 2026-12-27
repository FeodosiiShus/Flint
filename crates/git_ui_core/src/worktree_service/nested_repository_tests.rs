use super::worktree_service_tests::init_service_test;
use super::*;
use crate::worktree_dialog::WorktreeBranch;
use fs::Fs;
use gpui::TestAppContext;
use project::FakeFs;
use serde_json::json;
use util::path;

#[gpui::test]
async fn a_worktree_of_a_nested_repository_opens_without_the_outer_project(
    cx: &mut TestAppContext,
) {
    init_service_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
    fs.insert_tree(
        path!("/root"),
        json!({
            "project": {
                ".git": {},
                "a.txt": "",
                "nested": { ".git": {}, "b.txt": "" },
            },
        }),
    )
    .await;
    fs.insert_branches(Path::new(path!("/root/project/nested/.git")), &["main"]);
    let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    cx.run_until_parked();
    let nested_path = PathBuf::from(path!("/root/project/nested"));
    let nested = project.read_with(cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .find(|repository| {
                repository.read(cx).work_directory_abs_path.as_ref() == nested_path.as_path()
            })
            .cloned()
            .expect("the nested repository is found")
    });
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let new_path = PathBuf::from(path!("/root/worktrees/spike"));
    let task = workspace.update_in(cx, |workspace, window, cx| {
        create_worktree_from_request(
            workspace,
            nested,
            NewWorktreeRequest {
                repository: nested_path.clone(),
                path: new_path.clone(),
                branch: WorktreeBranch::New {
                    name: "spike".to_string(),
                    base_ref: "refs/heads/main".to_string(),
                    base_remote: None,
                },
            },
            false,
            window,
            None,
            cx,
        )
    });
    let new_workspace = task.await.expect("the worktree is created and opened");

    let roots = new_workspace.read_with(cx, |workspace, cx| workspace.root_paths(cx));
    assert_eq!(
        roots
            .iter()
            .map(|root| root.to_path_buf())
            .collect::<Vec<_>>(),
        [new_path]
    );
}
