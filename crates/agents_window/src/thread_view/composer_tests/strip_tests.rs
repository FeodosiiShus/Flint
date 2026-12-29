mod command_options_tests;
mod goal_tests;

use gpui::Modifiers;
use serde_json::from_value;

use super::controls_tests::{busy_agent, requests, type_and_send};
use super::view_tests::{answer, queued_messages};
use super::*;
use crate::thread::{AgentQuota, ThreadStatus, TurnStats};
use crate::thread_view::omp_panel::OmpTab;

pub(super) fn change_files(view: &Entity<ThreadView>, names: &[&str], cx: &mut VisualTestContext) {
    let text = "line\n".repeat(60);
    let paths = names
        .iter()
        .map(|name| format!("/code/app/{name}"))
        .collect::<Vec<_>>();
    let files = paths
        .iter()
        .map(|path| (path.as_str(), None, text.as_str()))
        .collect::<Vec<_>>();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| thread.set_changed_texts(&files, cx));
    cx.run_until_parked();
}

fn working_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

fn history_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "loadSession": true,
                    "sessionCapabilities": {"list": {}},
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/list") => agent.respond(id, json!({"sessions": []})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

fn hover(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let position = assert_bounds(cx, selector).center();
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.run_until_parked();
    for _ in 0..2 {
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        draw(cx);
    }
}

#[gpui::test]
async fn the_strip_shows_the_working_turn_background_and_changes(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = working_agent();
    {
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
        draw(cx);
        assert!(!has_bounds(cx, "thread-strip"));
        assert!(!has_bounds(cx, "footer-status"));

        cx.simulate_input("go");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let mut background = tool_entry(
            "bg",
            "sleep 60",
            ToolKind::Execute,
            ToolCallStatus::InProgress,
            None,
            None,
            None,
        );
        background.background = true;
        push_entries(&view, cx, vec![ThreadEntry::Tool(background)]);
        view.update(cx, |view, cx| {
            view.thread.update(cx, |thread, cx| {
                thread.set_changed_texts(&[("/code/app/a.rs", None, "line\n")], cx);
            });
        });
        cx.run_until_parked();
        draw(cx);

        let strip = assert_bounds(cx, "thread-strip");
        for selector in [
            "footer-status",
            "thread-background",
            "thread-background-label",
            "thread-edits-header",
            "review-changes",
        ] {
            let part = assert_bounds(cx, selector);
            assert!(
                part.left() >= strip.left()
                    && part.right() <= strip.right()
                    && part.top() >= strip.top()
                    && part.bottom() <= strip.bottom(),
                "{selector} is in the strip: {part:?} in {strip:?}"
            );
        }
        view.read_with(cx, |view, cx| {
            let status = view
                .composer_area
                .read(cx)
                .footer_status(cx)
                .expect("a status");
            assert!(status.starts_with("Working "), "{status}");
        });
    }

    let (_idle, cx) = open(
        Harness::ClaudeCode,
        &agent(json!([]), json!([])),
        &app_state,
        cx,
    );
    draw(cx);
    assert!(!has_bounds(cx, "thread-strip"));
}

#[gpui::test]
async fn the_terminal_hint_keeps_the_turn_status_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = working_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.omp.wants_terminal = Some("setup".into());
            cx.notify();
        });
    });
    draw(cx);
    assert_bounds(cx, "footer-status");
    assert_bounds(cx, "omp-open-terminal");
}

