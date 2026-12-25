//! Films the editor: after a key press every frame is captured until nothing changes any more,
//! while the language server answers late. An element that shows more than two states in a row
//! (the one before the key press and the final one) flickers.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures::FutureExt as _;
use gpui::{
    AppContext as _, Entity, Hsla, Keystroke, TaskExt as _, TestAppContext, UpdateGlobal as _,
    VisualTestContext, rgb,
};
use indoc::indoc;
use language::{Buffer, LanguageAwareStyling, rust_lang};
use multi_buffer::MultiBufferOffset;
use pretty_assertions::assert_eq;
use settings::{
    DocumentColorsRenderMode, GlobalLspSettingsContent, SemanticTokenRule, SemanticTokenRules,
    SettingsContent, SettingsStore,
};

use theme::ActiveTheme as _;

use crate::{
    Editor, HighlightKey, MoveDown, MoveUp, RowExt as _,
    actions::{Backspace, MoveLeft, MoveRight, Newline, Paste, SelectRight, Undo},
    display_map::DisplayRow,
    editor_tests::init_test,
    inlays::Inlay,
    test::{build_editor_with_project, editor_lsp_test_context::EditorLspTestContext},
};

const FILM_LENGTH: Duration = Duration::from_millis(2500);
const TOKEN_COLOR: u32 = 0xff0000;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Element {
    /// The colors of the character at this offset of the final text.
    Character(usize),
    /// The hint in front of the character at this offset of the final text.
    Inlay(usize),
    CodeVision(u32),
    /// A named control or popup, with its bounds as the value.
    Named(&'static str),
    /// A rectangle or an underline; its position and colors are part of the key.
    Shape(String),
}

const NAMED_ELEMENTS: [&str; 2] = ["ICON-BoltFilled", "completion_documentation"];

#[derive(Clone, Debug, PartialEq)]
struct Frame {
    text: String,
    characters: Vec<String>,
    inlays: BTreeMap<usize, String>,
    others: BTreeMap<Element, String>,
}

struct Film {
    frames: Vec<Frame>,
}

fn capture(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Frame {
    let mut others = BTreeMap::new();
    for name in NAMED_ELEMENTS {
        if let Some(bounds) = cx.debug_bounds(name) {
            others.insert(Element::Named(name), format!("{:?}", bounds.size));
        }
    }
    cx.update(|window, _| {
        for quad in window.painted_quads() {
            if quad.background.is_transparent() && quad.border_color.is_transparent() {
                continue;
            }
            if is_unsaved_mark_on_the_tab(&quad) {
                continue;
            }
            others.insert(
                Element::Shape(format!(
                    "quad {:?} {:?} {:?} {:?}",
                    quad.bounds, quad.background, quad.border_color, quad.border_widths
                )),
                "painted".into(),
            );
        }
        for underline in window.painted_underlines() {
            others.insert(
                Element::Shape(format!(
                    "underline {:?} {:?}",
                    underline.bounds, underline.color
                )),
                "painted".into(),
            );
        }
    });
    editor.update_in(cx, |editor, window, cx| {
        let snapshot = editor.snapshot(window, cx);
        let style = editor.style(cx).clone();
        let rows = DisplayRow(0)..snapshot.max_point().row().next_row();
        for (row, line) in editor.code_vision_lines_in_rows(&snapshot, rows.clone(), cx) {
            others.insert(Element::CodeVision(row.0), line.labels().join(" | "));
        }
        let mut characters = Vec::new();
        let mut inlays = BTreeMap::<usize, String>::new();
        for chunk in snapshot.highlighted_chunks(
            rows,
            LanguageAwareStyling {
                tree_sitter: true,
                diagnostics: true,
            },
            &style,
        ) {
            if chunk.is_inlay {
                inlays
                    .entry(characters.len())
                    .or_default()
                    .push_str(chunk.text);
            } else {
                let style = format!("{:?}", chunk.style.unwrap_or_default());
                characters.extend(std::iter::repeat_n(style, chunk.text.len()));
            }
        }
        // The displayed text would include the hints.
        let text = snapshot.buffer_snapshot().text();
        assert_eq!(text.len(), characters.len(), "nothing is folded");
        Frame {
            text,
            characters,
            inlays,
            others,
        }
    })
}

/// The mark comes and goes with every autosave. The pane draws it, and it is fixed separately.
fn is_unsaved_mark_on_the_tab(quad: &gpui::Quad) -> bool {
    let bounds = &quad.bounds;
    bounds.size == gpui::size(gpui::ScaledPixels(12.), gpui::ScaledPixels(12.))
        && bounds.origin == gpui::point(gpui::ScaledPixels(278.), gpui::ScaledPixels(42.))
}

/// The offset in `new_text` of the text at `offset` in `old_text`, if the edit kept it.
fn offset_after_edit(old_text: &str, new_text: &str, offset: usize) -> Option<usize> {
    let shorter = old_text.len().min(new_text.len());
    let prefix = old_text
        .bytes()
        .zip(new_text.bytes())
        .take_while(|(old, new)| old == new)
        .count();
    let suffix = old_text
        .bytes()
        .rev()
        .zip(new_text.bytes().rev())
        .take_while(|(old, new)| old == new)
        .count()
        .min(shorter - prefix);
    if offset < prefix {
        Some(offset)
    } else if offset >= old_text.len() - suffix {
        Some(offset + new_text.len() - old_text.len())
    } else {
        None
    }
}

impl Film {
    /// Runs `action` and captures the frames that follow it. Every task that finishes can be
    /// followed by a frame on a real display, so each of them gets one here.
    fn shoot(
        cx: &mut EditorLspTestContext,
        action: impl FnOnce(&mut EditorLspTestContext),
    ) -> Self {
        let editor = cx.editor.clone();
        cx.executor().advance_clock(FILM_LENGTH);
        cx.run_until_parked();
        let mut frames = vec![capture(&editor, cx)];
        action(cx);
        frames.push(capture(&editor, cx));
        let start = cx.executor().now();
        loop {
            while cx.executor().tick() {
                let frame = capture(&editor, cx);
                if frames.last() != Some(&frame) {
                    frames.push(frame);
                }
            }
            // `advance_clock` would run every task that becomes ready on the way, and the frames
            // between them would be lost.
            if cx.executor().now() - start >= FILM_LENGTH
                || !cx
                    .executor()
                    .dispatcher()
                    .as_test()
                    .expect("tests run on the test dispatcher")
                    .advance_clock_to_next_timer()
            {
                break;
            }
        }
        cx.run_until_parked();
        frames.push(capture(&editor, cx));
        Self { frames }
    }

    fn flickers(&self) -> Vec<String> {
        let Some(last) = self.frames.last() else {
            return Vec::new();
        };
        let frames = self
            .frames
            .iter()
            .map(|frame| {
                let mut elements = frame.others.clone();
                let new_offset = |offset| offset_after_edit(&frame.text, &last.text, offset);
                for (offset, style) in frame.characters.iter().enumerate() {
                    let is_visible = frame
                        .text
                        .as_bytes()
                        .get(offset)
                        .is_some_and(|byte| !byte.is_ascii_whitespace());
                    if is_visible && let Some(offset) = new_offset(offset) {
                        elements.insert(Element::Character(offset), style.clone());
                    }
                }
                for (offset, text) in &frame.inlays {
                    if let Some(offset) = new_offset(*offset) {
                        elements.insert(Element::Inlay(offset), text.clone());
                    }
                }
                elements
            })
            .collect::<Vec<_>>();
        frames
            .iter()
            .flat_map(|frame| frame.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|element| {
                let mut states = frames
                    .iter()
                    .map(|frame| frame.get(element))
                    .collect::<Vec<_>>();
                states.dedup();
                (states.len() > 2).then(|| {
                    let what = match element {
                        Element::Character(offset) => {
                            format!("{element:?} {:?}", last.text.get(*offset..offset + 1))
                        }
                        Element::Inlay(_)
                        | Element::CodeVision(_)
                        | Element::Named(_)
                        | Element::Shape(_) => format!("{element:?}"),
                    };
                    format!("{what}: {states:?}")
                })
            })
            .collect()
    }

    #[track_caller]
    fn assert_steady(&self, what: &str) {
        let flickers = self.flickers();
        assert!(
            flickers.is_empty(),
            "{what}: {} elements flicker in {} frames:\n{}",
            flickers.len(),
            self.frames.len(),
            flickers.join("\n")
        );
    }
}

fn press(cx: &mut EditorLspTestContext, key: &str) {
    let keystroke = Keystroke::parse(key).expect("the key is valid");
    let window = cx.window;
    cx.dispatch_keystroke(window, keystroke);
}

fn act(cx: &mut EditorLspTestContext, action: impl gpui::Action) {
    cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
}

fn content_modified() -> anyhow::Error {
    anyhow::Error::new(lsp::ResponseError::new(
        lsp::ResponseErrorCode::ContentModified,
        "content modified",
    ))
}

fn configure(cx: &mut TestAppContext, change: impl Fn(&mut SettingsContent)) {
    init_test(cx, |_| {});
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.editor.cursor_blink = Some(false);
                settings
                    .editor
                    .cursor_animation
                    .get_or_insert_default()
                    .enabled = Some(false);
                settings.global_lsp_settings = Some(GlobalLspSettingsContent {
                    semantic_token_rules: Some(SemanticTokenRules {
                        rules: vec![SemanticTokenRule {
                            token_type: Some("function".to_string()),
                            foreground_color: Some(rgb(TOKEN_COLOR)),
                            ..SemanticTokenRule::default()
                        }],
                    }),
                    ..GlobalLspSettingsContent::default()
                });
                change(settings);
            });
        });
    });
}

