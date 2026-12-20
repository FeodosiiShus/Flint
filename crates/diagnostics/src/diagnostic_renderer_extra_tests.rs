use super::*;
use gpui::TestAppContext;
use language::DiagnosticMessage;
use lsp::NumberOrString;
use std::str::FromStr;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = settings::SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

fn render(diagnostic: &Diagnostic) -> String {
    let mut markdown = DiagnosticRenderer::markdown(diagnostic);
    append_source_and_code(&mut markdown, diagnostic);
    markdown
}

#[test]
fn markdown_plain_simple_message_is_unchanged() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("hello world"),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "hello world");
}

#[test]
fn markdown_plain_newlines_become_blank_lines() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("first\nsecond\nthird"),
        ..Diagnostic::default()
    };
    assert_eq!(
        DiagnosticRenderer::markdown(&diagnostic),
        "first\n\nsecond\n\nthird"
    );
}

#[test]
fn markdown_plain_underscore_is_escaped() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("a_b"),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "a\\_b");
}

#[test]
fn markdown_plain_star_is_escaped() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("a*b"),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "a\\*b");
}

#[test]
fn markdown_plain_backtick_is_escaped() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("a`b"),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "a\\`b");
}

#[test]
fn markdown_plain_hyphen_is_escaped() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("rust-analyzer"),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "rust\\-analyzer");
}

#[test]
fn markdown_plain_empty_message_is_empty() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain(""),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "");
}

#[test]
fn markdown_adapter_markdown_is_used_verbatim() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain_with_adapter_markdown(
            "display text",
            Some("**bold** display".into()),
        ),
        ..Diagnostic::default()
    };
    assert_eq!(
        DiagnosticRenderer::markdown(&diagnostic),
        "**bold** display"
    );
}

#[test]
fn markdown_adapter_markdown_same_as_text_is_used_verbatim() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain_with_adapter_markdown("same", Some("same".into())),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "same");
}

#[test]
fn markdown_adapter_markdown_absent_falls_back_to_escaped_text() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain_with_adapter_markdown("a_b", None),
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "a\\_b");
}

#[test]
fn markdown_lsp_markdown_keeps_untrimmed_source() {
    let message = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
        kind: lsp::MarkupKind::Markdown,
        value: "  **bold**  ".to_string(),
    });
    let diagnostic = Diagnostic {
        message,
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "  **bold**  ");
}

#[test]
fn markdown_lsp_markdown_without_outer_space_is_verbatim() {
    let message = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
        kind: lsp::MarkupKind::Markdown,
        value: "`code`".to_string(),
    });
    let diagnostic = Diagnostic {
        message,
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "`code`");
}

#[test]
fn markdown_lsp_plaintext_is_escaped() {
    let message = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
        kind: lsp::MarkupKind::PlainText,
        value: "a_b".to_string(),
    });
    let diagnostic = Diagnostic {
        message,
        ..Diagnostic::default()
    };
    assert_eq!(DiagnosticRenderer::markdown(&diagnostic), "a\\_b");
}

#[test]
fn append_source_and_code_without_source_or_code_is_noop() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message");
}

#[test]
fn append_source_only_uses_parentheses() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        source: Some("rust".to_string()),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (rust)");
}

#[test]
fn append_string_code_only_uses_parentheses() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        code: Some(NumberOrString::String("E0308".to_string())),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (E0308)");
}

#[test]
fn append_numeric_code_only_uses_parentheses() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        code: Some(NumberOrString::Number(42)),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (42)");
}

#[test]
fn append_source_and_code_separated_by_space() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        source: Some("rust".to_string()),
        code: Some(NumberOrString::String("E1".to_string())),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (rust E1)");
}

#[test]
fn append_code_description_becomes_markdown_link() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        code: Some(NumberOrString::String("E1".to_string())),
        code_description: Some(lsp::Uri::from_str("file:///doc").expect("valid uri")),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message ([E1](file\\:\\/\\/\\/doc))");
}

#[test]
fn append_source_and_linked_code_formats_together() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        source: Some("rust".to_string()),
        code: Some(NumberOrString::String("E1".to_string())),
        code_description: Some(lsp::Uri::from_str("file:///doc").expect("valid uri")),
        ..Diagnostic::default()
    };
    assert_eq!(
        render(&diagnostic),
        "message (rust [E1](file\\:\\/\\/\\/doc))"
    );
}

#[test]
fn append_escapes_hyphen_in_source_name() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        source: Some("rust-analyzer".to_string()),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (rust\\-analyzer)");
}

#[test]
fn append_escapes_underscore_in_code() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        code: Some(NumberOrString::String("E_1".to_string())),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (E\\_1)");
}

