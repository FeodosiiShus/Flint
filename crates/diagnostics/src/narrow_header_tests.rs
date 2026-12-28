use super::*;
use gpui::{TestAppContext, VisualTestContext, px, size};
use language::DiagnosticSourceKind;
use lsp::LanguageServerId;
use project::FakeFs;
use serde_json::json;
use util::path;
use workspace::MultiWorkspace;

#[gpui::test]
async fn a_narrow_file_header_keeps_the_name_and_drops_the_path_and_button_first(
    cx: &mut TestAppContext,
) {
    diagnostics_tests::init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/test"),
        json!({ "a-rather-long-folder-name": { "another-long-folder-name": {
            "main.rs": "fn main() {}" } } }),
    )
    .await;
    let project = Project::test(fs, [path!("/test").as_ref()], cx).await;
    let lsp_store = project.read_with(cx, |project, _| project.lsp_store());
    let uri = lsp::Uri::from_file_path(path!(
        "/test/a-rather-long-folder-name/another-long-folder-name/main.rs"
    ))
    .expect("the path is absolute");
    lsp_store.update(cx, |lsp_store, cx| {
        lsp_store
            .update_diagnostics(
                LanguageServerId(0),
                lsp::PublishDiagnosticsParams {
                    uri,
                    diagnostics: vec![lsp::Diagnostic {
                        range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 2)),
                        severity: Some(lsp::DiagnosticSeverity::ERROR),
                        message: "broken".into(),
                        ..Default::default()
                    }],
                    version: None,
                },
                None,
                DiagnosticSourceKind::Pushed,
                &[],
                cx,
            )
            .expect("the diagnostics are taken");
    });
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    workspace.update_in(cx, |workspace, window, cx| {
        let handle = cx.entity().downgrade();
        let diagnostics =
            cx.new(|cx| ProjectDiagnosticsEditor::new(true, project.clone(), handle, window, cx));
        workspace.add_item_to_active_pane(Box::new(diagnostics), None, true, window, cx);
    });

    let mut names = Vec::new();
    for width in [1512., 200.] {
        cx.simulate_resize(size(px(width), px(600.)));
        cx.executor()
            .advance_clock(DIAGNOSTICS_UPDATE_DEBOUNCE + std::time::Duration::from_millis(10));
        cx.run_until_parked();
        let name = cx
            .debug_bounds("buffer_header_filename")
            .expect("the header names the file");
        assert!(name.right() <= px(width), "{width}: {name:?}");
        names.push(name.size.width);
    }

    assert_eq!(names[0], names[1], "the file name is cut last");
}
