//! The terminal's commands typed into a thread whose Kiro answers with the
//! frames Kiro CLI 3.13.0 sent, and whose `kiro-cli` and files are fakes.

use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use anyhow::{Result, anyhow};
use futures::future::BoxFuture;
use gpui::{Entity, TestAppContext};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{fail_with, fixture, fixtures, notices, replay, requests, send, session_id, start};
use crate::{
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    thread::{
        AgentThread, OptionCategory, OptionChoice, OptionSource, ThreadEntry, ThreadEvent,
        ThreadOption, ThreadStatus,
        kiro::{
            KiroTab,
            commands::{CliOutput, KiroCli},
        },
    },
};

/// The root session of the capture that made tangents.
const ROOT: &str = "sess_85bd6e60-0800-46d2-8acc-e7fd8a9804a2";
const TANGENT: &str = "sess_260e4592-fb1b-4f22-ad31-b75f0be0abd4";

#[derive(Default)]
struct FakeKiroCli {
    runs: Mutex<Vec<Vec<String>>>,
    outputs: Mutex<VecDeque<CliOutput>>,
    files: Mutex<BTreeMap<PathBuf, String>>,
}

impl FakeKiroCli {
    fn answer(&self, success: bool, stdout: Value) {
        self.outputs.lock().push_back(CliOutput {
            success,
            stdout: format!("{stdout}\n"),
            stderr: String::new(),
        });
    }

    fn answer_text(&self, success: bool, stdout: &str, stderr: &str) {
        self.outputs.lock().push_back(CliOutput {
            success,
            stdout: stdout.into(),
            stderr: stderr.into(),
        });
    }

    fn file(&self, path: &str) -> Option<String> {
        self.files.lock().get(Path::new(path)).cloned()
    }

    fn put(&self, path: &str, text: &str) {
        self.files.lock().insert(PathBuf::from(path), text.into());
    }

    fn runs(&self) -> Vec<Vec<String>> {
        self.runs.lock().clone()
    }
}

impl KiroCli for FakeKiroCli {
    fn run(&self, arguments: Vec<String>) -> BoxFuture<'static, Result<CliOutput>> {
        self.runs.lock().push(arguments);
        let output = self
            .outputs
            .lock()
            .pop_front()
            .ok_or_else(|| anyhow!("no output scripted"));
        Box::pin(futures::future::ready(output))
    }

    fn read_file(&self, path: PathBuf) -> BoxFuture<'static, Result<String>> {
        let text = self
            .files
            .lock()
            .get(&path)
            .cloned()
            .ok_or_else(|| anyhow!("reading {}: No such file", path.display()));
        Box::pin(futures::future::ready(text))
    }

    fn write_file(
        &self,
        path: PathBuf,
        text: String,
        create_new: bool,
    ) -> BoxFuture<'static, Result<()>> {
        let mut files = self.files.lock();
        let result = if create_new && files.contains_key(&path) {
            Err(anyhow!("writing {}: File exists", path.display()))
        } else {
            files.insert(path, text);
            Ok(())
        };
        Box::pin(futures::future::ready(result))
    }

    fn remove_file(&self, path: PathBuf) -> BoxFuture<'static, Result<()>> {
        let result = match self.files.lock().remove(&path) {
            Some(_) => Ok(()),
            None => Err(anyhow!("removing {}: No such file", path.display())),
        };
        Box::pin(futures::future::ready(result))
    }

    fn home(&self) -> PathBuf {
        PathBuf::from("/home/dev")
    }
}

fn with_cli(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> Arc<FakeKiroCli> {
    let cli = Arc::new(FakeKiroCli::default());
    thread.update(cx, |thread, _| thread.set_kiro_cli(cli.clone()));
    cli
}

fn last_notice(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> (String, bool) {
    thread.read_with(cx, |thread, _| {
        notices(thread).last().cloned().unwrap_or_default()
    })
}

fn has_notice(thread: &Entity<AgentThread>, text: &str, cx: &mut TestAppContext) -> bool {
    thread.read_with(cx, |thread, _| {
        notices(thread).iter().any(|(notice, _)| notice == text)
    })
}

fn user_messages(thread: &Entity<AgentThread>, cx: &mut TestAppContext) -> Vec<String> {
    thread.read_with(cx, |thread, _| {
        thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::User { text } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    })
}

fn prompts(launcher: &FakeLauncher) -> Vec<String> {
    requests(launcher, "session/prompt")
        .iter()
        .map(|params| {
            params["prompt"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Kiro's answer to a prompt: an id for the message, a reply, the turn's
/// end.
fn answer_prompt(message: &Value, agent: &FakeAgentHandle, turns: &AtomicUsize) {
    let session = message["params"]["sessionId"].as_str().unwrap_or_default();
    let turn = turns.fetch_add(1, Ordering::SeqCst) + 1;
    agent.update(
        session,
        json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
            "kind": "user_message_id_assigned", "userMessageId": format!("message-{turn}"),
        }}}),
    );
    agent.update(
        session,
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "The cache is fine."}}),
    );
    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
}

/// A Kiro that starts `session`, answers prompts and session loads, and
/// lets `script` answer first: it returns whether it did.
fn kiro_in(
    session: &'static str,
    script: impl Fn(&Value, &FakeAgentHandle) -> bool + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    let turns = AtomicUsize::new(0);
    Arc::new(FakeLauncher::new(move |message, agent| {
        if script(message, agent) {
            return;
        }
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE)),
            Some("session/new") => {
                let mut response = fixture(fixtures::SESSION_NEW);
                response["sessionId"] = json!(session);
                agent.respond(id, response);
                replay(agent, fixtures::SESSION_STARTED, session);
            }
            Some("session/prompt") => answer_prompt(message, agent, &turns),
            Some("session/load") if message["params"]["sessionId"] == TANGENT => {
                for frame in fixture(fixtures::TANGENT_REPLAY)
                    .as_array()
                    .cloned()
                    .unwrap()
                {
                    agent.send(frame);
                }
                agent.respond(id, fixture(fixtures::TANGENT_LOAD));
            }
            Some("session/load") => agent.respond(id, json!({})),
            _ => {}
        }
    }))
}

/// The session the other Kiro fixtures start.
const SESSION: &str = "sess_2f990e81-d6d2-440d-8da0-28216a479525";

fn kiro(
    script: impl Fn(&Value, &FakeAgentHandle) -> bool + Send + Sync + 'static,
) -> Arc<FakeLauncher> {
    kiro_in(SESSION, script)
}

/// A Kiro that lists no login, so no session starts.
fn signed_out_kiro() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE_SIGNED_OUT)),
            Some("session/new") => fail_with(agent, id, fixtures::AUTH_REQUIRED),
            _ => {}
        }
    }))
}

fn add_option(thread: &Entity<AgentThread>, option: ThreadOption, cx: &mut TestAppContext) {
    thread.update(cx, |thread, _| {
        thread.options.retain(|existing| existing.id != option.id);
        thread.options.push(option);
    });
}

fn choice(value: &str, name: &str) -> OptionChoice {
    OptionChoice {
        value: value.to_string().into(),
        name: name.to_string().into(),
        description: None,
        group: None,
    }
}

fn models() -> ThreadOption {
    ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: OptionCategory::Model,
        current: "auto".into(),
        choices: vec![
            choice("auto", "Auto"),
            choice("claude-sonnet-4.5", "Claude Sonnet 4.5"),
        ],
        source: OptionSource::LegacyModel,
    }
}

#[gpui::test]
async fn kiros_login_runs_in_flints_terminal(cx: &mut TestAppContext) {
    let signed_in = Arc::new(AtomicBool::new(false));
    let launcher = Arc::new(FakeLauncher::new({
        let signed_in = signed_in.clone();
        move |message, agent| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, fixture(fixtures::INITIALIZE_SIGNED_OUT)),
                Some("session/new") if signed_in.load(Ordering::SeqCst) => {
                    agent.respond(id, fixture(fixtures::SESSION_NEW));
                }
                Some("session/new") => fail_with(agent, id, fixtures::AUTH_REQUIRED),
                Some("authenticate") => agent.fail(id, "Method not found"),
                _ => {}
            }
        }
    }));
    let thread = start(&launcher, cx);
    thread.read_with(cx, |thread, _| {
        assert!(thread.needs_sign_in());
        let login = &thread.features.auth_methods[0];
        assert_eq!(login.id, "kiro-login");
        assert_eq!(login.terminal_command.as_deref(), Some("kiro-cli login"));
    });

    // "I've signed in" before the login finished: the session still needs it.
    thread.update(cx, |thread, cx| thread.sign_in("kiro-login".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert!(thread.session_id().is_none());
        assert!(thread.needs_sign_in(), "{:?}", thread.status);
    });

    signed_in.store(true, Ordering::SeqCst);
    thread.update(cx, |thread, cx| thread.sign_in("kiro-login".into(), cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(session_id().as_str()));
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
    assert!(
        requests(&launcher, "authenticate").is_empty(),
        "Kiro's login runs in the terminal, not through authenticate"
    );
    assert_eq!(requests(&launcher, "session/new").len(), 3);
}

