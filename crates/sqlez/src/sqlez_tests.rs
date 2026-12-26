#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1658 lines")
)]
use crate::bindable::{Column, StaticColumnCount};
use crate::connection::Connection;
use crate::domain::{Domain, Migrator};
use crate::statement::{SqlType, Statement};
use crate::thread_safe_connection::{ThreadSafeConnection, locking_queue};
use crate::util::UnboundedSyncSender;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_db_path(prefix: &str) -> PathBuf {
    let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "flint-sqlez-{prefix}-{}-{id}.sqlite",
        std::process::id()
    ))
}

fn allow_change(_: usize, _: &str, _: &str) -> bool {
    true
}

fn disallow_change(_: usize, _: &str, _: &str) -> bool {
    false
}

fn prepare_table(connection: &Connection, table: &str) {
    connection
        .exec(&format!("CREATE TABLE {table} (v)"))
        .unwrap()()
    .unwrap();
}

#[test]
fn memory_connection_without_name_is_not_persistent() {
    let connection = Connection::open_memory(None);
    assert!(!connection.persistent());
}

#[test]
fn memory_connection_without_name_can_write() {
    let connection = Connection::open_memory(None);
    assert!(connection.can_write());
}

#[test]
fn memory_connection_with_name_is_not_persistent() {
    let connection = Connection::open_memory(Some("sqlez_named_persistent_flag"));
    assert!(!connection.persistent());
}

#[test]
fn memory_connection_with_name_can_write() {
    let connection = Connection::open_memory(Some("sqlez_named_write_flag"));
    assert!(connection.can_write());
}

#[test]
fn open_file_memory_uri_is_persistent_flag_true() {
    let connection = Connection::open_file(":memory:");
    assert!(connection.persistent());
    assert!(connection.can_write());
}

#[test]
fn open_file_creates_usable_database() {
    let path = temp_db_path("open_file");
    let connection = Connection::open_file(path.to_string_lossy().as_ref());
    assert!(connection.persistent());
    connection
        .exec("CREATE TABLE created (value INTEGER)")
        .unwrap()()
    .unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name='created'")
            .unwrap()()
        .unwrap(),
        Some(1)
    );
    drop(connection);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "The error has to be handled"
    )]
    let _ = std::fs::remove_file(path);
}

#[test]
fn shared_named_memory_connections_share_schema_and_rows() {
    let name = "sqlez_shared_named_memory_roundtrip";
    let first = Connection::open_memory(Some(name));
    prepare_table(&first, "shared");
    first
        .exec_bound::<i64>("INSERT INTO shared (v) VALUES (?)")
        .unwrap()(9)
    .unwrap();
    let second = Connection::open_memory(Some(name));
    assert_eq!(
        second.select_row::<i64>("SELECT v FROM shared").unwrap()().unwrap(),
        Some(9)
    );
}

#[test]
fn unnamed_memory_connections_are_isolated() {
    let first = Connection::open_memory(None);
    prepare_table(&first, "isolated");
    first
        .exec_bound::<i64>("INSERT INTO isolated (v) VALUES (?)")
        .unwrap()(7)
    .unwrap();
    assert_eq!(
        first.select_row::<i64>("SELECT v FROM isolated").unwrap()().unwrap(),
        Some(7)
    );
    let second = Connection::open_memory(None);
    assert!(second.select_row::<i64>("SELECT v FROM isolated").is_err());
    prepare_table(&second, "isolated");
    assert_eq!(
        second.select_row::<i64>("SELECT v FROM isolated").unwrap()().unwrap(),
        None
    );
    assert_eq!(
        first.select_row::<i64>("SELECT v FROM isolated").unwrap()().unwrap(),
        Some(7)
    );
}

#[test]
fn sql_has_syntax_error_accepts_create_table() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("CREATE TABLE test(value INTEGER)")
            .is_none()
    );
}

#[test]
fn sql_has_syntax_error_accepts_select() {
    let connection = Connection::open_memory(None);
    assert!(connection.sql_has_syntax_error("SELECT 1").is_none());
}

#[test]
fn sql_has_syntax_error_accepts_multiple_statements() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("CREATE TABLE a(x); INSERT INTO a VALUES (1); SELECT x FROM a;")
            .is_none()
    );
}

#[test]
fn sql_has_syntax_error_detects_invalid_select() {
    let connection = Connection::open_memory(None);
    assert!(connection.sql_has_syntax_error("SELECT FROM").is_some());
}

#[test]
fn sql_has_syntax_error_detects_invalid_create() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("CREATE TABEL broken (x)")
            .is_some()
    );
}

#[test]
fn sql_has_syntax_error_accepts_alter_table_add() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("ALTER TABLE test ADD x TEXT")
            .is_none()
    );
}

#[test]
fn sql_has_syntax_error_rejects_alter_table_typo() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("ALTER TABLE test AAD x TEXT")
            .is_some()
    );
}

#[test]
fn sql_has_syntax_error_accepts_alter_table_rename_column() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("ALTER TABLE test RENAME COLUMN old TO new")
            .is_none()
    );
}

#[test]
fn sql_has_syntax_error_accepts_alter_table_drop_column() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("ALTER TABLE test DROP COLUMN obsolete")
            .is_none()
    );
}

#[test]
fn sql_has_syntax_error_ignores_empty_sql() {
    let connection = Connection::open_memory(None);
    assert!(connection.sql_has_syntax_error("").is_none());
}

#[test]
fn sql_has_syntax_error_ignores_only_semicolons() {
    let connection = Connection::open_memory(None);
    assert!(connection.sql_has_syntax_error(";;;").is_none());
}

