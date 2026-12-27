use super::*;
use crate::thread::kiro::commands::{CLI_TIMEOUT, KiroCli as _, ProcessKiroCli};
use crate::thread::omp::{OMP_CLI_TIMEOUT, OmpCli as _, ProcessOmpCli};
use gpui::TestAppContext;

/// Prints `$$ $!` (the agent's shell and the program it left running in the
/// background) to the file named by `$1`, then waits.
const AGENT_WITH_A_CHILD: &str = r#"
sleep 1000 &
echo "$$ $!" > "$1.tmp" && mv "$1.tmp" "$1"
wait
"#;

fn shell(script: &str, extra_arguments: &[&str]) -> AgentCommand {
    let mut arguments = vec!["-c".to_string(), script.to_string(), "agent".to_string()];
    arguments.extend(extra_arguments.iter().map(ToString::to_string));
    AgentCommand {
        program: PathBuf::from("/bin/sh"),
        arguments,
        environment: Vec::new(),
    }
}

fn launch(
    command: &AgentCommand,
    directory: &Path,
    processes: AgentProcesses,
    cx: &TestAppContext,
) -> AgentTransport {
    cx.executor().allow_parking();
    ProcessLauncher::new(processes, None)
        .launch(command, directory, &cx.executor())
        .expect("sh starts")
}

fn connect_to_script(script: &str, cx: &TestAppContext) -> (Rc<AcpConnection>, AgentEvents) {
    let transport = launch(
        &shell(script, &[]),
        Path::new("/"),
        AgentProcesses::default(),
        cx,
    );
    AcpConnection::new(transport, &cx.executor())
}

async fn within_five_seconds<T>(cx: &TestAppContext, future: impl Future<Output = T>) -> T {
    let timer = cx.executor().timer(Duration::from_secs(5));
    match futures::future::select(std::pin::pin!(future), timer).await {
        Either::Left((value, _)) => value,
        Either::Right(_) => panic!("the agent did not answer within five seconds"),
    }
}

async fn wait_until(cx: &TestAppContext, mut done: impl FnMut() -> bool) -> bool {
    for _ in 0..500 {
        if done() {
            return true;
        }
        cx.executor().timer(Duration::from_millis(10)).await;
    }
    done()
}

#[allow(clippy::disallowed_methods)]
fn is_running(pid: u32) -> bool {
    let output = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .expect("ps runs");
    let state = String::from_utf8_lossy(&output.stdout);
    let state = state.trim();
    // A zombie has exited: only its parent has not collected it yet.
    !state.is_empty() && !state.starts_with('Z')
}

#[allow(clippy::disallowed_methods)]
async fn assert_stops(cx: &TestAppContext, pid: u32, what: &str) {
    if !wait_until(cx, || !is_running(pid)).await {
        std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .ok();
        panic!("{what} (pid {pid}) is still running");
    }
}

async fn read_pids(cx: &TestAppContext, path: &Path) -> Vec<u32> {
    let mut pids = Vec::new();
    let found = wait_until(cx, || {
        pids = std::fs::read_to_string(path)
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok())
            .collect();
        !pids.is_empty()
    })
    .await;
    assert!(found, "the script never wrote {}", path.display());
    pids
}

#[gpui::test]
async fn line_ends_with_carriage_returns_and_log_lines_do_not_hide_the_answer(
    cx: &mut TestAppContext,
) {
    let (connection, _events) = connect_to_script(
        r#"
read -r request
printf 'starting the agent\r\n'
printf '\r\n'
printf '{"jsonrpc":"2.0","id":0,"result":"crlf"}\r\n'
read -r request
"#,
        cx,
    );
    let response: Value = within_five_seconds(cx, connection.request("ping", json!({})))
        .await
        .unwrap();
    assert_eq!(response, json!("crlf"));
}

