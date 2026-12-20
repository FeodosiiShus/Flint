use super::*;
use gpui::SharedUri;
use std::cmp::Ordering;
use std::collections::HashSet;

fn collaborator_proto() -> proto::Collaborator {
    proto::Collaborator {
        peer_id: Some(proto::PeerId::from_u64(11)),
        replica_id: 5,
        user_id: 42,
        is_host: true,
        committer_name: Some("Committer".to_string()),
        committer_email: Some("committer@example.com".to_string()),
        ..Default::default()
    }
}

macro_rules! status_tests {
    ($(($variant:ident, $make:expr, $connected:expr, $was:expr, $signing:expr, $signed_out:expr)),+ $(,)?) => {
        $(
            #[allow(non_snake_case)]
            mod $variant {

                #[test]
                fn is_connected_matches_state() {
                    let status = $make;
                    assert_eq!(status.is_connected(), $connected);
                }

                #[test]
                fn was_connected_matches_state() {
                    let status = $make;
                    assert_eq!(status.was_connected(), $was);
                }

                #[test]
                fn is_or_was_connected_combines_both_predicates() {
                    let status = $make;
                    assert_eq!(status.is_or_was_connected(), $connected || $was);
                }

                #[test]
                fn is_signing_in_matches_state() {
                    let status = $make;
                    assert_eq!(status.is_signing_in(), $signing);
                }

                #[test]
                fn is_signed_out_matches_state() {
                    let status = $make;
                    assert_eq!(status.is_signed_out(), $signed_out);
                }

                #[test]
                fn debug_output_names_variant() {
                    let status = $make;
                    let debug = format!("{:?}", status);
                    assert!(debug.contains(stringify!($variant)), "debug was {debug}");
                }

                #[test]
                fn copy_preserves_equality() {
                    let status = $make;
                    let copied = status;
                    assert_eq!(status, copied);
                    let cloned = status.clone();
                    assert_eq!(copied, cloned);
                }
            }
        )+
    };
}

status_tests!(
    (
        SignedOut,
        crate::Status::SignedOut,
        false,
        false,
        false,
        true
    ),
    (
        UpgradeRequired,
        crate::Status::UpgradeRequired,
        false,
        false,
        false,
        true
    ),
    (
        Authenticating,
        crate::Status::Authenticating,
        false,
        false,
        true,
        false
    ),
    (
        Authenticated,
        crate::Status::Authenticated,
        false,
        false,
        false,
        false
    ),
    (
        AuthenticationError,
        crate::Status::AuthenticationError,
        false,
        false,
        false,
        false
    ),
    (
        Connecting,
        crate::Status::Connecting,
        false,
        false,
        true,
        false
    ),
    (
        ConnectionError,
        crate::Status::ConnectionError,
        false,
        false,
        false,
        false
    ),
    (
        Connected,
        crate::Status::Connected {
            peer_id: crate::proto::PeerId::from_u64(9),
            connection_id: crate::ConnectionId { owner_id: 3, id: 7 },
        },
        true,
        false,
        false,
        false
    ),
    (
        ConnectionLost,
        crate::Status::ConnectionLost,
        false,
        true,
        false,
        false
    ),
    (
        Reauthenticating,
        crate::Status::Reauthenticating,
        false,
        true,
        true,
        false
    ),
    (
        Reauthenticated,
        crate::Status::Reauthenticated,
        false,
        true,
        false,
        false
    ),
    (
        Reconnecting,
        crate::Status::Reconnecting,
        false,
        true,
        true,
        false
    ),
    (
        ReconnectionError,
        crate::Status::ReconnectionError {
            next_reconnection: std::time::Instant::now(),
        },
        false,
        false,
        false,
        false
    ),
);

#[test]
fn zed_url_scheme_constant_is_flint() {
    assert_eq!(ZED_URL_SCHEME, "flint");
}

#[test]
fn local_client_url_constant_uses_loopback() {
    assert_eq!(LOCAL_CLIENT_URL, "http://127.0.0.1");
}

#[test]
fn proxy_settings_from_settings_none_stays_none() {
    let content = SettingsContent::default();
    assert_eq!(ProxySettings::from_settings(&content).proxy, None);
}

#[test]
fn proxy_settings_from_settings_empty_string_becomes_none() {
    let mut content = SettingsContent::default();
    content.proxy = Some(String::new());
    assert_eq!(ProxySettings::from_settings(&content).proxy, None);
}

#[test]
fn proxy_settings_from_settings_whitespace_only_becomes_none() {
    let mut content = SettingsContent::default();
    content.proxy = Some(" \t\n ".to_string());
    assert_eq!(ProxySettings::from_settings(&content).proxy, None);
}

#[test]
fn proxy_settings_from_settings_trims_surrounding_whitespace() {
    let mut content = SettingsContent::default();
    content.proxy = Some("  http://127.0.0.1:10809  ".to_string());
    assert_eq!(
        ProxySettings::from_settings(&content).proxy.as_deref(),
        Some("http://127.0.0.1:10809")
    );
}

