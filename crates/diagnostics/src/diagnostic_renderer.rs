use std::{ops::Range, sync::Arc};

use editor::{
    Anchor, Editor, EditorSnapshot, ToOffset,
    display_map::{BlockContext, BlockPlacement, BlockProperties, BlockStyle},
    hover_popover::diagnostics_markdown_style,
};
use gpui::{AppContext, Entity, Focusable, WeakEntity};
use language::{BufferId, Diagnostic, DiagnosticEntryRef, LanguageRegistry};
use lsp::DiagnosticSeverity;
use markdown::{CopyButtonVisibility, Markdown, MarkdownElement};
use text::Point;
use ui::{
    CopyButton, GLASS_RADIUS_SMALL, danger_color, link_color, prelude::*, waiting_color,
    window_fills,
};
use util::maybe;

use crate::toolbar_controls::DiagnosticsToolbarEditor;

pub struct DiagnosticRenderer;

impl DiagnosticRenderer {
    pub fn diagnostic_blocks_for_group(
        diagnostic_group: Vec<DiagnosticEntryRef<'_, Point>>,
        buffer_id: BufferId,
        diagnostics_editor: Option<Arc<dyn DiagnosticsToolbarEditor>>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut App,
    ) -> Vec<DiagnosticBlock> {
        let Some(primary_ix) = diagnostic_group
            .iter()
            .position(|d| d.diagnostic.is_primary)
        else {
            return Vec::new();
        };
        let primary = &diagnostic_group[primary_ix];
        let group_id = primary.diagnostic.group_id;
        let mut results = vec![];
        for entry in diagnostic_group.iter() {
            let mut markdown = Self::markdown(&entry.diagnostic);
            if entry.diagnostic.is_primary {
                let diagnostic = &primary.diagnostic;
                append_source_and_code(&mut markdown, diagnostic);

                for (ix, entry) in diagnostic_group.iter().enumerate() {
                    if entry.range.start.row.abs_diff(primary.range.start.row) >= 5 {
                        markdown.push_str("\n- hint: [");
                        markdown.push_str(&Markdown::escape(entry.diagnostic.message.as_str()));
                        markdown.push_str(&format!(
                            "](file://#diagnostic-{buffer_id}-{group_id}-{ix})\n",
                        ))
                    }
                }

                results.push(DiagnosticBlock {
                    initial_range: primary.range.clone(),
                    severity: primary.diagnostic.severity,
                    diagnostics_editor: diagnostics_editor.clone(),
                    copy_message: primary.diagnostic.message.as_shared_string().clone(),
                    markdown: cx.new(|cx| {
                        Markdown::new(markdown.into(), language_registry.clone(), None, cx)
                    }),
                });
            } else {
                append_source_and_code(&mut markdown, entry.diagnostic);

                markdown.push_str(&format!(
                    " ([back](file://#diagnostic-{buffer_id}-{group_id}-{primary_ix}))"
                ));
                results.push(DiagnosticBlock {
                    initial_range: entry.range.clone(),
                    severity: entry.diagnostic.severity,
                    diagnostics_editor: diagnostics_editor.clone(),
                    copy_message: entry.diagnostic.message.as_shared_string().clone(),
                    markdown: cx.new(|cx| {
                        Markdown::new(markdown.into(), language_registry.clone(), None, cx)
                    }),
                });
            }
        }

        results
    }

    fn markdown(diagnostic: &Diagnostic) -> String {
        let mut markdown = String::new();

        if let Some(message_markdown) = diagnostic.message.markdown() {
            markdown.push_str(message_markdown);
        } else {
            markdown.push_str(&Markdown::escape(diagnostic.message.as_str()));
        };
        markdown
    }
}

fn append_source_and_code(markdown: &mut String, diagnostic: &Diagnostic) {
    if diagnostic.source.is_none() && diagnostic.code.is_none() {
        return;
    }
    let is_lsp_markdown = diagnostic
        .message
        .lsp_markup()
        .is_some_and(|(kind, _)| kind == &lsp::MarkupKind::Markdown);
    if is_lsp_markdown {
        markdown.push_str("\n\n(");
    } else {
        markdown.push_str(" (");
    }
    if let Some(source) = diagnostic.source.as_ref() {
        markdown.push_str(&Markdown::escape(source));
    }
    if diagnostic.source.is_some() && diagnostic.code.is_some() {
        markdown.push(' ');
    }
    if let Some(code) = diagnostic.code.as_ref() {
        if let Some(description) = diagnostic.code_description.as_ref() {
            markdown.push('[');
            markdown.push_str(&Markdown::escape(&code.to_string()));
            markdown.push_str("](");
            markdown.push_str(&Markdown::escape(description.as_ref()));
            markdown.push(')');
        } else {
            markdown.push_str(&Markdown::escape(&code.to_string()));
        }
    }
    markdown.push(')');
}

