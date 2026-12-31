use std::path::Path;

use fs::FakeFs;
use gpui::{AppContext as _, TestAppContext};
use rpc::proto;
use settings::SettingsStore;

use crate::{
    Project,
    lsp_command::{InlayHints, LspCommand, SemanticTokensDelta, SemanticTokensFull},
};

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
    });
}

#[test]
fn test_proto_hint_without_resolve_state_is_an_error_not_a_panic() {
    // A remote peer can send an inlay hint with no resolve state; that used to
    // panic and must now be an error.
    let hint = proto::InlayHint::default();
    let result = InlayHints::proto_to_project_hint(hint);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("no resolve state"));
}

#[gpui::test]
async fn test_semantic_tokens_delta_to_proto_sends_a_full_request(cx: &mut TestAppContext) {
    // A delta request is never initiated on a remote client: it is sent as a
    // full request instead, dropping `previous_result_id`.
    let buffer = cx.new(|cx| language::Buffer::local("", cx));
    let delta = SemanticTokensDelta {
        previous_result_id: "prev-result".into(),
    };

    let proto = buffer.read_with(cx, |buffer, _| delta.to_proto(42, buffer));
    let full_proto = buffer.read_with(cx, |buffer, _| {
        SemanticTokensFull { for_server: None }.to_proto(42, buffer)
    });

    assert_eq!(proto, full_proto);
    assert_eq!(proto.project_id, 42);
    assert_eq!(proto.for_server, None);
    assert_eq!(
        proto.buffer_id,
        buffer.read_with(cx, |buffer, _| u64::from(buffer.remote_id()))
    );
}

#[gpui::test]
async fn test_semantic_tokens_delta_from_proto_is_an_error_not_a_panic(cx: &mut TestAppContext) {
    // A remote peer could send a delta request; that used to hit
    // `unimplemented!()` and must now be an error.
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, [Path::new("/root")], cx).await;
    let lsp_store = project.read_with(cx, |project, _| project.lsp_store());

    let buffer = cx.new(|cx| language::Buffer::local("", cx));
    let message = proto::SemanticTokens {
        project_id: 42,
        buffer_id: 1,
        for_server: Some(7),
        version: Vec::new(),
    };

    let result =
        SemanticTokensDelta::from_proto(message, lsp_store, buffer.clone(), cx.to_async()).await;

    let err = result.unwrap_err();
    assert!(
        err.to_string()
            .contains("Delta requests are never initiated on the remote client side"),
        "{err:#}"
    );
}
