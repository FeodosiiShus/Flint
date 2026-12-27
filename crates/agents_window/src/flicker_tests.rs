//! Nothing in the agents window may go away for a frame and come back, or show for a moment what
//! it neither was nor becomes. Each test makes one input and looks at every frame until the
//! window is at rest.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1868 lines")
)]

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use chrono::{Duration as Age, Utc};
use gpui::{
    ClipboardItem, Context, Entity, Image, ImageFormat, InteractiveElement as _, IntoElement,
    Modifiers, MouseButton, ParentElement as _, Render, ScrollDelta, ScrollWheelEvent, Styled as _,
    TestAppContext, VisualTestContext, Window, div, point, px, size,
};
use serde_json::{Value, json};

use crate::{
    acp::tests::{FakeAgentHandle, FakeLauncher, method},
    harness::Harness,
    saved_sessions_tests::{agent, app, open, requests, restart, row, say},
    sidebar::tests::{TestWindow, end_turn, scroll_list, silent_agent},
    tests::{
        shell::install_every_harness,
        window::{add_session, init},
    },
    thread_store::{ThreadId, ThreadMetadata},
};

mod frames;

use frames::{Frame, Recording, click, point_at, press, record, run, run_moving};

/// Longer than the pauses that answer typing, such as the search for files.
const QUIET: Duration = Duration::from_millis(120);
/// Longer than the numbers under the composer wait while an answer streams.
const LONG_QUIET: Duration = Duration::from_millis(400);
/// Longer than a tooltip waits for the mouse to rest.
const TOOLTIP_QUIET: Duration = Duration::from_millis(700);
const SEEDS: std::ops::Range<u64> = 0..4;

/// A square that a background task takes away and puts back.
struct Flickering {
    is_shown: bool,
}

impl Render for Flickering {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(
            self.is_shown
                .then(|| div().debug_selector(|| "square".into()).child("text")),
        )
    }
}

fn set_shown(
    view: &Entity<Flickering>,
    after: Duration,
    is_shown: bool,
    cx: &mut VisualTestContext,
) {
    view.update(cx, |_, cx| {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |this, cx| {
                this.is_shown = is_shown;
                cx.notify();
            })
            .ok();
        })
        .detach();
    });
}

#[test]
fn a_flicker_made_on_purpose_is_found() {
    run(SEEDS, async |cx| {
        let (view, cx) = cx.add_window_view(|_, _| Flickering { is_shown: true });
        cx.run_until_parked();
        let recording = record(cx, QUIET, |cx| {
            set_shown(&view, Duration::from_millis(20), false, cx);
            set_shown(&view, Duration::from_millis(30), true, cx);
        });
        let flickers = recording.flickers();
        assert!(
            flickers.iter().any(|flicker| flicker.starts_with("square")),
            "the element: {flickers:?}"
        );
        assert!(
            flickers.iter().any(|flicker| flicker.contains("text")),
            "its text: {flickers:?}"
        );

        let recording = record(cx, QUIET, |cx| {
            set_shown(&view, Duration::from_millis(20), false, cx);
        });
        assert_eq!(recording.0.len(), 2, "what goes for good is no flicker");
        recording.assert_direct("taking the square away");

        let recording = record(cx, QUIET, |cx| {
            set_shown(&view, Duration::from_millis(20), true, cx);
            set_shown(&view, Duration::from_millis(30), false, cx);
        });
        assert!(
            !recording.flickers().is_empty(),
            "what is only there for a moment is one too"
        );
    });
}

/// A window with a session whose agent works on "work" until the test ends the turn.
async fn working(harness: Harness, cx: &mut TestAppContext) -> TestWindow {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({"src": {"main.rs": "", "menu.rs": "", "lib.rs": ""}, "README.md": ""}),
        )
        .await;
    cx.update(|cx| workspace::AppState::set_global(app_state.clone(), cx));
    let mut window = TestWindow::open_with(app_state, silent_agent(), cx);
    add_session(&window.view, harness, "work", &mut window.cx);
    window.draw();
    settle(&mut window);
    window
}

fn settle(window: &mut TestWindow) {
    record(&mut window.cx, LONG_QUIET, |_| {});
}

fn update(window: &TestWindow, update: Value) {
    window.launcher.agent().update("s", update);
}

fn stream(window: &TestWindow, text: &str) {
    say(&window.launcher.agent(), "s", "agent_message_chunk", text);
}

fn edit(id: &str, old_text: &str, new_text: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Edit main.rs",
        "kind": "edit", "status": "completed", "locations": [{"path": "/code/app/src/main.rs"}],
        "content": [{"type": "diff", "path": "/code/app/src/main.rs",
            "oldText": old_text, "newText": new_text}]})
}

fn lines(range: std::ops::Range<usize>) -> String {
    range.map(|line| format!("line {line}\n")).collect()
}

/// The rows of the transcript that are there but show nothing. The last row says what the agent
/// does, and may have nothing to say.
fn empty_rows(frame: &Frame) -> Vec<String> {
    let prefix = "timeline-row-content-";
    let index = |name: &str| name.strip_prefix(prefix)?.parse::<usize>().ok();
    let last = frame.names().filter_map(index).max();
    frame
        .names()
        .filter(|name| index(name).is_some_and(|index| Some(index) != last))
        .filter(|name| frame.text_in(name).is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

#[track_caller]
fn assert_no_empty_rows(recording: &Recording, input: &str) {
    for (index, frame) in recording.0.iter().enumerate() {
        let empty = empty_rows(frame);
        assert!(
            empty.is_empty(),
            "{input}: {empty:?} are empty in frame {index} of {}",
            recording.0.len()
        );
    }
}

/// Whether each frame, from the first one that does, shows `text` in the element `name`.
#[track_caller]
fn assert_stays(recording: &Recording, name: &str, text: &str) {
    let shown = recording
        .0
        .iter()
        .map(|frame| frame.text_in(name).contains(text))
        .collect::<Vec<_>>();
    let first = shown.iter().position(|shown| *shown);
    assert!(
        first.is_some_and(|first| shown.iter().skip(first).all(|shown| *shown)),
        "{name} shows {text:?} in these frames: {shown:?}"
    );
}

/// Every frame of a streamed answer shows the start of what it becomes, letter for letter and
/// each in its final size: markup that is not complete yet must not be read as something else.
fn assert_streams_steadily(answer: &str) {
    run(0..1, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        let answer_row = "timeline-row-content-1";
        let look = |frame: &Frame| {
            frame
                .letters_in(answer_row)
                .iter()
                .map(|letter| (letter.character, letter.face))
                .collect::<Vec<_>>()
        };
        // Until there is an answer, the row says that the agent works.
        let working = look(&Frame::take(&mut window.cx));
        let mut looks = Vec::new();
        for character in answer.chars() {
            let recording = record(&mut window.cx, Duration::from_millis(32), |_| {
                window.launcher.agent().update(
                    "s",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": character.to_string()}}),
                );
            });
            looks.extend(recording.0.iter().map(look));
        }
        end_turn(&window.launcher.agent());
        settle(&mut window);
        let finished = look(&Frame::take(&mut window.cx));
        assert!(!finished.is_empty());
        looks.dedup();
        let text = |look: &[(char, i32)]| {
            look.iter()
                .map(|(character, face)| format!("{character}{face}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let passing = looks
            .iter()
            .filter(|look| **look != working && !finished.starts_with(look))
            .map(|look| text(look))
            .collect::<Vec<_>>();
        assert!(
            passing.is_empty(),
            "{answer:?} showed for a moment:\n{}\nand became:\n{}",
            passing.join("\n"),
            text(&finished)
        );
    });
}

#[test]
fn a_streamed_list_is_never_a_heading() {
    assert_streams_steadily("Changes:\n- one\n- two\n\n1. first\n2. next\n");
}

#[test]
fn streamed_emphasis_never_shows_its_markers() {
    assert_streams_steadily("A **bold** word, *one* more and `code` here.");
}

#[test]
fn a_streamed_link_never_shows_its_address() {
    assert_streams_steadily("See [the docs](https://a.dev/b) now.");
}

#[test]
fn a_streamed_table_is_a_table_from_its_first_row() {
    assert_streams_steadily("| In | Out |\n|---|---|\n| 1 | 2 |\n");
}

#[test]
fn a_streamed_code_block_never_shows_its_fences() {
    assert_streams_steadily("Run:\n```\nlet a = 1;\n```\nDone.");
}

#[test]
fn a_new_answer_shows_its_text_at_once() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            say(
                &window.launcher.agent(),
                "s",
                "agent_message_chunk",
                "The first words",
            );
        });
        assert_no_empty_rows(&recording, "the first words of an answer");
        recording.assert_steady("the first words of an answer");
    });
}