fn semantic_tokens_capability() -> lsp::SemanticTokensServerCapabilities {
    lsp::SemanticTokensServerCapabilities::SemanticTokensOptions(lsp::SemanticTokensOptions {
        legend: lsp::SemanticTokensLegend {
            token_types: vec!["function".into()],
            token_modifiers: Vec::new(),
        },
        full: Some(lsp::SemanticTokensFullOptions::Bool(true)),
        ..lsp::SemanticTokensOptions::default()
    })
}

fn words(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut words = Vec::<std::ops::Range<usize>>::new();
    for (offset, character) in text.char_indices() {
        if !character.is_alphanumeric() && character != '_' {
            continue;
        }
        match words.last_mut() {
            Some(word) if word.end == offset => word.end += character.len_utf8(),
            Some(_) | None => words.push(offset..offset + character.len_utf8()),
        }
    }
    words
}

/// Every word is a function for this server.
fn tokens_for(text: &str) -> lsp::SemanticTokensResult {
    let mut data = Vec::new();
    let mut previous = (0, 0);
    for word in words(text) {
        let before = &text[..word.start];
        let line = before.matches('\n').count() as u32;
        let column = (word.start - before.rfind('\n').map_or(0, |newline| newline + 1)) as u32;
        let (previous_line, previous_column) = previous;
        data.extend([
            line - previous_line,
            if line == previous_line {
                column - previous_column
            } else {
                column
            },
            word.len() as u32,
            0,
            0,
        ]);
        previous = (line, column);
    }
    lsp::SemanticTokensResult::Tokens(lsp::SemanticTokens {
        data,
        result_id: None,
    })
}

