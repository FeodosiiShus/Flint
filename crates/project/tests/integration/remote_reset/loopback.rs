//! Two proto clients wired to each other in memory, in place of a connection to a server.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

use anyhow::{Context as _, Result};
use futures::{
    FutureExt as _, StreamExt as _,
    channel::{mpsc, oneshot},
    future::BoxFuture,
};
use gpui::TestAppContext;
use parking_lot::Mutex;
use rpc::{
    AnyProtoClient, ProtoClient, ProtoMessageHandlerSet,
    proto::{self, Envelope, ErrorCodeExt as _, ErrorExt as _},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Server {
    Current,
    /// Answers `GitResetConfirmed` the way a server does that doesn't know the message.
    WithoutConfirmedReset,
}

struct Loopback {
    unknown_message: Option<&'static str>,
    handler_set: Mutex<ProtoMessageHandlerSet>,
    outgoing: mpsc::UnboundedSender<Envelope>,
    pending: Mutex<HashMap<u32, oneshot::Sender<Envelope>>>,
    next_id: AtomicU32,
}

impl Loopback {
    fn post(&self, envelope: Envelope) -> Result<()> {
        self.outgoing
            .unbounded_send(envelope)
            .context("the other side is gone")
    }

    fn next_id(&self) -> u32 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }
}

impl ProtoClient for Loopback {
    fn request(
        &self,
        mut envelope: Envelope,
        request_type: &'static str,
    ) -> BoxFuture<'static, Result<Envelope>> {
        envelope.id = self.next_id();
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().insert(envelope.id, sender);
        let posted = self.post(envelope);
        async move {
            posted?;
            let response = receiver.await?;
            if let Some(proto::envelope::Payload::Error(error)) = &response.payload {
                return Err(proto::RpcError::from_proto(error, request_type));
            }
            Ok(response)
        }
        .boxed()
    }

    fn send(&self, mut envelope: Envelope, _: &'static str) -> Result<()> {
        envelope.id = self.next_id();
        self.post(envelope)
    }

    fn send_response(&self, envelope: Envelope, _: &'static str) -> Result<()> {
        self.post(envelope)
    }

    fn message_handler_set(&self) -> &Mutex<ProtoMessageHandlerSet> {
        &self.handler_set
    }

    fn is_via_collab(&self) -> bool {
        false
    }
}

fn deliver(
    mut incoming: mpsc::UnboundedReceiver<Envelope>,
    receiver: Arc<Loopback>,
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        cx.spawn(async move |cx| {
            while let Some(envelope) = incoming.next().await {
                if let Some(request_id) = envelope.responding_to {
                    if let Some(sender) = receiver.pending.lock().remove(&request_id) {
                        sender.send(envelope).ok();
                    }
                    continue;
                }
                let message =
                    proto::build_typed_envelope(proto::PeerId::default(), Instant::now(), envelope)
                        .expect("message should have a payload");
                let name = message.payload_type_name();
                if receiver.unknown_message == Some(name) {
                    let error = proto::ErrorCode::Internal
                        .message(format!("message {name} was not handled"))
                        .to_proto();
                    let response = proto::EnvelopedMessage::into_envelope(
                        error,
                        0,
                        Some(message.message_id()),
                        None,
                    );
                    receiver.post(response).ok();
                    continue;
                }
                let handled = ProtoMessageHandlerSet::handle_message(
                    &receiver.handler_set,
                    message,
                    AnyProtoClient::new(receiver.clone()),
                    cx.clone(),
                );
                if let Some(handled) = handled {
                    cx.spawn(async move |_| {
                        handled.await.ok();
                    })
                    .detach();
                }
            }
        })
        .detach();
    });
}

/// Returns the clients of the two sides.
pub fn connect(server: Server, cx: &mut TestAppContext) -> (AnyProtoClient, AnyProtoClient) {
    let (to_server, from_client) = mpsc::unbounded();
    let (to_client, from_server) = mpsc::unbounded();
    let side = |outgoing, unknown_message| {
        Arc::new(Loopback {
            unknown_message,
            handler_set: Default::default(),
            outgoing,
            pending: Default::default(),
            next_id: AtomicU32::new(1),
        })
    };
    let unknown_to_server =
        (server == Server::WithoutConfirmedReset).then_some("GitResetConfirmed");
    let client = side(to_server, None);
    let server = side(to_client, unknown_to_server);
    deliver(from_server, client.clone(), cx);
    deliver(from_client, server.clone(), cx);
    (AnyProtoClient::new(client), AnyProtoClient::new(server))
}
