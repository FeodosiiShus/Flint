use crate::thread::diff_place::SourcePlace;
use std::{path::PathBuf, rc::Rc, sync::Arc};

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};

use gpui::{
    Bounds, Context, Entity, IntoElement, Modifiers, MouseButton, Render, ScrollDelta,
    ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, Window, point, size,
};
use serde_json::json;
use ui::prelude::*;

use super::{OUTPUT_VISIBLE_LINES, PreparedDiff, output::OutputScrollArea, render_diff_card};
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeLauncher, method},
    },
    harness::Harness,
    thread::{AgentThread, DiffLine, FileDiff, StartOptions, ThreadEntry, ToolEntry},
    thread_view::ThreadView,
    usage::{UsageEnvironment, UsageMonitor, UsageSources, tests::FakeCommands},
};

fn init_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        workspace::AppState::test(cx);
    });
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn changed_file(tag: &str, change: &str) -> FileDiff {
    let mut old = String::new();
    let mut new = String::new();
    for number in 0..40 {
        let line = format!("{tag} line {number}");
        old.push_str(&line);
        old.push('\n');
        if number == 2 || number == 34 {
            new.push_str(change);
        } else {
            new.push_str(&line);
        }
        new.push('\n');
    }
    FileDiff {
        path: PathBuf::from("/code/app/file.rs"),
        old_text: Some(old),
        new_text: new,
    }
}

fn prepared(file: FileDiff) -> Rc<PreparedDiff> {
    let lines: Arc<[DiffLine]> = file.lines().into();
    let place = SourcePlace::of(&file, Some(0));
    PreparedDiff::with_file(lines, Arc::new(file), place)
}

struct DiffHarness {
    diff: Rc<PreparedDiff>,
}

impl Render for DiffHarness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(render_diff_card("diff", &self.diff, window, cx))
    }
}

#[gpui::test]
async fn an_expanded_diff_follows_a_new_source(cx: &mut TestAppContext) {
    init_theme(cx);
    let diff = prepared(changed_file("one", "one changed"));
    let (view, cx) = cx.add_window_view(|_, _| DiffHarness { diff });
    draw(cx);

    let gaps = cx.debug_bounds_with_prefix("diff-gap-");
    assert_eq!(gaps.len(), 1, "one gap between the hunks");
    cx.simulate_click(gaps[0].1.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds_with_prefix("diff-gap-").is_empty());
    draw(cx);
    assert!(
        cx.debug_bounds_with_prefix("diff-gap-").is_empty(),
        "the gap stays open while the source is the same"
    );

    let next = prepared(changed_file("two", "two changed"));
    view.update(cx, |this, cx| {
        this.diff = next;
        cx.notify();
    });
    draw(cx);
    assert_eq!(
        cx.debug_bounds_with_prefix("diff-gap-").len(),
        1,
        "a new source starts with its gaps closed"
    );
}

fn three_hunks_file() -> FileDiff {
    let line = |number: usize| format!("line {number}\n");
    let old: String = (0..90).map(line).collect();
    let new: String = (0..90)
        .map(|number| {
            if matches!(number, 5 | 45 | 85) {
                format!("changed {number}\n")
            } else {
                line(number)
            }
        })
        .collect();
    FileDiff {
        path: PathBuf::from("/code/app/file.rs"),
        old_text: Some(old),
        new_text: new,
    }
}