#[test]
fn proxy_settings_from_settings_preserves_internal_whitespace() {
    let mut content = SettingsContent::default();
    content.proxy = Some("http://host/a b".to_string());
    assert_eq!(
        ProxySettings::from_settings(&content).proxy.as_deref(),
        Some("http://host/a b")
    );
}

#[test]
fn proxy_settings_proxy_url_parses_valid_url() {
    let settings = ProxySettings {
        proxy: Some("http://proxy.example:8080".to_string()),
    };
    assert_eq!(
        settings.proxy_url().map(|url| url.to_string()),
        Some("http://proxy.example:8080/".to_string())
    );
}

#[test]
fn proxy_settings_proxy_url_trims_before_parsing() {
    let settings = ProxySettings {
        proxy: Some("  https://proxy.example  ".to_string()),
    };
    assert_eq!(
        settings
            .proxy_url()
            .map(|url| url.host_str().unwrap().to_string()),
        Some("proxy.example".to_string())
    );
}

#[test]
fn proxy_settings_proxy_url_parses_credentials_and_port() {
    let settings = ProxySettings {
        proxy: Some("http://user:pass@127.0.0.1:1080".to_string()),
    };
    let url = settings.proxy_url().unwrap();
    assert_eq!(url.scheme(), "http");
    assert_eq!(url.username(), "user");
    assert_eq!(url.password(), Some("pass"));
    assert_eq!(url.port(), Some(1080));
}

#[test]
fn proxy_settings_proxy_url_preserves_path() {
    let settings = ProxySettings {
        proxy: Some("https://proxy.local:8443/proxy-path".to_string()),
    };
    let url = settings.proxy_url().unwrap();
    assert_eq!(url.path(), "/proxy-path");
    assert_eq!(url.port(), Some(8443));
}

#[test]
fn proxy_settings_proxy_url_invalid_falls_back_to_environment() {
    let settings = ProxySettings {
        proxy: Some("not a proxy".to_string()),
    };
    let expected = http_client::read_proxy_from_env().map(|url| url.to_string());
    assert_eq!(settings.proxy_url().map(|url| url.to_string()), expected);
}

#[test]
fn proxy_settings_default_has_no_proxy() {
    assert_eq!(ProxySettings::default().proxy, None);
}

#[test]
fn project_id_to_proto_returns_inner_value() {
    assert_eq!(ProjectId(0).to_proto(), 0);
    assert_eq!(ProjectId(1).to_proto(), 1);
    assert_eq!(ProjectId(u64::MAX).to_proto(), u64::MAX);
}

#[test]
fn project_id_equality_and_hash_use_inner_value() {
    let mut set = HashSet::new();
    set.insert(ProjectId(10));
    assert!(set.contains(&ProjectId(10)));
    assert!(!set.contains(&ProjectId(11)));
    assert_eq!(ProjectId(10), ProjectId(10));
    assert_ne!(ProjectId(10), ProjectId(11));
}

#[test]
fn project_id_ordering_is_numeric() {
    assert_eq!(ProjectId(1).cmp(&ProjectId(2)), Ordering::Less);
    assert_eq!(ProjectId(2).cmp(&ProjectId(2)), Ordering::Equal);
    assert_eq!(ProjectId(3).cmp(&ProjectId(2)), Ordering::Greater);
}

#[test]
fn project_id_copy_preserves_value() {
    let id = ProjectId(77);
    let copied = id;
    assert_eq!(id, copied);
    assert_eq!(id.0, 77);
}

#[test]
fn project_id_debug_contains_number() {
    assert_eq!(format!("{:?}", ProjectId(55)), "ProjectId(55)");
}

#[test]
fn user_default_has_zero_id_and_empty_strings() {
    let user = User::default();
    assert_eq!(user.legacy_id, 0);
    assert_eq!(user.username, "");
    assert_eq!(user.avatar_uri, SharedUri::default());
    assert_eq!(user.name, None);
}

#[test]
fn user_equality_compares_legacy_id_and_username() {
    let first = User {
        legacy_id: 7,
        username: "alice".into(),
        avatar_uri: SharedUri::default(),
        name: Some("Alice One".to_string()),
    };
    let second = User {
        legacy_id: 7,
        username: "alice".into(),
        avatar_uri: "https://example.com/avatar.png".into(),
        name: Some("Alice Two".to_string()),
    };
    assert_eq!(first, second);
}

