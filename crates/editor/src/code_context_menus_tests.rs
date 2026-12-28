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

fn completion_labels(menu: &CompletionsMenu) -> Vec<String> {
    let entries = menu.entries.borrow();
    let completions = menu.completions.borrow();
    entries
        .iter()
        .filter_map(|entry| entry.as_match())
        .map(|mat| completions[mat.candidate_id].label.text.clone())
        .collect()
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

    cx.dispatch_action(ContextMenuFirst);
    cx.dispatch_action(ContextMenuLast);
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-loading").is_some(),
        "selection actions leave the loading row in place"
    );

    cx.simulate_keystrokes("down up");
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-loading").is_none(),
        "arrows go to the editor and dismiss the loading row"
    );
    cx.assert_editor_state("ˇ");
    cx.simulate_keystrokes("enter");
    cx.update_editor(|editor, _, _| assert!(!editor.context_menu_visible()));
    cx.assert_editor_state("\nˇ");

    cx.set_state("ˇ");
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
async fn completion_menu_shows_only_whole_rows(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(completion_capabilities(), cx).await;
    let _completion_requests =
        cx.set_request_handler::<lsp::request::Completion, _, _>(|_, _, _| async move {
            Ok(Some(lsp::CompletionResponse::Array(
                (0..40)
                    .map(|index| lsp::CompletionItem {
                        label: format!("item_{index:02}"),
                        ..Default::default()
                    })
                    .collect(),
            )))
        });

    cx.set_state("ˇ");
    cx.dispatch_action(ShowCompletions);
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);

    let list = cx
        .debug_bounds("completion-list")
        .expect("the completions are painted");
    let rows = list.size.height / ui::DENSE_ROW_HEIGHT;
    assert_eq!(rows.fract(), 0., "a row is cut: {rows} rows are visible");
}

#[gpui::test]
async fn long_completion_ends_before_the_edge_of_the_menu(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(completion_capabilities(), cx).await;
    let _completion_requests =
        cx.set_request_handler::<lsp::request::Completion, _, _>(|_, _, _| async move {
            Ok(Some(lsp::CompletionResponse::Array(vec![
                lsp::CompletionItem {
                    label: format!("name({})", "a_very_long_parameter, ".repeat(8)),
                    filter_text: Some("name".into()),
                    ..Default::default()
                },
            ])))
        });

    cx.set_state("ˇ");
    cx.dispatch_action(ShowCompletions);
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);

    let list = cx
        .debug_bounds("completion-list")
        .expect("the completions are painted");
    let label = cx
        .debug_bounds("completion-label")
        .expect("the completion is painted");
    let suffix = cx
        .debug_bounds("completion-suffix")
        .expect("the rest of the signature is painted");
    let right_gap = list.right() - suffix.right();
    assert!(
        right_gap >= px(8.),
        "the name runs to the edge of the menu: {label:?} in {list:?}"
    );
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

    cx.dispatch_action(ContextMenuFirst);
    cx.dispatch_action(ContextMenuLast);
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-no-suggestions")
            .is_some(),
        "selection actions leave the no suggestions row in place"
    );

    cx.simulate_keystrokes("down up");
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-no-suggestions")
            .is_none(),
        "arrows go to the editor and dismiss the no suggestions row"
    );
    cx.assert_editor_state("ˇ");
    cx.simulate_keystrokes("enter");
    cx.update_editor(|editor, _, _| assert!(!editor.context_menu_visible()));
    cx.assert_editor_state("\nˇ");

    cx.set_state("ˇ");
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

#[gpui::test]
async fn typing_before_the_slow_server_answers_opens_filtered_completions(cx: &mut TestAppContext) {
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
                    label: "abc".into(),
                    ..Default::default()
                },
                lsp::CompletionItem {
                    label: "xyz".into(),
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
    assert!(cx.debug_bounds("completion-placeholder-loading").is_some());

    cx.simulate_input("ab");
    cx.background_executor
        .advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    draw_window(&mut cx);
    cx.editor(|editor, _, _| {
        let open_menu = editor.context_menu().borrow();
        let Some(CodeContextMenu::Completions(menu)) = open_menu.as_ref() else {
            panic!("the completion menu should be open");
        };
        assert_eq!(completion_labels(menu), vec!["abc".to_string()]);
    });
    assert!(
        cx.debug_bounds("completion-placeholder-loading").is_none(),
        "the loading row goes away once results arrive"
    );
}

#[gpui::test]
async fn typing_after_no_suggestions_shows_a_fitting_answer(cx: &mut TestAppContext) {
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
        cx.set_request_handler::<lsp::request::Completion, _, _>(move |_, params, _| async move {
            if params.text_document_position.position.character == 0 {
                Ok(Some(lsp::CompletionResponse::Array(Vec::new())))
            } else {
                Ok(Some(lsp::CompletionResponse::Array(vec![
                    lsp::CompletionItem {
                        label: "ab_comp".into(),
                        ..Default::default()
                    },
                ])))
            }
        });

    cx.set_state("ˇ");
    cx.dispatch_action(ShowCompletions);
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);
    assert!(
        cx.debug_bounds("completion-placeholder-no-suggestions")
            .is_some()
    );

    cx.simulate_input("ab");
    cx.run_until_parked();
    draw_window(&mut cx);
    cx.editor(|editor, _, _| {
        let open_menu = editor.context_menu().borrow();
        let Some(CodeContextMenu::Completions(menu)) = open_menu.as_ref() else {
            panic!("the completion menu should be open");
        };
        assert_eq!(
            completion_labels(menu),
            vec!["ab_comp".to_string()],
            "typing after no suggestions asks again and shows what fits"
        );
    });
    assert!(
        cx.debug_bounds("completion-placeholder-no-suggestions")
            .is_none()
    );
}

#[gpui::test]
async fn placeholder_arrows_and_enter_go_to_the_editor(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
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
            Ok(Some(lsp::CompletionResponse::Array(Vec::new())))
        });

    cx.set_state("oneˇ\ntwo\n");
    cx.dispatch_action(ShowCompletions);
    cx.background_executor
        .advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);
    cx.simulate_keystrokes("down");
    cx.assert_editor_state("one\ntwoˇ\n");

    cx.set_state("oneˇ\ntwo\n");
    cx.dispatch_action(ShowCompletions);
    cx.background_executor
        .advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    cx.condition(|editor, _| editor.context_menu_visible())
        .await;
    draw_window(&mut cx);
    cx.simulate_keystrokes("enter");
    cx.assert_editor_state("one\nˇ\ntwo\n");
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
