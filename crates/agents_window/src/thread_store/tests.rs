use gpui::TestAppContext;

use super::*;
use crate::thread::{ThreadEntry, sessions::ChosenOption};

fn thread(session_id: &str) -> ThreadMetadata {
    let now = Utc::now();
    ThreadMetadata {
        id: ThreadId::new(),
        session_id: session_id.to_string().into(),
        harness: Harness::ClaudeCode,
        title: Some("Fix the build".into()),
        title_override: None,
        project: Path::new("/code/app").into(),
        directory: PathBuf::from("/code/worktrees/ветка"),
        branch: Some("feature".into()),
        is_linked_worktree: true,
        created_at: now,
        interacted_at: now,
        archived: false,
        choices: Vec::new(),
        draft: None,
        lines_added: 0,
        lines_removed: 0,
    }
}

fn open(cx: &mut TestAppContext) -> Entity<ThreadStore> {
    cx.update(|cx| {
        cx.set_global(db::AppDatabase::test_new());
        ThreadStore::global(cx)
    })
}

/// Lets everything queued so far reach the database, then reads it as the next run does.
pub(crate) fn restart(cx: &mut TestAppContext) -> Entity<ThreadStore> {
    flush(cx);
    let store = cx.update(|cx| {
        ThreadStore::restart(cx);
        ThreadStore::global(cx)
    });
    // The rows are read on a thread of the pool, which the test's clock does not know.
    cx.run_until_parked();
    store
}

pub(crate) fn flush(cx: &mut TestAppContext) {
    let database = cx.update(|cx| ThreadDatabase::global(cx));
    // Writes are applied in order, so everything before this one has landed after it. The
    // second round takes what was queued while the first batch was being written.
    for _ in 0..2 {
        cx.run_until_parked();
        futures::executor::block_on(database.write(|_| {}));
    }
}

fn sorted(threads: impl IntoIterator<Item = ThreadMetadata>) -> Vec<ThreadMetadata> {
    let mut threads = threads.into_iter().collect::<Vec<_>>();
    threads.sort_by(|left, right| left.session_id.cmp(&right.session_id));
    threads
}

fn listed(store: &Entity<ThreadStore>, cx: &TestAppContext) -> Vec<ThreadMetadata> {
    store.read_with(cx, |store, _| sorted(store.entries().cloned()))
}

#[gpui::test]
async fn rows_come_back_as_they_were(cx: &mut TestAppContext) {
    let store = open(cx);
    let plain = ThreadMetadata {
        title: None,
        branch: None,
        is_linked_worktree: false,
        harness: Harness::Omp,
        ..thread("a")
    };
    let named = ThreadMetadata {
        title_override: Some("Мой чат 🔥".into()),
        archived: true,
        draft: Some("ещё\nодна мысль".into()),
        lines_added: 12,
        lines_removed: 3,
        ..thread("b")
    };
    store.update(cx, |store, cx| {
        store.save(plain.clone(), cx);
        store.save(named.clone(), cx);
    });
    let store = restart(cx);
    assert_eq!(listed(&store, cx), [plain.clone(), named.clone()]);
    assert_eq!(plain.display_title(), UNTITLED);
    assert_eq!(named.display_title(), "Мой чат 🔥");
}

#[gpui::test]
async fn every_change_is_kept(cx: &mut TestAppContext) {
    let store = open(cx);
    let first = thread("a");
    let second = thread("b");
    let manual = ChosenOption {
        option: "mode".into(),
        value: "default".into(),
    };
    store.update(cx, |store, cx| {
        store.save(first.clone(), cx);
        store.save(second.clone(), cx);
        store.set_title(first.id, "Renamed by the agent".into(), cx);
        store.set_title(first.id, UNTITLED.into(), cx);
        store.set_title_override(first.id, Some("Renamed by me".into()), cx);
        store.set_session_id(first.id, "a2".into(), cx);
        store.set_archived(first.id, true, cx);
        store.set_choices(first.id, vec![manual.clone()], cx);
        store.delete(second.id, cx);
    });
    let store = restart(cx);
    let expected = ThreadMetadata {
        title: Some("Renamed by the agent".into()),
        title_override: Some("Renamed by me".into()),
        session_id: "a2".into(),
        archived: true,
        choices: vec![manual],
        ..first
    };
    assert_eq!(listed(&store, cx), std::slice::from_ref(&expected));
    store.read_with(cx, |store, _| {
        assert_eq!(
            store
                .entry_of_session(Harness::ClaudeCode, "a2")
                .map(|thread| thread.id),
            Some(expected.id)
        );
        assert_eq!(store.entry_of_session(Harness::Codex, "a2"), None);
        assert_eq!(store.entry_of_session(Harness::ClaudeCode, "a"), None);
    });
}