#[test]
fn sql_has_syntax_error_finds_error_after_valid_statement() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .sql_has_syntax_error("SELECT 1; SELECT FROM;")
            .is_some()
    );
}

#[test]
fn statement_prepare_rejects_invalid_sql() {
    let connection = Connection::open_memory(None);
    assert!(Statement::prepare(&connection, "SELECT FROM").is_err());
}

#[test]
fn statement_prepare_rejects_interior_nul() {
    let connection = Connection::open_memory(None);
    assert!(Statement::prepare(&connection, "SELECT 1\0").is_err());
}

#[test]
fn statement_prepare_accepts_empty_query() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "").unwrap();
    assert_eq!(statement.parameter_count(), 0);
}

#[test]
fn statement_parameter_count_without_parameters() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "SELECT 1").unwrap();
    assert_eq!(statement.parameter_count(), 0);
}

#[test]
fn statement_parameter_count_single_parameter() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    assert_eq!(statement.parameter_count(), 1);
}

#[test]
fn statement_parameter_count_numbered_parameters() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "SELECT ?1, ?2, ?3").unwrap();
    assert_eq!(statement.parameter_count(), 3);
}

#[test]
fn statement_parameter_count_is_max_across_statements() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "SELECT ?1; SELECT ?1, ?2, ?3").unwrap();
    assert_eq!(statement.parameter_count(), 3);
}

#[test]
fn statement_bind_int_and_read() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_int(1, 17).unwrap();
    assert_eq!(statement.row::<i32>().unwrap(), 17);
}

#[test]
fn statement_bind_int64_preserves_large_value() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_int64(1, 9_000_000_000).unwrap();
    assert_eq!(statement.row::<i64>().unwrap(), 9_000_000_000);
}

#[test]
fn statement_bind_double_and_read() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_double(1, 3.25).unwrap();
    assert_eq!(statement.row::<f64>().unwrap(), 3.25);
}

#[test]
fn statement_bind_text_and_read() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_text(1, "hello").unwrap();
    assert_eq!(statement.row::<String>().unwrap(), "hello");
}

#[test]
fn statement_bind_text_preserves_unicode() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_text(1, "привет мир").unwrap();
    assert_eq!(statement.row::<String>().unwrap(), "привет мир");
}

#[test]
fn statement_bind_text_preserves_empty_string() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_text(1, "").unwrap();
    assert_eq!(statement.row::<String>().unwrap(), "");
}

#[test]
fn statement_bind_blob_and_read() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_blob(1, &[1, 2, 3, 255]).unwrap();
    assert_eq!(
        statement
            .single(|s| s.column_blob(0).map(|bytes| bytes.to_vec()))
            .unwrap(),
        vec![1, 2, 3, 255]
    );
}

#[test]
fn statement_bind_empty_blob_roundtrips() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_blob(1, &[]).unwrap();
    assert_eq!(
        statement
            .single(|s| s.column_blob(0).map(|bytes| bytes.to_vec()))
            .unwrap(),
        Vec::<u8>::new()
    );
}

#[test]
fn statement_bind_null_reads_as_null_column_type() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    statement.bind_null(1).unwrap();
    assert_eq!(
        statement.single(|s| s.column_type(0)).unwrap(),
        SqlType::Null
    );
    statement.reset();
    statement.bind_null(1).unwrap();
    assert_eq!(statement.maybe_row::<Option<i64>>().unwrap(), Some(None));
}

#[test]
fn statement_bind_out_of_range_parameter_errors() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "SELECT ?1").unwrap();
    assert!(statement.bind_int(2, 5).is_err());
}

#[test]
fn statement_bind_at_zero_errors() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "SELECT ?1").unwrap();
    assert!(statement.bind_int(0, 5).is_err());
}

#[test]
fn statement_generic_bind_and_with_bindings() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT ?").unwrap();
    assert_eq!(statement.bind(&44i32, 1).unwrap(), 2);
    statement.with_bindings(&55i32).unwrap();
    assert_eq!(statement.row::<i32>().unwrap(), 55);
}

#[test]
fn statement_column_type_identifies_integer() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 42").unwrap();
    assert_eq!(
        statement.single(|s| s.column_type(0)).unwrap(),
        SqlType::Integer
    );
}

#[test]
fn statement_column_type_identifies_float() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 1.5").unwrap();
    assert_eq!(
        statement.single(|s| s.column_type(0)).unwrap(),
        SqlType::Float
    );
}

#[test]
fn statement_column_type_identifies_text() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 'text'").unwrap();
    assert_eq!(
        statement.single(|s| s.column_type(0)).unwrap(),
        SqlType::Text
    );
}

#[test]
fn statement_column_type_identifies_blob() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT x'0102'").unwrap();
    assert_eq!(
        statement.single(|s| s.column_type(0)).unwrap(),
        SqlType::Blob
    );
}

#[test]
fn statement_column_type_identifies_null() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT NULL").unwrap();
    assert_eq!(
        statement.single(|s| s.column_type(0)).unwrap(),
        SqlType::Null
    );
}

#[test]
fn statement_executes_multiple_step_insert() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "multi");
    let mut statement = Statement::prepare(
        &connection,
        "INSERT INTO multi (v) VALUES (1); INSERT INTO multi (v) VALUES (2)",
    )
    .unwrap();
    statement.exec().unwrap();
    assert_eq!(
        connection
            .select::<i64>("SELECT v FROM multi ORDER BY v")
            .unwrap()()
        .unwrap(),
        vec![1, 2]
    );
}

