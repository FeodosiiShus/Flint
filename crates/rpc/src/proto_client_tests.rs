use super::*;
use crate::proto;
use collections::HashMap;
use futures::future::{BoxFuture, LocalBoxFuture};
use gpui::{AppContext as _, Entity, TestAppContext};
use parking_lot::Mutex;
use std::any::{Any, TypeId};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

struct RecordingClient {
    handler_set: Mutex<ProtoMessageHandlerSet>,
    sent: Mutex<Vec<(proto::Envelope, &'static str)>>,
    response: Mutex<Option<proto::Envelope>>,
}

impl RecordingClient {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            handler_set: Mutex::new(ProtoMessageHandlerSet::default()),
            sent: Mutex::new(Vec::new()),
            response: Mutex::new(None),
        })
    }

    fn with_response(response: proto::Envelope) -> Arc<Self> {
        Arc::new(Self {
            handler_set: Mutex::new(ProtoMessageHandlerSet::default()),
            sent: Mutex::new(Vec::new()),
            response: Mutex::new(Some(response)),
        })
    }

    fn sent_messages(&self) -> Vec<(proto::Envelope, &'static str)> {
        self.sent.lock().clone()
    }
}

impl ProtoClient for RecordingClient {
    fn request(
        &self,
        envelope: proto::Envelope,
        request_type: &'static str,
    ) -> BoxFuture<'static, Result<proto::Envelope>> {
        self.sent.lock().push((envelope, request_type));
        let response = self.response.lock().clone().unwrap_or(proto::Envelope {
            payload: Some(proto::envelope::Payload::Ack(proto::Ack {})),
            ..Default::default()
        });
        Box::pin(async move { Ok(response) })
    }

    fn send(&self, envelope: proto::Envelope, message_type: &'static str) -> Result<()> {
        self.sent.lock().push((envelope, message_type));
        Ok(())
    }

    fn send_response(&self, envelope: proto::Envelope, message_type: &'static str) -> Result<()> {
        self.sent.lock().push((envelope, message_type));
        Ok(())
    }

    fn message_handler_set(&self) -> &Mutex<ProtoMessageHandlerSet> {
        &self.handler_set
    }

    fn is_via_collab(&self) -> bool {
        false
    }
}

#[gpui::test]
async fn handler_set_clear_removes_handlers_and_preserves_message_types(cx: &mut TestAppContext) {
    let mut set = ProtoMessageHandlerSet::default();
    let view = cx.new(|_| TestView);
    set.entity_types_by_message_type
        .insert(TypeId::of::<proto::Ping>(), TypeId::of::<u8>());
    set.entities_by_type_and_remote_id.insert(
        (TypeId::of::<u8>(), 1),
        EntityMessageSubscriber::Pending(Vec::new()),
    );
    set.entity_id_extractors
        .insert(TypeId::of::<proto::Ping>(), |_| 0);
    set.entities_by_message_type
        .insert(TypeId::of::<proto::Ping>(), view.downgrade().into());
    set.clear();
    assert_eq!(
        set.entity_types_by_message_type
            .get(&TypeId::of::<proto::Ping>()),
        Some(&TypeId::of::<u8>())
    );
    assert!(set.entities_by_type_and_remote_id.is_empty());
    assert!(set.entity_id_extractors.is_empty());
    assert!(set.entities_by_message_type.is_empty());
    assert!(set.message_handlers.is_empty());
}

#[test]
fn any_proto_client_send_response_marks_responding_to() {
    let inner = RecordingClient::new();
    let client = AnyProtoClient::new(inner.clone());
    client.send_response(77, proto::Ack {}).unwrap();
    let sent = inner.sent_messages();
    assert_eq!(sent[0].1, "Ack");
    assert_eq!(sent[0].0.responding_to, Some(77));
    assert_eq!(sent[0].0.id, 0);
}

#[test]
fn any_proto_client_request_rejects_wrong_response_type() {
    let inner = RecordingClient::with_response(proto::Envelope {
        payload: Some(proto::envelope::Payload::Test(proto::Test { id: 1 })),
        ..Default::default()
    });
    let client = AnyProtoClient::new(inner);
    let error = futures::executor::block_on(client.request(proto::Ping {})).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("received response of the wrong type")
    );
}

