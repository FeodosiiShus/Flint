use super::*;
use crate::kvp::KeyValueStore;
use crate::sqlez::domain::Domain;
use release_channel::ReleaseChannel;
use std::path::{Path, PathBuf};

const NO_MIGRATIONS: &[&str] = &[];

fn migration(name: &'static str, dependencies: &'static [&'static str]) -> DomainMigration {
    DomainMigration {
        name,
        migrations: NO_MIGRATIONS,
        dependencies,
        should_allow_migration_change: |_, _, _| false,
    }
}

fn sorted_names(sorted: &[&DomainMigration]) -> Vec<&'static str> {
    sorted
        .iter()
        .map(|registration| registration.name)
        .collect()
}

struct CustomScope;
impl DbScope for CustomScope {
    fn scope_name(&self) -> &str {
        "custom-scope"
    }
}

#[test]
fn db_path_dev_channel() {
    assert_eq!(
        db_path(Path::new("/data"), ReleaseChannel::Dev),
        PathBuf::from("/data/0-dev/db.sqlite")
    );
}

#[test]
fn db_path_nightly_channel() {
    assert_eq!(
        db_path(Path::new("/data"), ReleaseChannel::Nightly),
        PathBuf::from("/data/0-nightly/db.sqlite")
    );
}

#[test]
fn db_path_preview_channel() {
    assert_eq!(
        db_path(Path::new("/data"), ReleaseChannel::Preview),
        PathBuf::from("/data/0-preview/db.sqlite")
    );
}

#[test]
fn db_path_stable_channel() {
    assert_eq!(
        db_path(Path::new("/data"), ReleaseChannel::Stable),
        PathBuf::from("/data/0-stable/db.sqlite")
    );
}

#[test]
fn db_path_global_scope() {
    assert_eq!(
        db_path(Path::new("/data"), GlobalDbScope),
        PathBuf::from("/data/0-global/db.sqlite")
    );
}

#[test]
fn db_path_custom_scope() {
    assert_eq!(
        db_path(Path::new("/data"), CustomScope),
        PathBuf::from("/data/0-custom-scope/db.sqlite")
    );
}

#[test]
fn db_path_relative_directory_is_preserved() {
    assert_eq!(
        db_path(Path::new("relative/dir"), ReleaseChannel::Dev),
        PathBuf::from("relative/dir/0-dev/db.sqlite")
    );
}

#[test]
fn db_path_empty_directory_remains_relative() {
    assert_eq!(
        db_path(Path::new(""), GlobalDbScope),
        PathBuf::from("0-global/db.sqlite")
    );
}

#[test]
fn global_db_scope_name_is_global() {
    assert_eq!(GlobalDbScope.scope_name(), "global");
}

#[test]
fn release_channel_scopes_use_dev_names() {
    for channel in ReleaseChannel::ALL {
        assert_eq!(channel.scope_name(), channel.dev_name());
    }
}

#[test]
fn custom_scope_reports_declared_name() {
    assert_eq!(CustomScope.scope_name(), "custom-scope");
}

#[test]
fn db_file_name_constant_is_sqlite_file() {
    assert_eq!(DB_FILE_NAME, "db.sqlite");
}

#[test]
fn fallback_db_name_constant_is_stable() {
    assert_eq!(FALLBACK_DB_NAME, "FALLBACK_MEMORY_DB");
}

#[test]
fn topological_sort_empty_registry() {
    let sorted = topological_sort(&[]);
    assert!(sorted.is_empty());
}

#[test]
fn topological_sort_single_registration() {
    let a = migration("a", &[]);
    let sorted = topological_sort(&[&a]);
    assert_eq!(sorted_names(&sorted), vec!["a"]);
}

#[test]
fn topological_sort_preserves_independent_order() {
    let a = migration("a", &[]);
    let b = migration("b", &[]);
    let c = migration("c", &[]);
    let sorted = topological_sort(&[&a, &b, &c]);
    assert_eq!(sorted_names(&sorted), vec!["a", "b", "c"]);
}

#[test]
fn topological_sort_places_dependency_before_dependent() {
    let dependency = migration("dependency", &[]);
    let dependent = migration("dependent", &["dependency"]);
    let sorted = topological_sort(&[&dependent, &dependency]);
    assert_eq!(sorted_names(&sorted), vec!["dependency", "dependent"]);
}

#[test]
fn topological_sort_handles_transitive_chain() {
    let first = migration("first", &[]);
    let second = migration("second", &["first"]);
    let third = migration("third", &["second"]);
    let sorted = topological_sort(&[&third, &second, &first]);
    assert_eq!(sorted_names(&sorted), vec!["first", "second", "third"]);
}