#[test]
fn an_answer_that_streams_moves_nothing_back_and_forth() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        let answer = "A paragraph of the answer that is long enough to need a second line on this \
            screen, because it goes on and on.\n\n```rust\nfn main() {}\n```\n\n"
            .repeat(8);
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            for chunk in answer.as_bytes().chunks(90) {
                let text = String::from_utf8_lossy(chunk);
                say(&window.launcher.agent(), "s", "agent_message_chunk", &text);
            }
        });
        assert_no_empty_rows(&recording, "a long answer");
        for name in ["thread-composer", "session-footer"] {
            let places = recording
                .0
                .iter()
                .filter_map(|frame| frame.place(name))
                .map(|[_, top, _, bottom]| (top, bottom))
                .collect::<Vec<_>>();
            assert!(!places.is_empty(), "{name} is painted");
            assert!(
                places.is_sorted() || name == "thread-composer",
                "{name} went back up: {places:?}"
            );
        }
        for (index, frame) in recording.0.iter().enumerate() {
            assert!(
                frame.place("thread-generating").is_none(),
                "no Working row while streaming in frame {index}"
            );
        }
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            end_turn(&window.launcher.agent());
        });
        recording.assert_steady("the end of the turn");
    });
}

#[test]
fn line_counts_stay_while_an_edit_goes_on() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        update(&window, edit("edit", &lines(0..4), &lines(0..6)));
        settle(&mut window);
        let before = Frame::take(&mut window.cx);
        assert!(before.text_in("thread-tool-header-1").contains("+2"));
        assert!(before.text_in("thread-edits-header").contains("+2"));

        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", edit("edit", &lines(0..4), &lines(0..8)));
        });
        for name in ["thread-tool-header-1", "thread-edits-header"] {
            assert_stays(&recording, name, "+");
        }
        recording.assert_steady("the same tool edits on");
        let last = recording.0.last().expect("a frame");
        assert!(last.text_in("thread-tool-header-1").contains("+4"));
    });
}

#[test]
fn line_counts_stay_while_another_file_is_compared() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        update(&window, edit("edit", &lines(0..4), &lines(0..6)));
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            let mut other = edit("other", &lines(0..4), &lines(0..5));
            other["content"][0]["path"] = json!("/code/app/src/lib.rs");
            window.launcher.agent().update("s", other);
        });
        assert_stays(&recording, "thread-edits-header", "+");
        recording.assert_steady("an edit of another file");
    });
}

#[test]
fn line_counts_stay_while_edits_of_one_file_are_joined() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        update(&window, edit("first", "one\n", "one\ntwo\n"));
        settle(&mut window);
        for (id, old_text, new_text) in [
            ("second", "ten\n", "ten\neleven\n"),
            ("third", "two\n", "two\nthree\n"),
        ] {
            let recording = record(&mut window.cx, LONG_QUIET, |_| {
                window
                    .launcher
                    .agent()
                    .update("s", edit(id, old_text, new_text));
            });
            assert_stays(&recording, "thread-edits-header", "+");
            recording.assert_steady(id);
        }
    });
}

#[test]
fn the_changes_panel_keeps_its_counts_while_an_edit_goes_on() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        window.cx.simulate_resize(size(px(1900.), px(900.)));
        update(&window, edit("edit", &lines(0..4), &lines(0..6)));
        settle(&mut window);
        click(&mut window.cx, "toggle-review");
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", edit("edit", &lines(0..4), &lines(0..8)));
        });
        let counts = recording
            .0
            .iter()
            .map(|frame| {
                frame
                    .text_in("inspector-changes-header")
                    .matches('+')
                    .count()
            })
            .collect::<Vec<_>>();
        assert!(
            counts.first().is_some_and(|count| *count > 0)
                && counts.iter().all(|count| Some(count) == counts.first()),
            "the counts shown in each frame: {counts:?}"
        );
        recording.assert_steady("an edit while the changes are shown");
    });
}

fn subagent_task() -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": "task", "title": "Delegate",
        "kind": "other", "status": "completed",
        "rawOutput": {"details": {
            "progress": [{"index": 0, "id": "Scanner", "agent": "task", "status": "completed",
                "assignment": "List the files", "recentTools": [], "toolCount": 1}],
            "results": [{"index": 0, "id": "Scanner", "status": "completed",
                "output": "It found **three** files."}]}}})
}

#[test]
fn an_opened_subagent_shows_its_report_at_once() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::Omp, cx).await;
        update(&window, subagent_task());
        settle(&mut window);
        let line = "thread-tool-header-1";
        let recording = record(&mut window.cx, QUIET, |cx| click(cx, line));
        let last = recording.0.last().expect("a frame");
        assert!(
            last.text_in("thread-child-report-text-Scanner")
                .contains("threefiles")
        );
        recording.assert_direct("opening a subagent");
    });
}

#[test]
fn a_running_omp_subagent_never_shows_zero_seconds() {
    run(0..1, async |cx| {
        let mut window = working(Harness::Omp, cx).await;
        update(
            &window,
            json!({"sessionUpdate": "tool_call", "toolCallId": "task", "title": "Delegate",
                "kind": "other", "status": "in_progress",
                "rawOutput": {"details": {"progress": [{"index": 0, "id": "Scanner",
                    "agent": "task", "status": "running", "assignment": "List the files",
                    "toolCount": 2, "durationMs": 0}]}}}),
        );
        settle(&mut window);
        let numbers = "thread-subagent-numbers-Scanner";
        assert_eq!(Frame::take(&mut window.cx).text_in(numbers), "2tools");
        click(&mut window.cx, "thread-subagent-row-Scanner");
        settle(&mut window);
        assert!(
            !Frame::take(&mut window.cx)
                .text_in("subagent-stats")
                .contains("0s")
        );

        window.cx.executor().advance_clock(Duration::from_secs(5));
        window.cx.run_until_parked();
        window.draw();
        let frame = Frame::take(&mut window.cx);
        for name in [numbers, "subagent-stats"] {
            let text = frame.text_in(name);
            assert!(
                text.ends_with("5s") || text.ends_with("6s"),
                "{name} counts from when it was first seen: {text}"
            );
        }
    });
}

