use std::{sync::Arc, time::Duration};

use fs::FakeFs;
use gpui::{Entity, TestAppContext, UpdateGlobal as _};
use language::{BinaryStatus, Buffer, FakeLspAdapter, rust_lang};
use lsp::{LanguageServer, LanguageServerName};
use project::{Project, lsp_store::OpenLspBufferHandle};
use serde_json::json;
use settings::{BinarySettings, LspSettings, SettingsStore};
use util::path;

use crate::init_test;

const SERVER_NAME: &str = "the-language-server";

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
    _handle: OpenLspBufferHandle,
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
                    settings.project.lsp.0.insert(
                        SERVER_NAME.into(),
                        LspSettings {
                            binary: Some(BinarySettings {
                                path: Some(script.to_string_lossy().into_owned()),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    );
                });
            });
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/dir"), json!({ "a.rs": "" })).await;
        let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
        let language_registry = project.read_with(cx, |project, _| project.languages().clone());
        language_registry.add(rust_lang());
        // Only the adapter: with a configured binary the store runs the real
        // process above, and every start is observed on the status channel.
        language_registry.register_fake_lsp_adapter(
            "Rust",
            FakeLspAdapter {
                name: SERVER_NAME,
                ..FakeLspAdapter::default()
            },
        );
        // Subscribe before opening the buffer, so the first Starting (sent
        // while the buffer is being registered) is not missed.
        let (statuses, _subscription) = language_registry.language_server_binary_statuses();
        let (buffer, handle) = project
            .update(cx, |project, cx| {
                project.open_local_buffer_with_lsp(path!("/dir/a.rs"), cx)
            })
            .await
            .expect("a.rs opens");
        Self {
            project,
            buffer,
            _handle: handle,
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