#[gpui::test]
async fn opening_each_gap_of_a_diff_works_in_turn(cx: &mut TestAppContext) {
    init_theme(cx);
    let diff = prepared(three_hunks_file());
    let (_, cx) = cx.add_window_view(|_, _| DiffHarness { diff });
    cx.simulate_resize(size(px(1000.), px(2000.)));
    draw(cx);

    let mut gaps = cx.debug_bounds_with_prefix("diff-gap-");
    assert_eq!(gaps.len(), 2, "two gaps between three hunks");
    gaps.sort_by_key(|(_, bounds)| bounds.top());
    cx.simulate_click(gaps[0].1.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    let remaining = cx.debug_bounds_with_prefix("diff-gap-");
    assert_eq!(remaining.len(), 1, "the upper gap opens");

    cx.simulate_click(remaining[0].1.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds_with_prefix("diff-gap-").is_empty(),
        "the lower gap opens after the upper one"
    );
}

#[gpui::test]
async fn a_hunk_without_a_place_shows_an_ellipsis(cx: &mut TestAppContext) {
    init_theme(cx);
    let lines: Arc<[DiffLine]> = vec![
        DiffLine::Hunk("@@".into()),
        DiffLine::Context("one".into()),
        DiffLine::Hunk("@@".into()),
        DiffLine::Context("two".into()),
    ]
    .into();
    let diff = PreparedDiff::new(lines);
    let (_, cx) = cx.add_window_view(|_, _| DiffHarness { diff });
    draw(cx);
    let ellipsis = cx
        .debug_bounds("diff-ellipsis")
        .expect("a hunk without a place shows ⋯");
    assert!(ellipsis.size.width > px(0.) && ellipsis.size.height > px(0.));
}

struct OutputHarness {
    id: &'static str,
    version: usize,
    running: bool,
    lines: usize,
}

impl Render for OutputHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row_height = px(14.);
        let content = v_flex()
            .w_full()
            .min_w_0()
            .children((0..self.lines).map(|index| {
                div()
                    .debug_selector(move || format!("output-line-{index}"))
                    .w_full()
                    .h(row_height)
                    .child(format!("line {index}"))
            }))
            .into_any_element();
        div().size_full().child(OutputScrollArea {
            id: SharedString::new_static(self.id),
            version: self.version,
            running: self.running,
            content,
            handle_slot: None,
        })
    }
}

fn output_line(cx: &mut VisualTestContext, index: usize) -> Bounds<Pixels> {
    let selector = format!("output-line-{index}");
    cx.debug_bounds_with_prefix(&selector)
        .into_iter()
        .find(|(name, _)| *name == selector)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("line {index} is painted"))
}

