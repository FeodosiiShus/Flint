//! The sessions the user has written in, kept across restarts: enough of each to list it and to
//! have its agent load it again. The conversation itself stays with the agent, but for its end, which
//! shows until the agent has loaded the rest. Beside them is how the user left the window, so that
//! it opens again as it was.

use crate::thread_view::delete_answer_pictures;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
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
use futures::{
    StreamExt as _,
    channel::{mpsc, oneshot},
};
use gpui::{
    App, AppContext as _, Context, ElementId, Entity, Global, ReadGlobal as _, SharedString, Task,
};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use crate::{
    harness::Harness,
    thread::{
        ThreadOption, UNTITLED,
        sessions::ChosenOption,
        transcript_tail::{TAIL_FORMAT, TranscriptTail},
    },
};

/// How many changes one write to the database takes at most.
const WRITE_BATCH_SIZE: usize = 256;

/// Tells a row from the others for good, while the agent's own id for its session may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(crate) struct ThreadId(Uuid);

impl ThreadId {
    pub(crate) fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub(crate) fn element(self, name: &'static str) -> ElementId {
        let (_, random_bits) = self.0.as_u64_pair();
        (name, random_bits).into()
    }

    pub(crate) fn stable_seed(self) -> u64 {
        let (first, second) = self.0.as_u64_pair();
        let mut seed = first ^ second.rotate_left(32);
        seed ^= seed >> 33;
        seed = seed.wrapping_mul(0xff51_afd7_ed55_8ccd);
        seed ^= seed >> 33;
        seed = seed.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        seed ^= seed >> 33;
        seed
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
    /// What the user wrote in the session's message field and did not send.
    pub draft: Option<String>,
    pub lines_added: usize,
    pub lines_removed: usize,
}

/// How the user left the window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WindowState {
    /// The session that was shown, or `None` for the page that starts one.
    pub active_session: Option<ThreadId>,
    /// The folder chosen for the next session.
    pub folder: Option<PathBuf>,
    /// The task written for the next session.
    pub draft: String,
    pub collapsed_projects: Vec<PathBuf>,
}

/// Raised when [`ThreadOption`] is stored in another way.
const CATALOG_FORMAT: i64 = 1;

/// The models a harness offered last, so that the start page has them at once.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModelCatalog {
    pub models: ThreadOption,
    pub efforts: BTreeMap<SharedString, Option<ThreadOption>>,
    /// Models a provider refused as not included in the plan.
    pub rejected: Vec<SharedString>,
    /// Tells the installed program from the ones before it.
    pub agent_version: String,
    /// Where the agent ran, since a project can have settings of its own for it.
    pub directory: PathBuf,
    pub fetched_at: DateTime<Utc>,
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
    draft: Option<String>,
    lines_added: i64,
    lines_removed: i64,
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
        let (draft, next) = Column::column(statement, next)?;
        let (lines_added, next) = Column::column(statement, next)?;
        let (lines_removed, next) = Column::column(statement, next)?;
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
                draft,
                lines_added,
                lines_removed,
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
            draft: stored.draft,
            lines_added: usize::try_from(stored.lines_added).unwrap_or_default(),
            lines_removed: usize::try_from(stored.lines_removed).unwrap_or_default(),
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
        sql!(
            ALTER TABLE agents_window_threads ADD COLUMN draft TEXT;
            ALTER TABLE agents_window_threads ADD COLUMN lines_added INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE agents_window_threads ADD COLUMN lines_removed INTEGER NOT NULL DEFAULT 0;
            CREATE TABLE agents_window_state(
                id INTEGER PRIMARY KEY CHECK(id = 0),
                state TEXT NOT NULL
            ) STRICT;
            CREATE TABLE agents_window_transcripts(
                thread_id BLOB PRIMARY KEY,
                format INTEGER NOT NULL,
                tail BLOB NOT NULL
            ) STRICT;
        ),
        sql!(
            CREATE TABLE agents_window_models(
                harness TEXT PRIMARY KEY,
                format INTEGER NOT NULL,
                agent_version TEXT NOT NULL,
                directory BLOB NOT NULL,
                fetched_at TEXT NOT NULL,
                models TEXT NOT NULL
            ) STRICT;
        ),
        sql!(
            ALTER TABLE agents_window_models ADD COLUMN efforts TEXT;
        ),
        sql!(
            ALTER TABLE agents_window_models ADD COLUMN rejected TEXT;
        ),
    ];
}