#[gpui::test]
async fn chats_are_saved_and_loaded_with_kiro_cli(cx: &mut TestAppContext) {
    let launcher = kiro(|_, _| false);
    let thread = start(&launcher, cx);
    let cli = with_cli(&thread, cx);

    send(&thread, "/chat save", cx);
    send(&thread, "/chat save --force", cx);
    assert_eq!(
        thread.read_with(cx, |thread, _| notices(thread)),
        [
            ("Usage: /chat save [--force] <path>".to_string(), true),
            ("Usage: /chat save [--force] <path>".to_string(), true),
        ]
    );
    assert!(cli.runs().is_empty());

    cli.answer(
        true,
        json!({"kind": "exportSession", "data": {"path": "/code/app/out.zip"}}),
    );
    send(&thread, "/chat save out", cx);
    assert_eq!(
        cli.runs()[0],
        [
            "chat",
            "_",
            "export-session",
            "--id",
            &session_id(),
            "--cwd",
            "/code/app",
            "--out",
            "/code/app/out",
        ]
    );
    assert_eq!(
        last_notice(&thread, cx),
        ("Saved session to /code/app/out.zip".to_string(), false)
    );

    cli.answer(
        true,
        json!({"kind": "exportSession", "data": {"path": "/home/dev/chat.bak"}}),
    );
    send(&thread, "/chat save -f \"~/chat.bak\"", cx);
    assert_eq!(cli.runs()[1][8..], ["/home/dev/chat.bak", "--force"]);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Saved session to /home/dev/chat.bak (zip archive)"
    );

    cli.answer(
        false,
        json!({"kind": "error", "data": {"message": "output path already exists: /code/app/out"}}),
    );
    send(&thread, "/chat save out", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "output path already exists: /code/app/out".to_string(),
            true
        )
    );

    send(&thread, "/chat load", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Usage: /chat load <path>".to_string(), true)
    );

    cli.answer(
        false,
        json!({"kind": "error", "data": {"message": "failed to read archive: /code/app/missing.zip: No such file or directory (os error 2)"}}),
    );
    send(&thread, "/chat load missing.zip", cx);
    assert!(
        last_notice(&thread, cx)
            .0
            .starts_with("failed to read archive")
    );

    cli.answer(
        true,
        json!({"kind": "importSession", "data": {"path": "/home/dev/.kiro/sessions/2c361d8aa69e8e9d/cli_ce54aac4-642e-4f27-82b9-698414271123"}}),
    );
    cli.answer(
        true,
        json!({"kind": "ensureSession", "data": {"sessionId": "cli_ce54aac4-642e-4f27-82b9-698414271123"}}),
    );
    send(&thread, "/chat load ~/chat.bak", cx);
    let runs = cli.runs();
    assert_eq!(
        runs[runs.len() - 2],
        [
            "chat",
            "_",
            "import-session",
            "--archive",
            "/home/dev/chat.bak",
            "--cwd",
            "/code/app"
        ]
    );
    assert_eq!(
        runs[runs.len() - 1],
        [
            "chat",
            "_",
            "ensure-session",
            "--source-format",
            "auto",
            "--source-session-id",
            "cli_ce54aac4-642e-4f27-82b9-698414271123",
            "--target-format",
            "kas",
            "--cwd",
            "/code/app",
        ]
    );
    assert_eq!(
        requests(&launcher, "session/load")[0]["sessionId"],
        "cli_ce54aac4-642e-4f27-82b9-698414271123"
    );
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.session_id(),
            Some("cli_ce54aac4-642e-4f27-82b9-698414271123")
        );
        assert_eq!(
            notices(thread),
            [("Loaded session from ~/chat.bak".to_string(), false)],
            "the loaded session's transcript replaces the old one"
        );
    });

    cli.answer(true, json!({"kind": "importSession", "data": {"path": ""}}));
    send(&thread, "/chat load odd.zip", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Imported but couldn't derive session id from ".to_string(),
            true
        )
    );

    cli.answer(
        false,
        json!({"kind": "error", "data": {"message": "session not found: sess_nope", "code": "SESSION_NOT_FOUND"}}),
    );
    send(&thread, "/chat sess_nope", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Failed to load session: session not found: sess_nope".to_string(),
            true
        )
    );

    cli.answer_text(false, "", "error: unexpected argument '_' found\n");
    send(&thread, "/chat sess_old", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Failed to load session: error: unexpected argument '_' found"
    );

    send(&thread, "/chat sess_more", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Failed to load session: no output scripted",
        "kiro-cli that cannot run is reported"
    );

    send(&thread, "/chat", cx);
    assert_eq!(
        thread.update(cx, |thread, _| thread.take_requested_kiro_tab()),
        Some(KiroTab::Rewind)
    );
}

#[gpui::test]
async fn chat_new_starts_a_session_and_sends_its_prompt(cx: &mut TestAppContext) {
    let launcher = kiro(|_, _| false);
    let thread = start(&launcher, cx);

    send(&thread, "/chat new fix the build", cx);
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    assert_eq!(prompts(&launcher), ["fix the build"]);
    assert_eq!(user_messages(&thread, cx), ["fix the build"]);
    assert!(has_notice(
        &thread,
        "New conversation started. Use /chat to switch back.",
        cx
    ));

    send(&thread, "/chat new", cx);
    assert_eq!(requests(&launcher, "session/new").len(), 3);
    assert_eq!(prompts(&launcher).len(), 1, "no prompt, no turn");
    assert!(user_messages(&thread, cx).is_empty());
}

#[gpui::test]
async fn chat_new_sends_nothing_when_the_session_fails(cx: &mut TestAppContext) {
    let sessions = AtomicUsize::new(0);
    let launcher = kiro(move |message, agent| {
        let fails =
            method(message) == Some("session/new") && sessions.fetch_add(1, Ordering::SeqCst) > 0;
        if fails {
            fail_with(agent, &message["id"], fixtures::MODELS_UNAVAILABLE);
        }
        fails
    });
    let thread = start(&launcher, cx);
    send(&thread, "/chat new fix the build", cx);
    assert!(prompts(&launcher).is_empty());
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with(
            "Could not start a new conversation: session/new failed: Kiro could not load the available models"
        ),
        "{notice}"
    );
    assert!(is_error);
    assert!(!has_notice(
        &thread,
        "New conversation started. Use /chat to switch back.",
        cx
    ));
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.session_id().map(str::to_string)),
        Some(session_id())
    );
}

#[gpui::test]
async fn commands_without_a_session_say_so(cx: &mut TestAppContext) {
    let launcher = signed_out_kiro();
    let thread = start(&launcher, cx);
    let cli = with_cli(&thread, cx);
    let cases = [
        ("/chat save out.zip", "No active session to save"),
        ("/tangent", "No active session"),
        ("/tangent merge", "No active session"),
        ("/memories", "the session has not started"),
        ("/memories show 1", "the session has not started"),
        (
            "/mcp auth git",
            "Failed to start OAuth for \"git\": the session has not started",
        ),
        (
            "/mcp logout",
            "Sign-out failed: the session has not started",
        ),
        ("/permissions policies", "the session has not started"),
        (
            "/workflow",
            "Failed to list workflow history: the session has not started",
        ),
        ("/jobs output 1", "the session has not started"),
        ("/model fallback", "No model currently selected"),
        ("/session-id", "The session has not started."),
    ];
    for (command, expected) in cases {
        send(&thread, command, cx);
        let (notice, is_error) = last_notice(&thread, cx);
        assert_eq!(notice, expected, "{command}");
        assert!(is_error, "{command}");
    }
    assert!(cli.runs().is_empty());
    assert!(requests(&launcher, "session/list").is_empty());

    // `/chat new` asks Kiro for a session again, which tells why it has none,
    // and sends nothing.
    send(&thread, "/chat new hello", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with(
            "Could not start a new conversation: session/new failed: Authentication required."
        ),
        "{notice}"
    );
    assert!(is_error);
    assert!(requests(&launcher, "session/prompt").is_empty());
}

