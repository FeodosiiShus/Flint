use super::*;
use crate::{
    actions::{ContextMenuFirst, ContextMenuLast, ShowCompletions},
    editor_tests::init_test,
    test::editor_lsp_test_context::EditorLspTestContext,
};
use gpui::TestAppContext;
use language::language_settings::{CompletionSettingsContent, WordsCompletionMode};
use std::time::Duration;

fn bind_default_keymap(cx: &mut EditorLspTestContext) {
    cx.update(|_, cx| {
        let bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .expect("the default keymap loads");
        cx.bind_keys(bindings);
    });
}

fn draw_window(cx: &mut EditorLspTestContext) {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn completion_capabilities() -> lsp::ServerCapabilities {
    lsp::ServerCapabilities {
        completion_provider: Some(lsp::CompletionOptions::default()),
        ..Default::default()
    }
}

#[gpui::test]
async fn loading_placeholder_renders_and_handles_keys(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.show_completion_documentation = Some(true);
        settings.defaults.completions = Some(CompletionSettingsContent {
            words: Some(WordsCompletionMode::Disabled),
            ..Default::default()
        });
    });
    let mut cx = EditorLspTestContext::new_rust(completion_capabilities(), cx).await;
    bind_default_keymap(&mut cx);
    let _completion_requests =
        cx.set_request_handler::<lsp::request::Completion, _, _>(move |_, _, cx| async move {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            Ok(Some(lsp::CompletionResponse::Array(vec![
                lsp::CompletionItem {
                    label: "first".into(),
                    ..Default::default()
                },
            ])))
        });

    cx.set_state("ˇ");
    cx.dispatch_action(ShowCompletions);
    cx.background_executor
        .advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-loading").is_some(),
        "the loading row is painted while the provider is slow"
    );
    assert!(
        cx.debug_bounds("completion_documentation").is_none(),
        "no documentation is shown beside the loading row"
    );

    cx.simulate_keystrokes("down up");
    cx.dispatch_action(ContextMenuFirst);
    cx.dispatch_action(ContextMenuLast);
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-loading").is_some(),
        "arrows leave the loading row in place"
    );
    cx.simulate_keystrokes("enter");
    cx.update_editor(|editor, _, _| assert!(!editor.context_menu_visible()));
    cx.assert_editor_state("ˇ");

    cx.dispatch_action(ShowCompletions);
    cx.background_executor
        .advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    draw_window(&mut cx);
    assert!(cx.debug_bounds("completion-placeholder-loading").is_some());
    cx.simulate_keystrokes("escape");
    cx.update_editor(|editor, _, _| assert!(!editor.context_menu_visible()));
    cx.assert_editor_state("ˇ");
}

#[gpui::test]
async fn no_suggestions_placeholder_renders_and_handles_keys(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.show_completion_documentation = Some(true);
        settings.defaults.completions = Some(CompletionSettingsContent {
            words: Some(WordsCompletionMode::Disabled),
            ..Default::default()
        });
    });
    let mut cx = EditorLspTestContext::new_rust(completion_capabilities(), cx).await;
    bind_default_keymap(&mut cx);
    let _completion_requests =
        cx.set_request_handler::<lsp::request::Completion, _, _>(|_, _, _| async move {
            Ok(Some(lsp::CompletionResponse::Array(Vec::new())))
        });

    cx.set_state("ˇ");
    cx.dispatch_action(ShowCompletions);
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-no-suggestions")
            .is_some(),
        "the no suggestions row is painted when the provider returns nothing"
    );
    assert!(
        cx.debug_bounds("completion_documentation").is_none(),
        "no documentation is shown beside the no suggestions row"
    );

    cx.simulate_keystrokes("down up");
    cx.dispatch_action(ContextMenuFirst);
    cx.dispatch_action(ContextMenuLast);
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-no-suggestions")
            .is_some(),
        "arrows leave the no suggestions row in place"
    );
    cx.simulate_keystrokes("enter");
    cx.update_editor(|editor, _, _| assert!(!editor.context_menu_visible()));
    cx.assert_editor_state("ˇ");

    cx.dispatch_action(ShowCompletions);
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-no-suggestions")
            .is_some()
    );
    cx.simulate_keystrokes("escape");
    cx.update_editor(|editor, _, _| assert!(!editor.context_menu_visible()));
    cx.assert_editor_state("ˇ");
}

fn bold() -> HighlightStyle {
    FontWeight::BOLD.into()
}

fn colored() -> HighlightStyle {
    HighlightStyle {
        color: Some(gpui::red()),
        fade_out: Some(0.5),
        ..Default::default()
    }
}

#[test]
fn test_split_completion_label_keeps_prefix_before_filter_range() {
    let ((main_text, main_highlights), (suffix_text, suffix_highlights)) =
        split_completion_label("&some_str: String", &(1..9), &[(11..17, colored())]);

    assert_eq!(main_text, "&some_str");
    assert_eq!(suffix_text, ": String");
    assert_eq!(main_highlights, vec![]);
    assert_eq!(suffix_highlights, vec![(2..8, colored())]);
}

#[test]
fn test_split_completion_label_unfades_uncolored_suffix() {
    let faded = HighlightStyle {
        fade_out: Some(0.35),
        ..Default::default()
    };
    let (_, (_, suffix_highlights)) =
        split_completion_label("item detail", &(0..4), &[(4..11, faded)]);

    assert_eq!(suffix_highlights, vec![(0..7, HighlightStyle::default())]);
}

#[test]
fn test_split_completion_label_splits_boundary_spanning_highlight() {
    let ((main_text, main_highlights), (suffix_text, suffix_highlights)) = split_completion_label(
        "await.as_deref_mut(&mut self)",
        &(6..18),
        &[(0..29, bold())],
    );

    assert_eq!(main_text, "await.as_deref_mut");
    assert_eq!(suffix_text, "(&mut self)");
    assert_eq!(main_highlights, vec![(0..18, bold())]);
    assert_eq!(suffix_highlights, vec![(0..11, bold())]);
}
