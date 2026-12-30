use super::{
    view_tests::{self, opened_editor},
    *,
};

fn click_answer_first_word(cx: &mut VisualTestContext, row: usize) {
    draw(cx);
    draw(cx);
    let row = assert_bounds(cx, &format!("timeline-row-content-{row}"));
    let position = gpui::point(row.left() + px(24.), row.bottom() - px(11.));
    cx.simulate_mouse_move(position, None::<gpui::MouseButton>, gpui::Modifiers::none());
    cx.simulate_click(position, gpui::Modifiers::none());
    cx.run_until_parked();
}

async fn open_root_file_from_answer(tree: serde_json::Value, file: &str, cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state.fs.as_fake().insert_tree("/code/app", tree).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let reply = view_tests::answer(&format!("`{file}` is here."), cx);
    push_entries(&view, cx, vec![reply]);
    let windows = cx.windows().len();
    click_answer_first_word(cx, 0);
    assert_eq!(
        cx.windows().len(),
        windows + 1,
        "{file} opens in the editor"
    );
    assert_eq!(opened_editor(cx), (file.to_string(), 0));
}

#[gpui::test]
async fn a_root_manifest_in_backticks_opens_the_editor(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/code/app",
            json!({
                "package.json": "{\"name\": \"app\"}\n",
                "build": null,
            }),
        )
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let entries = [
        view_tests::answer("`package.json` is the manifest.", cx),
        view_tests::answer("`missing.json` is not in the folder.", cx),
        view_tests::answer("`build` is a folder here.", cx),
    ];
    push_entries(&view, cx, entries.into());
    let windows = cx.windows().len();
    click_answer_first_word(cx, 1);
    assert_eq!(
        cx.windows().len(),
        windows,
        "a missing root file is not a link"
    );
    assert!(
        !cx.has_pending_prompt(),
        "a missing root file is not a link"
    );
    assert_eq!(cx.opened_url(), None, "a missing root file is not a link");
    click_answer_first_word(cx, 2);
    assert_eq!(cx.windows().len(), windows, "a root folder is not a link");
    click_answer_first_word(cx, 0);
    assert_eq!(
        cx.windows().len(),
        windows + 1,
        "package.json opens in the editor"
    );
    assert_eq!(opened_editor(cx), ("package.json".to_string(), 0));
}

#[gpui::test]
async fn a_root_readme_in_backticks_opens_the_editor(cx: &mut TestAppContext) {
    open_root_file_from_answer(json!({"README.md": "# App\n"}), "README.md", cx).await;
}

#[gpui::test]
async fn a_root_cargo_manifest_in_backticks_opens_the_editor(cx: &mut TestAppContext) {
    open_root_file_from_answer(
        json!({"Cargo.toml": "[package]\nname = \"app\"\n"}),
        "Cargo.toml",
        cx,
    )
    .await;
}

#[gpui::test]
async fn a_root_makefile_in_backticks_opens_the_editor(cx: &mut TestAppContext) {
    open_root_file_from_answer(json!({"Makefile": "all:\n"}), "Makefile", cx).await;
}

#[gpui::test]
async fn a_root_license_in_backticks_opens_the_editor(cx: &mut TestAppContext) {
    open_root_file_from_answer(json!({"LICENSE": "MIT\n"}), "LICENSE", cx).await;
}

#[gpui::test]
async fn a_root_dockerfile_in_backticks_opens_the_editor(cx: &mut TestAppContext) {
    open_root_file_from_answer(json!({"Dockerfile": "FROM scratch\n"}), "Dockerfile", cx).await;
}

#[gpui::test]
async fn a_heading_link_scrolls_the_answer_to_that_heading(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    let mut text = String::from("[Tables](#tables)\n\n# Intro\n\n");
    for index in 0..80 {
        text.push_str(&format!(
            "Paragraph {index} has enough words to fill a line and push the heading below the screen.\n\n"
        ));
    }
    text.push_str("## Tables\n\n| Name | Value |\n| --- | --- |\n| one | two |\n");
    let tables_heading = text.find("## Tables").expect("the target heading");
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": text}}),
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);
    view.update(cx, |view, cx| {
        view.timeline
            .update(cx, |timeline, cx| timeline.scroll_to_row(0, cx))
    });
    draw(cx);
    let before = scroll_top(&view, cx);
    let timeline = assert_bounds(cx, "thread-timeline");
    let heading_selector = format!("markdown-heading-{tables_heading}");
    let heading_before = assert_bounds(cx, &heading_selector);
    assert!(
        heading_before.top() > timeline.bottom(),
        "the heading starts below the screen: {heading_before:?} in {timeline:?}"
    );
    let markdown = assert_bounds(cx, "inner");
    let position = gpui::point(markdown.left() + px(8.), markdown.top() + px(11.));
    cx.simulate_click(position, gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let after = scroll_top(&view, cx);
    assert_ne!(
        after, before,
        "clicking a heading link scrolls the conversation"
    );
    let timeline = assert_bounds(cx, "thread-timeline");
    let heading_after = assert_bounds(cx, &heading_selector);
    assert!(
        heading_after.top() >= timeline.top() && heading_after.bottom() <= timeline.bottom(),
        "the heading is in sight: {heading_after:?} in {timeline:?}"
    );
}

#[gpui::test]
async fn a_bare_path_in_a_sent_message_opens_the_editor(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({ "package.json": "{}\n" }))
        .await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![view_tests::user("package.json, then the rest")],
    );
    draw(cx);
    draw(cx);
    let text = assert_bounds(cx, "message-text-0");
    let windows = cx.windows().len();
    let position = gpui::point(text.left() + px(24.), text.center().y);
    cx.simulate_mouse_move(position, None::<gpui::MouseButton>, gpui::Modifiers::none());
    cx.simulate_click(position, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.windows().len(),
        windows + 1,
        "the file opens in the editor"
    );
    assert_eq!(opened_editor(cx), ("package.json".to_string(), 0));
}

#[gpui::test]
async fn a_fence_after_text_in_a_sent_message_is_a_code_block(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    push_entries(
        &view,
        cx,
        vec![view_tests::user("look at this ```\nlet a = 1;\n```")],
    );
    draw(cx);
    draw(cx);
    let text = assert_bounds(cx, "message-text-0");
    let block = cx.debug_bounds_with_prefix("markdown-code-block-");
    let block = block.first().expect("a code block is painted").1;
    assert!(
        block.size.height >= px(20.) && block.bottom() <= text.bottom(),
        "the code is in the block, with no empty one below: {block:?} {text:?}"
    );
    assert!(text.size.height < px(100.), "{text:?}");
}

#[gpui::test]
async fn an_answer_has_bare_paths_and_a_fence_after_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    cx.update(|cx| workspace::init(app_state.clone(), cx));
    app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", json!({ "package.json": "{}\n" }))
        .await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "package.json and ```\nlet a = 1;\n```"}}),
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let block = cx.debug_bounds_with_prefix("markdown-code-block-");
    let block = block.first().expect("a code block is painted").1;
    assert!(block.size.height >= px(20.), "the code is in it: {block:?}");
    let windows = cx.windows().len();
    // The line above the block: its padding, the paragraph's spacing and half a line.
    let position = gpui::point(block.left() + px(12.), block.top() - px(33.));
    cx.simulate_mouse_move(position, None::<gpui::MouseButton>, gpui::Modifiers::none());
    cx.simulate_click(position, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.windows().len(),
        windows + 1,
        "the file opens in the editor"
    );
    assert_eq!(opened_editor(cx), ("package.json".to_string(), 0));
}
