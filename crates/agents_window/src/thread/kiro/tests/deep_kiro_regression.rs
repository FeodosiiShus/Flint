use super::*;
use crate::thread::kiro::commands::{CliOutput, KiroCli};
use anyhow::{Result, anyhow};
use futures::future::BoxFuture;
use parking_lot::Mutex;
use std::{path::PathBuf, sync::Arc};

#[gpui::test]
async fn compacting_clears_when_the_request_fails(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("_kiro/session/compact") {
            agent.fail(&message["id"], "cannot compact");
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "/compact", cx);
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().expect("kiro state");
        assert!(!kiro.compacting);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error }
                if text.contains("cannot compact")
        )));
    });
}

#[gpui::test]
async fn compacting_clears_when_the_agent_refuses(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| {
        if method(message) == Some("_kiro/session/compact") {
            agent.respond(
                &message["id"],
                json!({"success": false, "message": "busy right now"}),
            );
        }
    });
    let thread = start(&launcher, cx);
    send(&thread, "/compact", cx);
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().expect("kiro state");
        assert!(!kiro.compacting);
        assert!(thread.entries.iter().any(|entry| matches!(
            entry,
            ThreadEntry::Notice { text, kind: crate::thread::NoticeKind::Error } if text == "busy right now"
        )));
    });
}

#[gpui::test]
async fn last_turn_credits_retain_previous_credits_when_a_turn_reports_none(
    cx: &mut TestAppContext,
) {
    let turn_counter = Arc::new(Mutex::new(0usize));
    let launcher = kiro_agent(move |message, agent| {
        if method(message) != Some("session/prompt") {
            return;
        }
        let mut count = turn_counter.lock();
        *count += 1;
        let turn = *count;
        drop(count);
        if turn == 1 {
            agent.update(
                &session_id(),
                json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
                    "kind": "turn_completion",
                    "promptTurnSummaries": [
                        {"usage": 0.5, "unit": "credit", "unitPlural": "credits"}
                    ],
                    "tokenUsage": {"inputTokens": 10, "outputTokens": 5},
                }}}),
            );
        }
        agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
    });
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            thread.kiro().expect("kiro state").last_turn_credits.len(),
            1
        );
    });
    send(&thread, "second", cx);
    thread.read_with(cx, |thread, _| {
        let kiro = thread.kiro().expect("kiro state");
        assert_eq!(kiro.last_turn_credits.len(), 1);
    });
}

#[gpui::test]
async fn rewind_blocks_sending_while_the_fork_is_in_flight(cx: &mut TestAppContext) {
    let fork_id = Arc::new(Mutex::new(None::<Value>));
    let pending_fork = fork_id.clone();
    let launcher = kiro_agent(move |message, agent| match method(message) {
        Some("session/prompt") => {
            let assigned = fixture(fixtures::PROMPT_FAILED)[0].clone();
            agent.update(&session_id(), assigned["params"]["update"].clone());
            agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
        }
        Some("session/fork") => {
            *pending_fork.lock() = Some(message["id"].clone());
        }
        Some("session/load") => {
            agent.respond(&message["id"], json!({}));
        }
        _ => {}
    });
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.read_with(cx, |thread, _| assert!(thread.can_rewind_kiro(0)));
    thread.update(cx, |thread, cx| thread.rewind_kiro(0, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting);
    });
    thread.update(cx, |thread, cx| thread.send("queued".into(), cx));
    cx.run_until_parked();
    assert_eq!(requests(&launcher, "session/prompt").len(), 1);
    let fork = fork_id.lock().take().expect("fork pending");
    launcher.agent().respond(&fork, fixture(fixtures::FORK));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Idle);
    });
}