#[test]
fn topological_sort_handles_diamond_dependencies() {
    let base = migration("base", &[]);
    let left = migration("left", &["base"]);
    let right = migration("right", &["base"]);
    let top = migration("top", &["left", "right"]);
    let sorted = topological_sort(&[&top, &left, &right, &base]);
    let names = sorted_names(&sorted);
    assert_eq!(names[0], "base");
    assert!(
        names.iter().position(|name| *name == "left")
            < names.iter().position(|name| *name == "top")
    );
    assert!(
        names.iter().position(|name| *name == "right")
            < names.iter().position(|name| *name == "top")
    );
}

#[test]
fn topological_sort_ignores_missing_dependencies() {
    let only = migration("only", &["not-registered"]);
    let sorted = topological_sort(&[&only]);
    assert_eq!(sorted_names(&sorted), vec!["only"]);
}

#[test]
fn topological_sort_handles_duplicate_registrations_by_name() {
    let first = migration("duplicate", &[]);
    let second = migration("duplicate", &[]);
    let sorted = topological_sort(&[&first, &second]);
    assert_eq!(sorted.len(), 1);
    assert_eq!(sorted_names(&sorted), vec!["duplicate"]);
}

#[test]
fn topology_visit_ignores_known_dependency_without_registration() {
    let a = migration("a", &["missing-a", "missing-b"]);
    let b = migration("b", &[]);
    let sorted = topological_sort(&[&a, &b]);
    assert_eq!(sorted_names(&sorted), vec!["a", "b"]);
}

#[test]
fn migration_metadata_preserves_fields() {
    static MIGRATIONS: &[&str] = &["CREATE TABLE m (x INTEGER)"];
    let registration = DomainMigration {
        name: "field_check",
        migrations: MIGRATIONS,
        dependencies: &["dep"],
        should_allow_migration_change: |index, old, new| index == 1 && old == "old" && new == "new",
    };
    assert_eq!(registration.name, "field_check");
    assert_eq!(registration.migrations.len(), 1);
    assert_eq!(registration.dependencies, &["dep"]);
    assert!((registration.should_allow_migration_change)(
        1, "old", "new"
    ));
    assert!(!(registration.should_allow_migration_change)(
        0, "old", "new"
    ));
}

#[gpui::test]
async fn open_db_creates_domain_table(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    struct OpenDomain;
    impl Domain for OpenDomain {
        const NAME: &'static str = "open_db_creates_domain_table";
        const MIGRATIONS: &[&str] = &["CREATE TABLE opened (value INTEGER)"];
    }
    let directory = tempfile::tempdir().unwrap();
    let connection = open_db::<OpenDomain>(directory.path(), ReleaseChannel::Dev).await;
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name='opened'")
            .unwrap()()
        .unwrap(),
        Some(1)
    );
}

#[gpui::test]
async fn open_db_creates_expected_file_path(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    struct PathDomain;
    impl Domain for PathDomain {
        const NAME: &'static str = "open_db_creates_expected_file_path";
        const MIGRATIONS: &[&str] = &["CREATE TABLE path_table (value INTEGER)"];
    }
    let directory = tempfile::tempdir().unwrap();
    let connection = open_db::<PathDomain>(directory.path(), ReleaseChannel::Dev).await;
    assert!(connection.persistent());
    assert!(db_path(directory.path(), ReleaseChannel::Dev).exists());
}

#[gpui::test]
async fn open_db_uses_global_scope_directory(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    struct GlobalScopeDomain;
    impl Domain for GlobalScopeDomain {
        const NAME: &'static str = "open_db_uses_global_scope_directory";
        const MIGRATIONS: &[&str] = &["CREATE TABLE global_scope_table (value INTEGER)"];
    }
    let directory = tempfile::tempdir().unwrap();
    let _connection = open_db::<GlobalScopeDomain>(directory.path(), GlobalDbScope).await;
    assert!(db_path(directory.path(), GlobalDbScope).exists());
}

#[gpui::test]
async fn open_db_supports_custom_scope(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    struct CustomScopeDomain;
    impl Domain for CustomScopeDomain {
        const NAME: &'static str = "open_db_supports_custom_scope";
        const MIGRATIONS: &[&str] = &["CREATE TABLE custom_scope_table (value INTEGER)"];
    }
    let directory = tempfile::tempdir().unwrap();
    let _connection = open_db::<CustomScopeDomain>(directory.path(), CustomScope).await;
    assert!(db_path(directory.path(), CustomScope).exists());
}

