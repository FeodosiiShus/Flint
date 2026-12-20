use crate::message_stream::MessageStream;
use crate::proto::error::{ErrorCode, ErrorCodeExt as _, ErrorExt as _};
use crate::proto::{
    self, AnyTypedEnvelope, EnvelopedMessage as _, PeerId, RpcError, TypedEnvelope,
};
use crate::{Connection, ConnectionId, PROTOCOL_VERSION, Peer, RECEIVE_TIMEOUT};
use anyhow::anyhow;
use async_tungstenite::tungstenite::Message as WebSocketMessage;
use futures::{SinkExt as _, StreamExt as _};
use std::cmp::Ordering as CmpOrdering;
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

macro_rules! protocol_message_tests {
    ($(($ty:ident, $priority:ident)),+ $(,)?) => {
        $(
            #[allow(non_snake_case)]
            mod $ty {
                use crate::proto;

                #[test]
                fn name_constant_matches_message_type() {
                    assert_eq!(
                        <proto::$ty as proto::EnvelopedMessage>::NAME,
                        stringify!($ty)
                    );
                }

                #[test]
                fn priority_matches_contract() {
                    assert!(matches!(
                        <proto::$ty as proto::EnvelopedMessage>::PRIORITY,
                        proto::MessagePriority::$priority
                    ));
                }

                #[test]
                fn into_envelope_sets_all_metadata() {
                    let original_sender = proto::PeerId::from_u64(0x0000_0009_0000_0003);
                    let envelope = <proto::$ty as proto::EnvelopedMessage>::into_envelope(
                        proto::$ty::default(),
                        77,
                        Some(11),
                        Some(original_sender),
                    );
                    assert_eq!(envelope.id, 77);
                    assert_eq!(envelope.responding_to, Some(11));
                    assert_eq!(envelope.original_sender_id, Some(original_sender));
                    assert!(matches!(
                        envelope.payload,
                        Some(proto::envelope::Payload::$ty(_))
                    ));
                }

                #[test]
                fn from_envelope_roundtrips_default_payload() {
                    let value = proto::$ty::default();
                    let envelope = <proto::$ty as proto::EnvelopedMessage>::into_envelope(
                        value.clone(),
                        5,
                        Some(2),
                        None,
                    );
                    assert_eq!(
                        <proto::$ty as proto::EnvelopedMessage>::from_envelope(envelope),
                        Some(value)
                    );
                }

                #[test]
                fn from_envelope_rejects_missing_payload() {
                    let envelope = proto::Envelope {
                        payload: None,
                        ..Default::default()
                    };
                    assert!(<proto::$ty as proto::EnvelopedMessage>::from_envelope(envelope)
                        .is_none());
                }

                #[test]
                fn envelope_encoding_roundtrips_through_buffer() {
                    let envelope = <proto::$ty as proto::EnvelopedMessage>::into_envelope(
                        proto::$ty::default(),
                        1234,
                        Some(9),
                        Some(proto::PeerId::from_u64(55)),
                    );
                    let mut buffer = Vec::new();
                    envelope.encode_to_buffer(&mut buffer).unwrap();
                    assert_eq!(envelope.encoded_size(), buffer.len());
                    let decoded = proto::Envelope::decode_from_slice(&buffer).unwrap();
                    assert_eq!(decoded, envelope);
                }
            }
        )+
    };
}

protocol_message_tests!(
    (Ack, Foreground),
    (ActivateToolchain, Foreground),
    (AddNotification, Foreground),
    (AddWorktree, Foreground),
    (BlameBuffer, Foreground),
    (BufferReloaded, Foreground),
    (BufferSaved, Foreground),
    (CancelLanguageServerWork, Foreground),
    (CloseBuffer, Foreground),
    (CopyProjectEntry, Foreground),
    (CreateBufferForPeer, Foreground),
    (CreateFileForPeer, Foreground),
    (CreateImageForPeer, Foreground),
    (CreateProjectEntry, Foreground),
    (DeleteNotification, Foreground),
    (DeleteProjectEntry, Foreground),
    (EndStream, Foreground),
    (Error, Foreground),
    (ExpandProjectEntry, Foreground),
    (FuzzySearchUsers, Foreground),
    (GetUsers, Foreground),
    (Hello, Foreground),
    (LanguageServerLog, Foreground),
    (ListToolchains, Foreground),
    (MarkNotificationRead, Foreground),
    (OpenNewBuffer, Foreground),
    (OpenServerSettings, Foreground),
    (Ping, Foreground),
    (SaveBuffer, Foreground),
    (Test, Foreground),
    (UpdateBuffer, Foreground),
    (UpdateProject, Foreground),
    (UpdateWorktree, Foreground),
    (UsersResponse, Foreground),
    (ApplyCodeAction, Background),
    (ApplyCompletionAdditionalEdits, Background),
    (BlameBufferAtRevision, Background),
    (BreakpointsForFile, Background),
    (CheckForPushedCommits, Background),
    (DownloadFileByPath, Background),
    (FindSearchCandidates, Background),
    (FormatBuffers, Foreground),
    (GetBlobContent, Background),
    (GetCodeActions, Background),
    (GetCodeLens, Background),
    (GetCompletions, Background),
    (GetDeclaration, Background),
    (GetDefaultBranch, Background),
    (GetDefinition, Background),
    (GetDocumentColor, Background),
    (GetDocumentDiagnostics, Background),
    (GetDocumentHighlights, Background),
    (GetDocumentLinks, Background),
    (GetDocumentSymbols, Background),
    (GetFoldingRanges, Background),
    (GetHover, Background),
    (GetImplementation, Background),
    (GetIncomingCalls, Background),
    (GetOutgoingCalls, Background),
    (GetReferences, Background),
    (GetSignatureHelp, Background),
    (GetTypeDefinition, Background),
    (GitGetBranches, Background),
    (InlayHints, Background),
    (InstallExtension, Background),
    (LspQuery, Background),
    (SemanticTokens, Background),
    (Stage, Background),
    (SyncExtensions, Background),
);

