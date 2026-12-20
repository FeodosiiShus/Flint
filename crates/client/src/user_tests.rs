use super::proto;
use super::*;
use std::sync::Arc;

fn empty_store() -> UserStore {
    let (sender, receiver) = postage::watch::channel();
    UserStore {
        users: Default::default(),
        current_user: receiver,
        _current_user_sender: sender,
        client: std::sync::Weak::new(),
    }
}

fn proto_user(id: u64, username: &str, avatar: &str, name: Option<&str>) -> proto::User {
    proto::User {
        id,
        username: username.to_string(),
        avatar_url: avatar.to_string(),
        name: name.map(str::to_owned),
        ..Default::default()
    }
}

#[test]
fn user_new_maps_proto_fields() {
    let user = User::new(proto_user(
        12,
        "alice",
        "https://example.com/a.png",
        Some("Alice"),
    ));
    assert_eq!(user.legacy_id, 12);
    assert_eq!(user.username.as_ref(), "alice");
    assert_eq!(user.avatar_uri.as_ref(), "https://example.com/a.png");
    assert_eq!(user.name.as_deref(), Some("Alice"));
}

#[test]
fn user_new_allows_missing_name() {
    let user = User::new(proto_user(12, "alice", "", None));
    assert_eq!(user.name, None);
}

#[test]
fn user_new_accepts_empty_username_and_avatar() {
    let user = User::new(proto_user(0, "", "", None));
    assert_eq!(user.legacy_id, 0);
    assert_eq!(user.username.as_ref(), "");
    assert_eq!(user.avatar_uri.as_ref(), "");
}

#[test]
fn user_new_accepts_unicode_fields() {
    let user = User::new(proto_user(
        99,
        "пользователь",
        "https://example.com/图像.png",
        Some("Имя"),
    ));
    assert_eq!(user.username.as_ref(), "пользователь");
    assert_eq!(user.avatar_uri.as_ref(), "https://example.com/图像.png");
    assert_eq!(user.name.as_deref(), Some("Имя"));
}

#[test]
fn user_store_starts_without_current_user() {
    let store = empty_store();
    assert!(store.current_user().is_none());
    assert!(store.get_cached_user(1).is_none());
}

#[test]
fn watch_current_user_returns_receiver_with_none() {
    let store = empty_store();
    assert!(store.watch_current_user().borrow().is_none());
}

#[test]
fn insert_returns_users_in_input_order() {
    let mut store = empty_store();
    let inserted = store.insert(vec![
        proto_user(2, "second", "https://example.com/2", Some("Second")),
        proto_user(1, "first", "", None),
    ]);
    let ids = inserted
        .iter()
        .map(|user| user.legacy_id)
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![2, 1]);
}

#[test]
fn insert_caches_users_by_legacy_id() {
    let mut store = empty_store();
    store.insert(vec![proto_user(
        7,
        "seven",
        "https://example.com/7",
        Some("Seven"),
    )]);
    let cached = store.get_cached_user(7).unwrap();
    assert_eq!(cached.username.as_ref(), "seven");
    assert_eq!(cached.avatar_uri.as_ref(), "https://example.com/7");
    assert_eq!(cached.name.as_deref(), Some("Seven"));
}

#[test]
fn insert_replaces_existing_user_with_same_id() {
    let mut store = empty_store();
    store.insert(vec![proto_user(5, "old", "", None)]);
    store.insert(vec![proto_user(5, "new", "", Some("New"))]);
    let cached = store.get_cached_user(5).unwrap();
    assert_eq!(cached.username.as_ref(), "new");
    assert_eq!(cached.name.as_deref(), Some("New"));
}

#[test]
fn insert_empty_list_changes_nothing() {
    let mut store = empty_store();
    store.insert(vec![proto_user(1, "one", "", None)]);
    assert!(store.insert(Vec::new()).is_empty());
    assert!(store.get_cached_user(1).is_some());
}

#[test]
fn insert_returns_arcs_sharing_state_with_cache() {
    let mut store = empty_store();
    let inserted = store.insert(vec![proto_user(3, "three", "", None)]);
    let cached = store.get_cached_user(3).unwrap();
    assert!(Arc::ptr_eq(&inserted[0], &cached));
}

#[test]
fn insert_handles_duplicate_ids_within_one_batch() {
    let mut store = empty_store();
    let inserted = store.insert(vec![
        proto_user(4, "first", "", None),
        proto_user(4, "second", "", None),
    ]);
    assert_eq!(inserted.len(), 2);
    assert_eq!(
        store.get_cached_user(4).unwrap().username.as_ref(),
        "second"
    );
}

#[test]
fn cached_user_lookup_misses_unknown_ids() {
    let mut store = empty_store();
    store.insert(vec![proto_user(8, "eight", "", None)]);
    assert!(store.get_cached_user(0).is_none());
    assert!(store.get_cached_user(8).is_some());
}

#[test]
fn clear_cache_removes_all_inserted_users() {
    let mut store = empty_store();
    store.insert(vec![
        proto_user(1, "one", "", None),
        proto_user(2, "two", "", None),
    ]);
    #[cfg(feature = "test-support")]
    {
        store.clear_cache();
        assert!(store.get_cached_user(1).is_none());
        assert!(store.get_cached_user(2).is_none());
    }
    #[cfg(not(feature = "test-support"))]
    {
        assert!(store.get_cached_user(1).is_some());
        assert!(store.get_cached_user(2).is_some());
    }
}

#[test]
fn empty_store_has_no_upgradeable_client() {
    let mut store = empty_store();
    store.insert(vec![proto_user(6, "six", "", None)]);
    assert!(store.get_cached_user(6).is_some());
    assert!(store.client.upgrade().is_none());
}