#[gpui::test]
async fn open_db_creates_nested_parent_directories(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    struct NestedDomain;
    impl Domain for NestedDomain {
        const NAME: &'static str = "open_db_creates_nested_parent_directories";
        const MIGRATIONS: &[&str] = &["CREATE TABLE nested_table (value INTEGER)"];
    }
    let directory = tempfile::tempdir().unwrap();
    let nested = directory.path().join("one").join("two");
    let connection = open_db::<NestedDomain>(&nested, ReleaseChannel::Stable).await;
    assert!(connection.persistent());
    assert!(db_path(&nested, ReleaseChannel::Stable).exists());
}

#[gpui::test]
async fn open_db_persists_rows_across_reopen(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    struct PersistentDomain;
    impl Domain for PersistentDomain {
        const NAME: &'static str = "open_db_persists_rows_across_reopen";
        const MIGRATIONS: &[&str] = &["CREATE TABLE persisted (value INTEGER)"];
    }
    let directory = tempfile::tempdir().unwrap();
    let connection = open_db::<PersistentDomain>(directory.path(), ReleaseChannel::Dev).await;
    connection
        .write(|db| {
            db.exec_bound::<i64>("INSERT INTO persisted (value) VALUES (?)")?(55)?;
            Ok::<(), anyhow::Error>(())
        })
        .await
        .unwrap();
    drop(connection);
    let reopened = open_db::<PersistentDomain>(directory.path(), ReleaseChannel::Dev).await;
    assert_eq!(
        reopened
            .select_row::<i64>("SELECT value FROM persisted")
            .unwrap()()
        .unwrap(),
        Some(55)
    );
}

#[gpui::test]
async fn open_db_migrations_are_idempotent_on_reopen(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    struct IdempotentDomain;
    impl Domain for IdempotentDomain {
        const NAME: &'static str = "open_db_migrations_are_idempotent_on_reopen";
        const MIGRATIONS: &[&str] = &["CREATE TABLE idempotent_table (value INTEGER)"];
    }
    let directory = tempfile::tempdir().unwrap();
    let _first = open_db::<IdempotentDomain>(directory.path(), ReleaseChannel::Preview).await;
    let second = open_db::<IdempotentDomain>(directory.path(), ReleaseChannel::Preview).await;
    assert_eq!(
        second
            .select_row::<i64>("SELECT COUNT(*) FROM migrations")
            .unwrap()()
        .unwrap(),
        Some(1)
    );
}

#[gpui::test]
async fn open_test_db_is_in_memory_and_migrated() {
    struct MemoryDomain;
    impl Domain for MemoryDomain {
        const NAME: &'static str = "open_test_db_memory_domain";
        const MIGRATIONS: &[&str] = &["CREATE TABLE memory_table (value INTEGER)"];
    }
    let connection = open_test_db::<MemoryDomain>("db_tests_open_test_db_memory").await;
    assert!(!connection.persistent());
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name='memory_table'")
            .unwrap()()
        .unwrap(),
        Some(1)
    );
}

#[gpui::test]
async fn open_test_db_write_roundtrip() {
    struct WriteDomain;
    impl Domain for WriteDomain {
        const NAME: &'static str = "open_test_db_write_domain";
        const MIGRATIONS: &[&str] = &["CREATE TABLE write_table (value TEXT)"];
    }
    let connection = open_test_db::<WriteDomain>("db_tests_open_test_db_write").await;
    connection
        .write(|db| {
            db.exec_bound::<&str>("INSERT INTO write_table (value) VALUES (?)")?("stored")?;
            Ok::<(), anyhow::Error>(())
        })
        .await
        .unwrap();
    assert_eq!(
        connection
            .select_row::<String>("SELECT value FROM write_table")
            .unwrap()()
        .unwrap(),
        Some("stored".to_string())
    );
}

#[gpui::test]
async fn key_value_store_write_and_read() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_write_read").await;
    db.write_kvp("alpha".to_string(), "one".to_string())
        .await
        .unwrap();
    assert_eq!(db.read_kvp("alpha").unwrap(), Some("one".to_string()));
}

#[gpui::test]
async fn key_value_store_read_missing_key_is_none() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_missing").await;
    assert_eq!(db.read_kvp("missing").unwrap(), None);
}