/// A Kiro whose sessions are the capture's root and its tangent `ddb`, or
/// with `nested`, also `ddb`'s tangent `deeper`; forks after the first fail.
fn tangent_kiro(nested: bool) -> Arc<FakeLauncher> {
    let forks = AtomicUsize::new(0);
    kiro_in(ROOT, move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/list") => {
                let sessions = if nested {
                    fixtures::NESTED_SESSIONS
                } else {
                    fixtures::TANGENT_SESSIONS
                };
                agent.respond(id, fixture(sessions));
                true
            }
            Some("session/fork") if forks.fetch_add(1, Ordering::SeqCst) == 0 => {
                agent.respond(id, fixture(fixtures::TANGENT_FORK));
                true
            }
            Some("session/fork") => {
                fail_with(agent, id, fixtures::FORK_EMPTY);
                true
            }
            _ => false,
        }
    })
}

#[gpui::test]
async fn tangents_are_listed_and_switched_between(cx: &mut TestAppContext) {
    let launcher = tangent_kiro(false);
    let thread = start(&launcher, cx);

    send(&thread, "/tangent ls", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Tangents (switch with /tangent <name>):\nroot [current]\n└─ ddb".to_string(),
            false
        )
    );
    assert_eq!(
        requests(&launcher, "session/list")[0],
        json!({"cwd": "/code/app"})
    );
    send(&thread, "/tangent root", cx);
    assert_eq!(last_notice(&thread, cx).0, "Already on root session");
    send(&thread, "/tangent merge", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Already on the root session — nothing to merge into. Use /tangent merge <name> to target a specific session."
    );
    send(&thread, "/tangent", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Nothing to branch from yet — send a message first, then /tangent"
    );
    assert!(requests(&launcher, "session/fork").is_empty());

    send(&thread, "/tangent DDB", cx);
    assert_eq!(requests(&launcher, "session/load")[0]["sessionId"], TANGENT);
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(TANGENT));
        assert_eq!(thread.title.as_ref(), "ddb");
    });
    assert_eq!(
        user_messages(&thread, cx),
        ["hello there"],
        "the tangent's history shows"
    );
    assert_eq!(
        last_notice(&thread, cx),
        ("Switched to \"ddb\"".to_string(), false)
    );

    send(&thread, "/tangent ls", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Tangents (switch with /tangent <name>):\nroot\n└─ ddb [current]"
    );
    send(&thread, "/tangent ddb", cx);
    assert_eq!(last_notice(&thread, cx).0, "Already on \"ddb\"");
    send(&thread, "/tangent merge ddb", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Cannot merge a session into itself"
    );
    send(&thread, "/tangent merge nobody", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "No session named \"nobody\" to merge into".to_string(),
            true
        )
    );
    send(&thread, "/tangent merge", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Nothing to merge yet — this conversation has no findings of its own",
        "the message it branched with is the root's"
    );

    send(&thread, "/tangent", cx);
    assert_eq!(requests(&launcher, "session/load")[1]["sessionId"], ROOT);
    assert_eq!(last_notice(&thread, cx).0, "Returned to root");
    send(&thread, "/tangent ddb", cx);
    send(&thread, "/tangent root", cx);
    assert_eq!(last_notice(&thread, cx).0, "Returned to root");
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.session_id().map(str::to_string)),
        Some(ROOT.into())
    );
    assert!(prompts(&launcher).is_empty(), "switching sends nothing");
}

#[gpui::test]
async fn tangents_are_created_by_forking(cx: &mut TestAppContext) {
    let launcher = tangent_kiro(false);
    let thread = start(&launcher, cx);
    send(&thread, "hello there", cx);

    send(&thread, "/tangent", cx);
    assert_eq!(
        requests(&launcher, "session/fork"),
        [json!({
            "sessionId": ROOT,
            "cwd": "/code/app",
            "_meta": {"kiro": {"createdReason": "tangent", "title": "tangent-1"}},
        })]
    );
    assert_eq!(requests(&launcher, "session/load")[0]["sessionId"], TANGENT);
    assert_eq!(
        last_notice(&thread, cx),
        ("On tangent \"tangent-1\"".to_string(), false)
    );

    send(&thread, "/tangent root", cx);
    send(&thread, "/tangent spike ✓", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Nothing to branch from yet — send a message first, then /tangent",
        "the root shows no messages of its own yet"
    );
    send(&thread, "hello again", cx);
    send(&thread, "/tangent spike ✓", cx);
    let forks = requests(&launcher, "session/fork");
    assert_eq!(forks[1]["_meta"]["kiro"]["title"], "spike ✓");
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with("Failed to create tangent:")
            && notice.contains("No effective messages to fork from"),
        "{notice}"
    );
    assert!(is_error);
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.session_id().map(str::to_string)),
        Some(ROOT.into())
    );
}

#[gpui::test]
async fn a_tangent_merges_its_findings_into_its_parent(cx: &mut TestAppContext) {
    let launcher = tangent_kiro(true);
    let thread = start(&launcher, cx);
    send(&thread, "/tangent ddb", cx);
    send(&thread, "/tangent ls", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Tangents (switch with /tangent <name>):\nroot\n└─ ddb [current]\n   └─ deeper"
    );
    send(&thread, "check the cache", cx);
    send(&thread, "/tangent merge", cx);

    let summary_request = merge_summary_prompt_for("hello there");
    let sent = prompts(&launcher);
    assert_eq!(sent.len(), 3, "{sent:#?}");
    assert_eq!(sent[0], "check the cache");
    assert_eq!(sent[1], summary_request);
    assert_eq!(
        sent[2],
        "Merged findings from tangent \"ddb\" (branched after: \"hello there\"):\n\nThe cache is fine.\n\nAbsorb these findings into our conversation and continue from here."
    );
    let session_prompts = requests(&launcher, "session/prompt");
    assert_eq!(session_prompts[1]["sessionId"], TANGENT);
    assert_eq!(session_prompts[2]["sessionId"], ROOT);
    assert_eq!(
        user_messages(&thread, cx),
        ["Merging findings from tangent \"ddb\" into this conversation"]
    );
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.session_id().map(str::to_string)),
        Some(ROOT.into())
    );
}

fn merge_summary_prompt_for(branch: &str) -> String {
    crate::thread::kiro::commands::merge_summary_prompt(Some(branch), true)
}

#[gpui::test]
async fn a_merge_whose_summary_fails_stays_in_the_tangent(cx: &mut TestAppContext) {
    let prompts_seen = AtomicUsize::new(0);
    let launcher = kiro_in(ROOT, move |message, agent| {
        if method(message) == Some("session/prompt")
            && prompts_seen.fetch_add(1, Ordering::SeqCst) == 1
        {
            fail_with(agent, &message["id"], fixtures::MODELS_UNAVAILABLE);
            return true;
        }
        if method(message) == Some("session/list") {
            agent.respond(&message["id"], fixture(fixtures::TANGENT_SESSIONS));
            return true;
        }
        false
    });
    let thread = start(&launcher, cx);
    send(&thread, "/tangent ddb", cx);
    send(&thread, "check the cache", cx);
    send(&thread, "/tangent merge root", cx);
    assert!(has_notice(
        &thread,
        "Merge cancelled — could not summarize this conversation",
        cx
    ));
    assert_eq!(prompts(&launcher).len(), 2);
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.session_id().map(str::to_string)),
        Some(TANGENT.into())
    );
}

