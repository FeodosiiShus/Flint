use editor::{actions::GoToDiagnostic, test::editor_test_context::EditorTestContext};
use gpui::{TestAppContext, px, size};
use lsp::LanguageServerId;
use util::path;

use crate::diagnostics_tests::init_test;

#[gpui::test]
async fn card_of_a_problem_ends_inside_a_narrow_editor(cx: &mut TestAppContext) {
    init_test(cx);
    let mut cx = EditorTestContext::new(cx).await;
    cx.simulate_resize(size(px(420.), px(400.)));
    let lsp_store = cx.update_editor(|editor, _, cx| {
        editor.project().map(|project| project.read(cx).lsp_store())
    });
    let lsp_store = lsp_store.expect("the editor has a project");
    cx.set_state(&format!("fn maˇin() {{}} // {}", "a long line ".repeat(20)));
    cx.update(|_, cx| {
        lsp_store.update(cx, |lsp_store, cx| {
            lsp_store.update_diagnostics(
                LanguageServerId(0),
                lsp::PublishDiagnosticsParams {
                    uri: lsp::Uri::from_file_path(path!("/root/file")).expect("a file path"),
                    version: None,
                    diagnostics: vec![lsp::Diagnostic {
                        range: lsp::Range::new(lsp::Position::new(0, 3), lsp::Position::new(0, 7)),
                        severity: Some(lsp::DiagnosticSeverity::ERROR),
                        message: lsp::DiagnosticMessage::String(
                            "a message that does not fit ".repeat(6),
                        ),
                        ..Default::default()
                    }],
                },
                None,
                language::DiagnosticSourceKind::Pushed,
                &[],
                cx,
            )
        })
    })
    .expect("the problem is taken");
    cx.run_until_parked();
    cx.update_editor(|editor, window, cx| {
        editor.go_to_diagnostic(&GoToDiagnostic::default(), window, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let card = cx
        .debug_bounds("diagnostic-card")
        .expect("the problem is shown under its line");
    let window_width = cx.update(|window, _| window.viewport_size().width);
    assert!(
        card.right() <= window_width,
        "the card leaves the window: {card:?} in {window_width}"
    );
}
