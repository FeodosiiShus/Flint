use super::super::view_tests::{answer, user};
use super::{idle_agent, *};

/// `2/3` as the find bar says it: the match the user is at, and how many there are.
pub(super) fn find_count(cx: &mut VisualTestContext) -> Option<String> {
    draw(cx);
    draw(cx);
    cx.debug_bounds_with_prefix("thread-find-count-")
        .into_iter()
        .map(|(name, _)| name.trim_start_matches("thread-find-count-").to_string())
        .next()
}

/// The base keymap and Flint's overrides over the default the harness loads.
fn init_with_jetbrains(cx: &mut TestAppContext) -> Arc<AppState> {
    let app_state = init(cx);
    cx.update(|cx| {
        for keymap in [
            include_str!("../../../../../../assets/keymaps/macos/jetbrains.json"),
            include_str!("../../../../../../assets/keymaps/specific-overrides-macos.json"),
        ] {
            let bindings = match settings::KeymapFile::load(keymap, cx) {
                settings::KeymapFileLoadResult::Success { key_bindings }
                | settings::KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => {
                    key_bindings
                }
                settings::KeymapFileLoadResult::JsonParseFailure { error } => {
                    panic!("the keymap does not parse: {error}")
                }
            };
            cx.bind_keys(bindings);
        }
    });
    app_state
}

fn conversation_find_query(
    view: &Entity<ThreadView>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    view.read_with(cx, |view, cx| {
        view.find.as_ref().map(|find| find.read(cx).query_text(cx))
    })
}

/// With the JetBrains keymap loaded, ⇧Enter steps back through the conversation's
/// matches instead of breaking the one-line find field, ⌥⌘Enter and ⌘D leave it
/// alone, and the multi-line message field keeps its line breaks.
#[gpui::test]
async fn jetbrains_keys_in_the_find_field_and_the_message_field(cx: &mut TestAppContext) {
    let app_state = init_with_jetbrains(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let reply = answer("The build is green. Another build joins.", cx);
    push_entries(&view, cx, vec![user("Check the build"), reply]);
    draw(cx);
    draw(cx);

    cx.simulate_keystrokes("cmd-f");
    draw(cx);
    cx.simulate_input("build");
    cx.run_until_parked();
    assert_eq!(
        find_count(cx).as_deref(),
        Some("1/3"),
        "the query finds in the conversation"
    );
    assert_eq!(conversation_find_query(&view, cx).as_deref(), Some("build"));

    cx.simulate_keystrokes("shift-enter");
    cx.run_until_parked();
    assert_eq!(
        find_count(cx).as_deref(),
        Some("3/3"),
        "⇧Enter goes to the previous match with the JetBrains keymap"
    );
    assert_eq!(
        conversation_find_query(&view, cx).as_deref(),
        Some("build"),
        "⇧Enter puts no line break in the find field"
    );

    cx.simulate_keystrokes("cmd-alt-enter");
    cx.run_until_parked();
    assert_eq!(
        conversation_find_query(&view, cx).as_deref(),
        Some("build"),
        "⌥⌘Enter puts no line break in the find field"
    );
    assert_eq!(
        find_count(cx).as_deref(),
        Some("3/3"),
        "⌥⌘Enter leaves the search alone"
    );

    cx.simulate_keystrokes("cmd-d");
    cx.run_until_parked();
    assert_eq!(
        conversation_find_query(&view, cx).as_deref(),
        Some("build"),
        "⌘D duplicates nothing in the find field"
    );
}

/// The message field is multi-line, so the JetBrains keys keep breaking its lines.
#[gpui::test]
async fn jetbrains_keys_still_break_lines_in_the_message_field(cx: &mut TestAppContext) {
    let app_state = init_with_jetbrains(cx);
    let launcher = idle_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);

    cx.simulate_input("ab");
    cx.simulate_keystrokes("cmd-alt-enter");
    cx.simulate_input("cd");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "cd\nab",
        "⌥⌘Enter still breaks the line in the message field"
    );

    cx.simulate_keystrokes("home");
    cx.simulate_keystrokes("shift-enter");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "\ncd\nab",
        "⇧Enter still breaks the line in the message field"
    );
}
