use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use editor::test::editor_lsp_test_context::EditorLspTestContext;
use gpui::{Entity, TestAppContext};
use indoc::indoc;
use settings::KeymapFile;

use super::UsagesHint;

fn init_show_usages(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        crate::save_state(&crate::model::ShowUsagesState::default(), cx);
    });
}

async fn goto_definition_context(
    cx: &mut TestAppContext,
) -> (EditorLspTestContext, Arc<AtomicUsize>) {
    init_show_usages(cx);
    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            definition_provider: Some(lsp::OneOf::Left(true)),
            references_provider: Some(lsp::OneOf::Left(true)),
            ..Default::default()
        },
        cx,
    )
    .await;
    cx.update(|_, cx| {
        let bindings =
            KeymapFile::load_asset_allow_partial_failure("keymaps/macos/jetbrains.json", cx)
                .expect("the shipped JetBrains keymap should load");
        cx.bind_keys(bindings);
    });
    cx.lsp
        .set_request_handler::<lsp::request::GotoDefinition, _, _>(|_, _| async move { Ok(None) });
    let references = Arc::new(AtomicUsize::new(0));
    cx.lsp
        .set_request_handler::<lsp::request::References, _, _>({
            let references = references.clone();
            move |_, _| {
                references.fetch_add(1, Ordering::SeqCst);
                async move { Ok(Some(Vec::new())) }
            }
        });
    (cx, references)
}

fn active_hint(cx: &mut EditorLspTestContext) -> Option<Entity<UsagesHint>> {
    let workspace = cx.workspace.clone();
    cx.update(|_, cx| workspace.read(cx).active_modal::<UsagesHint>(cx))
}

fn assert_missing_declaration_hint(cx: &mut EditorLspTestContext, references: &AtomicUsize) {
    cx.simulate_keystrokes("cmd-b");

    let hint = active_hint(cx).expect("go to definition should answer when it cannot navigate");
    cx.update(|_, cx| {
        let hint = hint.read(cx);
        assert_eq!(hint.message_for_test(), "Cannot find declaration to go to");
        assert_eq!(hint.second_invocation_for_test(), None);
    });
    assert_eq!(
        references.load(Ordering::SeqCst),
        0,
        "go to definition on a place without a symbol must not search usages"
    );
}

#[gpui::test]
async fn cmd_b_on_an_empty_line_reports_missing_declaration(cx: &mut TestAppContext) {
    let (mut cx, references) = goto_definition_context(cx).await;
    cx.set_state(indoc! {"
        function run() {
            const value = 1;

            ˇ
            if (value) {}
        }
    "});
    cx.run_until_parked();

    assert_missing_declaration_hint(&mut cx, &references);
}

#[gpui::test]
async fn cmd_b_on_a_keyword_reports_missing_declaration(cx: &mut TestAppContext) {
    let (mut cx, references) = goto_definition_context(cx).await;
    cx.set_state(indoc! {"
        function run() {
            const value = 1;
            iˇf (value) {}
        }
    "});
    cx.run_until_parked();

    assert_missing_declaration_hint(&mut cx, &references);
}

// A word inside a string has a named syntax node, so this is the case that
// was actually sent to a usages search before has_symbol_at rejected
// literals; the empty-line and keyword tests above already passed.
#[gpui::test]
async fn cmd_b_on_a_word_in_a_string_reports_missing_declaration(cx: &mut TestAppContext) {
    let (mut cx, references) = goto_definition_context(cx).await;
    cx.set_state(indoc! {"
        function run() {
            const text = \"heˇllo world\";
        }
    "});
    cx.run_until_parked();

    assert_missing_declaration_hint(&mut cx, &references);
}
