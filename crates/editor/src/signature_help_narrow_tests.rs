use super::*;
use crate::{editor_tests::init_test, test::editor_lsp_test_context::EditorLspTestContext};
use gpui::TestAppContext;

#[gpui::test]
async fn signature_help_shows_inside_a_narrow_editor(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(
        lsp::ServerCapabilities {
            signature_help_provider: Some(lsp::SignatureHelpOptions::default()),
            ..Default::default()
        },
        cx,
    )
    .await;
    let signature = |name: &str| lsp::SignatureInformation {
        label: format!("fn {name}(first_parameter: HashMap<String, Vec<String>>, second: u8)"),
        documentation: Some(lsp::Documentation::String(
            "Documentation that is long enough to wrap over several lines. ".repeat(4),
        )),
        parameters: None,
        active_parameter: None,
    };
    let response = lsp::SignatureHelp {
        signatures: vec![signature("first"), signature("second")],
        active_signature: Some(0),
        active_parameter: None,
    };
    let _requests =
        cx.set_request_handler::<lsp::request::SignatureHelpRequest, _, _>(move |_, _, _| {
            let response = response.clone();
            async move { Ok(Some(response)) }
        });
    cx.simulate_resize(gpui::size(px(280.), px(500.)));
    cx.set_state("fn main() {\n\n\n\n\n\n\n\n\n\n\n\n\n    sample(ˇ);\n}\n");
    cx.update_editor(|editor, window, cx| {
        editor.show_signature_help(&ShowSignatureHelp, window, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let card = cx
        .debug_bounds("signature-help")
        .expect("the parameters are shown in a narrow editor");
    let window_width = cx.update(|window, _| window.viewport_size().width);
    assert!(
        card.left() >= px(0.) && card.right() <= window_width,
        "the card leaves the editor: {card:?} in {window_width}"
    );
}
