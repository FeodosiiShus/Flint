use super::*;

const MEMORY_SUBCOMMANDS: &[&str] = &[
    "view", "stats", "diagnose", "clear", "reset", "enqueue", "rebuild", "queue", "sync",
];

const MCP_SUBCOMMANDS: &[&str] = &[
    "add",
    "list",
    "remove",
    "test",
    "reauth",
    "unauth",
    "enable",
    "disable",
    "reconnect",
    "reload",
    "resources",
    "prompts",
    "notifications",
    "help",
];

fn command_options_omp_launcher() -> Arc<FakeLauncher> {
    agent(
        json!([
            {
                "name": "memory",
                "description": "Manage memory",
                "input": {"hint": "<subcommand>"}
            },
            {
                "name": "mcp",
                "description": "Manage MCP",
                "input": {"hint": "<subcommand>"}
            },
            {
                "name": "extended-context",
                "description": "Toggle extended context",
                "input": {"hint": "[on|off|status]"}
            },
            {
                "name": "review",
                "description": "Review changes",
                "input": {"hint": "focus"}
            },
            {
                "name": "goal",
                "description": "Work toward a goal",
                "input": {"hint": "[<objective>|clear|pause|resume]"}
            }
        ]),
        json!([]),
    )
}

fn command_options_scrolled_list(cx: &mut VisualTestContext) -> Vec<String> {
    let mut words = command_options_visible_list(cx);
    let list = assert_bounds(cx, "composer-suggestion-list");
    scroll_wheel(cx, list.center(), 0., -list.size.height.as_f32());
    words.extend(command_options_visible_list(cx));
    words
}

fn command_options_visible_list(cx: &mut VisualTestContext) -> Vec<String> {
    draw(cx);
    let Some(list) = bounds_for(cx, "composer-suggestion-list") else {
        return Vec::new();
    };
    let scale = f64::from(cx.update(|window, _| window.scale_factor()));
    let left = list.left().as_f32();
    let right = list.right().as_f32();
    let top = list.top().as_f32();
    let bottom = list.bottom().as_f32();
    cx.update(|window, cx| {
        let mut texts = Vec::new();
        let nodes = window.read_accessibility_tree(cx);
        for node in nodes.iter() {
            let Some(bounds) = node.bounds() else {
                continue;
            };
            let x0 = (bounds.x0 / scale) as f32;
            let x1 = (bounds.x1 / scale) as f32;
            let y0 = (bounds.y0 / scale) as f32;
            let y1 = (bounds.y1 / scale) as f32;
            if x1 < left || x0 > right || y1 < top || y0 > bottom {
                continue;
            }
            if let Some(value) = node.value() {
                texts.push(value.to_string());
            }
            if let Some(label) = node.label() {
                texts.push(label.to_string());
            }
        }
        texts
    })
}

fn command_options_text_has_token(text: &str, token: &str) -> bool {
    text.split(|character: char| !character.is_alphanumeric() && !matches!(character, '-' | '_'))
        .any(|word| word == token)
}

fn command_options_list_has_token(words: &[String], token: &str) -> bool {
    words
        .iter()
        .any(|text| command_options_text_has_token(text, token))
}

fn command_options_list_mentions_subcommand(words: &[String]) -> bool {
    words
        .iter()
        .any(|text| text.to_lowercase().contains("subcommand"))
}

fn command_options_assert_tokens(words: &[String], tokens: &[&str]) {
    for token in tokens {
        assert!(
            command_options_list_has_token(words, token),
            "the list names {token}: {words:?}"
        );
    }
}

fn command_options_hint_is_visible(words: &[String], hint: &str, typed: &str) -> bool {
    words.iter().any(|text| {
        (typed.is_empty() || !text.contains(typed)) && command_options_text_has_token(text, hint)
    })
}

#[gpui::test]
async fn command_options_fixed_list_is_offered_filtered_and_inserted(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = command_options_omp_launcher();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    cx.simulate_input("/extend");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/extended-context ");

    let words = command_options_visible_list(cx);
    command_options_assert_tokens(&words, &["on", "off", "status"]);
    assert!(
        prompts(&launcher).is_empty(),
        "choosing the command sends nothing"
    );

    cx.simulate_input("o");
    let words = command_options_visible_list(cx);
    command_options_assert_tokens(&words, &["on", "off"]);
    assert!(
        !command_options_list_has_token(&words, "status"),
        "the list filters out options that do not match: {words:?}"
    );

    cx.simulate_input("f");
    let words = command_options_visible_list(cx);
    command_options_assert_tokens(&words, &["off"]);
    assert!(
        !command_options_list_has_token(&words, "on")
            && !command_options_list_has_token(&words, "status"),
        "only the matching option stays: {words:?}"
    );

    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx).trim_end(), "/extended-context off");
    assert!(
        prompts(&launcher).is_empty(),
        "taking an option inserts it instead of sending"
    );

    clear(&view, cx);
    cx.simulate_input("/extended-context ");
    cx.run_until_parked();
    cx.simulate_input("st");
    let words = command_options_visible_list(cx);
    command_options_assert_tokens(&words, &["status"]);
    assert!(
        !command_options_list_has_token(&words, "on")
            && !command_options_list_has_token(&words, "off"),
        "only the matching option stays: {words:?}"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx).trim_end(),
        "/extended-context status"
    );
    assert!(
        prompts(&launcher).is_empty(),
        "enter takes the option instead of sending the command"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/extended-context status"}])]
    );
}