db::static_connection!(ThreadDatabase, []);

impl ThreadDatabase {
    fn list(&self) -> Result<Vec<ThreadMetadata>> {
        let stored = self.select::<StoredThread>(
            "SELECT thread_id, session_id, harness, title, title_override, project, directory, \
                branch, is_linked_worktree, created_at, interacted_at, archived, choices, \
                draft, lines_added, lines_removed \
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

    fn window_state(&self) -> Result<Option<WindowState>> {
        self.select_row::<String>("SELECT state FROM agents_window_state")?()?
            .map(|state| serde_json::from_str(&state))
            .transpose()
            .context("reading how the window was left")
    }

    /// One that cannot be read is fetched from the agent again.
    fn model_catalogs(&self) -> Result<HashMap<Harness, ModelCatalog>> {
        let stored = self.select_bound::<i64, (
            String,
            String,
            PathBuf,
            String,
            String,
            Option<String>,
            Option<String>,
        )>(
            "SELECT harness, agent_version, directory, fetched_at, models, efforts, rejected \
                 FROM agents_window_models \
                 WHERE format = ?",
        )?(CATALOG_FORMAT)?;
        Ok(stored
            .into_iter()
            .filter_map(
                |(program, agent_version, directory, fetched_at, models, efforts, rejected)| {
                    let read = || {
                        let harness = Harness::from_program(&program).context("no such harness")?;
                        let fetched_at = DateTime::parse_from_rfc3339(&fetched_at)?.to_utc();
                        let models = serde_json::from_str(&models)?;
                        let efforts = efforts
                            .as_deref()
                            .and_then(|efforts| {
                                serde_json::from_str(efforts)
                                    .with_context(|| {
                                        format!("reading the stored levels of {program:?}")
                                    })
                                    .log_err()
                            })
                            .unwrap_or_default();
                        let rejected = rejected
                            .as_deref()
                            .and_then(|rejected| {
                                serde_json::from_str(rejected)
                                    .with_context(|| {
                                        format!("reading the refused models of {program:?}")
                                    })
                                    .log_err()
                            })
                            .unwrap_or_default();
                        anyhow::Ok((
                            harness,
                            ModelCatalog {
                                models,
                                efforts,
                                rejected,
                                agent_version,
                                directory,
                                fetched_at,
                            },
                        ))
                    };
                    read()
                        .with_context(|| format!("reading the stored models of {program:?}"))
                        .log_err()
                },
            )
            .collect())
    }

    fn transcript(&self, id: ThreadId) -> Result<Option<TranscriptTail>> {
        self.select_row_bound::<(ThreadId, i64), Vec<u8>>(
            "SELECT tail FROM agents_window_transcripts WHERE thread_id = ? AND format = ?",
        )?((id, TAIL_FORMAT))?
        .map(|tail| TranscriptTail::decode(&tail))
        .transpose()
    }

    fn transcripts(&self) -> Result<Vec<(ThreadId, Vec<u8>)>> {
        let stored = self.select_bound::<i64, (Uuid, Vec<u8>)>(
            "SELECT thread_id, tail FROM agents_window_transcripts WHERE format = ?",
        )?(TAIL_FORMAT)?;
        Ok(stored
            .into_iter()
            .map(|(id, tail)| (ThreadId(id), tail))
            .collect())
    }

    async fn apply(&self, operations: Vec<DbOperation>) {
        let operations = deduplicated(operations);
        self.write(move |connection| {
            for operation in operations {
                match operation {
                    DbOperation::Save(thread) => save(connection, &thread),
                    DbOperation::Delete(id) => delete(connection, id),
                    DbOperation::SaveTranscript(id, tail) => save_transcript(connection, id, &tail),
                    DbOperation::SaveWindow(state) => save_window_state(connection, &state),
                    DbOperation::SaveModels(harness, catalog) => {
                        save_models(connection, harness, &catalog)
                    }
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
            interacted_at, archived, choices, draft, lines_added, lines_removed) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16) \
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
            choices = excluded.choices, \
            draft = excluded.draft, \
            lines_added = excluded.lines_added, \
            lines_removed = excluded.lines_removed",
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
    let next = statement.bind(&choices, next)?;
    let next = statement.bind(&thread.draft.as_deref(), next)?;
    let next = statement.bind(&i64::try_from(thread.lines_added)?, next)?;
    statement.bind(&i64::try_from(thread.lines_removed)?, next)?;
    statement.exec()
}

fn save_window_state(connection: &Connection, state: &WindowState) -> Result<()> {
    let state = serde_json::to_string(state)?;
    let mut statement = Statement::prepare(
        connection,
        "INSERT OR REPLACE INTO agents_window_state(id, state) VALUES (0, ?)",
    )?;
    statement.bind(&state, 1)?;
    statement.exec()
}

fn save_models(connection: &Connection, harness: Harness, catalog: &ModelCatalog) -> Result<()> {
    let mut statement = Statement::prepare(
        connection,
        "INSERT OR REPLACE INTO agents_window_models\
            (harness, format, agent_version, directory, fetched_at, models, efforts, rejected) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )?;
    let next = statement.bind(&harness.program(), 1)?;
    let next = statement.bind(&CATALOG_FORMAT, next)?;
    let next = statement.bind(&catalog.agent_version, next)?;
    let next = statement.bind(&catalog.directory, next)?;
    let next = statement.bind(&catalog.fetched_at.to_rfc3339(), next)?;
    let next = statement.bind(&serde_json::to_string(&catalog.models)?, next)?;
    let next = statement.bind(&serde_json::to_string(&catalog.efforts)?, next)?;
    statement.bind(&serde_json::to_string(&catalog.rejected)?, next)?;
    statement.exec()
}

/// Keeps the end of a conversation for as long as its session is listed.
fn save_transcript(connection: &Connection, id: ThreadId, tail: &TranscriptTail) -> Result<()> {
    let mut statement = Statement::prepare(
        connection,
        "INSERT OR REPLACE INTO agents_window_transcripts(thread_id, format, tail) \
         SELECT thread_id, ?2, ?3 FROM agents_window_threads WHERE thread_id = ?1",
    )?;
    let next = statement.bind(&id, 1)?;
    let next = statement.bind(&TAIL_FORMAT, next)?;
    statement.bind(&tail.encode()?, next)?;
    statement.exec()
}

fn delete(connection: &Connection, id: ThreadId) -> Result<()> {
    for query in [
        "DELETE FROM agents_window_threads WHERE thread_id = ?",
        "DELETE FROM agents_window_transcripts WHERE thread_id = ?",
    ] {
        let mut statement = Statement::prepare(connection, query)?;
        statement.bind(&id, 1)?;
        statement.exec()?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
enum DbOperation {
    Save(Box<ThreadMetadata>),
    Delete(ThreadId),
    SaveTranscript(ThreadId, TranscriptTail),
    SaveWindow(WindowState),
    SaveModels(Harness, Box<ModelCatalog>),
}

/// What an operation writes. Rows come first, as the transcripts follow them.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Written {
    Row(ThreadId),
    Transcript(ThreadId),
    Window,
    Models(Harness),
}

impl DbOperation {
    fn writes(&self) -> Written {
        match self {
            DbOperation::Save(thread) => Written::Row(thread.id),
            DbOperation::Delete(id) => Written::Row(*id),
            DbOperation::SaveTranscript(id, _) => Written::Transcript(*id),
            DbOperation::SaveWindow(_) => Written::Window,
            DbOperation::SaveModels(harness, _) => Written::Models(*harness),
        }
    }
}

enum Queued {
    Write(DbOperation),
    /// Answered once everything queued before it is written.
    Flush(oneshot::Sender<()>),
}

/// The last change of everything that is written, which holds all the ones before it.
fn deduplicated(operations: Vec<DbOperation>) -> impl Iterator<Item = DbOperation> {
    operations
        .into_iter()
        .map(|operation| (operation.writes(), operation))
        .collect::<BTreeMap<_, _>>()
        .into_values()
}

struct GlobalThreadStore(Entity<ThreadStore>);

impl Global for GlobalThreadStore {}

/// Every stored session. Changes show here at once and are written in the background.
pub(crate) struct ThreadStore {
    threads: HashMap<ThreadId, ThreadMetadata>,
    /// What was deleted before the stored rows were read, or `None` once they are.
    deleted_while_loading: Option<HashSet<ThreadId>>,
    /// `None` until it is read, and when the window was never opened.
    window_state: Option<WindowState>,
    model_catalogs: HashMap<Harness, ModelCatalog>,
    database: ThreadDatabase,
    operations: mpsc::UnboundedSender<Queued>,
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
                    let mut operations = Vec::new();
                    let mut flushes = Vec::new();
                    for queued in batch {
                        match queued {
                            Queued::Write(operation) => operations.push(operation),
                            Queued::Flush(written) => flushes.push(written),
                        }
                    }
                    if !operations.is_empty() {
                        database.apply(operations).await;
                    }
                    for written in flushes {
                        // Whoever waited may be gone by now.
                        written.send(()).ok();
                    }
                }
            }
        });
        let load = cx.spawn({
            let database = database.clone();
            async move |this, cx| {
                let (stored, window_state, model_catalogs) = cx
                    .background_spawn(async move {
                        (
                            database.list(),
                            database.window_state(),
                            database.model_catalogs(),
                        )
                    })
                    .await;
                let stored = stored
                    .context("reading the stored sessions")
                    .log_err()
                    .unwrap_or_default();
                let window_state = window_state.log_err().flatten();
                let model_catalogs = model_catalogs
                    .context("reading the stored models")
                    .log_err()
                    .unwrap_or_default();
                this.update(cx, |this, cx| {
                    for (harness, catalog) in model_catalogs {
                        this.model_catalogs.entry(harness).or_insert(catalog);
                    }
                    this.merge_stored(stored, window_state, cx)
                })
                .ok();
            }
        });
        Self {
            threads: HashMap::new(),
            deleted_while_loading: Some(HashSet::new()),
            window_state: None,
            model_catalogs: HashMap::new(),
            database,
            operations,
            _write: write,
            _load: load,
        }
    }

    /// Adds the rows of earlier runs. What changed while they were read is newer than they are.
    fn merge_stored(
        &mut self,
        stored: Vec<ThreadMetadata>,
        window_state: Option<WindowState>,
        cx: &mut Context<Self>,
    ) {
        let deleted = self.deleted_while_loading.take().unwrap_or_default();
        for thread in stored {
            if !deleted.contains(&thread.id) {
                self.threads.entry(thread.id).or_insert(thread);
            }
        }
        if self.window_state.is_none() {
            self.window_state = window_state;
        }
        cx.notify();
    }

    /// Whether the rows of earlier runs are here.
    pub(crate) fn is_loaded(&self) -> bool {
        self.deleted_while_loading.is_none()
    }

    pub(crate) fn window_state(&self) -> Option<&WindowState> {
        self.window_state.as_ref()
    }

    pub(crate) fn save_window_state(&mut self, state: WindowState) {
        if self.window_state.as_ref() != Some(&state) {
            self.window_state = Some(state.clone());
            self.write(DbOperation::SaveWindow(state));
        }
    }

    pub(crate) fn model_catalog(&self, harness: Harness) -> Option<&ModelCatalog> {
        self.model_catalogs.get(&harness)
    }

    pub(crate) fn save_model_catalog(&mut self, harness: Harness, catalog: ModelCatalog) {
        self.model_catalogs.insert(harness, catalog.clone());
        self.write(DbOperation::SaveModels(harness, Box::new(catalog)));
    }

    pub(crate) fn save_transcript(&self, id: ThreadId, tail: TranscriptTail) {
        self.write(DbOperation::SaveTranscript(id, tail));
    }

    /// The end of the conversation of `id`. It is read when the session is opened and not before:
    /// the list needs none of it.
    pub(crate) fn transcript(&self, id: ThreadId, cx: &App) -> Task<Option<TranscriptTail>> {
        let database = self.database.clone();
        let is_written = self.flush();
        cx.background_spawn(async move {
            is_written.await;
            database.transcript(id).log_err().flatten()
        })
    }

    /// The stored ends of all conversations, still encoded, to be searched.
    pub(crate) fn transcripts(&self, cx: &App) -> Task<Result<Vec<(ThreadId, Vec<u8>)>>> {
        let database = self.database.clone();
        let is_written = self.flush();
        cx.background_spawn(async move {
            is_written.await;
            database.transcripts()
        })
    }

    /// Makes the stored end of a conversation unreadable.
    #[cfg(test)]
    pub(crate) fn damage_transcript(&self, id: ThreadId, cx: &App) -> Task<Result<()>> {
        let database = self.database.clone();
        let is_written = self.flush();
        cx.background_spawn(async move {
            is_written.await;
            database
                .write(move |connection| {
                    connection.exec_bound::<ThreadId>(
                        "UPDATE agents_window_transcripts SET tail = x'00' WHERE thread_id = ?",
                    )?(id)
                })
                .await
        })
    }

    /// Resolves once every change made so far is in the database.
    pub(crate) fn flush(&self) -> impl Future<Output = ()> + use<> {
        let (written, is_written) = oneshot::channel();
        self.operations
            .unbounded_send(Queued::Flush(written))
            .log_err();
        async move {
            is_written.await.log_err();
        }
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

    /// Keeps the text the user has not sent, or forgets it when there is none.
    pub(crate) fn set_draft(&mut self, id: ThreadId, draft: String, cx: &mut Context<Self>) {
        let draft = Some(draft).filter(|draft| !draft.trim().is_empty());
        self.edit(id, cx, |thread| thread.draft = draft);
    }

    pub(crate) fn set_changed_lines(
        &mut self,
        id: ThreadId,
        lines_added: usize,
        lines_removed: usize,
        cx: &mut Context<Self>,
    ) {
        self.edit(id, cx, |thread| {
            thread.lines_added = lines_added;
            thread.lines_removed = lines_removed;
        });
    }

    pub(crate) fn set_checkout(
        &mut self,
        id: ThreadId,
        branch: Option<SharedString>,
        is_linked_worktree: bool,
        cx: &mut Context<Self>,
    ) {
        self.edit(id, cx, |thread| {
            thread.branch = branch;
            thread.is_linked_worktree = is_linked_worktree;
        });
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
        if let Some(deleted) = self.threads.remove(&id) {
            delete_answer_pictures(&deleted.session_id, cx);
        }
        self.write(DbOperation::Delete(id));
        cx.notify();
    }

    fn write(&self, operation: DbOperation) {
        self.operations
            .unbounded_send(Queued::Write(operation))
            .log_err();
    }
}

#[cfg(test)]
pub(crate) mod tests;