#[gpui::test]
async fn what_changed_while_the_rows_were_read_wins(cx: &mut TestAppContext) {
    let store = open(cx);
    let changed = thread("a");
    let deleted = thread("b");
    let untouched = thread("c");
    store.update(cx, |store, cx| {
        for thread in [&changed, &deleted, &untouched] {
            store.save(thread.clone(), cx);
        }
    });
    flush(cx);

    cx.update(ThreadStore::restart);
    let store = cx.update(ThreadStore::global);
    let changed = ThreadMetadata {
        title: Some("Newer".into()),
        ..changed
    };
    let added = thread("d");
    store.update(cx, |store, cx| {
        assert_eq!(store.entries().count(), 0, "the rows are still being read");
        store.save(changed.clone(), cx);
        store.save(added.clone(), cx);
        store.delete(deleted.id, cx);
    });
    cx.run_until_parked();
    let expected = [changed, untouched, added];
    assert_eq!(listed(&store, cx), expected);
    let store = restart(cx);
    assert_eq!(listed(&store, cx), expected);
}

#[gpui::test]
async fn a_row_that_cannot_be_read_leaves_the_others(cx: &mut TestAppContext) {
    let store = open(cx);
    let good = thread("a");
    let unknown_harness = thread("b");
    let broken_time = thread("c");
    store.update(cx, |store, cx| {
        for thread in [&good, &unknown_harness, &broken_time] {
            store.save(thread.clone(), cx);
        }
    });
    flush(cx);
    let database = cx.update(|cx| ThreadDatabase::global(cx));
    futures::executor::block_on(database.write(|connection| {
        connection
            .exec("UPDATE agents_window_threads SET harness = 'gone' WHERE session_id = 'b'")
            .and_then(|mut update| update())
            .expect("the harness is changed");
        connection
            .exec("UPDATE agents_window_threads SET created_at = 'soon' WHERE session_id = 'c'")
            .and_then(|mut update| update())
            .expect("the time is changed");
    }));
    let store = restart(cx);
    assert_eq!(listed(&store, cx), [good]);
}

#[gpui::test]
async fn saving_the_same_row_again_tells_nobody(cx: &mut TestAppContext) {
    let store = open(cx);
    cx.run_until_parked();
    let notified = std::rc::Rc::new(std::cell::Cell::new(0));
    let _subscription = cx.update(|cx| {
        cx.observe(&store, {
            let notified = notified.clone();
            move |_, _| notified.set(notified.get() + 1)
        })
    });
    let row = thread("a");
    store.update(cx, |store, cx| store.save(row.clone(), cx));
    assert_eq!(notified.get(), 1);
    store.update(cx, |store, cx| {
        store.save(row.clone(), cx);
        store.set_archived(row.id, false, cx);
        store.set_archived(ThreadId::new(), true, cx);
    });
    assert_eq!(notified.get(), 1);
}

#[test]
fn only_the_last_change_of_a_row_is_written() {
    let first = thread("a");
    let second = thread("b");
    let renamed = ThreadMetadata {
        title: Some("Renamed".into()),
        ..first.clone()
    };
    let save = |thread: &ThreadMetadata| DbOperation::Save(Box::new(thread.clone()));
    let operations = deduplicated(vec![
        save(&first),
        save(&second),
        save(&renamed),
        DbOperation::Delete(second.id),
    ])
    .collect::<Vec<_>>();
    assert_eq!(operations.len(), 2);
    assert!(operations.contains(&save(&renamed)));
    assert!(operations.contains(&DbOperation::Delete(second.id)));
}

