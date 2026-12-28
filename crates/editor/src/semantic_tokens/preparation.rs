use std::sync::Arc;

use collections::HashMap;
use gpui::{
    Context, FontStyle, FontWeight, HighlightStyle, StrikethroughStyle, UnderlineStyle, WeakEntity,
};
use itertools::Itertools;
use language::{LanguageName, LanguageRegistry};
use lsp::LanguageServerId;
use multi_buffer::MultiBufferSnapshot;
use project::{
    LspStore, Project,
    lsp_store::{BufferSemanticToken, BufferSemanticTokens, SemanticTokenStylizer, TokenType},
};
use settings::{
    SemanticTokenColorOverride, SemanticTokenFontStyle, SemanticTokenFontWeight, SemanticTokenRule,
};
use text::BufferId;
use theme::SyntaxTheme;
use ui::ActiveTheme as _;

use crate::{
    Editor,
    display_map::{HighlightStyleId, HighlightStyleInterner, SemanticTokenHighlight},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct QueryStamp {
    pub(super) global_generation: u64,
    pub(super) buffer_generation: u64,
}

pub(super) type SemanticTokensQueryResult = (
    BufferId,
    clock::Global,
    QueryStamp,
    std::result::Result<BufferSemanticTokens, Arc<anyhow::Error>>,
);

pub(super) struct PendingClear {
    pub(super) buffer_id: BufferId,
    pub(super) query_version: clock::Global,
    pub(super) stamp: QueryStamp,
}

pub(super) struct BufferPreparation {
    pub(super) buffer_id: BufferId,
    pub(super) query_version: clock::Global,
    pub(super) displayed_version: clock::Global,
    pub(super) stamp: QueryStamp,
    pub(super) tokens: HashMap<LanguageServerId, Arc<[BufferSemanticToken]>>,
    pub(super) stylizers: HashMap<LanguageServerId, SemanticTokenStylizer>,
    pub(super) precedences: HashMap<LanguageServerId, u32>,
}

pub(super) struct PreparationJob {
    pub(super) multi_buffer_snapshot: MultiBufferSnapshot,
    pub(super) theme: Arc<SyntaxTheme>,
    pub(super) buffers: Vec<BufferPreparation>,
}

pub(super) struct PreparedBufferTokens {
    pub(super) buffer_id: BufferId,
    pub(super) query_version: clock::Global,
    pub(super) displayed_version: clock::Global,
    pub(super) stamp: QueryStamp,
    pub(super) highlights: Arc<[SemanticTokenHighlight]>,
    pub(super) interner: Arc<HighlightStyleInterner>,
}

pub(super) struct CapturedPreparation {
    pub(super) clears: Vec<PendingClear>,
    pub(super) job: Option<PreparationJob>,
}

impl PreparationJob {
    pub(super) fn prepare(self) -> Vec<PreparedBufferTokens> {
        let PreparationJob {
            multi_buffer_snapshot,
            theme,
            buffers,
        } = self;
        buffers
            .into_iter()
            .map(|buffer| {
                let BufferPreparation {
                    buffer_id,
                    query_version,
                    displayed_version,
                    stamp,
                    tokens,
                    stylizers,
                    precedences,
                } = buffer;
                let mut interner = HighlightStyleInterner::default();
                let mut token_highlights = Vec::new();
                let mut servers = tokens.iter().collect::<Vec<_>>();
                servers.sort_by_key(|(server_id, _)| **server_id);
                for (server_id, server_tokens) in servers {
                    let Some(stylizer) = stylizers.get(server_id) else {
                        continue;
                    };
                    token_highlights.reserve(2 * server_tokens.len());
                    convert_server_tokens(
                        server_tokens.as_ref(),
                        stylizer,
                        precedences.get(server_id).copied().unwrap_or_default(),
                        &multi_buffer_snapshot,
                        &mut interner,
                        &theme,
                        &mut token_highlights,
                    );
                }
                token_highlights.sort_by(|a, b| {
                    a.range
                        .start
                        .cmp(&b.range.start, &multi_buffer_snapshot)
                        .then_with(|| a.precedence.cmp(&b.precedence))
                });
                PreparedBufferTokens {
                    buffer_id,
                    query_version,
                    displayed_version,
                    stamp,
                    highlights: Arc::from(token_highlights),
                    interner: Arc::new(interner),
                }
            })
            .collect()
    }
}

pub(super) fn capture_preparation(
    editor: &mut Editor,
    results: Vec<SemanticTokensQueryResult>,
    project: &WeakEntity<Project>,
    cx: &mut Context<Editor>,
) -> Option<CapturedPreparation> {
    let mut clears = Vec::new();
    let mut pending = Vec::new();
    for (buffer_id, query_version, stamp, result) in results {
        if !editor
            .semantic_token_state
            .query_stamp_is_current(&buffer_id, stamp)
        {
            continue;
        }
        if editor.buffer.read(cx).buffer(buffer_id).is_none() {
            continue;
        }
        match result {
            Err(error) => {
                log::error!("Failed to fetch semantic tokens for buffer {buffer_id:?}: {error:#}");
            }
            Ok(BufferSemanticTokens { tokens: None, .. }) => {
                if editor
                    .semantic_token_state
                    .query_can_clear(&buffer_id, &query_version)
                {
                    clears.push(PendingClear {
                        buffer_id,
                        query_version,
                        stamp,
                    });
                }
            }
            Ok(BufferSemanticTokens {
                tokens: Some(tokens),
                version,
            }) => {
                if !editor
                    .semantic_token_state
                    .query_can_replace(&buffer_id, &query_version)
                {
                    continue;
                }
                let Some(project) = project.upgrade() else {
                    return None;
                };
                let language_name =
                    editor.buffer.read(cx).buffer(buffer_id).and_then(|buffer| {
                        buffer.read(cx).language().map(|language| language.name())
                    });
                let precedences = {
                    let project = project.read(cx);
                    server_precedences(
                        project.lsp_store().read(cx),
                        project.languages(),
                        language_name.as_ref(),
                        &tokens,
                    )
                };
                let lsp_store = project.read(cx).lsp_store();
                let stylizers = lsp_store.update(cx, |lsp_store, cx| {
                    tokens
                        .keys()
                        .filter_map(|&server_id| {
                            lsp_store
                                .get_or_create_token_stylizer(server_id, language_name.as_ref(), cx)
                                .cloned()
                                .map(|stylizer| (server_id, stylizer))
                        })
                        .collect::<HashMap<_, _>>()
                });
                pending.push(BufferPreparation {
                    buffer_id,
                    displayed_version: version.unwrap_or_else(|| query_version.clone()),
                    query_version,
                    stamp,
                    tokens,
                    stylizers,
                    precedences,
                });
            }
        }
    }

    if clears.is_empty() && pending.is_empty() {
        return None;
    }

    let job = if pending.is_empty() {
        None
    } else {
        let multi_buffer_snapshot = editor.buffer.read(cx).snapshot(cx);
        let theme = cx.theme().syntax().clone();
        Some(PreparationJob {
            multi_buffer_snapshot,
            theme,
            buffers: pending,
        })
    };
    Some(CapturedPreparation { clears, job })
}

pub(super) fn apply_preparation(
    editor: &mut Editor,
    prepared: Vec<PreparedBufferTokens>,
    clears: Vec<PendingClear>,
    cx: &mut Context<Editor>,
) {
    let mut accepted_tokens = Vec::new();
    let mut accepted_buffer_ids = Vec::new();
    let mut accepted_clears = Vec::new();
    for prepared in prepared {
        let PreparedBufferTokens {
            buffer_id,
            query_version,
            displayed_version,
            stamp,
            highlights,
            interner,
        } = prepared;
        if !editor
            .semantic_token_state
            .query_stamp_is_current(&buffer_id, stamp)
            || !editor
                .semantic_token_state
                .query_can_replace(&buffer_id, &query_version)
            || editor.buffer.read(cx).buffer(buffer_id).is_none()
        {
            continue;
        }
        editor
            .semantic_token_state
            .fetched_for_buffers
            .insert(buffer_id, query_version);
        editor
            .semantic_token_state
            .displayed_versions
            .insert(buffer_id, displayed_version);
        accepted_tokens.push((buffer_id, highlights, interner));
        accepted_buffer_ids.push(buffer_id);
    }
    for clear in clears {
        if !editor
            .semantic_token_state
            .query_stamp_is_current(&clear.buffer_id, clear.stamp)
            || !editor
                .semantic_token_state
                .query_can_clear(&clear.buffer_id, &clear.query_version)
            || editor.buffer.read(cx).buffer(clear.buffer_id).is_none()
        {
            continue;
        }
        editor
            .semantic_token_state
            .fetched_for_buffers
            .remove(&clear.buffer_id);
        editor
            .semantic_token_state
            .displayed_versions
            .remove(&clear.buffer_id);
        accepted_clears.push(clear.buffer_id);
    }

    if accepted_tokens.is_empty() && accepted_clears.is_empty() {
        return;
    }

    editor.display_map.update(cx, |display_map, _| {
        for buffer_id in accepted_clears {
            display_map.invalidate_semantic_highlights(buffer_id);
        }
        let highlights = Arc::make_mut(&mut display_map.semantic_token_highlights);
        for (buffer_id, token_highlights, interner) in accepted_tokens {
            highlights.insert(buffer_id, (token_highlights, interner));
        }
    });
    for buffer_id in accepted_buffer_ids {
        editor.update_letters_typed_at_semantic_tokens(Some(buffer_id), cx);
    }
    cx.notify();
}

fn convert_server_tokens(
    buffer_tokens: &[BufferSemanticToken],
    stylizer: &SemanticTokenStylizer,
    precedence: u32,
    multi_buffer_snapshot: &MultiBufferSnapshot,
    interner: &mut HighlightStyleInterner,
    theme: &SyntaxTheme,
    highlights: &mut Vec<SemanticTokenHighlight>,
) {
    let mut style_cache: HashMap<(TokenType, u32), Option<HighlightStyleId>> = HashMap::default();
    highlights.extend(
        multi_buffer_snapshot
            .text_anchors_to_visible_anchors(
                buffer_tokens
                    .iter()
                    .flat_map(|token| [token.range.start, token.range.end]),
            )
            .into_iter()
            .tuples::<(_, _)>()
            .zip(buffer_tokens)
            .filter_map(|((multi_buffer_start, multi_buffer_end), token)| {
                let range = multi_buffer_start?..multi_buffer_end?;
                let style = *style_cache
                    .entry((token.token_type, token.token_modifiers))
                    .or_insert_with(|| {
                        convert_token(stylizer, theme, token.token_type, token.token_modifiers)
                            .map(|style| interner.intern(style))
                    });
                Some(SemanticTokenHighlight {
                    range,
                    style: style?,
                    token_type: token.token_type,
                    token_modifiers: token.token_modifiers,
                    server_id: stylizer.server_id(),
                    precedence,
                })
            }),
    );
}

fn server_precedences(
    lsp_store: &LspStore,
    languages: &LanguageRegistry,
    language_name: Option<&LanguageName>,
    tokens: &HashMap<LanguageServerId, Arc<[BufferSemanticToken]>>,
) -> HashMap<LanguageServerId, u32> {
    let ordered_adapters = language_name
        .map(|language_name| languages.lsp_adapters(language_name))
        .unwrap_or_default();

    // We base this on the ids that are present rather than the adapter count,
    // otherwise a server we can't resolve an adapter for outranks the
    // configured ones and overrides them
    let configured_base = tokens.keys().map(|id| id.0).max().map_or(0, |max| max + 1);

    tokens
        .keys()
        .map(|&server_id| {
            let configured_precedence = lsp_store
                .language_server_adapter_for_id(server_id)
                .and_then(|adapter| {
                    ordered_adapters
                        .iter()
                        .position(|ordered_adapter| ordered_adapter.name == adapter.name)
                });
            let precedence = match configured_precedence {
                Some(index) => configured_base + index,
                None => server_id.0,
            };
            (server_id, precedence as u32)
        })
        .collect()
}

#[cfg(test)]
static PREPARATION_GATE: std::sync::Mutex<
    Option<(
        futures::channel::oneshot::Sender<()>,
        futures::channel::oneshot::Receiver<()>,
    )>,
> = std::sync::Mutex::new(None);

#[cfg(test)]
pub(super) fn install_preparation_gate() -> (
    futures::channel::oneshot::Receiver<()>,
    futures::channel::oneshot::Sender<()>,
) {
    let (entered_sender, entered_receiver) = futures::channel::oneshot::channel();
    let (release_sender, release_receiver) = futures::channel::oneshot::channel();
    let mut gate = PREPARATION_GATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *gate = Some((entered_sender, release_receiver));
    (entered_receiver, release_sender)
}

#[cfg(test)]
pub(super) async fn wait_at_preparation_gate() {
    let waiting = PREPARATION_GATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    if let Some((entered_sender, release_receiver)) = waiting {
        entered_sender.send(()).ok();
        release_receiver.await.ok();
    }
}

fn convert_token(
    stylizer: &SemanticTokenStylizer,
    theme: &SyntaxTheme,
    token_type: TokenType,
    modifiers: u32,
) -> Option<HighlightStyle> {
    let rules = stylizer.rules_for_token(token_type)?;
    let filter = |rule: &&SemanticTokenRule| {
        rule.token_modifiers
            .iter()
            .all(|m| stylizer.has_modifier(modifiers, m))
    };
    let last = rules.last()?;
    if last.no_style_defined() && filter(&last) {
        return None;
    }

    let mut highlight = HighlightStyle::default();

    for rule in rules.into_iter().filter(filter) {
        let style = rule
            .style
            .iter()
            .find_map(|style| theme.style_for_name(style));

        macro_rules! overwrite {
            (
                highlight.$highlight_field:ident,
                SemanticTokenRule::$rule_field:ident,
                $transform:expr $(,)?
            ) => {
                highlight.$highlight_field = rule
                    .$rule_field
                    .map($transform)
                    .or_else(|| style.as_ref().and_then(|s| s.$highlight_field))
                    .or(highlight.$highlight_field)
            };
        }

        overwrite!(
            highlight.color,
            SemanticTokenRule::foreground_color,
            Into::into,
        );

        overwrite!(
            highlight.background_color,
            SemanticTokenRule::background_color,
            Into::into,
        );

        overwrite!(
            highlight.font_weight,
            SemanticTokenRule::font_weight,
            |w| match w {
                SemanticTokenFontWeight::Normal => FontWeight::NORMAL,
                SemanticTokenFontWeight::Bold => FontWeight::BOLD,
            },
        );

        overwrite!(
            highlight.font_style,
            SemanticTokenRule::font_style,
            |s| match s {
                SemanticTokenFontStyle::Normal => FontStyle::Normal,
                SemanticTokenFontStyle::Italic => FontStyle::Italic,
            },
        );

        overwrite!(highlight.underline, SemanticTokenRule::underline, |u| {
            UnderlineStyle {
                thickness: 1.0.into(),
                color: match u {
                    SemanticTokenColorOverride::InheritForeground(true) => highlight.color,
                    SemanticTokenColorOverride::InheritForeground(false) => None,
                    SemanticTokenColorOverride::Replace(c) => Some(c.into()),
                },
                ..UnderlineStyle::default()
            }
        });

        overwrite!(
            highlight.strikethrough,
            SemanticTokenRule::strikethrough,
            |s| StrikethroughStyle {
                thickness: 1.0.into(),
                color: match s {
                    SemanticTokenColorOverride::InheritForeground(true) => highlight.color,
                    SemanticTokenColorOverride::InheritForeground(false) => None,
                    SemanticTokenColorOverride::Replace(c) => Some(c.into()),
                },
            },
        );
    }
    Some(highlight)
}

#[cfg(test)]
pub(super) fn extract_painted_semantic_styles(
    editor: &gpui::Entity<Editor>,
    cx: &mut gpui::VisualTestContext,
) -> Vec<Option<HighlightStyle>> {
    editor.update_in(cx, |editor, window, cx| {
        editor
            .snapshot(window, cx)
            .display_snapshot
            .chunks(
                crate::display_map::DisplayRow(0)..crate::display_map::DisplayRow(1),
                language::LanguageAwareStyling {
                    tree_sitter: false,
                    diagnostics: false,
                },
                crate::HighlightStyles::default(),
            )
            .flat_map(|chunk| {
                let style = chunk.highlight_style;
                chunk.text.chars().map(move |_| style).collect::<Vec<_>>()
            })
            .collect()
    })
}

#[cfg(test)]
pub(super) fn semantic_highlights_arc(
    editor: &gpui::Entity<Editor>,
    cx: &gpui::TestAppContext,
) -> Arc<
    HashMap<
        BufferId,
        (
            Arc<[crate::display_map::SemanticTokenHighlight]>,
            Arc<crate::display_map::HighlightStyleInterner>,
        ),
    >,
> {
    editor.read_with(cx, |editor, cx| {
        editor
            .display_map
            .read(cx)
            .semantic_token_highlights
            .clone()
    })
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use collections::{HashMap, HashSet};
    use futures::StreamExt as _;
    use gpui::{AppContext as _, Hsla, Rgba, TestAppContext, UpdateGlobal as _};
    use language::Buffer;
    use lsp::LanguageServerId;
    use multi_buffer::{MultiBuffer, MultiBufferOffset, ToOffset as _};
    use rope::Point;
    use settings::{
        GlobalLspSettingsContent, LanguageSettingsContent, SemanticTokenRule, SemanticTokenRules,
        SemanticTokens, SettingsStore,
    };

    use super::*;
    use crate::{
        Capability,
        editor_tests::{init_test, update_test_language_settings},
        semantic_tokens::tests::{extract_semantic_highlight_styles, extract_semantic_highlights},
        test::editor_lsp_test_context::EditorLspTestContext,
    };

    fn semantic_tokens_capability() -> lsp::ServerCapabilities {
        lsp::ServerCapabilities {
            semantic_tokens_provider: Some(
                lsp::SemanticTokensServerCapabilities::SemanticTokensOptions(
                    lsp::SemanticTokensOptions {
                        legend: lsp::SemanticTokensLegend {
                            token_types: vec!["function".into()],
                            token_modifiers: Vec::new(),
                        },
                        full: Some(lsp::SemanticTokensFullOptions::Delta { delta: None }),
                        ..lsp::SemanticTokensOptions::default()
                    },
                ),
            ),
            ..lsp::ServerCapabilities::default()
        }
    }

    fn semantic_tokens_configuration(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        update_test_language_settings(cx, &|language_settings| {
            language_settings.languages.0.insert(
                "Rust".into(),
                LanguageSettingsContent {
                    semantic_tokens: Some(SemanticTokens::Full),
                    ..LanguageSettingsContent::default()
                },
            );
        });
    }

    #[gpui::test]
    async fn preparation_caches_styles_per_server_and_sorts_by_precedence(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        let red = Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let blue = Rgba {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        };
        cx.update(|cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.global_lsp_settings = Some(GlobalLspSettingsContent {
                        semantic_token_rules: Some(SemanticTokenRules {
                            rules: vec![
                                SemanticTokenRule {
                                    token_type: Some("property".to_string()),
                                    foreground_color: Some(red),
                                    ..SemanticTokenRule::default()
                                },
                                SemanticTokenRule {
                                    token_type: Some("number".to_string()),
                                    foreground_color: Some(blue),
                                    ..SemanticTokenRule::default()
                                },
                                SemanticTokenRule {
                                    token_type: Some("muted".to_string()),
                                    ..SemanticTokenRule::default()
                                },
                            ],
                        }),
                        ..GlobalLspSettingsContent::default()
                    });
                });
            });
        });

        let buffer = cx.new(|cx| Buffer::local("a = 1\n", cx));
        let buffer_snapshot = buffer.read_with(cx, |buffer, _| buffer.text_snapshot());
        let token_at = |start: usize, end: usize| BufferSemanticToken {
            range: buffer_snapshot.anchor_range_inside(start..end),
            token_type: TokenType(0),
            token_modifiers: 0,
        };
        let version = buffer.read_with(cx, |buffer, _| buffer.version());
        let multibuffer = cx.new(|cx| {
            let buffer = buffer.clone();
            let mut multibuffer = MultiBuffer::new(Capability::ReadWrite);
            let max_point = buffer.read(cx).max_point();
            multibuffer.set_excerpts_for_buffer(buffer, [Point::zero()..max_point], 0, cx);
            multibuffer
        });
        let multi_buffer_snapshot =
            multibuffer.read_with(cx, |multibuffer, cx| multibuffer.snapshot(cx));
        let theme = cx.update(|cx| theme::GlobalTheme::theme(cx).syntax().clone());
        let legend = |token_type: &'static str| lsp::SemanticTokensLegend {
            token_types: vec![token_type.into()],
            token_modifiers: Vec::new(),
        };
        let property_legend = legend("property");
        let muted_legend = legend("muted");
        let number_legend = legend("number");
        let (property_stylizer, muted_stylizer, number_stylizer) = cx.update(|cx| {
            (
                SemanticTokenStylizer::new(LanguageServerId(0), &property_legend, None, cx),
                SemanticTokenStylizer::new(LanguageServerId(1), &muted_legend, None, cx),
                SemanticTokenStylizer::new(LanguageServerId(2), &number_legend, None, cx),
            )
        });
        let mut tokens = HashMap::default();
        tokens.insert(
            LanguageServerId(0),
            Arc::from(vec![token_at(0, 1), token_at(4, 5)]),
        );
        tokens.insert(LanguageServerId(1), Arc::from(vec![token_at(0, 1)]));
        tokens.insert(LanguageServerId(2), Arc::from(vec![token_at(0, 1)]));
        let mut stylizers = HashMap::default();
        stylizers.insert(LanguageServerId(0), property_stylizer);
        stylizers.insert(LanguageServerId(1), muted_stylizer);
        stylizers.insert(LanguageServerId(2), number_stylizer);
        let mut precedences = HashMap::default();
        precedences.insert(LanguageServerId(0), 5);
        precedences.insert(LanguageServerId(1), 4);
        precedences.insert(LanguageServerId(2), 3);
        let job = PreparationJob {
            multi_buffer_snapshot: multi_buffer_snapshot.clone(),
            theme,
            buffers: vec![BufferPreparation {
                buffer_id: buffer_snapshot.remote_id(),
                query_version: version.clone(),
                displayed_version: version,
                stamp: QueryStamp {
                    global_generation: 0,
                    buffer_generation: 0,
                },
                tokens,
                stylizers,
                precedences,
            }],
        };
        let prepared = job.prepare();
        assert_eq!(prepared.len(), 1);
        let highlights = prepared[0].highlights.clone();
        let interner = prepared[0].interner.as_ref();
        assert_eq!(highlights.len(), 3, "muted tokens must stay unstyled");
        assert_eq!(highlights[0].precedence, 3);
        assert_eq!(highlights[0].server_id, LanguageServerId(2));
        assert_eq!(interner[highlights[0].style].color, Some(Hsla::from(blue)));
        assert_eq!(highlights[1].precedence, 5);
        assert_eq!(highlights[1].server_id, LanguageServerId(0));
        assert_eq!(interner[highlights[1].style].color, Some(Hsla::from(red)));
        assert_eq!(highlights[2].precedence, 5);
        assert_eq!(highlights[2].server_id, LanguageServerId(0));
        assert_eq!(highlights[2].style, highlights[1].style);
        let offsets = highlights
            .iter()
            .map(|highlight| {
                let range = &highlight.range;
                range.start.to_offset(&multi_buffer_snapshot)
                    ..range.end.to_offset(&multi_buffer_snapshot)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            offsets,
            vec![
                MultiBufferOffset(0)..MultiBufferOffset(1),
                MultiBufferOffset(0)..MultiBufferOffset(1),
                MultiBufferOffset(4)..MultiBufferOffset(5),
            ]
        );
    }

    #[gpui::test]
    async fn server_removal_during_preparation_clears_semantic_tokens(cx: &mut TestAppContext) {
        semantic_tokens_configuration(cx);
        let mut cx = EditorLspTestContext::new_rust(semantic_tokens_capability(), cx).await;
        let mut full_request = cx
            .set_request_handler::<lsp::request::SemanticTokensFullRequest, _, _>(
                |_, _, _| async move {
                    Ok(Some(lsp::SemanticTokensResult::Tokens(
                        lsp::SemanticTokens {
                            data: vec![0, 3, 4, 0, 0],
                            result_id: None,
                        },
                    )))
                },
            );
        cx.set_state("ˇfn main() {}");
        assert!(full_request.next().await.is_some());
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(
            extract_semantic_highlights(&cx.editor, &cx),
            vec![MultiBufferOffset(3)..MultiBufferOffset(7)]
        );

        let (entered, release) = install_preparation_gate();
        cx.set_state("ˇfn main() { }");
        let stale_task =
            cx.update_editor(|editor, _, _| editor.semantic_token_state.take_update_task());
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        entered.await.expect("preparation should pause at the gate");

        cx.update_editor(|editor, _, cx| {
            let buffers = editor.buffer.read(cx).all_buffers().into_iter().collect();
            editor
                .project
                .as_ref()
                .expect("editor should have a project")
                .update(cx, |project, cx| {
                    project.stop_language_servers_for_buffers(buffers, HashSet::default(), cx);
                });
        });
        cx.run_until_parked();
        let highlights_before = semantic_highlights_arc(&cx.editor, &cx);
        release.send(()).ok();
        stale_task.await;
        cx.run_until_parked();
        assert!(
            Arc::ptr_eq(
                &highlights_before,
                &semantic_highlights_arc(&cx.editor, &cx)
            ),
            "a server result prepared before removal must not apply"
        );
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert!(extract_semantic_highlights(&cx.editor, &cx).is_empty());
        assert!(
            extract_semantic_highlights(&cx.editor, &cx).is_empty(),
            "a server result prepared before removal must not restore highlights"
        );
    }

    #[gpui::test]
    async fn theme_change_during_preparation_keeps_new_highlights(cx: &mut TestAppContext) {
        semantic_tokens_configuration(cx);
        let mut cx = EditorLspTestContext::new_rust(semantic_tokens_capability(), cx).await;
        let mut full_request = cx
            .set_request_handler::<lsp::request::SemanticTokensFullRequest, _, _>(
                |_, _, _| async move {
                    Ok(Some(lsp::SemanticTokensResult::Tokens(
                        lsp::SemanticTokens {
                            data: vec![0, 3, 4, 0, 0],
                            result_id: None,
                        },
                    )))
                },
            );
        cx.set_state("ˇfn main() {}");
        assert!(full_request.next().await.is_some());
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        let initial_color = extract_semantic_highlight_styles(&cx.editor, &cx)[0].color;
        let red: Hsla = Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }
        .into();
        assert_ne!(initial_color, Some(red));

        let (entered, release) = install_preparation_gate();
        cx.set_state("ˇfn main() { }");
        let stale_task =
            cx.update_editor(|editor, _, _| editor.semantic_token_state.take_update_task());
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        entered.await.expect("preparation should pause at the gate");

        cx.update(|_, cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    use collections::IndexMap;
                    use theme_settings::{HighlightStyleContent, ThemeStyleContent};
                    settings.theme.experimental_theme_overrides = Some(ThemeStyleContent {
                        syntax: IndexMap::from_iter([(
                            "function".to_string(),
                            HighlightStyleContent {
                                color: Some("#ff0000".into()),
                                ..Default::default()
                            },
                        )]),
                        ..Default::default()
                    });
                });
            });
        });
        let highlights_before = semantic_highlights_arc(&cx.editor, &cx);
        release.send(()).ok();
        stale_task.await;
        cx.run_until_parked();
        assert!(
            Arc::ptr_eq(
                &highlights_before,
                &semantic_highlights_arc(&cx.editor, &cx)
            ),
            "a theme-stale preparation must not apply"
        );
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(
            extract_semantic_highlight_styles(&cx.editor, &cx)[0].color,
            Some(red)
        );
        assert_eq!(
            extract_semantic_highlights(&cx.editor, &cx),
            vec![MultiBufferOffset(3)..MultiBufferOffset(7)]
        );
        assert_eq!(
            extract_semantic_highlight_styles(&cx.editor, &cx)[0].color,
            Some(red)
        );
    }

    #[gpui::test]
    async fn editing_during_preparation_keeps_anchors_and_typed_letters(cx: &mut TestAppContext) {
        semantic_tokens_configuration(cx);
        let mut cx = EditorLspTestContext::new_rust(semantic_tokens_capability(), cx).await;
        let red = Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        cx.update(|_, cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.global_lsp_settings = Some(GlobalLspSettingsContent {
                        semantic_token_rules: Some(SemanticTokenRules {
                            rules: vec![SemanticTokenRule {
                                token_type: Some("function".to_string()),
                                foreground_color: Some(red),
                                ..SemanticTokenRule::default()
                            }],
                        }),
                        ..GlobalLspSettingsContent::default()
                    });
                });
            });
        });
        let mut full_request = cx
            .set_request_handler::<lsp::request::SemanticTokensFullRequest, _, _>(
                |_, _, _| async move {
                    Ok(Some(lsp::SemanticTokensResult::Tokens(
                        lsp::SemanticTokens {
                            data: vec![0, 3, 4, 0, 0],
                            result_id: None,
                        },
                    )))
                },
            );
        cx.set_state("ˇfn main() {}");
        assert!(full_request.next().await.is_some());
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(
            extract_semantic_highlights(&cx.editor, &cx),
            vec![MultiBufferOffset(3)..MultiBufferOffset(7)]
        );

        let (entered, release) = install_preparation_gate();
        cx.set_state("fn mainˇ() { }");
        let stale_task =
            cx.update_editor(|editor, _, _| editor.semantic_token_state.take_update_task());
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        entered.await.expect("preparation should pause at the gate");

        cx.update_editor(|editor, window, cx| editor.insert("x", window, cx));
        release.send(()).ok();
        stale_task.await;

        assert_eq!(
            extract_semantic_highlights(&cx.editor, &cx),
            vec![MultiBufferOffset(3)..MultiBufferOffset(7)]
        );
        let editor = cx.editor.clone();
        let styles = extract_painted_semantic_styles(&editor, &mut cx.cx.cx);
        let red: Hsla = red.into();
        for (offset, style) in styles.iter().enumerate().take(8).skip(3) {
            assert_eq!(
                style.and_then(|style| style.color),
                Some(red),
                "typed letter at offset {offset} should keep the token color"
            );
        }
        assert_ne!(
            styles[2].and_then(|style| style.color),
            Some(red),
            "a space before the word must not take the token color"
        );
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
}