#[gpui::test]
async fn key_value_store_overwrite_replaces_value() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_overwrite").await;
    db.write_kvp("k".to_string(), "first".to_string())
        .await
        .unwrap();
    db.write_kvp("k".to_string(), "second".to_string())
        .await
        .unwrap();
    assert_eq!(db.read_kvp("k").unwrap(), Some("second".to_string()));
}

#[gpui::test]
async fn key_value_store_delete_removes_entry() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_delete").await;
    db.write_kvp("remove".to_string(), "value".to_string())
        .await
        .unwrap();
    db.delete_kvp("remove".to_string()).await.unwrap();
    assert_eq!(db.read_kvp("remove").unwrap(), None);
}

#[gpui::test]
async fn key_value_store_delete_missing_key_succeeds() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_delete_missing").await;
    db.delete_kvp("missing".to_string()).await.unwrap();
    assert_eq!(db.read_kvp("missing").unwrap(), None);
}

#[gpui::test]
async fn key_value_store_empty_value_roundtrips() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_empty_value").await;
    db.write_kvp("empty".to_string(), String::new())
        .await
        .unwrap();
    assert_eq!(db.read_kvp("empty").unwrap(), Some(String::new()));
}

#[gpui::test]
async fn key_value_store_empty_key_roundtrips() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_empty_key").await;
    db.write_kvp(String::new(), "value".to_string())
        .await
        .unwrap();
    assert_eq!(db.read_kvp("").unwrap(), Some("value".to_string()));
}

#[gpui::test]
async fn key_value_store_unicode_roundtrips() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_unicode").await;
    db.write_kvp("ключ".to_string(), "значение".to_string())
        .await
        .unwrap();
    assert_eq!(db.read_kvp("ключ").unwrap(), Some("значение".to_string()));
}

#[gpui::test]
async fn key_value_store_large_value_roundtrips() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_large").await;
    let value = "x".repeat(10_000);
    db.write_kvp("large".to_string(), value.clone())
        .await
        .unwrap();
    assert_eq!(db.read_kvp("large").unwrap(), Some(value));
}

#[gpui::test]
async fn key_value_store_multiple_keys_are_independent() {
    let db = KeyValueStore::open_test_db("db_tests_kvp_multiple").await;
    db.write_kvp("a".to_string(), "1".to_string())
        .await
        .unwrap();
    db.write_kvp("b".to_string(), "2".to_string())
        .await
        .unwrap();
    db.delete_kvp("a".to_string()).await.unwrap();
    assert_eq!(db.read_kvp("a").unwrap(), None);
    assert_eq!(db.read_kvp("b").unwrap(), Some("2".to_string()));
}

#[gpui::test]
async fn scoped_store_read_missing_returns_none() {
    let db = KeyValueStore::open_test_db("db_tests_scoped_missing").await;
    assert_eq!(db.scoped("ns").read("missing").unwrap(), None);
}

#[gpui::test]
async fn scoped_store_write_and_read() {
    let db = KeyValueStore::open_test_db("db_tests_scoped_write_read").await;
    let scope = db.scoped("ns");
    scope.write("k".to_string(), "v".to_string()).await.unwrap();
    assert_eq!(scope.read("k").unwrap(), Some("v".to_string()));
}

#[gpui::test]
async fn scoped_store_namespaces_are_isolated() {
    let db = KeyValueStore::open_test_db("db_tests_scoped_isolated").await;
    let first = db.scoped("first");
    let second = db.scoped("second");
    first
        .write("k".to_string(), "one".to_string())
        .await
        .unwrap();
    second
        .write("k".to_string(), "two".to_string())
        .await
        .unwrap();
    assert_eq!(first.read("k").unwrap(), Some("one".to_string()));
    assert_eq!(second.read("k").unwrap(), Some("two".to_string()));
}

#[gpui::test]
async fn scoped_store_read_all_sorts_keys() {
    let db = KeyValueStore::open_test_db("db_tests_scoped_read_all").await;
    let scope = db.scoped("ordered");
    scope.write("b".to_string(), "2".to_string()).await.unwrap();
    scope.write("a".to_string(), "1".to_string()).await.unwrap();
    scope.write("c".to_string(), "3".to_string()).await.unwrap();
    assert_eq!(
        scope.read_all().unwrap(),
        vec![
            ("a".to_string(), "1".to_string()),
            ("b".to_string(), "2".to_string()),
            ("c".to_string(), "3".to_string()),
        ]
    );
}