#[gpui::test]
async fn the_window_state_comes_back(cx: &mut TestAppContext) {
    let store = open(cx);
    cx.run_until_parked();
    store.read_with(cx, |store, _| assert_eq!(store.window_state(), None));
    let state = |draft: &str| WindowState {
        active_session: Some(thread("a").id),
        folder: Some(PathBuf::from("/code/ветка")),
        draft: draft.into(),
        collapsed_projects: vec![PathBuf::from("/code/app")],
    };
    let last = state("last");
    store.update(cx, |store, _| {
        store.save_window_state(state("first"));
        store.save_window_state(last.clone());
    });
    let store = restart(cx);
    store.read_with(cx, |store, _| assert_eq!(store.window_state(), Some(&last)));

    let database = cx.update(|cx| ThreadDatabase::global(cx));
    futures::executor::block_on(database.write(|connection| {
        connection
            .exec("UPDATE agents_window_state SET state = 'broken'")
            .and_then(|mut update| update())
            .expect("the state is changed");
    }));
    store.update(cx, |store, cx| store.save(thread("a"), cx));
    let store = restart(cx);
    store.read_with(cx, |store, _| {
        assert_eq!(store.window_state(), None);
        assert_eq!(store.entries().count(), 1, "the sessions are still listed");
    });
}

fn tail(text: &str) -> TranscriptTail {
    TranscriptTail::of(&[ThreadEntry::User {
        text: text.to_string().into(),
    }])
}

#[gpui::test]
async fn the_end_of_a_conversation_lives_as_long_as_its_row(cx: &mut TestAppContext) {
    let store = open(cx);
    let row = thread("a");
    let unlisted = ThreadId::new();
    store.update(cx, |store, cx| {
        store.save_transcript(row.id, tail("not listed yet"));
        store.save(row.clone(), cx);
        store.save_transcript(row.id, tail("first"));
        store.save_transcript(row.id, tail("last"));
        store.save_transcript(unlisted, tail("nobody can open it"));
    });
    let read = |store: &Entity<ThreadStore>, id, cx: &mut TestAppContext| {
        store.update(cx, |store, cx| store.transcript(id, cx))
    };
    assert_eq!(
        read(&store, row.id, cx).await,
        Some(tail("last")),
        "what is still being written counts"
    );
    let store = restart(cx);
    assert_eq!(read(&store, row.id, cx).await, Some(tail("last")));
    assert_eq!(read(&store, unlisted, cx).await, None);

    store.update(cx, |store, cx| {
        store.save_transcript(row.id, tail("too late"));
        store.delete(row.id, cx);
    });
    let store = restart(cx);
    assert_eq!(read(&store, row.id, cx).await, None);
}

#[gpui::test]
async fn an_end_that_cannot_be_read_is_left_out(cx: &mut TestAppContext) {
    let store = open(cx);
    let row = thread("a");
    let change = |query: &'static str, cx: &mut TestAppContext| {
        flush(cx);
        let database = cx.update(|cx| ThreadDatabase::global(cx));
        futures::executor::block_on(database.write(move |connection| {
            connection
                .exec(query)
                .and_then(|mut update| update())
                .expect("the row is changed");
        }));
    };
    for query in [
        "UPDATE agents_window_transcripts SET tail = x'00ff'",
        "UPDATE agents_window_transcripts SET format = format + 1",
    ] {
        store.update(cx, |store, cx| {
            store.save(row.clone(), cx);
            store.save_transcript(row.id, tail("kept"));
        });
        let id = row.id;
        let before = store.update(cx, |store, cx| store.transcript(id, cx));
        assert_eq!(before.await, Some(tail("kept")));
        change(query, cx);
        let after = store.update(cx, |store, cx| store.transcript(id, cx));
        assert_eq!(after.await, None, "{query}");
    }
}

#[gpui::test]
async fn models_come_back_and_broken_ones_are_left_out(cx: &mut TestAppContext) {
    let catalog = ModelCatalog {
        models: ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "opus".into(),
            choices: vec![crate::thread::OptionChoice {
                value: "opus".into(),
                name: "Opus".into(),
                description: None,
                group: Some("anthropic".into()),
            }],
            source: crate::thread::OptionSource::ConfigOption,
        },
        efforts: std::collections::BTreeMap::from([("opus".into(), None)]),
        rejected: vec!["opencode-go/deepseek-v4-flash".into()],
        agent_version: "/bin/claude@1".to_string(),
        directory: PathBuf::from("/code/app"),
        fetched_at: Utc::now(),
    };
    let store = open(cx);
    store.update(cx, |store, cx| {
        for harness in Harness::ALL {
            store.save_model_catalog(harness, catalog.clone());
        }
        store.save(thread("a"), cx);
    });
    flush(cx);
    let database = cx.update(|cx| ThreadDatabase::global(cx));
    futures::executor::block_on(database.write(|connection| {
        for query in [
            "UPDATE agents_window_models SET models = '{' WHERE harness = 'omp'",
            "UPDATE agents_window_models SET fetched_at = 'soon' WHERE harness = 'codex'",
            "UPDATE agents_window_models SET format = 0 WHERE harness = 'kiro-cli'",
        ] {
            connection
                .exec(query)
                .and_then(|mut update| update())
                .expect("the row is changed");
        }
    }));
    let store = restart(cx);
    store.read_with(cx, |store, _| {
        assert_eq!(store.model_catalog(Harness::ClaudeCode), Some(&catalog));
        for harness in [Harness::Omp, Harness::Codex, Harness::KiroCli] {
            assert_eq!(store.model_catalog(harness), None, "{harness:?}");
        }
        assert_eq!(store.entries().count(), 1, "the sessions are still listed");
    });
}