#[test]
fn statement_rows_collects_all_values() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(
        &connection,
        "SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3",
    )
    .unwrap();
    assert_eq!(statement.rows::<i32>().unwrap(), vec![1, 2, 3]);
}

#[test]
fn statement_map_transforms_each_row() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(
        &connection,
        "SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3",
    )
    .unwrap();
    let doubled = statement
        .map(|s| s.column::<i32>().map(|value| value * 2))
        .unwrap();
    assert_eq!(doubled, vec![2, 4, 6]);
}

#[test]
fn statement_single_reads_one_row() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 'only'").unwrap();
    assert_eq!(statement.row::<String>().unwrap(), "only");
}

#[test]
fn statement_single_errors_on_no_rows() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 1 WHERE 0").unwrap();
    assert!(statement.row::<i32>().is_err());
}

#[test]
fn statement_single_errors_on_multiple_rows() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 1 UNION ALL SELECT 2").unwrap();
    assert!(statement.row::<i32>().is_err());
}

#[test]
fn statement_maybe_returns_none_for_no_rows() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 1 WHERE 0").unwrap();
    assert_eq!(statement.maybe_row::<i32>().unwrap(), None);
}

#[test]
fn statement_maybe_returns_some_for_one_row() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 7").unwrap();
    assert_eq!(statement.maybe_row::<i32>().unwrap(), Some(7));
}

#[test]
fn statement_maybe_errors_for_multiple_rows() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 1 UNION ALL SELECT 2").unwrap();
    assert!(statement.maybe_row::<i32>().is_err());
}

#[test]
fn statement_reset_allows_repeated_rows_calls() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 5").unwrap();
    assert_eq!(statement.rows::<i32>().unwrap(), vec![5]);
    statement.reset();
    assert_eq!(statement.rows::<i32>().unwrap(), vec![5]);
}

#[test]
fn statement_rows_auto_resets_between_calls() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 1 UNION ALL SELECT 2").unwrap();
    assert_eq!(statement.rows::<i32>().unwrap(), vec![1, 2]);
    assert_eq!(statement.rows::<i32>().unwrap(), vec![1, 2]);
}

#[test]
fn write_statement_rejected_on_read_only_connection() {
    let name = "sqlez_write_statement_rejected_on_read_only_connection";
    let connection = ThreadSafeConnection::new(name, false, None, Some(locking_queue()));
    match Statement::prepare(&connection, "CREATE TABLE rejected (v)") {
        Ok(_) => panic!("write statement should be rejected"),
        Err(error) => assert!(error.to_string().contains("not write capable")),
    }
}

#[test]
fn read_statement_allowed_on_read_only_connection() {
    let name = "sqlez_read_statement_allowed_on_read_only_connection";
    let connection = ThreadSafeConnection::new(name, false, None, Some(locking_queue()));
    let mut statement = Statement::prepare(&connection, "SELECT 3").unwrap();
    assert_eq!(statement.row::<i32>().unwrap(), 3);
}

#[test]
fn exec_reports_sql_error_for_invalid_query() {
    let connection = Connection::open_memory(None);
    assert!(connection.exec("CREATE TABEL broken (x)").is_err());
}

#[test]
fn exec_bound_inserts_and_select_reads() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "bound");
    connection
        .exec_bound::<i64>("INSERT INTO bound (v) VALUES (?)")
        .unwrap()(123)
    .unwrap();
    assert_eq!(
        connection.select_row::<i64>("SELECT v FROM bound").unwrap()().unwrap(),
        Some(123)
    );
}

#[test]
fn select_bound_filters_rows() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "filtered");
    let mut insert = connection
        .exec_bound::<i64>("INSERT INTO filtered (v) VALUES (?)")
        .unwrap();
    insert(1).unwrap();
    insert(2).unwrap();
    insert(3).unwrap();
    let values = connection
        .select_bound::<i64, i64>("SELECT v FROM filtered WHERE v > ? ORDER BY v")
        .unwrap()(1)
    .unwrap();
    assert_eq!(values, vec![2, 3]);
}

#[test]
fn select_row_bound_finds_matching_row() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "row_bound");
    connection
        .exec_bound::<i64>("INSERT INTO row_bound (v) VALUES (?)")
        .unwrap()(10)
    .unwrap();
    connection
        .exec_bound::<i64>("INSERT INTO row_bound (v) VALUES (?)")
        .unwrap()(20)
    .unwrap();
    assert_eq!(
        connection
            .select_row_bound::<i64, i64>("SELECT v FROM row_bound WHERE v = ?")
            .unwrap()(20)
        .unwrap(),
        Some(20)
    );
    assert_eq!(
        connection
            .select_row_bound::<i64, i64>("SELECT v FROM row_bound WHERE v = ?")
            .unwrap()(30)
        .unwrap(),
        None
    );
}

#[test]
fn select_row_bound_errors_on_duplicate_rows() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "dupes");
    let mut insert = connection
        .exec_bound::<i64>("INSERT INTO dupes (v) VALUES (?)")
        .unwrap();
    insert(1).unwrap();
    insert(1).unwrap();
    assert!(
        connection
            .select_row_bound::<i64, i64>("SELECT v FROM dupes WHERE v = ?")
            .unwrap()(1)
        .is_err()
    );
}

macro_rules! typed_roundtrip_tests {
    ($(($fn_name:ident, $ty:ty, $value:expr)),+ $(,)?) => {
        $(
            #[test]
            fn $fn_name() {
                let connection = Connection::open_memory(None);
                prepare_table(&connection, "typed");
                let value: $ty = $value;
                connection
                    .exec_bound::<$ty>("INSERT INTO typed (v) VALUES (?)")
                    .unwrap()(value.clone())
                    .unwrap();
                assert_eq!(
                    connection
                        .select_row::<$ty>("SELECT v FROM typed")
                        .unwrap()()
                        .unwrap(),
                    Some(value)
                );
            }
        )+
    };
}