#[test]
fn any_proto_client_request_stream_reports_unsupported_default() {
    let client = AnyProtoClient::new(RecordingClient::new());
    match futures::executor::block_on(client.request_stream::<proto::Test>(proto::Test { id: 0 })) {
        Ok(_) => panic!("default request_stream should report unsupported"),
        Err(error) => {
            assert!(
                error
                    .to_string()
                    .contains("stream requests are not supported")
            );
            assert!(error.to_string().contains("Test"));
        }
    }
}

#[test]
fn send_lsp_response_records_query_response_payload() {
    let inner = RecordingClient::new();
    let client = AnyProtoClient::new(inner.clone());
    let mut responses: HashMap<u64, proto::GetHoverResponse> = HashMap::default();
    responses.insert(1, proto::GetHoverResponse::default());
    responses.insert(2, proto::GetHoverResponse::default());
    client
        .send_lsp_response::<proto::GetHover>(
            9,
            proto::PeerId::from_u64(4),
            proto::LspRequestId(33),
            responses,
        )
        .unwrap();
    let sent = inner.sent_messages();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, "LspQueryResponse");
    match sent[0].0.payload.as_ref().unwrap() {
        proto::envelope::Payload::LspQueryResponse(response) => {
            assert_eq!(response.project_id, 9);
            assert_eq!(response.peer_id, Some(proto::PeerId::from_u64(4)));
            assert_eq!(response.lsp_request_id, 33);
            let mut server_ids = response
                .responses
                .iter()
                .map(|entry| entry.server_id)
                .collect::<Vec<_>>();
            server_ids.sort_unstable();
            assert_eq!(server_ids, vec![1, 2]);
            assert!(
                response
                    .responses
                    .iter()
                    .all(|entry| entry.response.is_some())
            );
        }
        other => panic!("unexpected payload {other:?}"),
    }
}

#[gpui::test]
#[should_panic(expected = "registered handler for the same message twice")]
async fn duplicate_entity_message_handler_panics(_cx: &mut TestAppContext) {
    let client = AnyProtoClient::new(NoopProtoClient::new());
    client.add_entity_message_handler(
        |_entity: Entity<TestView>,
         _envelope: proto::TypedEnvelope<proto::UpdateProject>,
         _cx: AsyncApp| async { Ok(()) },
    );
    client.add_entity_message_handler(
        |_entity: Entity<TestView>,
         _envelope: proto::TypedEnvelope<proto::UpdateProject>,
         _cx: AsyncApp| async { Ok(()) },
    );
}

#[gpui::test]
async fn handle_message_without_handler_returns_none(cx: &mut TestAppContext) {
    let inner = NoopProtoClient::new();
    let client = AnyProtoClient::new(inner.clone());
    let message: Box<dyn AnyTypedEnvelope> = Box::new(proto::TypedEnvelope {
        sender_id: proto::PeerId::from_u64(0),
        original_sender_id: None,
        message_id: 1,
        payload: proto::Ping {},
        received_at: Instant::now(),
    });
    let handler_set = inner.message_handler_set();
    let result =
        ProtoMessageHandlerSet::handle_message(handler_set, message, client, cx.to_async());
    assert!(result.is_none());
}

#[gpui::test]
async fn handle_message_invokes_registered_handler(cx: &mut TestAppContext) {
    let inner = NoopProtoClient::new();
    let client = AnyProtoClient::new(inner.clone());
    let view = cx.new(|_| TestView);
    let invoked = Arc::new(AtomicBool::new(false));
    let flag = invoked.clone();
    inner.message_handler_set().lock().add_message_handler(
        TypeId::of::<proto::Ping>(),
        view.downgrade().into(),
        Arc::new(move |_entity, envelope, _client, _cx| {
            assert_eq!(envelope.payload_type_name(), "Ping");
            flag.store(true, Ordering::SeqCst);
            Box::pin(async { Ok(()) }) as LocalBoxFuture<'static, Result<()>>
        }),
    );
    let message: Box<dyn AnyTypedEnvelope> = Box::new(proto::TypedEnvelope {
        sender_id: proto::PeerId::from_u64(0),
        original_sender_id: None,
        message_id: 1,
        payload: proto::Ping {},
        received_at: Instant::now(),
    });
    let handler_set = inner.message_handler_set();
    let future =
        ProtoMessageHandlerSet::handle_message(handler_set, message, client, cx.to_async())
            .expect("handler should be found");
    future.await.unwrap();
    assert!(invoked.load(Ordering::SeqCst));
    let _keep_alive = view;
}

