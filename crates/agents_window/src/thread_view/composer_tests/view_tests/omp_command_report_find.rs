use gpui::UpdateGlobal as _;
use settings::{SettingsStore, ThemeColorsContent, ThemeStyleContent};

use super::*;

fn omp_report_launcher() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"embeddedContext": true}}}),
            ),
            Some("session/new") => {
                agent.respond(id, json!({"sessionId": "session-1", "configOptions": []}))
            }
            Some("session/prompt") => {
                let prompt = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .trim();
                let reply = match prompt {
                    "/sampling" => "temperature: provider default, top_p: 0.95",
                    "/context" => {
                        "Context window: 200000 tokens (5% used)\n  System prompt    [░░░░] 1%  2859 tokens\n  Messages         [██░░] 23%  46000 tokens"
                    }
                    "/tools" => "Tools (2)\n  read    Read a file\n  edit    Edit a file",
                    "/session info" => {
                        "Session session-1\n  directory: /code/app\n  model: opencode-go/fake"
                    }
                    "/usage" => {
                        "line 01\nline 02\nline 03\nline 04\nline 05\nline 06\nline 07\nline 08\nline 09\nline 10\nline 11\nline 12\nline 13\nline 14\nline 15\nline 16\nline 17\nline 18 needle below the fold\nline 19\nline 20"
                    }
                    _ => "An answer",
                };
                agent.update(
                    "session-1",
                    json!({"sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": reply}}),
                );
                agent.respond(id, json!({"stopReason": "end_turn"}));
            }
            _ => {}
        }
    }))
}

fn send_omp_report(cx: &mut VisualTestContext, command: &str) {
    cx.simulate_input(command);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

fn report_find_colours(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.experimental_theme_overrides = Some(ThemeStyleContent {
                    colors: ThemeColorsContent {
                        search_match_background: Some("#00ff00ff".into()),
                        search_active_match_background: Some("#ff0000ff".into()),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            });
        });
    });
}

fn report_scroll_area(cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    let Some((_, bounds)) = cx
        .debug_bounds_with_prefix("output-scroll-report-")
        .into_iter()
        .next()
    else {
        panic!("the command report has a scroll area");
    };
    bounds
}

fn report_outer_scroll_top(
    view: &Entity<ThreadView>,
    cx: &mut VisualTestContext,
) -> (usize, gpui::Pixels) {
    view.read_with(cx, |view, cx| {
        let offset = view.timeline.read(cx).list.logical_scroll_top();
        (offset.item_ix, offset.offset_in_item)
    })
}

fn report_find_count(cx: &mut VisualTestContext) -> Option<String> {
    draw(cx);
    draw(cx);
    cx.debug_bounds_with_prefix("thread-find-count-")
        .into_iter()
        .map(|(name, _)| name.trim_start_matches("thread-find-count-").to_string())
        .next()
}

fn report_painted_matches(
    cx: &mut VisualTestContext,
) -> (
    Vec<gpui::Bounds<gpui::Pixels>>,
    Vec<gpui::Bounds<gpui::Pixels>>,
) {
    cx.update(|window, cx| {
        let colors = cx.theme().colors();
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        let painted_in = |color: gpui::Hsla| {
            quads
                .iter()
                .filter(|quad| quad.background.as_solid() == Some(color))
                .map(|quad| quad.bounds.map(|side| gpui::px(side.as_f32() / scale)))
                .collect::<Vec<_>>()
        };
        (
            painted_in(colors.search_match_background),
            painted_in(colors.search_active_match_background),
        )
    })
}

