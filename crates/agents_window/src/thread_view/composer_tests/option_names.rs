use db::kvp::KeyValueStore;
use fs::Fs as _;

use super::*;

fn accessibility_labels(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|node| node.label().map(|label| label.to_string()))
            .collect()
    })
}

fn mentions_word(label: &str, word: &str) -> bool {
    let label = label.to_lowercase();
    let word = word.to_lowercase();
    label.match_indices(&word).any(|(start, found)| {
        let before = label[..start].chars().next_back();
        let after = label[start + found.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn assert_trigger_named(cx: &mut VisualTestContext, option: &str, value: &str) {
    let labels = accessibility_labels(cx);
    assert!(
        labels.iter().any(|label| {
            mentions_word(label, option) && label.to_lowercase().contains(&value.to_lowercase())
        }),
        "expected a menu trigger naming {option} with {value}, got {labels:?}"
    );
}

fn keep_kiro_modes(cx: &mut TestAppContext) {
    let option = json!({
        "id": "mode",
        "name": "Mode",
        "category": "Mode",
        "current": "vibe",
        "choices": [
            {"value": "vibe", "name": "Default", "description": null, "group": null},
            {"value": "spec", "name": "Spec", "description": null, "group": null}
        ],
        "source": "ConfigOption"
    });
    let store = cx.update(|cx| KeyValueStore::global(cx));
    futures::executor::block_on(store.write_kvp(
        format!("agents_window_modes_{}", Harness::KiroCli.program()),
        option.to_string(),
    ))
    .expect("the offered modes are kept");
}

#[gpui::test]
async fn claude_codes_ultracode_menu_names_itself(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "opus",
         "options": [{"value": "opus", "name": "Opus"}, {"value": "haiku", "name": "Haiku"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "default",
         "options": [{"value": "default", "name": "Manual"}, {"value": "auto", "name": "Auto"}]},
        {"id": "ultracode", "name": "Ultracode", "category": "model_config", "type": "select",
         "currentValue": "off",
         "options": [{"value": "on", "name": "On"}, {"value": "off", "name": "Off"}]},
    ]);
    let launcher = agent(json!([]), options);
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    draw(cx);
    draw(cx);
    assert_trigger_named(cx, "Ultracode", "Off");
}

#[gpui::test]
async fn codex_speed_and_collaboration_menus_name_themselves(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "gpt-6-luna",
         "options": [{"value": "gpt-6-luna", "name": "6 Luna"}, {"value": "gpt-6-astra", "name": "6 Astra"}]},
        {"id": "fast-mode", "name": "Speed", "category": "speed", "type": "select",
         "currentValue": "off",
         "options": [{"value": "off", "name": "Standard"}, {"value": "fast", "name": "Fast"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "agent",
         "options": [{"value": "read-only", "name": "Read-only"}, {"value": "agent", "name": "Auto review"}]},
        {"id": "collaboration_mode", "name": "Collaboration mode", "category": "collaboration_mode",
         "type": "select", "currentValue": "default",
         "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]},
    ]);
    let launcher = agent(json!([]), options);
    let (_view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    draw(cx);
    draw(cx);
    assert_trigger_named(cx, "Speed", "Standard");
    assert_trigger_named(cx, "Collaboration", "Default");
}

#[gpui::test]
async fn kiros_mode_menu_names_the_mode(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "sonnet",
         "options": [{"value": "sonnet", "name": "Sonnet"}, {"value": "opus", "name": "Opus"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "vibe",
         "options": [{"value": "vibe", "name": "Default"}, {"value": "spec", "name": "Spec"}]},
    ]);
    let launcher = agent(json!([]), options);
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    draw(cx);
    draw(cx);
    assert_trigger_named(cx, "Mode", "Default");
}

#[gpui::test]
async fn kiros_start_page_mode_menu_names_the_mode(cx: &mut TestAppContext) {
    let app_state = crate::tests::window::init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({"main.rs": ""}))
        .await;
    keep_kiro_modes(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, mut cx) =
        crate::tests::window::open(app_state, vec![PathBuf::from("/code/app")], launcher, cx);
    cx.run_until_parked();
    crate::tests::window::choose_harness(&view, Harness::KiroCli, &mut cx);
    crate::tests::window::draw(&mut cx);
    crate::tests::window::draw(&mut cx);
    assert!(has_bounds(&mut cx, "start-page-mode-picker"));
    assert_trigger_named(&mut cx, "Mode", "Default");
}

#[gpui::test]
async fn a_squeezed_effort_menu_is_not_left_as_an_ellipsis(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let options = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "gpt-6-luna",
         "options": [{"value": "gpt-6-luna", "name": "6 Luna"}, {"value": "gpt-6-astra", "name": "6 Astra"}]},
        {"id": "reasoning_effort", "name": "Reasoning effort", "category": "thought_level",
         "type": "select", "currentValue": "default",
         "options": [{"value": "default", "name": "Default"}, {"value": "low", "name": "Low"}]},
        {"id": "fast-mode", "name": "Speed", "category": "speed", "type": "select",
         "currentValue": "off",
         "options": [{"value": "off", "name": "Standard"}, {"value": "fast", "name": "Fast"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "agent",
         "options": [{"value": "read-only", "name": "Read-only"}, {"value": "agent", "name": "Auto review"}]},
        {"id": "collaboration_mode", "name": "Collaboration mode", "category": "collaboration_mode",
         "type": "select", "currentValue": "default",
         "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]},
    ]);
    let launcher = agent(json!([]), options);
    let (view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(700.)));
    draw(cx);
    draw(cx);
    let wide_composer = assert_bounds(cx, "thread-composer").size.width;
    let wide_effort = assert_bounds(cx, "thread-option-effort").size.width;

    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    draw(cx);
    draw(cx);
    view.update_in(cx, |view, window, cx| view.show_panel(window, cx));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    assert_bounds(cx, "agents-inspector");
    assert!(
        has_bounds(cx, "thread-island"),
        "the changes panel stands beside the conversation"
    );
    let narrow_composer = assert_bounds(cx, "thread-composer").size.width;
    assert!(
        narrow_composer < wide_composer,
        "the changes panel takes room from the composer: {narrow_composer:?} against {wide_composer:?}"
    );
    if has_bounds(cx, "thread-option-effort") {
        let effort = assert_bounds(cx, "thread-option-effort").size.width;
        assert!(
            effort >= wide_effort,
            "an effort menu with no room must not shrink to an ellipsis: {effort:?} is narrower than {wide_effort:?}"
        );
    }
}