/// A Kiro whose first turn can be rewound to and whose `held` method waits.
fn rewindable(held: &'static str) -> (Arc<FakeLauncher>, Arc<Mutex<Option<Value>>>) {
    let waiting = Arc::new(Mutex::new(None::<Value>));
    let launcher = kiro_agent({
        let waiting = waiting.clone();
        move |message, agent| {
            let id = &message["id"];
            if method(message) == Some(held) {
                *waiting.lock() = Some(id.clone());
                return;
            }
            match method(message) {
                Some("session/prompt") => {
                    let assigned = fixture(fixtures::PROMPT_FAILED)[0].clone();
                    agent.update(&session_id(), assigned["params"]["update"].clone());
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
                Some("session/fork") => agent.respond(id, fixture(fixtures::FORK)),
                Some("session/load") => agent.respond(id, json!({})),
                _ => {}
            }
        }
    });
    (launcher, waiting)
}

fn forked_session() -> Value {
    fixture(fixtures::FORK)["sessionId"].clone()
}

#[gpui::test]
async fn a_message_typed_during_a_rewind_reaches_the_copy(cx: &mut TestAppContext) {
    for held in ["session/fork", "session/load"] {
        let (launcher, waiting) = rewindable(held);
        let thread = start(&launcher, cx);
        send(&thread, "first", cx);
        thread.update(cx, |thread, cx| thread.rewind_kiro(0, cx));
        cx.run_until_parked();
        send(&thread, "instead do this", cx);
        assert_eq!(requests(&launcher, "session/prompt").len(), 1);
        let id = waiting.lock().take().unwrap();
        launcher.agent().respond(
            &id,
            if held == "session/fork" {
                fixture(fixtures::FORK)
            } else {
                json!({})
            },
        );
        cx.run_until_parked();
        let prompts = requests(&launcher, "session/prompt");
        assert_eq!(prompts.len(), 2, "held at {held}");
        assert_eq!(prompts[1]["sessionId"], forked_session());
        assert_eq!(prompts[1]["prompt"][0]["text"], "instead do this");
        thread.read_with(cx, |thread, _| {
            assert!(
                thread.entries.iter().any(
                    |entry| matches!(entry, ThreadEntry::User { text } if text == "instead do this")
                ),
                "held at {held}"
            );
        });
    }
}

#[gpui::test]
async fn stopping_a_rewind_keeps_the_session(cx: &mut TestAppContext) {
    for held in ["session/fork", "session/load"] {
        let (launcher, waiting) = rewindable(held);
        let thread = start(&launcher, cx);
        send(&thread, "first", cx);
        thread.update(cx, |thread, cx| thread.rewind_kiro(0, cx));
        cx.run_until_parked();
        thread.update(cx, |thread, cx| thread.cancel(cx));
        cx.run_until_parked();
        let is_unchanged = |cx: &mut TestAppContext| {
            thread.read_with(cx, |thread, _| {
                assert_eq!(thread.status, ThreadStatus::Idle, "held at {held}");
                assert_eq!(thread.session_id(), Some(session_id().as_str()));
                assert!(thread.can_rewind_kiro(0), "held at {held}");
            })
        };
        is_unchanged(cx);
        let id = waiting.lock().take().unwrap();
        launcher.agent().respond(&id, fixture(fixtures::FORK));
        cx.run_until_parked();
        is_unchanged(cx);
        send(&thread, "second", cx);
        assert_eq!(
            requests(&launcher, "session/prompt")[1]["sessionId"],
            session_id()
        );
    }
}

#[gpui::test]
async fn a_failed_rewind_keeps_the_ids_to_rewind_to(cx: &mut TestAppContext) {
    let (launcher, waiting) = rewindable("session/load");
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    thread.update(cx, |thread, cx| thread.rewind_kiro(0, cx));
    cx.run_until_parked();
    let id = waiting.lock().take().unwrap();
    launcher.agent().fail(&id, "cannot load");
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.session_id(), Some(session_id().as_str()));
        assert!(thread.can_rewind_kiro(0));
    });
}

