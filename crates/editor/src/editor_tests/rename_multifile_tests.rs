use crate::{
    ConfirmRename, Editor, Rename, editor_tests::init_test,
    test::editor_lsp_test_context::EditorLspTestContext,
};
use fs::Fs as _;
use futures::StreamExt as _;
use gpui::TestAppContext;

#[gpui::test]
async fn multi_file_rename_keeps_the_current_file_open_and_focused(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let capabilities = lsp::ServerCapabilities {
        rename_provider: Some(lsp::OneOf::Right(lsp::RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        ..Default::default()
    };
    let mut cx = EditorLspTestContext::new_rust(capabilities, cx).await;

    let original_editor = cx.editor.clone();
    let second_abs_path = EditorLspTestContext::root_path()
        .join("dir")
        .join("other.rs");
    let fake_fs =
        cx.update_workspace(|workspace, _, cx| workspace.project().read(cx).fs().as_fake());
    fake_fs
        .insert_file(&second_abs_path, b"struct Foo {}\n".to_vec())
        .await;
    cx.run_until_parked();

    cx.set_state("struct Fˇoo {}");

    let mut prepare_rename_handler = cx
        .set_request_handler::<lsp::request::PrepareRenameRequest, _, _>(
            move |_, _, _| async move {
                Ok(Some(lsp::PrepareRenameResponse::Range(lsp::Range::new(
                    lsp::Position::new(0, 7),
                    lsp::Position::new(0, 10),
                ))))
            },
        );
    let prepare_rename_task = cx
        .update_editor(|editor, window, cx| editor.rename(&Rename, window, cx))
        .expect("Prepare rename was not started");
    prepare_rename_handler
        .next()
        .await
        .expect("the server answers the prepare request");
    prepare_rename_task.await.expect("Prepare rename failed");

    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_input("Bar");

    let second_uri = lsp::Uri::from_file_path(&second_abs_path).expect("the second file has a URI");
    let mut rename_handler =
        cx.set_request_handler::<lsp::request::Rename, _, _>(move |url, _, _| {
            let second_uri = second_uri.clone();
            async move {
                let edit = lsp::TextEdit::new(
                    lsp::Range::new(lsp::Position::new(0, 7), lsp::Position::new(0, 10)),
                    "Bar".to_string(),
                );
                Ok(Some(lsp::WorkspaceEdit::new(
                    std::collections::HashMap::from([
                        (url, vec![edit.clone()]),
                        (second_uri, vec![edit]),
                    ]),
                )))
            }
        });
    let rename_task = cx
        .update_editor(|editor, window, cx| editor.confirm_rename(&ConfirmRename, window, cx))
        .expect("Confirm rename was not started");
    rename_handler
        .next()
        .await
        .expect("the server answers the rename request");
    rename_task.await.expect("Confirm rename failed");
    cx.run_until_parked();

    let active_item = cx.workspace.read_with(&cx.cx.cx, |workspace, cx| {
        workspace
            .active_item_as::<Editor>(cx)
            .map(|editor| editor.entity_id())
    });
    assert_eq!(
        active_item,
        Some(original_editor.entity_id()),
        "the file you were editing stays the active tab"
    );
    let focused = cx.update_workspace(|_, window, cx| original_editor.read(cx).is_focused(window));
    assert!(focused, "focus stays in the file you were editing");
    let item_count = cx.workspace.read_with(&cx.cx.cx, |workspace, cx| {
        workspace.active_pane().read(cx).items_len()
    });
    assert_eq!(item_count, 1, "no rename tab opens");
    let notifications = cx
        .workspace
        .read_with(&cx.cx.cx, |workspace, _| workspace.notification_ids());
    assert!(
        !notifications.is_empty(),
        "a message tells the user that other files were renamed"
    );
    assert_eq!(cx.buffer_text(), "struct Bar {}");

    let project = cx.update_workspace(|workspace, _, _| workspace.project().clone());
    let second_file_text = project
        .update(&mut cx.cx.cx, |project, cx| {
            project.open_local_buffer(second_abs_path.as_path(), cx)
        })
        .await
        .expect("the second file opens")
        .read_with(&cx.cx.cx, |buffer, _| buffer.text());
    assert_eq!(second_file_text, "struct Bar {}\n");
    assert_eq!(
        fake_fs
            .load(&second_abs_path)
            .await
            .expect("the hidden file is saved to disk"),
        "struct Bar {}\n",
    );
}
