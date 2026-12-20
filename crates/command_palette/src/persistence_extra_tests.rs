use super::*;

#[gpui::test]
async fn extra_db_last_invoked_is_none_for_unknown_command() {
    let db =
        CommandPaletteDB::open_test_db("extra_db_last_invoked_is_none_for_unknown_command").await;
    assert_eq!(db.get_last_invoked("missing").unwrap(), None);
}

#[gpui::test]
async fn extra_db_write_and_read_invocation_fields() {
    let db = CommandPaletteDB::open_test_db("extra_db_write_and_read_invocation_fields").await;
    db.write_command_invocation("editor: save", "save")
        .await
        .unwrap();
    let invocation = db
        .get_last_invoked("editor: save")
        .unwrap()
        .expect("invocation exists");
    assert_eq!(invocation.command_name, "editor: save");
    assert_eq!(invocation.user_query, "save");
}

#[gpui::test]
async fn extra_db_unknown_command_has_no_usage() {
    let db = CommandPaletteDB::open_test_db("extra_db_unknown_command_has_no_usage").await;
    assert_eq!(db.get_command_usage("unknown").unwrap(), None);
}

#[gpui::test]
async fn extra_db_usage_counts_invocations() {
    let db = CommandPaletteDB::open_test_db("extra_db_usage_counts_invocations").await;
    for query in ["a", "b", "c"] {
        db.write_command_invocation("editor: save", query)
            .await
            .unwrap();
    }
    let usage = db
        .get_command_usage("editor: save")
        .unwrap()
        .expect("usage exists");
    assert_eq!(usage.invocations, 3);
    assert_eq!(usage.command_name, "editor: save");
}

#[gpui::test]
async fn extra_db_usage_isolated_between_commands() {
    let db = CommandPaletteDB::open_test_db("extra_db_usage_isolated_between_commands").await;
    db.write_command_invocation("editor: save", "")
        .await
        .unwrap();
    db.write_command_invocation("editor: close", "")
        .await
        .unwrap();
    db.write_command_invocation("editor: close", "")
        .await
        .unwrap();
    assert_eq!(
        db.get_command_usage("editor: save")
            .unwrap()
            .expect("usage")
            .invocations,
        1
    );
    assert_eq!(
        db.get_command_usage("editor: close")
            .unwrap()
            .expect("usage")
            .invocations,
        2
    );
}

#[gpui::test]
async fn extra_db_last_invoked_returns_latest_query() {
    let db = CommandPaletteDB::open_test_db("extra_db_last_invoked_returns_latest_query").await;
    db.write_command_invocation("editor: save", "first")
        .await
        .unwrap();
    db.set_last_invoked(10, "editor: save".to_string())
        .await
        .unwrap();
    db.write_command_invocation("editor: save", "second")
        .await
        .unwrap();
    let invocation = db
        .get_last_invoked("editor: save")
        .unwrap()
        .expect("invocation");
    assert_eq!(invocation.user_query, "second");
}

#[gpui::test]
async fn extra_db_list_commands_empty_initially() {
    let db = CommandPaletteDB::open_test_db("extra_db_list_commands_empty_initially").await;
    assert!(db.list_commands_used().unwrap().is_empty());
}

#[gpui::test]
async fn extra_db_list_commands_one_command() {
    let db = CommandPaletteDB::open_test_db("extra_db_list_commands_one_command").await;
    db.write_command_invocation("editor: save", "")
        .await
        .unwrap();
    let commands = db.list_commands_used().unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].command_name, "editor: save");
    assert_eq!(commands[0].invocations, 1);
}

#[gpui::test]
async fn extra_db_list_commands_sorted_by_invocations() {
    let db = CommandPaletteDB::open_test_db("extra_db_list_commands_sorted_by_invocations").await;
    for _ in 0..1 {
        db.write_command_invocation("one", "").await.unwrap();
    }
    for _ in 0..4 {
        db.write_command_invocation("four", "").await.unwrap();
    }
    for _ in 0..2 {
        db.write_command_invocation("two", "").await.unwrap();
    }
    let names: Vec<_> = db
        .list_commands_used()
        .unwrap()
        .into_iter()
        .map(|usage| (usage.command_name, usage.invocations))
        .collect();
    assert_eq!(
        names,
        vec![
            ("four".to_string(), 4),
            ("two".to_string(), 2),
            ("one".to_string(), 1)
        ]
    );
}

#[gpui::test]
async fn extra_db_list_recent_queries_excludes_empty() {
    let db = CommandPaletteDB::open_test_db("extra_db_list_recent_queries_excludes_empty").await;
    db.write_command_invocation("a", "").await.unwrap();
    db.write_command_invocation("b", "query").await.unwrap();
    let queries = db.list_recent_queries().unwrap();
    assert_eq!(queries, vec!["query".to_string()]);
}

#[gpui::test]
async fn extra_db_list_recent_queries_deduplicates() {
    let db = CommandPaletteDB::open_test_db("extra_db_list_recent_queries_deduplicates").await;
    db.write_command_invocation("a", "same").await.unwrap();
    db.write_command_invocation("b", "same").await.unwrap();
    db.write_command_invocation("c", "other").await.unwrap();
    let queries = db.list_recent_queries().unwrap();
    assert_eq!(queries.len(), 2);
    assert!(queries.contains(&"same".to_string()));
    assert!(queries.contains(&"other".to_string()));
}