#[test]
fn a_background_command_shows_in_its_row_and_above_the_message_field() {
    run(0..1, async |cx| {
        let mut window = working(Harness::Omp, cx).await;
        update(
            &window,
            json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_A", "name": "bash",
                "title": "$ sleep 47", "kind": "execute", "status": "in_progress",
                "rawInput": {"command": "sleep 47"}}),
        );
        update(
            &window,
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A",
                "status": "completed",
                "rawOutput": {"details": {"async": {"state": "running", "jobId": "sleep-1",
                    "type": "bash"}}}}),
        );
        settle(&mut window);
        click(&mut window.cx, "thread-tool-header-1");
        settle(&mut window);
        let frame = Frame::take(&mut window.cx);
        assert!(
            frame
                .text_in("thread-tool-header-1")
                .contains("Runninginthebackground"),
            "{}",
            frame.text_in("thread-tool-header-1")
        );
        assert!(
            frame.text_in("thread-background").contains("1inbackground"),
            "{}",
            frame.text_in("thread-background")
        );
        window.cx.executor().advance_clock(Duration::from_secs(5));
        window.cx.run_until_parked();
        window.draw();
        let frame = Frame::take(&mut window.cx);
        let time = frame.text_in("thread-tool-background-time-1");
        assert!(
            time.ends_with('s') && time.len() > 1,
            "the row shows how long the command runs in the background: {time:?}"
        );

        end_turn(&window.launcher.agent());
        settle(&mut window);
        let frame = Frame::take(&mut window.cx);
        assert!(frame.place("thread-background-stop").is_some());
        click(&mut window.cx, "thread-background-stop");
        window.cx.run_until_parked();
        assert_eq!(
            requests(&window.launcher, "session/prompt")
                .last()
                .map(|prompt| prompt["prompt"][0]["text"].clone()),
            Some(json!("/jobs kill all"))
        );
        end_turn(&window.launcher.agent());
        settle(&mut window);
        let frame = Frame::take(&mut window.cx);
        assert_eq!(frame.place("thread-background"), None);
        assert!(frame.text_in("thread-tool-header-1").contains("Stopped"));
    });
}

#[test]
fn background_work_without_a_way_to_stop_shows_no_stop_button() {
    run(0..1, async |cx| {
        let mut window = working(Harness::Codex, cx).await;
        update(
            &window,
            json!({"sessionUpdate": "tool_call", "toolCallId": "exec-1",
                "title": "sleep 60", "kind": "execute", "status": "in_progress",
                "rawInput": {"command": "sleep 60"}}),
        );
        end_turn(&window.launcher.agent());
        settle(&mut window);
        click(&mut window.cx, "thread-tool-header-1");
        settle(&mut window);
        let frame = Frame::take(&mut window.cx);
        assert!(
            frame
                .text_in("thread-tool-header-1")
                .contains("Runninginthebackground"),
            "{}",
            frame.text_in("thread-tool-header-1")
        );
        assert!(
            frame.text_in("thread-background").contains("1inbackground"),
            "{}",
            frame.text_in("thread-background")
        );
        assert_eq!(frame.place("thread-background-stop"), None);
    });
}

#[test]
fn a_next_answer_that_waits_for_a_background_command_says_so() {
    run(0..1, async |cx| {
        let mut window = working(Harness::Omp, cx).await;
        update(
            &window,
            json!({"sessionUpdate": "tool_call", "toolCallId": "toolu_A", "name": "bash",
                "title": "$ sleep 47", "kind": "execute", "status": "in_progress",
                "rawInput": {"command": "sleep 47"}}),
        );
        update(
            &window,
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A",
                "status": "completed",
                "rawOutput": {"details": {"async": {"state": "running", "jobId": "sleep-1",
                    "type": "bash"}}}}),
        );
        end_turn(&window.launcher.agent());
        settle(&mut window);
        window.press("f i n e enter");
        window.cx.run_until_parked();
        say(&window.launcher.agent(), "s", "agent_message_chunk", "fine");
        settle(&mut window);
        let frame = Frame::take(&mut window.cx);
        let line = frame.text_in("thread-generating");
        assert!(line.contains("Waitingforabackgroundcommand"), "{line}");
        assert!(line.contains("sleep47"), "{line}");
        end_turn(&window.launcher.agent());
        settle(&mut window);
    });
}

fn claude_retry(window: &TestWindow, attempt: u64, status: Value, error: &str) {
    window
        .launcher
        .agent()
        .send(json!({"jsonrpc": "2.0", "method": "_claude/sdkMessage",
        "params": {"sessionId": "s", "message": {"type": "system", "subtype": "api_retry",
            "attempt": attempt, "max_retries": 10, "retry_delay_ms": 2400,
            "error_status": status, "error": error, "session_id": "s", "uuid": "u"}}}));
}

fn codex_retry(window: &TestWindow, will_retry: bool) {
    update(
        window,
        json!({"sessionUpdate": "session_info_update", "_meta": {"codex": {"error": {
            "message": "Reconnecting... 2/5",
            "additionalDetails": "stream disconnected\nbefore completion",
            "codexErrorInfo": "serverOverloaded", "turnId": "t", "willRetry": will_retry}}}}),
    );
}

fn generating_line(window: &mut TestWindow) -> String {
    settle(window);
    Frame::take(&mut window.cx).text_in("thread-generating")
}

#[test]
fn a_claude_retry_says_why_until_the_answer_goes_on() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        claude_retry(&window, 2, json!(529), "overloaded");
        let line = generating_line(&mut window);
        assert!(
            line.contains("Retrying(2/10)in3safter:overloaded(529)"),
            "{line}"
        );
        claude_retry(&window, 3, Value::Null, "unknown");
        let line = generating_line(&mut window);
        assert!(
            line.contains("Retrying(3/10)in3safter:theconnectionwaslost"),
            "{line}"
        );
        // Output of a command in the background is not the answer going on.
        update(
            &window,
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "toolu_A"}),
        );
        assert!(generating_line(&mut window).contains("Retrying(3/10)"));
        stream(&window, "Back.");
        assert_eq!(generating_line(&mut window), "");
        end_turn(&window.launcher.agent());
        settle(&mut window);
    });
}