#[gpui::test]
async fn spawn_asks_the_window_for_a_session_beside_this_one(cx: &mut TestAppContext) {
    let launcher = kiro(|_, _| false);
    let thread = start(&launcher, cx);
    let spawned = Arc::new(Mutex::new(Vec::new()));
    let _subscription = cx.update(|cx| {
        cx.subscribe(&thread, {
            let spawned = spawned.clone();
            move |_, event: &ThreadEvent, _| {
                if let ThreadEvent::SpawnSession { prompt, title } = event {
                    spawned
                        .lock()
                        .push((prompt.clone(), title.as_ref().map(ToString::to_string)));
                }
            }
        })
    });

    send(&thread, "/spawn", cx);
    send(&thread, "/spawn --name reviewer", cx);
    assert!(spawned.lock().is_empty());
    assert_eq!(
        last_notice(&thread, cx),
        ("Task description is required".to_string(), true)
    );

    send(&thread, "/spawn review the diff --name reviewer", cx);
    send(
        &thread,
        "/spawn write the release notes for the new tangent and checkpoint commands",
        cx,
    );
    assert_eq!(
        *spawned.lock(),
        [
            ("review the diff".to_string(), Some("reviewer".to_string())),
            (
                "write the release notes for the new tangent and checkpoint commands".to_string(),
                None
            ),
        ]
    );
    thread.read_with(cx, |thread, _| {
        let notices = notices(thread);
        assert_eq!(
            notices[notices.len() - 2].0,
            "Spawned reviewer: review the diff"
        );
        assert_eq!(
            notices[notices.len() - 1].0,
            "Spawned a new session: write the release notes for the new tang…"
        );
    });
    assert!(
        prompts(&launcher).is_empty(),
        "the task runs in the new session"
    );
}

/// A Kiro whose turns write files: the first creates `a.txt`, the second
/// edits it and creates `b.txt`; later turns change nothing.
fn editing_kiro() -> Arc<FakeLauncher> {
    let turns = AtomicUsize::new(0);
    kiro(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("session/prompt") => {
                let session = message["params"]["sessionId"].as_str().unwrap_or_default();
                let turn = turns.fetch_add(1, Ordering::SeqCst) + 1;
                agent.update(
                    session,
                    json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
                        "kind": "user_message_id_assigned", "userMessageId": format!("message-{turn}"),
                    }}}),
                );
                let tools = match turn {
                    1 => vec![("t1", "Write a.txt", "/code/app/a.txt", Value::Null, "one\n")],
                    2 => vec![
                        (
                            "t2",
                            "Edit a.txt",
                            "/code/app/a.txt",
                            json!("one\n"),
                            "two\n",
                        ),
                        ("t3", "Write b.txt", "/code/app/b.txt", Value::Null, "bee\n"),
                    ],
                    _ => Vec::new(),
                };
                for (tool, title, path, old_text, new_text) in tools {
                    agent.update(
                        session,
                        json!({"sessionUpdate": "tool_call", "toolCallId": tool, "title": title,
                            "kind": "edit", "status": "completed", "content": [
                                {"type": "diff", "path": path, "oldText": old_text, "newText": new_text},
                            ]}),
                    );
                }
                agent.respond(id, json!({"stopReason": "end_turn"}));
                true
            }
            Some("session/fork") => {
                agent.respond(id, fixture(fixtures::FORK));
                true
            }
            _ => false,
        }
    })
}

async fn edited_thread(
    cx: &mut TestAppContext,
) -> (Arc<FakeLauncher>, Entity<AgentThread>, Arc<FakeKiroCli>) {
    let launcher = editing_kiro();
    let thread = start(&launcher, cx);
    let cli = with_cli(&thread, cx);
    send(&thread, "make a", cx);
    send(&thread, "edit a", cx);
    cli.put("/code/app/a.txt", "two\n");
    cli.put("/code/app/b.txt", "bee\n");
    (launcher, thread, cli)
}

#[gpui::test]
async fn checkpoints_list_each_turns_files(cx: &mut TestAppContext) {
    let (_launcher, thread, _cli) = edited_thread(cx).await;
    send(&thread, "/checkpoint", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Checkpoints:\n[2] edit a — 2 files (+2 −1)\n[1] make a — 1 file (+1 −0)".to_string(),
            false
        )
    );
    send(&thread, "/checkpoint expand 1", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "[1.1] Write a.txt: /code/app/a.txt (+1 −0)"
    );
    send(&thread, "/checkpoint diff 1", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Changes between [1] and [2]:\n/code/app/a.txt (+1 −1)\n/code/app/b.txt (+1 −0)"
    );
    send(&thread, "/checkpoint init", cx);
    assert!(!last_notice(&thread, cx).1);
    for (command, usage) in [
        ("/checkpoint expand", "Usage: /checkpoint expand <tag>"),
        (
            "/checkpoint diff 7",
            "Usage: /checkpoint diff <tag1> [tag2|HEAD]",
        ),
        (
            "/checkpoint restore",
            "Usage: /checkpoint restore <tag> [--hard]",
        ),
        (
            "/checkpoint restore 3",
            "Usage: /checkpoint restore <tag> [--hard]",
        ),
        (
            "/checkpoint frob",
            "Unknown /checkpoint subcommand: frob. Use init, list, expand, diff, restore or clean.",
        ),
    ] {
        send(&thread, command, cx);
        assert_eq!(
            last_notice(&thread, cx),
            (usage.to_string(), true),
            "{command}"
        );
    }

    send(&thread, "/checkpoint clean", cx);
    send(&thread, "/checkpoint list", cx);
    assert_eq!(last_notice(&thread, cx).0, "No checkpoints yet.");
    send(&thread, "again", cx);
    send(&thread, "/checkpoint list", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Checkpoints:\n[1] again — no file changes",
        "turns after a clean count from one"
    );
}

#[gpui::test]
async fn restoring_a_checkpoint_puts_files_back_and_forks_there(cx: &mut TestAppContext) {
    let (launcher, thread, cli) = edited_thread(cx).await;
    send(&thread, "/checkpoint restore 1 --hard", cx);
    assert_eq!(cli.file("/code/app/a.txt").as_deref(), Some("one\n"));
    assert_eq!(
        cli.file("/code/app/b.txt"),
        None,
        "--hard removes the files later turns made"
    );
    assert_eq!(
        requests(&launcher, "session/fork")[0]["_meta"],
        json!({"kiro": {"messageId": "message-1", "createdReason": "rewind"}})
    );
    let fork = fixture(fixtures::FORK)["sessionId"]
        .as_str()
        .unwrap()
        .to_string();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(fork.as_str()));
        assert_eq!(
            notices(thread),
            [(
                "Restored checkpoint [1]: 2 files put back".to_string(),
                false
            )]
        );
    });
}

#[gpui::test]
async fn restoring_the_first_checkpoint_starts_over(cx: &mut TestAppContext) {
    let (launcher, thread, cli) = edited_thread(cx).await;
    cli.put("/code/app/a.txt", "two\nedited by hand\n");
    send(&thread, "/checkpoint restore 0", cx);
    assert_eq!(
        cli.file("/code/app/a.txt").as_deref(),
        Some("one\nedited by hand\n"),
        "the turn's edit is undone where it is"
    );
    assert_eq!(
        cli.file("/code/app/b.txt").as_deref(),
        Some("bee\n"),
        "a soft restore keeps new files"
    );
    assert!(requests(&launcher, "session/fork").is_empty());
    assert_eq!(requests(&launcher, "session/new").len(), 2);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Restored checkpoint [0]: 1 file put back".to_string(),
            false
        )
    );
}

#[gpui::test]
async fn files_changed_since_a_checkpoint_are_left_alone(cx: &mut TestAppContext) {
    let (_launcher, thread, cli) = edited_thread(cx).await;
    cli.put("/code/app/a.txt", "rewritten\n");
    cli.files.lock().remove(Path::new("/code/app/b.txt"));
    send(&thread, "/checkpoint restore 1 --hard", cx);
    assert_eq!(cli.file("/code/app/a.txt").as_deref(), Some("rewritten\n"));
    assert_eq!(
        last_notice(&thread, cx).0,
        "Restored checkpoint [1]: 1 file put back; not restored: /code/app/a.txt: it changed since"
    );
}

