#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use anyhow::Result;
use db::{
    query,
    sqlez::{
        bindable::{Bind, Column, StaticColumnCount},
        domain::Domain,
        statement::Statement,
    },
    sqlez_macros::sql,
};
use fs::{ContentDigest, MTime};
use itertools::Itertools as _;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use util::ResultExt as _;
use workspace::{ItemId, WorkspaceDb, WorkspaceId};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SavedFile {
    pub mtime: Option<MTime>,
    /// The file that the edits started from.
    pub saved_digest: Option<ContentDigest>,
}

impl SavedFile {
    pub fn new(mtime: Option<MTime>, saved_digest: Option<ContentDigest>) -> Self {
        Self {
            mtime,
            saved_digest,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SerializedEditor {
    pub abs_path: Option<PathBuf>,
    pub contents: Option<String>,
    pub language: Option<String>,
    pub saved: SavedFile,
}

impl StaticColumnCount for SerializedEditor {
    fn column_count() -> usize {
        7
    }
}

impl Bind for SerializedEditor {
    fn bind(&self, statement: &Statement, start_index: i32) -> Result<i32> {
        let start_index = bind_editor_fields(statement, self, start_index)?;
        bind_saved_file(statement, &self.saved, start_index)
    }
}

impl Column for SerializedEditor {
    fn column(statement: &mut Statement, start_index: i32) -> Result<(Self, i32)> {
        let (fields, start_index) = read_editor_fields(statement, start_index)?;
        let (saved, start_index) = read_saved_file(statement, start_index)?;
        Ok((Self { saved, ..fields }, start_index))
    }
}

fn bind_editor_fields(
    statement: &Statement,
    editor: &SerializedEditor,
    start_index: i32,
) -> Result<i32> {
    let start_index = statement.bind(&editor.abs_path, start_index)?;
    let start_index = statement.bind(
        &editor
            .abs_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
        start_index,
    )?;
    let start_index = statement.bind(&editor.contents, start_index)?;
    statement.bind(&editor.language, start_index)
}

fn bind_saved_file(statement: &Statement, saved: &SavedFile, start_index: i32) -> Result<i32> {
    let start_index = bind_mtime(statement, saved.mtime, start_index)?;
    let saved_digest = saved
        .saved_digest
        .and_then(|digest| Some(format!("{}/{digest}", digest_key(saved.mtime)?)));
    statement.bind(&saved_digest, start_index)
}

fn bind_mtime(statement: &Statement, mtime: Option<MTime>, start_index: i32) -> Result<i32> {
    match mtime.and_then(|mtime| mtime.to_seconds_and_nanos_for_persistence()) {
        Some((seconds, nanos)) => {
            let start_index = statement.bind(&(seconds as i64), start_index)?;
            statement.bind(&(nanos as i32), start_index)
        }
        None => {
            let start_index = statement.bind::<Option<i64>>(&None, start_index)?;
            statement.bind::<Option<i32>>(&None, start_index)
        }
    }
}

fn read_editor_fields(
    statement: &mut Statement,
    start_index: i32,
) -> Result<(SerializedEditor, i32)> {
    let (abs_path, start_index): (Option<PathBuf>, i32) = Column::column(statement, start_index)?;
    let (_abs_path, start_index): (Option<PathBuf>, i32) = Column::column(statement, start_index)?;
    let (contents, start_index): (Option<String>, i32) = Column::column(statement, start_index)?;
    let (language, start_index): (Option<String>, i32) = Column::column(statement, start_index)?;
    Ok((
        SerializedEditor {
            abs_path,
            contents,
            language,
            saved: SavedFile::default(),
        },
        start_index,
    ))
}

fn read_saved_file(statement: &mut Statement, start_index: i32) -> Result<(SavedFile, i32)> {
    let (mtime_seconds, start_index): (Option<i64>, i32) = Column::column(statement, start_index)?;
    let (mtime_nanos, start_index): (Option<i32>, i32) = Column::column(statement, start_index)?;
    let (saved_digest, start_index): (Option<String>, i32) =
        Column::column(statement, start_index)?;

    let mtime = mtime_seconds
        .zip(mtime_nanos)
        .map(|(seconds, nanos)| MTime::from_seconds_and_nanos(seconds as u64, nanos as u32));
    let saved_digest = parse_saved_digest(saved_digest, mtime);
    Ok((SavedFile::new(mtime, saved_digest), start_index))
}

fn parse_saved_digest(stored: Option<String>, mtime: Option<MTime>) -> Option<ContentDigest> {
    stored.and_then(|stored| {
        let (key, digest) = stored.split_once('/')?;
        (digest_key(mtime)?.as_str() == key).then(|| digest.parse().log_err())?
    })
}

/// Stored in front of a digest to tell which save it belongs to. A version of Flint from before
/// digests writes the other columns of a row and leaves the digest of an earlier save in place.
fn digest_key(mtime: Option<MTime>) -> Option<String> {
    let (seconds, nanos) = mtime?.to_seconds_and_nanos_for_persistence()?;
    Some(format!("{seconds}.{nanos}"))
}

pub struct EditorDb(db::sqlez::thread_safe_connection::ThreadSafeConnection);

impl Domain for EditorDb {
    const NAME: &str = stringify!(EditorDb);

    // Current schema shape using pseudo-rust syntax:
    // editors(
    //   item_id: usize,
    //   workspace_id: usize,
    //   path: Option<PathBuf>,
    //   scroll_top_row: usize,
    //   scroll_vertical_offset: f32,
    //   scroll_horizontal_offset: f32,
    //   contents: Option<String>,
    //   language: Option<String>,
    //   mtime_seconds: Option<i64>,
    //   mtime_nanos: Option<i32>,
    //   saved_digest: Option<String>,
    // )
    //
    // editor_selections(
    //   item_id: usize,
    //   editor_id: usize,
    //   workspace_id: usize,
    //   start: usize,
    //   end: usize,
    // )
    //
    // editor_folds(
    //   item_id: usize,
    //   editor_id: usize,
    //   workspace_id: usize,
    //   start: usize,
    //   end: usize,
    //   start_fingerprint: Option<String>,
    //   end_fingerprint: Option<String>,
    // )

    const MIGRATIONS: &[&str] = &[
        sql! (
            CREATE TABLE editors(
                item_id INTEGER NOT NULL,
                workspace_id INTEGER NOT NULL,
                path BLOB NOT NULL,
                PRIMARY KEY(item_id, workspace_id),
                FOREIGN KEY(workspace_id) REFERENCES workspaces(workspace_id)
                ON DELETE CASCADE
                ON UPDATE CASCADE
            ) STRICT;
        ),
        sql! (
            ALTER TABLE editors ADD COLUMN scroll_top_row INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE editors ADD COLUMN scroll_horizontal_offset REAL NOT NULL DEFAULT 0;
            ALTER TABLE editors ADD COLUMN scroll_vertical_offset REAL NOT NULL DEFAULT 0;
        ),
        sql! (
            // Since sqlite3 doesn't support ALTER COLUMN, we create a new
            // table, move the data over, drop the old table, rename new table.
            CREATE TABLE new_editors_tmp (
                item_id INTEGER NOT NULL,
                workspace_id INTEGER NOT NULL,
                path BLOB, // <-- No longer "NOT NULL"
                scroll_top_row INTEGER NOT NULL DEFAULT 0,
                scroll_horizontal_offset REAL NOT NULL DEFAULT 0,
                scroll_vertical_offset REAL NOT NULL DEFAULT 0,
                contents TEXT, // New
                language TEXT, // New
                PRIMARY KEY(item_id, workspace_id),
                FOREIGN KEY(workspace_id) REFERENCES workspaces(workspace_id)
                ON DELETE CASCADE
                ON UPDATE CASCADE
            ) STRICT;

            INSERT INTO new_editors_tmp(item_id, workspace_id, path, scroll_top_row, scroll_horizontal_offset, scroll_vertical_offset)
            SELECT item_id, workspace_id, path, scroll_top_row, scroll_horizontal_offset, scroll_vertical_offset
            FROM editors;

            DROP TABLE editors;

            ALTER TABLE new_editors_tmp RENAME TO editors;
        ),
        sql! (
            ALTER TABLE editors ADD COLUMN mtime_seconds INTEGER DEFAULT NULL;
            ALTER TABLE editors ADD COLUMN mtime_nanos INTEGER DEFAULT NULL;
        ),
        sql! (
            CREATE TABLE editor_selections (
                item_id INTEGER NOT NULL,
                editor_id INTEGER NOT NULL,
                workspace_id INTEGER NOT NULL,
                start INTEGER NOT NULL,
                end INTEGER NOT NULL,
                PRIMARY KEY(item_id),
                FOREIGN KEY(editor_id, workspace_id) REFERENCES editors(item_id, workspace_id)
                ON DELETE CASCADE
            ) STRICT;
        ),
        sql! (
            ALTER TABLE editors ADD COLUMN buffer_path TEXT;
            UPDATE editors SET buffer_path = CAST(path AS TEXT);
        ),
        sql! (
            CREATE TABLE editor_folds (
                item_id INTEGER NOT NULL,
                editor_id INTEGER NOT NULL,
                workspace_id INTEGER NOT NULL,
                start INTEGER NOT NULL,
                end INTEGER NOT NULL,
                PRIMARY KEY(item_id),
                FOREIGN KEY(editor_id, workspace_id) REFERENCES editors(item_id, workspace_id)
                ON DELETE CASCADE
            ) STRICT;
        ),
        sql! (
            ALTER TABLE editor_folds ADD COLUMN start_fingerprint TEXT;
            ALTER TABLE editor_folds ADD COLUMN end_fingerprint TEXT;
        ),
        // File-level fold persistence: store folds by file path instead of editor_id.
        // This allows folds to survive tab close and workspace cleanup.
        // Follows the breakpoints pattern in workspace/src/persistence.rs.
        sql! (
            CREATE TABLE file_folds (
                workspace_id INTEGER NOT NULL,
                path TEXT NOT NULL,
                start INTEGER NOT NULL,
                end INTEGER NOT NULL,
                start_fingerprint TEXT,
                end_fingerprint TEXT,
                FOREIGN KEY(workspace_id) REFERENCES workspaces(workspace_id)
                    ON DELETE CASCADE
                    ON UPDATE CASCADE,
                PRIMARY KEY(workspace_id, path, start)
            );
        ),
        sql! (
            ALTER TABLE editors ADD COLUMN saved_digest TEXT DEFAULT NULL;
        ),
    ];
}

db::static_connection!(EditorDb, [WorkspaceDb]);

// https://www.sqlite.org/limits.html
// > <..> the maximum value of a host parameter number is SQLITE_MAX_VARIABLE_NUMBER,
// > which defaults to <..> 32766 for SQLite versions after 3.32.0.
const MAX_QUERY_PLACEHOLDERS: usize = 32000;

impl EditorDb {
    query! {
        pub fn get_serialized_editor(item_id: ItemId, workspace_id: WorkspaceId) -> Result<Option<SerializedEditor>> {
            SELECT path, buffer_path, contents, language, mtime_seconds, mtime_nanos, saved_digest FROM editors
            WHERE item_id = ? AND workspace_id = ?
        }
    }

    query! {
        pub async fn save_serialized_editor(item_id: ItemId, workspace_id: WorkspaceId, serialized_editor: SerializedEditor) -> Result<()> {
            INSERT INTO editors
                (item_id, workspace_id, path, buffer_path, contents, language, mtime_seconds, mtime_nanos, saved_digest)
            VALUES
                (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT DO UPDATE SET
                item_id = ?1,
                workspace_id = ?2,
                path = ?3,
                buffer_path = ?4,
                contents = ?5,
                language = ?6,
                mtime_seconds = ?7,
                mtime_nanos = ?8,
                saved_digest = ?9
        }
    }

    // Returns the scroll top row, and offset
    query! {
        pub fn get_scroll_position(item_id: ItemId, workspace_id: WorkspaceId) -> Result<Option<(u32, f64, f64)>> {
            SELECT scroll_top_row, scroll_horizontal_offset, scroll_vertical_offset
            FROM editors
            WHERE item_id = ? AND workspace_id = ?
        }
    }

    query! {
        pub async fn save_scroll_position(
            item_id: ItemId,
            workspace_id: WorkspaceId,
            top_row: u32,
            vertical_offset: f64,
            horizontal_offset: f64
        ) -> Result<()> {
            UPDATE OR IGNORE editors
            SET
                scroll_top_row = ?3,
                scroll_horizontal_offset = ?4,
                scroll_vertical_offset = ?5
            WHERE item_id = ?1 AND workspace_id = ?2
        }
    }

    query! {
        pub fn get_editor_selections(
            editor_id: ItemId,
            workspace_id: WorkspaceId
        ) -> Result<Vec<(usize, usize)>> {
            SELECT start, end
            FROM editor_selections
            WHERE editor_id = ?1 AND workspace_id = ?2
        }
    }

    query! {
        pub fn get_editor_folds(
            editor_id: ItemId,
            workspace_id: WorkspaceId
        ) -> Result<Vec<(usize, usize, Option<String>, Option<String>)>> {
            SELECT start, end, start_fingerprint, end_fingerprint
            FROM editor_folds
            WHERE editor_id = ?1 AND workspace_id = ?2
        }
    }

    query! {
        pub fn get_file_folds(
            workspace_id: WorkspaceId,
            path: &Path
        ) -> Result<Vec<(usize, usize, Option<String>, Option<String>)>> {
            SELECT start, end, start_fingerprint, end_fingerprint
            FROM file_folds
            WHERE workspace_id = ?1 AND path = ?2
            ORDER BY start
        }
    }

    pub async fn save_editor_selections(
        &self,
        editor_id: ItemId,
        workspace_id: WorkspaceId,
        selections: Vec<(usize, usize)>,
    ) -> Result<()> {
        log::debug!("Saving selections for editor {editor_id} in workspace {workspace_id:?}");
        let mut first_selection;
        let mut last_selection = 0_usize;
        for (count, placeholders) in std::iter::once("(?1, ?2, ?, ?)")
            .cycle()
            .take(selections.len())
            .chunks(MAX_QUERY_PLACEHOLDERS / 4)
            .into_iter()
            .map(|chunk| {
                let mut count = 0;
                let placeholders = chunk
                    .inspect(|_| {
                        count += 1;
                    })
                    .join(", ");
                (count, placeholders)
            })
            .collect::<Vec<_>>()
        {
            first_selection = last_selection;
            last_selection = last_selection + count;
            let query = format!(
                r#"
DELETE FROM editor_selections WHERE editor_id = ?1 AND workspace_id = ?2;

INSERT OR IGNORE INTO editor_selections (editor_id, workspace_id, start, end)
VALUES {placeholders};
"#
            );

            let selections = selections[first_selection..last_selection].to_vec();
            self.write(move |conn| {
                let mut statement = Statement::prepare(conn, query)?;
                statement.bind(&editor_id, 1)?;
                let mut next_index = statement.bind(&workspace_id, 2)?;
                for (start, end) in selections {
                    next_index = statement.bind(&start, next_index)?;
                    next_index = statement.bind(&end, next_index)?;
                }
                statement.exec()
            })
            .await?;
        }
        Ok(())
    }

    pub async fn save_file_folds(
        &self,
        workspace_id: WorkspaceId,
        path: Arc<Path>,
        folds: Vec<(usize, usize, String, String)>,
    ) -> Result<()> {
        log::debug!("Saving folds for file {path:?} in workspace {workspace_id:?}");
        self.write(move |conn| {
            // Clear existing folds for this file
            conn.exec_bound(sql!(
                DELETE FROM file_folds WHERE workspace_id = ?1 AND path = ?2;
            ))?((workspace_id, path.as_ref()))?;

            // Insert each fold (matches breakpoints pattern)
            for (start, end, start_fp, end_fp) in folds {
                conn.exec_bound(sql!(
                    INSERT INTO file_folds (workspace_id, path, start, end, start_fingerprint, end_fingerprint)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6);
                ))?((workspace_id, path.as_ref(), start, end, start_fp, end_fp))?;
            }
            Ok(())
        })
        .await
    }

    #[cfg(test)]
    pub async fn delete_file_folds(
        &self,
        workspace_id: WorkspaceId,
        path: Arc<Path>,
    ) -> Result<()> {
        self.write(move |conn| {
            conn.exec_bound(sql!(
                DELETE FROM file_folds WHERE workspace_id = ?1 AND path = ?2;
            ))?((workspace_id, path.as_ref()))
        })
        .await
    }

    pub async fn mark_file_folds_decided(
        &self,
        workspace_id: WorkspaceId,
        path: Arc<Path>,
    ) -> Result<()> {
        self.write(move |conn| {
            conn.exec_bound(sql!(
                DELETE FROM file_folds WHERE workspace_id = ?1 AND path = ?2;
            ))?((workspace_id, path.as_ref()))?;
            conn.exec_bound(sql!(
                INSERT INTO file_folds
                    (workspace_id, path, start, end, start_fingerprint, end_fingerprint)
                VALUES (?1, ?2, 0, 0, NULL, NULL);
            ))?((workspace_id, path.as_ref()))?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    async fn test_save_and_get_serialized_editor(cx: &mut gpui::TestAppContext) {
        let db = cx.update(|cx| workspace::WorkspaceDb::global(cx));
        let workspace_id = db.next_id().await.unwrap();
        let editor_db = cx.update(|cx| EditorDb::global(cx));

        // Now update contents and language
        save_and_get_editor(
            &editor_db,
            workspace_id,
            SerializedEditor {
                abs_path: Some(PathBuf::from("testing.txt")),
                contents: None,
                language: None,
                saved: SavedFile::new(None, None),
            },
        )
        .await;
        save_and_get_editor(
            &editor_db,
            workspace_id,
            SerializedEditor {
                abs_path: Some(PathBuf::from("testing.txt")),
                contents: Some("Test".to_owned()),
                language: Some("Go".to_owned()),
                saved: SavedFile::new(None, None),
            },
        )
        .await;

        // Now set all the fields to NULL
        save_and_get_editor(
            &editor_db,
            workspace_id,
            SerializedEditor {
                abs_path: None,
                contents: None,
                language: None,
                saved: SavedFile::new(None, None),
            },
        )
        .await;

        // Storing and retrieving mtime
        save_and_get_editor(
            &editor_db,
            workspace_id,
            SerializedEditor {
                abs_path: None,
                contents: None,
                language: None,
                saved: SavedFile::new(Some(MTime::from_seconds_and_nanos(100, 42)), None),
            },
        )
        .await;
    }

    async fn save_and_get_editor(
        editor_db: &EditorDb,
        workspace_id: WorkspaceId,
        serialized_editor: SerializedEditor,
    ) {
        editor_db
            .save_serialized_editor(1234, workspace_id, serialized_editor.clone())
            .await
            .unwrap();

        let have = editor_db
            .get_serialized_editor(1234, workspace_id)
            .unwrap()
            .unwrap();
        assert_eq!(have, serialized_editor);
    }

    #[gpui::test]
    async fn test_unsaved_edits_survive_the_migration_to_digests(cx: &mut gpui::TestAppContext) {
        use db::sqlez::connection::Connection;

        const MIGRATIONS_BEFORE_DIGESTS: usize = 9;

        cx.executor().allow_parking();
        let directory = tempfile::tempdir().unwrap();
        let path = db::db_path(directory.path(), db::GlobalDbScope);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let connection = Connection::open_file(path.to_str().unwrap());
        connection
            .migrate(
                WorkspaceDb::NAME,
                WorkspaceDb::MIGRATIONS,
                &mut |_, _, _| false,
            )
            .unwrap();
        connection
            .migrate(
                EditorDb::NAME,
                &EditorDb::MIGRATIONS[..MIGRATIONS_BEFORE_DIGESTS],
                &mut |_, _, _| false,
            )
            .unwrap();
        connection
            .exec("INSERT INTO workspaces(workspace_id) VALUES (1)")
            .unwrap()()
        .unwrap();
        connection
            .exec(
                "INSERT INTO editors(item_id, workspace_id, contents, mtime_seconds, mtime_nanos)
                 VALUES (7, 1, 'unsaved', 100, 42)",
            )
            .unwrap()()
        .unwrap();
        drop(connection);

        let connection = db::open_db::<db::AppMigrator>(directory.path(), db::GlobalDbScope).await;
        assert!(connection.persistent());
        let workspace_id = connection
            .select_row::<WorkspaceId>("SELECT workspace_id FROM workspaces")
            .unwrap()()
        .unwrap()
        .unwrap();
        let editor_db = EditorDb(connection);
        let old_row = SerializedEditor {
            contents: Some("unsaved".to_string()),
            saved: SavedFile::new(Some(MTime::from_seconds_and_nanos(100, 42)), None),
            ..Default::default()
        };
        assert_eq!(
            editor_db.get_serialized_editor(7, workspace_id).unwrap(),
            Some(old_row.clone())
        );

        let new_row = SerializedEditor {
            saved: SavedFile::new(old_row.saved.mtime, Some(ContentDigest::of_bytes(b"saved"))),
            ..old_row
        };
        editor_db
            .save_serialized_editor(7, workspace_id, new_row.clone())
            .await
            .unwrap();
        assert_eq!(
            editor_db.get_serialized_editor(7, workspace_id).unwrap(),
            Some(new_row)
        );

        // Going back to the version from before digests: it opens the database and saves another
        // edit of a newer file.
        editor_db
            .write(|connection| {
                connection.migrate(
                    EditorDb::NAME,
                    &EditorDb::MIGRATIONS[..MIGRATIONS_BEFORE_DIGESTS],
                    &mut |_, _, _| false,
                )?;
                connection.exec(
                    "INSERT INTO editors(item_id, workspace_id, contents, mtime_seconds, mtime_nanos)
                     VALUES (7, 1, 'edited later', 200, 42)
                     ON CONFLICT DO UPDATE SET
                        contents = 'edited later', mtime_seconds = 200, mtime_nanos = 42",
                )?()
            })
            .await
            .unwrap();
        assert_eq!(
            editor_db.get_serialized_editor(7, workspace_id).unwrap(),
            Some(SerializedEditor {
                contents: Some("edited later".to_string()),
                saved: SavedFile::new(Some(MTime::from_seconds_and_nanos(200, 42)), None),
                ..Default::default()
            }),
            "the digest of the older file must not be taken for the one of the newer file"
        );
    }

    #[gpui::test]
    async fn test_old_workspaces_with_a_missing_folder_stay_while_they_hold_unsaved_edits(
        cx: &mut gpui::TestAppContext,
    ) {
        let connection = db::AppDatabase::test_new().0;
        for (workspace_id, contents) in [(1, "'unsaved'"), (2, "NULL")] {
            let insert = format!(
                "INSERT INTO workspaces(workspace_id, paths, paths_order, timestamp)
                    VALUES ({workspace_id}, '/missing/{workspace_id}', '0', '2020-01-01 00:00:00');
                 INSERT INTO panes(pane_id, workspace_id, active) VALUES ({workspace_id}, {workspace_id}, 1);
                 INSERT INTO items(item_id, workspace_id, pane_id, kind, position, active)
                    VALUES (7, {workspace_id}, {workspace_id}, 'Editor', 0, 1);
                 INSERT INTO editors(item_id, workspace_id, contents)
                    VALUES (7, {workspace_id}, {contents});"
            );
            connection
                .write(move |connection| connection.exec(&insert).unwrap()())
                .await
                .unwrap();
        }
        cx.update(|cx| cx.set_global(db::AppDatabase(connection.clone())));

        cx.update(|cx| WorkspaceDb::global(cx))
            .garbage_collect_workspaces(
                fs::FakeFs::new(cx.executor()).as_ref(),
                "current session",
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            connection
                .select::<i64>("SELECT workspace_id FROM workspaces")
                .unwrap()()
            .unwrap(),
            [1]
        );
    }

    // NOTE: The fingerprint search logic (finding content at new offsets when file
    // is modified externally) is in editor.rs:restore_from_db and requires a full
    // Editor context to test. Manual testing procedure:
    // 1. Open a file, fold some sections, close Zed
    // 2. Add text at the START of the file externally (shifts all offsets)
    // 3. Reopen Zed - folds should be restored at their NEW correct positions
    // The search uses contains_str_at() to find fingerprints in the buffer.

    #[gpui::test]
    async fn test_save_and_get_file_folds(cx: &mut gpui::TestAppContext) {
        let db = cx.update(|cx| workspace::WorkspaceDb::global(cx));
        let workspace_id = db.next_id().await.unwrap();
        let editor_db = cx.update(|cx| EditorDb::global(cx));

        // file_folds table uses path as key (no FK to editors table)
        let file_path: Arc<Path> = Arc::from(Path::new("/tmp/test_file_folds.rs"));

        // Save folds with fingerprints
        let folds = vec![
            (
                100,
                200,
                "fn main() {".to_string(),
                "} // end main".to_string(),
            ),
            (
                300,
                400,
                "struct Foo {".to_string(),
                "} // end Foo".to_string(),
            ),
        ];
        editor_db
            .save_file_folds(workspace_id, file_path.clone(), folds.clone())
            .await
            .unwrap();

        // Retrieve and verify fingerprints are preserved
        let retrieved = editor_db.get_file_folds(workspace_id, &file_path).unwrap();
        assert_eq!(retrieved.len(), 2);
        assert_eq!(
            retrieved[0],
            (
                100,
                200,
                Some("fn main() {".to_string()),
                Some("} // end main".to_string())
            )
        );
        assert_eq!(
            retrieved[1],
            (
                300,
                400,
                Some("struct Foo {".to_string()),
                Some("} // end Foo".to_string())
            )
        );

        // Test overwrite: saving new folds replaces old ones
        let new_folds = vec![(
            500,
            600,
            "impl Bar {".to_string(),
            "} // end impl".to_string(),
        )];
        editor_db
            .save_file_folds(workspace_id, file_path.clone(), new_folds)
            .await
            .unwrap();

        let retrieved = editor_db.get_file_folds(workspace_id, &file_path).unwrap();
        assert_eq!(retrieved.len(), 1);
        assert_eq!(
            retrieved[0],
            (
                500,
                600,
                Some("impl Bar {".to_string()),
                Some("} // end impl".to_string())
            )
        );

        // Test delete
        editor_db
            .delete_file_folds(workspace_id, file_path.clone())
            .await
            .unwrap();
        let retrieved = editor_db.get_file_folds(workspace_id, &file_path).unwrap();
        assert!(retrieved.is_empty());

        // Test multiple files don't interfere
        let file_path_a: Arc<Path> = Arc::from(Path::new("/tmp/file_a.rs"));
        let file_path_b: Arc<Path> = Arc::from(Path::new("/tmp/file_b.rs"));
        let folds_a = vec![(10, 20, "a_start".to_string(), "a_end".to_string())];
        let folds_b = vec![(30, 40, "b_start".to_string(), "b_end".to_string())];

        editor_db
            .save_file_folds(workspace_id, file_path_a.clone(), folds_a)
            .await
            .unwrap();
        editor_db
            .save_file_folds(workspace_id, file_path_b.clone(), folds_b)
            .await
            .unwrap();

        let retrieved_a = editor_db
            .get_file_folds(workspace_id, &file_path_a)
            .unwrap();
        let retrieved_b = editor_db
            .get_file_folds(workspace_id, &file_path_b)
            .unwrap();

        assert_eq!(retrieved_a.len(), 1);
        assert_eq!(retrieved_b.len(), 1);
        assert_eq!(retrieved_a[0].0, 10); // file_a's fold
        assert_eq!(retrieved_b[0].0, 30); // file_b's fold
    }
}