macro_rules! peer_id_cases {
    ($(($module:ident, $owner:expr, $id:expr, $packed:expr)),+ $(,)?) => {
        $(
            mod $module {
                use crate::proto::PeerId;

                #[test]
                fn from_u64_splits_owner_and_id() {
                    let peer_id = PeerId::from_u64($packed);
                    assert_eq!(peer_id.owner_id, $owner);
                    assert_eq!(peer_id.id, $id);
                }

                #[test]
                fn as_u64_packs_owner_and_id() {
                    let peer_id = PeerId { owner_id: $owner, id: $id };
                    assert_eq!(peer_id.as_u64(), $packed);
                }

                #[test]
                fn u64_roundtrip_preserves_peer_id() {
                    let peer_id = PeerId::from_u64($packed);
                    assert_eq!(peer_id.as_u64(), $packed);
                    assert_eq!(PeerId::from_u64(peer_id.as_u64()), peer_id);
                }

                #[test]
                fn display_formats_owner_slash_id() {
                    let peer_id = PeerId { owner_id: $owner, id: $id };
                    assert_eq!(peer_id.to_string(), format!("{}/{}", $owner, $id));
                }
            }
        )+
    };
}

peer_id_cases!(
    (peer_zero, 0u32, 0u32, 0u64),
    (peer_low_one, 0u32, 1u32, 1u64),
    (peer_high_one, 1u32, 0u32, 4_294_967_296u64),
    (peer_one_one, 1u32, 1u32, 4_294_967_297u64),
    (peer_two_three, 2u32, 3u32, 8_589_934_595u64),
    (peer_ten_three, 10u32, 3u32, 42_949_672_963u64),
    (
        peer_mixed,
        0x1234_5678u32,
        0x9abc_def0u32,
        0x1234_5678_9abc_def0u64
    ),
    (peer_max, u32::MAX, u32::MAX, u64::MAX),
    (peer_high_max, u32::MAX, 0u32, 0xffff_ffff_0000_0000u64),
    (peer_low_max, 0u32, u32::MAX, 4_294_967_295u64),
);

macro_rules! connection_id_cases {
    ($(($module:ident, $owner:expr, $id:expr)),+ $(,)?) => {
        $(
            mod $module {
                use crate::proto::PeerId;
                use crate::ConnectionId;
                use std::cmp::Ordering as CmpOrdering;

                #[test]
                fn display_formats_owner_slash_id() {
                    let connection_id = ConnectionId { owner_id: $owner, id: $id };
                    assert_eq!(connection_id.to_string(), format!("{}/{}", $owner, $id));
                }

                #[test]
                fn converts_to_and_from_peer_id() {
                    let connection_id = ConnectionId { owner_id: $owner, id: $id };
                    let peer_id: PeerId = connection_id.into();
                    assert_eq!(peer_id, PeerId { owner_id: $owner, id: $id });
                    assert_eq!(ConnectionId::from(peer_id), connection_id);
                }

                #[test]
                fn ordering_compares_owner_then_id() {
                    let connection_id = ConnectionId { owner_id: $owner, id: $id };
                    assert_eq!(connection_id.cmp(&connection_id), CmpOrdering::Equal);
                    assert!(connection_id >= connection_id);
                }
            }
        )+
    };
}

connection_id_cases!(
    (connection_zero, 0u32, 0u32),
    (connection_one_zero, 1u32, 0u32),
    (connection_zero_one, 0u32, 1u32),
    (connection_one_one, 1u32, 1u32),
    (connection_high, 0xffff_ffffu32, 0xffff_ffffu32),
);

#[test]
fn protocol_version_constant_is_stable() {
    assert_eq!(PROTOCOL_VERSION, 68);
}

#[test]
fn receive_timeout_is_ten_seconds() {
    assert_eq!(RECEIVE_TIMEOUT, Duration::from_secs(10));
}

#[test]
fn connection_id_hash_tracks_equality() {
    let mut set = HashSet::new();
    set.insert(ConnectionId { owner_id: 1, id: 2 });
    assert!(set.contains(&ConnectionId { owner_id: 1, id: 2 }));
    assert!(!set.contains(&ConnectionId { owner_id: 2, id: 1 }));
}

#[test]
fn connection_id_orders_by_owner_before_id() {
    let lower_owner = ConnectionId {
        owner_id: 1,
        id: 100,
    };
    let higher_owner = ConnectionId { owner_id: 2, id: 0 };
    assert!(lower_owner < higher_owner);
    let lower_id = ConnectionId { owner_id: 1, id: 1 };
    let higher_id = ConnectionId { owner_id: 1, id: 2 };
    assert!(lower_id < higher_id);
}

#[test]
fn peer_id_ordering_compares_owner_then_id() {
    assert!(PeerId { owner_id: 1, id: 0 } < PeerId { owner_id: 1, id: 1 });
    assert!(
        PeerId {
            owner_id: 1,
            id: 99
        } < PeerId { owner_id: 2, id: 0 }
    );
    assert_eq!(
        PeerId { owner_id: 3, id: 4 }.partial_cmp(&PeerId { owner_id: 3, id: 4 }),
        Some(CmpOrdering::Equal)
    );
}

