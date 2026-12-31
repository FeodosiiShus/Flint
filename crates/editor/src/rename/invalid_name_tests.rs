use std::sync::Arc;

use futures::StreamExt;
use gpui::TestAppContext;
use workspace::notifications::simple_message_notification::MessageNotification;

use crate::{
    Cancel, ConfirmRename, Rename, SelectAll, editor_tests::init_test,
    test::editor_lsp_test_context::EditorLspTestContext,
};

fn rename_capabilities() -> lsp::ServerCapabilities {
    lsp::ServerCapabilities {
        rename_provider: Some(lsp::OneOf::Right(lsp::RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        ..Default::default()
    }
}

#[gpui::test]
async fn test_invalid_rename_keeps_the_field_open(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_typescript(rename_capabilities(), cx).await;

    let before = "class Counter {\n  value = 0;\n\n  increase(step: number): number {\n    this.value += step;\n    return this.value;\n  }\n}\n";
    cx.set_state(
        "class Counter {\n  value = 0;\n\n  increase(«stepˇ»: number): number {\n    this.value += step;\n    return this.value;\n  }\n}\n",
    );

    let sent_names = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let mut rename_handler = cx.set_request_handler::<lsp::request::Rename, _, _>({
        let sent_names = sent_names.clone();
        move |_, params, _| {
            sent_names
                .lock()
                .expect("rename handler lock")
                .push(params.new_name);
            async { Ok(None) }
        }
    });
    let mut prepare_rename_handler = cx
        .set_request_handler::<lsp::request::PrepareRenameRequest, _, _>(
            move |_, _, _| async move {
                Ok(Some(lsp::PrepareRenameResponse::Range(lsp::Range {
                    start: lsp::Position {
                        line: 3,
                        character: 11,
                    },
                    end: lsp::Position {
                        line: 3,
                        character: 15,
                    },
                })))
            },
        );

    // Names the language allows are accepted, even ones a plain
    // word-character check would refuse.
    for new_name in ["$x", "größe"] {
        let prepare_rename_task = cx
            .update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
            .expect("Prepare rename was not started");
        prepare_rename_handler.next().await.unwrap();
        prepare_rename_task.await.expect("Prepare rename failed");

        let rename_editor = cx.editor(|editor, _, _| {
            editor
                .pending_rename()
                .expect("Rename should still be pending")
                .editor
                .clone()
        });
        rename_editor.update_in(&mut cx.cx.cx, |editor, window, cx| {
            editor.select_all(&SelectAll, window, cx);
            editor.insert(new_name, window, cx);
        });

        let rename_task = cx
            .update_editor(|editor, window, cx| editor.confirm_rename(&ConfirmRename, window, cx))
            .expect("Confirm rename was not started");
        rename_handler
            .next()
            .await
            .expect("a valid name reaches the language server");
        rename_task.await.expect("Confirm rename failed");
        cx.run_until_parked();

        assert!(cx.editor(|editor, _, _| editor.pending_rename().is_none()));
        assert_eq!(cx.buffer_text(), before, "nothing changes: {new_name:?}");
        assert_eq!(
            sent_names
                .lock()
                .expect("rename handler lock")
                .last()
                .map(String::as_str),
            Some(new_name),
            "the typed name is sent unchanged: {new_name:?}"
        );
    }

    for new_name in ["add more!", "1step"] {
        let prepare_rename_task = cx
            .update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
            .expect("Prepare rename was not started");
        prepare_rename_handler.next().await.unwrap();
        prepare_rename_task.await.expect("Prepare rename failed");

        let rename_editor = cx.editor(|editor, _, _| {
            editor
                .pending_rename()
                .expect("Rename should still be pending")
                .editor
                .clone()
        });
        rename_editor.update_in(&mut cx.cx.cx, |editor, window, cx| {
            editor.select_all(&SelectAll, window, cx);
            editor.insert(new_name, window, cx);
        });
        // Dispatch the real action, as Enter does in the shipped keymap.
        cx.dispatch_action(ConfirmRename);
        cx.run_until_parked();

        assert_eq!(
            sent_names.lock().expect("rename handler lock").len(),
            2,
            "an invalid name must not reach the language server: {new_name:?}"
        );
        assert!(
            cx.editor(|editor, _, _| {
                editor
                    .pending_rename()
                    .expect("the rename field stays open for an invalid name")
                    .invalid_name
            }),
            "the field says the name is invalid: {new_name:?}"
        );
        assert_eq!(
            cx.editor(|editor, _, cx| {
                editor
                    .pending_rename()
                    .expect("the rename field stays open for an invalid name")
                    .editor
                    .read(cx)
                    .text(cx)
            }),
            new_name,
            "the field keeps the typed text: {new_name:?}"
        );
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            cx.debug_bounds("rename-invalid-name").is_some(),
            "\"not a valid name\" is shown under the field: {new_name:?}"
        );
        assert_eq!(cx.buffer_text(), before, "nothing changes: {new_name:?}");

        // Escape cancels the rename, as it does today.
        cx.update_editor(|editor, window, cx| {
            editor.cancel(&Cancel, window, cx);
        });
        cx.run_until_parked();
    }
}

#[gpui::test]
async fn test_rename_server_error_keeps_the_file_unchanged(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_typescript(rename_capabilities(), cx).await;

    cx.set_state("const value = 1;\nconsole.log(valueˇ);\n");

    let mut prepare_rename_handler = cx
        .set_request_handler::<lsp::request::PrepareRenameRequest, _, _>(
            move |_, _, _| async move {
                Ok(Some(lsp::PrepareRenameResponse::Range(lsp::Range {
                    start: lsp::Position {
                        line: 0,
                        character: 6,
                    },
                    end: lsp::Position {
                        line: 0,
                        character: 11,
                    },
                })))
            },
        );
    let prepare_rename_task = cx
        .update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
        .expect("Prepare rename was not started");
    prepare_rename_handler.next().await.unwrap();
    prepare_rename_task.await.expect("Prepare rename failed");

    let rename_editor = cx.editor(|editor, _, _| {
        editor
            .pending_rename()
            .expect("Rename should still be pending")
            .editor
            .clone()
    });
    rename_editor.update_in(&mut cx.cx.cx, |editor, window, cx| {
        editor.select_all(&SelectAll, window, cx);
        editor.insert("other", window, cx);
    });

    let mut rename_handler =
        cx.set_request_handler::<lsp::request::Rename, _, _>(move |_, _, _| async move {
            Err(anyhow::anyhow!("The server refuses this name: conflict"))
        });
    let notifications_before = cx
        .workspace
        .read_with(&cx.cx.cx, |workspace, _| workspace.notification_ids().len());
    // Dispatch the real action, so the task error takes the production
    // path to a workspace notification.
    cx.dispatch_action(ConfirmRename);
    rename_handler
        .next()
        .await
        .expect("the server answers the rename request");
    cx.run_until_parked();

    let notifications_after = cx
        .workspace
        .read_with(&cx.cx.cx, |workspace, _| workspace.notification_ids().len());
    assert_eq!(
        notifications_after,
        notifications_before + 1,
        "the server's error is shown to the user exactly once"
    );
    let messages: Vec<String> = cx.workspace.read_with(&cx.cx.cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| view.downcast::<MessageNotification>().ok())
            .filter_map(|notification| {
                notification
                    .read(cx)
                    .plain_message()
                    .map(|message| message.to_string())
            })
            .collect()
    });
    assert!(
        messages
            .iter()
            .any(|message| message == "Error: Rename via the-fake-language-server failed: The server refuses this name: conflict"),
        "the server's message reaches the user, not just its context: {messages:?}"
    );
    assert!(
        cx.editor(|editor, _, _| editor.pending_rename().is_some()),
        "the field stays open when the server refuses the name; the notification above \
         carries the server's message, and nothing else changes"
    );
    assert_eq!(
        cx.editor(|editor, _, cx| {
            editor
                .pending_rename()
                .expect("the rename field stays open for a refused name")
                .editor
                .read(cx)
                .text(cx)
        }),
        "other",
        "the field keeps the typed text: a refused name"
    );
    assert_eq!(
        cx.buffer_text(),
        "const value = 1;\nconsole.log(value);\n",
        "nothing changes when the server refuses the name"
    );

    // Escape cancels the rename, as it does for an invalid name.
    cx.update_editor(|editor, window, cx| {
        editor.cancel(&Cancel, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.editor(|editor, _, _| editor.pending_rename().is_none()));
}

#[gpui::test]
async fn test_cancelling_a_rename_during_validation_is_not_an_error(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_typescript(rename_capabilities(), cx).await;

    cx.set_state("const value = 1;\nconsole.log(valueˇ);\n");

    let mut prepare_rename_handler = cx
        .set_request_handler::<lsp::request::PrepareRenameRequest, _, _>(
            move |_, _, _| async move {
                Ok(Some(lsp::PrepareRenameResponse::Range(lsp::Range {
                    start: lsp::Position {
                        line: 0,
                        character: 6,
                    },
                    end: lsp::Position {
                        line: 0,
                        character: 11,
                    },
                })))
            },
        );
    let prepare_rename_task = cx
        .update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
        .expect("Prepare rename was not started");
    prepare_rename_handler.next().await.unwrap();
    prepare_rename_task.await.expect("Prepare rename failed");

    let rename_editor = cx.editor(|editor, _, _| {
        editor
            .pending_rename()
            .expect("Rename should still be pending")
            .editor
            .clone()
    });
    rename_editor.update_in(&mut cx.cx.cx, |editor, window, cx| {
        editor.select_all(&SelectAll, window, cx);
        editor.insert("other", window, cx);
    });

    let notifications_before = cx
        .workspace
        .read_with(&cx.cx.cx, |workspace, _| workspace.notification_ids().len());
    // Call `confirm_rename` directly so the validation task has not run yet.
    // Then the buffer changes during the background reparse, and the user
    // cancels before the retry runs. A cancel is not an error: it must not
    // surface as a "rename was cancelled" notification.
    let cancel_task = cx
        .update_editor(|editor, window, cx| editor.confirm_rename(&ConfirmRename, window, cx))
        .expect("Confirm rename was not started");
    cx.update_buffer(|buffer, cx| {
        buffer.edit([(0..0, "// changed\n")], None, cx);
    });
    cx.update_editor(|editor, window, cx| {
        editor.cancel(&Cancel, window, cx);
    });
    cancel_task
        .await
        .expect("cancelling a rename is not an error");
    cx.run_until_parked();
    assert!(cx.editor(|editor, _, _| editor.pending_rename().is_none()));
    assert_eq!(
        cx.workspace
            .read_with(&cx.cx.cx, |workspace, _| workspace.notification_ids().len()),
        notifications_before,
        "cancelling a rename shows no error notification"
    );
}

#[gpui::test]
async fn test_rename_to_a_ruby_method_name_with_question_mark_is_accepted(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_ruby(rename_capabilities(), cx).await;

    cx.set_state("def enabledˇ\n  true\nend\n");

    let mut prepare_rename_handler = cx
        .set_request_handler::<lsp::request::PrepareRenameRequest, _, _>(
            move |_, _, _| async move {
                Ok(Some(lsp::PrepareRenameResponse::Range(lsp::Range {
                    start: lsp::Position {
                        line: 0,
                        character: 4,
                    },
                    end: lsp::Position {
                        line: 0,
                        character: 11,
                    },
                })))
            },
        );
    let prepare_rename_task = cx
        .update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
        .expect("Prepare rename was not started");
    prepare_rename_handler.next().await.unwrap();
    prepare_rename_task.await.expect("Prepare rename failed");

    let rename_editor = cx.editor(|editor, _, _| {
        editor
            .pending_rename()
            .expect("Rename should still be pending")
            .editor
            .clone()
    });
    rename_editor.update_in(&mut cx.cx.cx, |editor, window, cx| {
        editor.select_all(&SelectAll, window, cx);
        editor.insert("name?", window, cx);
    });

    let sent_names = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let mut rename_handler = cx.set_request_handler::<lsp::request::Rename, _, _>({
        let sent_names = sent_names.clone();
        move |_, params, _| {
            sent_names
                .lock()
                .expect("rename handler lock")
                .push(params.new_name);
            async { Ok(None) }
        }
    });
    let rename_task = cx
        .update_editor(|editor, window, cx| editor.confirm_rename(&ConfirmRename, window, cx))
        .expect("Confirm rename was not started");
    rename_handler
        .next()
        .await
        .expect("a Ruby method name the language allows reaches the language server");
    rename_task.await.expect("Confirm rename failed");
    assert_eq!(
        sent_names.lock().expect("rename handler lock").as_slice(),
        ["name?"],
        "the method name is sent unchanged"
    );
    assert!(cx.editor(|editor, _, _| editor.pending_rename().is_none()));
}

#[gpui::test]
async fn test_rename_to_a_private_name_is_accepted(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_typescript(rename_capabilities(), cx).await;

    cx.set_state("class Counter {\n  #value = 0;\n  get() { return this.#vaˇlue; }\n}\n");

    let mut prepare_rename_handler = cx
        .set_request_handler::<lsp::request::PrepareRenameRequest, _, _>(
            move |_, _, _| async move {
                Ok(Some(lsp::PrepareRenameResponse::Range(lsp::Range {
                    start: lsp::Position {
                        line: 1,
                        character: 2,
                    },
                    end: lsp::Position {
                        line: 1,
                        character: 8,
                    },
                })))
            },
        );
    let prepare_rename_task = cx
        .update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
        .expect("Prepare rename was not started");
    prepare_rename_handler.next().await.unwrap();
    prepare_rename_task.await.expect("Prepare rename failed");

    let rename_editor = cx.editor(|editor, _, _| {
        editor
            .pending_rename()
            .expect("Rename should still be pending")
            .editor
            .clone()
    });
    rename_editor.update_in(&mut cx.cx.cx, |editor, window, cx| {
        editor.select_all(&SelectAll, window, cx);
        editor.insert("#private", window, cx);
    });

    let sent_names = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let mut rename_handler = cx.set_request_handler::<lsp::request::Rename, _, _>({
        let sent_names = sent_names.clone();
        move |_, params, _| {
            sent_names
                .lock()
                .expect("rename handler lock")
                .push(params.new_name);
            async { Ok(None) }
        }
    });
    let rename_task = cx
        .update_editor(|editor, window, cx| editor.confirm_rename(&ConfirmRename, window, cx))
        .expect("Confirm rename was not started");
    rename_handler
        .next()
        .await
        .expect("a private name reaches the language server");
    rename_task.await.expect("Confirm rename failed");
    assert_eq!(
        sent_names.lock().expect("rename handler lock").as_slice(),
        ["#private"],
        "the private name is sent unchanged"
    );
}