typed_roundtrip_tests!(
    (typed_roundtrip_bool_true, bool, true),
    (typed_roundtrip_bool_false, bool, false),
    (typed_roundtrip_i32_negative, i32, -42),
    (typed_roundtrip_i32_max, i32, i32::MAX),
    (typed_roundtrip_i64_large, i64, 1_234_567_890_123),
    (typed_roundtrip_i64_min, i64, i64::MIN),
    (typed_roundtrip_u64_value, u64, 987_654_321),
    (typed_roundtrip_u32_value, u32, 4_000_000_000),
    (typed_roundtrip_u16_value, u16, 65_000),
    (typed_roundtrip_usize_value, usize, 123_456),
    (typed_roundtrip_f32_value, f32, 1.5),
    (typed_roundtrip_f64_value, f64, 2.25),
    (typed_roundtrip_string_value, String, "hello".to_string()),
    (typed_roundtrip_string_unicode, String, "данные".to_string()),
    (typed_roundtrip_arc_str, Arc<str>, Arc::from("shared text")),
    (typed_roundtrip_vec_bytes, Vec<u8>, vec![0, 1, 2, 255]),
    (typed_roundtrip_pathbuf, PathBuf, PathBuf::from("/tmp/example/file.txt")),
    (typed_roundtrip_arc_path, Arc<Path>, Arc::from(Path::new("/tmp/arc/path"))),
    (typed_roundtrip_uuid_nil, Uuid, Uuid::nil()),
    (typed_roundtrip_uuid_random, Uuid, Uuid::from_u128(0x1234_5678_9abc_def0_1111_2222_3333_4444)),
    (typed_roundtrip_option_some_i64, Option<i64>, Some(88)),
    (typed_roundtrip_option_none_i64, Option<i64>, None),
    (typed_roundtrip_option_some_string, Option<String>, Some("opt".to_string())),
    (typed_roundtrip_option_none_string, Option<String>, None),
    (typed_roundtrip_option_some_bool, Option<bool>, Some(true)),
    (typed_roundtrip_option_none_bool, Option<bool>, None),
);

#[test]
fn byte_array_bind_reference_reads_back_as_array() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "byte_array");
    let value = [1u8, 2, 3, 4];
    connection
        .exec_bound::<&[u8; 4]>("INSERT INTO byte_array (v) VALUES (?)")
        .unwrap()(&value)
    .unwrap();
    assert_eq!(
        connection
            .select_row::<[u8; 4]>("SELECT v FROM byte_array")
            .unwrap()()
        .unwrap(),
        Some(value)
    );
}

#[test]
fn tuple_two_column_roundtrip() {
    let connection = Connection::open_memory(None);
    connection
        .exec("CREATE TABLE pairs (a INTEGER, b TEXT)")
        .unwrap()()
    .unwrap();
    let value = (7i64, "seven".to_string());
    connection
        .exec_bound::<(i64, String)>("INSERT INTO pairs (a, b) VALUES (?, ?)")
        .unwrap()(value.clone())
    .unwrap();
    assert_eq!(
        connection
            .select_row::<(i64, String)>("SELECT a, b FROM pairs")
            .unwrap()()
        .unwrap(),
        Some(value)
    );
}

#[test]
fn tuple_three_column_roundtrip() {
    let connection = Connection::open_memory(None);
    connection
        .exec("CREATE TABLE triples (a INTEGER, b REAL, c TEXT)")
        .unwrap()()
    .unwrap();
    let value = (1i32, 2.5f64, "three".to_string());
    connection
        .exec_bound::<(i32, f64, String)>("INSERT INTO triples VALUES (?, ?, ?)")
        .unwrap()(value.clone())
    .unwrap();
    assert_eq!(
        connection
            .select_row::<(i32, f64, String)>("SELECT a, b, c FROM triples")
            .unwrap()()
        .unwrap(),
        Some(value)
    );
}

#[test]
fn tuple_four_column_roundtrip() {
    let connection = Connection::open_memory(None);
    connection
        .exec("CREATE TABLE quads (a INTEGER, b TEXT, c INTEGER, d TEXT)")
        .unwrap()()
    .unwrap();
    let value = (1i64, "a".to_string(), 2i64, "b".to_string());
    connection
        .exec_bound::<(i64, String, i64, String)>("INSERT INTO quads VALUES (?, ?, ?, ?)")
        .unwrap()(value.clone())
    .unwrap();
    assert_eq!(
        connection
            .select_row::<(i64, String, i64, String)>("SELECT * FROM quads")
            .unwrap()()
        .unwrap(),
        Some(value)
    );
}

#[test]
fn tuple_five_column_roundtrip() {
    let connection = Connection::open_memory(None);
    connection
        .exec("CREATE TABLE fives (a INTEGER, b INTEGER, c INTEGER, d INTEGER, e INTEGER)")
        .unwrap()()
    .unwrap();
    let value = (1i32, 2i32, 3i32, 4i32, 5i32);
    connection
        .exec_bound::<(i32, i32, i32, i32, i32)>("INSERT INTO fives VALUES (?, ?, ?, ?, ?)")
        .unwrap()(value)
    .unwrap();
    assert_eq!(
        connection
            .select_row::<(i32, i32, i32, i32, i32)>("SELECT * FROM fives")
            .unwrap()()
        .unwrap(),
        Some(value)
    );
}