#[gpui::test]
async fn bytes_that_are_not_utf8_do_not_end_the_connection(cx: &mut TestAppContext) {
    let (connection, _events) = connect_to_script(
        r#"
read -r request
printf '\377\376 not text\n'
printf '{"jsonrpc":"2.0","id":0,"result":"after \377"}\n'
read -r request
printf '{"jsonrpc":"2.0","id":1,"result":"still here"}\n'
read -r request
"#,
        cx,
    );
    let first: Value = within_five_seconds(cx, connection.request("ping", json!({})))
        .await
        .unwrap();
    assert_eq!(first, json!("after \u{fffd}"));
    let second: Value = within_five_seconds(cx, connection.request("ping", json!({})))
        .await
        .unwrap();
    assert_eq!(second, json!("still here"));
}

#[gpui::test]
async fn an_agent_that_floods_stderr_with_bytes_that_are_not_utf8_still_answers(
    cx: &mut TestAppContext,
) {
    let (connection, _events) = connect_to_script(
        r#"
read -r request
printf '\377 broken\n' >&2
yes 'the agent logs a lot to stderr while it works' | head -n 8000 >&2
printf '{"jsonrpc":"2.0","id":0,"result":"done"}\n'
read -r request
"#,
        cx,
    );
    let response: Value = within_five_seconds(cx, connection.request("ping", json!({})))
        .await
        .unwrap();
    assert_eq!(response, json!("done"));
}

#[gpui::test]
async fn an_agent_that_exits_mid_request_fails_it_with_its_last_words(cx: &mut TestAppContext) {
    let (connection, mut events) = connect_to_script(
        r#"
read -r request
echo 'Error: not logged in' >&2
sleep 0.2
exit 1
"#,
        cx,
    );
    let error = within_five_seconds(
        cx,
        connection.request::<_, Value>("session/prompt", json!({})),
    )
    .await
    .unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "session/prompt failed: The agent stopped:\nError: not logged in (-32000)"
    );
    match within_five_seconds(cx, events.next()).await {
        Some(AgentEvent::Closed { reason }) => {
            assert_eq!(reason, "The agent stopped:\nError: not logged in")
        }
        other => panic!("expected the agent to close, got {other:?}"),
    }
    assert!(connection.notify("session/cancel", json!({})).is_err());
}

#[gpui::test]
async fn only_the_last_forty_stderr_lines_are_kept(cx: &mut TestAppContext) {
    let transport = launch(
        &shell(
            r#"i=1; while [ $i -le 100 ]; do echo "line $i" >&2; i=$((i+1)); done"#,
            &[],
        ),
        Path::new("/"),
        AgentProcesses::default(),
        cx,
    );
    let stderr = transport.stderr.clone();
    let mut incoming = transport.incoming;
    while within_five_seconds(cx, incoming.next()).await.is_some() {}
    let read_all = wait_until(cx, || {
        stderr.lock().last().map(String::as_str) == Some("line 100")
    })
    .await;
    assert!(read_all, "stderr was read to the end: {:?}", stderr.lock());
    let kept = stderr.lock().clone();
    assert_eq!(kept.len(), STDERR_LINES_KEPT);
    assert_eq!(kept.first().map(String::as_str), Some("line 61"));
}

#[gpui::test]
async fn a_last_line_without_a_line_end_is_read(cx: &mut TestAppContext) {
    let (connection, _events) = connect_to_script(
        r#"
read -r request
printf '{"jsonrpc":"2.0","id":0,"result":"no line end"}'
"#,
        cx,
    );
    let response: Value = within_five_seconds(cx, connection.request("ping", json!({})))
        .await
        .unwrap();
    assert_eq!(response, json!("no line end"));
}

#[gpui::test]
async fn the_agent_runs_in_its_folder_with_its_environment(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let mut command = shell(
        r#"
read -r request
printf '{"jsonrpc":"2.0","id":0,"result":{"cwd":"%s","value":"%s"}}\n' "$(pwd -P)" "$FLINT_TEST_VALUE"
read -r request
"#,
        &[],
    );
    command
        .environment
        .push(("FLINT_TEST_VALUE".into(), "from the launcher".into()));
    let transport = launch(&command, folder.path(), AgentProcesses::default(), cx);
    let (connection, _events) = AcpConnection::new(transport, &cx.executor());
    let response: Value = within_five_seconds(cx, connection.request("ping", json!({})))
        .await
        .unwrap();
    assert_eq!(
        response,
        json!({
            "cwd": folder.path().canonicalize().unwrap(),
            "value": "from the launcher",
        })
    );
}