#[gpui::test]
async fn a_long_output_scrolls_with_the_wheel(cx: &mut TestAppContext) {
    init_theme(cx);
    let (_, cx) = cx.add_window_view(|_, _| OutputHarness {
        id: "wheel",
        version: 1,
        running: false,
        lines: OUTPUT_VISIBLE_LINES * 3,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-wheel")
        .expect("the output area");
    let before = output_line(cx, 0);
    assert!(
        before.top() >= area.top() - px(1.) && before.top() < area.bottom(),
        "{before:?} in {area:?}"
    );

    cx.simulate_event(ScrollWheelEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    let after = output_line(cx, 0);
    assert!(
        after.top() < before.top() - px(50.),
        "the wheel scrolls the output: {before:?} -> {after:?}"
    );
}

#[gpui::test]
async fn an_output_that_runs_follows_its_end(cx: &mut TestAppContext) {
    init_theme(cx);
    let lines = OUTPUT_VISIBLE_LINES * 3;
    let (view, cx) = cx.add_window_view(|_, _| OutputHarness {
        id: "running",
        version: 1,
        running: true,
        lines,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-running")
        .expect("the output area");
    let last = output_line(cx, lines - 1);
    assert!(
        last.top() >= area.top() && last.bottom() <= area.bottom() + px(1.),
        "the end shows while it runs: {last:?} in {area:?}"
    );

    let lines = lines + 2;
    view.update(cx, |this, cx| {
        this.version = 2;
        this.lines = lines;
        cx.notify();
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-running")
        .expect("the output area");
    let last = output_line(cx, lines - 1);
    assert!(
        last.top() >= area.top() && last.bottom() <= area.bottom() + px(1.),
        "the end still shows as it grows: {last:?} in {area:?}"
    );
}

struct OuterWheelHarness {
    lines: usize,
}

impl Render for OuterWheelHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row_height = px(14.);
        let content = v_flex()
            .w_full()
            .min_w_0()
            .children((0..self.lines).map(|index| {
                div()
                    .debug_selector(move || format!("output-line-{index}"))
                    .w_full()
                    .h(row_height)
                    .child(format!("line {index}"))
            }))
            .into_any_element();
        div().size_full().child(
            div()
                .id("wheel-outer")
                .w_full()
                .h(px(120.))
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .child(OutputScrollArea {
                            id: SharedString::new_static("outer-wheel"),
                            version: 1,
                            running: false,
                            content,
                            handle_slot: None,
                        })
                        .child(
                            div()
                                .debug_selector(|| "wheel-after".into())
                                .h(px(80.))
                                .child("after"),
                        ),
                ),
        )
    }
}

#[gpui::test]
async fn a_wheel_over_output_scrolls_only_it_until_its_end(cx: &mut TestAppContext) {
    init_theme(cx);
    let (_, cx) = cx.add_window_view(|_, _| OuterWheelHarness {
        lines: OUTPUT_VISIBLE_LINES * 3,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-outer-wheel")
        .expect("the output");
    let before_line = output_line(cx, 0);
    let before_after = cx.debug_bounds("wheel-after").expect("what follows");
    let wheel = point(area.left() + px(40.), area.top() + px(20.));
    cx.simulate_event(ScrollWheelEvent {
        position: wheel,
        delta: ScrollDelta::Pixels(point(px(0.), px(-50.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    assert!(output_line(cx, 0).top() < before_line.top() - px(20.));
    assert_eq!(
        cx.debug_bounds("wheel-after").expect("what follows").top(),
        before_after.top()
    );
    cx.simulate_event(ScrollWheelEvent {
        position: wheel,
        delta: ScrollDelta::Pixels(point(px(0.), px(-5000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("wheel-after").expect("what follows").top() < before_after.top(),
        "at the end the wheel goes on to the conversation"
    );
}

#[gpui::test]
async fn a_running_output_leaves_the_reader_scrolled_up(cx: &mut TestAppContext) {
    init_theme(cx);
    let lines = OUTPUT_VISIBLE_LINES * 3;
    let (view, cx) = cx.add_window_view(|_, _| OutputHarness {
        id: "running-up",
        version: 1,
        running: true,
        lines,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-running-up")
        .expect("the output area");
    cx.simulate_event(ScrollWheelEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(20.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    let before = output_line(cx, 0);
    assert!(
        before.top() < area.top(),
        "the reader scrolled up: {before:?} in {area:?}"
    );

    let lines = lines + 2;
    view.update(cx, |this, cx| {
        this.version = 2;
        this.lines = lines;
        cx.notify();
    });
    draw(cx);
    let after = output_line(cx, 0);
    assert!(
        (after.top() - before.top()).abs() <= px(1.),
        "the output stays where the reader left it: {before:?} -> {after:?}"
    );
}

struct AnswerWindow(Entity<ThreadView>);

impl Render for AnswerWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("AgentsWindow")
            .size_full()
            .child(self.0.clone())
    }
}

fn init_app(cx: &mut TestAppContext) -> Arc<workspace::AppState> {
    cx.update(|cx| {
        let app_state = workspace::AppState::test(cx);
        editor::init(cx);
        workspace::AppState::set_global(app_state.clone(), cx);
        app_state
    })
}

fn idle_launcher() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"embeddedContext": true}}}),
            ),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1", "configOptions": []}));
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "available_commands_update",
                        "availableCommands": []}),
                );
            }
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

fn open_answer(cx: &mut TestAppContext) -> (Entity<ThreadView>, &mut VisualTestContext) {
    open_chat(cx, idle_launcher())
}

fn open_chat(
    cx: &mut TestAppContext,
    launcher: Arc<FakeLauncher>,
) -> (Entity<ThreadView>, &mut VisualTestContext) {
    let app_state = init_app(cx);
    let (chat, cx) = cx.add_window_view(move |window, cx| {
        let thread = cx.new(|cx| {
            AgentThread::start(
                StartOptions {
                    harness: Harness::ClaudeCode,
                    command: AgentCommand {
                        program: PathBuf::from("agent"),
                        arguments: Vec::new(),
                        environment: Vec::new(),
                    },
                    directory: PathBuf::from("/code/app"),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".into(),
                },
                None,
                launcher,
                None,
                cx,
            )
        });
        let usage = cx.new(|cx| {
            UsageMonitor::new(
                UsageSources::new(
                    app_state.client.http_client(),
                    app_state.fs.clone(),
                    FakeCommands::new([]),
                    UsageEnvironment {
                        home: PathBuf::from("/home/nobody"),
                        claude_config_dir: None,
                        codex_home: None,
                        data_home: None,
                        use_keychain: false,
                    },
                ),
                cx,
            )
        });
        AnswerWindow(cx.new(|cx| ThreadView::new(thread, None, false, usage, window, cx)))
    });
    let view = chat.read_with(cx, |chat, _| chat.0.clone());
    cx.simulate_resize(gpui::size(px(1000.), px(900.)));
    cx.run_until_parked();
    (view, cx)
}

fn push_answer(view: &Entity<ThreadView>, source: &str, cx: &mut VisualTestContext) {
    let markdown = cx.update(|_, cx| {
        cx.new(|cx| markdown::Markdown::new(source.to_string().into(), None, None, cx))
    });
    let answer = ThreadEntry::Assistant {
        text: source.to_string(),
        markdown,
    };
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.push(answer);
            cx.notify();
        });
    });
    cx.run_until_parked();
}

fn push_tool(view: &Entity<ThreadView>, tool: ToolEntry, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.entries.push(ThreadEntry::Tool(tool));
            cx.notify();
        });
    });
    cx.run_until_parked();
}