impl editor::DiagnosticRenderer for DiagnosticRenderer {
    fn render_group(
        &self,
        diagnostic_group: Vec<DiagnosticEntryRef<'_, Point>>,
        buffer_id: BufferId,
        snapshot: EditorSnapshot,
        editor: WeakEntity<Editor>,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut App,
    ) -> Vec<BlockProperties<Anchor>> {
        let blocks = Self::diagnostic_blocks_for_group(
            diagnostic_group,
            buffer_id,
            None,
            language_registry,
            cx,
        );

        blocks
            .into_iter()
            .map(|block| {
                let editor = editor.clone();
                BlockProperties {
                    placement: BlockPlacement::Below(
                        snapshot
                            .buffer_snapshot()
                            .anchor_after(block.initial_range.start),
                    ),
                    height: Some(1),
                    style: BlockStyle::Flex,
                    render: Arc::new(move |bcx| block.render_block(editor.clone(), bcx)),
                    priority: 1,
                }
            })
            .collect()
    }

    fn render_hover(
        &self,
        diagnostic_group: Vec<DiagnosticEntryRef<'_, Point>>,
        range: Range<Point>,
        buffer_id: BufferId,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut App,
    ) -> Option<Entity<Markdown>> {
        let blocks = Self::diagnostic_blocks_for_group(
            diagnostic_group,
            buffer_id,
            None,
            language_registry,
            cx,
        );
        blocks
            .into_iter()
            .find_map(|block| (block.initial_range == range).then(|| block.markdown))
    }

    fn open_link(
        &self,
        editor: &mut Editor,
        link: SharedString,
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) {
        DiagnosticBlock::open_link(editor, &None, link, window, cx);
    }
}

#[derive(Clone)]
pub(crate) struct DiagnosticBlock {
    pub(crate) initial_range: Range<Point>,
    pub(crate) severity: DiagnosticSeverity,
    pub(crate) markdown: Entity<Markdown>,
    pub(crate) diagnostics_editor: Option<Arc<dyn DiagnosticsToolbarEditor>>,
    pub(crate) copy_message: SharedString,
}