#[gpui::test]
async fn scoped_store_delete_single_key() {
    let db = KeyValueStore::open_test_db("db_tests_scoped_delete").await;
    let scope = db.scoped("deletes");
    scope.write("a".to_string(), "1".to_string()).await.unwrap();
    scope.write("b".to_string(), "2".to_string()).await.unwrap();
    scope.delete("a".to_string()).await.unwrap();
    assert_eq!(scope.read("a").unwrap(), None);
    assert_eq!(scope.read("b").unwrap(), Some("2".to_string()));
}

#[gpui::test]
async fn scoped_store_delete_all_clears_namespace_only() {
    let db = KeyValueStore::open_test_db("db_tests_scoped_delete_all").await;
    let target = db.scoped("target");
    let other = db.scoped("other");
    target
        .write("a".to_string(), "1".to_string())
        .await
        .unwrap();
    target
        .write("b".to_string(), "2".to_string())
        .await
        .unwrap();
    other.write("a".to_string(), "3".to_string()).await.unwrap();
    target.delete_all().await.unwrap();
    assert!(target.read_all().unwrap().is_empty());
    assert_eq!(other.read("a").unwrap(), Some("3".to_string()));
}

#[gpui::test]
async fn scoped_store_overwrite_replaces_value() {
    let db = KeyValueStore::open_test_db("db_tests_scoped_overwrite").await;
    let scope = db.scoped("overwrite");
    scope
        .write("k".to_string(), "old".to_string())
        .await
        .unwrap();
    scope
        .write("k".to_string(), "new".to_string())
        .await
        .unwrap();
    assert_eq!(scope.read("k").unwrap(), Some("new".to_string()));
}

#[gpui::test]
async fn a_damaged_database_is_replaced_and_kept_aside(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    const SQLITE_HEADER_LENGTH: usize = 100;
    for kept_bytes in [0, SQLITE_HEADER_LENGTH] {
        let directory = tempfile::tempdir().unwrap();
        let path = db_path(directory.path(), ReleaseChannel::Dev);
        drop(open_db::<KeyValueStore>(directory.path(), ReleaseChannel::Dev).await);
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = path.clone().into_os_string();
            sidecar.push(suffix);
            std::fs::remove_file(sidecar).ok();
        }
        let mut damaged = std::fs::read(&path).unwrap();
        damaged[kept_bytes..].fill(0xAB);
        std::fs::write(&path, &damaged).unwrap();

        let opened =
            KeyValueStore(open_db::<KeyValueStore>(directory.path(), ReleaseChannel::Dev).await);
        assert!(
            opened.persistent(),
            "a database that can't be read must not turn off saving for good"
        );
        opened
            .write_kvp("key".to_string(), "value".to_string())
            .await
            .unwrap();
        drop(opened);
        let reopened =
            KeyValueStore(open_db::<KeyValueStore>(directory.path(), ReleaseChannel::Dev).await);
        assert_eq!(reopened.read_kvp("key").unwrap().as_deref(), Some("value"));

        let kept_aside = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .any(|entry| std::fs::read(entry.unwrap().path()).unwrap() == damaged);
        assert!(kept_aside, "the damaged file is kept for recovery");
    }
}

#[gpui::test]
async fn a_database_that_is_only_busy_or_unavailable_stays_in_place(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().unwrap();
    let path = db_path(directory.path(), ReleaseChannel::Dev);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let other_program = sqlez::connection::Connection::open_file(path.to_str().unwrap());
    assert!(other_program.persistent());
    other_program
        .exec("CREATE TABLE kept (value INTEGER)")
        .unwrap()()
    .unwrap();
    other_program.exec("BEGIN EXCLUSIVE").unwrap()().unwrap();
    let opened = open_db::<KeyValueStore>(directory.path(), ReleaseChannel::Dev).await;
    assert!(!opened.persistent());
    other_program.exec("ROLLBACK").unwrap()().unwrap();
    assert_eq!(
        other_program
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name = 'kept'")
            .unwrap()()
        .unwrap(),
        Some(1)
    );
    let is_only_database = |path: &Path| {
        std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .all(|entry| {
                let name = entry.unwrap().file_name().into_string().unwrap();
                !name.contains("damaged")
            })
    };
    assert!(is_only_database(&path));

    let blocked = tempfile::tempdir().unwrap();
    let blocked_path = db_path(blocked.path(), ReleaseChannel::Dev);
    std::fs::create_dir_all(&blocked_path).unwrap();
    let opened = open_db::<KeyValueStore>(blocked.path(), ReleaseChannel::Dev).await;
    assert!(!opened.persistent());
    assert!(blocked_path.is_dir());
    assert!(is_only_database(&blocked_path));
}