#[test]
fn typed_envelope_receipt_copies_sender_and_message_id() {
    let envelope = TypedEnvelope {
        sender_id: PeerId::from_u64(77),
        original_sender_id: None,
        message_id: 42,
        payload: proto::Ping {},
        received_at: Instant::now(),
    };
    let receipt = envelope.receipt();
    assert_eq!(receipt.sender_id, PeerId::from_u64(77));
    assert_eq!(receipt.message_id, 42);
}

#[test]
fn typed_envelope_original_sender_id_returns_value_when_present() {
    let envelope = TypedEnvelope {
        sender_id: PeerId::from_u64(1),
        original_sender_id: Some(PeerId::from_u64(9)),
        message_id: 1,
        payload: proto::Ping {},
        received_at: Instant::now(),
    };
    assert_eq!(
        TypedEnvelope::original_sender_id(&envelope).unwrap(),
        PeerId::from_u64(9)
    );
}

#[test]
fn typed_envelope_original_sender_id_errors_when_absent() {
    let envelope = TypedEnvelope {
        sender_id: PeerId::from_u64(1),
        original_sender_id: None,
        message_id: 1,
        payload: proto::Ping {},
        received_at: Instant::now(),
    };
    assert!(TypedEnvelope::original_sender_id(&envelope).is_err());
}

#[test]
fn any_typed_envelope_reports_foreground_payload_metadata() {
    let boxed: Box<dyn AnyTypedEnvelope> = Box::new(TypedEnvelope {
        sender_id: PeerId::from_u64(0x0000_0002_0000_0003),
        original_sender_id: Some(PeerId::from_u64(4)),
        message_id: 88,
        payload: proto::Ping {},
        received_at: Instant::now(),
    });
    assert_eq!(boxed.payload_type_name(), "Ping");
    assert_eq!(boxed.sender_id(), PeerId::from_u64(0x0000_0002_0000_0003));
    assert_eq!(boxed.original_sender_id(), Some(PeerId::from_u64(4)));
    assert_eq!(boxed.message_id(), 88);
    assert!(!boxed.is_background());
}

#[test]
fn any_typed_envelope_reports_background_payload_metadata() {
    let boxed: Box<dyn AnyTypedEnvelope> = Box::new(TypedEnvelope {
        sender_id: PeerId::from_u64(5),
        original_sender_id: None,
        message_id: 9,
        payload: proto::GetHover::default(),
        received_at: Instant::now(),
    });
    assert_eq!(boxed.payload_type_name(), "GetHover");
    assert!(boxed.is_background());
}

#[test]
fn any_typed_envelope_payload_type_id_matches_concrete_type() {
    let boxed: Box<dyn AnyTypedEnvelope> = Box::new(TypedEnvelope {
        sender_id: PeerId::from_u64(0),
        original_sender_id: None,
        message_id: 0,
        payload: proto::Test { id: 5 },
        received_at: Instant::now(),
    });
    assert_eq!(
        boxed.payload_type_id(),
        std::any::TypeId::of::<proto::Test>()
    );
}

#[test]
fn any_typed_envelope_can_downcast_back_to_typed_envelope() {
    let boxed: Box<dyn AnyTypedEnvelope> = Box::new(TypedEnvelope {
        sender_id: PeerId::from_u64(2),
        original_sender_id: None,
        message_id: 3,
        payload: proto::Test { id: 99 },
        received_at: Instant::now(),
    });
    let downcasted = boxed
        .into_any()
        .downcast::<TypedEnvelope<proto::Test>>()
        .unwrap();
    assert_eq!(downcasted.payload.id, 99);
    assert_eq!(downcasted.message_id, 3);
}

#[test]
fn build_typed_envelope_returns_none_without_payload() {
    let envelope = proto::Envelope {
        payload: None,
        ..Default::default()
    };
    assert!(proto::build_typed_envelope(PeerId::from_u64(0), Instant::now(), envelope).is_none());
}

#[test]
fn build_typed_envelope_preserves_original_sender_and_message_id() {
    let envelope = proto::Envelope {
        id: 55,
        responding_to: None,
        original_sender_id: Some(PeerId::from_u64(12)),
        ack_id: None,
        payload: Some(proto::envelope::Payload::Ping(proto::Ping {})),
    };
    let typed = proto::build_typed_envelope(PeerId::from_u64(3), Instant::now(), envelope).unwrap();
    assert_eq!(typed.sender_id(), PeerId::from_u64(3));
    assert_eq!(typed.original_sender_id(), Some(PeerId::from_u64(12)));
    assert_eq!(typed.message_id(), 55);
    assert_eq!(typed.payload_type_name(), "Ping");
}

#[test]
fn rpc_error_from_proto_preserves_code_message_and_tags() {
    let proto_error = proto::Error {
        code: ErrorCode::Forbidden as i32,
        message: "denied".to_string(),
        tags: vec!["reason=policy".to_string()],
    };
    let error = RpcError::from_proto(&proto_error, "GetUsers");
    assert_eq!(error.error_code(), ErrorCode::Forbidden);
    assert_eq!(error.error_tag("reason"), Some("policy"));
    let rpc = error.downcast_ref::<RpcError>().unwrap();
    assert_eq!(rpc.raw_message(), "denied");
    assert!(
        error
            .to_string()
            .contains("RPC request GetUsers failed: denied")
    );
    assert!(error.to_string().contains("reason=policy"));
}

#[test]
fn rpc_error_message_builder_replaces_message() {
    let rpc = ErrorCode::Internal.message("boom".to_string());
    assert_eq!(rpc.raw_message(), "boom");
    assert_eq!(rpc.to_string(), "boom");
}