#[test]
fn a_codex_retry_says_why_and_goes_with_the_turn() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::Codex, cx).await;
        codex_retry(&window, false);
        assert_eq!(generating_line(&mut window), "");
        codex_retry(&window, true);
        let line = generating_line(&mut window);
        assert!(
            line.contains("Retrying:Reconnecting...2/5(streamdisconnectedbeforecompletion)"),
            "{line}"
        );
        end_turn(&window.launcher.agent());
        assert_eq!(generating_line(&mut window), "");
        window.press("m o r e enter");
        window.cx.run_until_parked();
        assert_eq!(generating_line(&mut window), "");
        end_turn(&window.launcher.agent());
        settle(&mut window);
    });
}

#[test]
fn an_opened_thought_shows_its_text_at_once() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        say(
            &window.launcher.agent(),
            "s",
            "agent_thought_chunk",
            "The **sum** is wrong.",
        );
        stream(&window, "Done.");
        settle(&mut window);
        let recording = record(&mut window.cx, QUIET, |cx| click(cx, "thread-thought-1"));
        let last = recording.0.last().expect("a frame");
        assert!(
            last.text_in("thread-thought-body-1")
                .contains("Thesumiswrong.")
        );
        recording.assert_direct("opening a thought");
        let recording = record(&mut window.cx, QUIET, |cx| click(cx, "thread-thought-1"));
        recording.assert_direct("closing a thought");
    });
}

#[test]
fn the_states_of_a_tool_follow_each_other_without_a_detour() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        let tool = |status: &str, output: &str| {
            json!({"sessionUpdate": "tool_call", "toolCallId": "run", "title": "cargo test",
                "kind": "execute", "status": status,
                "content": [{"type": "content", "content": {"type": "text", "text": output}}]})
        };
        for (status, output) in [
            ("pending", ""),
            ("in_progress", "running"),
            ("in_progress", "running\nok"),
        ] {
            let recording = record(&mut window.cx, LONG_QUIET, |_| {
                window.launcher.agent().update("s", tool(status, output));
            });
            recording.assert_direct(status);
        }
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window.launcher.agent().ask(
                "permission",
                "session/request_permission",
                json!({"sessionId": "s", "toolCall": {"toolCallId": "run"}, "options": [
                    {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                    {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}),
            );
        });
        recording.assert_direct("a question");
        let recording = record(&mut window.cx, LONG_QUIET, |cx| {
            click(cx, "permission-option-0-0")
        });
        recording.assert_direct("the answer");
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", tool("completed", "running\nok\ndone"));
        });
        recording.assert_direct("completed");
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            end_turn(&window.launcher.agent())
        });
        recording.assert_direct("the end of the turn");
    });
}

fn read(id: &str) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Read main.rs",
        "kind": "read", "status": "completed", "locations": [{"path": "/code/app/src/main.rs"}]})
}

#[test]
fn steps_join_their_line_and_open_without_a_detour() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        update(&window, read("first"));
        settle(&mut window);
        for id in ["second", "third"] {
            let recording = record(&mut window.cx, LONG_QUIET, |_| {
                window.launcher.agent().update("s", read(id));
            });
            recording.assert_direct(id);
            assert_no_empty_rows(&recording, id);
        }
        for input in ["the line opens", "the line closes"] {
            let recording = record(&mut window.cx, LONG_QUIET, |cx| click(cx, "thread-steps-1"));
            recording.assert_direct(input);
        }
    });
}

#[test]
fn the_strip_above_the_message_field_comes_in_one_step() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        stream(&window, "Editing.");
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", edit("edit", &lines(0..4), &lines(0..6)));
        });
        recording.assert_direct("the first changed file");
        let last = recording.0.last().expect("a frame");
        assert!(
            last.text_in("thread-strip").contains("1file"),
            "{}",
            last.text_in("thread-strip")
        );
    });
}

#[test]
fn a_question_far_above_the_screen_goes_straight_to_its_card() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        update(
            &window,
            json!({"sessionUpdate": "tool_call", "toolCallId": "run", "title": "cargo test",
                "kind": "execute", "status": "pending"}),
        );
        stream(&window, &"A paragraph.\n\n".repeat(60));
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window.launcher.agent().ask(
                "permission",
                "session/request_permission",
                json!({"sessionId": "s", "toolCall": {"toolCallId": "run"}, "options": [
                    {"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}),
            );
        });
        recording.assert_direct("a question above the screen");
    });
}

#[test]
fn keys_in_the_composer_go_straight_to_their_result() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        for keystroke in [
            "h",
            "i",
            "space",
            "y",
            "shift-enter",
            "shift-enter",
            "o",
            "backspace",
            "backspace",
            "backspace",
            "cmd-a",
            "backspace",
            "/",
            "m",
            "backspace",
            "backspace",
        ] {
            let recording = record(&mut window.cx, LONG_QUIET, |cx| press(cx, keystroke));
            recording.assert_direct(keystroke);
        }
        for _ in 0..14 {
            let recording = record(&mut window.cx, QUIET, |cx| press(cx, "shift-enter"));
            recording.assert_direct("a line more than fits");
        }
    });
}

#[test]
fn the_caret_goes_with_the_letters() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        stream(&window, "Done.");
        end_turn(&window.launcher.agent());
        settle(&mut window);
        press(&mut window.cx, "a");
        settle(&mut window);
        for keystroke in [
            "h",
            "i",
            "space",
            "y",
            "left",
            "right",
            "backspace",
            "cmd-a",
        ] {
            let recording = record(&mut window.cx, QUIET, |cx| press(cx, keystroke));
            recording.assert_fills_direct(keystroke);
            let carets = recording
                .0
                .iter()
                .map(|frame| frame.caret_in("thread-composer"))
                .collect::<Vec<_>>();
            assert!(
                carets.iter().all(Option::is_some),
                "{keystroke}: the caret is always there: {carets:?}"
            );
            assert!(
                recording.0.len() <= 2,
                "{keystroke}: the letters and the caret change in one frame: {carets:?}"
            );
        }
    });
}

#[test]
fn what_is_under_the_mouse_is_marked_in_one_step() {
    run(SEEDS, async |cx| {
        let mut window = with_a_change(1900., cx).await;
        let first = window.active().expect("a session");
        let second = add_session(
            &window.view,
            Harness::ClaudeCode,
            "other work",
            &mut window.cx,
        );
        end_turn(&window.launcher.agent());
        window.draw();
        settle(&mut window);
        click(&mut window.cx, &row(first));
        settle(&mut window);
        click(&mut window.cx, "toggle-review");
        settle(&mut window);
        for name in [
            &row(first),
            &row(second),
            "agents-session-header",
            "toggle-review",
            "browse-session-files",
            "open-session-folder",
            "close-session",
            "inspector-changes-tab",
            "inspector-change-0",
            "inspector-change-name-0",
            "thread-composer",
        ] {
            // From a place without a tooltip, which would go before the next one comes.
            point_at(&mut window.cx, "agents-window-content");
            record(&mut window.cx, TOOLTIP_QUIET, |_| {});
            let recording = record(&mut window.cx, TOOLTIP_QUIET, |cx| point_at(cx, name));
            recording.assert_direct(&format!("the mouse on {name}"));
            recording.assert_fills_direct(&format!("the mouse on {name}"));
        }
    });
}

