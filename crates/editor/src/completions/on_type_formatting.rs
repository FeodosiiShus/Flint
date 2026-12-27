use super::*;

impl Editor {
    pub(crate) fn trigger_on_type_formatting(
        &self,
        input: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        if input.chars().count() != 1 {
            return None;
        }

        let project = self.project()?;
        let position = self.selections.newest_anchor().head();
        let (buffer, buffer_position) = self
            .buffer
            .read(cx)
            .text_anchor_for_position(position, cx)?;

        let settings = LanguageSettings::for_buffer_at(&buffer.read(cx), buffer_position, cx);
        if !settings.use_on_type_format {
            return None;
        }

        // OnTypeFormatting returns a list of edits, no need to pass them between Zed instances,
        // hence we do LSP request & edit on host side only — add formats to host's history.
        let push_to_lsp_host_history = true;
        // If this is not the host, append its history with new edits.
        let push_to_client_history = project.read(cx).is_via_collab();

        let on_type_formatting = project.update(cx, |project, cx| {
            project.on_type_format(
                buffer.clone(),
                buffer_position,
                input,
                push_to_lsp_host_history,
                cx,
            )
        })?;

        // Cursors are right-biased, so an edit inserting text at one drags it along. Pin a
        // left-biased copy, keyed by the current anchor so cursors the user moves are skipped.
        let snapshot = self.buffer.read(cx).snapshot(cx);
        let cursors_to_pin = self
            .selections
            .disjoint_anchors()
            .iter()
            .filter(|selection| selection.start == selection.end)
            .map(|selection| (selection.head(), snapshot.anchor_before(selection.head())))
            .collect::<HashMap<_, _>>();

        Some(cx.spawn_in(window, async move |editor, cx| {
            // The edit that asked for formatting, so that one undo reverts both.
            let trigger = buffer.update(cx, |buffer, _| {
                buffer.peek_undo_stack().map(|entry| entry.transaction_id())
            });
            if let Some(transaction) = on_type_formatting.await? {
                let (formatted_buffer_id, formatted_ranges) = buffer.update(cx, |buffer, _| {
                    let formatted_ranges = buffer
                        .edited_ranges_for_transaction::<usize>(&transaction)
                        .collect::<Vec<_>>();
                    let formatting = transaction.id;
                    if push_to_client_history {
                        buffer.push_transaction(transaction, Instant::now());
                        buffer.finalize_last_transaction();
                    }
                    if let Some(trigger) = trigger.filter(|trigger| *trigger != formatting) {
                        buffer.merge_transactions(formatting, trigger);
                    }
                    (buffer.remote_id(), formatted_ranges)
                });
                editor.update_in(cx, |editor, window, cx| {
                    let snapshot = editor.buffer.read(cx).snapshot(cx);
                    let pinned_cursor = |selection: &Selection<Anchor>| {
                        if selection.start != selection.end {
                            return None;
                        }
                        let head = selection.head();
                        let &cursor = cursors_to_pin.get(&head)?;
                        let (buffer_cursor, cursor_snapshot) =
                            snapshot.anchor_to_buffer_anchor(cursor)?;
                        let (buffer_head, head_snapshot) =
                            snapshot.anchor_to_buffer_anchor(head)?;
                        if cursor_snapshot.remote_id() != formatted_buffer_id
                            || head_snapshot.remote_id() != formatted_buffer_id
                        {
                            return None;
                        }
                        let cursor_offset = buffer_cursor.to_offset(cursor_snapshot);
                        let head_offset = buffer_head.to_offset(head_snapshot);
                        if cursor_offset == head_offset {
                            return None;
                        }
                        // A gap in the formatter's edits means something else, such as a user edit
                        // while the request was in flight, moved the cursor.
                        let mut formatted_end = cursor_offset;
                        for range in &formatted_ranges {
                            if range.end <= formatted_end {
                                continue;
                            }
                            if range.start > formatted_end || range.end > head_offset {
                                break;
                            }
                            formatted_end = range.end;
                        }
                        (formatted_end == head_offset).then_some(cursor)
                    };

                    let mut restored_any_cursor = false;
                    let pinned = editor
                        .selections
                        .disjoint_anchors()
                        .iter()
                        .map(|selection| match pinned_cursor(selection) {
                            Some(cursor) => {
                                restored_any_cursor = true;
                                Selection {
                                    start: cursor,
                                    end: cursor,
                                    goal: SelectionGoal::None,
                                    ..*selection
                                }
                            }
                            None => *selection,
                        })
                        .collect();
                    if restored_any_cursor {
                        editor.change_selections(SelectionEffects::no_scroll(), window, cx, |s| {
                            s.select_anchors(pinned)
                        });
                    }
                    editor.refresh_document_highlights(cx);
                })?;
            }
            Ok(())
        }))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        actions::{Newline, Undo},
        editor_tests::init_test,
        test::editor_lsp_test_context::EditorLspTestContext,
    };
    use futures::StreamExt as _;
    use gpui::TestAppContext;
    use std::time::Duration;

    #[gpui::test]
    async fn test_one_undo_reverts_newline_and_on_type_formatting(cx: &mut TestAppContext) {
        init_test(cx, |_| {});

        let mut cx = EditorLspTestContext::new_rust(
            lsp::ServerCapabilities {
                document_on_type_formatting_provider: Some(lsp::DocumentOnTypeFormattingOptions {
                    first_trigger_character: "\n".to_string(),
                    more_trigger_character: None,
                }),
                ..Default::default()
            },
            cx,
        )
        .await;

        cx.set_state("let second = «skydiveˇ»(3);\n");
        cx.update_buffer(|buffer, _| {
            buffer.finalize_last_transaction();
        });
        // Test buffers group nothing by default. In the app the indentation of the new line
        // belongs to the same undo step as Enter.
        cx.update_editor(|editor, _, cx| {
            editor.buffer.update(cx, |buffer, cx| {
                buffer.set_group_interval(Duration::from_secs(60), cx)
            });
        });
        // The formatter trims the space that Enter left at the end of the first line.
        let mut request =
            cx.set_request_handler::<lsp::request::OnTypeFormatting, _, _>(|_, _, _| async move {
                Ok(Some(vec![lsp::TextEdit {
                    range: lsp::Range::new(lsp::Position::new(0, 12), lsp::Position::new(0, 13)),
                    new_text: String::new(),
                }]))
            });

        cx.dispatch_action(Newline);
        assert!(request.next().await.is_some());
        cx.run_until_parked();
        assert!(
            cx.buffer_text().starts_with("let second =\n"),
            "the formatting was applied: {:?}",
            cx.buffer_text()
        );

        cx.dispatch_action(Undo);
        cx.assert_editor_state("let second = «skydiveˇ»(3);\n");
    }
}