#[test]
fn rpc_error_tag_builder_appends_tags() {
    let rpc = ErrorCode::Internal
        .message("failure".to_string())
        .with_tag("first", "1")
        .with_tag("second", "2");
    assert_eq!(rpc.error_tag("first"), Some("1"));
    assert_eq!(rpc.error_tag("second"), Some("2"));
    assert_eq!(rpc.error_tag("missing"), None);
    assert!(rpc.to_string().contains("first=1 second=2"));
}

#[test]
fn rpc_error_to_proto_roundtrips_fields() {
    let rpc = ErrorCode::NoSuchProject
        .message("project missing".to_string())
        .with_tag("id", "42");
    let proto_error = rpc.to_proto();
    assert_eq!(proto_error.code, ErrorCode::NoSuchProject as i32);
    assert_eq!(proto_error.message, "project missing");
    assert_eq!(proto_error.tags, vec!["id=42".to_string()]);
}

#[test]
fn rpc_error_from_error_code_uses_debug_name_as_message() {
    let rpc: RpcError = ErrorCode::RateLimitExceeded.into();
    assert_eq!(rpc.raw_message(), "RateLimitExceeded");
    assert_eq!(rpc.error_code(), ErrorCode::RateLimitExceeded);
}

#[test]
fn anyhow_error_from_error_code_downcasts_to_rpc_error() {
    let error: anyhow::Error = ErrorCode::Disconnected.into();
    assert_eq!(error.error_code(), ErrorCode::Disconnected);
    assert!(error.downcast_ref::<RpcError>().is_some());
}

#[test]
fn error_code_ext_anyhow_wraps_code() {
    let error = ErrorCode::Forbidden.anyhow();
    assert_eq!(error.error_code(), ErrorCode::Forbidden);
}

#[test]
fn plain_anyhow_error_reports_internal_code() {
    let error = anyhow!("plain failure");
    assert_eq!(error.error_code(), ErrorCode::Internal);
    assert_eq!(error.error_tag("anything"), None);
}

#[test]
fn plain_anyhow_error_to_proto_flattens_multiline_message() {
    let error = anyhow!("line one\nline two");
    let proto_error = error.to_proto();
    assert_eq!(proto_error.code, ErrorCode::Internal as i32);
    assert_eq!(proto_error.message, "line one line two");
}

#[test]
fn plain_anyhow_error_cloned_keeps_message() {
    let error = anyhow!("clone me");
    let cloned = error.cloned();
    assert!(cloned.to_string().contains("clone me"));
    assert_eq!(cloned.error_code(), ErrorCode::Internal);
}

#[test]
fn rpc_error_cloned_retains_structured_data() {
    let rpc = ErrorCode::SignedOut
        .message("not signed in".to_string())
        .with_tag("source", "test");
    let error: anyhow::Error = rpc.clone().into();
    let cloned = error.cloned();
    assert_eq!(cloned.error_code(), ErrorCode::SignedOut);
    assert_eq!(cloned.error_tag("source"), Some("test"));
}

#[test]
fn rpc_error_source_is_none() {
    let rpc = ErrorCode::Internal.message("x".to_string());
    assert!(std::error::Error::source(&rpc).is_none());
}

#[test]
fn timestamp_converts_to_system_time() {
    let timestamp = proto::Timestamp {
        seconds: 10,
        nanos: 500,
    };
    assert_eq!(
        SystemTime::from(timestamp),
        UNIX_EPOCH + Duration::new(10, 500)
    );
}

#[test]
fn system_time_before_epoch_converts_to_zero_timestamp() {
    let before = UNIX_EPOCH - Duration::from_secs(5);
    let timestamp: proto::Timestamp = before.into();
    assert_eq!(timestamp.seconds, 0);
    assert_eq!(timestamp.nanos, 0);
}

#[test]
fn system_time_roundtrips_through_timestamp() {
    let time = UNIX_EPOCH + Duration::new(123_456, 789);
    let timestamp: proto::Timestamp = time.into();
    assert_eq!(timestamp.seconds, 123_456);
    assert_eq!(timestamp.nanos, 789);
    assert_eq!(SystemTime::from(timestamp), time);
}

#[test]
fn nonce_roundtrips_through_u128() {
    let value = 0x1234_5678_9abc_def0_fedc_ba98_7654_3210u128;
    let nonce: proto::Nonce = value.into();
    assert_eq!(nonce.upper_half, 0x1234_5678_9abc_def0);
    assert_eq!(nonce.lower_half, 0xfedc_ba98_7654_3210);
    assert_eq!(u128::from(nonce), value);
}

#[test]
fn nonce_zero_roundtrips() {
    let nonce: proto::Nonce = 0u128.into();
    assert_eq!(nonce.upper_half, 0);
    assert_eq!(nonce.lower_half, 0);
    assert_eq!(u128::from(nonce), 0);
}

#[test]
fn lsp_query_without_request_reports_unknown_and_write() {
    let query = proto::LspQuery {
        project_id: 1,
        server_id: None,
        lsp_request_id: 0,
        request: None,
    };
    assert_eq!(
        query.query_name_and_write_permissions(),
        ("<unknown>", true)
    );
}

#[test]
fn lsp_query_get_hover_name_and_permissions() {
    let query = proto::LspQuery {
        request: Some(proto::lsp_query::Request::GetHover(Default::default())),
        ..Default::default()
    };
    assert_eq!(
        query.query_name_and_write_permissions(),
        ("GetHover", false)
    );
}

