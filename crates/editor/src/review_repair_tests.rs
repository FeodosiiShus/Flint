use crate::{
    actions::ShowCompletions,
    editor_tests::{init_test, update_test_editor_settings},
    test::editor_lsp_test_context::EditorLspTestContext,
    test::editor_test_context::EditorTestContext,
};
use gpui::{Modifiers, TestAppContext};
use language::language_settings::{CompletionSettingsContent, WordsCompletionMode};
use multi_buffer::PathKey;
use std::{cell::Cell, rc::Rc, time::Duration};
use util::test::marked_text_ranges;

async fn two_excerpt_editor(cx: &mut TestAppContext) -> EditorTestContext {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.expand_excerpt_lines = Some(1);
    });
    let mut cx = EditorTestContext::new(cx).await;
    let (text, ranges) = marked_text_ranges(
        "zero\n«one\n»two\nthree\nfour\nfive\n«six\n»seven\neight",
        false,
    );
    cx.update_editor(|editor, window, cx| {
        editor.set_text(text, window, cx);
    });
    let buffer = cx.multibuffer(|multi_buffer, _| multi_buffer.as_singleton().unwrap());
    cx.update_multibuffer(|multi_buffer, cx| {
        let point_ranges = {
            let snapshot = buffer.read(cx).snapshot();
            ranges
                .iter()
                .map(|range| {
                    snapshot.offset_to_point(range.start)..snapshot.offset_to_point(range.end)
                })
                .collect::<Vec<_>>()
        };
        let path_key = PathKey::for_buffer(&buffer, cx);
        multi_buffer.set_excerpts_for_path(path_key, buffer.clone(), point_ranges, 0, cx);
    });
    cx.run_until_parked();
    cx.cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx
}

#[gpui::test]
async fn excerpt_gap_button_expands_both_pieces(cx: &mut TestAppContext) {
    let mut cx = two_excerpt_editor(cx).await;
    let button = cx
        .cx
        .debug_bounds("ICON-ExpandVertical")
        .expect("the gap between two pieces draws its button");
    cx.cx.simulate_click(button.center(), Modifiers::none());
    cx.cx.run_until_parked();
    let text = cx.buffer_text();
    assert!(text.contains("two"), "the upper piece grows down: {text:?}");
    assert!(text.contains("five"), "the lower piece grows up: {text:?}");
}

#[gpui::test]
async fn single_line_piece_keeps_its_down_button(cx: &mut TestAppContext) {
    let mut cx = two_excerpt_editor(cx).await;
    let button = cx
        .cx
        .debug_bounds("ICON-ExpandDown")
        .expect("the last one-line piece keeps the direction no gap covers");
    cx.cx.simulate_click(button.center(), Modifiers::none());
    cx.cx.run_until_parked();
    let text = cx.buffer_text();
    assert!(
        text.contains("seven"),
        "the last piece grows down: {text:?}"
    );
}

#[gpui::test]
async fn disabled_expand_excerpt_buttons_hide_the_gap_button(cx: &mut TestAppContext) {
    let mut cx = two_excerpt_editor(cx).await;
    cx.update_editor(|editor, _, cx| {
        editor.disable_expand_excerpt_buttons(cx);
    });
    cx.cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    assert!(
        cx.cx.debug_bounds("ICON-ExpandVertical").is_none(),
        "no expand button appears where the editor disabled them"
    );
}

#[gpui::test]
async fn completion_spinner_does_not_draw_the_editor_again(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.show_completion_documentation = Some(true);
        settings.defaults.completions = Some(CompletionSettingsContent {
            words: Some(WordsCompletionMode::Disabled),
            ..Default::default()
        });
    });
    update_test_editor_settings(cx, &|settings| {
        settings.cursor_blink = Some(false);
    });
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            completion_provider: Some(lsp::CompletionOptions::default()),
            ..Default::default()
        },
        cx,
    )
    .await;
    let _completion_requests =
        cx.set_request_handler::<lsp::request::Completion, _, _>(move |_, _, cx| async move {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            Ok(None)
        });
    cx.set_state("ˇ");
    cx.dispatch_action(ShowCompletions);
    cx.background_executor
        .advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    cx.cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    assert!(
        cx.debug_bounds("completion-placeholder-loading").is_some(),
        "the loading row with its spinner is on screen"
    );

    let draws = Rc::new(Cell::new(0));
    let editor = cx.cx.editor.clone();
    let _subscription = cx.update(|_, cx| {
        let draws = draws.clone();
        cx.observe(&editor, move |_, _| draws.set(draws.get() + 1))
    });
    for _ in 0..6 {
        cx.background_executor
            .advance_clock(Duration::from_millis(25));
        cx.run_until_parked();
    }
    assert_eq!(
        draws.get(),
        0,
        "the spinner turns without drawing the editor again"
    );
}