fn plan_tool(source: &str) -> ToolEntry {
    let mut tool = crate::tests::simple_tool();
    tool.id = "plan".into();
    tool.title = "Approve Plan".into();
    tool.kind = ToolKind::SwitchMode;
    tool.status = ToolCallStatus::Completed;
    tool.raw_input = Some(json!({"plan": source}));
    tool.output = Some("Refused.".into());
    tool
}

fn code_blocks(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    let mut blocks: Vec<_> = cx
        .debug_bounds_with_prefix("markdown-code-block-")
        .into_iter()
        .filter(|(selector, _)| !selector.starts_with("markdown-code-block-fold-"))
        .map(|(_, bounds)| bounds)
        .collect();
    blocks.sort_by_key(|bounds| bounds.top());
    blocks
}

fn code_copy_button(cx: &mut VisualTestContext, block: Bounds<Pixels>) -> Bounds<Pixels> {
    let wrappers: Vec<_> = cx
        .debug_bounds_with_prefix("copy-answer-")
        .into_iter()
        .chain(cx.debug_bounds_with_prefix("copy-turn-"))
        .chain(cx.debug_bounds_with_prefix("copy-card-text-"))
        .chain(cx.debug_bounds_with_prefix("copy-report-"))
        .map(|(_, bounds)| bounds)
        .collect();
    cx.debug_bounds_with_prefix("ICON-Copy")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .filter(|bounds| {
            !wrappers.iter().any(|wrapper| {
                (wrapper.center().x - bounds.center().x).abs() < px(0.5)
                    && (wrapper.center().y - bounds.center().y).abs() < px(0.5)
            })
        })
        .filter(|bounds| {
            (bounds.center().y - block.top()).abs() < px(40.)
                && (bounds.right() - block.right()).abs() < px(40.)
        })
        .min_by_key(|bounds| (bounds.center().y - block.top()).abs())
        .expect("the code block's copy button")
}

fn hover_block(cx: &mut VisualTestContext, block: Bounds<Pixels>) {
    cx.simulate_mouse_move(block.center(), None::<MouseButton>, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn click_position(cx: &mut VisualTestContext, position: gpui::Point<Pixels>) {
    cx.simulate_mouse_move(position, None::<MouseButton>, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
}

fn right_click_at(cx: &mut VisualTestContext, position: gpui::Point<Pixels>) {
    cx.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Right,
        position,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        button: MouseButton::Right,
        position,
        modifiers: Modifiers::none(),
        click_count: 1,
    });
    cx.run_until_parked();
    draw(cx);
}

fn clipboard_text(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text())
}

fn click_at(cx: &mut VisualTestContext, selector: &'static str) {
    draw(cx);
    let bounds = cx.debug_bounds(selector).expect("the control");
    click_position(cx, bounds.center());
}

#[gpui::test]
async fn a_code_block_at_the_start_of_an_answer_copies_only_its_code(cx: &mut TestAppContext) {
    let first_code = "const item = 1;\nreturn item;\n";
    let second_code = "console.log(item);\n";
    let prose = "Here is how it works:\n\n- first\n- second";
    let source = format!("```ts\n{first_code}```\n\n{prose}\n\n```js\n{second_code}```");
    let (view, cx) = open_answer(cx);
    push_answer(&view, &source, cx);
    draw(cx);

    let blocks = code_blocks(cx);
    assert_eq!(blocks.len(), 2, "the answer shows both code blocks");

    hover_block(cx, blocks[0]);
    let first_button = code_copy_button(cx, blocks[0]);
    click_position(cx, first_button.center());
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(first_code),
        "the first code block copies only its code, not the whole answer"
    );

    hover_block(cx, blocks[1]);
    let second_button = code_copy_button(cx, blocks[1]);
    click_position(cx, second_button.center());
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(second_code),
        "a later code block still copies its code"
    );

    click_at(cx, "copy-turn-1");
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(source.as_str()),
        "the turn footer still copies the whole answer"
    );
}