#[gpui::test]
async fn mcp_sign_ins_go_through_kiros_methods(cx: &mut TestAppContext) {
    let launcher = kiro(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("_kiro/mcp/resetServer")
                if message["params"]["serverName"] == "no-such-server" =>
            {
                fail_with(agent, id, fixtures::MCP_UNDECLARED);
                true
            }
            Some("_kiro/mcp/resetServer") => {
                agent.respond(id, fixture(fixtures::MCP_RESET));
                true
            }
            Some("_kiro/mcp/identityProvider/signOut") => {
                agent.respond(id, fixture(fixtures::SIGN_OUT));
                true
            }
            _ => false,
        }
    });
    let thread = start(&launcher, cx);

    for (command, usage) in [
        ("/mcp auth", "Usage: /mcp auth <server>"),
        ("/mcp cancel-auth", "Usage: /mcp cancel-auth <server>"),
        (
            "/mcp restart git",
            "Unknown /mcp subcommand: restart. Use list, auth <server>, cancel-auth <server> or logout [server].",
        ),
    ] {
        send(&thread, command, cx);
        assert_eq!(
            last_notice(&thread, cx),
            (usage.to_string(), true),
            "{command}"
        );
    }
    assert!(requests(&launcher, "_kiro/mcp/resetServer").is_empty());

    send(&thread, "/mcp auth broken-server", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Starting OAuth for \"broken-server\"".to_string(), false)
    );
    send(&thread, "/mcp auth no-such-server", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with("Failed to start OAuth for \"no-such-server\": _kiro/mcp/resetServer failed: Invalid params: MCP server \"no-such-server\" is not declared"),
        "{notice}"
    );
    assert!(is_error);

    thread.update(cx, |thread, _| {
        thread
            .kiro
            .as_mut()
            .unwrap()
            .external_urls
            .push(crate::thread::kiro::ExternalUrl {
                url: "https://idp.example/authorize".into(),
                server: Some("broken-server".into()),
            });
    });
    send(&thread, "/mcp cancel-auth broken-server", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Cancelled the sign-in for \"broken-server\"".to_string(),
            false
        )
    );
    assert!(thread.read_with(cx, |thread, _| {
        thread.kiro().unwrap().external_urls.is_empty()
    }));

    send(&thread, "/mcp logout", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Signed out of the organization sign-in"
    );
    send(&thread, "/mcp logout broken-server", cx);
    assert_eq!(
        requests(&launcher, "_kiro/mcp/identityProvider/signOut"),
        [json!({}), json!({})],
        "signing out is not a session's"
    );
    assert_eq!(
        requests(&launcher, "_kiro/mcp/resetServer"),
        [
            json!({"sessionId": session_id(), "serverName": "broken-server", "startOAuth": true}),
            json!({"sessionId": session_id(), "serverName": "no-such-server", "startOAuth": true}),
            json!({"sessionId": session_id(), "serverName": "broken-server", "startOAuth": false}),
            json!({"sessionId": session_id(), "serverName": "broken-server", "startOAuth": false}),
        ]
    );

    send(&thread, "/mcp", cx);
    assert_eq!(
        thread.update(cx, |thread, _| thread.take_requested_kiro_tab()),
        Some(KiroTab::Mcp)
    );
    send(&thread, "/mcp list", cx);
    assert!(
        last_notice(&thread, cx).0.ends_with("configured server")
            || last_notice(&thread, cx).0.ends_with("configured servers")
    );
}

#[gpui::test]
async fn clear_starts_kiros_next_session_on_the_same_model_and_effort(cx: &mut TestAppContext) {
    let launcher = kiro(|_, _| false);
    let thread = start(&launcher, cx);
    add_option(&thread, models(), cx);
    add_option(
        &thread,
        ThreadOption {
            id: "effortLevel".into(),
            name: "Effort".into(),
            category: OptionCategory::Thinking,
            current: "medium".into(),
            choices: vec![choice("medium", "Medium"), choice("high", "High")],
            source: OptionSource::ConfigOption,
        },
        cx,
    );
    send(&thread, "/model claude-sonnet-4.5", cx);
    send(&thread, "/effort high", cx);
    send(&thread, "/clear", cx);

    let new_sessions = requests(&launcher, "session/new");
    assert_eq!(new_sessions.len(), 2);
    assert_eq!(
        new_sessions[1]["_meta"],
        json!({"kiro": {
            "modeId": "reviewer",
            "modelId": "claude-sonnet-4.5",
            "effortLevel": "high",
        }})
    );
}

#[gpui::test]
async fn the_models_fallback_and_default_are_kiros_settings(cx: &mut TestAppContext) {
    let sets = AtomicUsize::new(0);
    let launcher = kiro(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("_kiro/configuration/set") if sets.fetch_add(1, Ordering::SeqCst) == 0 => {
                fail_with(agent, id, fixtures::CONFIGURATION_REFUSED);
                true
            }
            Some("_kiro/configuration/set") => {
                agent.respond(id, json!({}));
                true
            }
            Some("_kiro/configuration/getState") => {
                agent.respond(id, fixture(fixtures::CONFIGURATION_STATE));
                true
            }
            _ => false,
        }
    });
    let thread = start(&launcher, cx);
    let cli = with_cli(&thread, cx);

    send(&thread, "/model fallback claude-sonnet-4.5", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("No model currently selected".to_string(), true)
    );
    send(&thread, "/model set-current-as-default", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Select a model to save as the default".to_string(), true)
    );

    add_option(&thread, models(), cx);
    for (command, error) in [
        (
            "/model fallback a b",
            "A model has one fallback. Set it with /model fallback <model-id>.",
        ),
        (
            "/model fallback nope",
            "Unknown model: nope. Run /model to browse available models.",
        ),
        ("/model fallback auto", "A model cannot fall back to itself"),
    ] {
        send(&thread, command, cx);
        assert_eq!(
            last_notice(&thread, cx),
            (error.to_string(), true),
            "{command}"
        );
    }
    assert!(requests(&launcher, "_kiro/configuration/set").is_empty());

    send(&thread, "/model fallback claude-sonnet-4.5", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with(
            "Could not change the fallback: _kiro/configuration/set failed: The setting cannot be written now"
        ),
        "{notice}"
    );
    assert!(is_error);
    send(&thread, "/model fallback clear", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Fallback for Auto cleared.".to_string(), false)
    );
    assert_eq!(
        requests(&launcher, "_kiro/configuration/set"),
        [
            json!({"krn": "krn:::setting/modelFallback/auto", "value": ["claude-sonnet-4.5"], "layer": "user-synced"}),
            json!({"krn": "krn:::setting/modelFallback/auto", "value": [], "layer": "user-synced"}),
        ]
    );
    send(&thread, "/model fallback", cx);
    assert_eq!(
        requests(&launcher, "_kiro/configuration/getState"),
        [json!({"observer": "session", "sessionId": session_id()})]
    );
    assert_eq!(last_notice(&thread, cx).0, "Fallback for Auto is not set.");

    cli.answer_text(true, "", "");
    send(&thread, "/model set-current-as-default", cx);
    assert_eq!(cli.runs()[0], ["settings", "chat.defaultModel", "auto"]);
    assert_eq!(
        last_notice(&thread, cx),
        ("Saved Auto as default model".to_string(), false)
    );
    cli.put(
        "/code/app/.kiro/settings/cli.json",
        r#"{"chat.defaultModel": "claude-sonnet-4.5"}"#,
    );
    cli.answer_text(true, "", "");
    send(&thread, "/model set-current-as-default", cx);
    assert!(
        last_notice(&thread, cx)
            .0
            .contains("this workspace pins chat.defaultModel")
    );
    cli.answer_text(false, "", "error: settings are read-only\n");
    send(&thread, "/model set-current-as-default", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Failed to save Auto as default model: error: settings are read-only".to_string(),
            true
        )
    );

    send(&thread, "/model Claude Sonnet 4.5", cx);
    assert_eq!(
        requests(&launcher, "session/set_model").len(),
        1,
        "a model name still switches"
    );
}

