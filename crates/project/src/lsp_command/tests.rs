use std::{path::Path, sync::Arc};

use fs::FakeFs;
use gpui::{AppContext as _, TestAppContext};
use rpc::proto;
use serde_json::json;
use settings::SettingsStore;
use text::Point;

use crate::{
    CodeAction, CompletionSource, CoreCompletion, LspAction, Project,
    lsp_command::{InlayHints, LspCommand, SemanticTokensDelta, SemanticTokensFull},
    lsp_store::LspStore,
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

#[gpui::test]
async fn test_serialize_completion_with_cyrillic_and_emoji(cx: &mut TestAppContext) {
    // Completion text and LSP data come from a language server; serializing
    // them must not panic for non-ASCII text.
    init_test(cx);
    let buffer = cx.new(|cx| language::Buffer::local("привет 🦀", cx));
    let anchor = buffer.read_with(cx, |buffer, _| buffer.anchor_before(Point::new(0, 0)));
    let completion = CoreCompletion {
        replace_range: anchor..anchor,
        new_text: "привет 🦀".to_string(),
        source: CompletionSource::Lsp {
            insert_range: None,
            server_id: lsp::LanguageServerId(3),
            lsp_completion: Box::new(lsp::CompletionItem {
                label: "привет 🦀".to_string(),
                data: Some(json!({ "detail": "привет" })),
                ..lsp::CompletionItem::default()
            }),
            lsp_defaults: Some(Arc::new(lsp::CompletionListItemDefaults {
                edit_range: None,
                insert_text_format: None,
                insert_text_mode: None,
                commit_characters: Some(vec!["🦀".to_string()]),
                data: None,
            })),
            resolved: false,
        },
    };

    let proto_completion = LspStore::serialize_completion(&completion).unwrap();
    let round_trip = LspStore::deserialize_completion(proto_completion).unwrap();

    match round_trip.source {
        CompletionSource::Lsp { lsp_completion, .. } => {
            assert_eq!(lsp_completion.label, "привет 🦀");
        }
        _ => panic!("expected an LSP completion source"),
    }
}

#[test]
fn test_serialize_code_action_with_cyrillic_and_emoji() {
    // Code-action titles and commands come from a language server; serializing
    // them must not panic for non-ASCII text.
    let action = CodeAction {
        server_id: lsp::LanguageServerId(2),
        range: text::Anchor::min_for_buffer(text::BufferId::new(1).unwrap())
            ..text::Anchor::min_for_buffer(text::BufferId::new(1).unwrap()),
        lsp_action: LspAction::Command(lsp::Command {
            title: "Исправить 🦀".to_string(),
            command: "fixIt".to_string(),
            arguments: Some(vec![json!({ "text": "привет 🦀" })]),
        }),
        resolved: true,
        open_buffer_versions: None,
    };

    let proto_action = LspStore::serialize_code_action(&action).unwrap();
    let round_trip = LspStore::deserialize_code_action(proto_action).unwrap();

    match round_trip.lsp_action {
        LspAction::Command(command) => {
            assert_eq!(command.title, "Исправить 🦀");
            assert_eq!(command.command, "fixIt");
        }
        _ => panic!("expected a command code action"),
    }
}