#[test]
fn lsp_query_get_code_actions_name_and_permissions() {
    let query = proto::LspQuery {
        request: Some(proto::lsp_query::Request::GetCodeActions(Default::default())),
        ..Default::default()
    };
    assert_eq!(
        query.query_name_and_write_permissions(),
        ("GetCodeActions", true)
    );
}

#[test]
fn lsp_query_get_code_lens_name_and_permissions() {
    let query = proto::LspQuery {
        request: Some(proto::lsp_query::Request::GetCodeLens(Default::default())),
        ..Default::default()
    };
    assert_eq!(
        query.query_name_and_write_permissions(),
        ("GetCodeLens", true)
    );
}

#[test]
fn lsp_query_get_signature_help_name_and_permissions() {
    let query = proto::LspQuery {
        request: Some(proto::lsp_query::Request::GetSignatureHelp(
            Default::default(),
        )),
        ..Default::default()
    };
    assert_eq!(
        query.query_name_and_write_permissions(),
        ("GetSignatureHelp", false)
    );
}

#[test]
fn lsp_query_get_references_name_and_permissions() {
    let query = proto::LspQuery {
        request: Some(proto::lsp_query::Request::GetReferences(Default::default())),
        ..Default::default()
    };
    assert_eq!(
        query.query_name_and_write_permissions(),
        ("GetReferences", false)
    );
}

#[test]
fn split_repository_update_preserves_branch_list_on_last_chunk() {
    let update = proto::UpdateRepository {
        updated_statuses: vec![proto::StatusEntry::default(); 5],
        removed_statuses: vec!["a".into(), "b".into(), "c".into()],
        branch_list: vec![proto::Branch {
            ref_name: "refs/heads/main".into(),
            ..Default::default()
        }],
        branch_list_error: Some("partial".into()),
        ..Default::default()
    };
    let chunks = proto::split_repository_update(update).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 4);
    assert!(chunks[0].branch_list.is_empty());
    assert!(chunks[1].branch_list.is_empty());
    assert!(chunks[2].branch_list.is_empty());
    assert_eq!(chunks[3].branch_list.len(), 1);
    assert_eq!(chunks[3].branch_list[0].ref_name, "refs/heads/main");
    assert_eq!(chunks[3].branch_list_error.as_deref(), Some("partial"));
}

#[test]
fn split_repository_update_marks_only_final_chunk_last() {
    let update = proto::UpdateRepository {
        updated_statuses: vec![proto::StatusEntry::default(); 3],
        ..Default::default()
    };
    let chunks = proto::split_repository_update(update).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 3);
    assert!(!chunks[0].is_last_update);
    assert!(!chunks[1].is_last_update);
    assert!(chunks[2].is_last_update);
}

#[test]
fn split_repository_update_splits_status_vectors() {
    let update = proto::UpdateRepository {
        updated_statuses: vec![proto::StatusEntry::default(); 5],
        removed_statuses: vec!["x".into(), "y".into(), "z".into()],
        ..Default::default()
    };
    let chunks = proto::split_repository_update(update).collect::<Vec<_>>();
    let updated_total = chunks
        .iter()
        .map(|chunk| chunk.updated_statuses.len())
        .sum::<usize>();
    let removed_total = chunks
        .iter()
        .map(|chunk| chunk.removed_statuses.len())
        .sum::<usize>();
    assert_eq!(updated_total, 5);
    assert_eq!(removed_total, 3);
    for chunk in &chunks[..chunks.len() - 1] {
        assert!(chunk.updated_statuses.len() <= proto::MAX_WORKTREE_UPDATE_MAX_CHUNK_SIZE);
        assert!(chunk.removed_statuses.len() <= proto::MAX_WORKTREE_UPDATE_MAX_CHUNK_SIZE);
    }
}

#[test]
fn split_repository_update_empty_produces_single_final_chunk() {
    let chunks =
        proto::split_repository_update(proto::UpdateRepository::default()).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0].is_last_update);
    assert!(chunks[0].updated_statuses.is_empty());
    assert!(chunks[0].removed_statuses.is_empty());
}

#[test]
fn split_worktree_update_splits_entries_and_removed_entries() {
    let update = proto::UpdateWorktree {
        project_id: 7,
        worktree_id: 9,
        root_name: "root".into(),
        updated_entries: vec![proto::Entry::default(); 5],
        removed_entries: vec![1, 2, 3],
        removed_repositories: vec![99],
        is_last_update: true,
        ..Default::default()
    };
    let chunks = proto::split_worktree_update(update).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 3);
    assert_eq!(
        chunks
            .iter()
            .map(|c| c.updated_entries.len())
            .sum::<usize>(),
        5
    );
    assert_eq!(
        chunks
            .iter()
            .flat_map(|c| c.removed_entries.clone())
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert!(chunks[0].removed_repositories.is_empty());
    assert!(chunks[1].removed_repositories.is_empty());
    assert_eq!(chunks[2].removed_repositories, vec![99]);
    assert!(!chunks[0].is_last_update);
    assert!(chunks[2].is_last_update);
}

#[test]
fn split_worktree_update_preserves_identity_fields() {
    let update = proto::UpdateWorktree {
        project_id: 3,
        worktree_id: 4,
        root_name: "workspace".into(),
        scan_id: 123,
        is_last_update: true,
        ..Default::default()
    };
    let chunks = proto::split_worktree_update(update).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].project_id, 3);
    assert_eq!(chunks[0].worktree_id, 4);
    assert_eq!(chunks[0].root_name, "workspace");
    assert_eq!(chunks[0].scan_id, 123);
    assert!(chunks[0].is_last_update);
}

