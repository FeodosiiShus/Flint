use super::*;
use editor::test::editor_content_with_blocks;
use fs::Fs as _;
use gpui::{TestAppContext, VisualTestContext, px, size};
use language::DiagnosticSourceKind;
use lsp::LanguageServerId;
use project::{FakeFs, ProjectPath};
use serde_json::json;
use util::{path, rel_path::rel_path};
use workspace::MultiWorkspace;

fn publish_error(
    cx: &mut TestAppContext,
    lsp_store: &Entity<project::LspStore>,
    abs_path: &std::path::Path,
    message: &str,
) {
    let uri = lsp::Uri::from_file_path(abs_path).expect("absolute path");
    lsp_store.update(cx, |lsp_store, cx| {
        lsp_store
            .update_diagnostics(
                LanguageServerId(0),
                lsp::PublishDiagnosticsParams {
                    uri,
                    diagnostics: vec![lsp::Diagnostic {
                        range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 2)),
                        severity: Some(lsp::DiagnosticSeverity::ERROR),
                        message: lsp::DiagnosticMessage::from(message.to_string()),
                        ..Default::default()
                    }],
                    version: None,
                },
                None,
                DiagnosticSourceKind::Pushed,
                &[],
                cx,
            )
            .expect("diagnostics are taken");
    });
}

async fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(DIAGNOSTICS_UPDATE_DEBOUNCE + std::time::Duration::from_millis(50));
    cx.run_until_parked();
}

/// A file still open in a tab keeps its buffer diagnostics after deletion,
/// so its underlines survive and the single-file problems view shows it.
async fn assert_tab_open_buffer_keeps_diagnostics(
    cx: &mut VisualTestContext,
    window: &gpui::WindowHandle<MultiWorkspace>,
    project: &Entity<Project>,
    open_path: &ProjectPath,
) {
    let open_buffer = project.update(cx, |project, cx| project.open_buffer(open_path.clone(), cx));
    let open_buffer = open_buffer.await.expect("open.ts buffer reopened");
    let buffer_diagnostics = window.build_entity(cx, |window, cx| {
        BufferDiagnosticsEditor::new(
            open_path.clone(),
            project.clone(),
            Some(open_buffer.clone()),
            true,
            window,
            cx,
        )
    });
    settle(cx).await;
    let single_file_editor = buffer_diagnostics.update(cx, |view, _| view.editor.clone());
    let single_file_content = editor_content_with_blocks(&single_file_editor, cx);
    assert!(
        single_file_content.contains("open error"),
        "single-file view keeps the tab-open file's error:\n{single_file_content}"
    );
    let open_messages: Vec<String> = open_buffer.read_with(cx, |buffer, _| {
        buffer
            .snapshot()
            .diagnostics_in_range::<_, text::Anchor>(
                language::Point::zero()..buffer.snapshot().max_point(),
                false,
            )
            .map(|entry| entry.diagnostic.message.to_string())
            .collect()
    });
    assert!(
        open_messages
            .iter()
            .any(|message| message.contains("open error")),
        "tab-open buffer keeps its diagnostics: {open_messages:?}"
    );
}

