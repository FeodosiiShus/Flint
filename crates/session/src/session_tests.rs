use super::*;
use gpui::{AppContext as _, TestAppContext};

async fn open_test_db(name: &'static str) -> KeyValueStore {
    let connection = db::sqlez::thread_safe_connection::ThreadSafeConnection::builder::<
        KeyValueStore,
    >(name, false)
    .build()
    .await
    .unwrap();
    let app_database = db::AppDatabase(connection);
    KeyValueStore::from_app_db(&app_database)
}

async fn start_session(id: &str, db: &KeyValueStore, cx: &mut TestAppContext) {
    let connection = db::sqlez::thread_safe_connection::ThreadSafeConnection::clone(db);
    cx.update(|cx| cx.set_global(db::AppDatabase(connection)));
    let session = Session::new(id.to_string(), db.clone()).await;
    let app_session = cx.new(|cx| AppSession::new(session, cx));
    app_session
        .update(cx, |app_session, cx| app_session.start(cx))
        .await;
}

#[test]
fn test_session_id_is_valid_uuid() {
    let session = Session::test();
    assert!(uuid::Uuid::parse_str(session.id()).is_ok());
}

#[test]
fn test_session_id_has_uuid_length() {
    let session = Session::test();
    assert_eq!(session.id().len(), 36);
}

#[test]
fn test_session_has_no_old_session() {
    let session = Session::test();
    assert_eq!(session.old_session_id, None);
}

#[test]
fn test_session_has_no_old_window_ids() {
    let session = Session::test();
    assert!(session.old_window_ids.is_none());
}

#[test]
fn test_session_id_is_stored_verbatim() {
    let session = Session::test();
    assert_eq!(session.session_id, session.id());
}

#[test]
fn test_with_old_session_records_old_id() {
    let session = Session::test_with_old_session("previous-session".to_string());
    assert_eq!(session.old_session_id.as_deref(), Some("previous-session"));
}

#[test]
fn test_with_old_session_generates_fresh_id() {
    let session = Session::test_with_old_session("old".to_string());
    assert!(uuid::Uuid::parse_str(session.id()).is_ok());
    assert_ne!(session.id(), "old");
}

#[test]
fn test_with_old_session_has_no_window_ids() {
    let session = Session::test_with_old_session("old".to_string());
    assert!(session.old_window_ids.is_none());
}

#[gpui::test]
async fn session_new_with_empty_store_has_no_old_session(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_empty_store").await;
    let session = Session::new("new-id".to_string(), db).await;
    assert_eq!(session.id(), "new-id");
    assert_eq!(session.old_session_id, None);
}

#[gpui::test]
async fn session_new_with_empty_store_has_no_window_ids(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_empty_windows").await;
    let session = Session::new("new-id".to_string(), db).await;
    assert!(session.old_window_ids.is_none());
}

#[gpui::test]
async fn session_new_reads_previous_session_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_reads_previous").await;
    db.write_kvp(SESSION_ID_KEY.to_string(), "old-id".to_string())
        .await
        .unwrap();
    let session = Session::new("current-id".to_string(), db).await;
    assert_eq!(session.old_session_id.as_deref(), Some("old-id"));
}

#[gpui::test]
async fn starting_a_session_stores_its_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_writes_current").await;
    start_session("written-id", &db, cx).await;
    assert_eq!(
        db.read_kvp(SESSION_ID_KEY).unwrap(),
        Some("written-id".to_string())
    );
}

#[gpui::test]
async fn starting_a_session_replaces_the_stored_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_overwrites_previous").await;
    db.write_kvp(SESSION_ID_KEY.to_string(), "old-id".to_string())
        .await
        .unwrap();
    start_session("new-id", &db, cx).await;
    assert_eq!(
        db.read_kvp(SESSION_ID_KEY).unwrap(),
        Some("new-id".to_string())
    );
}

#[gpui::test]
async fn session_new_second_instance_records_first_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let first_db = open_test_db("session_new_second_instance_a").await;
    start_session("first-id", &first_db, cx).await;
    let second = Session::new("second-id".to_string(), first_db).await;
    assert_eq!(second.old_session_id.as_deref(), Some("first-id"));
}

#[gpui::test]
async fn session_new_parses_window_stack_json(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_parses_window_stack").await;
    db.write_kvp(SESSION_WINDOW_STACK_KEY.to_string(), "[1,2,3]".to_string())
        .await
        .unwrap();
    let session = Session::new("id".to_string(), db).await;
    let ids = session
        .old_window_ids
        .unwrap()
        .into_iter()
        .map(|id| id.as_u64())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![4_294_967_297, 4_294_967_298, 4_294_967_299]);
}