#[test]
fn split_worktree_update_empty_done_flag_propagates() {
    let update = proto::UpdateWorktree {
        is_last_update: true,
        ..Default::default()
    };
    let chunks = proto::split_worktree_update(update).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0].is_last_update);
}

#[test]
fn split_worktree_update_empty_false_is_last_update() {
    let update = proto::UpdateWorktree::default();
    let chunks = proto::split_worktree_update(update).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 1);
    assert!(!chunks[0].is_last_update);
}

#[test]
fn proto_lsp_response_into_response_accepts_matching_envelope() {
    let boxed: Box<dyn AnyTypedEnvelope> = Box::new(TypedEnvelope {
        sender_id: PeerId::from_u64(1),
        original_sender_id: None,
        message_id: 2,
        payload: proto::GetHoverResponse::default(),
        received_at: Instant::now(),
    });
    let response = proto::ProtoLspResponse {
        server_id: 8,
        response: boxed,
    };
    let converted = response.into_response::<proto::GetHover>().unwrap();
    assert_eq!(converted.server_id, 8);
}

#[test]
fn proto_lsp_response_into_response_rejects_mismatched_envelope() {
    let boxed: Box<dyn AnyTypedEnvelope> = Box::new(TypedEnvelope {
        sender_id: PeerId::from_u64(1),
        original_sender_id: None,
        message_id: 2,
        payload: proto::Ping {},
        received_at: Instant::now(),
    });
    let response = proto::ProtoLspResponse {
        server_id: 1,
        response: boxed,
    };
    match response.into_response::<proto::GetHover>() {
        Ok(_) => panic!("mismatched envelope should not convert"),
        Err(error) => assert!(error.to_string().contains("cannot downcast LspResponse")),
    }
}

#[test]
fn message_stream_writes_ping_as_ping_frame() {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    let mut stream = MessageStream::new(tx.sink_map_err(|_| anyhow::anyhow!("closed")));
    futures::executor::block_on(stream.write(crate::message_stream::Message::Ping)).unwrap();
    let frame = futures::executor::block_on(rx.next()).unwrap();
    assert!(matches!(frame, WebSocketMessage::Ping(_)));
}

#[test]
fn message_stream_writes_pong_as_pong_frame() {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    let mut stream = MessageStream::new(tx.sink_map_err(|_| anyhow::anyhow!("closed")));
    futures::executor::block_on(stream.write(crate::message_stream::Message::Pong)).unwrap();
    let frame = futures::executor::block_on(rx.next()).unwrap();
    assert!(matches!(frame, WebSocketMessage::Pong(_)));
}

#[test]
fn message_stream_writes_envelope_as_binary_frame() {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    let mut stream = MessageStream::new(tx.sink_map_err(|_| anyhow::anyhow!("closed")));
    let envelope = proto::Ping {}.into_envelope(3, None, None);
    futures::executor::block_on(stream.write(crate::message_stream::Message::Envelope(envelope)))
        .unwrap();
    let frame = futures::executor::block_on(rx.next()).unwrap();
    assert!(matches!(frame, WebSocketMessage::Binary(_)));
}

#[test]
fn message_stream_reads_ping_frame() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    tx.unbounded_send(WebSocketMessage::Ping(Default::default()))
        .unwrap();
    let mut stream = MessageStream::new(rx.map(anyhow::Ok));
    let (message, _) = futures::executor::block_on(stream.read()).unwrap();
    assert!(matches!(message, crate::message_stream::Message::Ping));
}

#[test]
fn message_stream_reads_pong_frame() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    tx.unbounded_send(WebSocketMessage::Pong(Default::default()))
        .unwrap();
    let mut stream = MessageStream::new(rx.map(anyhow::Ok));
    let (message, _) = futures::executor::block_on(stream.read()).unwrap();
    assert!(matches!(message, crate::message_stream::Message::Pong));
}

#[test]
fn message_stream_close_frame_reports_connection_closed() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    tx.unbounded_send(WebSocketMessage::Close(None)).unwrap();
    let mut stream = MessageStream::new(rx.map(anyhow::Ok));
    let error = futures::executor::block_on(stream.read()).unwrap_err();
    assert!(error.to_string().contains("connection closed"));
}

#[test]
fn message_stream_empty_channel_reports_connection_closed() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    drop(tx);
    let mut stream = MessageStream::new(rx.map(anyhow::Ok));
    let error = futures::executor::block_on(stream.read()).unwrap_err();
    assert!(error.to_string().contains("connection closed"));
}

#[test]
fn message_stream_ignores_text_frames() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    tx.unbounded_send(WebSocketMessage::Text("ignored".into()))
        .unwrap();
    tx.unbounded_send(WebSocketMessage::Ping(Default::default()))
        .unwrap();
    let mut stream = MessageStream::new(rx.map(anyhow::Ok));
    let (message, _) = futures::executor::block_on(stream.read()).unwrap();
    assert!(matches!(message, crate::message_stream::Message::Ping));
}

#[test]
fn message_stream_malformed_binary_frame_errors() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    tx.unbounded_send(WebSocketMessage::Binary(vec![1, 2, 3].into()))
        .unwrap();
    let mut stream = MessageStream::new(rx.map(anyhow::Ok));
    assert!(futures::executor::block_on(stream.read()).is_err());
}