#[test]
fn tuple_ten_column_roundtrip() {
    let connection = Connection::open_memory(None);
    connection
        .exec("CREATE TABLE tens (a INTEGER, b INTEGER, c INTEGER, d INTEGER, e INTEGER, f INTEGER, g INTEGER, h INTEGER, i INTEGER, j INTEGER)")
        .unwrap()()
        .unwrap();
    let value = (1i32, 2i32, 3i32, 4i32, 5i32, 6i32, 7i32, 8i32, 9i32, 10i32);
    connection
        .exec_bound::<(i32, i32, i32, i32, i32, i32, i32, i32, i32, i32)>(
            "INSERT INTO tens VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .unwrap()(value)
    .unwrap();
    assert_eq!(
        connection
            .select_row::<(i32, i32, i32, i32, i32, i32, i32, i32, i32, i32)>("SELECT * FROM tens")
            .unwrap()()
        .unwrap(),
        Some(value)
    );
}

#[test]
fn option_unit_binds_without_parameters() {
    let connection = Connection::open_memory(None);
    let statement = Statement::prepare(&connection, "SELECT 1").unwrap();
    assert_eq!(statement.bind(&None::<()>, 1).unwrap(), 1);
}

#[test]
fn static_column_count_primitives() {
    assert_eq!(bool::column_count(), 1);
    assert_eq!(i32::column_count(), 1);
    assert_eq!(i64::column_count(), 1);
    assert_eq!(u16::column_count(), 1);
    assert_eq!(f64::column_count(), 1);
    assert_eq!(String::column_count(), 1);
}

#[test]
fn static_column_count_unit_is_zero() {
    assert_eq!(<()>::column_count(), 0);
}

#[test]
fn static_column_count_option_matches_inner() {
    assert_eq!(<Option<i64>>::column_count(), 1);
    assert_eq!(<Option<()>>::column_count(), 0);
}

#[test]
fn static_column_count_arrays_multiply() {
    assert_eq!(<[i32; 3]>::column_count(), 3);
    assert_eq!(<[Option<i64>; 4]>::column_count(), 4);
}

#[test]
fn static_column_count_tuples_sum() {
    assert_eq!(<(i32, i64)>::column_count(), 2);
    assert_eq!(<(i32, String, f64)>::column_count(), 3);
    assert_eq!(<(i32, (), i64)>::column_count(), 2);
}

#[test]
fn savepoint_commits_on_ok() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "sp_ok");
    connection
        .with_savepoint("ok", || {
            connection
                .exec_bound::<i64>("INSERT INTO sp_ok (v) VALUES (?)")
                .unwrap()(1)?;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        connection.select_row::<i64>("SELECT v FROM sp_ok").unwrap()().unwrap(),
        Some(1)
    );
}

#[test]
fn savepoint_rolls_back_on_error() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "sp_err");
    let result: anyhow::Result<()> = connection.with_savepoint("err", || {
        connection
            .exec_bound::<i64>("INSERT INTO sp_err (v) VALUES (?)")
            .unwrap()(2)?;
        anyhow::bail!("abort")
    });
    assert!(result.is_err());
    assert_eq!(
        connection
            .select_row::<i64>("SELECT v FROM sp_err")
            .unwrap()()
        .unwrap(),
        None
    );
}

#[test]
fn savepoint_rollback_helper_commits_some() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "sp_some");
    let value = connection
        .with_savepoint_rollback("some", || {
            connection
                .exec_bound::<i64>("INSERT INTO sp_some (v) VALUES (?)")
                .unwrap()(3)?;
            Ok(Some(33))
        })
        .unwrap();
    assert_eq!(value, Some(33));
    assert_eq!(
        connection
            .select_row::<i64>("SELECT v FROM sp_some")
            .unwrap()()
        .unwrap(),
        Some(3)
    );
}

#[test]
fn savepoint_rollback_helper_rolls_back_none() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "sp_none");
    let value: Option<()> = connection
        .with_savepoint_rollback("none", || {
            connection
                .exec_bound::<i64>("INSERT INTO sp_none (v) VALUES (?)")
                .unwrap()(4)?;
            Ok(None)
        })
        .unwrap();
    assert_eq!(value, None);
    assert_eq!(
        connection
            .select_row::<i64>("SELECT v FROM sp_none")
            .unwrap()()
        .unwrap(),
        None
    );
}

#[test]
fn savepoint_rollback_helper_rolls_back_error() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "sp_none_err");
    let result: anyhow::Result<Option<()>> = connection.with_savepoint_rollback("none_err", || {
        connection
            .exec_bound::<i64>("INSERT INTO sp_none_err (v) VALUES (?)")
            .unwrap()(5)?;
        anyhow::bail!("fail")
    });
    assert!(result.is_err());
    assert_eq!(
        connection
            .select_row::<i64>("SELECT v FROM sp_none_err")
            .unwrap()()
        .unwrap(),
        None
    );
}

#[test]
fn nested_savepoints_inner_rollback_keeps_outer_changes() {
    let connection = Connection::open_memory(None);
    prepare_table(&connection, "nested_sp");
    connection
        .with_savepoint("outer", || {
            connection
                .exec_bound::<i64>("INSERT INTO nested_sp (v) VALUES (?)")
                .unwrap()(1)?;
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _: anyhow::Result<()> = connection.with_savepoint("inner", || {
                connection
                    .exec_bound::<i64>("INSERT INTO nested_sp (v) VALUES (?)")
                    .unwrap()(2)?;
                anyhow::bail!("inner failure")
            });
            Ok(())
        })
        .unwrap();
    assert_eq!(
        connection
            .select::<i64>("SELECT v FROM nested_sp ORDER BY v")
            .unwrap()()
        .unwrap(),
        vec![1]
    );
}