#[gpui::test]
async fn a_missing_program_fails_to_start_with_its_name(cx: &mut TestAppContext) {
    let command = AgentCommand {
        program: PathBuf::from("/nonexistent/flint-test-agent"),
        arguments: Vec::new(),
        environment: Vec::new(),
    };
    let error = ProcessLauncher::new(AgentProcesses::default(), None)
        .launch(&command, Path::new("/"), &cx.executor())
        .err()
        .expect("a missing program does not start");
    assert!(
        format!("{error:#}").starts_with("starting /nonexistent/flint-test-agent"),
        "{error:#}"
    );
}

#[gpui::test]
async fn a_deleted_folder_is_named_when_the_agent_cannot_run_there(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("a folder");
    let deleted = folder.path().join("deleted");
    let error = ProcessLauncher::new(AgentProcesses::default(), None)
        .launch(&shell("true", &[]), &deleted, &cx.executor())
        .err()
        .expect("there is no folder to run in");
    let error = format!("{error:#}");
    assert!(
        error.starts_with(&format!("{} is gone", deleted.display())),
        "{error}"
    );
}

#[gpui::test]
async fn dropping_the_agent_stops_what_it_started(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let pid_file = folder.path().join("pids");
    let transport = launch(
        &shell(AGENT_WITH_A_CHILD, &[&pid_file.to_string_lossy()]),
        folder.path(),
        AgentProcesses::default(),
        cx,
    );
    let pids = read_pids(cx, &pid_file).await;
    assert!(pids.iter().all(|pid| is_running(*pid)), "{pids:?}");

    drop(transport);
    assert_stops(cx, pids[0], "the agent").await;
    assert_stops(cx, pids[1], "the program the agent started").await;
}

#[gpui::test]
async fn quitting_stops_the_agents_still_running(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let pid_file = folder.path().join("pids");
    let processes = AgentProcesses::default();
    cx.update(|cx| processes.kill_on_quit(cx));
    let transport = launch(
        &shell(AGENT_WITH_A_CHILD, &[&pid_file.to_string_lossy()]),
        folder.path(),
        processes,
        cx,
    );
    let pids = read_pids(cx, &pid_file).await;

    cx.quit();
    assert_stops(cx, pids[0], "the agent").await;
    assert_stops(cx, pids[1], "the program the agent started").await;
    drop(transport);
}

#[gpui::test]
async fn quitting_saves_a_code_window_within_the_time_it_has(cx: &mut TestAppContext) {
    let app_state = cx.update(|cx| {
        let app_state = workspace::AppState::test(cx);
        cx.set_global(db::AppDatabase::test_new());
        editor::init(cx);
        workspace::init(app_state.clone(), cx);
        app_state
    });
    let project = project::Project::test(app_state.fs.clone(), [], cx).await;
    let window =
        cx.add_window(|window, cx| workspace::MultiWorkspace::test_new(project, window, cx));
    cx.run_until_parked();
    cx.executor().allow_parking();
    cx.executor().set_block_on_ticks(usize::MAX..=usize::MAX);

    let saves = window
        .update(cx, |multi_workspace, window, cx| {
            multi_workspace.flush_pending_serialization(window, cx)
        })
        .expect("the code window is open");
    let saved = cx
        .foreground_executor()
        .block_with_timeout(gpui::SHUTDOWN_TIMEOUT, futures::future::join_all(saves));

    assert!(
        saved.is_ok(),
        "quitting waits for these while the app runs nothing of its own"
    );
}

