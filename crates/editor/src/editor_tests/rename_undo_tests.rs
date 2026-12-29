use std::{path::PathBuf, sync::Arc};

use fs::{FakeFs, Fs as _};
use futures::StreamExt;
use gpui::{Entity, EntityId, TestAppContext, VisualContext as _, VisualTestContext};
use language::{FakeLspAdapter, rust_lang};
use multi_buffer::MultiBufferOffset;
use project::{Project, ProjectPath};
use serde_json::json;
use util::rel_path::rel_path;
use workspace::{CloseActiveItem, MultiWorkspace, Workspace};

use crate::{
    ConfirmRename, Editor, MoveToEnd, Rename, SelectionEffects, editor_tests::init_test,
    test::editor_lsp_test_context::EditorLspTestContext,
};

const CART_BEFORE: &str = "fn total() -> u32 { 1 }\n";
const DISCOUNT_BEFORE: &str = "fn discount() -> u32 { total() }\n";
const CART_AFTER: &str = "fn grandTotal() -> u32 { 1 }\n";
const DISCOUNT_AFTER: &str = "fn discount() -> u32 { grandTotal() }\n";

struct RenameFixture {
    cx: VisualTestContext,
    workspace: Entity<Workspace>,
    cart_editor: Entity<Editor>,
    server: lsp::FakeLanguageServer,
    fs: Arc<FakeFs>,
    cart_path: PathBuf,
    discount_path: PathBuf,
    discount_project_path: ProjectPath,
}

async fn open_rename_fixture(cx: &mut TestAppContext) -> RenameFixture {
    init_test(cx, |_| {});
    let fs = FakeFs::new(cx.executor());
    let root = EditorLspTestContext::root_path();
    fs.insert_tree(
        root,
        json!({
            ".git": {},
            "src": {
                "cart.rs": CART_BEFORE,
                "discount.rs": DISCOUNT_BEFORE,
            },
        }),
    )
    .await;

    let project = Project::test(fs.clone(), [root], cx).await;
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            capabilities: lsp::ServerCapabilities {
                rename_provider: Some(lsp::OneOf::Right(lsp::RenameOptions {
                    prepare_provider: Some(true),
                    work_done_progress_options: Default::default(),
                })),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    language_registry.add(rust_lang());

    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the workspace is open");
    let mut vcx = VisualTestContext::from_window(*window, cx);
    vcx.update(|_, cx| {
        let bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .expect("the default keymap loads");
        cx.bind_keys(bindings);
    });

    let worktree_id = workspace.update(&mut vcx, |workspace, cx| {
        workspace.project().update(cx, |project, cx| {
            project
                .worktrees(cx)
                .next()
                .expect("the project has a worktree")
                .read(cx)
                .id()
        })
    });
    let discount_project_path = ProjectPath {
        worktree_id,
        path: rel_path("src/discount.rs").into(),
    };
    let cart_editor = workspace
        .update_in(&mut vcx, |workspace, window, cx| {
            workspace.open_path(
                (worktree_id, rel_path("src/cart.rs")),
                None,
                true,
                window,
                cx,
            )
        })
        .await
        .expect("cart.rs opens")
        .downcast::<Editor>()
        .expect("cart.rs opens in an editor");
    let server = fake_servers
        .next()
        .await
        .expect("the language server starts");
    vcx.run_until_parked();
    vcx.focus(&cart_editor);

    RenameFixture {
        cx: vcx,
        workspace,
        cart_editor,
        server,
        fs,
        cart_path: root.join("src/cart.rs"),
        discount_path: root.join("src/discount.rs"),
        discount_project_path,
    }
}

async fn rename_total_to_grand_total(fixture: &mut RenameFixture) {
    let cart_uri = lsp::Uri::from_file_path(&fixture.cart_path).expect("cart.rs has a URI");
    let discount_uri =
        lsp::Uri::from_file_path(&fixture.discount_path).expect("discount.rs has a URI");
    let mut prepare_requests = fixture
        .server
        .set_request_handler::<lsp::request::PrepareRenameRequest, _, _>(|_, _| async move {
            Ok(Some(lsp::PrepareRenameResponse::Range(lsp::Range::new(
                lsp::Position::new(0, 3),
                lsp::Position::new(0, 8),
            ))))
        });
    fixture
        .cart_editor
        .update_in(&mut fixture.cx, |editor, window, cx| {
            editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
                selections.select_ranges([MultiBufferOffset(4)..MultiBufferOffset(4)]);
            });
        });
    let prepare_task = fixture
        .cart_editor
        .update_in(&mut fixture.cx, |editor, window, cx| {
            editor.rename(&Rename, window, cx)
        })
        .expect("the rename can start");
    prepare_requests
        .next()
        .await
        .expect("the server answers the prepare request");
    prepare_task.await.expect("preparing the rename succeeds");
    fixture.cx.run_until_parked();

    let mut rename_requests = fixture
        .server
        .set_request_handler::<lsp::request::Rename, _, _>(move |params, _| {
            let cart_uri = cart_uri.clone();
            let discount_uri = discount_uri.clone();
            async move {
                assert_eq!(params.new_name, "grandTotal");
                let edits = std::collections::HashMap::from([
                    (
                        cart_uri,
                        vec![lsp::TextEdit::new(
                            lsp::Range::new(lsp::Position::new(0, 3), lsp::Position::new(0, 8)),
                            "grandTotal".to_string(),
                        )],
                    ),
                    (
                        discount_uri,
                        vec![lsp::TextEdit::new(
                            lsp::Range::new(lsp::Position::new(0, 23), lsp::Position::new(0, 28)),
                            "grandTotal".to_string(),
                        )],
                    ),
                ]);
                Ok(Some(lsp::WorkspaceEdit::new(edits)))
            }
        });
    fixture.cx.simulate_input("grandTotal");
    let rename_task = fixture
        .cart_editor
        .update_in(&mut fixture.cx, |editor, window, cx| {
            editor.confirm_rename(&ConfirmRename, window, cx)
        })
        .expect("the rename can be confirmed");
    rename_requests
        .next()
        .await
        .expect("the server answers the rename request");
    rename_task.await.expect("the rename succeeds");
    fixture.cx.run_until_parked();
}