fn singleton_buffer(cx: &mut EditorLspTestContext) -> Entity<Buffer> {
    cx.update_editor(|editor, _, cx| {
        editor
            .buffer()
            .read(cx)
            .as_singleton()
            .expect("the editor shows one file")
    })
}

fn answer_semantic_tokens(cx: &mut EditorLspTestContext, reject: Arc<AtomicBool>) {
    let buffer = singleton_buffer(cx);
    cx.set_request_handler::<lsp::request::SemanticTokensFullRequest, _, _>(move |_, _, cx| {
        let text = buffer.read_with(&cx, |buffer, _| buffer.text());
        let reject = reject.load(Ordering::SeqCst);
        async move {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            if reject {
                return Err(content_modified());
            }
            Ok(Some(tokens_for(&text)))
        }
    });
}

fn assert_words_have_the_token_color(cx: &mut EditorLspTestContext, what: &str) {
    let editor = cx.editor.clone();
    let frame = capture(&editor, cx);
    let color = format!("{:?}", Some(Hsla::from(rgb(TOKEN_COLOR))));
    let colored = frame
        .characters
        .iter()
        .enumerate()
        .filter(|(_, style)| style.contains(&format!("color: {color}")))
        .map(|(offset, _)| offset)
        .collect::<Vec<_>>();
    let expected = words(&frame.text).into_iter().flatten().collect::<Vec<_>>();
    assert_eq!(colored, expected, "{what}: colors in {:?}", frame.text);
}

#[gpui::test]
async fn the_film_catches_a_deliberate_flicker(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(lsp::ServerCapabilities::default(), cx).await;
    cx.set_state("fn main() { ˇ}");

    Film::shoot(&mut cx, |cx| press(cx, "a")).assert_steady("typing without a language server");

    let recolor = |cx: &mut EditorLspTestContext, pause: Duration| {
        cx.update_editor(|editor, _, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let range = snapshot.anchor_after(MultiBufferOffset(3))
                ..snapshot.anchor_before(MultiBufferOffset(7));
            let style = gpui::HighlightStyle::color(gpui::red());
            editor.highlight_text(HighlightKey::Editor, vec![range.clone()], style, cx);
            cx.spawn(async move |editor, cx| {
                cx.background_executor().timer(pause).await;
                editor
                    .update(cx, |editor, cx| {
                        editor.clear_highlights(HighlightKey::Editor, cx)
                    })
                    .ok();
                cx.background_executor().timer(pause).await;
                editor
                    .update(cx, |editor, cx| {
                        editor.highlight_text(HighlightKey::Editor, vec![range], style, cx)
                    })
                    .ok();
            })
            .detach();
        });
    };
    recolor(&mut cx, Duration::from_millis(1));
    let film = Film::shoot(&mut cx, |cx| recolor(cx, Duration::from_millis(1)));
    assert_eq!(film.flickers().len(), 4, "{:?}", film.flickers());

    let film = Film::shoot(&mut cx, |cx| {
        cx.update_editor(|editor, _, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let position = snapshot.anchor_after(MultiBufferOffset(3));
            let inlay = Inlay::debugger(100, position, "hint");
            let id = inlay.id;
            editor.splice_inlays(&[], vec![inlay], cx);
            cx.spawn(async move |editor, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1))
                    .await;
                editor
                    .update(cx, |editor, cx| editor.splice_inlays(&[id], Vec::new(), cx))
                    .ok();
            })
            .detach();
        });
    });
    let flickers = film.flickers();
    assert!(
        flickers
            .iter()
            .any(|flicker| flicker.starts_with("Inlay(3)")),
        "{flickers:?}"
    );
}