#[test]
fn a_long_word_wraps_in_the_composer_without_a_detour() {
    run(0..1, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        for _ in 0..230 {
            let recording = record(&mut window.cx, Duration::from_millis(16), |cx| {
                press(cx, "w")
            });
            recording.assert_direct("w");
        }
    });
}

#[test]
fn the_files_after_an_at_sign_stay_while_typing() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        for keystroke in ["@", "m", "a", "backspace", "backspace"] {
            let recording = record(&mut window.cx, LONG_QUIET, |cx| press(cx, keystroke));
            recording.assert_steady(keystroke);
        }
    });
}

#[test]
fn sending_a_message_goes_straight_to_its_result() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        stream(&window, "Done.");
        end_turn(&window.launcher.agent());
        settle(&mut window);
        for keystroke in ["g", "o"] {
            press(&mut window.cx, keystroke);
        }
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |cx| press(cx, "enter"));
        recording.assert_steady("enter");
        assert_no_empty_rows(&recording, "enter");
    });
}

#[test]
fn switching_between_running_sessions_shows_only_the_two() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        let first = window.active().expect("a session");
        stream(&window, &"A paragraph of **the first**.\n\n".repeat(60));
        // The rate of a running turn is another one each time it is drawn.
        end_turn(&window.launcher.agent());
        settle(&mut window);
        let second = add_session(
            &window.view,
            Harness::ClaudeCode,
            "other work",
            &mut window.cx,
        );
        stream(&window, &"The `second` answer.\n\n".repeat(60));
        end_turn(&window.launcher.agent());
        window.draw();
        settle(&mut window);
        for id in [first, second, first] {
            let recording = record(&mut window.cx, LONG_QUIET, |cx| click(cx, &row(id)));
            recording.assert_direct("a click on the other session");
        }
    });
}

const LONG_ANSWER: &str = "It builds **again**.\n\nThe `cache` was stale.";

/// Replays a conversation with an edit once `loads` says so.
fn slow_to_load(
    loads: Arc<parking_lot::Mutex<Option<(FakeAgentHandle, Value)>>>,
) -> Arc<FakeLauncher> {
    agent(Harness::ClaudeCode, move |message, agent| {
        let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
        match method(message) {
            Some("session/load") => {
                *loads.lock() = Some((agent.clone(), message.clone()));
                true
            }
            Some("session/prompt") => {
                converse(agent, session_id);
                agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                true
            }
            _ => false,
        }
    })
}

fn converse(agent: &FakeAgentHandle, session_id: &str) {
    say(
        agent,
        session_id,
        "agent_thought_chunk",
        "The cache is suspicious.",
    );
    agent.update(session_id, edit("edit", &lines(0..4), &lines(0..6)));
    say(agent, session_id, "agent_message_chunk", LONG_ANSWER);
}

fn finish_load(loads: &parking_lot::Mutex<Option<(FakeAgentHandle, Value)>>) {
    let (agent, message) = loads.lock().take().expect("the session is loaded");
    let session_id = message["params"]["sessionId"].as_str().unwrap_or_default();
    say(&agent, session_id, "user_message_chunk", "fix the build");
    converse(&agent, session_id);
    agent.respond(&message["id"], json!({}));
}

/// Opens a window that knows a finished session only from before, beside a new running one.
async fn with_stored_session(
    loads: &Arc<parking_lot::Mutex<Option<(FakeAgentHandle, Value)>>>,
    cx: &mut TestAppContext,
) -> (TestWindow, ThreadId) {
    let app_state = app(cx).await;
    let mut window = open(app_state, slow_to_load(loads.clone()), cx);
    let id = add_session(
        &window.view,
        Harness::ClaudeCode,
        "fix the build",
        &mut window.cx,
    );
    window.draw();
    settle(&mut window);
    let mut window = restart(window, slow_to_load(loads.clone()));
    add_session(
        &window.view,
        Harness::ClaudeCode,
        "other work",
        &mut window.cx,
    );
    window.draw();
    settle(&mut window);
    (window, id)
}

#[test]
fn a_stored_session_opens_without_an_empty_page() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        let recording = record(&mut window.cx, LONG_QUIET, |cx| click(cx, &row(id)));
        let is_blank = recording
            .0
            .iter()
            .map(|frame| frame.text_in("agents-window-content").is_empty())
            .collect::<Vec<_>>();
        assert!(
            !is_blank.contains(&true),
            "frames without a session: {is_blank:?}"
        );
        assert_no_empty_rows(&recording, "opening a stored session");
        let last = recording.0.last().expect("a frame");
        assert!(
            last.text_in("agents-window-content")
                .contains("Thecachewasstale."),
            "the end of the conversation shows before the agent has loaded it"
        );
    });
}

#[test]
fn the_buttons_of_a_session_stay_while_a_stored_one_opens() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        let recording = record(&mut window.cx, LONG_QUIET, |cx| click(cx, &row(id)));
        for button in [
            "toggle-review",
            "browse-session-files",
            "open-session-folder",
            "close-session",
        ] {
            let is_shown = recording
                .0
                .iter()
                .map(|frame| frame.place(button).is_some())
                .collect::<Vec<_>>();
            assert!(
                !is_shown.contains(&false),
                "frames with {button}: {is_shown:?}"
            );
        }
    });
}

#[test]
fn stepping_to_a_stored_session_shows_no_empty_page() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        let recording = record(&mut window.cx, LONG_QUIET, |cx| press(cx, "cmd-}"));
        assert_eq!(window.active(), Some(id));
        let is_blank = recording
            .0
            .iter()
            .map(|frame| frame.text_in("agents-window-content").is_empty())
            .collect::<Vec<_>>();
        assert!(
            !is_blank.contains(&true),
            "frames without a session: {is_blank:?}"
        );
        let last = recording.0.last().expect("a frame");
        assert!(
            last.text_in("agents-window-content")
                .contains("Thecachewasstale."),
            "the session the user rests on is read"
        );
    });
}

#[test]
fn the_conversation_left_on_screen_takes_no_input() {
    run(0..1, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        let previous = window.active().expect("a session");
        let old_agent = window.launcher.agent();
        let session_id = requests(&window.launcher, "session/prompt")
            .last()
            .map(|prompt| prompt["sessionId"].clone())
            .expect("the session was prompted");
        old_agent.ask(
            "ask-1",
            "session/request_permission",
            json!({"sessionId": session_id, "toolCall": {"toolCallId": "edit"}, "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}),
        );
        settle(&mut window);
        let received = old_agent.received.lock().len();

        window.press("cmd-}");
        assert_eq!(window.active(), Some(id));
        let is_held = |window: &mut TestWindow| {
            Frame::take(&mut window.cx)
                .place("permission-option-0-0")
                .is_some()
        };
        assert!(is_held(&mut window), "the last conversation is on screen");
        for keystrokes in ["cmd-y", "cmd-.", "escape"] {
            window.press(keystrokes);
        }
        for button in [
            "permission-option-0-0",
            "toggle-review",
            "browse-session-files",
            "thread-composer",
        ] {
            click(&mut window.cx, button);
            window.draw();
            assert_eq!(
                old_agent.received.lock().len(),
                received,
                "a click on {button} reached the agent of the last session"
            );
        }
        assert!(is_held(&mut window), "all of it came before the session");
        window.press("h i enter");

        assert_eq!(
            old_agent.received.lock().len(),
            received,
            "nothing reached the agent of the last session"
        );
        window.view.read_with(&window.cx, |this, cx| {
            let view = this.session(previous).expect("it still runs").view.read(cx);
            assert!(!view.review_open);
            assert_eq!(view.composer().read(cx).text(cx), "");
        });
    });
}

/// The text of the last prompt an agent got, and what is in the shown composer.
fn sent_and_written(window: &TestWindow) -> (Option<String>, String) {
    let sent = requests(&window.launcher, "session/prompt")
        .last()
        .and_then(|prompt| Some(prompt["prompt"][0]["text"].as_str()?.to_string()));
    let written = window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("the session is shown");
        session.view.read(cx).composer().read(cx).text(cx)
    });
    (sent, written)
}