#[test]
fn message_stream_written_ping_reads_back_as_ping() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    let mut writer = MessageStream::new(tx.sink_map_err(|_| anyhow::anyhow!("closed")));
    futures::executor::block_on(writer.write(crate::message_stream::Message::Ping)).unwrap();
    let mut reader = MessageStream::new(rx.map(anyhow::Ok));
    let (message, _) = futures::executor::block_on(reader.read()).unwrap();
    assert!(matches!(message, crate::message_stream::Message::Ping));
}

#[test]
fn message_stream_envelope_roundtrip_preserves_payload() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    let envelope = proto::Test { id: 987 }.into_envelope(11, Some(4), Some(PeerId::from_u64(8)));
    let mut writer = MessageStream::new(tx.sink_map_err(|_| anyhow::anyhow!("closed")));
    futures::executor::block_on(
        writer.write(crate::message_stream::Message::Envelope(envelope.clone())),
    )
    .unwrap();
    let mut reader = MessageStream::new(rx.map(anyhow::Ok));
    let (message, _) = futures::executor::block_on(reader.read()).unwrap();
    match message {
        crate::message_stream::Message::Envelope(decoded) => assert_eq!(decoded, envelope),
        other => panic!("unexpected message {other:?}"),
    }
}

#[test]
fn message_stream_reads_multiple_envelopes_in_order() {
    let (tx, rx) = futures::channel::mpsc::unbounded::<WebSocketMessage>();
    let mut writer = MessageStream::new(tx.sink_map_err(|_| anyhow::anyhow!("closed")));
    for id in 1..=3u64 {
        let envelope = proto::Test { id }.into_envelope(id as u32, None, None);
        futures::executor::block_on(
            writer.write(crate::message_stream::Message::Envelope(envelope)),
        )
        .unwrap();
    }
    let mut reader = MessageStream::new(rx.map(anyhow::Ok));
    for expected in 1..=3u64 {
        let (message, _) = futures::executor::block_on(reader.read()).unwrap();
        match message {
            crate::message_stream::Message::Envelope(envelope) => {
                assert_eq!(envelope.id, expected as u32);
                assert_eq!(proto::Test::from_envelope(envelope).unwrap().id, expected);
            }
            other => panic!("unexpected message {other:?}"),
        }
    }
}

#[gpui::test]
async fn in_memory_connection_delivers_messages(cx: &mut gpui::TestAppContext) {
    let (mut a, mut b, killed) = Connection::in_memory(cx.executor());
    assert!(!killed.load(Ordering::SeqCst));
    a.send(WebSocketMessage::Ping(Default::default()))
        .await
        .unwrap();
    let received = b.rx.next().await.unwrap().unwrap();
    assert!(matches!(received, WebSocketMessage::Ping(_)));
}

#[gpui::test]
async fn in_memory_connection_send_fails_when_killed(cx: &mut gpui::TestAppContext) {
    let (mut a, _b, killed) = Connection::in_memory(cx.executor());
    killed.store(true, Ordering::SeqCst);
    let error = a
        .send(WebSocketMessage::Ping(Default::default()))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("connection lost"));
}

#[gpui::test]
async fn in_memory_connection_bidirectional_roundtrip(cx: &mut gpui::TestAppContext) {
    let (mut a, mut b, _killed) = Connection::in_memory(cx.executor());
    a.send(WebSocketMessage::Text("from-a".into()))
        .await
        .unwrap();
    let first = b.rx.next().await.unwrap().unwrap();
    assert_eq!(first, WebSocketMessage::Text("from-a".into()));
    b.send(WebSocketMessage::Text("from-b".into()))
        .await
        .unwrap();
    let second = a.rx.next().await.unwrap().unwrap();
    assert_eq!(second, WebSocketMessage::Text("from-b".into()));
}

#[gpui::test]
async fn in_memory_connection_preserves_message_order(cx: &mut gpui::TestAppContext) {
    let (mut a, mut b, _killed) = Connection::in_memory(cx.executor());
    for index in 0..5 {
        a.send(WebSocketMessage::Text(format!("m{index}").into()))
            .await
            .unwrap();
    }
    for index in 0..5 {
        let received = b.rx.next().await.unwrap().unwrap();
        assert_eq!(received, WebSocketMessage::Text(format!("m{index}").into()));
    }
}

#[test]
fn peer_new_reports_epoch_and_no_connections() {
    let peer = Peer::new(42);
    assert_eq!(peer.epoch(), 42);
    assert!(peer.connections.read().is_empty());
}

#[test]
fn peer_reset_updates_epoch() {
    let peer = Peer::new(1);
    peer.reset(9);
    assert_eq!(peer.epoch(), 9);
}

#[test]
fn peer_disconnect_missing_connection_is_noop() {
    let peer = Peer::new(0);
    peer.disconnect(ConnectionId { owner_id: 0, id: 5 });
    assert!(peer.connections.read().is_empty());
}

#[test]
fn peer_teardown_clears_empty_connections() {
    let peer = Peer::new(0);
    peer.teardown();
    assert!(peer.connections.read().is_empty());
}

#[test]
fn peer_request_on_missing_connection_errors() {
    let peer = Peer::new(3);
    let receiver = ConnectionId { owner_id: 3, id: 0 };
    let error = futures::executor::block_on(peer.request(receiver, proto::Ping {})).unwrap_err();
    assert_eq!(error.to_string(), "no such connection: 3/0");
}

#[test]
fn peer_request_envelope_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let receiver = ConnectionId { owner_id: 0, id: 7 };
    let error =
        futures::executor::block_on(peer.request_envelope(receiver, proto::Ping {})).unwrap_err();
    assert!(error.to_string().contains("no such connection: 0/7"));
}