#[gpui::test]
async fn the_plus_menu_attaches_opens_history_and_lists_the_harness_entries(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"notes.txt": "notes"}))
        .await;
    let launcher = history_agent();
    {
        let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);

        open_composer_menu(cx);
        assert_bounds(cx, "MENU_ITEM-Attach files…");
        assert_bounds(cx, "MENU_ITEM-Past conversations");
        assert!(!has_bounds(cx, "MENU_ITEM-Model roles"));
        assert!(!has_bounds(cx, "MENU_ITEM-Context"));
        click_at(cx, "MENU_ITEM-Attach files…");
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && options.multiple && !options.directories);
            Some(vec!["/code/app/notes.txt".into()])
        });
        cx.run_until_parked();
        draw(cx);
        assert!(composer_text(&view, cx).contains("@notes.txt"));

        open_composer_menu(cx);
        click_at(cx, "MENU_ITEM-Past conversations");
        cx.run_until_parked();
        draw(cx);
        view.read_with(cx, |view, cx| {
            assert!(
                view.composer_area.read(cx).history_menu.is_deployed(),
                "the history entry opens the picker"
            );
        });
    }

    {
        let (omp_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
        open_composer_menu(cx);
        let short = [
            "Attach files…",
            "Past conversations",
            "Models…",
            "Task agents",
            "Session tree",
            "More omp commands",
        ]
        .map(|label| assert_bounds(cx, &format!("MENU_ITEM-{label}")));
        assert!(
            short
                .windows(2)
                .all(|pair| pair[0].bottom() <= pair[1].top())
        );
        assert!(short[0].top() >= px(0.), "the menu is not cut off");
        assert!(!has_bounds(cx, "MENU_ITEM-Compact"));
        open_more_commands(cx);
        for label in ["Model roles", "Extensions", "Compact", "Fork into a copy"] {
            assert_bounds(cx, &format!("MENU_ITEM-{label}"));
        }
        assert!(!has_bounds(cx, "MENU_ITEM-Context"));
        click_at(cx, "MENU_ITEM-Model roles");
        cx.run_until_parked();
        omp_view.read_with(cx, |view, cx| {
            assert_eq!(view.composer_area.read(cx).omp_tab, Some(OmpTab::Roles));
        });
    }

    let (kiro_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    open_composer_menu(cx);
    assert!(!has_bounds(cx, "MENU_ITEM-Context"));
    open_more_commands(cx);
    assert_bounds(cx, "MENU_ITEM-Context");
    assert_bounds(cx, "MENU_ITEM-Rewind");
    assert!(!has_bounds(cx, "MENU_ITEM-Model roles"));
    click_at(cx, "MENU_ITEM-Context");
    cx.run_until_parked();
    kiro_view.read_with(cx, |view, cx| {
        assert_eq!(view.composer_area.read(cx).kiro_tab, Some(KiroTab::Context));
    });
}

#[gpui::test]
async fn the_line_under_the_composer_shows_folder_branch_and_limits_with_details_on_hover(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.update(|_, cx| ui::enable_surface_motion(true, cx));
    view.update(cx, |view, cx| {
        view.thread.update(cx, |thread, cx| {
            thread.features.quota = Some(true);
            thread.status = ThreadStatus::Idle;
            let pools = from_value(json!([{
                "poolId": "plan", "label": "Plan usage", "state": "available", "meters": [
                    {"meterId": "five_hour", "label": "5-hour limit", "usedPercent": 3,
                        "window": "PT5H", "resetsAt": "2030-01-01T00:00:00Z", "status": "ok"},
                    {"meterId": "seven_day", "label": "Weekly limit", "usedPercent": 33,
                        "window": "P7D", "resetsAt": "2030-01-08T00:00:00Z", "status": "ok"},
                ],
            }]))
            .expect("pools");
            thread.agent_quota = Some(AgentQuota {
                pools,
                is_stale: false,
            });
            thread.agent_plan = Some("Claude Max 5x".into());
            thread.context_percent = Some(38.);
            thread.last_turn = Some(TurnStats {
                duration: Duration::from_secs(2),
                output_tokens: Some(40),
                ..TurnStats::default()
            });
            cx.notify();
        });
    });
    draw(cx);

    let composer = assert_bounds(cx, "thread-composer");
    let footer = assert_bounds(cx, "session-footer");
    assert!(footer.top() >= composer.bottom());
    for selector in ["footer-folder", "footer-branch", "footer-quota"] {
        let part = assert_bounds(cx, selector);
        assert!(
            part.top() >= footer.top() && part.bottom() <= footer.bottom(),
            "{selector} is in the footer: {part:?} in {footer:?}"
        );
    }
    for selector in [
        "footer-harness",
        "footer-plan",
        "footer-provider",
        "footer-live-rate",
        "footer-turn-rate",
        "footer-cost",
        "footer-credits",
    ] {
        assert!(!has_bounds(cx, selector), "{selector} is not on the line");
    }
    let details = view.read_with(cx, |view, cx| view.composer_area.read(cx).usage_details(cx));
    assert!(
        details
            .iter()
            .any(|(label, _)| label.as_ref() == "Claude Max 5x"),
        "the plan is in the details: {details:?}"
    );
    assert!(
        details.iter().any(|(label, _)| label.as_ref() == "Context"),
        "the context is in the details: {details:?}"
    );
    assert!(
        details.iter().any(|(label, _)| label.as_ref() == "Speed"),
        "the speed is in the details: {details:?}"
    );
    hover(cx, "footer-quota");
    assert_bounds(cx, "SURFACE-Popup");
    assert_bounds(cx, "usage-card");

    for width in [560., 720., 1512.] {
        cx.simulate_mouse_move(gpui::point(px(0.), px(0.)), None, Modifiers::none());
        cx.simulate_resize(gpui::size(px(width), px(900.)));
        cx.run_until_parked();
        hover(cx, "footer-quota");
        let card = assert_bounds(cx, "usage-card");
        assert!(
            card.left() >= px(0.) && card.right() <= px(width),
            "cut off at {width}: {card:?}"
        );
    }
}

#[gpui::test]
async fn the_card_is_wide_and_centred_and_lines_up_with_the_answer(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1500.), px(900.)));
    cx.run_until_parked();
    let entry = answer("A line of the answer", cx);
    push_entries(&view, cx, vec![entry]);
    draw(cx);

    let composer = assert_bounds(cx, "thread-composer");
    assert_eq!(composer.size.width, crate::design::COLUMN_WIDTH);
    let column = assert_bounds(cx, "thread-composer-column");
    assert_eq!(column.center().x, composer.center().x);
    let timeline = assert_bounds(cx, "thread-timeline");
    assert!((timeline.center().x - composer.center().x).abs() < px(1.));
    let row = assert_bounds(cx, "timeline-row-content-0");
    let field_text_x = composer.left() + px(1.) + px(15.);
    let answer_text_x = row.left() + crate::design::COLUMN_INSET;
    assert_eq!(field_text_x, answer_text_x);
}

