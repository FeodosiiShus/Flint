use std::{sync::Arc, time::Duration};

use fs::FakeFs;
use gpui::{Entity, TestAppContext, UpdateGlobal as _};
use language::{BinaryStatus, Buffer, FakeLspAdapter, plain_json_lang, rust_lang};
use lsp::{LanguageServer, LanguageServerName};
use project::{Project, lsp_store::OpenLspBufferHandle};
use serde_json::json;
use settings::{BinarySettings, LspSettings, SettingsStore};
use util::path;

use crate::init_test;

const SERVER_NAME: &str = "the-language-server";
const OTHER_SERVER_NAME: &str = "the-other-language-server";

/// A stand-in language server: answers one `initialize` request like a real
/// server and exits with code 42 as soon as it sees `textDocument/didOpen` —
/// after Flint has put the server into its running state, like tsgo did
/// about a second after startup.
const CHILD_SCRIPT: &str = r#"#!/bin/sh
next_message() {
  len=0
  while IFS= read -r line; do
    line=$(printf %s "$line" | tr -d '\r')
    [ -z "$line" ] && break
    case "$line" in
      Content-Length:*) len=$(printf %s "${line#Content-Length:}" | tr -d ' ') ;;
    esac
  done
  head -c "$len"
}
body=$(next_message)
rest=$(printf %s "$body" | sed 's/.*"id"[^0-9]*//')
id=$(printf %s "$rest" | sed 's/[^0-9].*//')
resp="{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"capabilities\":{}}}"
printf 'Content-Length: %s\r\n\r\n%s' "${#resp}" "$resp"
while :; do
  body=$(next_message)
  case "$body" in
    *didOpen*) exit 42 ;;
  esac
done
"#;

struct ExitTest {
    project: Entity<Project>,
    buffer: Entity<Buffer>,
    other_buffer: Entity<Buffer>,
    _handle: OpenLspBufferHandle,
    _extra_handles: Vec<OpenLspBufferHandle>,
    _script_dir: tempfile::TempDir,
    server_name: LanguageServerName,
    statuses: futures::channel::mpsc::UnboundedReceiver<(
        Option<gpui::EntityId>,
        LanguageServerName,
        BinaryStatus,
    )>,
    _subscription: gpui::Subscription,
}

impl ExitTest {
    async fn new(cx: &mut TestAppContext) -> Self {
        Self::new_with_buffers(cx, &["/dir/a.rs"]).await
    }