#[gpui::test]
async fn an_omp_command_that_hangs_is_stopped_after_its_timeout(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let pid_file = folder.path().join("pid");
    let command = AgentCommand {
        program: PathBuf::from("/bin/sh"),
        arguments: Vec::new(),
        environment: Vec::new(),
    };
    let cli = ProcessOmpCli::new(&command, folder.path(), cx.executor());
    let run = cx.executor().spawn(cli.run(vec![
        "-c".into(),
        r#"echo "$$" > "$1.tmp" && mv "$1.tmp" "$1"; exec sleep 1000"#.into(),
        "omp".into(),
        pid_file.to_string_lossy().into_owned(),
    ]));
    let pids = read_pids(cx, &pid_file).await;

    cx.executor().advance_clock(OMP_CLI_TIMEOUT);
    let error = within_five_seconds(cx, run).await.unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "/bin/sh did not finish within 30 seconds"
    );
    assert_stops(cx, pids[0], "omp").await;
}

#[gpui::test]
async fn a_kiro_command_that_hangs_is_stopped_after_its_timeout(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let pid_file = folder.path().join("pid");
    let command = AgentCommand {
        program: PathBuf::from("/bin/sh"),
        arguments: Vec::new(),
        environment: Vec::new(),
    };
    let cli = ProcessKiroCli::new(&command, folder.path(), cx.executor());
    let run = cx.executor().spawn(cli.run(vec![
        "-c".into(),
        r#"echo "$$" > "$1.tmp" && mv "$1.tmp" "$1"; exec sleep 1000"#.into(),
        "kiro-cli".into(),
        pid_file.to_string_lossy().into_owned(),
    ]));
    let pids = read_pids(cx, &pid_file).await;

    cx.executor().advance_clock(CLI_TIMEOUT);
    let error = within_five_seconds(cx, run).await.unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "/bin/sh did not finish within 120 seconds"
    );
    assert_stops(cx, pids[0], "kiro-cli").await;
}

#[test]
fn pipes_are_read_line_by_line_whatever_their_bytes() {
    let bytes = b"plain\r\nnot \xff text\n\nlast without a line end".to_vec();
    let lines = futures::executor::block_on(
        lossy_lines(futures::io::Cursor::new(bytes)).collect::<Vec<_>>(),
    );
    assert_eq!(
        lines,
        ["plain", "not \u{fffd} text", "", "last without a line end"]
    );
}

fn proc_ext_lines(bytes: &[u8]) -> Vec<String> {
    futures::executor::block_on(
        lossy_lines(futures::io::Cursor::new(bytes.to_vec())).collect::<Vec<_>>(),
    )
}

macro_rules! proc_ext_lines_case {
    ($name:ident, $bytes:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(proc_ext_lines($bytes), $expected);
        }
    };
}

proc_ext_lines_case!(proc_ext_lines_empty, b"", Vec::<String>::new());
proc_ext_lines_case!(proc_ext_lines_one_line, b"one\n", vec!["one"]);
proc_ext_lines_case!(proc_ext_lines_no_trailing_newline, b"last", vec!["last"]);
proc_ext_lines_case!(proc_ext_lines_crlf, b"one\r\ntwo\r\n", vec!["one", "two"]);
proc_ext_lines_case!(proc_ext_lines_lone_cr, b"a\rb\n", vec!["a\rb"]);
proc_ext_lines_case!(
    proc_ext_lines_blank_lines,
    b"\n\r\n\na\n",
    vec!["", "", "", "a"]
);
proc_ext_lines_case!(
    proc_ext_lines_utf8_lossy,
    b"\xff\xfe\n\x80\n",
    vec!["\u{fffd}\u{fffd}", "\u{fffd}"]
);
proc_ext_lines_case!(
    proc_ext_lines_unicode,
    "привет 🎉\nмир\n".as_bytes(),
    vec!["привет 🎉", "мир"]
);
proc_ext_lines_case!(
    proc_ext_lines_many,
    b"1\n2\n3\n4\n5\n",
    vec!["1", "2", "3", "4", "5"]
);
