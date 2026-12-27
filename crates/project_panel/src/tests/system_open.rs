use fs::FakeFs;
use gpui::{TestAppContext, VisualTestContext};
use project::Project;
use serde_json::json;
use workspace::MultiWorkspace;
use zed_actions::workspace::OpenWithSystem;

use crate::{
    ProjectPanel,
    project_panel_tests::{init_test, select_path},
};

#[cfg(unix)]
#[gpui::test]
async fn a_program_behind_a_link_is_shown_in_its_folder_instead_of_opened(cx: &mut TestAppContext) {
    init_test(cx);
    let directory = tempfile::tempdir().expect("a temporary folder");
    let root = std::fs::canonicalize(directory.path()).expect("the folder is there");
    let program = root.join("tool.sh");
    std::fs::write(&program, "#!/bin/sh\n").expect("the program can be written");
    std::os::unix::fs::symlink(&program, root.join("holiday.mp4")).expect("the link can be made");

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(&root, json!({ "holiday.mp4": "", "tool.sh": "" }))
        .await;
    let project = Project::test(fs, [root.as_path()], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let panel = workspace.update_in(cx, ProjectPanel::new);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx);
        workspace.focus_panel::<ProjectPanel>(window, cx);
    });
    cx.run_until_parked();

    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .expect("the folder has a name");
    select_path(&panel, &format!("{name}/holiday.mp4"), cx);
    cx.dispatch_action(OpenWithSystem);
    cx.run_until_parked();

    assert!(cx.opened_with_system().is_empty());
    assert_eq!(cx.revealed_paths(), [program]);
}
