use super::*;

#[gpui::test]
async fn a_narrow_composer_cuts_the_model_name_before_the_short_options(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let option = |id: &str, category: &str, name: &str| {
        json!({"id": id, "name": id, "category": category, "type": "select",
            "currentValue": "first",
            "options": [{"value": "first", "name": name}, {"value": "other", "name": "Other"}]})
    };
    let options = json!([
        option("model", "model", "Default (recommended) with a long name"),
        option("mode", "mode", "Auto"),
        option("tier", "other", "Off"),
        option("effort", "thought_level", "Default"),
    ]);
    let launcher = agent(json!([]), options);
    let (_view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    let widths = |cx: &mut VisualTestContext| {
        draw(cx);
        draw(cx);
        [
            "thread-option-mode",
            "thread-option-tier",
            "thread-option-effort",
        ]
        .map(|selector| assert_bounds(cx, selector).size.width)
    };
    cx.simulate_resize(gpui::size(px(1100.), px(700.)));
    let wide = widths(cx);

    cx.simulate_resize(gpui::size(px(440.), px(700.)));
    assert_eq!(widths(cx), wide, "the short names are not cut");
    let composer = assert_bounds(cx, "thread-composer");
    for selector in ["thread-model-picker", "thread-option-effort"] {
        let option = assert_bounds(cx, selector);
        assert!(option.right() <= composer.right(), "{selector}: {option:?}");
    }
}

fn assert_tabs_and_body_in_window(cx: &mut VisualTestContext, tabs: &str, body: &str) {
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        let viewport = cx.update(|window, _| window.viewport_size());
        let mut parts = cx.debug_bounds_with_prefix(tabs);
        assert!(parts.len() > 1, "the tabs are shown at {width}: {parts:?}");
        parts.sort_by(|one, other| f32::from(one.1.left()).total_cmp(&f32::from(other.1.left())));
        for pair in parts.windows(2) {
            assert!(
                pair[0].1.right() <= pair[1].1.left(),
                "tabs lie over each other at {width}: {pair:?}"
            );
        }
        let body = assert_bounds(cx, body);
        for bounds in parts.iter().map(|(_, bounds)| *bounds).chain([body]) {
            assert!(
                bounds.left() >= px(0.) && bounds.right() <= viewport.width,
                "cut off at {width}: {bounds:?}"
            );
        }
    }
}

#[gpui::test]
async fn omps_panel_stays_whole_in_every_window_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, _view, cx) = open_omp(&app_state, cx);
    press_composer_menu(cx, "Model roles");
    assert_tabs_and_body_in_window(cx, "omp-tab-", "omp-panel-body");
}

#[gpui::test]
async fn kiros_panel_stays_whole_in_every_window_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    press_composer_menu(cx, "Context");
    assert_tabs_and_body_in_window(cx, "kiro-tab-", "kiro-panel-body");
}

#[gpui::test]
async fn the_title_of_a_question_wraps_in_a_narrow_window(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let mut request = form(json!({"value": {"type": "string", "enum": ["Approve", "Deny"]}}));
    request["message"] =
        json!("Allow tool: publish_every_package_of_the_workspace_to_the_registry\nArguments:\n{}");
    request["requestedSchema"]["required"] = json!(["value"]);
    let (_launcher, _view, cx) = open_asking(request, &app_state, cx);
    let height = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        assert_bounds(cx, "question-title").size.height
    };
    let wide = height(1200., cx);
    assert!(
        height(380., cx) > wide,
        "the title is cut instead of wrapped"
    );
}

#[gpui::test]
async fn omps_terminal_note_keeps_its_button_in_every_window_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, _view, cx) = open_omp(&app_state, cx);
    cx.simulate_input("/settings");
    cx.simulate_keystrokes("escape enter");
    cx.run_until_parked();
    click_at(cx, "omp-open-terminal");
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        let composer = assert_bounds(cx, "thread-composer");
        let button = assert_bounds(cx, "omp-pick-up");
        assert!(
            button.left() >= composer.left() && button.right() <= composer.right(),
            "cut off at {width}: {button:?} in {composer:?}"
        );
    }
}