#[gpui::test]
async fn agents_are_created_and_edited_as_files(cx: &mut TestAppContext) {
    let launcher = kiro(|_, _| false);
    let thread = start(&launcher, cx);
    let cli = with_cli(&thread, cx);

    send(&thread, "/agent create", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Agent name is required. Usage: /agent create <name> [--from <agent>] [--directory <path>]".to_string(),
            true
        )
    );
    send(&thread, "/agent create helper", cx);
    let created = cli.file("/home/dev/.kiro/agents/helper.json").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&created).unwrap(),
        json!({"name": "helper", "description": "", "prompt": "", "tools": []})
    );
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Agent 'helper' created at /home/dev/.kiro/agents/helper.json".to_string(),
            false
        )
    );
    assert_eq!(
        thread.update(cx, |thread, _| thread.take_requested_kiro_files()),
        [PathBuf::from("/home/dev/.kiro/agents/helper.json")],
        "the new agent opens in the editor"
    );
    send(&thread, "/agent create helper", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "File already exists at /home/dev/.kiro/agents/helper.json. Aborting".to_string(),
            true
        )
    );

    cli.put(
        "/home/dev/.kiro/agents/writer.md",
        "---\nname: writer\nmodel: auto\n---\nWrite well.",
    );
    send(
        &thread,
        "/agent create scribe --from writer --directory workspace",
        cx,
    );
    assert_eq!(
        cli.file("/code/app/.kiro/agents/scribe.md").as_deref(),
        Some("---\nname: scribe\nmodel: auto\n---\nWrite well.")
    );
    send(&thread, "/agent create copy --from nobody", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("No agent with name 'nobody' found".to_string(), true)
    );
    cli.put("/home/dev/.kiro/agents/broken.json", "[]");
    send(&thread, "/agent create fixed --from broken -d ./agents", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with("Failed to read agent 'broken': Agent config at"),
        "{notice}"
    );
    assert!(is_error);
    assert_eq!(cli.file("/code/app/agents/fixed.json"), None);

    send(&thread, "/agent edit helper", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Opened agent 'helper' at /home/dev/.kiro/agents/helper.json"
    );
    send(&thread, "/agent edit ghost", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Agent 'ghost' not found".to_string(), true)
    );
    send(&thread, "/agent edit", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Agent 'reviewer' has no config file on disk".to_string(),
            true
        ),
        "without a name it edits the current agent"
    );
    send(&thread, "/agent edit vibe", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Cannot edit built-in agent 'vibe'. Create a new agent with '/agent create'"
                .to_string(),
            true
        )
    );

    send(&thread, "/agent swap", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Usage: /agent swap <name>".to_string(), true)
    );
    send(&thread, "/agent swap plan", cx);
    assert_eq!(
        requests(&launcher, "session/set_config_option"),
        [json!({"sessionId": session_id(), "configId": "mode", "value": "plan"})]
    );
    send(&thread, "/agent set-default", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Usage: /agent set-default <name>".to_string(), true)
    );
    cli.answer_text(true, "Set default agent to helper\n", "");
    send(&thread, "/agent set-default helper", cx);
    assert_eq!(cli.runs()[0], ["agent", "set-default", "helper"]);
    assert_eq!(
        last_notice(&thread, cx),
        ("Set default agent to helper".to_string(), false)
    );
    cli.answer_text(false, "", "error: no agent named 'ghost'\n");
    send(&thread, "/agent set-default ghost", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("error: no agent named 'ghost'".to_string(), true)
    );
    send(&thread, "/agent nobody", cx);
    assert!(
        last_notice(&thread, cx)
            .0
            .starts_with("Unknown mode: nobody")
    );
}

#[gpui::test]
async fn permission_policies_turn_kiros_presets_on_and_off(cx: &mut TestAppContext) {
    let adds = AtomicUsize::new(0);
    let launcher = kiro(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("_kiro/permissions/presets/stores") => {
                agent.respond(id, fixture(fixtures::PRESET_STORES));
                true
            }
            Some("_kiro/permissions/presets/add")
                if message["params"]["presetId"] == "no-such-preset" =>
            {
                fail_with(agent, id, fixtures::PRESET_UNKNOWN);
                true
            }
            Some("_kiro/permissions/presets/add") => {
                let answer = if adds.fetch_add(1, Ordering::SeqCst) == 0 {
                    fixtures::PRESET_ADDED
                } else {
                    fixtures::PRESET_UNCHANGED
                };
                agent.respond(id, fixture(answer));
                true
            }
            Some("_kiro/permissions/presets/remove") => {
                agent.respond(id, fixture(fixtures::PRESET_REMOVED));
                true
            }
            _ => false,
        }
    });
    let thread = start(&launcher, cx);

    send(&thread, "/permissions policies", cx);
    assert!(
        last_notice(&thread, cx)
            .0
            .starts_with("Kiro asks for approval in this workspace.")
    );
    assert_eq!(
        requests(&launcher, "_kiro/permissions/presets/stores"),
        [json!({"workspaceRoots": ["/code/app"]})]
    );
    send(&thread, "/permissions policies approve-for-me", cx);
    let file = " (/home/dev/.kiro/workspace-roots/2c361d8aa69e8e9d/permissions.yaml)";
    assert_eq!(
        last_notice(&thread, cx),
        (
            format!("Permission policy changed to approve for me{file}"),
            false
        )
    );
    send(&thread, "/permissions policies Approve-For-Me", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        format!("Approve for me is already on{file}")
    );
    send(&thread, "/permissions policies ask-for-approval", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        format!("Permission policy changed to ask for approval{file}")
    );
    assert_eq!(
        requests(&launcher, "_kiro/permissions/presets/remove"),
        [json!({"scope": "workspace", "workspaceRoot": "/code/app", "presetId": "approve-for-me"})],
        "presets belong to the workspace, not the session"
    );
    send(&thread, "/permissions policies maybe", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Unknown policy: maybe".to_string(), true)
    );

    send(&thread, "/permissions add", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Usage: /permissions add <preset> [--user]".to_string(),
            true
        )
    );
    send(&thread, "/permissions add no-such-preset --user", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.contains("Unknown policy preset 'no-such-preset'"),
        "{notice}"
    );
    assert!(is_error);
    assert_eq!(
        requests(&launcher, "_kiro/permissions/presets/add")
            .last()
            .unwrap()["scope"],
        "user"
    );
    send(&thread, "/permissions remove read-workspace", cx);
    assert!(
        last_notice(&thread, cx)
            .0
            .starts_with("Turned off the read-workspace preset for the workspace")
    );
    send(&thread, "/permissions reset", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Unknown /permissions option: reset".to_string(), true)
    );
}

#[gpui::test]
async fn powers_are_installed_with_kiro_cli(cx: &mut TestAppContext) {
    let launcher = kiro(|_, _| false);
    let thread = start(&launcher, cx);
    let cli = with_cli(&thread, cx);

    send(&thread, "/powers install", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Usage: /powers install <name|path>".to_string(), true)
    );
    send(&thread, "/powers uninstall", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Usage: /powers uninstall <name>".to_string(), true)
    );
    send(&thread, "/powers list", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Unknown /powers subcommand: list. Use install or uninstall.".to_string(),
            true
        )
    );
    assert!(cli.runs().is_empty());

    cli.answer_text(true, "Installed power figma\n", "");
    send(&thread, "/powers install ./powers/figma", cx);
    assert_eq!(
        cli.runs()[0],
        ["powers", "install", "/code/app/./powers/figma"]
    );
    assert_eq!(
        last_notice(&thread, cx),
        ("Installed power figma".to_string(), false)
    );
    assert_eq!(
        requests(&launcher, "_kiro/powers/refresh"),
        [json!({})],
        "Kiro reloads its powers"
    );

    cli.answer_text(true, "", "");
    send(&thread, "/powers uninstall figma", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Ran kiro-cli powers uninstall figma"
    );
    cli.answer_text(false, "", "error: power 'figma' is not installed\n");
    send(&thread, "/powers uninstall figma", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("error: power 'figma' is not installed".to_string(), true)
    );
    assert_eq!(requests(&launcher, "_kiro/powers/refresh").len(), 2);

    send(&thread, "/powers", cx);
    assert_eq!(
        thread.update(cx, |thread, _| thread.take_requested_kiro_tab()),
        Some(KiroTab::Tools)
    );
}