#[test]
fn what_is_typed_while_a_session_opens_is_written_there() {
    for opens in ["cmd-}", "a click"] {
        run(SEEDS, async |cx| {
            let loads = Arc::default();
            let (mut window, id) = with_stored_session(&loads, cx).await;
            // Nothing runs between the keys, so the session has no composer for any of them.
            if opens == "cmd-}" {
                press(&mut window.cx, opens);
            } else {
                click(&mut window.cx, &row(id));
            }
            for keystroke in ["h", "o", "backspace", "i"] {
                press(&mut window.cx, keystroke);
            }
            settle(&mut window);
            assert_eq!(window.active(), Some(id));
            assert_eq!(
                sent_and_written(&window),
                (Some("other work".into()), "hi".into()),
                "after {opens}"
            );
        });
    }
}

#[test]
fn a_message_sent_while_a_session_opens_waits_for_it() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, _) = with_stored_session(&loads, cx).await;
        press(&mut window.cx, "cmd-}");
        for keystroke in ["h", "i", "enter", "y", "o"] {
            press(&mut window.cx, keystroke);
        }
        settle(&mut window);
        assert_eq!(
            sent_and_written(&window),
            (Some("other work".into()), "yo".into()),
            "the session is not there yet"
        );
        finish_load(&loads);
        settle(&mut window);
        assert_eq!(sent_and_written(&window), (Some("hi".into()), "yo".into()));
    });
}

#[test]
fn a_message_sent_while_a_session_opens_stays_there_if_it_cannot_start() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        let fs = window.app_state.fs.clone();
        fs.remove_dir(
            Path::new("/code/app"),
            fs::RemoveOptions {
                recursive: true,
                ignore_if_not_exists: false,
            },
        )
        .await
        .expect("the folder can be deleted");
        press(&mut window.cx, "cmd-}");
        for keystroke in ["h", "i", "enter", "y", "o"] {
            press(&mut window.cx, keystroke);
        }
        settle(&mut window);
        assert_eq!(window.active(), Some(id));
        assert_eq!(
            sent_and_written(&window),
            (Some("other work".into()), "hi\nyo".into()),
            "nobody takes the message"
        );
    });
}

#[test]
fn what_is_pasted_while_a_session_opens_goes_with_the_message() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, _) = with_stored_session(&loads, cx).await;
        window
            .cx
            .write_to_clipboard(ClipboardItem::new_string("a long text".into()));
        for keystroke in ["cmd-}", "cmd-v", "space"] {
            press(&mut window.cx, keystroke);
        }
        let image = Image::from_bytes(ImageFormat::Png, b"a screenshot".to_vec());
        window
            .cx
            .write_to_clipboard(ClipboardItem::new_image(&image));
        for keystroke in ["cmd-v", "enter"] {
            press(&mut window.cx, keystroke);
        }
        settle(&mut window);
        finish_load(&loads);
        settle(&mut window);
        let prompts = requests(&window.launcher, "session/prompt");
        let content = prompts
            .last()
            .and_then(|prompt| prompt["prompt"].as_array())
            .expect("the message was sent");
        assert!(
            content
                .iter()
                .any(|block| block["text"] == "a long text [Image #1]"),
            "{content:?}"
        );
        assert!(
            content.iter().any(|block| block["type"] == "image"),
            "{content:?}"
        );
    });
}

#[test]
fn what_is_typed_in_a_session_the_user_leaves_is_kept_there() {
    run(0..1, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        for keystroke in ["cmd-}", "h", "i", "cmd-}"] {
            press(&mut window.cx, keystroke);
        }
        settle(&mut window);
        assert_ne!(window.active(), Some(id));
        click(&mut window.cx, &row(id));
        settle(&mut window);
        assert_eq!(sent_and_written(&window).1, "hi");
    });
}

#[test]
fn the_loaded_conversation_takes_the_place_of_the_stored_one_unseen() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        click(&mut window.cx, &row(id));
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |_| finish_load(&loads));
        assert_no_empty_rows(&recording, "the loaded conversation");
        assert_stays(&recording, "agents-window-content", "Thecachewasstale.");
        recording.assert_steady("the loaded conversation");
    });
}

#[test]
fn the_sidebar_keeps_a_sessions_line_counts_while_it_loads() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        let row = row(id);
        assert!(
            tooltip_of(&mut window.cx, &row).contains("+2"),
            "the counts are stored"
        );
        record(&mut window.cx, LONG_QUIET, |cx| click(cx, &row));
        assert!(
            tooltip_of(&mut window.cx, &row).contains("+2"),
            "while the session loads"
        );
        record(&mut window.cx, LONG_QUIET, |_| finish_load(&loads));
        assert!(
            tooltip_of(&mut window.cx, &row).contains("+2"),
            "once it is loaded"
        );
    });
}

/// What the tooltip of the element says, once the mouse has come to rest on it.
fn tooltip_of(cx: &mut VisualTestContext, name: &str) -> String {
    let bounds = cx
        .debug_bounds_with_prefix(name)
        .into_iter()
        .find(|(painted, _)| painted == name)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("{name} is painted"));
    let outside = gpui::point(bounds.right() + px(400.), bounds.center().y);
    for position in [outside, bounds.center()] {
        cx.simulate_mouse_move(position, None::<MouseButton>, Modifiers::none());
        cx.run_until_parked();
    }
    cx.executor().advance_clock(TOOLTIP_QUIET);
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let text = Frame::take(cx).text_in("thread-item-tooltip");
    cx.simulate_mouse_move(outside, None::<MouseButton>, Modifiers::none());
    cx.run_until_parked();
    text
}

#[test]
fn a_thought_opened_while_a_session_loads_stays_open() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        click(&mut window.cx, &row(id));
        settle(&mut window);
        click(&mut window.cx, "thread-thought-1");
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |_| finish_load(&loads));
        for frame in &recording.0 {
            assert!(
                frame
                    .text_in("thread-thought-body-1")
                    .contains("Thecacheissuspicious."),
                "the thought is open in every frame"
            );
        }
    });
}