#[gpui::test]
async fn deleted_file_section_leaves_the_panel(cx: &mut TestAppContext) {
    diagnostics_tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/test"),
        json!({
            "a.ts": "export const x: string = 42;\n",
            "folder": { "b.ts": "export const y: string = 42;\n" },
            "open.ts": "export const z: string = 42;\n",
        }),
    )
    .await;
    let project = Project::test(fs.clone(), [path!("/test").as_ref()], cx).await;
    let lsp_store = project.read_with(cx, |project, _| project.lsp_store());
    let worktree_id = project.read_with(cx, |project, cx| {
        project
            .worktrees(cx)
            .next()
            .expect("worktree")
            .read(cx)
            .id()
    });
    let open_path = ProjectPath {
        worktree_id,
        path: rel_path("open.ts").into(),
    };

    publish_error(
        cx,
        &lsp_store,
        path!("/test/a.ts").as_ref(),
        "Type number is not assignable to type string.",
    );
    publish_error(
        cx,
        &lsp_store,
        path!("/test/folder/b.ts").as_ref(),
        "folder error",
    );
    publish_error(
        cx,
        &lsp_store,
        path!("/test/open.ts").as_ref(),
        "open error",
    );

    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(cx, |mw, _| mw.workspace().clone())
        .expect("workspace");
    // Open open.ts in a tab so its buffer stays registered.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace
            .open_path(open_path.clone(), None, true, window, cx)
            .detach();
    });
    cx.run_until_parked();

    let diagnostics = window.build_entity(cx, |window, cx| {
        ProjectDiagnosticsEditor::new(true, project.clone(), workspace.downgrade(), window, cx)
    });
    let editor = diagnostics.update(cx, |diagnostics, _| diagnostics.editor.clone());
    settle(cx).await;
    // Render the panel so its editor registers its visible buffers, as a
    // real window showing a.ts would.
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    settle(cx).await;

    let content = editor_content_with_blocks(&editor, cx);
    assert!(content.contains("§ a.ts"), "a.ts section shown:\n{content}");
    assert!(
        content.contains("§ b.ts"),
        "folder section shown:\n{content}"
    );
    assert!(
        content.contains("§ open.ts"),
        "open section shown:\n{content}"
    );

    // Delete from outside Flint: a file, a folder, and the tab-open file.
    fs.remove_file(path!("/test/a.ts").as_ref(), Default::default())
        .await
        .expect("a.ts removed");
    fs.remove_dir(
        path!("/test/folder").as_ref(),
        fs::RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .expect("folder removed");
    fs.remove_file(path!("/test/open.ts").as_ref(), Default::default())
        .await
        .expect("open.ts removed");
    settle(cx).await;

    let content = editor_content_with_blocks(&editor, cx);
    assert!(!content.contains("§ a.ts"), "a.ts section gone:\n{content}");
    assert!(
        !content.contains("§ b.ts"),
        "folder/b.ts section gone:\n{content}"
    );
    assert!(
        content.contains("§ open.ts"),
        "open.ts section stays:\n{content}"
    );
    assert!(
        content.contains("open error"),
        "open.ts error stays:\n{content}"
    );

    assert_tab_open_buffer_keeps_diagnostics(cx, &window, &project, &open_path).await;

    // Reopening the panel does not bring a deleted section back.
    diagnostics.update_in(cx, |diagnostics, window, cx| {
        diagnostics.refresh(window, cx);
    });
    settle(cx).await;
    let content = editor_content_with_blocks(&editor, cx);
    assert!(
        !content.contains("§ a.ts"),
        "a.ts still gone after refresh:\n{content}"
    );

    // Recreated with a new error: only the new error shows.
    fs.insert_file(
        std::path::Path::new("/test/a.ts"),
        b"export const x: string = 42;\n".to_vec(),
    )
    .await;
    cx.run_until_parked();
    publish_error(cx, &lsp_store, path!("/test/a.ts").as_ref(), "new error");
    settle(cx).await;
    let content = editor_content_with_blocks(&editor, cx);
    assert!(content.contains("new error"), "new error shown:\n{content}");
    assert!(
        !content.contains("Type number is not assignable"),
        "old error not replayed:\n{content}"
    );
}

#[gpui::test]
async fn deleted_section_stays_gone_when_the_panel_opens_later(cx: &mut TestAppContext) {
    diagnostics_tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/test"),
        json!({ "a.ts": "export const x: string = 42;\n" }),
    )
    .await;
    let project = Project::test(fs.clone(), [path!("/test").as_ref()], cx).await;
    let lsp_store = project.read_with(cx, |project, _| project.lsp_store());
    publish_error(cx, &lsp_store, path!("/test/a.ts").as_ref(), "old error");

    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(cx, |mw, _| mw.workspace().clone())
        .expect("workspace");
    let diagnostics = window.build_entity(cx, |window, cx| {
        ProjectDiagnosticsEditor::new(true, project.clone(), workspace.downgrade(), window, cx)
    });
    let editor = diagnostics.update(cx, |diagnostics, _| diagnostics.editor.clone());
    settle(cx).await;
    assert!(
        editor_content_with_blocks(&editor, cx).contains("§ a.ts"),
        "section shown before deletion"
    );

    fs.remove_file(path!("/test/a.ts").as_ref(), Default::default())
        .await
        .expect("a.ts removed");
    settle(cx).await;

    // Open a fresh panel after the summary has dropped.
    let reopened = window.build_entity(cx, |window, cx| {
        ProjectDiagnosticsEditor::new(true, project.clone(), workspace.downgrade(), window, cx)
    });
    let reopened_editor = reopened.update(cx, |diagnostics, _| diagnostics.editor.clone());
    settle(cx).await;
    let content = editor_content_with_blocks(&reopened_editor, cx);
    assert!(
        !content.contains("§ a.ts"),
        "no section on reopen:\n{content}"
    );
    assert!(
        !content.contains("old error"),
        "no stale error on reopen:\n{content}"
    );
}