#[test]
fn user_equality_detects_different_legacy_id() {
    let first = User {
        legacy_id: 7,
        username: "alice".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    let second = User {
        legacy_id: 8,
        username: "alice".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    assert_ne!(first, second);
}

#[test]
fn user_equality_detects_different_username() {
    let first = User {
        legacy_id: 7,
        username: "alice".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    let second = User {
        legacy_id: 7,
        username: "bob".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    assert_ne!(first, second);
}

#[test]
fn user_ordering_uses_username_not_legacy_id() {
    let first = User {
        legacy_id: 100,
        username: "alpha".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    let second = User {
        legacy_id: 1,
        username: "beta".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    assert_eq!(first.cmp(&second), Ordering::Less);
    assert!(first < second);
}

#[test]
fn user_ordering_equal_for_same_username() {
    let first = User {
        legacy_id: 1,
        username: "same".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    let second = User {
        legacy_id: 2,
        username: "same".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    assert_eq!(first.cmp(&second), Ordering::Equal);
}

#[test]
fn user_partial_ord_delegates_to_ord() {
    let first = User {
        legacy_id: 1,
        username: "a".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    let second = User {
        legacy_id: 2,
        username: "b".into(),
        avatar_uri: SharedUri::default(),
        name: None,
    };
    assert_eq!(first.partial_cmp(&second), Some(Ordering::Less));
    assert_eq!(second.partial_cmp(&first), Some(Ordering::Greater));
}

#[test]
fn user_ordering_sorts_by_username() {
    let users = vec![
        User {
            legacy_id: 3,
            username: "carol".into(),
            avatar_uri: SharedUri::default(),
            name: None,
        },
        User {
            legacy_id: 1,
            username: "alice".into(),
            avatar_uri: SharedUri::default(),
            name: None,
        },
        User {
            legacy_id: 2,
            username: "bob".into(),
            avatar_uri: SharedUri::default(),
            name: None,
        },
    ];
    let mut sorted = users;
    sorted.sort();
    let names = sorted
        .iter()
        .map(|user| user.username.as_ref())
        .collect::<Vec<_>>();
    assert_eq!(names, vec!["alice", "bob", "carol"]);
}

#[test]
fn collaborator_from_proto_copies_all_fields() {
    let collaborator = Collaborator::from_proto(collaborator_proto()).unwrap();
    assert_eq!(collaborator.peer_id, proto::PeerId::from_u64(11));
    assert_eq!(collaborator.replica_id, text::ReplicaId::new(5));
    assert_eq!(collaborator.user_id, 42);
    assert!(collaborator.is_host);
    assert_eq!(collaborator.committer_name.as_deref(), Some("Committer"));
    assert_eq!(
        collaborator.committer_email.as_deref(),
        Some("committer@example.com")
    );
}

#[test]
fn collaborator_from_proto_rejects_missing_peer_id() {
    let mut message = collaborator_proto();
    message.peer_id = None;
    let error = Collaborator::from_proto(message).unwrap_err();
    assert!(error.to_string().contains("invalid peer id"));
}

#[test]
fn collaborator_from_proto_accepts_non_host() {
    let mut message = collaborator_proto();
    message.is_host = false;
    let collaborator = Collaborator::from_proto(message).unwrap();
    assert!(!collaborator.is_host);
}

#[test]
fn collaborator_from_proto_allows_missing_committer_fields() {
    let mut message = collaborator_proto();
    message.committer_name = None;
    message.committer_email = None;
    let collaborator = Collaborator::from_proto(message).unwrap();
    assert_eq!(collaborator.committer_name, None);
    assert_eq!(collaborator.committer_email, None);
}

#[test]
fn collaborator_from_proto_truncates_replica_id_to_u16() {
    let mut message = collaborator_proto();
    message.replica_id = 70_000;
    let collaborator = Collaborator::from_proto(message).unwrap();
    assert_eq!(
        collaborator.replica_id,
        text::ReplicaId::new((70_000u64 as u16))
    );
}

#[test]
fn collaborator_from_proto_zero_ids_are_preserved() {
    let mut message = collaborator_proto();
    message.peer_id = Some(proto::PeerId::from_u64(0));
    message.replica_id = 0;
    message.user_id = 0;
    let collaborator = Collaborator::from_proto(message).unwrap();
    assert_eq!(collaborator.peer_id, proto::PeerId::from_u64(0));
    assert_eq!(collaborator.replica_id, text::ReplicaId::new(0));
    assert_eq!(collaborator.user_id, 0);
}

#[test]
fn collaborator_clone_and_equality_preserve_fields() {
    let collaborator = Collaborator::from_proto(collaborator_proto()).unwrap();
    let cloned = collaborator.clone();
    assert_eq!(collaborator, cloned);
}

#[test]
fn collaborator_inequality_detects_host_flag() {
    let collaborator = Collaborator::from_proto(collaborator_proto()).unwrap();
    let mut other = collaborator.clone();
    other.is_host = false;
    assert_ne!(collaborator, other);
}

#[test]
fn legacy_user_id_alias_is_u64() {
    let id: LegacyUserId = u64::MAX;
    let project_id = ProjectId(id);
    assert_eq!(project_id.to_proto(), u64::MAX);
}

#[test]
fn pending_subscription_fields_start_unconsumed() {
    let client = Client::new(http_client::FakeHttpClient::with_404_response());
    let subscription = PendingEntitySubscription::<TestTag> {
        client,
        remote_id: 4,
        _entity_type: std::marker::PhantomData,
        consumed: false,
    };
    assert!(!subscription.consumed);
    assert_eq!(subscription.remote_id, 4);
}

struct TestTag;