#[test]
fn a_session_that_moves_up_the_list_does_not_scroll_it() {
    run(SEEDS, async |cx| {
        let app_state = app(cx).await;
        let mut window = open(app_state, agent(Harness::ClaudeCode, |_, _| false), cx);
        let project: Arc<Path> = Path::new("/code/app").into();
        let ids = (0..60).map(|_| ThreadId::new()).collect::<Vec<_>>();
        let now = Utc::now();
        let stored = |index: usize, minutes: i64| ThreadMetadata {
            id: ids[index],
            session_id: format!("stored-{index}").into(),
            harness: Harness::ClaudeCode,
            title: Some(format!("Session {index}").into()),
            title_override: None,
            directory: project.to_path_buf(),
            project: project.clone(),
            branch: None,
            is_linked_worktree: false,
            created_at: now - Age::minutes(1000),
            interacted_at: now - Age::minutes(minutes),
            archived: false,
            choices: Vec::new(),
            lines_added: 0,
            lines_removed: 0,
            draft: None,
        };
        let store = window
            .view
            .read_with(&window.cx, |this, _| this.store.clone());
        store.update(&mut window.cx, |store, cx| {
            for index in 0..ids.len() {
                store.save(stored(index, 10 + index as i64), cx);
            }
        });
        window.draw();
        settle(&mut window);
        let sidebar = window.sidebar();
        window
            .cx
            .update(|_, cx| scroll_list(&sidebar, px(400.), cx));
        window.draw();
        settle(&mut window);

        let visible = |frame: &Frame| {
            ids.iter()
                .map(|id| frame.place(&row(*id)))
                .collect::<Vec<_>>()
        };
        let before = visible(&Frame::take(&mut window.cx));
        assert_eq!(before[0], None, "the list is scrolled");
        let recording = record(&mut window.cx, LONG_QUIET, |cx| {
            store.update(cx, |store, cx| store.save(stored(50, 1), cx));
        });
        recording.assert_steady("a session goes to the top");
        for frame in &recording.0 {
            let after = visible(frame);
            for (index, (before, after)) in before.iter().zip(&after).enumerate() {
                if let (Some(before), Some(after)) = (before, after)
                    && index != 50
                {
                    assert!(
                        (before[1] - after[1]).abs() <= 1,
                        "session {index} moved from {before:?} to {after:?}"
                    );
                }
            }
            assert!(
                before
                    .iter()
                    .zip(&after)
                    .filter(|(before, after)| before.is_some() && after.is_some())
                    .count()
                    > 5,
                "the same sessions are in sight"
            );
        }
    });
}

/// A session at rest that changed one file, in a window of this width.
async fn with_a_change(width: f32, cx: &mut TestAppContext) -> TestWindow {
    let mut window = working(Harness::ClaudeCode, cx).await;
    window.cx.simulate_resize(size(px(width), px(900.)));
    window
        .app_state
        .fs
        .as_fake()
        .insert_file("/code/app/src/main.rs", lines(0..6).into_bytes())
        .await;
    update(&window, edit("edit", &lines(0..4), &lines(0..6)));
    stream(&window, &"A paragraph of the answer.\n\n".repeat(40));
    end_turn(&window.launcher.agent());
    settle(&mut window);
    window
}

/// Whether `name` has its own solid island in every frame it is in.
#[track_caller]
fn assert_has_an_island(recording: &Recording, name: &str) {
    let fills = recording
        .0
        .iter()
        .filter(|frame| frame.place(name).is_some())
        .map(|frame| frame.fill_of(name))
        .collect::<Vec<_>>();
    let settled = fills.last().copied().unwrap_or_default();
    assert!(settled > 0, "{name} is an island in the end: {fills:?}");
    assert!(
        fills.iter().all(|fill| *fill == settled),
        "the window behind {name} shows through: {fills:?}"
    );
}

#[test]
fn an_opening_panel_leaves_no_hole_in_the_window() {
    run_moving(0..1, async |cx| {
        let mut window = with_a_change(1900., cx).await;
        let opened = record(&mut window.cx, QUIET, |cx| click(cx, "toggle-review"));
        assert!(opened.0.len() > 3, "the panel comes in over several frames");
        assert_has_an_island(&opened, "review-slot");
        record(&mut window.cx, QUIET, |cx| press(cx, "cmd-shift-r"));
        let reopened = record(&mut window.cx, QUIET, |cx| press(cx, "cmd-shift-r"));
        assert_has_an_island(&reopened, "review-slot");

        record(&mut window.cx, QUIET, |cx| press(cx, "cmd-alt-j"));
        let sidebar = record(&mut window.cx, QUIET, |cx| press(cx, "cmd-alt-j"));
        assert!(
            sidebar.0.len() > 3,
            "the sidebar comes in over several frames"
        );
        // The sidebar has no island of its own: the window's frame shows behind it.
        assert_has_an_island(&sidebar, "agents-window-frame");
    });
}

#[test]
fn an_opening_panel_has_its_files_from_the_first_frame_on() {
    run(SEEDS, async |cx| {
        let mut window = with_a_change(1900., cx).await;
        let opened = record(&mut window.cx, QUIET, |cx| click(cx, "toggle-review"));
        let has_files = opened
            .0
            .iter()
            .filter(|frame| frame.place("review-slot").is_some())
            .map(|frame| frame.place("inspector-tree-README.md").is_some())
            .collect::<Vec<_>>();
        assert!(
            !has_files.is_empty() && !has_files.contains(&false),
            "frames with the files: {has_files:?}"
        );
    });
}

/// Tests draw again at once when a frame turns out to be out of date, so a recording has only
/// the second one. On screen both would show.
#[test]
fn the_panel_has_its_width_the_first_time_it_is_drawn() {
    for width in [900., 1020.] {
        run(0..1, async |cx| {
            let mut window = with_a_change(width, cx).await;
            let view = window.view.read_with(&window.cx, |this, _| {
                this.active_session().expect("a session").view.clone()
            });
            for keystroke in ["cmd-shift-r", "cmd-alt-j", "cmd-alt-j"] {
                view.update(&mut window.cx, |view, _| view.placements.clear());
                press(&mut window.cx, keystroke);
                settle(&mut window);
                let placements = view.read_with(&window.cx, |view, _| view.placements.clone());
                assert!(!placements.is_empty(), "{keystroke} at {width} draws it");
                assert!(
                    placements
                        .iter()
                        .all(|placement| Some(placement) == placements.last()),
                    "{keystroke} at {width}: {placements:?}"
                );
            }
        });
    }
}

#[test]
fn the_panels_open_and_close_in_one_step() {
    // The last width is one at which the changes cover the conversation, but only beside the
    // sidebar.
    for width in [1900., 900., 1020.] {
        run(0..2, async |cx| {
            let mut window = with_a_change(width, cx).await;
            for keystroke in [
                "cmd-shift-r", // the changes open for the first time
                "cmd-alt-j",
                "cmd-alt-j",
                "cmd-shift-r",
                "cmd-shift-r",
                "cmd-shift-r",
            ] {
                let recording = record(&mut window.cx, LONG_QUIET, |cx| press(cx, keystroke));
                assert!(recording.0.len() > 1, "{keystroke} does something");
                recording.assert_direct(&format!("{keystroke} at {width}"));
            }
            for button in ["toggle-review", "toggle-review", "browse-session-files"] {
                let recording = record(&mut window.cx, LONG_QUIET, |cx| click(cx, button));
                recording.assert_direct(&format!("{button} at {width}"));
            }
        });
    }
}