#[gpui::test]
async fn an_answer_starting_with_a_quoted_or_listed_code_block_copies_its_code(
    cx: &mut TestAppContext,
) {
    let cases = [
        ("> ```ts\n> quoted()\n> ```\n\nAfter quoted.", "quoted()"),
        ("- ```ts\n  listed()\n  ```\n\nAfter listed.", "listed()"),
        (
            "1. ```ts\n   ordered()\n   ```\n\nAfter ordered.",
            "ordered()",
        ),
        (
            "> - ```ts\n>   nested()\n>   ```\n\nAfter nested.",
            "nested()",
        ),
    ];
    let (view, cx) = open_answer(cx);
    for (source, _) in cases {
        push_answer(&view, source, cx);
    }
    draw(cx);

    assert!(
        cx.debug_bounds_with_prefix("copy-answer-").is_empty(),
        "no answer-level copy button covers a quoted or listed code block"
    );
    let blocks = code_blocks(cx);
    assert_eq!(blocks.len(), cases.len(), "all code blocks are shown");
    for (index, (_, code)) in cases.iter().enumerate() {
        hover_block(cx, blocks[index]);
        let button = code_copy_button(cx, blocks[index]);
        click_position(cx, button.center());
        let copied = clipboard_text(cx).expect("the code is copied");
        assert!(copied.contains(code), "{copied:?} contains {code:?}");
        assert!(
            !copied.contains("After"),
            "{copied:?} is not the whole answer"
        );
    }
}

#[gpui::test]
async fn an_answer_starting_with_text_keeps_its_answer_copy_button(cx: &mut TestAppContext) {
    let source = "Here is the explanation.\n\n```ts\nconst item = 1;\n```";
    let (view, cx) = open_answer(cx);
    push_answer(&view, &source, cx);
    draw(cx);

    let button = cx
        .debug_bounds_with_prefix("copy-answer-")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .next()
        .expect("the answer has a copy button");
    click_position(cx, button.center());
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(source),
        "the answer copy button still copies the whole Markdown"
    );
}

#[gpui::test]
async fn code_blocks_at_the_start_of_a_plan_message_and_report_copy_only_code(
    cx: &mut TestAppContext,
) {
    let plan_code = "const plan = 1;\n";
    let plan_source = format!("```ts\n{plan_code}```\n\nThe plan explains it.");
    let message_code = "const message = 1;\n";
    let message_source = format!("```ts\n{message_code}```\n\nThe message explains it.");
    let report_code = "const report = 1;\n";
    let report_source = format!("```ts\n{report_code}```\n\nThe report explains it.");
    let launcher = idle_launcher();
    let (view, cx) = open_chat(cx, launcher.clone());
    push_tool(&view, plan_tool(&plan_source), cx);
    draw(cx);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    assert!(
        cx.debug_bounds("thread-plan-0").is_some(),
        "the plan is shown"
    );

    let blocks = code_blocks(cx);
    assert_eq!(blocks.len(), 1, "the plan shows its code block");
    hover_block(cx, blocks[0]);
    let button = code_copy_button(cx, blocks[0]);
    click_position(cx, button.center());
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(plan_code),
        "the plan's first code block copies only its code, not the whole plan"
    );

    let row = cx
        .debug_bounds("timeline-row-content-0")
        .expect("the plan row");
    right_click_at(cx, row.center());
    click_at(cx, "MENU_ITEM-Copy Output");
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(plan_source.as_str()),
        "Copy Output still copies the whole plan"
    );

    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "subagent_update", "sessionId": "child-1", "title": "Scout",
            "state": {"background": [], "state": "running"}}),
    );
    agent.update(
        "child-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": message_source}}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "session_message", "messageId": "report-1",
            "senderSessionId": "child-1", "recipientSessionId": "session-1",
            "content": [{"type": "text", "text": report_source}]}),
    );
    cx.run_until_parked();
    click_at(cx, "thread-subagent-row-child-1");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert!(
        cx.debug_bounds("thread-child-report-text-child-1")
            .is_some(),
        "the report is shown"
    );

    let blocks = code_blocks(cx);
    assert_eq!(blocks.len(), 2, "the subagent shows two code blocks");
    hover_block(cx, blocks[0]);
    let button = code_copy_button(cx, blocks[0]);
    click_position(cx, button.center());
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(message_code),
        "the subagent message's first code block copies only its code, not the whole message"
    );

    hover_block(cx, blocks[1]);
    let button = code_copy_button(cx, blocks[1]);
    click_position(cx, button.center());
    assert_eq!(
        clipboard_text(cx).as_deref(),
        Some(report_code),
        "the subagent report's first code block copies only its code, not the whole report"
    );
}