#[test]
fn append_uses_blank_line_for_lsp_markdown_messages() {
    let message = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
        kind: lsp::MarkupKind::Markdown,
        value: "**message**".to_string(),
    });
    let diagnostic = Diagnostic {
        message,
        source: Some("rust".to_string()),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "**message**\n\n(rust)");
}

#[test]
fn append_uses_blank_line_for_lsp_markdown_with_code() {
    let message = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
        kind: lsp::MarkupKind::Markdown,
        value: "**message**".to_string(),
    });
    let diagnostic = Diagnostic {
        message,
        code: Some(NumberOrString::String("E1".to_string())),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "**message**\n\n(E1)");
}

#[test]
fn append_uses_single_line_for_lsp_plaintext_messages() {
    let message = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
        kind: lsp::MarkupKind::PlainText,
        value: "message".to_string(),
    });
    let diagnostic = Diagnostic {
        message,
        source: Some("rust".to_string()),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (rust)");
}

#[test]
fn append_uses_single_line_for_adapter_markdown_messages() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain_with_adapter_markdown(
            "message",
            Some("**message**".into()),
        ),
        source: Some("rust".to_string()),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "**message** (rust)");
}

#[test]
fn append_empty_source_still_emits_parentheses() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        source: Some(String::new()),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message ()");
}

#[test]
fn append_empty_code_still_emits_parentheses() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        code: Some(NumberOrString::String(String::new())),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message ()");
}

#[test]
fn append_code_description_without_code_is_ignored() {
    let diagnostic = Diagnostic {
        message: DiagnosticMessage::plain("message"),
        source: Some("rust".to_string()),
        code_description: Some(lsp::Uri::from_str("file:///doc").expect("valid uri")),
        ..Diagnostic::default()
    };
    assert_eq!(render(&diagnostic), "message (rust)");
}

fn diagnostic(
    message: &str,
    severity: DiagnosticSeverity,
    group_id: usize,
    primary: bool,
) -> Diagnostic {
    Diagnostic {
        message: DiagnosticMessage::from(message),
        severity,
        group_id,
        is_primary: primary,
        ..Diagnostic::default()
    }
}

#[gpui::test]
fn blocks_without_primary_returns_empty_for_single_related(cx: &mut TestAppContext) {
    init(cx);
    let related = diagnostic("related", DiagnosticSeverity::WARNING, 1, false);
    let group = vec![DiagnosticEntryRef {
        range: Point::new(0, 0)..Point::new(0, 3),
        diagnostic: &related,
    }];
    let buffer_id = BufferId::new(1).expect("buffer id");
    let blocks = cx.update(|cx| {
        DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx)
    });
    assert!(blocks.is_empty());
}

#[gpui::test]
fn blocks_without_primary_returns_empty_for_many_related(cx: &mut TestAppContext) {
    init(cx);
    let first = diagnostic("first", DiagnosticSeverity::ERROR, 1, false);
    let second = diagnostic("second", DiagnosticSeverity::HINT, 1, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 3),
            diagnostic: &first,
        },
        DiagnosticEntryRef {
            range: Point::new(4, 0)..Point::new(4, 3),
            diagnostic: &second,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    let blocks = cx.update(|cx| {
        DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx)
    });
    assert!(blocks.is_empty());
}

#[gpui::test]
fn blocks_with_single_primary_returns_one_block(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 1, true);
    let group = vec![DiagnosticEntryRef {
        range: Point::new(0, 0)..Point::new(0, 3),
        diagnostic: &primary,
    }];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].initial_range, Point::new(0, 0)..Point::new(0, 3));
        assert_eq!(blocks[0].copy_message.as_ref(), "primary");
    });
}

#[gpui::test]
fn blocks_primary_range_uses_primary_entry_range(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 1, true);
    let group = vec![DiagnosticEntryRef {
        range: Point::new(7, 2)..Point::new(8, 1),
        diagnostic: &primary,
    }];
    let buffer_id = BufferId::new(3).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert_eq!(blocks[0].initial_range, Point::new(7, 2)..Point::new(8, 1));
    });
}

macro_rules! block_severity_cases {
    ($($name:ident: $severity:expr;)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                init(cx);
                let primary = diagnostic("severity", $severity, 1, true);
                let group = vec![DiagnosticEntryRef {
                    range: Point::new(1, 0)..Point::new(1, 2),
                    diagnostic: &primary,
                }];
                let buffer_id = BufferId::new(1).expect("buffer id");
                cx.update(|cx| {
                    let blocks = DiagnosticRenderer::diagnostic_blocks_for_group(
                        group, buffer_id, None, None, cx,
                    );
                    assert_eq!(blocks[0].severity, $severity);
                });
            }
        )*
    };
}

