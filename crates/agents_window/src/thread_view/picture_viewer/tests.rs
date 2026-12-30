mod diagrams;
mod picture_faults_tests;
mod zoom;

use std::{path::PathBuf, sync::Arc};

use fs::Fs as _;
use gpui::{ClipboardItem, TestAppContext, VisualTestContext, px};
use serde_json::json;
use workspace::AppState;

use super::{ViewPictures, ViewedPicture};
use crate::{
    Harness,
    acp::tests::{FakeLauncher, method},
    tests::window::{self, add_session, click_painted, draw, painted},
};

/// An agent that takes pictures.
fn seeing_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

fn paste(cx: &mut VisualTestContext, bytes: &[u8]) {
    cx.write_to_clipboard(ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes.to_vec(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
}

#[gpui::test]
async fn an_attached_picture_opens_large_and_closes_again(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let (view, mut cx) = window::open(app_state, Vec::new(), seeing_agent(), cx);
    let cx = &mut cx;
    cx.simulate_input("Look ");
    paste(cx, &png(40, 20));
    paste(cx, &png(30, 20));
    let text = window::prompt_text(&view, cx);

    click_painted("attached-image-1", cx);
    assert!(painted(cx, "picture-viewer-1"));
    assert!(painted(cx, "image-preview"));
    cx.simulate_keystrokes("right");
    assert!(painted(cx, "picture-viewer-2"));
    cx.simulate_keystrokes("right");
    assert!(painted(cx, "picture-viewer-1"));
    cx.simulate_keystrokes("left");
    assert!(painted(cx, "picture-viewer-2"));

    cx.simulate_keystrokes("escape");
    assert!(!painted(cx, "picture-viewer"));
    // Nothing was sent or removed, and typing goes on where it was.
    assert_eq!(window::prompt_text(&view, cx), text);
    cx.simulate_input("!");
    assert_eq!(window::prompt_text(&view, cx), format!("{text}!"));

    click_painted("attached-image-2", cx);
    click_painted("picture-viewer-close", cx);
    assert!(!painted(cx, "picture-viewer"));

    click_painted("attached-image-2", cx);
    cx.simulate_click(gpui::point(px(5.), px(100.)), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!painted(cx, "picture-viewer"));
    assert_eq!(window::prompt_text(&view, cx), format!("{text}!"));

    cx.simulate_keystrokes("cmd-alt-shift-i");
    assert!(painted(cx, "picture-viewer-1"));
}

#[gpui::test]
async fn a_sent_picture_opens_large(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let (view, mut cx) = window::open(app_state, Vec::new(), seeing_agent(), cx);
    let cx = &mut cx;
    let session = add_session(&view, Harness::ClaudeCode, "first", cx);
    view.update_in(cx, |this, window, cx| {
        this.activate_session(Some(session), window, cx)
    });
    draw(cx);
    paste(cx, b"first");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    click_painted("sent-image-1-1", cx);
    assert!(painted(cx, "picture-viewer-1"));
    assert!(!painted(cx, "picture-viewer-open"));
}

#[gpui::test]
async fn a_pasted_picture_has_no_open_in_app_action(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let (_view, mut cx) = window::open(app_state, Vec::new(), seeing_agent(), cx);
    let cx = &mut cx;
    paste(cx, &png(40, 20));
    click_painted("attached-image-1", cx);
    assert!(painted(cx, "picture-viewer-copy"));
    assert!(painted(cx, "picture-viewer-close"));
    assert!(!painted(cx, "picture-viewer-open"));
}

#[gpui::test]
async fn a_picture_file_written_again_is_read_again(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path: PathBuf = folder.path().join("shot.png");
    let picture = |width| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(width, 10)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("a png can be written");
        bytes.into_inner()
    };
    std::fs::write(&path, picture(20)).expect("the picture is written");
    app_state
        .fs
        .as_fake()
        .create_dir(folder.path())
        .await
        .expect("the folder is made");
    app_state.fs.as_fake().insert_file(&path, picture(20)).await;
    let (_view, mut cx) = window::open(app_state, Vec::new(), seeing_agent(), cx);
    let cx = &mut cx;
    let resource = gpui::Resource::from(path.clone());
    let width = |cx: &mut VisualTestContext| {
        let action = ViewPictures {
            pictures: Arc::from([ViewedPicture::File(path.clone())]),
            index: 0,
        };
        cx.update(|window, cx| window.dispatch_action(Box::new(action), cx));
        draw(cx);
        let picture = cx.update(|_, cx| cx.fetch_asset::<gpui::ImgResourceLoader>(&resource));
        cx.run_until_parked();
        let picture = picture
            .or_else(|| cx.update(|_, cx| cx.fetch_asset::<gpui::ImgResourceLoader>(&resource)));
        cx.simulate_keystrokes("escape");
        picture
            .and_then(Result::ok)
            .map(|picture| picture.size(0).width.0)
    };
    assert_eq!(width(cx), Some(20));
    std::fs::write(&path, picture(30)).expect("the picture is written again");
    assert_eq!(width(cx), Some(30));
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(width, height)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a png can be written");
    bytes.into_inner()
}

fn click(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_click(position, gpui::Modifiers::none());
    cx.run_until_parked();
}

fn preview(cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    draw(cx);
    draw(cx);
    cx.debug_bounds("image-preview")
        .expect("the picture is shown")
}

#[gpui::test]
async fn a_small_picture_keeps_its_size_and_a_click_beside_a_picture_closes(
    cx: &mut TestAppContext,
) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let (view, mut cx) = window::open(app_state, Vec::new(), seeing_agent(), cx);
    let cx = &mut cx;
    paste(cx, &png(40, 20));
    paste(cx, &png(4000, 500));
    let text = window::prompt_text(&view, cx);

    click_painted("attached-image-1", cx);
    let small = preview(cx);
    assert!(small.size.width <= px(40.) && small.size.height <= px(20.));
    click(cx, small.center());
    assert!(painted(cx, "picture-viewer"));
    click(cx, gpui::point(small.right() + px(20.), small.center().y));
    assert!(!painted(cx, "picture-viewer"));
    cx.simulate_input("a");

    click_painted("attached-image-2", cx);
    let wide = preview(cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(wide.size.width < viewport.width);
    click(cx, gpui::point(wide.center().x, wide.top() - px(20.)));
    assert!(!painted(cx, "picture-viewer"));
    cx.simulate_input("b");

    click_painted("attached-image-2", cx);
    click_painted("picture-viewer-close", cx);
    cx.simulate_input("c");
    assert_eq!(window::prompt_text(&view, cx), format!("{text}abc"));
}

/// Sends a message, has the agent answer with `content` and clicks the card it got.
fn answer_and_click(
    content: serde_json::Value,
    app_state: Arc<AppState>,
    suffix: &str,
    cx: &mut TestAppContext,
) {
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let launcher = seeing_agent();
    let (view, mut cx) = window::open(app_state, Vec::new(), launcher.clone(), cx);
    let cx = &mut cx;
    let session = add_session(&view, Harness::ClaudeCode, "first", cx);
    view.update_in(cx, |this, window, cx| {
        this.activate_session(Some(session), window, cx)
    });
    draw(cx);
    cx.simulate_input("show");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": content}),
    );
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    let cards = cx.debug_bounds_with_prefix("answer-");
    let card = cards
        .iter()
        .find(|(name, _)| name.ends_with(suffix))
        .map(|(_, bounds)| *bounds)
        .unwrap_or_else(|| panic!("no {suffix} among {cards:?}"));
    click(cx, card.center());
    assert!(painted(cx, "picture-viewer"));
    assert!(painted(cx, "picture-viewer-open"));
}

