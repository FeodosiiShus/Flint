use crate::message_stream::{Message, MessageStream};
use crate::proto::error::{ErrorCode, ErrorCodeExt as _, ErrorExt as _};
use crate::proto::{self, EnvelopedMessage as _, PeerId, RpcError};
use crate::{ConnectionId, Peer};
use anyhow::anyhow;
use async_tungstenite::tungstenite::Message as Frame;
use futures::{SinkExt as _, StreamExt as _, executor::block_on};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[test]
fn ids_times_and_nonces_survive_their_wire_form() {
    let peer = PeerId {
        owner_id: 0x1234_5678,
        id: 0x9abc_def0,
    };
    assert_eq!(peer.as_u64(), 0x1234_5678_9abc_def0);
    assert_eq!(PeerId::from_u64(peer.as_u64()), peer);

    let time = UNIX_EPOCH + Duration::new(123_456, 789);
    assert_eq!(SystemTime::from(proto::Timestamp::from(time)), time);
    let before_the_epoch = proto::Timestamp::from(UNIX_EPOCH - Duration::from_secs(5));
    assert_eq!(SystemTime::from(before_the_epoch), UNIX_EPOCH);

    let value = 0x1234_5678_9abc_def0_fedc_ba98_7654_3210_u128;
    assert_eq!(u128::from(proto::Nonce::from(value)), value);
}

#[test]
fn an_error_keeps_its_code_message_and_tags_over_the_wire() {
    let sent = ErrorCode::NoSuchProject
        .message("project missing".to_string())
        .with_tag("id", "42")
        .to_proto();
    let received = RpcError::from_proto(&sent, "JoinProject").cloned();
    assert_eq!(received.error_code(), ErrorCode::NoSuchProject);
    assert_eq!(received.error_tag("id"), Some("42"));
    let text = received.to_string();
    assert!(
        text.contains("RPC request JoinProject failed: project missing"),
        "{text}"
    );

    let plain = anyhow!("line one\nline two").to_proto();
    assert_eq!(plain.code, ErrorCode::Internal as i32);
    assert_eq!(plain.message, "line one line two");
}

#[test]
fn a_large_update_is_sent_in_chunks_that_together_hold_all_of_it() {
    let update = proto::UpdateWorktree {
        updated_entries: vec![proto::Entry::default(); 5],
        removed_entries: vec![1, 2, 3],
        removed_repositories: vec![99],
        is_last_update: true,
        ..Default::default()
    };
    let chunks: Vec<_> = proto::split_worktree_update(update).collect();
    let summary: Vec<_> = chunks
        .iter()
        .map(|chunk| (chunk.removed_repositories.len(), chunk.is_last_update))
        .collect();
    assert_eq!(summary, [(0, false), (0, false), (1, true)]);
    let updated: usize = chunks.iter().map(|chunk| chunk.updated_entries.len()).sum();
    assert_eq!(updated, 5);
    let removed: Vec<_> = chunks
        .iter()
        .flat_map(|chunk| chunk.removed_entries.clone())
        .collect();
    assert_eq!(removed, [1, 2, 3]);

    let update = proto::UpdateRepository {
        updated_statuses: vec![proto::StatusEntry::default(); 5],
        removed_statuses: vec!["a".into(), "b".into(), "c".into()],
        branch_list: vec![proto::Branch::default()],
        ..Default::default()
    };
    let chunks: Vec<_> = proto::split_repository_update(update).collect();
    let summary: Vec<_> = chunks
        .iter()
        .map(|chunk| (chunk.branch_list.len(), chunk.is_last_update))
        .collect();
    assert_eq!(summary, [(0, false), (0, false), (0, false), (1, true)]);
    let updated: usize = chunks
        .iter()
        .map(|chunk| chunk.updated_statuses.len())
        .sum();
    let removed: usize = chunks
        .iter()
        .map(|chunk| chunk.removed_statuses.len())
        .sum();
    assert_eq!((updated, removed), (5, 3));

    let empty: Vec<_> = proto::split_repository_update(Default::default()).collect();
    assert_eq!(empty.len(), 1);
}