#[test]
fn peer_forward_request_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let error = futures::executor::block_on(peer.forward_request(
        ConnectionId { owner_id: 1, id: 1 },
        ConnectionId { owner_id: 2, id: 2 },
        proto::Ping {},
    ))
    .unwrap_err();
    assert!(error.to_string().contains("no such connection: 2/2"));
}

#[test]
fn peer_request_dynamic_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let envelope = proto::Ping {}.into_envelope(0, None, None);
    let error = futures::executor::block_on(peer.request_dynamic(
        ConnectionId { owner_id: 0, id: 1 },
        envelope,
        "Ping",
    ))
    .unwrap_err();
    assert!(error.to_string().contains("no such connection: 0/1"));
}

#[test]
fn peer_request_stream_on_missing_connection_errors() {
    let peer = Peer::new(0);
    match futures::executor::block_on(
        peer.request_stream(ConnectionId { owner_id: 0, id: 2 }, proto::Test { id: 0 }),
    ) {
        Ok(_) => panic!("stream request on missing connection should fail"),
        Err(error) => assert!(error.to_string().contains("no such connection: 0/2")),
    }
}

#[test]
fn peer_send_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let error = peer
        .send(ConnectionId { owner_id: 0, id: 3 }, proto::Ping {})
        .unwrap_err();
    assert!(error.to_string().contains("no such connection: 0/3"));
}

#[test]
fn peer_send_dynamic_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let envelope = proto::Envelope::default();
    let error = peer
        .send_dynamic(ConnectionId { owner_id: 0, id: 4 }, envelope)
        .unwrap_err();
    assert!(error.to_string().contains("no such connection: 0/4"));
}

#[test]
fn peer_forward_send_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let error = peer
        .forward_send(
            ConnectionId { owner_id: 1, id: 1 },
            ConnectionId { owner_id: 0, id: 5 },
            proto::Ping {},
        )
        .unwrap_err();
    assert!(error.to_string().contains("no such connection: 0/5"));
}

#[test]
fn peer_respond_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let envelope = TypedEnvelope {
        sender_id: PeerId::from_u64(9),
        original_sender_id: None,
        message_id: 1,
        payload: proto::Ping {},
        received_at: Instant::now(),
    };
    let error = peer.respond(envelope.receipt(), proto::Ack {}).unwrap_err();
    assert!(error.to_string().contains("no such connection"));
}

#[test]
fn peer_end_stream_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let envelope = TypedEnvelope {
        sender_id: PeerId::from_u64(1),
        original_sender_id: None,
        message_id: 5,
        payload: proto::Test { id: 0 },
        received_at: Instant::now(),
    };
    let error = peer.end_stream(envelope.receipt()).unwrap_err();
    assert!(error.to_string().contains("no such connection"));
}

#[test]
fn peer_respond_with_error_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let envelope = TypedEnvelope {
        sender_id: PeerId::from_u64(1),
        original_sender_id: None,
        message_id: 5,
        payload: proto::Ping {},
        received_at: Instant::now(),
    };
    let proto_error = ErrorCode::Internal.message("failed".to_string()).to_proto();
    let error = peer
        .respond_with_error(envelope.receipt(), proto_error)
        .unwrap_err();
    assert!(error.to_string().contains("no such connection"));
}

#[test]
fn peer_respond_with_unhandled_message_on_missing_connection_errors() {
    let peer = Peer::new(0);
    let error = peer
        .respond_with_unhandled_message(ConnectionId { owner_id: 0, id: 8 }, 3, "Ping")
        .unwrap_err();
    assert!(error.to_string().contains("no such connection: 0/8"));
}

#[test]
fn peer_pending_stream_request_count_missing_connection_is_none() {
    let peer = Peer::new(0);
    assert_eq!(
        peer.pending_stream_request_count(ConnectionId {
            owner_id: 0,
            id: 99
        }),
        None
    );
}

#[test]
fn lsp_request_id_equality_hash_and_copy() {
    let id = proto::LspRequestId(7);
    let copied = id;
    assert_eq!(id, copied);
    let mut set = HashSet::new();
    set.insert(id);
    assert!(set.contains(&proto::LspRequestId(7)));
    assert!(!set.contains(&proto::LspRequestId(8)));
}

#[test]
fn remote_server_peer_and_project_constants_are_zero() {
    assert_eq!(proto::REMOTE_SERVER_PEER_ID, PeerId { owner_id: 0, id: 0 });
    assert_eq!(proto::REMOTE_SERVER_PROJECT_ID, 0);
}

#[test]
fn split_worktree_update_ignores_repositories_with_empty_status_lists() {
    let update = proto::UpdateWorktree {
        updated_repositories: vec![proto::RepositoryEntry {
            repository_id: 1,
            updated_statuses: vec![proto::StatusEntry::default(); 3],
            removed_statuses: vec!["r".into(); 2],
            ..Default::default()
        }],
        is_last_update: true,
        ..Default::default()
    };
    let chunks = proto::split_worktree_update(update).collect::<Vec<_>>();
    assert!(chunks.len() >= 2);
    assert_eq!(
        chunks
            .iter()
            .map(|chunk| chunk.updated_repositories.len())
            .sum::<usize>(),
        chunks.len()
    );
    assert!(chunks.last().unwrap().is_last_update);
}

#[test]
fn split_worktree_update_single_entry_produces_single_chunk() {
    let update = proto::UpdateWorktree {
        updated_entries: vec![proto::Entry::default()],
        is_last_update: true,
        ..Default::default()
    };
    let chunks = proto::split_worktree_update(update).collect::<Vec<_>>();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].updated_entries.len(), 1);
    assert!(chunks[0].is_last_update);
}