#[test]
fn a_file_opened_in_the_panel_takes_the_place_of_the_changes_at_once() {
    run(SEEDS, async |cx| {
        let mut window = with_a_change(1900., cx).await;
        click(&mut window.cx, "toggle-review");
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |cx| {
            click(cx, "inspector-change-name-0")
        });
        for frame in &recording.0 {
            assert!(
                frame.place("inspector-changes").is_some()
                    || !frame.text_in("inspector-file-body").is_empty(),
                "the panel is never empty"
            );
        }
        let last = recording.0.last().expect("a frame");
        assert!(last.text_in("inspector-file-body").contains("line5"));

        for tab in [
            "inspector-changes-tab",
            "inspector-file-tab-0",
            "inspector-close-tab-0",
            "inspector-change-0",
            "inspector-change-0",
        ] {
            let recording = record(&mut window.cx, LONG_QUIET, |cx| click(cx, tab));
            recording.assert_direct(tab);
        }
    });
}

#[test]
fn a_file_the_agent_changes_stays_in_its_place_in_the_panel() {
    run(SEEDS, async |cx| {
        let mut window = with_a_change(1900., cx).await;
        click(&mut window.cx, "toggle-review");
        settle(&mut window);
        click(&mut window.cx, "inspector-change-name-0");
        settle(&mut window);
        window
            .app_state
            .fs
            .as_fake()
            .insert_file("/code/app/src/main.rs", lines(0..8).into_bytes())
            .await;
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", edit("edit", &lines(0..4), &lines(0..8)));
        });
        assert_stays(&recording, "inspector-file-body", "line5");
        recording.assert_steady("the open file is written");
        let last = recording.0.last().expect("a frame");
        assert!(last.text_in("inspector-file-body").contains("line7"));
    });
}

#[test]
fn a_file_the_agent_changes_stays_where_the_user_scrolled_it() {
    run(SEEDS, async |cx| {
        let mut window = with_a_change(1900., cx).await;
        let fs = window.app_state.fs.clone();
        let write = async |count: usize| {
            fs.as_fake()
                .insert_file("/code/app/src/main.rs", lines(0..count).into_bytes())
                .await;
        };
        write(300).await;
        click(&mut window.cx, "toggle-review");
        settle(&mut window);
        click(&mut window.cx, "inspector-change-name-0");
        settle(&mut window);
        let first = Frame::take(&mut window.cx).text_in("inspector-file-body");
        let position = window.expect_bounds("inspector-file-body").center();
        window.cx.simulate_event(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
            ..Default::default()
        });
        settle(&mut window);
        let before = Frame::take(&mut window.cx).text_in("inspector-file-body");
        assert_ne!(before, first, "it is scrolled");
        write(302).await;
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window
                .launcher
                .agent()
                .update("s", edit("edit", &lines(0..300), &lines(0..302)));
        });
        for frame in &recording.0 {
            assert_eq!(frame.text_in("inspector-file-body"), before);
        }
    });
}

#[test]
fn opening_a_failed_session_again_keeps_its_conversation_on_screen() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        window.view.update(&mut window.cx, |this, cx| {
            for (_, command) in &mut this.installed {
                *command = None;
            }
            cx.notify();
        });
        window.draw();
        click(&mut window.cx, &row(id));
        settle(&mut window);
        assert!(
            Frame::take(&mut window.cx)
                .place("thread-failure")
                .is_some(),
            "the stored session failed to open"
        );
        install_every_harness(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |cx| click(cx, &row(id)));
        assert_stays(&recording, "agents-window-content", "Thecachewasstale.");
    });
}

#[test]
fn choosing_another_folder_keeps_the_checkout_button() {
    run(SEEDS, async |cx| {
        let app_state = app(cx).await;
        let fs = app_state.fs.as_fake();
        fs.insert_tree("/code/app", json!({".git": {}, "main.rs": ""}))
            .await;
        fs.insert_tree("/code/other", json!({".git": {}, "main.rs": ""}))
            .await;
        let mut window = open(app_state, silent_agent(), cx);
        window.view.update(&mut window.cx, |this, cx| {
            this.add_folders(
                vec![PathBuf::from("/code/app"), PathBuf::from("/code/other")],
                cx,
            )
        });
        window.draw();
        settle(&mut window);
        assert!(
            Frame::take(&mut window.cx)
                .place("agent-checkout")
                .is_some(),
            "the chosen folder is in a repository"
        );
        click(&mut window.cx, "agent-folder");
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |cx| {
            click(cx, "MENU_ITEM-/code/other")
        });
        assert_stays(&recording, "agent-checkout", "Local");
    });
}

#[test]
fn the_session_switcher_keeps_the_conversation_while_a_stored_session_opens() {
    run(SEEDS, async |cx| {
        let loads = Arc::default();
        let (mut window, id) = with_stored_session(&loads, cx).await;
        let opened = record(&mut window.cx, LONG_QUIET, |cx| {
            cx.simulate_modifiers_change(Modifiers::control());
            press(cx, "ctrl-tab");
        });
        assert_eq!(window.active(), Some(id));
        for (index, frame) in opened.0.iter().enumerate() {
            assert!(
                !frame.text_in("agents-window-content").is_empty(),
                "frame {index} shows an empty window behind the switcher"
            );
        }
        let confirmed = record(&mut window.cx, LONG_QUIET, |cx| {
            cx.simulate_modifiers_change(Modifiers::none());
        });
        assert_eq!(window.active(), Some(id));
        for (index, frame) in confirmed.0.iter().enumerate() {
            assert!(
                !frame.text_in("agents-window-content").is_empty(),
                "frame {index} shows an empty window while the session opens"
            );
        }
        assert_stays(&confirmed, "agents-window-content", "Thecachewasstale.");
    });
}

#[test]
fn the_sidebar_marks_a_question_in_the_frame_it_asks() {
    run(SEEDS, async |cx| {
        let mut window = working(Harness::ClaudeCode, cx).await;
        let id = window.active().expect("a session");
        update(
            &window,
            json!({"sessionUpdate": "tool_call", "toolCallId": "run", "title": "cargo test",
                "kind": "execute", "status": "pending"}),
        );
        settle(&mut window);
        let recording = record(&mut window.cx, LONG_QUIET, |_| {
            window.launcher.agent().ask(
                "permission",
                "session/request_permission",
                json!({"sessionId": "s", "toolCall": {"toolCallId": "run"}, "options": [
                    {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                    {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}),
            );
        });
        let waiting = format!("agent-session-attention-{id}");
        let running = format!("agent-session-snake-{id}");
        let mut saw_question = false;
        for (index, frame) in recording.0.iter().enumerate() {
            if frame.place("permission-option-0-0").is_some() {
                saw_question = true;
                assert!(
                    frame.place(&waiting).is_some(),
                    "frame {index} shows the question before the sidebar marks it"
                );
                assert!(
                    frame.place(&running).is_none(),
                    "frame {index} still marks the session as running"
                );
            }
        }
        assert!(saw_question, "a frame shows the question");
    });
}