#[gpui::test]
async fn the_choices_start_under_a_wrapped_question_name(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let title = "Which unit should every forecast of the whole project use from now on";
    let request = form(json!({
        "unit": {"type": "string", "title": title, "enum": ["Celsius", "Kelvin"]},
        "note": {"type": "string", "title": "Note"},
    }));
    let (_launcher, _view, cx) = open_asking(request, &app_state, cx);
    cx.simulate_resize(gpui::size(px(380.), px(900.)));
    settle_motion(cx);
    draw(cx);
    let name = assert_bounds(cx, "elicitation-field-title-0");
    let choice = assert_bounds(cx, "elicitation-option-0-0");
    assert!(name.size.height > px(24.), "the name wraps: {name:?}");
    assert!(choice.top() >= name.bottom(), "{choice:?} lies on {name:?}");
}

#[gpui::test]
async fn a_long_sign_in_button_stays_in_every_window_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = signed_out_agent(json!({"id": "browser",
        "name": "Sign in with a browser using the account of your whole organisation and its single sign-on"}));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        let composer = assert_bounds(cx, "thread-composer");
        let button = assert_bounds(cx, "sign-in-method-0");
        assert!(
            button.left() >= composer.left() && button.right() <= composer.right(),
            "cut off at {width}: {button:?} in {composer:?}"
        );
    }
}

#[gpui::test]
async fn omps_model_hub_stays_in_every_window_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, _view, cx) = open_omp(&app_state, cx);
    let switch = crate::thread::omp::SESSION_ACTIONS
        .iter()
        .flat_map(|(_, actions)| *actions)
        .find(|action| action.command == "/model")
        .expect("omp offers its models");
    press_composer_menu(cx, switch.label);
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        let hub = assert_bounds(cx, "model-hub");
        assert!(
            hub.left() >= px(0.) && hub.right() <= px(width) && hub.bottom() <= px(800.),
            "cut off at {width}: {hub:?}"
        );
    }
}

fn assert_inside_window(cx: &mut VisualTestContext, prefix: &str, width: f32) {
    let parts = cx.debug_bounds_with_prefix(prefix);
    assert!(!parts.is_empty(), "nothing named {prefix} at {width}");
    for (name, bounds) in parts {
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(width),
            "{name} is cut off at {width}: {bounds:?}"
        );
    }
}

#[gpui::test]
async fn past_sessions_with_long_names_stay_in_every_window_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let title = "Explain how the forecast is worded for every single day ".repeat(4);
    let launcher = listing_agent(move |id, agent| {
        agent.respond(
            id,
            json!({"sessions": [{"sessionId": "old-1", "cwd": "/code/app", "title": title}]}),
        )
    });
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    open_composer_menu(cx);
    open_popover(cx, "MENU_ITEM-Past conversations");
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        assert_inside_window(cx, "session-row-", width);
    }
}

#[gpui::test]
async fn omps_menu_stays_in_every_window_width(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, _view, cx) = open_omp(&app_state, cx);
    for width in [560., 720., 1512.] {
        cx.simulate_resize(gpui::size(px(width), px(2000.)));
        settle_motion(cx);
        open_composer_menu(cx);
        draw(cx);
        assert_inside_window(cx, "MENU_ITEM-", width);
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
}

#[gpui::test]
async fn a_short_folder_name_stays_whole_beside_a_long_branch(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let branch = "feature/a-branch-name-much-longer-than-the-line".repeat(3);
    view.update(cx, |view, cx| {
        view.composer_area.update(cx, |area, cx| {
            area.branch = Some(branch.into());
            cx.notify();
        });
    });
    let width_of_folder = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        settle_motion(cx);
        draw(cx);
        assert_bounds(cx, "footer-folder").size.width
    };
    let whole = width_of_folder(1512., cx);
    for width in [720., 560.] {
        assert_eq!(width_of_folder(width, cx), whole, "cut at {width}");
    }
}

#[gpui::test]
async fn a_kiro_prompt_says_its_whole_description_on_hover(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = kiro();
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    press_composer_menu(cx, "Context");
    click_at(cx, "kiro-tab-Steering");
    settle_motion(cx);
    draw(cx);
    let row = assert_bounds(cx, "kiro-prompt-0");
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "kiro-prompt-description");
}

#[gpui::test]
async fn an_arrow_at_the_end_of_the_message_keeps_the_keyboard_there(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("hello");
    for key in ["down", "down", "up", "up"] {
        cx.simulate_keystrokes(key);
        cx.simulate_input("!");
    }
    assert_eq!(composer_text(&view, cx).matches('!').count(), 4);
}