block_severity_cases! {
    blocks_preserve_error_severity: DiagnosticSeverity::ERROR;
    blocks_preserve_warning_severity: DiagnosticSeverity::WARNING;
    blocks_preserve_information_severity: DiagnosticSeverity::INFORMATION;
    blocks_preserve_hint_severity: DiagnosticSeverity::HINT;
}

#[gpui::test]
fn blocks_primary_markdown_contains_plain_message(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("plain message", DiagnosticSeverity::ERROR, 1, true);
    let group = vec![DiagnosticEntryRef {
        range: Point::new(0, 0)..Point::new(0, 2),
        diagnostic: &primary,
    }];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert_eq!(
            blocks[0].markdown.read(cx).source().as_ref(),
            "plain message"
        );
    });
}

#[gpui::test]
fn blocks_primary_markdown_includes_source_and_code(cx: &mut TestAppContext) {
    init(cx);
    let primary = Diagnostic {
        message: DiagnosticMessage::from("plain message"),
        source: Some("rust".to_string()),
        code: Some(NumberOrString::String("E1".to_string())),
        severity: DiagnosticSeverity::ERROR,
        group_id: 1,
        is_primary: true,
        ..Diagnostic::default()
    };
    let group = vec![DiagnosticEntryRef {
        range: Point::new(0, 0)..Point::new(0, 2),
        diagnostic: &primary,
    }];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert_eq!(
            blocks[0].markdown.read(cx).source().as_ref(),
            "plain message (rust E1)"
        );
    });
}

#[gpui::test]
fn blocks_related_markdown_links_back_to_primary_at_index_zero(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 4, true);
    let related = diagnostic("related", DiagnosticSeverity::WARNING, 4, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(1, 0)..Point::new(1, 2),
            diagnostic: &related,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert_eq!(blocks.len(), 2);
        let markdown = blocks[1].markdown.read(cx).source();
        assert!(markdown.contains("([back](file://#diagnostic-1-4-0))"));
    });
}

#[gpui::test]
fn blocks_related_markdown_links_back_to_primary_at_index_one(cx: &mut TestAppContext) {
    init(cx);
    let related_before = diagnostic("before", DiagnosticSeverity::WARNING, 2, false);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 2, true);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &related_before,
        },
        DiagnosticEntryRef {
            range: Point::new(1, 0)..Point::new(1, 2),
            diagnostic: &primary,
        },
    ];
    let buffer_id = BufferId::new(5).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        let markdown = blocks[0].markdown.read(cx).source();
        assert!(markdown.contains("([back](file://#diagnostic-5-2-1))"));
    });
}

#[gpui::test]
fn blocks_primary_adds_hint_for_related_five_rows_away(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 1, true);
    let related = diagnostic("far related", DiagnosticSeverity::WARNING, 1, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(10, 0)..Point::new(10, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(15, 0)..Point::new(15, 2),
            diagnostic: &related,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        let markdown = blocks[0].markdown.read(cx).source();
        assert!(markdown.contains("- hint: [far related](file://#diagnostic-1-1-1)"));
    });
}

#[gpui::test]
fn blocks_primary_omits_hint_for_related_four_rows_away(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 1, true);
    let related = diagnostic("near related", DiagnosticSeverity::WARNING, 1, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(10, 0)..Point::new(10, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(14, 0)..Point::new(14, 2),
            diagnostic: &related,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        let markdown = blocks[0].markdown.read(cx).source();
        assert!(!markdown.contains("hint:"));
    });
}

#[gpui::test]
fn blocks_primary_adds_hint_for_related_five_rows_before(cx: &mut TestAppContext) {
    init(cx);
    let related = diagnostic("earlier related", DiagnosticSeverity::WARNING, 3, false);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 3, true);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(2, 0)..Point::new(2, 2),
            diagnostic: &related,
        },
        DiagnosticEntryRef {
            range: Point::new(7, 0)..Point::new(7, 2),
            diagnostic: &primary,
        },
    ];
    let buffer_id = BufferId::new(2).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        let markdown = blocks[1].markdown.read(cx).source();
        assert!(markdown.contains("- hint: [earlier related](file://#diagnostic-2-3-0)"));
    });
}