#[gpui::test]
async fn memories_are_listed_added_edited_and_moved(cx: &mut TestAppContext) {
    let lists = AtomicUsize::new(0);
    let creates = AtomicUsize::new(0);
    let exports = AtomicUsize::new(0);
    let launcher = kiro(move |message, agent| {
        let id = &message["id"];
        let answer = match method(message) {
            Some("_kiro/memory/list") if lists.fetch_add(1, Ordering::SeqCst) == 0 => {
                Ok(fixtures::MEMORIES_EMPTY)
            }
            Some("_kiro/memory/create") if creates.fetch_add(1, Ordering::SeqCst) > 0 => {
                Err(fixtures::MEMORY_BAD_TYPE)
            }
            Some("_kiro/memory/export") if exports.fetch_add(1, Ordering::SeqCst) > 0 => {
                Ok(fixtures::MEMORY_EXPORT_EMPTY)
            }
            Some("_kiro/memory/list") => Ok(fixtures::MEMORIES),
            Some("_kiro/memory/get") => Err(fixtures::MEMORY_MISSING),
            Some("_kiro/memory/delete") => Err(fixtures::MEMORY_DELETE_MISSING),
            Some("_kiro/memory/update") => Err(fixtures::MEMORY_UPDATE_MISSING),
            Some("_kiro/memory/create") => Ok(fixtures::MEMORY_CREATED),
            Some("_kiro/memory/export") => Ok(fixtures::MEMORY_EXPORT),
            Some("_kiro/memory/import") => Ok(fixtures::MEMORY_IMPORT_FAILED),
            _ => return false,
        };
        match answer {
            Ok(result) => agent.respond(id, fixture(result)),
            Err(error) => fail_with(agent, id, error),
        }
        true
    });
    let thread = start(&launcher, cx);
    let cli = with_cli(&thread, cx);

    send(&thread, "/memories", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("No memories yet.".to_string(), false)
    );
    send(&thread, "/memories list", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "• tabs — Prefers tabs · 01a29040-de1e-7771-a5cb-846296b0cc09"
    );

    for (command, usage) in [
        ("/memories show", "Usage: /memories show <id>"),
        ("/memories delete", "Usage: /memories delete <id>"),
        ("/memories import", "Usage: /memories import <file>"),
        ("/memories export", "Usage: /memories export <file>"),
        ("/memories add", "Usage: /memories add <title>: <content>"),
        (
            "/memories add no colon",
            "Usage: /memories add <title>: <content>",
        ),
        (
            "/memories add : content only",
            "Usage: /memories add <title>: <content>",
        ),
        ("/memories edit", "Usage: /memories edit <id> <content>"),
        (
            "/memories edit only-id",
            "Usage: /memories edit <id> <content>",
        ),
        (
            "/memories forget x",
            "Unknown /memories subcommand: forget. Use list, show, add, edit, delete, import or export.",
        ),
    ] {
        send(&thread, command, cx);
        assert_eq!(
            last_notice(&thread, cx),
            (usage.to_string(), true),
            "{command}"
        );
    }

    for (command, missing) in [
        ("/memories show nope", "no memory with id \"nope\" to get."),
        (
            "/memories delete nope",
            "no memory with id \"nope\" to delete.",
        ),
        (
            "/memories edit $mid Use tabs, width 4.",
            "no memory with id \"$mid\" to update.",
        ),
    ] {
        send(&thread, command, cx);
        let (notice, is_error) = last_notice(&thread, cx);
        assert!(notice.contains(missing), "{command}: {notice}");
        assert!(is_error);
    }

    send(&thread, "/memories add tabs: Use tabs for indentation.", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Saved memory \"tabs\"".to_string(), false)
    );
    assert_eq!(
        requests(&launcher, "_kiro/memory/create"),
        [json!({
            "sessionId": session_id(),
            "memoryType": "USER_PREFERENCE",
            "scopes": ["Global"],
            "title": "tabs",
            "summary": "Use tabs for indentation.",
            "content": "Use tabs for indentation.",
        })]
    );

    send(&thread, "/memories export ~/memories.jsonl", cx);
    let exported = cli.file("/home/dev/memories.jsonl").unwrap();
    assert!(exported.contains("\"title\":\"tabs\""), "{exported}");
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Exported 1 memory to /home/dev/memories.jsonl".to_string(),
            false
        )
    );

    send(&thread, "/memories add again: Use tabs.", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.contains("memoryType must be one of USER_PREFERENCE, SEMANTIC"),
        "{notice}"
    );
    assert!(is_error);
    send(&thread, "/memories export empty.jsonl", cx);
    assert_eq!(cli.file("/code/app/empty.jsonl").as_deref(), Some(""));
    assert_eq!(
        last_notice(&thread, cx).0,
        "Exported 0 memories to /code/app/empty.jsonl"
    );

    cli.put("/code/app/notes.md", "- prefer tabs");
    send(&thread, "/memories import notes.md", cx);
    assert_eq!(
        requests(&launcher, "_kiro/memory/import"),
        [json!({"sessionId": session_id(), "content": "- prefer tabs"})]
    );
    assert_eq!(
        last_notice(&thread, cx).0,
        "Imported 0 of 1 lines (0 duplicates, 0 skipped, 1 failed)\nline 1: line is not valid JSON"
    );
    send(&thread, "/memories import missing.md", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "reading /code/app/missing.md: No such file".to_string(),
            true
        )
    );
}

#[gpui::test]
async fn workflows_run_through_kiros_methods(cx: &mut TestAppContext) {
    let lists = AtomicUsize::new(0);
    let runs = AtomicUsize::new(0);
    let launcher = kiro(move |message, agent| {
        let id = &message["id"];
        let answer = match method(message) {
            Some("_kiro/workflow/new") if runs.fetch_add(1, Ordering::SeqCst) > 0 => {
                Err(fixtures::WORKFLOW_BAD_SHAPE)
            }
            Some("_kiro/workflow/list") => Ok(match lists.fetch_add(1, Ordering::SeqCst) {
                0 => fixtures::WORKFLOWS_EMPTY,
                1 => fixtures::WORKFLOWS,
                _ => fixtures::WORKFLOWS_ABORTED,
            }),
            Some("_kiro/workflow/listRecipes") => Ok(fixtures::RECIPES),
            Some("_kiro/workflow/new") => Ok(fixtures::WORKFLOW_NEW),
            Some("_kiro/workflow/invoke") => Ok(fixtures::MCP_RESET),
            Some("_kiro/workflow/inspect") if message["params"]["workflowId"] == "nope" => {
                Err(fixtures::WORKFLOW_UNKNOWN)
            }
            Some("_kiro/workflow/inspect") => Ok(fixtures::WORKFLOW_INSPECT),
            Some("_kiro/workflow/cancel") => Ok(fixtures::WORKFLOW_CANCELLED),
            Some("_kiro/workflow/retry") => {
                agent.respond(id, json!({"workflowId": "wf_b5198a9c68af9fb7", "status": "running", "retriedNodeIds": ["investigate"]}));
                return true;
            }
            _ => return false,
        };
        match answer {
            Ok(result) => agent.respond(id, fixture(result)),
            Err(error) => fail_with(agent, id, error),
        }
        true
    });
    let thread = start(&launcher, cx);

    send(&thread, "/workflow", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "No workflows in this session yet. Start one with /workflow run.".to_string(),
            false
        )
    );
    assert_eq!(
        requests(&launcher, "_kiro/workflow/list"),
        [json!({"workspacePaths": ["/code/app"], "sessionId": session_id()})]
    );
    send(&thread, "/workflow run", cx);
    let (recipes, _) = last_notice(&thread, cx);
    assert!(recipes.starts_with("Workflow recipes (run one with /workflow run <recipe>):\n"));
    assert!(
        recipes.contains("investigate --brief … --report_path …"),
        "{recipes}"
    );
    send(&thread, "/workflow run nope", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Failed to run workflow nope: No workflow recipe named \"nope\" was found.".to_string(),
            true
        )
    );
    send(
        &thread,
        "/workflow run investigate --brief look --report_path r.md",
        cx,
    );
    assert_eq!(
        requests(&launcher, "_kiro/workflow/new"),
        [json!({
            "workflowPath": "bundled://investigate",
            "inputs": {"brief": "look", "report_path": "r.md"},
            "parentSessionId": session_id(),
        })],
        "workflows belong to no session id of their own"
    );
    assert_eq!(
        requests(&launcher, "_kiro/workflow/invoke"),
        [json!({"workflowId": "wf_b5198a9c68af9fb7"})]
    );
    assert_eq!(
        last_notice(&thread, cx).0,
        "Started workflow investigate (wf_b5198a9c68af9fb7)"
    );

    send(&thread, "/workflow run goal ship it", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with("Failed to run workflow goal:")
            && notice.contains("Invalid workflow shape"),
        "{notice}"
    );
    assert!(is_error);
    assert_eq!(
        requests(&launcher, "_kiro/workflow/new")[1]["inputs"],
        json!({"prompt": "ship it"})
    );
    assert_eq!(requests(&launcher, "_kiro/workflow/invoke").len(), 1);

    send(&thread, "/workflow list", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Workflows:\ninvestigate — running (0/1 steps) · wf_b5198a9c68af9fb7"
    );
    send(&thread, "/workflow status wf_b5198a9c68af9fb7", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Workflow \"investigate\" is running."
    );
    send(&thread, "/workflow status nope", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.starts_with("Failed to inspect workflow:")
            && notice.contains("Workflow 'nope' is not registered"),
        "{notice}"
    );
    assert!(is_error);
    send(&thread, "/workflow cancel wf_b5198a9c68af9fb7", cx);
    assert_eq!(last_notice(&thread, cx).0, "Workflow cancelled");
    assert_eq!(
        requests(&launcher, "_kiro/workflow/cancel"),
        [json!({"workflowId": "wf_b5198a9c68af9fb7", "initiator": "user"})]
    );
    send(&thread, "/workflow retry", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Workflows:\ninvestigate — aborted · wf_b5198a9c68af9fb7"
    );
    send(
        &thread,
        "/workflow retry wf_b5198a9c68af9fb7 investigate",
        cx,
    );
    assert_eq!(
        last_notice(&thread, cx).0,
        "Retrying 1 workflow step; status is running."
    );

    for (command, usage) in [
        ("/workflow pause", "Usage: /workflow pause <workflowId>"),
        ("/workflow resume", "Usage: /workflow resume <workflowId>"),
        ("/workflow status", "Usage: /workflow status <workflowId>"),
        ("/workflow cancel", "Usage: /workflow cancel <workflowId>"),
        (
            "/workflow retry a b c",
            "Usage: /workflow retry <workflowId> [nodeId]",
        ),
        ("/workflow new", "Usage: /workflow new <description>"),
        (
            "/workflow launch x",
            "Unknown /workflow subcommand: launch. Try run, list, or new.",
        ),
    ] {
        send(&thread, command, cx);
        assert_eq!(
            last_notice(&thread, cx),
            (usage.to_string(), true),
            "{command}"
        );
    }

    send(&thread, "/workflow new a release checklist", cx);
    let sent = prompts(&launcher);
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].starts_with("Create a reusable workflow recipe for this goal: a release checklist")
    );
}