#[gpui::test]
async fn a_picture_of_an_answer_opens_large(cx: &mut TestAppContext) {
    use base64::{Engine as _, prelude::BASE64_STANDARD};
    let app_state = window::init(cx);
    let content = json!({"type": "image", "mimeType": "image/png",
        "data": BASE64_STANDARD.encode(png(40, 20))});
    answer_and_click(content, app_state, "-picture-0", cx);
}

#[gpui::test]
async fn a_picture_file_of_an_answer_opens_large(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = std::fs::canonicalize(folder.path())
        .expect("the folder is there")
        .join("shot.png");
    let bytes = png(40, 20);
    std::fs::write(&path, &bytes).expect("the picture is written");
    let fs = app_state.fs.as_fake();
    fs.create_dir(path.parent().expect("the picture has a folder"))
        .await
        .expect("the folder is made");
    fs.insert_file(&path, bytes).await;
    let content = json!({"type": "resource_link", "name": "shot.png",
        "uri": format!("file://{}", path.display())});
    answer_and_click(content, app_state, "-file-0", cx);
}

#[gpui::test]
async fn a_picture_file_with_a_hash_opens_in_the_system_app(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path: PathBuf = std::fs::canonicalize(folder.path())
        .expect("the folder is there")
        .join("shot #1?.png");
    std::fs::write(&path, png(20, 10)).expect("the picture is written");
    let (_view, mut cx) = window::open(app_state, Vec::new(), seeing_agent(), cx);
    let cx = &mut cx;
    cx.executor().allow_parking();
    let action = ViewPictures {
        pictures: Arc::from([ViewedPicture::File(path.clone())]),
        index: 0,
    };
    cx.update(|window, cx| window.dispatch_action(Box::new(action), cx));
    draw(cx);
    click_painted("picture-viewer-open", cx);
    cx.run_until_parked();
    assert_eq!(cx.opened_with_system(), [path]);
}