#[test]
fn a_stream_reads_what_was_written_and_reports_a_broken_connection() {
    let (sender, receiver) = futures::channel::mpsc::unbounded::<Frame>();
    let envelope = proto::Test { id: 987 }.into_envelope(11, Some(4), None);
    let mut writer = MessageStream::new(sender.clone().sink_map_err(|_| anyhow!("closed")));
    assert!(sender.unbounded_send(Frame::Text("ignored".into())).is_ok());
    assert!(block_on(writer.write(Message::Envelope(envelope.clone()))).is_ok());

    let mut reader = MessageStream::new(receiver.map(anyhow::Ok));
    let read = block_on(reader.read()).map(|(message, _)| message);
    assert!(
        matches!(&read, Ok(Message::Envelope(read)) if *read == envelope),
        "{read:?}"
    );

    for frame in [
        Some(Frame::Close(None)),
        Some(Frame::Binary(vec![1].into())),
        None,
    ] {
        let (sender, receiver) = futures::channel::mpsc::unbounded::<Frame>();
        if let Some(frame) = frame.clone() {
            assert!(sender.unbounded_send(frame).is_ok());
        }
        drop(sender);
        let mut reader = MessageStream::new(receiver.map(anyhow::Ok));
        assert!(block_on(reader.read()).is_err(), "{frame:?}");
    }
}

#[test]
fn pings_and_pongs_cross_the_stream_as_their_own_frames() {
    for (message, expected) in [
        (Message::Ping, Frame::Ping(Default::default())),
        (Message::Pong, Frame::Pong(Default::default())),
    ] {
        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<Frame>();
        let mut writer = MessageStream::new(sender.sink_map_err(|_| anyhow!("closed")));
        assert!(block_on(writer.write(message)).is_ok(), "{expected:?}");
        let frame = block_on(receiver.next());
        assert_eq!(frame.as_ref(), Some(&expected));

        let frames = futures::stream::iter(frame.map(anyhow::Ok));
        let read = block_on(MessageStream::new(frames).read()).map(|(message, _)| message);
        let matches_frame = match &read {
            Ok(Message::Ping) => expected.is_ping(),
            Ok(Message::Pong) => expected.is_pong(),
            Ok(Message::Envelope(_)) | Err(_) => false,
        };
        assert!(matches_frame, "{expected:?}: {read:?}");
    }
}

#[test]
fn using_a_connection_that_is_gone_is_an_error() {
    let peer = Peer::new(0);
    let gone = ConnectionId { owner_id: 0, id: 3 };
    let errors = [
        peer.send(gone, proto::Ping {}).err(),
        block_on(peer.request(gone, proto::Ping {})).err(),
    ];
    for error in errors {
        let error = error.map(|error| error.to_string());
        assert_eq!(error.as_deref(), Some("no such connection: 0/3"));
    }
}

#[gpui::test]
async fn a_request_nobody_handles_fails_for_the_sender(cx: &mut gpui::TestAppContext) {
    let server = Peer::new(0);
    let client = Peer::new(0);
    let (client_side, server_side, _kill) = crate::Connection::in_memory(cx.executor());
    let (connection, client_io, mut client_incoming) =
        client.add_test_connection(client_side, cx.executor());
    let (sender, server_io, mut server_incoming) =
        server.add_test_connection(server_side, cx.executor());
    cx.executor().spawn(client_io).detach();
    cx.executor().spawn(server_io).detach();
    cx.executor()
        .spawn(async move { while client_incoming.next().await.is_some() {} })
        .detach();

    let reply = cx
        .executor()
        .spawn(client.request(connection, proto::Ping {}));
    let request = server_incoming.next().await.expect("the request arrives");
    let answered = server.respond_with_unhandled_message(
        sender,
        request.message_id(),
        request.payload_type_name(),
    );
    assert!(answered.is_ok(), "{answered:?}");
    let error = reply.await.err().map(|error| error.to_string());
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("message Ping was not handled")),
        "{error:?}"
    );
}