fn assert_report_match_in_sight(cx: &mut VisualTestContext, context: &str) {
    let (_matches, active) = report_painted_matches(cx);
    let [found] = active.as_slice() else {
        panic!("{context}: one match is the active one: {active:?}");
    };
    let timeline = assert_bounds(cx, "thread-timeline");
    let composer = assert_bounds(cx, "thread-composer");
    assert!(
        found.top() >= timeline.top() && found.bottom() <= composer.top(),
        "{context}: {found:?} between {:?} and {:?}",
        timeline.top(),
        composer.top()
    );
    let outputs = cx
        .debug_bounds_with_prefix("output-text")
        .into_iter()
        .map(|(_, bounds)| bounds)
        .collect::<Vec<_>>();
    assert!(
        outputs
            .iter()
            .any(|bounds| bounds.contains(&found.center())),
        "{context}: {found:?} lies in a command report: {outputs:?}"
    );
}

#[gpui::test]
async fn cmd_f_finds_text_in_an_omp_command_report(cx: &mut TestAppContext) {
    let app_state = init(cx);
    report_find_colours(cx);
    let launcher = omp_report_launcher();
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send_omp_report(cx, "/sampling");
    assert_bounds(cx, "thread-output");
    assert_bounds(cx, "output-text");

    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    assert_bounds(cx, "thread-find");
    cx.simulate_input("temperature");
    assert_eq!(
        report_find_count(cx).as_deref(),
        Some("1/1"),
        "the text visible in the report is found"
    );
    assert_report_match_in_sight(cx, "temperature");
}

#[gpui::test]
async fn cmd_f_finds_text_in_each_kind_of_omp_command_report(cx: &mut TestAppContext) {
    let app_state = init(cx);
    report_find_colours(cx);
    let launcher = omp_report_launcher();
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    for command in ["/sampling", "/context", "/tools", "/session info"] {
        send_omp_report(cx, command);
    }
    draw(cx);

    for (query, count) in [
        ("temperature", "1/1"),
        ("context  window", "1/1"),
        ("read a file", "1/1"),
        ("directory: /code/app", "1/1"),
    ] {
        cx.simulate_keystrokes("cmd-f");
        draw(cx);
        cx.simulate_input(query);
        assert_eq!(report_find_count(cx).as_deref(), Some(count), "{query}");
        assert_report_match_in_sight(cx, query);
    }
}

#[gpui::test]
async fn cmd_f_reveals_a_match_below_the_report_scroll_window(cx: &mut TestAppContext) {
    let app_state = init(cx);
    report_find_colours(cx);
    let launcher = omp_report_launcher();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send_omp_report(cx, "/usage");
    draw(cx);
    let outer_before = report_outer_scroll_top(&view, cx);

    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    cx.simulate_input("needle below the fold");
    assert_eq!(
        report_find_count(cx).as_deref(),
        Some("1/1"),
        "the line below the report's twelve visible lines is found"
    );
    let (_matches, active) = report_painted_matches(cx);
    let [found] = active.as_slice() else {
        panic!("one match is the active one: {active:?}");
    };
    let area = report_scroll_area(cx);
    assert!(
        found.top() >= area.top() && found.bottom() <= area.bottom(),
        "{found:?} inside the report scroll box {area:?}"
    );
    assert_eq!(
        report_outer_scroll_top(&view, cx),
        outer_before,
        "the conversation stays where it was"
    );
}

#[gpui::test]
async fn cmd_f_steps_through_matches_inside_an_omp_command_report(cx: &mut TestAppContext) {
    let app_state = init(cx);
    report_find_colours(cx);
    let launcher = omp_report_launcher();
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send_omp_report(cx, "/context");

    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    cx.simulate_input("tokens");
    assert_eq!(
        report_find_count(cx).as_deref(),
        Some("1/3"),
        "all three token counts in the report are found"
    );
    assert_report_match_in_sight(cx, "the first token count");

    for (keys, count) in [("enter", "2/3"), ("enter", "3/3"), ("shift-enter", "2/3")] {
        cx.simulate_keystrokes(keys);
        assert_eq!(report_find_count(cx).as_deref(), Some(count), "{keys}");
        assert_report_match_in_sight(cx, keys);
    }
}