#[gpui::test]
async fn a_waiting_message_is_one_row_that_is_sent_at_once_from_its_menu(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = busy_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    type_and_send(cx, &["first"]);
    draw(cx);
    let field = assert_bounds(cx, "thread-composer");
    type_and_send(cx, &["second"]);
    draw(cx);

    let row = assert_bounds(cx, "thread-queue-item-0");
    let strip = assert_bounds(cx, "thread-strip");
    assert_eq!(row.size.height, strip.size.height);
    assert!(row.bottom() <= strip.top());
    assert_eq!(
        assert_bounds(cx, "thread-composer").bottom(),
        field.bottom()
    );
    assert!(!has_bounds(cx, "thread-queue-send-0"));
    let change = assert_bounds(cx, "thread-queue-change-0");
    let remove = assert_bounds(cx, "thread-queue-remove-0");
    assert!(change.right() <= remove.left() && remove.right() <= row.right());

    controls_tests::right_click(cx, "thread-queue-item-0");
    click_at(cx, "MENU_ITEM-Send Now");
    assert_eq!(requests(&launcher, "session/cancel").len(), 1);
    assert_eq!(queued_messages(&view, cx), ["second"]);
}

#[gpui::test]
async fn the_message_field_and_the_line_under_it_stay_inside_the_window(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = working_agent();
    let (_, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    for height in [px(900.), px(440.)] {
        cx.simulate_resize(gpui::size(px(1200.), height));
        draw(cx);
        draw(cx);
        for selector in ["thread-composer", "session-footer"] {
            let bounds = assert_bounds(cx, selector);
            assert!(
                bounds.bottom() <= height,
                "{selector} at {bounds:?} leaves a window {height} high"
            );
        }
    }
}

#[gpui::test]
async fn a_closed_plan_stands_in_the_middle_of_its_card_and_an_open_one_has_even_rows(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let step = |content: &str| PlanItem {
        content: content.into(),
        status: PlanEntryStatus::InProgress,
    };
    set_plan(&view, cx, vec![step("First"), step("Second")]);
    draw(cx);

    let first = assert_bounds(cx, "thread-plan-item-0");
    let second = assert_bounds(cx, "thread-plan-item-1");
    assert_eq!(second.top() - first.top(), px(28.), "{first:?} {second:?}");

    click_at(cx, "thread-plan-header");
    draw(cx);
    let card = assert_bounds(cx, "thread-plan-header");
    let title = assert_bounds(cx, "thread-plan-header-title");
    assert!(
        (title.center().y - card.center().y).abs() <= px(1.),
        "{title:?} {card:?}"
    );
}