#[gpui::test]
async fn a_tangent_is_being_started_while_the_session_is_copied(cx: &mut TestAppContext) {
    let (launcher, waiting) = rewindable("session/fork");
    let thread = start(&launcher, cx);
    send(&thread, "first", cx);
    send(&thread, "/tangent side", cx);
    let list = launcher
        .agent()
        .received
        .lock()
        .iter()
        .find(|message| method(message) == Some("session/list"))
        .unwrap()["id"]
        .clone();
    launcher.agent().respond(&list, json!({"sessions": []}));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.status, ThreadStatus::Starting)
    });
    send(&thread, "about the side", cx);
    let id = waiting.lock().take().unwrap();
    launcher.agent().respond(&id, fixture(fixtures::FORK));
    cx.run_until_parked();
    let prompts = requests(&launcher, "session/prompt");
    assert_eq!(prompts[1]["sessionId"], forked_session());
    assert_eq!(prompts[1]["prompt"][0]["text"], "about the side");
}

#[gpui::test]
async fn methods_kiro_does_not_advertise_are_not_called(cx: &mut TestAppContext) {
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => {
                let mut initialize = fixture(fixtures::INITIALIZE);
                initialize["agentCapabilities"]["_meta"]["kiro"]["extensionMethods"] =
                    json!(["_kiro/session/compact"]);
                agent.respond(id, initialize);
            }
            Some("session/new") => agent.respond(id, fixture(fixtures::SESSION_NEW)),
            Some("_kiro/session/compact") => agent.respond(id, json!({"success": true})),
            Some("_kiro/account/getUsage") => {
                agent.respond(id, json!({"success": true, "message": "Plan: Pro"}))
            }
            _ => {}
        }
    }));
    let thread = start(&launcher, cx);
    thread.read_with(cx, |thread, _| {
        let offers = |name: &str| thread.commands.iter().any(|command| command.name == name);
        assert!(offers("compact"));
        assert!(offers("clear"));
        assert!(!offers("recap"));
        assert!(!offers("knowledge"));
        assert!(!offers("memories"));
    });
    send(&thread, "/recap", cx);
    assert!(requests(&launcher, "_kiro/session/recap").is_empty());
    thread.read_with(cx, |thread, _| {
        assert_eq!(
            notices(thread).last().unwrap(),
            &(
                "This version of Kiro does not offer _kiro/session/recap.".to_string(),
                true
            )
        );
    });
    send(&thread, "/compact", cx);
    assert_eq!(requests(&launcher, "_kiro/session/compact").len(), 1);
    // Kiro CLI 3.13.0 answers these without listing them.
    send(&thread, "/usage", cx);
    assert_eq!(requests(&launcher, "_kiro/account/getUsage").len(), 1);
}

/// A `kiro-cli` whose `git` always succeeds, in a git repository.
#[derive(Default)]
struct GitKiroCli {
    removed: Mutex<Vec<PathBuf>>,
}

impl KiroCli for GitKiroCli {
    fn run(&self, _arguments: Vec<String>) -> BoxFuture<'static, Result<CliOutput>> {
        Box::pin(futures::future::ready(Err(anyhow!("not scripted"))))
    }

    fn read_file(&self, path: PathBuf) -> BoxFuture<'static, Result<String>> {
        Box::pin(futures::future::ready(Err(anyhow!(
            "no {}",
            path.display()
        ))))
    }

    fn write_file(&self, _: PathBuf, _: String, _: bool) -> BoxFuture<'static, Result<()>> {
        Box::pin(futures::future::ready(Ok(())))
    }

    fn remove_file(&self, _: PathBuf) -> BoxFuture<'static, Result<()>> {
        Box::pin(futures::future::ready(Ok(())))
    }

    fn remove_directory(&self, path: PathBuf) -> BoxFuture<'static, Result<()>> {
        self.removed.lock().push(path);
        Box::pin(futures::future::ready(Ok(())))
    }

    fn home(&self) -> PathBuf {
        PathBuf::from("/home/dev")
    }

    fn git(&self, _arguments: Vec<String>) -> BoxFuture<'static, Result<CliOutput>> {
        Box::pin(futures::future::ready(Ok(CliOutput {
            success: true,
            stdout: "true\n".into(),
            stderr: String::new(),
        })))
    }

    fn checkpoint_root(&self) -> PathBuf {
        PathBuf::from("/tmp/flint-kiro-checkpoints")
    }
}