#[test]
fn migration_records_applied_steps() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "domain_a",
            &["CREATE TABLE mig_a (x INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    let steps = connection
        .select::<(String, usize)>("SELECT domain, step FROM migrations")
        .unwrap()()
    .unwrap();
    assert_eq!(steps, vec![("domain_a".to_string(), 0)]);
}

#[test]
fn migration_second_call_does_not_rerun() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "domain_rerun",
            &["CREATE TABLE mig_rerun (x INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    connection
        .exec("INSERT INTO mig_rerun (x) VALUES (5)")
        .unwrap()()
    .unwrap();
    connection
        .migrate(
            "domain_rerun",
            &["CREATE TABLE mig_rerun (x INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT x FROM mig_rerun")
            .unwrap()()
        .unwrap(),
        Some(5)
    );
}

#[test]
fn migration_appends_new_steps() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "domain_steps",
            &["CREATE TABLE step_one (x INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    connection
        .migrate(
            "domain_steps",
            &[
                "CREATE TABLE step_one (x INTEGER)",
                "CREATE TABLE step_two (y INTEGER)",
            ],
            &mut disallow_change,
        )
        .unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name='step_two'")
            .unwrap()()
        .unwrap(),
        Some(1)
    );
}

#[test]
fn migration_domains_are_tracked_independently() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "first_domain",
            &["CREATE TABLE first_domain_table (x INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    connection
        .migrate(
            "second_domain",
            &["CREATE TABLE second_domain_table (x INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    let count = connection
        .select_row::<i64>("SELECT COUNT(*) FROM migrations")
        .unwrap()()
    .unwrap();
    assert_eq!(count, Some(2));
}

#[test]
fn migration_change_error_names_domain_and_step() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "domain_change",
            &["CREATE TABLE t (a INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    let error = connection
        .migrate(
            "domain_change",
            &["CREATE TABLE t (b INTEGER)"],
            &mut disallow_change,
        )
        .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("domain_change"));
    assert!(message.contains("step 0"));
}

#[test]
fn migration_change_callback_receives_old_and_new_sql() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "domain_callback",
            &["CREATE TABLE cb (a INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    let mut seen = None;
    connection
        .migrate(
            "domain_callback",
            &["CREATE TABLE cb (b INTEGER)"],
            &mut |index, old, new| {
                seen = Some((index, old.to_string(), new.to_string()));
                false
            },
        )
        .unwrap_err();
    let (index, old_sql, new_sql) = seen.unwrap();
    assert_eq!(index, 0);
    assert!(old_sql.contains("a INTEGER"));
    assert!(new_sql.contains("b INTEGER"));
}

#[test]
fn migration_change_allowed_skips_replacement() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "domain_allow",
            &["CREATE TABLE allowed (a INTEGER)"],
            &mut disallow_change,
        )
        .unwrap();
    connection
        .exec("INSERT INTO allowed (a) VALUES (9)")
        .unwrap()()
    .unwrap();
    connection
        .migrate(
            "domain_allow",
            &["CREATE TABLE allowed (b INTEGER)"],
            &mut allow_change,
        )
        .unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT a FROM allowed")
            .unwrap()()
        .unwrap(),
        Some(9)
    );
}

#[test]
fn migration_failure_rolls_back_whole_migration() {
    let connection = Connection::open_memory(None);
    assert!(
        connection
            .migrate(
                "domain_fail",
                &[
                    "CREATE TABLE partial_step (x INTEGER)",
                    "CREATE TABLE partial_step (x INTEGER)",
                ],
                &mut disallow_change,
            )
            .is_err()
    );
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name='partial_step'")
            .unwrap()()
        .unwrap(),
        Some(0)
    );
}

#[test]
fn migration_formatting_difference_is_detected_as_change() {
    let connection = Connection::open_memory(None);
    connection
        .migrate(
            "domain_format",
            &["CREATE TABLE format_check (a INTEGER, b TEXT);"],
            &mut disallow_change,
        )
        .unwrap();
    let error = connection
        .migrate(
            "domain_format",
            &["CREATE TABLE format_check( a INTEGER , b TEXT )"],
            &mut disallow_change,
        )
        .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("Migration changed for domain_format at step 0"));
    assert!(message.contains("CREATE TABLE format_check (a INTEGER, b TEXT);"));
}

#[test]
fn migration_removes_orphaned_child_rows() {
    let connection = Connection::open_memory(None);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "The error has to be handled"
    )]
    let _ = connection.exec("PRAGMA foreign_keys = OFF").unwrap()();
    connection
        .migrate(
            "domain_orphan",
            &[
                "CREATE TABLE parent_t (id INTEGER PRIMARY KEY); CREATE TABLE child_t (pid INTEGER REFERENCES parent_t(id)); INSERT INTO parent_t VALUES (1); INSERT INTO child_t VALUES (1);",
                "DELETE FROM parent_t WHERE id = 1",
            ],
            &mut allow_change,
        )
        .unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM parent_t")
            .unwrap()()
        .unwrap(),
        Some(0)
    );
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM child_t")
            .unwrap()()
        .unwrap(),
        Some(0)
    );
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM pragma_foreign_key_check")
            .unwrap()()
        .unwrap(),
        Some(0)
    );
}

