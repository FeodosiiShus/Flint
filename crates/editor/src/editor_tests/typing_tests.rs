use futures::FutureExt as _;
use gpui::ClipboardItem;
use pretty_assertions::{assert_eq, assert_ne};
use rand::{Rng as _, rngs::StdRng};

use super::*;

fn completion_capabilities() -> lsp::ServerCapabilities {
    lsp::ServerCapabilities {
        completion_provider: Some(lsp::CompletionOptions {
            resolve_provider: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn insert_import_edit() -> lsp::TextEdit {
    lsp::TextEdit {
        range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 0)),
        new_text: "use a::Vec;\n".to_string(),
    }
}

#[gpui::test]
async fn test_late_completions_stay_hidden_after_the_cursor_leaves(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(completion_capabilities(), cx).await;

    let respond_after = |cx: &mut EditorLspTestContext| {
        let (respond, response_allowed) = oneshot::channel::<()>();
        let response_allowed = response_allowed.shared();
        cx.set_request_handler::<lsp::request::Completion, _, _>(move |_, params, _| {
            let response_allowed = response_allowed.clone();
            async move {
                response_allowed.await.ok();
                let end = params.text_document_position.position;
                Ok(Some(lsp::CompletionResponse::Array(vec![
                    lsp::CompletionItem {
                        label: "print".into(),
                        text_edit: Some(lsp::CompletionTextEdit::Edit(lsp::TextEdit {
                            range: lsp::Range::new(lsp::Position::new(end.line, 0), end),
                            new_text: "print".into(),
                        })),
                        ..Default::default()
                    },
                ])))
            }
        });
        respond
    };

    let respond = respond_after(&mut cx);
    cx.set_state("one\nˇ\ntwo\n");
    cx.simulate_input("pr");
    cx.dispatch_action(Newline);
    cx.assert_editor_state("one\npr\nˇ\ntwo\n");
    respond.send(()).unwrap();
    cx.run_until_parked();
    cx.dispatch_action(ConfirmCompletion::default());
    cx.assert_editor_state("one\npr\nˇ\ntwo\n");
    cx.update_editor(|editor, _, _| assert!(!editor.context_menu_visible()));

    let respond = respond_after(&mut cx);
    cx.set_state("one\nˇ\ntwo\n");
    cx.simulate_input("pr");
    cx.dispatch_action(MoveDown);
    cx.assert_editor_state("one\npr\ntwˇo\n");
    respond.send(()).unwrap();
    cx.run_until_parked();
    cx.dispatch_action(ConfirmCompletion::default());
    cx.assert_editor_state("one\npr\ntwˇo\n");

    let respond = respond_after(&mut cx);
    // The range of the answer covers other text once the word is deleted.
    cx.set_state("one\nˇ rest\ntwo\n");
    cx.simulate_input("pr");
    cx.dispatch_action(Backspace);
    cx.dispatch_action(Backspace);
    respond.send(()).unwrap();
    cx.run_until_parked();
    cx.dispatch_action(ConfirmCompletion::default());
    cx.assert_editor_state("one\nˇ rest\ntwo\n");

    // The same late answer is still offered to a cursor that waited for it.
    let respond = respond_after(&mut cx);
    cx.set_state("one\nˇ\ntwo\n");
    cx.simulate_input("pr");
    respond.send(()).unwrap();
    cx.run_until_parked();
    cx.dispatch_action(ConfirmCompletion::default());
    cx.assert_editor_state("one\nprintˇ\ntwo\n");
}

#[gpui::test]
async fn test_undoing_a_completion_before_its_import_arrives(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(completion_capabilities(), cx).await;

    cx.set_request_handler::<lsp::request::Completion, _, _>(move |_, params, _| async move {
        let end = params.text_document_position.position;
        let start = lsp::Position::new(end.line, end.character - 1);
        Ok(Some(lsp::CompletionResponse::Array(vec![
            lsp::CompletionItem {
                label: "Vec".into(),
                text_edit: Some(lsp::CompletionTextEdit::Edit(lsp::TextEdit {
                    range: lsp::Range::new(start, end),
                    new_text: "Vec".into(),
                })),
                ..Default::default()
            },
        ])))
    });
    let resolve_after = |cx: &mut EditorLspTestContext| {
        let (resolve, resolve_allowed) = oneshot::channel::<()>();
        let resolve_allowed = resolve_allowed.shared();
        cx.set_request_handler::<lsp::request::ResolveCompletionItem, _, _>(
            move |_, mut item, _| {
                let resolve_allowed = resolve_allowed.clone();
                async move {
                    resolve_allowed.await.ok();
                    item.additional_text_edits = Some(vec![insert_import_edit()]);
                    Ok(item)
                }
            },
        );
        resolve
    };

    let resolve = resolve_after(&mut cx);
    cx.set_state("fn main() { ˇ }\n");
    cx.simulate_input("V");
    cx.dispatch_action(ConfirmCompletion::default());
    cx.assert_editor_state("fn main() { Vecˇ }\n");
    cx.dispatch_action(Undo);
    cx.assert_editor_state("fn main() { Vˇ }\n");
    resolve.send(()).unwrap();
    cx.run_until_parked();
    cx.assert_editor_state("fn main() { Vˇ }\n");
    cx.dispatch_action(Redo);
    cx.assert_editor_state("fn main() { Vecˇ }\n");

    let resolve = resolve_after(&mut cx);
    cx.set_state("fn main() { ˇ }\n");
    cx.simulate_input("V");
    cx.dispatch_action(ConfirmCompletion::default());
    cx.simulate_input("!");
    resolve.send(()).unwrap();
    cx.run_until_parked();
    cx.assert_editor_state("use a::Vec;\nfn main() { Vec!ˇ }\n");
    cx.dispatch_action(Undo);
    cx.assert_editor_state("use a::Vec;\nfn main() { Vecˇ }\n");
    cx.dispatch_action(Undo);
    cx.assert_editor_state("fn main() { Vˇ }\n");
    cx.dispatch_action(Redo);
    cx.assert_editor_state("use a::Vec;\nfn main() { Vecˇ }\n");
}

#[gpui::test]
async fn test_newline_with_cursors_inside_and_outside_a_comment(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;
    let language = Arc::new(
        Language::new(
            LanguageConfig {
                documentation_comment: Some(language::BlockCommentConfig {
                    start: "/**".into(),
                    end: "*/".into(),
                    prefix: "* ".into(),
                    tab_size: 1,
                }),
                ..LanguageConfig::default()
            },
            Some(tree_sitter_rust::LANGUAGE.into()),
        )
        .with_override_query("[(line_comment)(block_comment)] @comment.inclusive")
        .unwrap(),
    );
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(language), cx));

    cx.set_state(indoc! {"
        /** firstˇ
         */
        fn main() { one();ˇtwo(); }
    "});
    cx.dispatch_action(Newline);
    cx.assert_editor_state(indoc! {"
        /** first
         * ˇ
         */
        fn main() { one();
        ˇtwo(); }
    "});
    cx.dispatch_action(Undo);
    cx.assert_editor_state(indoc! {"
        /** firstˇ
         */
        fn main() { one();ˇtwo(); }
    "});
}

#[gpui::test]
async fn test_newline_with_cursors_on_an_empty_and_a_filled_list_item(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;
    let language = languages::language("markdown", tree_sitter_md::LANGUAGE.into());
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(language), cx));

    cx.set_state(indoc! {"
        - a
            - ˇ
        - bravoˇ
        - charlie delta
    "});
    cx.dispatch_action(Newline);
    cx.assert_editor_state(indoc! {"
        - a
        - ˇ
        - bravo
        - ˇ
        - charlie delta
    "});
}

#[gpui::test]
async fn test_newline_in_comments_with_wide_characters(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;
    let language = Arc::new(
        Language::new(
            LanguageConfig {
                line_comments: vec!["// ".into()],
                documentation_comment: Some(language::BlockCommentConfig {
                    start: "/**".into(),
                    end: "*/".into(),
                    prefix: "* ".into(),
                    tab_size: 1,
                }),
                ..LanguageConfig::default()
            },
            Some(tree_sitter_rust::LANGUAGE.into()),
        )
        .with_override_query("[(line_comment)(block_comment)] @comment.inclusive")
        .unwrap(),
    );
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(language), cx));

    for text in ["hello", "Привет", "Привіт 😀", "日本語"] {
        cx.set_state(&format!("/** {text}ˇ */\n"));
        cx.dispatch_action(Newline);
        cx.assert_editor_state(&format!("/** {text}\n * ˇ\n */\n"));

        cx.set_state(&format!("/** {text} */ˇ\n"));
        cx.dispatch_action(Newline);
        cx.assert_editor_state(&format!("/** {text} */\nˇ\n"));

        cx.set_state(&format!("// %% {text}ˇ{text}\n"));
        cx.dispatch_action(Newline);
        cx.assert_editor_state(&format!("// %% {text}\n// ˇ{text}\n"));
    }
}

#[gpui::test]
async fn test_several_cursors_in_one_line_copy_it_once(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    cx.set_state("oˇnˇe\ntwˇo\nthree\n");
    cx.dispatch_action(Copy);
    cx.set_state("ˇ");
    cx.dispatch_action(Paste);
    cx.assert_editor_state("one\ntwo\nˇ");

    cx.set_state("oˇnˇe\ntwˇo\nthree\n");
    cx.dispatch_action(Cut);
    cx.assert_editor_state("ˇthree\n");
    cx.dispatch_action(Paste);
    cx.assert_editor_state("one\ntwo\nˇthree\n");
}

#[gpui::test]
async fn test_pasting_windows_lines_into_several_cursors(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    cx.write_to_clipboard(ClipboardItem::new_string("one\r\ntwo".into()));
    cx.set_state("a = ˇ;\nb = ˇ;\n");
    cx.dispatch_action(Paste);
    cx.assert_editor_state("a = oneˇ;\nb = twoˇ;\n");
}

#[gpui::test]
async fn test_typing_in_a_tag_whose_closing_tag_changed_outside(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    for (outside_edit, expected) in [
        (
            Some((Point::new(1, 0)..Point::new(2, 0), "")),
            "<divxˇ>\nunrelated text\n",
        ),
        (
            Some((Point::new(1, 2)..Point::new(1, 5), "p")),
            "<divxˇ>\n</p>\nunrelated text\n",
        ),
        (None, "<divxˇ>\n</divx>\nunrelated text\n"),
    ] {
        cx.set_state("<divˇ>\n</div>\nunrelated text\n");
        cx.update_editor(|editor, _, cx| {
            set_linked_edit_ranges(
                (Point::new(0, 1), Point::new(0, 4)),
                (Point::new(1, 2), Point::new(1, 5)),
                editor,
                cx,
            );
        });
        cx.update_buffer(|buffer, cx| {
            buffer.edit(outside_edit, None, cx);
        });
        cx.simulate_input("x");
        cx.assert_editor_state(expected);
    }
}

#[gpui::test]
async fn test_typing_while_the_server_formats_the_previous_character(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            document_on_type_formatting_provider: Some(lsp::DocumentOnTypeFormattingOptions {
                first_trigger_character: "=".to_string(),
                more_trigger_character: None,
            }),
            ..Default::default()
        },
        cx,
    )
    .await;

    let (respond, response_allowed) = oneshot::channel::<()>();
    let response_allowed = response_allowed.shared();
    cx.set_request_handler::<lsp::request::OnTypeFormatting, _, _>(move |_, params, _| {
        let response_allowed = response_allowed.clone();
        async move {
            response_allowed.await.ok();
            let end_of_line = params.text_document_position.position;
            Ok(Some(vec![lsp::TextEdit {
                range: lsp::Range::new(end_of_line, end_of_line),
                new_text: ";".into(),
            }]))
        }
    });

    cx.set_state("let x ˇ\n");
    cx.simulate_input("=");
    cx.simulate_input("1");
    respond.send(()).unwrap();
    cx.run_until_parked();
    cx.assert_editor_state("let x =1ˇ\n");

    // An answer that arrives in time is applied.
    cx.set_state("let x ˇ\n");
    cx.simulate_input("=");
    cx.assert_editor_state("let x =ˇ;\n");
}

#[gpui::test(iterations = 10)]
async fn test_undo_restores_every_text_typed_and_completed(
    cx: &mut TestAppContext,
    mut rng: StdRng,
) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(completion_capabilities(), cx).await;
    cx.set_request_handler::<lsp::request::Completion, _, _>(move |_, _, _| async move {
        Ok(Some(lsp::CompletionResponse::Array(
            ["print_line", "call($1, ${2:second})$0"]
                .into_iter()
                .map(|text| lsp::CompletionItem {
                    label: text.into(),
                    insert_text: Some(text.into()),
                    insert_text_format: text
                        .contains('$')
                        .then_some(lsp::InsertTextFormat::SNIPPET),
                    ..Default::default()
                })
                .collect(),
        )))
    });
    cx.set_request_handler::<lsp::request::ResolveCompletionItem, _, _>(
        move |_, mut item, _| async move {
            item.additional_text_edits = Some(vec![insert_import_edit()]);
            Ok(item)
        },
    );

    // One step is one undo entry, however slow the machine that runs the test is.
    cx.update_buffer(|buffer, _| buffer.set_group_interval(Duration::from_secs(3600)));
    cx.set_state("fn main() {\n    let añ = \"日本\";\n\tif true { ˇ }\n}\n");
    cx.update_editor(|editor, _, cx| editor.finalize_last_transaction(cx));

    let mut undo_texts = Vec::new();
    let mut redo_texts = Vec::new();
    let mut completions_accepted = 0;
    for step in 0..40 {
        let text_before = cx.buffer_text();
        match rng.random_range(0..10) {
            0 | 1 => {
                let mut offsets = Vec::new();
                for _ in 0..rng.random_range(1..=3) {
                    offsets.push(cx.buffer(|buffer, _| {
                        buffer.clip_offset(rng.random_range(0..=buffer.len()), Bias::Left)
                    }));
                }
                offsets.sort_unstable();
                offsets.dedup();
                cx.update_editor(|editor, window, cx| {
                    editor.change_selections(Default::default(), window, cx, |selections| {
                        selections.select_ranges(
                            offsets
                                .into_iter()
                                .map(|offset| MultiBufferOffset(offset)..MultiBufferOffset(offset)),
                        )
                    })
                });
            }
            2 | 3 => {
                let input = ["a", "p", "(", ")", "{", "\"", "é", " "];
                cx.simulate_input(input[rng.random_range(0..input.len())]);
            }
            4 => cx.dispatch_action(Newline),
            5 => cx.dispatch_action(Backspace),
            6 => {
                cx.write_to_clipboard(ClipboardItem::new_string(format!("{step}\r\n\t日{step}")));
                cx.dispatch_action(Paste);
            }
            7 => {
                cx.dispatch_action(ShowCompletions);
                if cx.editor(|editor, _, _| editor.context_menu_visible()) {
                    completions_accepted += 1;
                    cx.dispatch_action(ConfirmCompletion::default());
                }
            }
            8 => {
                if let Some(expected) = undo_texts.pop() {
                    cx.dispatch_action(Undo);
                    assert_eq!(cx.buffer_text(), expected, "undo at step {step}");
                    redo_texts.push(text_before);
                }
                continue;
            }
            _ => {
                if let Some(expected) = redo_texts.pop() {
                    cx.dispatch_action(Redo);
                    assert_eq!(cx.buffer_text(), expected, "redo at step {step}");
                    undo_texts.push(text_before);
                }
                continue;
            }
        }
        cx.run_until_parked();
        cx.update_editor(|editor, _, cx| editor.finalize_last_transaction(cx));
        if cx.buffer_text() != text_before {
            undo_texts.push(text_before);
            redo_texts.clear();
        }
    }
    // Every seed must accept at least one completion, whatever the steps above picked.
    if completions_accepted == 0 {
        let text_before = cx.buffer_text();
        cx.update_editor(|editor, window, cx| {
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([MultiBufferOffset(0)..MultiBufferOffset(0)])
            })
        });
        cx.dispatch_action(ShowCompletions);
        cx.dispatch_action(ConfirmCompletion::default());
        assert_ne!(cx.buffer_text(), text_before);
        undo_texts.push(text_before);
    }

    let final_text = cx.buffer_text();
    let undo_count = undo_texts.len();
    while let Some(expected) = undo_texts.pop() {
        cx.dispatch_action(Undo);
        assert_eq!(cx.buffer_text(), expected);
    }
    for _ in 0..undo_count {
        cx.dispatch_action(Redo);
    }
    assert_eq!(cx.buffer_text(), final_text);
}

#[gpui::test]
async fn test_newline_in_git_commit_message_does_not_extend_hash_lines(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.tab_size = NonZeroU32::new(4)
    });
    // The shipped defaults carry the per-language Git Commit settings; the test
    // store above strips the `languages` section, so restore the real defaults
    // the way the app loads them.
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store
                .set_default_settings(&settings::default_settings(), cx)
                .expect("the shipped settings parse");
        });
    });

    // The languages the commit editor gets, for a message of its own and for
    // one from a template or Git: name and line comment from
    // crates/grammars/src/gitcommit/config.toml and
    // crates/grammars/src/gitcommit-message/config.toml.
    let mut cx = EditorTestContext::new(cx).await;
    for name in ["Git Commit", "Git Commit Message"] {
        let language = Arc::new(Language::new(
            LanguageConfig {
                name: name.into(),
                line_comments: vec!["# ".into()],
                ..LanguageConfig::default()
            },
            None,
        ));
        cx.update_buffer(|buffer, cx| buffer.set_language(Some(language), cx));
        cx.set_state(indoc! {"
            # this line starts with a hashˇ
        "});

        cx.update_editor(|e, window, cx| e.newline(&Newline, window, cx));
        cx.assert_editor_state(indoc! {"
            # this line starts with a hash
            ˇ
        "});
    }
}