fn active_editor_id(fixture: &RenameFixture) -> Option<EntityId> {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        workspace
            .active_item_as::<Editor>(cx)
            .map(|editor| editor.entity_id())
    })
}

async fn return_to_cart_file(fixture: &mut RenameFixture) {
    if active_editor_id(fixture) != Some(fixture.cart_editor.entity_id()) {
        fixture.cx.dispatch_action(CloseActiveItem::default());
        fixture.cx.run_until_parked();
    }
    assert_eq!(
        fixture
            .fs
            .load(&fixture.discount_path)
            .await
            .expect("discount.rs is readable"),
        DISCOUNT_AFTER,
        "discount.rs is saved with the new name"
    );
    assert_eq!(
        active_editor_id(fixture),
        Some(fixture.cart_editor.entity_id()),
        "cart.rs is the active file before undo"
    );
    assert_eq!(
        fixture
            .cart_editor
            .read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        CART_AFTER,
        "cart.rs has the new name before undo"
    );
    fixture.cx.focus(&fixture.cart_editor);
}

async fn open_discount(fixture: &mut RenameFixture) -> Entity<Editor> {
    let discount_project_path = fixture.discount_project_path.clone();
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            workspace.open_path(discount_project_path, None, true, window, cx)
        })
        .await
        .expect("discount.rs opens")
        .downcast::<Editor>()
        .expect("discount.rs opens in an editor")
}

#[gpui::test]
async fn undo_after_rename_restores_every_changed_file(cx: &mut TestAppContext) {
    let mut fixture = open_rename_fixture(cx).await;
    rename_total_to_grand_total(&mut fixture).await;
    return_to_cart_file(&mut fixture).await;

    fixture.cx.simulate_keystrokes("cmd-z");

    assert_eq!(
        fixture
            .cart_editor
            .read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        CART_BEFORE,
        "undo restores the symbol in the file where it was pressed"
    );
    let discount_editor = open_discount(&mut fixture).await;
    assert_eq!(
        discount_editor.read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        DISCOUNT_BEFORE,
        "undo after closing the rename tab restores the other changed file too"
    );
}

#[gpui::test]
async fn undo_from_another_changed_file_restores_every_changed_file(cx: &mut TestAppContext) {
    let mut fixture = open_rename_fixture(cx).await;
    rename_total_to_grand_total(&mut fixture).await;
    return_to_cart_file(&mut fixture).await;

    let discount_editor = open_discount(&mut fixture).await;
    assert_eq!(
        discount_editor.read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        DISCOUNT_AFTER,
        "the other changed file opens with the new name"
    );

    fixture.cx.focus(&discount_editor);
    fixture.cx.simulate_keystrokes("cmd-z");

    assert_eq!(
        discount_editor.read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        DISCOUNT_BEFORE,
        "undo restores the symbol in the file where it was pressed"
    );
    assert_eq!(
        fixture
            .cart_editor
            .read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        CART_BEFORE,
        "undo from one changed file restores the other changed file too"
    );
}

#[gpui::test]
async fn undo_with_later_edits_in_another_file_undoes_only_the_current_file(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_rename_fixture(cx).await;
    rename_total_to_grand_total(&mut fixture).await;
    return_to_cart_file(&mut fixture).await;

    let discount_editor = open_discount(&mut fixture).await;
    fixture.cx.focus(&discount_editor);
    discount_editor.update_in(&mut fixture.cx, |editor, window, cx| {
        editor.move_to_end(&MoveToEnd, window, cx);
        editor.handle_input("// later edit", window, cx);
    });
    fixture.cx.run_until_parked();
    let edited_discount_text = discount_editor.read_with(&fixture.cx, |editor, cx| editor.text(cx));
    assert!(
        edited_discount_text.contains("grandTotal")
            && edited_discount_text.contains("// later edit"),
        "the later edit is applied to the other changed file: {edited_discount_text:?}"
    );

    let cart_editor = fixture.cart_editor.clone();
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            workspace.activate_item(&cart_editor, true, true, window, cx);
        });
    fixture.cx.focus(&fixture.cart_editor);
    let notifications_before = fixture.workspace.read_with(&fixture.cx, |workspace, _| {
        workspace.notification_ids().len()
    });
    fixture.cx.simulate_keystrokes("cmd-z");

    assert_eq!(
        fixture
            .cart_editor
            .read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        CART_BEFORE,
        "undo restores only the file where it was pressed"
    );
    assert_eq!(
        discount_editor.read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        edited_discount_text,
        "undo keeps the later edit in the other changed file"
    );
    let notifications_after = fixture.workspace.read_with(&fixture.cx, |workspace, _| {
        workspace.notification_ids().len()
    });
    assert!(
        notifications_after > notifications_before,
        "a message tells the user that only the current file was undone"
    );

    fixture.cx.simulate_keystrokes("cmd-shift-z");
    assert_eq!(
        fixture
            .cart_editor
            .read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        CART_AFTER,
        "redo restores only the file where it was pressed"
    );
    assert_eq!(
        discount_editor.read_with(&fixture.cx, |editor, cx| editor.text(cx)),
        edited_discount_text,
        "redo keeps the later edit in the other changed file"
    );
}