#[test]
fn domain_migrator_runs_migrations_for_single_domain() {
    struct SingleDomain;
    impl Domain for SingleDomain {
        const NAME: &'static str = "single_domain";
        const MIGRATIONS: &[&str] = &["CREATE TABLE single_domain_table (x INTEGER)"];
    }
    let connection = Connection::open_memory(None);
    SingleDomain::migrate(&connection).unwrap();
    assert_eq!(
        connection
            .select_row::<i64>(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='single_domain_table'"
            )
            .unwrap()()
        .unwrap(),
        Some(1)
    );
}

#[test]
fn domain_default_change_policy_disallows_changes() {
    struct FixedDomain;
    impl Domain for FixedDomain {
        const NAME: &'static str = "fixed_domain";
        const MIGRATIONS: &[&str] = &["CREATE TABLE fixed_domain_table (x INTEGER)"];
    }
    let connection = Connection::open_memory(None);
    FixedDomain::migrate(&connection).unwrap();
    assert!(
        connection
            .migrate(
                FixedDomain::NAME,
                &["CREATE TABLE fixed_domain_table (y TEXT)"],
                &mut |index, old, new| {
                    <FixedDomain as Domain>::should_allow_migration_change(index, old, new)
                },
            )
            .is_err()
    );
}

#[test]
fn unit_migrator_is_noop() {
    let connection = Connection::open_memory(None);
    <()>::migrate(&connection).unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name='migrations'")
            .unwrap()()
        .unwrap(),
        Some(0)
    );
}

#[test]
fn pair_migrator_runs_both_domains() {
    struct PairA;
    impl Domain for PairA {
        const NAME: &'static str = "pair_a";
        const MIGRATIONS: &[&str] = &["CREATE TABLE pair_a_table (x INTEGER)"];
    }
    struct PairB;
    impl Domain for PairB {
        const NAME: &'static str = "pair_b";
        const MIGRATIONS: &[&str] = &["CREATE TABLE pair_b_table (x INTEGER)"];
    }
    let connection = Connection::open_memory(None);
    <(PairA, PairB)>::migrate(&connection).unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'pair_%_table'")
            .unwrap()()
        .unwrap(),
        Some(2)
    );
}

#[test]
fn triple_migrator_runs_in_order() {
    struct TriA;
    impl Domain for TriA {
        const NAME: &'static str = "tri_a";
        const MIGRATIONS: &[&str] = &["CREATE TABLE tri_a_table (x INTEGER)"];
    }
    struct TriB;
    impl Domain for TriB {
        const NAME: &'static str = "tri_b";
        const MIGRATIONS: &[&str] = &["CREATE TABLE tri_b_table (x INTEGER)"];
    }
    struct TriC;
    impl Domain for TriC {
        const NAME: &'static str = "tri_c";
        const MIGRATIONS: &[&str] = &["CREATE TABLE tri_c_table (x INTEGER)"];
    }
    let connection = Connection::open_memory(None);
    <(TriA, TriB, TriC)>::migrate(&connection).unwrap();
    let domains = connection
        .select::<String>("SELECT domain FROM migrations ORDER BY rowid")
        .unwrap()()
    .unwrap();
    assert_eq!(domains, vec!["tri_a", "tri_b", "tri_c"]);
}

#[test]
fn five_tuple_migrator_runs_all_domains() {
    struct FiveA;
    impl Domain for FiveA {
        const NAME: &'static str = "five_a";
        const MIGRATIONS: &[&str] = &["CREATE TABLE five_a_table (x INTEGER)"];
    }
    struct FiveB;
    impl Domain for FiveB {
        const NAME: &'static str = "five_b";
        const MIGRATIONS: &[&str] = &["CREATE TABLE five_b_table (x INTEGER)"];
    }
    struct FiveC;
    impl Domain for FiveC {
        const NAME: &'static str = "five_c";
        const MIGRATIONS: &[&str] = &["CREATE TABLE five_c_table (x INTEGER)"];
    }
    struct FiveD;
    impl Domain for FiveD {
        const NAME: &'static str = "five_d";
        const MIGRATIONS: &[&str] = &["CREATE TABLE five_d_table (x INTEGER)"];
    }
    struct FiveE;
    impl Domain for FiveE {
        const NAME: &'static str = "five_e";
        const MIGRATIONS: &[&str] = &["CREATE TABLE five_e_table (x INTEGER)"];
    }
    let connection = Connection::open_memory(None);
    <(FiveA, FiveB, FiveC, FiveD, FiveE)>::migrate(&connection).unwrap();
    let count = connection
        .select_row::<i64>("SELECT COUNT(*) FROM migrations")
        .unwrap()()
    .unwrap();
    assert_eq!(count, Some(5));
}

