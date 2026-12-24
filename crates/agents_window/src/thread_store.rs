//! The sessions the user has written in, kept across restarts: enough of each to list it and to
//! have its agent load it again. The conversation itself stays with the agent.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};
use db::{
    sqlez::{
        bindable::{Bind, Column},
        connection::Connection,
        domain::Domain,
        statement::Statement,
        thread_safe_connection::ThreadSafeConnection,
    },
    sqlez_macros::sql,
    uuid::Uuid,
};
use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    App, AppContext as _, Context, ElementId, Entity, Global, ReadGlobal as _, SharedString, Task,
};
use util::ResultExt as _;

use crate::{
    harness::Harness,
    thread::{UNTITLED, sessions::ChosenOption},
};

/// How many changes one write to the database takes at most.
const WRITE_BATCH_SIZE: usize = 256;

/// Tells a row from the others for good, while the agent's own id for its session may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ThreadId(Uuid);

impl ThreadId {
    pub(crate) fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub(crate) fn element(self, name: &'static str) -> ElementId {
        let (_, random_bits) = self.0.as_u64_pair();
        (name, random_bits).into()
    }
}

impl std::fmt::Display for ThreadId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.hyphenated().fmt(formatter)
    }
}

impl Bind for ThreadId {
    fn bind(&self, statement: &Statement, start_index: i32) -> Result<i32> {
        self.0.bind(statement, start_index)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ThreadMetadata {
    pub id: ThreadId,
    /// What the agent calls the session.
    pub session_id: SharedString,
    pub harness: Harness,
    pub title: Option<SharedString>,
    /// What the user called the session, until the agent goes by it as well.
    pub title_override: Option<SharedString>,
    /// The folder the user chose; the sidebar groups sessions by it.
    pub project: Arc<Path>,
    /// The folder the agent works in, where it finds the session again.
    pub directory: PathBuf,
    pub branch: Option<SharedString>,
    pub is_linked_worktree: bool,
    pub created_at: DateTime<Utc>,
    /// When the user last started or answered the agent.
    pub interacted_at: DateTime<Utc>,
    pub archived: bool,
    pub choices: Vec<ChosenOption>,
}

impl ThreadMetadata {
    pub(crate) fn title(&self) -> Option<SharedString> {
        self.title_override.clone().or_else(|| self.title.clone())
    }

    pub(crate) fn display_title(&self) -> SharedString {
        self.title().unwrap_or_else(|| UNTITLED.into())
    }
}

/// A row as it is stored. What it says is checked one row at a time, so that a row this version
/// cannot read, such as one of a harness it does not know, leaves the others listed.
struct StoredThread {
    id: Uuid,
    session_id: String,
    harness: String,
    title: Option<String>,
    title_override: Option<String>,
    project: Arc<Path>,
    directory: PathBuf,
    branch: Option<String>,
    is_linked_worktree: bool,
    created_at: String,
    interacted_at: String,
    archived: bool,
    choices: Option<String>,
}

impl Column for StoredThread {
    fn column(statement: &mut Statement, start_index: i32) -> Result<(Self, i32)> {
        let (id, next) = Column::column(statement, start_index)?;
        let (session_id, next) = Column::column(statement, next)?;
        let (harness, next) = Column::column(statement, next)?;
        let (title, next) = Column::column(statement, next)?;
        let (title_override, next) = Column::column(statement, next)?;
        let (project, next) = Column::column(statement, next)?;
        let (directory, next) = Column::column(statement, next)?;
        let (branch, next) = Column::column(statement, next)?;
        let (is_linked_worktree, next) = Column::column(statement, next)?;
        let (created_at, next) = Column::column(statement, next)?;
        let (interacted_at, next) = Column::column(statement, next)?;
        let (archived, next) = Column::column(statement, next)?;
        let (choices, next) = Column::column(statement, next)?;
        Ok((
            Self {
                id,
                session_id,
                harness,
                title,
                title_override,
                project,
                directory,
                branch,
                is_linked_worktree,
                created_at,
                interacted_at,
                archived,
                choices,
            },
            next,
        ))
    }
}

impl TryFrom<StoredThread> for ThreadMetadata {
    type Error = anyhow::Error;

    fn try_from(stored: StoredThread) -> Result<Self> {
        let time = |text: &str| {
            DateTime::parse_from_rfc3339(text)
                .map(|time| time.with_timezone(&Utc))
                .with_context(|| format!("reading the time {text:?}"))
        };
        Ok(Self {
            id: ThreadId(stored.id),
            harness: Harness::from_program(&stored.harness)
                .with_context(|| format!("no harness is called {:?}", stored.harness))?,
            created_at: time(&stored.created_at)?,
            interacted_at: time(&stored.interacted_at)?,
            session_id: stored.session_id.into(),
            title: stored.title.map(Into::into),
            title_override: stored.title_override.map(Into::into),
            project: stored.project,
            directory: stored.directory,
            branch: stored.branch.map(Into::into),
            is_linked_worktree: stored.is_linked_worktree,
            archived: stored.archived,
            choices: stored
                .choices
                .map(|choices| serde_json::from_str(&choices))
                .transpose()
                .context("reading the session's options")?
                .unwrap_or_default(),
        })
    }
}

struct ThreadDatabase(ThreadSafeConnection);

impl Domain for ThreadDatabase {
    const NAME: &str = "AgentsWindowThreads";
    const MIGRATIONS: &[&str] = &[
        sql!(
            CREATE TABLE IF NOT EXISTS agents_window_threads(
                thread_id BLOB PRIMARY KEY,
                session_id TEXT NOT NULL,
                harness TEXT NOT NULL,
                title TEXT,
                title_override TEXT,
                project BLOB NOT NULL,
                directory BLOB NOT NULL,
                branch TEXT,
                is_linked_worktree INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                interacted_at TEXT NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0
            ) STRICT;
        ),
        sql!(
            ALTER TABLE agents_window_threads ADD COLUMN choices TEXT;
        ),
    ];
}

db::static_connection!(ThreadDatabase, []);

impl ThreadDatabase {
    fn list(&self) -> Result<Vec<ThreadMetadata>> {
        let stored = self.select::<StoredThread>(
            "SELECT thread_id, session_id, harness, title, title_override, project, directory, \
                branch, is_linked_worktree, created_at, interacted_at, archived, choices \
             FROM agents_window_threads",
        )?()?;
        Ok(stored
            .into_iter()
            .filter_map(|thread| {
                let id = thread.id;
                ThreadMetadata::try_from(thread)
                    .with_context(|| format!("reading the stored session {id}"))
                    .log_err()
            })
            .collect())
    }

    async fn apply(&self, operations: Vec<DbOperation>) {
        self.write(move |connection| {
            for operation in deduplicated(operations) {
                match operation {
                    DbOperation::Save(thread) => save(connection, &thread),
                    DbOperation::Delete(id) => delete(connection, id),
                }
                .log_err();
            }
        })
        .await;
    }
}

fn save(connection: &Connection, thread: &ThreadMetadata) -> Result<()> {
    let mut statement = Statement::prepare(
        connection,
        "INSERT INTO agents_window_threads(thread_id, session_id, harness, title, \
            title_override, project, directory, branch, is_linked_worktree, created_at, \
            interacted_at, archived, choices) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) \
         ON CONFLICT(thread_id) DO UPDATE SET \
            session_id = excluded.session_id, \
            harness = excluded.harness, \
            title = excluded.title, \
            title_override = excluded.title_override, \
            project = excluded.project, \
            directory = excluded.directory, \
            branch = excluded.branch, \
            is_linked_worktree = excluded.is_linked_worktree, \
            created_at = excluded.created_at, \
            interacted_at = excluded.interacted_at, \
            archived = excluded.archived, \
            choices = excluded.choices",
    )?;
    let choices = serde_json::to_string(&thread.choices)?;
    let next = statement.bind(&thread.id, 1)?;
    let next = statement.bind(&thread.session_id.as_ref(), next)?;
    let next = statement.bind(&thread.harness.program(), next)?;
    let next = statement.bind(&thread.title.as_deref(), next)?;
    let next = statement.bind(&thread.title_override.as_deref(), next)?;
    let next = statement.bind(&thread.project, next)?;
    let next = statement.bind(&thread.directory, next)?;
    let next = statement.bind(&thread.branch.as_deref(), next)?;
    let next = statement.bind(&thread.is_linked_worktree, next)?;
    let next = statement.bind(&thread.created_at.to_rfc3339(), next)?;
    let next = statement.bind(&thread.interacted_at.to_rfc3339(), next)?;
    let next = statement.bind(&thread.archived, next)?;
    statement.bind(&choices, next)?;
    statement.exec()
}

fn delete(connection: &Connection, id: ThreadId) -> Result<()> {
    let mut statement = Statement::prepare(
        connection,
        "DELETE FROM agents_window_threads WHERE thread_id = ?",
    )?;
    statement.bind(&id, 1)?;
    statement.exec()
}

#[derive(Clone, Debug, PartialEq)]
enum DbOperation {
    Save(Box<ThreadMetadata>),
    Delete(ThreadId),
}

impl DbOperation {
    fn id(&self) -> ThreadId {
        match self {
            DbOperation::Save(thread) => thread.id,
            DbOperation::Delete(id) => *id,
        }
    }
}

/// The last change of each row, which holds all the ones before it.
fn deduplicated(operations: Vec<DbOperation>) -> impl Iterator<Item = DbOperation> {
    operations
        .into_iter()
        .map(|operation| (operation.id(), operation))
        .collect::<HashMap<_, _>>()
        .into_values()
}

struct GlobalThreadStore(Entity<ThreadStore>);

impl Global for GlobalThreadStore {}

/// Every stored session. Changes show here at once and are written in the background.
pub(crate) struct ThreadStore {
    threads: HashMap<ThreadId, ThreadMetadata>,
    /// What was deleted before the stored rows were read, or `None` once they are.
    deleted_while_loading: Option<HashSet<ThreadId>>,
    operations: mpsc::UnboundedSender<DbOperation>,
    _write: Task<()>,
    _load: Task<()>,
}

impl ThreadStore {
    pub(crate) fn global(cx: &mut App) -> Entity<Self> {
        if !cx.has_global::<GlobalThreadStore>() {
            let store = cx.new(Self::new);
            cx.set_global(GlobalThreadStore(store));
        }
        GlobalThreadStore::global(cx).0.clone()
    }

    /// Forgets what is in memory, as a restart of the app does.
    #[cfg(test)]
    pub(crate) fn restart(cx: &mut App) {
        let store = cx.new(Self::new);
        cx.set_global(GlobalThreadStore(store));
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let database = ThreadDatabase::global(cx);
        let (operations, queued) = mpsc::unbounded();
        let write = cx.background_spawn({
            let database = database.clone();
            async move {
                let mut batches = queued.ready_chunks(WRITE_BATCH_SIZE);
                while let Some(batch) = batches.next().await {
                    database.apply(batch).await;
                }
            }
        });
        let load = cx.spawn(async move |this, cx| {
            let stored = cx
                .background_spawn(async move { database.list() })
                .await
                .context("reading the stored sessions")
                .log_err()
                .unwrap_or_default();
            this.update(cx, |this, cx| this.merge_stored(stored, cx))
                .ok();
        });
        Self {
            threads: HashMap::new(),
            deleted_while_loading: Some(HashSet::new()),
            operations,
            _write: write,
            _load: load,
        }
    }

    /// Adds the rows of earlier runs. What changed while they were read is newer than they are.
    fn merge_stored(&mut self, stored: Vec<ThreadMetadata>, cx: &mut Context<Self>) {
        let deleted = self.deleted_while_loading.take().unwrap_or_default();
        for thread in stored {
            if !deleted.contains(&thread.id) {
                self.threads.entry(thread.id).or_insert(thread);
            }
        }
        cx.notify();
    }

    pub(crate) fn entry(&self, id: ThreadId) -> Option<&ThreadMetadata> {
        self.threads.get(&id)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = &ThreadMetadata> {
        self.threads.values()
    }

    pub(crate) fn entry_of_session(
        &self,
        harness: Harness,
        session_id: &str,
    ) -> Option<&ThreadMetadata> {
        self.threads
            .values()
            .find(|thread| thread.harness == harness && thread.session_id == session_id)
    }

    pub(crate) fn save(&mut self, thread: ThreadMetadata, cx: &mut Context<Self>) {
        if self.threads.get(&thread.id) == Some(&thread) {
            return;
        }
        self.threads.insert(thread.id, thread.clone());
        self.write(DbOperation::Save(Box::new(thread)));
        cx.notify();
    }

    fn edit(
        &mut self,
        id: ThreadId,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut ThreadMetadata),
    ) {
        if let Some(mut thread) = self.threads.get(&id).cloned() {
            edit(&mut thread);
            self.save(thread, cx);
        }
    }

    pub(crate) fn set_choices(
        &mut self,
        id: ThreadId,
        choices: Vec<ChosenOption>,
        cx: &mut Context<Self>,
    ) {
        self.edit(id, cx, |thread| thread.choices = choices);
    }

    pub(crate) fn set_title(&mut self, id: ThreadId, title: SharedString, cx: &mut Context<Self>) {
        if title != UNTITLED {
            self.edit(id, cx, |thread| thread.title = Some(title));
        }
    }

    pub(crate) fn set_title_override(
        &mut self,
        id: ThreadId,
        title: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.edit(id, cx, |thread| thread.title_override = title);
    }

    pub(crate) fn set_session_id(
        &mut self,
        id: ThreadId,
        session_id: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.edit(id, cx, |thread| thread.session_id = session_id);
    }

    pub(crate) fn set_archived(&mut self, id: ThreadId, archived: bool, cx: &mut Context<Self>) {
        self.edit(id, cx, |thread| thread.archived = archived);
    }

    pub(crate) fn delete(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if let Some(deleted) = &mut self.deleted_while_loading {
            deleted.insert(id);
        }
        self.threads.remove(&id);
        self.write(DbOperation::Delete(id));
        cx.notify();
    }

    fn write(&self, operation: DbOperation) {
        self.operations.unbounded_send(operation).log_err();
    }
}

#[cfg(test)]
pub(crate) mod tests;
