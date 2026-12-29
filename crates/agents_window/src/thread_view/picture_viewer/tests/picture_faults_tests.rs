use std::{path::Path, sync::Arc};

use fs::Fs as _;
use gpui::{Entity, Role, TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};
use workspace::AppState;

use super::{png, seeing_agent};
use crate::{
    AgentsWindow, Harness,
    acp::tests::FakeLauncher,
    tests::window::{self, add_session, click_painted, draw, painted},
    thread_view::composer_tests::press_composer_menu,
};

const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100"><rect width="200" height="100" fill="#ff8800"/></svg>"##;

async fn write_fake(app_state: &Arc<AppState>, path: &Path, bytes: &[u8]) {
    let fs = app_state.fs.as_fake();
    if let Some(folder) = path.parent() {
        fs.create_dir(folder).await.expect("the folder is made");
    }
    fs.insert_file(path, bytes.to_vec()).await;
}

fn shown_labels(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter(|node| node.role() == Role::Label)
            .filter_map(|node| node.value().map(|value| value.to_string()))
            .collect()
    })
}

fn open_session(
    app_state: Arc<AppState>,
    launcher: Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> (Entity<AgentsWindow>, VisualTestContext) {
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let (view, mut cx) = window::open(app_state, Vec::new(), launcher, cx);
    let session = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
    view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(session), window, cx)
    });
    draw(&mut cx);
    (view, cx)
}

fn show_answer(
    content: Value,
    app_state: Arc<AppState>,
    launcher: Arc<FakeLauncher>,
    cx: &mut TestAppContext,
) -> (Entity<AgentsWindow>, VisualTestContext) {
    let (view, mut cx) = open_session(app_state, launcher.clone(), cx);
    cx.simulate_input("show");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": content}),
    );
    cx.run_until_parked();
    draw(&mut cx);
    cx.run_until_parked();
    draw(&mut cx);
    cx.run_until_parked();
    draw(&mut cx);
    (view, cx)
}

#[gpui::test]
async fn an_svg_in_an_answer_is_shown_as_a_picture(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    let fs = app_state.fs.as_fake();
    fs.create_dir("/code/app/assets".as_ref())
        .await
        .expect("the folder is made");
    fs.insert_file("/code/app/assets/icon.svg", ICON_SVG.as_bytes().to_vec())
        .await;
    let (_view, mut cx) = show_answer(
        json!({"type": "text", "text": "![icon](assets/icon.svg)"}),
        app_state,
        seeing_agent(),
        cx,
    );

    let cards = cx.debug_bounds_with_prefix("answer-");
    let (selector, card) = cards
        .iter()
        .find(|(name, _)| name.ends_with("-file-0"))
        .map(|(name, bounds)| (name.clone(), *bounds))
        .unwrap_or_else(|| panic!("no card for the SVG among {cards:?}"));
    let ready = format!("{selector}-thumbnail-ready");
    assert!(
        cx.debug_bounds_with_prefix(&ready)
            .iter()
            .any(|(name, _)| name == &ready),
        "the SVG is drawn as a picture below the answer: {selector}"
    );
    assert_eq!(card.size, size(px(200.), px(100.)));
}

#[gpui::test]
async fn a_sent_picture_attached_from_a_file_keeps_its_file_name(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder.path().join("holiday.png");
    let bytes = png(40, 20);
    std::fs::write(&path, &bytes).expect("the picture is written");
    write_fake(&app_state, &path, &bytes).await;
    let launcher = seeing_agent();
    let (_view, mut cx) = open_session(app_state, launcher, cx);
    press_composer_menu(&mut cx, "Attach files…");
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    cx.run_until_parked();
    draw(&mut cx);
    assert!(painted(&mut cx, "attached-image-1"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(&mut cx);
    click_painted("sent-image-1-1", &mut cx);
    let labels = shown_labels(&mut cx);
    assert!(
        labels.iter().any(|label| label == "holiday.png"),
        "the viewer names the sent picture by its file: {labels:?}"
    );
}