#[test]
fn thread_safe_connection_builds_with_locking_queue() {
    let name = "sqlez_thread_safe_builds_locking";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<()>(name, false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    assert!(!connection.persistent());
}

#[test]
fn thread_safe_connection_write_commits_to_shared_db() {
    let name = "sqlez_thread_safe_write_commits";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<()>(name, false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    futures::executor::block_on(connection.write(|db| {
        db.exec("CREATE TABLE ts (v INTEGER)")?()?;
        db.exec_bound::<i64>("INSERT INTO ts (v) VALUES (?)")?(42)?;
        Ok::<(), anyhow::Error>(())
    }))
    .unwrap();
    assert_eq!(
        connection.select_row::<i64>("SELECT v FROM ts").unwrap()().unwrap(),
        Some(42)
    );
}

#[test]
fn thread_safe_connection_write_returns_callback_value() {
    let name = "sqlez_thread_safe_write_returns";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<()>(name, false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    let value = futures::executor::block_on(
        connection.write(|db| db.select_row::<i64>("SELECT 123").unwrap()().unwrap()),
    );
    assert_eq!(value, Some(123));
}

#[test]
fn thread_safe_connection_clone_shares_writes() {
    let name = "sqlez_thread_safe_clone_shares";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<()>(name, false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    let clone = connection.clone();
    futures::executor::block_on(clone.write(|db| {
        db.exec("CREATE TABLE shared_ts (v INTEGER)")?()?;
        db.exec_bound::<i64>("INSERT INTO shared_ts (v) VALUES (?)")?(7)?;
        Ok::<(), anyhow::Error>(())
    }))
    .unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT v FROM shared_ts")
            .unwrap()()
        .unwrap(),
        Some(7)
    );
}

#[test]
fn thread_safe_connection_builder_runs_domain_migration() {
    struct BuilderDomain;
    impl Domain for BuilderDomain {
        const NAME: &'static str = "builder_domain";
        const MIGRATIONS: &[&str] = &["CREATE TABLE builder_table (x INTEGER)"];
    }
    let name = "sqlez_thread_safe_builder_migration";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<BuilderDomain>(name, false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    assert_eq!(
        connection
            .select_row::<i64>("SELECT COUNT(*) FROM sqlite_master WHERE name='builder_table'")
            .unwrap()()
        .unwrap(),
        Some(1)
    );
}

#[test]
fn thread_safe_connection_connection_initialize_query_runs() {
    struct InitDomain;
    impl Domain for InitDomain {
        const NAME: &'static str = "init_domain";
        const MIGRATIONS: &[&str] = &["CREATE TABLE init_table (x INTEGER)"];
    }
    let name = "sqlez_thread_safe_init_query";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<InitDomain>(name, false)
            .with_db_initialization_query("PRAGMA case_sensitive_like=TRUE")
            .with_connection_initialize_query("PRAGMA foreign_keys=TRUE")
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    assert_eq!(
        connection.select_row::<i64>("SELECT 1").unwrap()().unwrap(),
        Some(1)
    );
}

#[test]
fn thread_safe_connection_deref_is_read_only() {
    let name = "sqlez_thread_safe_read_only";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<()>(name, false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    assert!(!connection.can_write());
}

#[test]
fn thread_safe_connection_write_callback_sees_write_capability() {
    let name = "sqlez_thread_safe_write_capable";
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<()>(name, false)
            .with_write_queue_constructor(locking_queue())
            .build(),
    )
    .unwrap();
    let can_write = futures::executor::block_on(connection.write(|db| db.can_write()));
    assert!(can_write);
}

#[test]
fn thread_safe_connection_without_queue_still_builds() {
    let connection = futures::executor::block_on(
        ThreadSafeConnection::builder::<()>("sqlez_thread_safe_default_queue", false).build(),
    )
    .unwrap();
    assert_eq!(
        connection.select_row::<i64>("SELECT 1").unwrap()().unwrap(),
        Some(1)
    );
}

#[test]
fn unbounded_sync_sender_delivers_from_current_thread() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let sync_sender = UnboundedSyncSender::new(sender);
    sync_sender.send(1u32).unwrap();
    assert_eq!(receiver.recv().unwrap(), 1);
}

#[test]
fn unbounded_sync_sender_delivers_from_multiple_threads() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let sync_sender = Arc::new(UnboundedSyncSender::new(sender));
    let mut handles = Vec::new();
    for id in 0..8u32 {
        let sender = sync_sender.clone();
        handles.push(std::thread::spawn(move || {
            sender.send(id).unwrap();
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    let mut received = (0..8).map(|_| receiver.recv().unwrap()).collect::<Vec<_>>();
    received.sort_unstable();
    assert_eq!(received, (0..8).collect::<Vec<_>>());
}

#[test]
fn unbounded_sync_sender_derefs_to_sender() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let sync_sender = UnboundedSyncSender::new(sender);
    sync_sender.send("deref").unwrap();
    assert_eq!(receiver.recv().unwrap(), "deref");
}

#[test]
fn backup_main_copies_schema_and_data() {
    let source = Connection::open_memory(None);
    prepare_table(&source, "backup_source");
    source
        .exec_bound::<i64>("INSERT INTO backup_source (v) VALUES (?)")
        .unwrap()(77)
    .unwrap();
    let destination = Connection::open_memory(None);
    source.backup_main(&destination).unwrap();
    assert_eq!(
        destination
            .select_row::<i64>("SELECT v FROM backup_source")
            .unwrap()()
        .unwrap(),
        Some(77)
    );
}

#[test]
fn backup_main_to_file_creates_database_copy() {
    let source = Connection::open_memory(None);
    prepare_table(&source, "backup_file_source");
    source
        .exec_bound::<i64>("INSERT INTO backup_file_source (v) VALUES (?)")
        .unwrap()(88)
    .unwrap();
    let path = temp_db_path("backup_destination");
    source.backup_main_to(&path).unwrap();
    let destination = Connection::open_file(path.to_string_lossy().as_ref());
    assert_eq!(
        destination
            .select_row::<i64>("SELECT v FROM backup_file_source")
            .unwrap()()
        .unwrap(),
        Some(88)
    );
    drop(destination);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "The error has to be handled"
    )]
    let _ = std::fs::remove_file(path);
}

#[test]
fn column_trait_reads_from_zero_and_offsets() {
    let connection = Connection::open_memory(None);
    let mut statement = Statement::prepare(&connection, "SELECT 99, 100").unwrap();
    let (first, second) = statement
        .single(|s| {
            let first = s.column::<i32>()?;
            let second = i32::column(s, 1)?.0;
            Ok((first, second))
        })
        .unwrap();
    assert_eq!(first, 99);
    assert_eq!(second, 100);
}