#[gpui::test]
fn blocks_hint_link_uses_related_entry_index(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 9, true);
    let first_far = diagnostic("first far", DiagnosticSeverity::WARNING, 9, false);
    let second_far = diagnostic("second far", DiagnosticSeverity::WARNING, 9, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(20, 0)..Point::new(20, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(26, 0)..Point::new(26, 2),
            diagnostic: &first_far,
        },
        DiagnosticEntryRef {
            range: Point::new(28, 0)..Point::new(28, 2),
            diagnostic: &second_far,
        },
    ];
    let buffer_id = BufferId::new(4).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        let markdown = blocks[0].markdown.read(cx).source();
        assert!(markdown.contains("- hint: [second far](file://#diagnostic-4-9-2)"));
        assert!(markdown.contains("- hint: [first far](file://#diagnostic-4-9-1)"));
    });
}

#[gpui::test]
fn blocks_related_blocks_keep_group_order_and_severity(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 1, true);
    let warning = diagnostic("warning", DiagnosticSeverity::WARNING, 1, false);
    let info = diagnostic("info", DiagnosticSeverity::INFORMATION, 1, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(1, 0)..Point::new(1, 2),
            diagnostic: &warning,
        },
        DiagnosticEntryRef {
            range: Point::new(2, 0)..Point::new(2, 2),
            diagnostic: &info,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].copy_message.as_ref(), "primary");
        assert_eq!(blocks[1].copy_message.as_ref(), "warning");
        assert_eq!(blocks[2].copy_message.as_ref(), "info");
        assert_eq!(blocks[1].severity, DiagnosticSeverity::WARNING);
        assert_eq!(blocks[2].severity, DiagnosticSeverity::INFORMATION);
    });
}

#[gpui::test]
fn blocks_copy_messages_match_each_entry(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary copy", DiagnosticSeverity::ERROR, 1, true);
    let related = diagnostic("related copy", DiagnosticSeverity::WARNING, 1, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(1, 0)..Point::new(1, 2),
            diagnostic: &related,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert_eq!(blocks[0].copy_message.as_ref(), "primary copy");
        assert_eq!(blocks[1].copy_message.as_ref(), "related copy");
    });
}

#[gpui::test]
fn blocks_related_markdown_includes_source_and_code(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 1, true);
    let related = Diagnostic {
        message: DiagnosticMessage::from("related"),
        source: Some("rust".to_string()),
        code: Some(NumberOrString::String("E2".to_string())),
        severity: DiagnosticSeverity::WARNING,
        group_id: 1,
        is_primary: false,
        ..Diagnostic::default()
    };
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(1, 0)..Point::new(1, 2),
            diagnostic: &related,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        let markdown = blocks[1].markdown.read(cx).source();
        assert!(markdown.starts_with("related (rust E2)"));
        assert!(markdown.contains("([back](file://#diagnostic-1-1-0))"));
    });
}

#[gpui::test]
fn blocks_back_link_changes_with_group_id(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 17, true);
    let related = diagnostic("related", DiagnosticSeverity::WARNING, 17, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(1, 0)..Point::new(1, 2),
            diagnostic: &related,
        },
    ];
    let buffer_id = BufferId::new(2).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert!(
            blocks[1]
                .markdown
                .read(cx)
                .source()
                .contains("file://#diagnostic-2-17-0")
        );
    });
}

#[gpui::test]
fn blocks_back_link_changes_with_buffer_id(cx: &mut TestAppContext) {
    init(cx);
    let related = diagnostic("related", DiagnosticSeverity::WARNING, 2, false);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 2, true);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &related,
        },
        DiagnosticEntryRef {
            range: Point::new(1, 0)..Point::new(1, 2),
            diagnostic: &primary,
        },
    ];
    let buffer_id = BufferId::new(99).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        assert!(
            blocks[0]
                .markdown
                .read(cx)
                .source()
                .contains("file://#diagnostic-99-2-1")
        );
    });
}

#[gpui::test]
fn blocks_primary_hint_uses_escaped_related_message(cx: &mut TestAppContext) {
    init(cx);
    let primary = diagnostic("primary", DiagnosticSeverity::ERROR, 1, true);
    let related = diagnostic("use of a_b here", DiagnosticSeverity::WARNING, 1, false);
    let group = vec![
        DiagnosticEntryRef {
            range: Point::new(0, 0)..Point::new(0, 2),
            diagnostic: &primary,
        },
        DiagnosticEntryRef {
            range: Point::new(9, 0)..Point::new(9, 2),
            diagnostic: &related,
        },
    ];
    let buffer_id = BufferId::new(1).expect("buffer id");
    cx.update(|cx| {
        let blocks =
            DiagnosticRenderer::diagnostic_blocks_for_group(group, buffer_id, None, None, cx);
        let markdown = blocks[0].markdown.read(cx).source();
        assert!(markdown.contains("- hint: [use of a\\_b here]"));
    });
}