#[gpui::test]
async fn extra_db_list_recent_queries_orders_by_latest_invocation() {
    let db =
        CommandPaletteDB::open_test_db("extra_db_list_recent_queries_orders_by_latest_invocation")
            .await;
    db.write_command_invocation("a", "first").await.unwrap();
    db.set_last_invoked(100, "a".to_string()).await.unwrap();
    db.write_command_invocation("b", "second").await.unwrap();
    db.set_last_invoked(200, "b".to_string()).await.unwrap();
    db.write_command_invocation("c", "third").await.unwrap();
    db.set_last_invoked(300, "c".to_string()).await.unwrap();
    assert_eq!(
        db.list_recent_queries().unwrap(),
        vec![
            "first".to_string(),
            "second".to_string(),
            "third".to_string()
        ]
    );
}

#[gpui::test]
async fn extra_db_list_recent_queries_uses_max_timestamp_for_duplicate() {
    let db = CommandPaletteDB::open_test_db(
        "extra_db_list_recent_queries_uses_max_timestamp_for_duplicate",
    )
    .await;
    db.write_command_invocation("a", "dup").await.unwrap();
    db.set_last_invoked(50, "a".to_string()).await.unwrap();
    db.write_command_invocation("b", "other").await.unwrap();
    db.set_last_invoked(100, "b".to_string()).await.unwrap();
    db.write_command_invocation("c", "dup").await.unwrap();
    db.set_last_invoked(150, "c".to_string()).await.unwrap();
    assert_eq!(
        db.list_recent_queries().unwrap(),
        vec!["other".to_string(), "dup".to_string()]
    );
}

#[gpui::test]
async fn extra_db_delete_command_removes_all_rows() {
    let db = CommandPaletteDB::open_test_db("extra_db_delete_command_removes_all_rows").await;
    db.write_command_invocation("target", "").await.unwrap();
    db.write_command_invocation("target", "").await.unwrap();
    db.write_command_invocation("keep", "").await.unwrap();
    db.delete_command_history("target".to_string())
        .await
        .unwrap();
    assert_eq!(db.get_command_usage("target").unwrap(), None);
    assert_eq!(
        db.get_command_usage("keep")
            .unwrap()
            .expect("keep")
            .invocations,
        1
    );
}

#[gpui::test]
async fn extra_db_delete_missing_command_is_ok() {
    let db = CommandPaletteDB::open_test_db("extra_db_delete_missing_command_is_ok").await;
    db.delete_command_history("missing".to_string())
        .await
        .unwrap();
    assert!(db.list_commands_used().unwrap().is_empty());
}

#[gpui::test]
async fn extra_db_delete_command_preserves_other_queries() {
    let db =
        CommandPaletteDB::open_test_db("extra_db_delete_command_preserves_other_queries").await;
    db.write_command_invocation("removed", "removed-query")
        .await
        .unwrap();
    db.write_command_invocation("kept", "kept-query")
        .await
        .unwrap();
    db.delete_command_history("removed".to_string())
        .await
        .unwrap();
    assert_eq!(
        db.list_recent_queries().unwrap(),
        vec!["kept-query".to_string()]
    );
}

#[gpui::test]
async fn extra_db_clear_all_empties_commands_and_queries() {
    let db =
        CommandPaletteDB::open_test_db("extra_db_clear_all_empties_commands_and_queries").await;
    db.write_command_invocation("a", "query").await.unwrap();
    db.clear_all().await.unwrap();
    assert!(db.list_commands_used().unwrap().is_empty());
    assert!(db.list_recent_queries().unwrap().is_empty());
    assert_eq!(db.get_last_invoked("a").unwrap(), None);
}

#[gpui::test]
async fn extra_db_set_last_invoked_updates_usage_timestamp() {
    let db =
        CommandPaletteDB::open_test_db("extra_db_set_last_invoked_updates_usage_timestamp").await;
    db.write_command_invocation("a", "").await.unwrap();
    db.set_last_invoked(12345, "a".to_string()).await.unwrap();
    let usage = db.get_command_usage("a").unwrap().expect("usage");
    assert_eq!(usage.last_invoked.unix_timestamp(), 12345);
}

#[gpui::test]
async fn extra_db_writes_fewer_than_limit_are_all_retained() {
    let db =
        CommandPaletteDB::open_test_db("extra_db_writes_fewer_than_limit_are_all_retained").await;
    for index in 0..5 {
        db.write_command_invocation("command", index.to_string())
            .await
            .unwrap();
    }
    let usage = db.get_command_usage("command").unwrap().expect("usage");
    assert_eq!(usage.invocations, 5);
}

#[gpui::test]
async fn extra_db_clear_all_then_write_works() {
    let db = CommandPaletteDB::open_test_db("extra_db_clear_all_then_write_works").await;
    db.write_command_invocation("old", "").await.unwrap();
    db.clear_all().await.unwrap();
    db.write_command_invocation("new", "").await.unwrap();
    let commands = db.list_commands_used().unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].command_name, "new");
}

#[gpui::test]
async fn extra_db_write_empty_command_name_is_stored() {
    let db = CommandPaletteDB::open_test_db("extra_db_write_empty_command_name_is_stored").await;
    db.write_command_invocation("", "query").await.unwrap();
    let usage = db.get_command_usage("").unwrap().expect("usage");
    assert_eq!(usage.command_name, "");
    assert_eq!(usage.invocations, 1);
}