#[gpui::test]
async fn handle_entity_message_for_pending_subscriber_queues_message(cx: &mut TestAppContext) {
    let inner = NoopProtoClient::new();
    let client = AnyProtoClient::new(inner.clone());
    let mut set = inner.message_handler_set().lock();
    let message_type = TypeId::of::<proto::UpdateProject>();
    let entity_type = TypeId::of::<TestView>();
    set.entity_types_by_message_type
        .insert(message_type, entity_type);
    set.entity_id_extractors.insert(message_type, |envelope| {
        (envelope as &dyn Any)
            .downcast_ref::<proto::TypedEnvelope<proto::UpdateProject>>()
            .unwrap()
            .payload
            .remote_entity_id()
    });
    let raw_handler: ProtoMessageHandler =
        Arc::new(|_, _, _, _| Box::pin(async { Ok(()) }) as LocalBoxFuture<'static, Result<()>>);
    set.message_handlers.insert(message_type, raw_handler);
    set.entities_by_type_and_remote_id.insert(
        (entity_type, 5),
        EntityMessageSubscriber::Pending(Vec::new()),
    );
    drop(set);
    let message: Box<dyn AnyTypedEnvelope> = Box::new(proto::TypedEnvelope {
        sender_id: proto::PeerId::from_u64(0),
        original_sender_id: None,
        message_id: 1,
        payload: proto::UpdateProject {
            project_id: 5,
            worktrees: Vec::new(),
        },
        received_at: Instant::now(),
    });
    let handler_set = inner.message_handler_set();
    assert!(
        ProtoMessageHandlerSet::handle_message(handler_set, message, client, cx.to_async())
            .is_none()
    );
    let set = inner.message_handler_set().lock();
    match set
        .entities_by_type_and_remote_id
        .get(&(entity_type, 5))
        .unwrap()
    {
        EntityMessageSubscriber::Pending(messages) => assert_eq!(messages.len(), 1),
        other => panic!("expected pending subscriber, got {other:?}"),
    }
}

#[gpui::test]
async fn handle_entity_message_without_subscription_returns_none(cx: &mut TestAppContext) {
    let inner = NoopProtoClient::new();
    let client = AnyProtoClient::new(inner.clone());
    client.add_entity_message_handler(
        |_entity: Entity<TestView>,
         _envelope: TypedEnvelope<proto::UpdateProject>,
         _cx: AsyncApp| async { Ok(()) },
    );
    let message: Box<dyn AnyTypedEnvelope> = Box::new(proto::TypedEnvelope {
        sender_id: proto::PeerId::from_u64(0),
        original_sender_id: None,
        message_id: 1,
        payload: proto::UpdateProject {
            project_id: 5,
            worktrees: Vec::new(),
        },
        received_at: Instant::now(),
    });
    let handler_set = inner.message_handler_set();
    assert!(
        ProtoMessageHandlerSet::handle_message(handler_set, message, client, cx.to_async())
            .is_none()
    );
}

struct TestView;

#[gpui::test]
async fn an_lsp_answer_reaches_the_request_that_waits_for_it(cx: &mut TestAppContext) {
    let inner = RecordingClient::new();
    let client = AnyProtoClient::new(inner.clone());
    let answer = client.request_lsp(
        1,
        None,
        std::time::Duration::from_secs(5),
        cx.executor(),
        proto::GetHover::default(),
    );
    let lsp_request_id = match inner.sent_messages()[0].0.payload.as_ref() {
        Some(proto::envelope::Payload::LspQuery(query)) => query.lsp_request_id,
        payload => panic!("expected an LSP query, got {payload:?}"),
    };
    client.handle_lsp_response(TypedEnvelope {
        sender_id: proto::PeerId::from_u64(1),
        original_sender_id: None,
        message_id: 2,
        received_at: Instant::now(),
        payload: proto::LspQueryResponse {
            project_id: 1,
            peer_id: None,
            lsp_request_id,
            responses: vec![proto::LspResponse {
                server_id: 7,
                response: Some(proto::lsp_response::Response::GetHoverResponse(
                    proto::GetHoverResponse::default(),
                )),
            }],
        },
    });
    let answer = answer
        .await
        .expect("the request succeeds")
        .expect("the answer arrives in time");
    let servers: Vec<_> = answer
        .payload
        .iter()
        .map(|answer| answer.server_id)
        .collect();
    assert_eq!(servers, [7]);
}