#[gpui::test]
async fn session_new_accepts_empty_window_stack_json(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_empty_window_stack_json").await;
    db.write_kvp(SESSION_WINDOW_STACK_KEY.to_string(), "[]".to_string())
        .await
        .unwrap();
    let session = Session::new("id".to_string(), db).await;
    assert!(
        session
            .old_window_ids
            .as_ref()
            .is_some_and(|ids| ids.is_empty())
    );
}

#[gpui::test]
async fn session_new_ignores_invalid_window_stack_json(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_invalid_window_stack_json").await;
    db.write_kvp(SESSION_WINDOW_STACK_KEY.to_string(), "not-json".to_string())
        .await
        .unwrap();
    let session = Session::new("id".to_string(), db).await;
    assert!(session.old_window_ids.is_none());
}

#[gpui::test]
async fn session_new_ignores_window_stack_wrong_json_shape(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_wrong_window_shape").await;
    db.write_kvp(
        SESSION_WINDOW_STACK_KEY.to_string(),
        "{\"windows\":[1]}".to_string(),
    )
    .await
    .unwrap();
    let session = Session::new("id".to_string(), db).await;
    assert!(session.old_window_ids.is_none());
}

#[gpui::test]
async fn session_new_ignores_negative_window_ids_json(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_negative_window_ids").await;
    db.write_kvp(SESSION_WINDOW_STACK_KEY.to_string(), "[-1]".to_string())
        .await
        .unwrap();
    let session = Session::new("id".to_string(), db).await;
    assert!(session.old_window_ids.is_none());
}

#[gpui::test]
async fn session_new_does_not_delete_window_stack_entry(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("session_new_keeps_window_stack_entry").await;
    db.write_kvp(SESSION_WINDOW_STACK_KEY.to_string(), "[7]".to_string())
        .await
        .unwrap();
    let db_clone = db.clone();
    let _session = Session::new("id".to_string(), db).await;
    assert_eq!(
        db_clone.read_kvp(SESSION_WINDOW_STACK_KEY).unwrap(),
        Some("[7]".to_string())
    );
}

#[gpui::test]
async fn store_window_stack_serializes_ids(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("store_window_stack_serializes").await;
    store_window_stack(db.clone(), &[4, 5, 6]).await;
    assert_eq!(
        db.read_kvp(SESSION_WINDOW_STACK_KEY).unwrap(),
        Some("[4,5,6]".to_string())
    );
}

#[gpui::test]
async fn store_window_stack_serializes_empty_list(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("store_window_stack_empty").await;
    store_window_stack(db.clone(), &[]).await;
    assert_eq!(
        db.read_kvp(SESSION_WINDOW_STACK_KEY).unwrap(),
        Some("[]".to_string())
    );
}

#[gpui::test]
async fn store_window_stack_overwrites_previous_value(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("store_window_stack_overwrites").await;
    store_window_stack(db.clone(), &[1]).await;
    store_window_stack(db.clone(), &[2, 3]).await;
    assert_eq!(
        db.read_kvp(SESSION_WINDOW_STACK_KEY).unwrap(),
        Some("[2,3]".to_string())
    );
}

#[gpui::test]
async fn store_window_stack_preserves_large_window_ids(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("store_window_stack_large_ids").await;
    let ids = [1_000_000u64, 2_000_000u64];
    store_window_stack(db.clone(), &ids).await;
    assert_eq!(
        db.read_kvp(SESSION_WINDOW_STACK_KEY).unwrap(),
        Some("[1000000,2000000]".to_string())
    );
}

#[gpui::test]
async fn app_session_exposes_current_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let entity = cx.new(|cx| AppSession::new(Session::test(), cx));
    let id = entity.read_with(cx, |session, _| session.id().to_string());
    assert!(uuid::Uuid::parse_str(&id).is_ok());
}

#[gpui::test]
async fn app_session_exposes_old_session_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let entity = cx.new(|cx| {
        AppSession::new(
            Session::test_with_old_session("old-session".to_string()),
            cx,
        )
    });
    assert_eq!(
        entity.read_with(cx, |session, _| session
            .last_session_id()
            .map(str::to_owned)),
        Some("old-session".to_string())
    );
}

#[gpui::test]
async fn app_session_old_session_id_is_none_for_fresh_session(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let entity = cx.new(|cx| AppSession::new(Session::test(), cx));
    assert_eq!(
        entity.read_with(cx, |session, _| session
            .last_session_id()
            .map(str::to_owned)),
        None
    );
}