#[gpui::test]
async fn models_stored_without_readable_levels_are_still_listed(cx: &mut TestAppContext) {
    let models = ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: crate::thread::OptionCategory::Model,
        current: "opus".into(),
        choices: vec![crate::thread::OptionChoice {
            value: "opus".into(),
            name: "Opus".into(),
            description: None,
            group: None,
        }],
        source: crate::thread::OptionSource::ConfigOption,
    };
    let catalog = ModelCatalog {
        models: models.clone(),
        efforts: std::collections::BTreeMap::from([("opus".into(), Some(models.clone()))]),
        rejected: Vec::new(),
        agent_version: "/bin/claude@1".to_string(),
        directory: PathBuf::from("/code/app"),
        fetched_at: Utc::now(),
    };
    let store = open(cx);
    store.update(cx, |store, _| {
        store.save_model_catalog(Harness::ClaudeCode, catalog.clone());
        store.save_model_catalog(Harness::Codex, catalog.clone());
        store.save_model_catalog(Harness::Omp, catalog.clone());
    });
    flush(cx);
    let database = cx.update(|cx| ThreadDatabase::global(cx));
    futures::executor::block_on(database.write(|connection| {
        for query in [
            "UPDATE agents_window_models SET efforts = NULL WHERE harness = 'claude'",
            "UPDATE agents_window_models SET efforts = '{' WHERE harness = 'codex'",
        ] {
            connection
                .exec(query)
                .and_then(|mut update| update())
                .expect("the row is changed");
        }
    }));
    let store = restart(cx);
    store.read_with(cx, |store, _| {
        for harness in [Harness::ClaudeCode, Harness::Codex] {
            let stored = store.model_catalog(harness).expect("the models are listed");
            assert_eq!(stored.models, models, "{harness:?}");
            assert!(stored.efforts.is_empty(), "{harness:?}");
        }
        assert_eq!(store.model_catalog(Harness::Omp), Some(&catalog));
    });
}

/// A database made before the refused-models column existed still migrates:
/// the old steps are untouched and the new column is appended at the end.
#[test]
fn a_database_from_before_refused_models_migrates() {
    use db::sqlez::{connection::Connection, domain::Domain};

    let connection = Connection::open_memory(Some("refused_models_migration_test"));
    let before = &ThreadDatabase::MIGRATIONS[..ThreadDatabase::MIGRATIONS.len() - 1];
    let mut allow = |_index: usize, _old: &str, _new: &str| false;
    connection
        .migrate(ThreadDatabase::NAME, before, &mut allow)
        .expect("the old migrations run");
    let mut allow = |_index: usize, _old: &str, _new: &str| false;
    connection
        .migrate(ThreadDatabase::NAME, ThreadDatabase::MIGRATIONS, &mut allow)
        .expect("the new migration is appended, not changed");
    let rejected: Option<Option<String>> = connection
        .select_row::<Option<String>>(
            "SELECT rejected FROM agents_window_models WHERE harness = 'none'",
        )
        .expect("the rejected column exists")()
    .expect("the query runs");
    assert_eq!(rejected, None);
    connection
        .exec("INSERT INTO agents_window_models (harness, format, agent_version, directory, fetched_at, models, efforts, rejected) VALUES ('omp', 1, 'v1', CAST('/code/app' AS BLOB), '2026-01-01T00:00:00Z', '{}', NULL, '[\"x\"]')")
        .expect("valid SQL")()
        .expect("a row with refused models is written");
    let stored: Option<Option<String>> = connection
        .select_row::<Option<String>>(
            "SELECT rejected FROM agents_window_models WHERE harness = 'omp'",
        )
        .expect("valid SQL")()
    .expect("the query runs");
    assert_eq!(stored, Some(Some("[\"x\"]".to_string())));
}
