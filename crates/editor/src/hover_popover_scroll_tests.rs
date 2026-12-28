use super::*;
use crate::{
    DiagnosticRenderer, display_map::BlockProperties, editor_tests::init_test,
    set_diagnostic_renderer, test::editor_lsp_test_context::EditorLspTestContext,
};
use gpui::{ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, point, px};
use indoc::indoc;
use language::{DiagnosticEntryRef, DiagnosticSourceKind};
use text::{BufferId, Point};
use util::path;

struct TallDiagnosticRenderer;

impl DiagnosticRenderer for TallDiagnosticRenderer {
    fn render_group(
        &self,
        _diagnostic_group: Vec<DiagnosticEntryRef<'_, Point>>,
        _buffer_id: BufferId,
        _snapshot: EditorSnapshot,
        _editor: WeakEntity<Editor>,
        _language_registry: Option<Arc<LanguageRegistry>>,
        _cx: &mut App,
    ) -> Vec<BlockProperties<Anchor>> {
        Vec::new()
    }

    fn render_hover(
        &self,
        _diagnostic_group: Vec<DiagnosticEntryRef<'_, Point>>,
        _range: Range<Point>,
        _buffer_id: BufferId,
        _language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut App,
    ) -> Option<Entity<Markdown>> {
        let source: gpui::SharedString = "A diagnostic line that takes room.\n\n".repeat(80).into();
        Some(cx.new(|cx| Markdown::new(source, None, None, cx)))
    }

    fn open_link(
        &self,
        _editor: &mut Editor,
        _link: gpui::SharedString,
        _window: &mut Window,
        _cx: &mut Context<Editor>,
    ) {
    }
}

fn draw_window(cx: &mut EditorLspTestContext) {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

#[gpui::test]
async fn tall_diagnostic_popover_scrolls_with_the_wheel(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            hover_provider: Some(lsp::HoverProviderCapability::Simple(true)),
            ..Default::default()
        },
        cx,
    )
    .await;
    cx.update(|_, cx| set_diagnostic_renderer(TallDiagnosticRenderer, cx));
    let _hover_requests = cx
        .set_request_handler::<lsp::request::HoverRequest, _, _>(|_, _, _| async move { Ok(None) });

    cx.set_state(indoc! {"
        fn teˇst() { println!(); }
    "});
    let range = cx.lsp_range(indoc! {"
        fn «test»() { println!(); }
    "});
    let lsp_store =
        cx.update_editor(|editor, _, cx| editor.project().unwrap().read(cx).lsp_store());
    cx.update(|_, cx| {
        lsp_store.update(cx, |lsp_store, cx| {
            lsp_store.update_diagnostics(
                lsp::LanguageServerId(0),
                lsp::PublishDiagnosticsParams {
                    uri: lsp::Uri::from_file_path(path!("/root/dir/file.rs")).unwrap(),
                    version: None,
                    diagnostics: vec![lsp::Diagnostic {
                        range,
                        severity: Some(lsp::DiagnosticSeverity::ERROR),
                        message: lsp::DiagnosticMessage::from("A tall diagnostic."),
                        ..Default::default()
                    }],
                },
                None,
                DiagnosticSourceKind::Pushed,
                &[],
                cx,
            )
        })
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_editor(|editor, window, cx| hover(editor, &Default::default(), window, cx));
    cx.run_until_parked();
    cx.update_editor(|editor, _, cx| {
        let popover = editor
            .hover_state
            .diagnostic_popover
            .as_ref()
            .expect("the diagnostic popover is created");
        assert!(
            !popover.markdown.read(cx).is_parsing(),
            "the diagnostic message is parsed before the popover is shown"
        );
    });
    draw_window(&mut cx);

    let bounds = cx.update_editor(|editor, _, _| {
        editor
            .hover_state
            .diagnostic_popover
            .as_ref()
            .expect("the diagnostic popover is shown")
            .last_bounds
            .get()
            .expect("the diagnostic popover was laid out")
    });
    let (before, max_offset) = cx.update_editor(|editor, _, _| {
        let scroll_handle = &editor
            .hover_state
            .diagnostic_popover
            .as_ref()
            .expect("the diagnostic popover is shown")
            .scroll_handle;
        (scroll_handle.offset(), scroll_handle.max_offset())
    });
    assert_eq!(before.y, px(0.), "the diagnostic popover starts at the top");
    assert!(
        max_offset.y > px(0.),
        "the diagnostic is taller than the popover: max offset {max_offset:?}"
    );

    cx.simulate_event(ScrollWheelEvent {
        position: bounds.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-120.))),
        modifiers: Default::default(),
        touch_phase: TouchPhase::Moved,
    });
    let after = cx.update_editor(|editor, _, _| {
        editor
            .hover_state
            .diagnostic_popover
            .as_ref()
            .expect("the diagnostic popover is shown")
            .scroll_handle
            .offset()
            .y
    });
    assert!(
        after < before.y,
        "the wheel scrolls the diagnostic content: before {before:?}, after {after:?}"
    );
}