    /// Like [`Self::new`], but with one buffer per given absolute path — each
    /// path's worktree is added to the project.
    async fn new_with_buffers(cx: &mut TestAppContext, buffer_paths: &[&str]) -> Self {
        init_test(cx);
        // The real child process runs on its own threads, so the scheduler
        // must let the executor park and wake on real work.
        cx.executor().allow_parking();
        let script_dir = tempfile::tempdir().expect("a directory for the fake server");
        let script = script_dir.path().join("fake-language-server");
        std::fs::write(&script, CHILD_SCRIPT).expect("the fake server script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
                .expect("the fake server is executable");
        }
        cx.update(|cx| {
            SettingsStore::update_global(cx, |settings, cx| {
                settings.update_user_settings(cx, |settings| {
                    for server_name in [SERVER_NAME, OTHER_SERVER_NAME] {
                        settings.project.lsp.0.insert(
                            server_name.into(),
                            LspSettings {
                                binary: Some(BinarySettings {
                                    path: Some(script.to_string_lossy().into_owned()),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                        );
                    }
                });
            });
        });
        let fs = FakeFs::new(cx.executor());
        let mut tree = serde_json::Map::new();
        let mut worktree_paths: Vec<String> = Vec::new();
        for buffer_path in buffer_paths {
            let short = buffer_path.strip_prefix('/').expect("an absolute path");
            let (dir, file) = short.split_once('/').expect("a file in a worktree");
            tree.entry(dir).or_insert_with(|| json!({}))[file] = json!("");
            worktree_paths.push(format!("/{dir}"));
        }
        let worktrees: Vec<&std::path::Path> = worktree_paths
            .iter()
            .map(|path| std::path::Path::new(path))
            .collect();
        fs.insert_tree(path!("/"), json!(tree)).await;
        let project = Project::test(fs, worktrees, cx).await;
        let language_registry = project.read_with(cx, |project, _| project.languages().clone());
        language_registry.add(rust_lang());
        // Only the adapter: with a configured binary the store runs the real
        // process above, and every start is observed on the status channel.
        language_registry.add(plain_json_lang());
        language_registry.register_fake_lsp_adapter(
            "Rust",
            FakeLspAdapter {
                name: SERVER_NAME,
                ..FakeLspAdapter::default()
            },
        );
        language_registry.register_fake_lsp_adapter(
            "JSON",
            FakeLspAdapter {
                name: OTHER_SERVER_NAME,
                ..FakeLspAdapter::default()
            },
        );
        // Subscribe before opening the buffer, so the first Starting (sent
        // while the buffer is being registered) is not missed.
        let (statuses, _subscription) = language_registry.language_server_binary_statuses();
        let (buffer, handle) = project
            .update(cx, |project, cx| {
                project.open_local_buffer_with_lsp(std::path::Path::new(buffer_paths[0]), cx)
            })
            .await
            .expect("the first buffer opens");
        let mut extra_handles = Vec::new();
        let mut extra_buffers = Vec::new();
        for buffer_path in &buffer_paths[1..] {
            let (extra_buffer, extra_handle) = project
                .update(cx, |project, cx| {
                    project.open_local_buffer_with_lsp(std::path::Path::new(buffer_path), cx)
                })
                .await
                .expect("an extra buffer opens");
            extra_buffers.push(extra_buffer);
            extra_handles.push(extra_handle);
        }
        let other_buffer = extra_buffers
            .first()
            .cloned()
            .unwrap_or_else(|| buffer.clone());
        Self {
            project,
            buffer,
            other_buffer,
            _handle: handle,
            _extra_handles: extra_handles,
            _script_dir: script_dir,
            server_name: LanguageServerName::from(SERVER_NAME),
            statuses,
            _subscription,
        }
    }

    fn running_server(&self, cx: &mut TestAppContext) -> Option<Arc<LanguageServer>> {
        let buffer = self.buffer.clone();
        self.project.update(cx, |project, cx| {
            project.lsp_store().update(cx, |lsp_store, cx| {
                buffer.update(cx, |buffer, cx| {
                    lsp_store
                        .running_language_servers_for_local_buffer(buffer, cx)
                        .next()
                        .map(|(_, server)| server.clone())
                })
            })
        })
    }

    /// Open another buffer, in its own worktree, and wait until this
    /// project's server is running for it.
    async fn open_buffer(
        &mut self,
        abs_path: &str,
        cx: &mut TestAppContext,
    ) -> gpui::Entity<Buffer> {
        let (buffer, handle) = self
            .project
            .update(cx, |project, cx| {
                project.open_local_buffer_with_lsp(std::path::Path::new(abs_path), cx)
            })
            .await
            .unwrap_or_else(|_| panic!("{abs_path} opens"));
        self._extra_handles.push(handle);
        buffer
    }

    fn running_server_for(
        &self,
        buffer: &gpui::Entity<Buffer>,
        cx: &mut TestAppContext,
    ) -> Option<Arc<LanguageServer>> {
        let buffer = buffer.clone();
        self.project.update(cx, |project, cx| {
            project.lsp_store().update(cx, |lsp_store, cx| {
                buffer.update(cx, |buffer, cx| {
                    lsp_store
                        .running_language_servers_for_local_buffer(buffer, cx)
                        .next()
                        .map(|(_, server)| server.clone())
                })
            })
        })
    }

    fn stop_server_for_buffers(&self, buffers: Vec<gpui::Entity<Buffer>>, cx: &mut TestAppContext) {
        self.project.update(cx, |project, cx| {
            project.stop_language_servers_for_buffers(buffers, Default::default(), cx);
        });
    }
}

/// Drain every status queued so far, returning its kinds for this server.
fn drain(
    statuses: &mut futures::channel::mpsc::UnboundedReceiver<(
        Option<gpui::EntityId>,
        LanguageServerName,
        BinaryStatus,
    )>,
    name: &LanguageServerName,
) -> Vec<BinaryStatus> {
    let mut drained = Vec::new();
    while let Ok((_, status_name, status)) = statuses.try_recv() {
        if status_name == *name {
            drained.push(status);
        }
    }
    drained
}

/// Wait until `done` holds for the statuses seen, advancing the
/// deterministic clock in steps: a restart first waits for the stop of the
/// dead server to finish and only then for its short delay, so one fixed
/// advance can end before the delay has even started.
fn wait_for_status(
    cx: &mut TestAppContext,
    statuses: &mut futures::channel::mpsc::UnboundedReceiver<(
        Option<gpui::EntityId>,
        LanguageServerName,
        BinaryStatus,
    )>,
    name: &LanguageServerName,
    mut seen: Vec<BinaryStatus>,
    done: impl Fn(&[BinaryStatus]) -> bool,
) -> Vec<BinaryStatus> {
    for _ in 0..120 {
        seen.extend(drain(statuses, name));
        if done(&seen) {
            return seen;
        }
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        // Real child work happens between deterministic ticks.
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    seen.extend(drain(statuses, name));
    seen
}

#[gpui::test]
async fn a_server_that_exits_by_itself_is_started_again(cx: &mut TestAppContext) {
    let mut test = ExitTest::new(cx).await;
    let name = test.server_name.clone();
    cx.run_until_parked();
    // Wait until the first server is running, then remember its id.
    let mut first_id = None;
    for _ in 0..120 {
        if let Some(server) = test.running_server(cx) {
            first_id = Some(server.server_id());
            break;
        }
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    let first_id = first_id.expect("the first server runs");

    // The child exits by itself just after answering initialize; the store
    // must start it again: a newly running server with a new id (the second
    // None status insert_running sends), not the dead one.
    let mut seen: Vec<BinaryStatus> = Vec::new();
    seen.extend(drain(&mut test.statuses, &name));
    let seen = wait_for_status(cx, &mut test.statuses, &name, seen, |seen| {
        seen.iter()
            .filter(|s| matches!(s, BinaryStatus::None))
            .count()
            >= 2
    });
    assert!(
        seen.iter()
            .filter(|s| matches!(s, BinaryStatus::None))
            .count()
            >= 2,
        "a server that exits by itself is started again, statuses: {seen:?}"
    );
    let running = test
        .running_server(cx)
        .expect("the restarted server is running");
    assert_ne!(
        running.server_id(),
        first_id,
        "requests now go to the restarted server, not the dead one"
    );
}

#[gpui::test]
async fn a_server_that_keeps_exiting_stays_stopped_with_its_error(cx: &mut TestAppContext) {
    let mut test = ExitTest::new(cx).await;
    let name = test.server_name.clone();
    cx.run_until_parked();

    // The child exits again on every start, so after the last try the server
    // must stay stopped with its error and no new server must start.
    let seen = wait_for_status(cx, &mut test.statuses, &name, Vec::new(), |seen| {
        seen.iter()
            .any(|s| matches!(s, BinaryStatus::Failed { .. }))
    });
    let error = seen.iter().find_map(|status| match status {
        BinaryStatus::Failed { error } => Some(error.clone()),
        _ => None,
    });
    let error = error.expect("the stopped server is shown with its error");
    assert!(
        error.contains(SERVER_NAME),
        "the shown error says which server stopped, got: {error}"
    );

    cx.executor().advance_clock(Duration::from_secs(30));
    cx.run_until_parked();
    let starts = seen
        .iter()
        .filter(|s| matches!(s, BinaryStatus::Starting))
        .count();
    let later = drain(&mut test.statuses, &name);
    assert!(
        !later.iter().any(|s| matches!(s, BinaryStatus::Starting)),
        "a server whose tries are spent is not started again (starts before: {starts})"
    );
    assert!(
        test.running_server(cx).is_none(),
        "no dead server stays registered for requests"
    );
}

/// Wait until `done` holds for the running server of `buffer`.
fn wait_for_running(
    cx: &mut TestAppContext,
    test: &ExitTest,
    buffer: &gpui::Entity<Buffer>,
    done: impl Fn(&lsp::LanguageServer) -> bool,
) -> Option<Arc<LanguageServer>> {
    for _ in 0..120 {
        if let Some(server) = test.running_server_for(buffer, cx)
            && done(&server)
        {
            return Some(server);
        }
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    test.running_server_for(buffer, cx)
}

#[gpui::test]
async fn stopping_one_buffer_during_backoff_keeps_another_languages_restart(
    cx: &mut TestAppContext,
) {
    let mut test = ExitTest::new_with_buffers(cx, &["/dir/a.rs", "/other/b.json"]).await;
    let other_name = LanguageServerName::from(OTHER_SERVER_NAME);
    cx.run_until_parked();

    // The two buffers run two different servers: Rust and JSON (one shared
    // instance per language over both worktrees, never shared between
    // languages). Remember the JSON server's id, then let it exit by itself
    // and catch it inside the restart backoff.
    let first = wait_for_running(cx, &test, &test.buffer, |_| true).expect("the Rust server runs");
    let other_first =
        wait_for_running(cx, &test, &test.other_buffer, |_| true).expect("the JSON server runs");
    let other_first_id = other_first.server_id();
    assert_ne!(
        other_first_id,
        first.server_id(),
        "the two languages run separate server instances in this test"
    );
    let mut seen: Vec<BinaryStatus> = Vec::new();
    seen.extend(drain(&mut test.statuses, &other_name));
    let seen = wait_for_status(cx, &mut test.statuses, &other_name, seen, |seen| {
        seen.iter().any(|s| matches!(s, BinaryStatus::Starting))
    });
    assert!(
        seen.iter().any(|s| matches!(s, BinaryStatus::Starting)),
        "the JSON restart is announced before the backoff ends, statuses: {seen:?}"
    );

    // Stop the Rust server for its buffer while the JSON server is still
    // waiting out its restart backoff. That stop must not cancel the JSON
    // restart or suppress the JSON server by name.
    let other = test.open_buffer("/other/b.json", cx).await;
    test.stop_server_for_buffers(vec![test.buffer.clone()], cx);
    cx.run_until_parked();

    // The JSON buffer must still get its server back: a new running server,
    // not the dead one.
    let restarted = wait_for_running(cx, &test, &other, |server| {
        server.server_id() != other_first_id
    })
    .expect("the JSON buffer has a restarted server");
    assert_ne!(
        restarted.server_id(),
        other_first_id,
        "the JSON restart survived a stop for the Rust buffer"
    );
    assert!(
        test.running_server(cx).is_none(),
        "the stopped Rust server stays stopped for its buffer"
    );
}

#[gpui::test]
async fn stopping_a_buffer_during_backoff_cancels_its_restart(cx: &mut TestAppContext) {
    let mut test = ExitTest::new(cx).await;
    let name = test.server_name.clone();
    cx.run_until_parked();

    let _first =
        wait_for_running(cx, &test, &test.buffer, |_| true).expect("the first server runs");
    let mut seen: Vec<BinaryStatus> = Vec::new();
    seen.extend(drain(&mut test.statuses, &name));
    let seen = wait_for_status(cx, &mut test.statuses, &name, seen, |seen| {
        seen.iter().any(|s| matches!(s, BinaryStatus::Starting))
    });
    assert!(
        seen.iter().any(|s| matches!(s, BinaryStatus::Starting)),
        "the restart is announced before the backoff ends, statuses: {seen:?}"
    );

    // Stopping the server for the very buffer it served cancels the restart.
    test.stop_server_for_buffers(vec![test.buffer.clone()], cx);
    cx.run_until_parked();

    cx.executor().advance_clock(Duration::from_secs(30));
    cx.run_until_parked();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    let later = drain(&mut test.statuses, &name);
    assert!(
        !later.iter().any(|s| matches!(s, BinaryStatus::Starting)),
        "a stopped server's pending restart does not run, statuses: {later:?}"
    );
    assert!(
        later.iter().any(|s| matches!(s, BinaryStatus::Stopped)),
        "the cancelled restart settles to Stopped instead of a rowless Starting, statuses: {later:?}"
    );
    assert!(
        test.running_server(cx).is_none(),
        "the stopped server stays stopped for its buffer"
    );
}