#[gpui::test]
async fn checkpoints_of_a_new_session_count_from_its_first_message(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().expect("a home directory");
    let settings = home.path().join(".kiro/settings");
    std::fs::create_dir_all(&settings).expect("Kiro's settings directory");
    std::fs::write(
        settings.join("cli.json"),
        json!({"chat.enableCheckpoint": true}).to_string(),
    )
    .expect("Kiro's settings");
    let mut launcher = Arc::into_inner(kiro_agent(|_, _| {})).expect("nobody else has it yet");
    launcher.home = home.path().to_path_buf();
    let launcher = Arc::new(launcher);
    let thread = cx.new(|cx| {
        let options = StartOptions {
            harness: Harness::KiroCli,
            command: AgentCommand {
                program: PathBuf::from("kiro-cli"),
                arguments: Vec::new(),
                environment: Vec::new(),
            },
            directory: PathBuf::from("/code/app"),
            model: None,
            effort: None,
            mode: None,
            client_version: "0.0.0".into(),
        };
        let prompt = Some("fix the build".to_string());
        let mut thread = AgentThread::start(options, prompt, launcher, None, cx);
        thread.set_kiro_cli(Arc::new(GitKiroCli::default()));
        thread
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        let checkpoints = thread.kiro().unwrap().checkpoints.as_ref().unwrap();
        assert_eq!(checkpoints.first_message, 0);
    });
}

#[gpui::test]
async fn a_checkpoint_goes_back_to_its_turn_although_a_message_joined_one(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|message, agent| match method(message) {
        Some("_session/steer") => agent.respond(&message["id"], json!({"queued": true})),
        Some("session/fork") => agent.respond(&message["id"], fixture(fixtures::FORK)),
        Some("session/load") => agent.respond(&message["id"], json!({})),
        _ => {}
    });
    let thread = start(&launcher, cx);
    thread.update(cx, |thread, _| {
        thread.set_kiro_cli(Arc::new(GitKiroCli::default()))
    });
    send(&thread, "/checkpoint init", cx);
    for (turn, message) in ["one", "two", "three"].into_iter().enumerate() {
        send(&thread, message, cx);
        launcher.agent().update(
            &session_id(),
            json!({"sessionUpdate": "session_info_update", "_meta": {"kiro": {
                "kind": "user_message_id_assigned",
                "userMessageId": format!("id-{message}"),
            }}}),
        );
        cx.run_until_parked();
        if message == "one" {
            send(&thread, "and this", cx);
        }
        let prompt = launcher
            .agent()
            .received
            .lock()
            .iter()
            .filter(|message| method(message) == Some("session/prompt"))
            .nth(turn)
            .unwrap()["id"]
            .clone();
        launcher
            .agent()
            .respond(&prompt, json!({"stopReason": "end_turn"}));
        cx.run_until_parked();
    }
    send(&thread, "/checkpoint restore 2", cx);
    let folder = thread.read_with(cx, |thread, _| thread.directory.clone());
    assert!(
        cx.update(|cx| language::noted_user_restores(cx))
            .contains(&folder),
        "editors are told that the user put the files back"
    );
    let forks = requests(&launcher, "session/fork");
    let notices = thread.read_with(cx, |thread, _| notices(thread));
    assert_eq!(forks.len(), 1, "{notices:?}");
    assert_eq!(forks[0]["_meta"]["kiro"]["messageId"], "id-two");
}

#[gpui::test]
async fn a_thread_takes_its_checkpoints_with_it(cx: &mut TestAppContext) {
    let launcher = kiro_agent(|_, _| {});
    let thread = start(&launcher, cx);
    let cli = Arc::new(GitKiroCli::default());
    thread.update(cx, |thread, _| thread.set_kiro_cli(cli.clone()));
    send(&thread, "/checkpoint init", cx);
    let repository = thread.read_with(cx, |thread, _| {
        let checkpoints = thread.kiro().unwrap().checkpoints.as_ref().unwrap();
        checkpoints.repository.git_dir.clone()
    });
    assert!(cli.removed.lock().is_empty());
    drop(thread);
    cx.update(|_| {});
    cx.run_until_parked();
    assert_eq!(*cli.removed.lock(), [repository]);
}