#[gpui::test(iterations = 3)]
async fn a_letter_typed_at_the_edge_of_a_word_keeps_the_color_of_the_word(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            semantic_tokens_provider: Some(semantic_tokens_capability()),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;
    answer_semantic_tokens(&mut cx, Arc::default());

    cx.set_state("fn main() {\n    let value = otherˇ;\n}\n");
    Film::shoot(&mut cx, |cx| press(cx, "s")).assert_steady("a letter after the word");
    Film::shoot(&mut cx, |cx| {
        press(cx, "a");
        press(cx, "b");
    })
    .assert_steady("two letters at once");
    Film::shoot(&mut cx, |cx| act(cx, Backspace)).assert_steady("backspace");
    Film::shoot(&mut cx, |cx| act(cx, Undo)).assert_steady("undo");
    assert_words_have_the_token_color(&mut cx, "after the undo");

    cx.set_state("fn main() {\n    let value = otˇher;\n}\n");
    Film::shoot(&mut cx, |cx| press(cx, "x")).assert_steady("a letter inside the word");
    cx.set_state("fn main() {\n    let valueˇ = otherˇ;\n}\n");
    Film::shoot(&mut cx, |cx| press(cx, "x")).assert_steady("a letter at two cursors");
    Film::shoot(&mut cx, |cx| act(cx, Backspace)).assert_steady("backspace at two cursors");
    cx.set_state("fn main() {\n    let value = otherˇ;\n}\n");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("_pasted".into()));
    Film::shoot(&mut cx, |cx| act(cx, Paste)).assert_steady("pasting the rest of a word");

    cx.set_state("fn main() {\n    let value = ˇother;\n}\n");
    Film::shoot(&mut cx, |cx| press(cx, "x")).assert_steady("a letter before the word");
    cx.set_state("fn main() {\n    let value = otherˇ;\n}\n");
    let film = Film::shoot(&mut cx, |cx| press(cx, "("));
    // The new pair is highlighted a frame later, there was nothing before it.
    let flickers = film.flickers();
    assert!(
        flickers
            .iter()
            .all(|flicker| flicker.contains(r#"Some("(")"#) || flicker.contains(r#"Some(")")"#)),
        "a bracket after the word: {flickers:?}"
    );
    let word_end = film.frames[0]
        .text
        .find(';')
        .expect("the text has a semicolon");
    let word_color = format!("{:?}", Some(Hsla::from(rgb(TOKEN_COLOR))));
    assert!(
        film.frames
            .iter()
            .skip(1)
            .all(|frame| !frame.characters[word_end].contains(&word_color)),
        "the color of the word doesn't spill over to the bracket"
    );
}

#[gpui::test]
async fn rejected_semantic_tokens_leave_the_colors_on_their_words(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            semantic_tokens_provider: Some(semantic_tokens_capability()),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;
    let reject = Arc::<AtomicBool>::default();
    answer_semantic_tokens(&mut cx, reject.clone());
    cx.set_state("ˇ\nfn main() {\n    let value = other;\n}\n");
    cx.executor().advance_clock(FILM_LENGTH);
    cx.run_until_parked();
    assert_words_have_the_token_color(&mut cx, "before the rejection");

    reject.store(true, Ordering::SeqCst);
    Film::shoot(&mut cx, |cx| act(cx, Newline)).assert_steady("a new line");
    assert_words_have_the_token_color(&mut cx, "after the rejection");

    let server_id = cx.lsp.server.server_id();
    Film::shoot(&mut cx, |cx| {
        let project = cx.update_editor(|editor, _, _| editor.project().cloned());
        project
            .expect("the editor has a project")
            .update(&mut cx.cx.cx, |_, cx| {
                cx.emit(project::Event::RefreshSemanticTokens { server_id })
            });
    })
    .assert_steady("a refresh that the server asked for and rejected");
    assert_words_have_the_token_color(&mut cx, "after the rejected refresh");
}

#[gpui::test]
async fn semantic_tokens_go_away_when_the_server_has_none(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            semantic_tokens_provider: Some(semantic_tokens_capability()),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;
    answer_semantic_tokens(&mut cx, Arc::default());
    cx.set_state("fn main() { otherˇ }");
    cx.executor().advance_clock(FILM_LENGTH);
    cx.run_until_parked();
    assert_words_have_the_token_color(&mut cx, "the server's tokens");

    cx.set_request_handler::<lsp::request::SemanticTokensFullRequest, _, _>(|_, _, _| async move {
        Ok(Some(tokens_for("")))
    });
    let film = Film::shoot(&mut cx, |cx| press(cx, "s"));
    let color = format!("{:?}", Some(Hsla::from(rgb(TOKEN_COLOR))));
    assert!(
        film.frames
            .last()
            .is_some_and(|frame| frame.characters.iter().all(|style| !style.contains(&color))),
        "no word keeps its old color"
    );
}

// With seed 76 the old colors were gone before the new ones were computed.
#[gpui::test(iterations = 5, seed = 76)]
async fn colored_brackets_keep_their_colors_while_typing(cx: &mut TestAppContext) {
    configure(cx, |settings| {
        settings.project.all_languages.defaults.colorize_brackets = Some(true);
    });
    let mut cx = EditorLspTestContext::new_rust(lsp::ServerCapabilities::default(), cx).await;
    cx.set_state(indoc! {"
        fn main() {
            let value = call((1, 2), [3, ˇ4]);
        }
    "});
    let film = Film::shoot(&mut cx, |cx| press(cx, "5"));
    let colored_brackets = cx.update_editor(|editor, _, cx| {
        editor
            .display_map
            .read(cx)
            .all_text_highlights()
            .filter(|(key, _)| matches!(key, HighlightKey::ColorizeBracket(_)))
            .map(|(_, highlights)| highlights.1.len())
            .sum::<usize>()
    });
    assert_eq!(colored_brackets, 10, "every bracket has a color");
    film.assert_steady("a digit");
    Film::shoot(&mut cx, |cx| act(cx, Backspace)).assert_steady("backspace");
    Film::shoot(&mut cx, |cx| {
        press(cx, "5");
        cx.update_editor(|editor, _, cx| editor.colorize_brackets(false, cx));
    })
    .assert_steady("scrolling while the brackets are computed");

    // A large file isn't parsed in time for the frame, so its brackets are computed later.
    singleton_buffer(&mut cx).update(&mut cx.cx.cx, |buffer, _| {
        buffer.set_sync_parse_timeout(None)
    });
    Film::shoot(&mut cx, |cx| press(cx, "6")).assert_steady("a digit in a large file");
    Film::shoot(&mut cx, |cx| act(cx, Backspace)).assert_steady("backspace in a large file");
}

#[gpui::test]
async fn the_active_indent_guide_stays_while_it_is_computed(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(lsp::ServerCapabilities::default(), cx).await;
    cx.set_state("\nfn main() {\n    let value = 1ˇ;\n    let other = 2;\n}\n");
    let guide = cx.update(|_, cx| {
        format!(
            "{:?}",
            gpui::solid_background(cx.theme().colors().editor_indent_guide_active)
        )
    });
    let shows_guide = |frame: &Frame| {
        frame
            .others
            .keys()
            .any(|element| matches!(element, Element::Shape(shape) if shape.contains(&guide)))
    };
    let film = Film::shoot(&mut cx, |cx| press(cx, "2"));
    assert!(shows_guide(&film.frames[0]), "the guide is shown");

    // On a busy computer the guide isn't computed in time for the frame.
    cx.executor().set_block_on_ticks(0..=0);
    let film = Film::shoot(&mut cx, |cx| act(cx, Backspace));
    film.assert_steady("deleting");
    assert!(
        film.frames.iter().all(shows_guide),
        "it stays in every frame"
    );
    Film::shoot(&mut cx, |cx| act(cx, MoveUp));
    let film = Film::shoot(&mut cx, |cx| act(cx, MoveUp));
    assert!(
        film.frames.last().is_some_and(|frame| !shows_guide(frame)),
        "it goes away when the cursor leaves the block"
    );
}

fn answer_inlay_hints(cx: &mut EditorLspTestContext, reject: Arc<AtomicBool>) {
    let buffer = singleton_buffer(cx);
    cx.set_request_handler::<lsp::request::InlayHintRequest, _, _>(move |_, _, cx| {
        let text = buffer.read_with(&cx, |buffer, _| buffer.text());
        let reject = reject.load(Ordering::SeqCst);
        async move {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            if reject {
                return Err(content_modified());
            }
            let hints = text
                .lines()
                .enumerate()
                .filter_map(|(row, line)| {
                    let column = line.find(" =")?;
                    Some(lsp::InlayHint {
                        position: lsp::Position::new(row as u32, column as u32),
                        label: lsp::InlayHintLabel::String(": i32".into()),
                        kind: Some(lsp::InlayHintKind::TYPE),
                        text_edits: None,
                        tooltip: None,
                        padding_left: None,
                        padding_right: None,
                        data: None,
                    })
                })
                .collect();
            Ok(Some(hints))
        }
    });
}

fn answer_code_lenses(cx: &mut EditorLspTestContext, reject: Arc<AtomicBool>) {
    let buffer = singleton_buffer(cx);
    cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, cx| {
        let text = buffer.read_with(&cx, |buffer, _| buffer.text());
        let reject = reject.load(Ordering::SeqCst);
        async move {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            if reject {
                return Err(content_modified());
            }
            let lenses = text
                .lines()
                .enumerate()
                .filter(|(_, line)| line.starts_with("fn "))
                .map(|(row, _)| lsp::CodeLens {
                    range: lsp::Range::new(
                        lsp::Position::new(row as u32, 3),
                        lsp::Position::new(row as u32, 7),
                    ),
                    command: Some(lsp::Command {
                        title: "3 references".to_owned(),
                        command: "lens_cmd".to_owned(),
                        arguments: None,
                    }),
                    data: None,
                })
                .collect();
            Ok(Some(lenses))
        }
    });
}

fn answer_document_colors(cx: &mut EditorLspTestContext, reject: Arc<AtomicBool>) {
    let buffer = singleton_buffer(cx);
    cx.set_request_handler::<lsp::request::DocumentColor, _, _>(move |_, _, cx| {
        let text = buffer.read_with(&cx, |buffer, _| buffer.text());
        let reject = reject.load(Ordering::SeqCst);
        async move {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            if reject {
                return Err(content_modified());
            }
            let colors = text
                .lines()
                .enumerate()
                .filter_map(|(row, line)| {
                    let column = line.find("teal")?;
                    Some(lsp::ColorInformation {
                        range: lsp::Range::new(
                            lsp::Position::new(row as u32, column as u32),
                            lsp::Position::new(row as u32, column as u32 + 4),
                        ),
                        color: lsp::Color {
                            red: 0.,
                            green: 0.5,
                            blue: 0.5,
                            alpha: 1.,
                        },
                    })
                })
                .collect();
            Ok(colors)
        }
    });
}

#[gpui::test]
async fn rejected_requests_keep_hints_code_vision_and_colors(cx: &mut TestAppContext) {
    configure(cx, |settings| {
        settings.editor.lsp_document_colors = Some(DocumentColorsRenderMode::Inlay);
    });
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            inlay_hint_provider: Some(lsp::OneOf::Left(true)),
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: None,
            }),
            color_provider: Some(lsp::ColorProviderCapability::Simple(true)),
            execute_command_provider: Some(lsp::ExecuteCommandOptions {
                commands: vec!["lens_cmd".to_string()],
                ..lsp::ExecuteCommandOptions::default()
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;
    let reject = Arc::<AtomicBool>::default();
    answer_inlay_hints(&mut cx, reject.clone());
    answer_code_lenses(&mut cx, reject.clone());
    answer_document_colors(&mut cx, reject.clone());
    let text = "fn main() {\n    let first = 1;\n    let second = teal;ˇ\n}\n";
    cx.set_state(text);

    let film = Film::shoot(&mut cx, |cx| press(cx, "a"));
    film.assert_steady("answered requests");
    let decorations = |frame: &Frame| {
        let code_vision = frame
            .others
            .iter()
            .filter(|(element, _)| matches!(element, Element::CodeVision(_)))
            .map(|(_, labels)| labels.clone())
            .collect::<Vec<_>>();
        (frame.inlays.clone(), code_vision)
    };
    let shown = film.frames.last().map(decorations);
    let (inlays, code_vision) = shown.clone().expect("the film has frames");
    assert_eq!(inlays.len(), 3, "two hints and a color: {inlays:?}");
    assert_eq!(code_vision, ["3 usages"]);

    reject.store(true, Ordering::SeqCst);
    let film = Film::shoot(&mut cx, |cx| press(cx, "b"));
    film.assert_steady("rejected requests");
    assert_eq!(film.frames.last().map(decorations), shown);

    reject.store(false, Ordering::SeqCst);
    let film = Film::shoot(&mut cx, |cx| press(cx, "c"));
    film.assert_steady("requests that are answered again");
    assert_eq!(
        film.frames.last().map(decorations),
        shown,
        "nothing is shown twice"
    );
}

#[gpui::test]
async fn the_code_action_icon_stays_while_actions_are_fetched_again(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            code_action_provider: Some(lsp::CodeActionProviderCapability::Simple(true)),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;
    let has_actions = Arc::new(AtomicBool::new(true));
    cx.set_request_handler::<lsp::request::CodeActionRequest, _, _>({
        let has_actions = has_actions.clone();
        move |_, _, cx| {
            let has_actions = has_actions.load(Ordering::SeqCst);
            async move {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let action = lsp::CodeAction {
                    title: "Extract into variable".into(),
                    edit: Some(lsp::WorkspaceEdit::default()),
                    ..lsp::CodeAction::default()
                };
                Ok(Some(if has_actions {
                    vec![lsp::CodeActionOrCommand::CodeAction(action)]
                } else {
                    Vec::new()
                }))
            }
        }
    });
    cx.set_state("fn main() {\n    let first = ˇ1;\n    let second = 2;\n}\n");

    let film = Film::shoot(&mut cx, |cx| press(cx, "3"));
    film.assert_steady("typing");
    let icon = Element::Named("ICON-BoltFilled");
    assert!(
        film.frames[0].others.contains_key(&icon),
        "the icon is shown"
    );
    Film::shoot(&mut cx, |cx| act(cx, MoveLeft)).assert_steady("moving the cursor");
    Film::shoot(&mut cx, |cx| act(cx, Backspace)).assert_steady("deleting");

    has_actions.store(false, Ordering::SeqCst);
    let film = Film::shoot(&mut cx, |cx| act(cx, MoveRight));
    film.assert_steady("no more actions");
    assert!(
        !film
            .frames
            .last()
            .is_some_and(|frame| frame.others.contains_key(&icon)),
        "the icon goes away once the server has no actions"
    );

    has_actions.store(true, Ordering::SeqCst);
    Film::shoot(&mut cx, |cx| act(cx, MoveLeft));
    let film = Film::shoot(&mut cx, |cx| act(cx, MoveDown));
    assert!(
        !film.frames[1].others.contains_key(&icon),
        "the actions of one line are not offered on another"
    );
}

#[gpui::test]
async fn completion_documentation_stays_while_typing(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            completion_provider: Some(lsp::CompletionOptions {
                resolve_provider: Some(true),
                ..lsp::CompletionOptions::default()
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;
    cx.set_request_handler::<lsp::request::Completion, _, _>(|_, _, cx| async move {
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        Ok(Some(lsp::CompletionResponse::List(lsp::CompletionList {
            is_incomplete: true,
            items: vec![lsp::CompletionItem {
                label: "first_value".into(),
                ..lsp::CompletionItem::default()
            }],
            ..lsp::CompletionList::default()
        })))
    });
    cx.lsp
        .set_request_handler::<lsp::request::ResolveCompletionItem, _, _>(|item, cx| async move {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            Ok(lsp::CompletionItem {
                documentation: Some(lsp::Documentation::String(
                    "The first line.\nThe second line.".into(),
                )),
                ..item
            })
        });
    cx.set_state("fn main() { ˇ }");
    Film::shoot(&mut cx, |cx| press(cx, "f"));

    let film = Film::shoot(&mut cx, |cx| press(cx, "i"));
    let documentation = Element::Named("completion_documentation");
    assert!(
        film.frames[0].others.contains_key(&documentation),
        "the documentation is shown"
    );
    film.assert_steady("typing with an open menu");
}

#[gpui::test]
async fn a_file_is_highlighted_in_its_first_frame(cx: &mut TestAppContext) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(lsp::ServerCapabilities::default(), cx).await;
    let project = cx
        .update_editor(|editor, _, _| editor.project().cloned())
        .expect("the editor has a project");
    let buffer = cx.update(|_, cx| {
        cx.new(|cx| {
            let mut buffer = Buffer::local("fn main() { let value = \"text\"; }", cx);
            buffer.set_sync_parse_timeout(None);
            buffer.set_language(Some(rust_lang()), cx);
            buffer.set_sync_parse_timeout(Some(Duration::from_secs(10)));
            buffer
        })
    });
    cx.executor().set_block_on_ticks(1000..=1000);
    let first_frame = cx.update(|window, cx| {
        assert!(
            buffer.read(cx).parsing_idle().now_or_never().is_none(),
            "the file is still being parsed when it is opened"
        );
        let editor = cx.new(|cx| {
            <Editor as workspace::ProjectItem>::for_project_item(
                project.clone(),
                None,
                buffer.clone(),
                window,
                cx,
            )
        });
        editor.update(cx, |editor, cx| syntax_ids(editor, window, cx))
    });
    cx.run_until_parked();
    let settled = cx.update(|window, cx| {
        let editor = cx.new(|cx| {
            build_editor_with_project(
                project.clone(),
                cx.new(|cx| multi_buffer::MultiBuffer::singleton(buffer.clone(), cx)),
                window,
                cx,
            )
        });
        editor.update(cx, |editor, cx| syntax_ids(editor, window, cx))
    });
    assert!(!settled.is_empty(), "the file has syntax");
    assert_eq!(first_frame, settled);
}

#[gpui::test(iterations = 5)]
async fn a_new_line_has_its_indentation_in_the_first_frame_of_a_large_file(
    cx: &mut TestAppContext,
) {
    configure(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(lsp::ServerCapabilities::default(), cx).await;
    // A large file isn't parsed within the millisecond that typing waits for.
    singleton_buffer(&mut cx).update(&mut cx.cx.cx, |buffer, _| {
        buffer.set_sync_parse_timeout(None)
    });
    cx.set_state("fn main() {\n    if true {ˇ\n    }\n}\n");
    let film = Film::shoot(&mut cx, |cx| act(cx, Newline));
    film.assert_steady("a new line");
    cx.assert_editor_state("fn main() {\n    if true {\n        ˇ\n    }\n}\n");
}

/// The syntax nodes in the first line, as the highlighter sees them.
fn syntax_ids(
    editor: &mut Editor,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<Editor>,
) -> Vec<String> {
    let snapshot = editor.snapshot(window, cx);
    let buffer = snapshot
        .buffer_snapshot()
        .as_singleton()
        .expect("the editor shows one file");
    buffer
        .syntax_layers()
        .map(|layer| layer.node().to_sexp())
        .collect()
}

#[gpui::test(iterations = 5)]
async fn everyday_keys_do_not_flicker(cx: &mut TestAppContext) {
    configure(cx, |settings| {
        settings.project.all_languages.defaults.colorize_brackets = Some(true);
    });
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            semantic_tokens_provider: Some(semantic_tokens_capability()),
            inlay_hint_provider: Some(lsp::OneOf::Left(true)),
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: None,
            }),
            document_highlight_provider: Some(lsp::OneOf::Left(true)),
            document_formatting_provider: Some(lsp::OneOf::Left(true)),
            execute_command_provider: Some(lsp::ExecuteCommandOptions {
                commands: vec!["lens_cmd".to_string()],
                ..lsp::ExecuteCommandOptions::default()
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;
    answer_semantic_tokens(&mut cx, Arc::default());
    answer_inlay_hints(&mut cx, Arc::default());
    answer_code_lenses(&mut cx, Arc::default());
    let buffer = singleton_buffer(&mut cx);
    cx.set_request_handler::<lsp::request::DocumentHighlightRequest, _, _>(move |_, params, cx| {
        let text = buffer.read_with(&cx, |buffer, _| buffer.text());
        async move {
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
            let position = params.text_document_position_params.position;
            let line_start = text
                .split_inclusive('\n')
                .take(position.line as usize)
                .map(str::len)
                .sum::<usize>();
            let offset = line_start + position.character as usize;
            let all_words = words(&text);
            let current = all_words
                .iter()
                .find(|word| word.start <= offset && offset <= word.end)
                .map(|word| &text[word.clone()]);
            let highlights = all_words
                .iter()
                .filter(|word| Some(&text[(*word).clone()]) == current)
                .map(|word| {
                    let position = |offset: usize| {
                        let before = &text[..offset];
                        lsp::Position::new(
                            before.matches('\n').count() as u32,
                            (offset - before.rfind('\n').map_or(0, |newline| newline + 1)) as u32,
                        )
                    };
                    lsp::DocumentHighlight {
                        range: lsp::Range::new(position(word.start), position(word.end)),
                        kind: Some(lsp::DocumentHighlightKind::READ),
                    }
                })
                .collect();
            Ok(Some(highlights))
        }
    });
    let buffer = singleton_buffer(&mut cx);
    cx.set_request_handler::<lsp::request::Formatting, _, _>(move |_, _, cx| {
        let is_formatted =
            buffer.read_with(&cx, |buffer, _| buffer.text().starts_with("fn main ()"));
        async move {
            cx.background_executor()
                .timer(Duration::from_millis(70))
                .await;
            Ok((!is_formatted).then(|| {
                vec![lsp::TextEdit {
                    range: lsp::Range::new(lsp::Position::new(0, 7), lsp::Position::new(0, 7)),
                    new_text: " ".into(),
                }]
            }))
        }
    });
    cx.set_head_text("fn main() {\n}\n");
    cx.executor().set_block_on_ticks(0..=0);
    cx.set_state(indoc! {"
        fn main() {
            let first = call((1, 2), [3, 4]);
            let second = firsˇt;
            print(first, second);
        }

        fn call(pair: (i32, i32), list: [i32; 2]) {
            print(pair, list);
        }
    "});

    Film::shoot(&mut cx, |cx| act(cx, MoveRight)).assert_steady("right");
    assert_words_have_the_token_color(&mut cx, "the server's tokens");
    Film::shoot(&mut cx, |cx| press(cx, "s")).assert_steady("a letter");
    Film::shoot(&mut cx, |cx| act(cx, Backspace)).assert_steady("backspace");
    Film::shoot(&mut cx, |cx| act(cx, SelectRight)).assert_steady("selecting");
    Film::shoot(&mut cx, |cx| act(cx, MoveUp)).assert_steady("up");
    Film::shoot(&mut cx, |cx| act(cx, MoveDown)).assert_steady("down");
    Film::shoot(&mut cx, |cx| save(cx, false)).assert_steady("autosave");
    Film::shoot(&mut cx, |cx| act(cx, MoveLeft)).assert_steady("left");
    Film::shoot(&mut cx, |cx| press(cx, "z")).assert_steady("typing after the autosave");
    Film::shoot(&mut cx, |cx| save(cx, true)).assert_steady("autosave with formatting");
    // Off the word, whose occurrences would move with the new line and then go away.
    Film::shoot(&mut cx, |cx| act(cx, MoveRight)).assert_steady("right to the end");
    // The editor waits up to 300 ms for the indentation, which even a busy computer manages.
    cx.executor().set_block_on_ticks(1000..=1000);
    Film::shoot(&mut cx, |cx| act(cx, Newline)).assert_steady("a new line");
    Film::shoot(&mut cx, |cx| act(cx, Undo)).assert_steady("undo");
}

fn save(cx: &mut EditorLspTestContext, format: bool) {
    cx.update_editor(|editor, window, cx| {
        let project = editor.project().cloned().expect("the editor has a project");
        workspace::Item::save(
            editor,
            workspace::item::SaveOptions {
                format,
                force_format: false,
                autosave: true,
            },
            project,
            window,
            cx,
        )
        .detach_and_log_err(cx);
    })
}