impl DiagnosticBlock {
    pub fn render_block(&self, editor: WeakEntity<Editor>, bcx: &BlockContext) -> AnyElement {
        let cx = &bcx.app;

        // The block is as wide as the longest line, so what is visible caps the card.
        let max_width = (bcx.em_width * 120.).min((bcx.text_width - px(16.)).max(px(120.)));

        let (severity_color, background_color, icon) = match self.severity {
            DiagnosticSeverity::ERROR => {
                let color = danger_color(cx);
                (
                    Color::Custom(color),
                    color.opacity(0.1),
                    IconName::InspectionsErrorEmpty,
                )
            }
            DiagnosticSeverity::WARNING => {
                let color = waiting_color(cx);
                (color, color.color(cx).opacity(0.1), IconName::Warning)
            }
            DiagnosticSeverity::INFORMATION => {
                let color = link_color(cx);
                (Color::Custom(color), color.opacity(0.1), IconName::Info)
            }
            DiagnosticSeverity::HINT => {
                (Color::Placeholder, window_fills(cx).hover, IconName::Info)
            }
            _ => {
                let color = Color::Ignored.color(cx);
                (Color::Ignored, color.opacity(0.1), IconName::Info)
            }
        };
        let line_height = px(20.);
        let diagnostics_editor = self.diagnostics_editor.clone();

        let copy_button_id = format!(
            "copy-diagnostic-{}-{}-{}-{}",
            self.initial_range.start.row,
            self.initial_range.start.column,
            self.initial_range.end.row,
            self.initial_range.end.column
        );

        let mut markdown_style = diagnostics_markdown_style(bcx.window, cx);
        markdown_style.base_text_style.line_height = line_height.into();
        markdown_style.paragraph_line_height = line_height.into();

        div()
            .pl(bcx.margins.gutter.full_width())
            .pr(px(16.))
            .py(px(2.))
            .child(
                h_flex()
                    .debug_selector(|| "diagnostic-card".into())
                    .max_w(max_width)
                    .min_h(px(28.))
                    .px(px(8.))
                    .py(px(4.))
                    .items_start()
                    .gap(px(8.))
                    .rounded(GLASS_RADIUS_SMALL)
                    .line_height(line_height)
                    .bg(background_color)
                    .child(
                        h_flex()
                            .h(line_height)
                            .flex_none()
                            .child(Icon::new(icon).color(severity_color)),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            MarkdownElement::new(self.markdown.clone(), markdown_style)
                                .code_block_renderer(markdown::CodeBlockRenderer::Default {
                                    copy_button_visibility: CopyButtonVisibility::Hidden,
                                    wrap_button_visibility: markdown::WrapButtonVisibility::Hidden,
                                    border: false,
                                })
                                .on_url_click({
                                    move |link, window, cx| {
                                        editor
                                            .update(cx, |editor, cx| {
                                                Self::open_link(
                                                    editor,
                                                    &diagnostics_editor,
                                                    link,
                                                    window,
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    }
                                }),
                        ),
                    )
                    .child(
                        h_flex().h(line_height).flex_none().child(
                            CopyButton::new(copy_button_id, self.copy_message.clone())
                                .tooltip_label("Copy Diagnostic"),
                        ),
                    ),
            )
            .into_any_element()
    }

    pub fn open_link(
        editor: &mut Editor,
        diagnostics_editor: &Option<Arc<dyn DiagnosticsToolbarEditor>>,
        link: SharedString,
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) {
        let Some(diagnostic_link) = link.strip_prefix("file://#diagnostic-") else {
            let workspace = editor.workspace();
            editor::hover_popover::open_markdown_url(workspace, link, window, cx);
            return;
        };
        let Some((buffer_id, group_id, ix)) = maybe!({
            let mut parts = diagnostic_link.split('-');
            let buffer_id: u64 = parts.next()?.parse().ok()?;
            let group_id: usize = parts.next()?.parse().ok()?;
            let ix: usize = parts.next()?.parse().ok()?;
            Some((BufferId::new(buffer_id).ok()?, group_id, ix))
        }) else {
            return;
        };

        if let Some(diagnostics_editor) = diagnostics_editor {
            if let Some(diagnostic) = diagnostics_editor
                .get_diagnostics_for_buffer(buffer_id, cx)
                .into_iter()
                .filter(|d| d.diagnostic.group_id == group_id)
                .nth(ix)
            {
                let multibuffer = editor.buffer().read(cx);
                if let Some(anchor_range) = multibuffer
                    .snapshot(cx)
                    .buffer_anchor_range_to_anchor_range(diagnostic.range)
                {
                    Self::jump_to(editor, anchor_range, window, cx);
                    return;
                }
            }
        } else if let Some(diagnostic) = editor
            .snapshot(window, cx)
            .buffer_snapshot()
            .diagnostic_group(buffer_id, group_id)
            .nth(ix)
        {
            Self::jump_to(editor, diagnostic.range, window, cx)
        };
    }

    fn jump_to<I: ToOffset>(
        editor: &mut Editor,
        range: Range<I>,
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) {
        let snapshot = &editor.buffer().read(cx).snapshot(cx);
        let range = range.start.to_offset(snapshot)..range.end.to_offset(snapshot);

        editor.unfold_ranges(&[range.start..range.end], true, false, cx);
        editor.change_selections(Default::default(), window, cx, |s| {
            s.select_ranges([range.start..range.start]);
        });
        window.focus(&editor.focus_handle(cx), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use language::DiagnosticMessage;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_adapter_markdown_keeps_source_and_code_inline() {
        let diagnostic = Diagnostic {
            message: DiagnosticMessage::plain_with_adapter_markdown(
                "mismatched types\nexpected `usize`, found `char`",
                Some("mismatched types\n\nexpected `usize`, found `char`".into()),
            ),
            source: Some("rust-analyzer".to_string()),
            code: Some(lsp::NumberOrString::String("E0308".to_string())),
            ..Diagnostic::default()
        };

        let mut markdown = DiagnosticRenderer::markdown(&diagnostic);
        append_source_and_code(&mut markdown, &diagnostic);

        assert_eq!(
            markdown,
            "mismatched types\n\nexpected `usize`, found `char` (rust\\-analyzer E0308)"
        );
    }

    #[test]
    fn a_message_is_escaped_unless_the_server_sent_markdown() {
        let markdown = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
            kind: lsp::MarkupKind::Markdown,
            value: "  **bold**  ".to_string(),
        });
        let plain_text = DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
            kind: lsp::MarkupKind::PlainText,
            value: "a_b".to_string(),
        });
        let cases = [
            (DiagnosticMessage::plain("first\nsecond"), "first\n\nsecond"),
            (DiagnosticMessage::plain("a_b*c`d"), "a\\_b\\*c\\`d"),
            (plain_text, "a\\_b"),
            (markdown, "  **bold**  "),
        ];

        for (message, expected) in cases {
            let diagnostic = Diagnostic {
                message,
                ..Diagnostic::default()
            };
            assert_eq!(DiagnosticRenderer::markdown(&diagnostic), expected);
        }
    }