#[gpui::test]
async fn command_options_freeform_hint_stays_visible_while_arguments_are_typed(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let launcher = command_options_omp_launcher();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    cx.simulate_input("/rev");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/review ");

    let words = command_options_visible_list(cx);
    assert!(
        command_options_hint_is_visible(&words, "focus", ""),
        "the hint stays visible after the command is chosen: {words:?}"
    );

    cx.simulate_input("auth");
    let words = command_options_visible_list(cx);
    assert!(
        command_options_hint_is_visible(&words, "focus", "auth"),
        "the hint stays visible while the first argument is typed: {words:?}"
    );

    cx.simulate_input(" check");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/review auth check");
    let words = command_options_visible_list(cx);
    assert!(
        command_options_hint_is_visible(&words, "focus", "auth check"),
        "the hint stays visible while the options are typed: {words:?}"
    );
    assert!(
        prompts(&launcher).is_empty(),
        "typing arguments sends nothing"
    );
}

#[gpui::test]
async fn command_options_omp_memory_and_mcp_name_their_real_subcommands(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = command_options_omp_launcher();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    cx.simulate_input("/memo");
    let words = command_options_visible_list(cx);
    assert!(
        !command_options_list_mentions_subcommand(&words),
        "the memory command names its subcommands instead of <subcommand>: {words:?}"
    );
    assert!(
        command_options_list_has_token(&words, "stats"),
        "the memory command names its real subcommands: {words:?}"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/memory ");
    let words = command_options_scrolled_list(cx);
    command_options_assert_tokens(&words, MEMORY_SUBCOMMANDS);
    assert!(
        !command_options_list_mentions_subcommand(&words),
        "the memory options replace <subcommand>: {words:?}"
    );

    clear(&view, cx);
    cx.simulate_input("/mc");
    let words = command_options_visible_list(cx);
    assert!(
        !command_options_list_mentions_subcommand(&words),
        "the mcp command names its subcommands instead of <subcommand>: {words:?}"
    );
    assert!(
        command_options_list_has_token(&words, "list"),
        "the mcp command names its real subcommands: {words:?}"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/mcp ");
    let words = command_options_scrolled_list(cx);
    command_options_assert_tokens(&words, MCP_SUBCOMMANDS);
    assert!(
        !command_options_list_mentions_subcommand(&words),
        "the mcp options replace <subcommand>: {words:?}"
    );
}

#[gpui::test]
async fn command_options_enter_without_a_typed_option_sends_the_command(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = command_options_omp_launcher();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    cx.simulate_input("/extend");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/extended-context ");
    let words = command_options_visible_list(cx);
    command_options_assert_tokens(&words, &["on", "off", "status"]);

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/extended-context"}])],
        "with no option typed, enter sends the command"
    );
    assert_eq!(composer_text(&view, cx), "");

    cx.simulate_input("/extend");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx).trim_end(), "/extended-context off");
    assert_eq!(prompts(&launcher).len(), 1, "moving takes the option");

    clear(&view, cx);
    cx.simulate_input("/extend");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx).trim_end(), "/extended-context on");
    assert_eq!(prompts(&launcher).len(), 1, "tab takes the option");
}

#[gpui::test]
async fn command_options_hint_only_keeps_up_arrow_for_the_cursor(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = command_options_omp_launcher();
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);

    cx.simulate_input("/goal first");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second line");
    cx.run_until_parked();
    let words = command_options_visible_list(cx);
    command_options_assert_tokens(&words, &["objective", "clear", "resume"]);

    cx.simulate_keystrokes("up");
    cx.simulate_input("X");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/goal firstX\nsecond line");

    cx.simulate_keystrokes("down");
    cx.simulate_input("Y");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "/goal firstX\nsecond lineY");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "/goal firstX\nsecond lineY"}])]
    );
}