#[gpui::test]
async fn app_session_reports_no_window_stack_for_fresh_session(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let entity = cx.new(|cx| AppSession::new(Session::test(), cx));
    assert!(
        entity
            .read_with(cx, |session, _| session.last_session_window_stack())
            .is_none()
    );
}

#[gpui::test]
async fn app_session_replace_session_for_test_updates_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let entity = cx.new(|cx| AppSession::new(Session::test(), cx));
    let replacement = Session::test_with_old_session("previous".to_string());
    let replacement_id = replacement.id().to_string();
    entity.update(cx, |session, _| {
        session.replace_session_for_test(replacement)
    });
    assert_eq!(
        entity.read_with(cx, |session, _| session.id().to_string()),
        replacement_id
    );
}

#[gpui::test]
async fn app_session_replace_session_for_test_updates_last_session_id(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let entity = cx.new(|cx| AppSession::new(Session::test(), cx));
    entity.update(cx, |session, _| {
        session.replace_session_for_test(Session::test_with_old_session("prior".to_string()))
    });
    assert_eq!(
        entity.read_with(cx, |session, _| session
            .last_session_id()
            .map(str::to_owned)),
        Some("prior".to_string())
    );
}

#[gpui::test]
async fn app_session_exposes_stored_window_stack(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let mut session = Session::test();
    session.old_window_ids = Some(vec![WindowId::from(3), WindowId::from(4)]);
    let entity = cx.new(|cx| AppSession::new(session, cx));
    let stack = entity
        .read_with(cx, |session, _| session.last_session_window_stack())
        .unwrap();
    let ids = stack.into_iter().map(|id| id.as_u64()).collect::<Vec<_>>();
    assert_eq!(ids, vec![4_294_967_299, 4_294_967_300]);
}

#[gpui::test]
async fn window_stack_returns_none_when_no_windows_open(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let stack = cx.read(|cx| window_stack(cx));
    assert!(stack.map_or(true, |stack| stack.is_empty()));
}

#[gpui::test]
async fn window_stack_contains_windows_hidden_behind_another(cx: &mut TestAppContext) {
    let editor = cx.add_window(|_, _| gpui::EmptyView);
    let agents = cx.add_window(|_, _| gpui::EmptyView);
    agents
        .update(cx, |_, window, _| window.take_place_of(editor.into()))
        .unwrap();
    cx.run_until_parked();
    assert!(!cx.is_window_on_screen(editor.into()));
    assert_eq!(
        cx.read(|cx| window_stack(cx)),
        Some(vec![
            agents.window_id().as_u64(),
            editor.window_id().as_u64()
        ])
    );
}

#[gpui::test]
async fn a_second_copy_that_exits_does_not_replace_the_running_session(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let db = open_test_db("second_copy_keeps_running_session").await;
    db.write_kvp(SESSION_ID_KEY.to_string(), "running".to_string())
        .await
        .unwrap();
    let second_copy = Session::new("second-copy".to_string(), db.clone()).await;
    drop(second_copy);
    assert_eq!(
        db.read_kvp(SESSION_ID_KEY).unwrap().as_deref(),
        Some("running"),
        "the next launch restores the windows of the session with this ID"
    );
}

#[gpui::test]
async fn the_window_order_is_stored_when_it_changes_and_costs_nothing_in_between(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let db = open_test_db("window_order_is_stored").await;
    let connection = db::sqlez::thread_safe_connection::ThreadSafeConnection::clone(&db);
    cx.update(|cx| cx.set_global(db::AppDatabase(connection)));
    let session = Session::new("id".to_string(), db.clone()).await;
    let _app_session = cx.new(|cx| AppSession::new(session, cx));

    let first = cx.add_window(|_, _| gpui::EmptyView);
    let second = cx.add_window(|_, _| gpui::EmptyView);
    let first_id = first.window_id().as_u64();
    let second_id = second.window_id().as_u64();
    wait_for_window_stack(&[second_id, first_id], &db, cx).await;

    first
        .update(cx, |_, window, _| window.activate_window())
        .unwrap();
    wait_for_window_stack(&[first_id, second_id], &db, cx).await;

    first
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    wait_for_window_stack(&[second_id], &db, cx).await;

    assert!(
        !cx.dispatcher.advance_clock_to_next_timer(),
        "nothing wakes the app while its windows stay as they are"
    );
}

/// Lets the time pass that the app takes to store a new order. The database writes on a thread of
/// its own.
async fn wait_for_window_stack(expected: &[u64], db: &KeyValueStore, cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    db.write_kvp("written-last".to_string(), String::new())
        .await
        .unwrap();
    let stored = db.read_kvp(SESSION_WINDOW_STACK_KEY).unwrap();
    assert_eq!(stored, Some(serde_json::to_string(expected).unwrap()));
}