    #[test]
    fn source_and_code_follow_the_message_in_parentheses() {
        let link: lsp::Uri = "file:///doc".parse().expect("valid uri");
        let cases = [
            (None, None, None, "message"),
            (Some("rust"), None, None, "message (rust)"),
            (
                None,
                Some(lsp::NumberOrString::Number(42)),
                None,
                "message (42)",
            ),
            (
                Some("rust"),
                Some(lsp::NumberOrString::String("E_1".into())),
                None,
                "message (rust E\\_1)",
            ),
            (
                None,
                Some(lsp::NumberOrString::String("E1".into())),
                Some(link.clone()),
                "message ([E1](file\\:\\/\\/\\/doc))",
            ),
            (Some("rust"), None, Some(link), "message (rust)"),
        ];

        for (source, code, code_description, expected) in cases {
            let diagnostic = Diagnostic {
                message: DiagnosticMessage::plain("message"),
                source: source.map(str::to_string),
                code,
                code_description,
                ..Diagnostic::default()
            };
            let mut markdown = DiagnosticRenderer::markdown(&diagnostic);
            append_source_and_code(&mut markdown, &diagnostic);
            assert_eq!(markdown, expected);
        }
    }

    #[test]
    fn source_and_code_start_a_new_paragraph_after_server_markdown() {
        let diagnostic = Diagnostic {
            message: DiagnosticMessage::from_lsp_markup(&lsp::MarkupContent {
                kind: lsp::MarkupKind::Markdown,
                value: "**message**".to_string(),
            }),
            source: Some("rust".to_string()),
            ..Diagnostic::default()
        };

        let mut markdown = DiagnosticRenderer::markdown(&diagnostic);
        append_source_and_code(&mut markdown, &diagnostic);

        assert_eq!(markdown, "**message**\n\n(rust)");
    }

    fn blocks_for(group: &[(u32, Diagnostic)], cx: &mut App) -> Vec<DiagnosticBlock> {
        let entries = group
            .iter()
            .map(|(row, diagnostic)| DiagnosticEntryRef {
                range: Point::new(*row, 0)..Point::new(*row, 2),
                diagnostic,
            })
            .collect();
        let buffer_id = BufferId::new(5).expect("buffer id");
        DiagnosticRenderer::diagnostic_blocks_for_group(entries, buffer_id, None, None, cx)
    }

    fn grouped(message: &str, severity: DiagnosticSeverity, is_primary: bool) -> Diagnostic {
        Diagnostic {
            message: DiagnosticMessage::plain(message),
            severity,
            group_id: 2,
            is_primary,
            ..Diagnostic::default()
        }
    }

    #[gpui::test]
    fn a_group_links_its_far_entries_to_the_primary_one_and_back(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let settings = settings::SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);

            let related = grouped("related", DiagnosticSeverity::WARNING, false);
            assert!(blocks_for(&[(0, related.clone())], cx).is_empty());

            let group = [
                (5, grouped("before", DiagnosticSeverity::WARNING, false)),
                (10, grouped("primary", DiagnosticSeverity::ERROR, true)),
                (14, grouped("near", DiagnosticSeverity::HINT, false)),
                (15, grouped("after", DiagnosticSeverity::INFORMATION, false)),
            ];
            let blocks = blocks_for(&group, cx);

            assert_eq!(
                blocks
                    .iter()
                    .map(|block| (block.copy_message.to_string(), block.severity))
                    .collect::<Vec<_>>(),
                group
                    .iter()
                    .map(|(_, diagnostic)| (
                        diagnostic.message.as_str().to_string(),
                        diagnostic.severity
                    ))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                blocks[1].initial_range,
                Point::new(10, 0)..Point::new(10, 2)
            );

            let primary = blocks[1].markdown.read(cx).source();
            assert!(primary.contains("- hint: [before](file://#diagnostic-5-2-0)"));
            assert!(primary.contains("- hint: [after](file://#diagnostic-5-2-3)"));
            assert!(!primary.contains("[near]"));
            assert_eq!(
                blocks[3].markdown.read(cx).source().as_ref(),
                "after ([back](file://#diagnostic-5-2-1))"
            );
        });
    }
}
