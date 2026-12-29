use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use uuid::Uuid;

use crate::bindable::{Bind, Column, StaticColumnCount};
use crate::connection::Connection;
use crate::domain::{Domain, Migrator};
use crate::statement::Statement;
use crate::thread_safe_connection::{ThreadSafeConnection, locking_queue};

fn run(connection: &Connection, sql: &str) {
    connection.exec(sql).expect("valid SQL")().expect("the statement runs");
}

fn values(connection: &Connection, sql: &str) -> Vec<i64> {
    connection.select::<i64>(sql).expect("valid SQL")().expect("the query runs")
}

fn migrate(connection: &Connection, domain: &'static str, steps: &[&'static str]) -> bool {
    connection
        .migrate(domain, steps, &mut |_, _, _| false)
        .is_ok()
}

/// Writes the value into a new row and checks that it is read back.
fn assert_stored<T>(value: T)
where
    T: StaticColumnCount + Bind + Column + Clone + PartialEq + Debug,
{
    let connection = Connection::open_memory(None);
    let columns = vec!["?"; T::column_count()];
    let names: Vec<_> = (0..columns.len())
        .map(|index| format!("c{index}"))
        .collect();
    run(
        &connection,
        &format!("CREATE TABLE t ({})", names.join(", ")),
    );
    let insert = format!("INSERT INTO t VALUES ({})", columns.join(", "));
    connection.exec_bound::<T>(&insert).expect("valid SQL")(value.clone()).expect("insert");
    let read = connection
        .select_row::<T>("SELECT * FROM t")
        .expect("valid SQL")();
    assert_eq!(read.expect("the row is read"), Some(value));
}

#[test]
fn every_bindable_type_is_read_back_as_it_was_written() {
    assert_stored(i32::MAX);
    assert_stored(i64::MIN);
    assert_stored(4_000_000_000_u32);
    assert_stored(65_000_u16);
    assert_stored(987_654_321_u64);
    assert_stored(123_456_usize);
    assert_stored(1.5_f32);
    assert_stored(2.25_f64);
    assert_stored(false);
    assert_stored(String::new());
    assert_stored::<Arc<str>>(Arc::from("text"));
    assert_stored(PathBuf::from("/a/file"));
    assert_stored::<Arc<Path>>(Arc::from(Path::new("/a/file")));
    assert_stored(Uuid::from_u128(0x1234_5678_9abc_def0));
    assert_stored(Some(88_i64));
    assert_stored(None::<String>);
    assert_stored((1_i32, None::<i64>, "three".to_string(), 2.5_f64, true));
    assert_stored((1, 2, 3, 4, 5, 6, 7, 8, 9, 10));

    let connection = Connection::open_memory(None);
    let bytes = [1_u8, 2, 3, 4];
    let read = connection
        .select_row_bound::<&[u8; 4], [u8; 4]>("SELECT ?")
        .expect("valid SQL")(&bytes);
    assert_eq!(read.expect("the row is read"), Some(bytes));
}

#[test]
fn invalid_statements_and_parameters_are_errors() {
    let connection = Connection::open_memory(None);
    for sql in ["SELECT FROM", "SELECT 1\0"] {
        assert!(Statement::prepare(&connection, sql).is_err(), "{sql:?}");
    }
    let statement = Statement::prepare(&connection, "SELECT ?1").expect("valid SQL");
    for index in [0, 2] {
        assert!(statement.bind_int(index, 5).is_err(), "parameter {index}");
    }

    let cases = [
        ("", false),
        (";;;", false),
        ("CREATE TABLE a(x); SELECT x FROM a;", false),
        ("SELECT 1; SELECT FROM;", true),
    ];
    for (sql, is_error) in cases {
        let error = connection.sql_has_syntax_error(sql);
        assert_eq!(error.is_some(), is_error, "{sql:?}: {error:?}");
    }
}

#[test]
fn reading_one_row_fails_when_there_are_more() {
    let connection = Connection::open_memory(None);
    let cases = [
        ("SELECT 1 WHERE 0", Some(None)),
        ("SELECT 7", Some(Some(7))),
        ("SELECT 1 UNION ALL SELECT 2", None),
    ];
    for (sql, expected) in cases {
        let mut statement = Statement::prepare(&connection, sql).expect("valid SQL");
        assert_eq!(statement.maybe_row::<i32>().ok(), expected, "{sql}");
        assert_eq!(statement.row::<i32>().ok(), expected.flatten(), "{sql}");
    }
}