#[gpui::test]
async fn background_jobs_follow_kiros_updates(cx: &mut TestAppContext) {
    let launcher = kiro(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("_kiro/job/output") => {
                fail_with(agent, id, fixtures::JOBS_DISABLED);
                true
            }
            Some("_kiro/job/cancel") => {
                agent.respond(
                    id,
                    json!({"jobs": [{"wasRunning": true}, {"wasRunning": false}]}),
                );
                true
            }
            Some("_kiro/job/moveToBackground") => {
                agent.respond(id, json!({"outcome": "moved"}));
                true
            }
            _ => false,
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "/jobs", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "No background jobs in this session."
    );

    let agent = launcher.agent();
    let job_update = |status: &str| {
        json!({"jsonrpc": "2.0", "method": "_kiro/job/update", "params": {
            "sessionId": session_id(), "id": "job-1", "kind": "shell",
            "description": "npm test", "status": status, "startedAt": "2026-12-19T21:00:00Z",
        }})
    };
    agent.send(job_update("running"));
    agent.send(
        json!({"jsonrpc": "2.0", "method": "_kiro/job/update", "params": {
            "sessionId": "sess_someone_else", "id": "job-9", "status": "failed",
        }}),
    );
    cx.run_until_parked();
    send(&thread, "/jobs", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "Background jobs:\nshell npm test — running · job-1"
    );
    agent.send(job_update("failed"));
    cx.run_until_parked();
    assert_eq!(
        last_notice(&thread, cx),
        ("Background job npm test failed".to_string(), true)
    );

    send(&thread, "/jobs output job-1 20", cx);
    let (notice, is_error) = last_notice(&thread, cx);
    assert!(
        notice.contains("Background jobs are not enabled for this session."),
        "{notice}"
    );
    assert!(is_error);
    assert_eq!(
        requests(&launcher, "_kiro/job/output"),
        [json!({"sessionId": session_id(), "jobId": "job-1", "lines": 20})]
    );
    send(&thread, "/jobs cancel all", cx);
    assert_eq!(last_notice(&thread, cx).0, "Cancelled 1 running job");
    assert_eq!(
        requests(&launcher, "_kiro/job/cancel"),
        [json!({"sessionId": session_id(), "all": true})]
    );
    send(&thread, "/jobs background", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "No running tool call to move to the background.".to_string(),
            true
        )
    );
    send(&thread, "/jobs background tool-7", cx);
    assert_eq!(last_notice(&thread, cx).0, "Moved to the background");
    for (command, usage) in [
        ("/jobs output", "Usage: /jobs output <jobId> [lines]"),
        ("/jobs cancel", "Usage: /jobs cancel <jobId|all>"),
        (
            "/jobs kill 1",
            "Unknown /jobs subcommand: kill. Use output, cancel or background.",
        ),
    ] {
        send(&thread, command, cx);
        assert_eq!(
            last_notice(&thread, cx),
            (usage.to_string(), true),
            "{command}"
        );
    }

    send(&thread, "/clear", cx);
    send(&thread, "/jobs", cx);
    assert_eq!(
        last_notice(&thread, cx).0,
        "No background jobs in this session.",
        "a new session starts without the old one's jobs"
    );
}

#[gpui::test]
async fn the_terminals_simple_commands_answer_in_the_transcript(cx: &mut TestAppContext) {
    let renames = AtomicUsize::new(0);
    let launcher = kiro(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("_kiro/session/rename") if renames.fetch_add(1, Ordering::SeqCst) == 0 => {
                agent.respond(id, fixture(fixtures::RENAME_TITLE));
                true
            }
            Some("_kiro/session/rename") => {
                fail_with(agent, id, fixtures::UNKNOWN_METHOD_ERROR);
                true
            }
            Some("session/set_config_option") => {
                let options = fixture(fixtures::SESSION_NEW)["configOptions"].clone();
                agent.respond(id, json!({"configOptions": options}));
                true
            }
            _ => false,
        }
    });
    let thread = start(&launcher, cx);

    send(&thread, "/help", cx);
    let help = last_notice(&thread, cx).0;
    for command in [
        "/chat",
        "/tangent",
        "/spawn",
        "/checkpoint",
        "/workflow",
        "/jobs",
        "/powers",
        "/memories",
    ] {
        assert!(help.contains(&format!("{command} — ")), "{command}: {help}");
    }
    assert_eq!(help.lines().count(), crate::thread::kiro::COMMANDS.len());

    send(&thread, "/session-id", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (format!("Session id: {}", session_id()), false)
    );

    send(&thread, "/effort", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Effort is not available on the current model. Select a model that supports effort levels.".to_string(),
            true
        )
    );
    add_option(
        &thread,
        ThreadOption {
            id: "effortLevel".into(),
            name: "Effort".into(),
            category: OptionCategory::Thinking,
            current: "medium".into(),
            choices: vec![choice("medium", "Medium"), choice("high", "High")],
            source: OptionSource::ConfigOption,
        },
        cx,
    );
    send(&thread, "/effort", cx);
    assert_eq!(last_notice(&thread, cx).0, "Effort:\n● Medium\n○ High");
    send(&thread, "/effort extreme", cx);
    assert_eq!(
        last_notice(&thread, cx),
        (
            "Unknown effort: extreme. Run /effort to see the choices.".to_string(),
            true
        )
    );
    send(&thread, "/effort HIGH", cx);
    assert_eq!(
        requests(&launcher, "session/set_config_option")
            .last()
            .unwrap(),
        &json!({"sessionId": session_id(), "configId": "effortLevel", "value": "high"})
    );

    for (command, tab) in [
        ("/prompts", KiroTab::Steering),
        ("/config", KiroTab::Tools),
        ("/sandbox", KiroTab::Tools),
        ("/tools", KiroTab::Tools),
        ("/rewind", KiroTab::Rewind),
    ] {
        send(&thread, command, cx);
        assert_eq!(
            thread.update(cx, |thread, _| thread.take_requested_kiro_tab()),
            Some(tab),
            "{command}"
        );
    }

    send(&thread, "/tools everything", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Usage: /tools [trust-all]".to_string(), true)
    );
    send(&thread, "/tools trust-all", cx);
    assert!(thread.read_with(cx, |thread, _| thread.kiro().unwrap().trust_all_tools));
    assert!(
        last_notice(&thread, cx)
            .0
            .starts_with("All tools are now trusted")
    );

    send(&thread, "/title", cx);
    assert_eq!(
        last_notice(&thread, cx),
        ("Usage: /title <title>".to_string(), true)
    );
    send(&thread, "/title Cache investigation", cx);
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.title.to_string()),
        "Cache investigation"
    );
    send(&thread, "/title Another", cx);
    assert!(last_notice(&thread, cx).1, "a refused rename is reported");
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.title.to_string()),
        "Cache investigation"
    );

    send(&thread, "/plan", cx);
    assert_eq!(
        requests(&launcher, "session/set_config_option")
            .last()
            .unwrap()["value"],
        "plan"
    );
    assert!(prompts(&launcher).is_empty());
    send(&thread, "/plan draft the cache API", cx);
    assert_eq!(prompts(&launcher), ["draft the cache API"]);
}
