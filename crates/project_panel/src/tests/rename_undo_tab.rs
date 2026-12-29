#![cfg(test)]

use editor::Editor;
use fs::FakeFs;
use futures::StreamExt as _;
use gpui::{Entity, TestAppContext, VisualTestContext};
use language::{FakeLspAdapter, rust_lang};
use lsp::{
    FileOperationFilter, FileOperationPattern, FileOperationPatternKind,
    FileOperationRegistrationOptions, Position, Range, TextEdit, Uri, WillRenameFiles,
    WorkspaceEdit, WorkspaceFileOperationsServerCapabilities, WorkspaceServerCapabilities,
};
use project::Project;
use serde_json::json;
use std::collections::HashMap;
use util::path;
use workspace::{MultiWorkspace, Workspace};

use crate::project_panel_tests::{find_project_entry, init_test_with_editor, select_path};
use crate::{Open, ProjectPanel, Redo, Rename, Undo};

fn assert_editor_remains_active(
    workspace: &Entity<Workspace>,
    original_editor: &Entity<Editor>,
    cx: &mut VisualTestContext,
) {
    let (active_item_id, item_count) = workspace.read_with(cx, |workspace, cx| {
        (
            workspace
                .active_item_as::<Editor>(cx)
                .map(|editor| editor.entity_id()),
            workspace.active_pane().read(cx).items_len(),
        )
    });
    assert_eq!(
        active_item_id,
        Some(original_editor.entity_id()),
        "the file you were in stays the active editor"
    );
    assert_eq!(item_count, 1, "no rename tab opens");
}

#[gpui::test]
async fn undoing_and_redoing_a_file_rename_keeps_the_current_file_open(cx: &mut TestAppContext) {
    init_test_with_editor(cx);

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/workspace"),
        json!({
            "one.rs": "pub fn one() {}\n",
            "two.rs": "pub fn two() {}\n",
        }),
    )
    .await;

    let project = Project::test(fs, ["/workspace".as_ref()], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    let watched_paths = FileOperationRegistrationOptions {
        filters: vec![FileOperationFilter {
            scheme: Some("file".to_string()),
            pattern: FileOperationPattern {
                glob: "**/*.rs".to_string(),
                matches: Some(FileOperationPatternKind::File),
                options: None,
            },
        }],
    };
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            capabilities: lsp::ServerCapabilities {
                workspace: Some(WorkspaceServerCapabilities {
                    workspace_folders: None,
                    file_operations: Some(WorkspaceFileOperationsServerCapabilities {
                        will_rename: Some(watched_paths),
                        ..Default::default()
                    }),
                }),
                ..Default::default()
            },
            ..Default::default()
        },
    );

    let (_buffer, _handle) = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/workspace/one.rs"), cx)
        })
        .await
        .expect("the file opens with its language server");
    let fake_server = fake_servers
        .next()
        .await
        .expect("the language server starts");
    cx.executor().run_until_parked();

    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the workspace is open");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let panel = workspace.update_in(&mut cx, |workspace, window, cx| {
        let panel = ProjectPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        panel
    });
    cx.run_until_parked();

    select_path(&panel, "workspace/one.rs", &mut cx);
    panel.update_in(&mut cx, |panel, window, cx| panel.open(&Open, window, cx));
    cx.run_until_parked();
    let original_editor = workspace
        .read_with(&cx, |workspace, cx| workspace.active_item_as::<Editor>(cx))
        .expect("the opened file is an editor");

    let two_uri =
        Uri::from_file_path(path!("/workspace/two.rs")).expect("the second file has a URI");
    let mut rename_requests =
        fake_server.set_request_handler::<WillRenameFiles, _, _>(move |_, _| {
            let two_uri = two_uri.clone();
            async move {
                let edit = TextEdit::new(
                    Range::new(Position::new(0, 0), Position::new(0, 0)),
                    "// renamed\n".to_string(),
                );
                Ok(Some(WorkspaceEdit::new(HashMap::from([(
                    two_uri,
                    vec![edit],
                )]))))
            }
        });

    panel.update_in(&mut cx, |panel, window, cx| {
        panel.rename(&Rename, window, cx)
    });
    cx.run_until_parked();
    let confirm = panel.update_in(&mut cx, |panel, window, cx| {
        panel
            .filename_editor
            .update(cx, |editor, cx| editor.set_text("renamed.rs", window, cx));
        panel
            .confirm_edit(true, window, cx)
            .expect("renaming the file starts")
    });
    rename_requests
        .next()
        .await
        .expect("the server answers the rename request");
    confirm.await.expect("the file is renamed");
    cx.run_until_parked();
    assert!(find_project_entry(&panel, "workspace/renamed.rs", &mut cx).is_some());
    assert!(find_project_entry(&panel, "workspace/one.rs", &mut cx).is_none());
    assert_editor_remains_active(&workspace, &original_editor, &mut cx);

    panel.update_in(&mut cx, |panel, window, cx| panel.undo(&Undo, window, cx));
    rename_requests
        .next()
        .await
        .expect("the server answers the undo rename request");
    cx.run_until_parked();
    assert!(find_project_entry(&panel, "workspace/one.rs", &mut cx).is_some());
    assert!(find_project_entry(&panel, "workspace/renamed.rs", &mut cx).is_none());
    assert_editor_remains_active(&workspace, &original_editor, &mut cx);

    panel.update_in(&mut cx, |panel, window, cx| panel.redo(&Redo, window, cx));
    rename_requests
        .next()
        .await
        .expect("the server answers the redo rename request");
    cx.run_until_parked();
    assert!(find_project_entry(&panel, "workspace/renamed.rs", &mut cx).is_some());
    assert!(find_project_entry(&panel, "workspace/one.rs", &mut cx).is_none());
    assert_editor_remains_active(&workspace, &original_editor, &mut cx);
}