#[test]
fn a_failed_savepoint_with_rollback_keeps_nothing() {
    let connection = Connection::open_memory(None);
    run(&connection, "CREATE TABLE t (v)");
    let result = connection.with_savepoint_rollback::<(), _>("failing", || {
        run(&connection, "INSERT INTO t VALUES (1)");
        anyhow::bail!("fail")
    });
    assert!(result.is_err());
    assert_eq!(values(&connection, "SELECT v FROM t"), [0_i64; 0]);
}

#[test]
fn a_changed_migration_names_its_place_unless_the_change_is_allowed() {
    let connection = Connection::open_memory(None);
    assert!(migrate(&connection, "a", &["CREATE TABLE t (a)"]));
    assert!(migrate(&connection, "b", &["CREATE TABLE u (a)"]));
    run(&connection, "INSERT INTO t VALUES (9)");

    let error = connection
        .migrate("a", &["CREATE TABLE t (b)"], &mut |_, _, _| false)
        .expect_err("the step differs");
    assert!(
        error
            .to_string()
            .contains("Migration changed for a at step 0"),
        "{error}"
    );

    connection
        .migrate("a", &["CREATE TABLE t (b)"], &mut |_, _, _| true)
        .expect("the change is allowed");
    assert_eq!(values(&connection, "SELECT a FROM t"), [9]);
}

#[test]
fn a_migration_is_applied_completely_or_not_at_all() {
    let connection = Connection::open_memory(None);
    let steps = ["CREATE TABLE t (x)", "CREATE TABLE t (x)"];
    assert!(!migrate(&connection, "a", &steps));
    let tables = "SELECT COUNT(*) FROM sqlite_master WHERE name = 't'";
    assert_eq!(values(&connection, tables), [0]);
}

#[test]
fn a_migration_removes_rows_that_lost_their_parent() {
    let connection = Connection::open_memory(None);
    run(&connection, "PRAGMA foreign_keys = OFF");
    assert!(migrate(
        &connection,
        "a",
        &[
            "CREATE TABLE parent (id INTEGER PRIMARY KEY); \
             CREATE TABLE child (pid INTEGER REFERENCES parent(id)); \
             INSERT INTO parent VALUES (1), (2); INSERT INTO child VALUES (1), (2);",
            "DELETE FROM parent WHERE id = 1",
        ],
    ));
    assert_eq!(values(&connection, "SELECT pid FROM child"), [2]);
}

struct First;
impl Domain for First {
    const NAME: &str = "first";
    const MIGRATIONS: &[&str] = &["CREATE TABLE first (x)"];
}
struct Second;
impl Domain for Second {
    const NAME: &str = "second";
    const MIGRATIONS: &[&str] = &["CREATE TABLE second (x)"];
}

#[test]
fn several_domains_are_migrated_in_order() {
    let connection = Connection::open_memory(None);
    <(Second, First)>::migrate(&connection).expect("the migrations run");
    let domains = connection
        .select::<String>("SELECT domain FROM migrations ORDER BY rowid")
        .expect("valid SQL")();
    assert_eq!(domains.expect("the query runs"), ["second", "first"]);
}

#[test]
fn a_shared_connection_only_writes_through_its_write_queue() {
    let connection = pollster::block_on(
        ThreadSafeConnection::builder::<First>("sqlez_write_queue", false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .expect("the connection opens");
    assert!(!connection.can_write());
    let error = Statement::prepare(&connection, "INSERT INTO first VALUES (1)")
        .map(|_| ())
        .map_err(|error| error.to_string());
    assert!(
        matches!(&error, Err(message) if message.contains("not write capable")),
        "{error:?}"
    );

    let clone = connection.clone();
    let can_write = pollster::block_on(clone.write(|db| {
        run(db, "INSERT INTO first VALUES (42)");
        db.can_write()
    }));
    assert!(can_write);
    assert_eq!(values(&connection, "SELECT x FROM first"), [42]);
}

#[test]
fn a_backup_to_a_file_holds_the_data() {
    let source = Connection::open_memory(None);
    run(&source, "CREATE TABLE t (v)");
    run(&source, "INSERT INTO t VALUES (88)");
    let path = std::env::temp_dir().join(format!("flint-sqlez-backup-{}", Uuid::new_v4()));
    source.backup_main_to(&path).expect("the backup is written");
    let destination = Connection::open_file(&path.to_string_lossy());
    assert!(destination.persistent());
    assert_eq!(values(&destination, "SELECT v FROM t"), [88]);
    drop(destination);
    std::fs::remove_file(path).expect("the backup file exists");
}
