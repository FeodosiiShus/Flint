//! The files an agent sends, as each harness sends them, and what their cards do.

use std::path::Path;

use fs::Fs as _;
use gpui::{Modifiers, MouseButton, MouseDownEvent};

use super::{view_tests::copied, *};
use crate::{thread::FileSource, thread_view::file_cards};

const CLIP: &[u8] = include_bytes!("../../../test_data/red_then_blue.webm");

/// A 20×10 picture.
fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(20, 10, image::Rgba([255, 0, 0, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a png can be written");
    bytes.into_inner()
}

/// A video that is on the real disk, where FFmpeg reads it, and in the fake one.
async fn clip(app_state: &Arc<AppState>) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder.path().join("demo.webm");
    std::fs::write(&path, CLIP).expect("the video is written");
    write(app_state, &path, CLIP).await;
    (folder, path)
}

async fn write(app_state: &Arc<AppState>, path: &Path, bytes: &[u8]) {
    let fs = app_state.fs.as_fake();
    if let Some(folder) = path.parent() {
        fs.create_dir(folder).await.expect("the folder is made");
    }
    fs.insert_file(path, bytes.to_vec()).await;
}

fn send(launcher: &FakeLauncher, update: Value, cx: &mut VisualTestContext) {
    launcher.agent().update("session-1", update);
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
    draw(cx);
}

fn says(content: Value) -> Value {
    json!({"sessionUpdate": "agent_message_chunk", "content": content})
}

fn link(path: &Path) -> Value {
    json!({"type": "resource_link", "name": path.file_name().and_then(|name| name.to_str()),
        "uri": format!("file://{}", path.display())})
}

fn finished_tool(id: &str, extra: Value) -> Value {
    let mut tool = json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "Send",
        "kind": "other", "status": "completed"});
    if let (Some(tool), Some(extra)) = (tool.as_object_mut(), extra.as_object()) {
        tool.extend(extra.clone());
    }
    tool
}

#[gpui::test]
async fn a_linked_video_is_a_card_that_opens_in_the_panel(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_folder, path) = clip(&app_state).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(&path)), cx);

    assert_bounds(cx, "answer-0-file-0-play");
    assert_bounds(cx, "answer-0-file-0-thumbnail-ready");
    click_at(cx, "answer-0-file-0");
    draw(cx);
    assert_bounds(cx, "video-play-pause");
    let shown = view.read_with(cx, |view, cx| {
        let inspector = view.inspector.as_ref().expect("the panel is open");
        inspector.read(cx).active_file().map(Path::to_path_buf)
    });
    assert_eq!(shown, Some(path));
}

#[gpui::test]
async fn claude_codes_sent_files_are_cards(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/out/shot.png"), &png()).await;
    write(
        &app_state,
        Path::new("/code/app/out/report.pdf"),
        b"%PDF-1.7",
    )
    .await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    send(
        &launcher,
        finished_tool(
            "sent",
            json!({"_meta": {"claudeCode": {"toolName": "SendUserFile"}},
                "rawInput": {"files": ["out/shot.png", "/code/app/out/report.pdf"]}}),
        ),
        cx,
    );

    assert_bounds(cx, "tool-sent-file-0-thumbnail-ready");
    assert_bounds(cx, "tool-sent-file-1");
    assert!(!has_bounds(cx, "tool-sent-file-1-play"));
    assert!(!has_bounds(cx, "tool-sent-file-0-missing"));
}

#[gpui::test]
async fn codexs_viewed_and_mcp_files_are_cards(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/seen.png"), &png()).await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    send(
        &launcher,
        finished_tool(
            "viewed",
            json!({"content": [{"type": "content",
                "content": link(Path::new("/code/app/seen.png"))}]}),
        ),
        cx,
    );
    send(
        &launcher,
        finished_tool(
            "mcp",
            json!({"rawOutput": {"result": {"content": [
                {"type": "resource_link", "name": "take.mp4", "uri": "file:///code/app/take.mp4"}
            ]}, "error": null}}),
        ),
        cx,
    );

    assert_bounds(cx, "tool-viewed-file-0-thumbnail-ready");
    assert_bounds(cx, "tool-mcp-file-0-missing");
}

#[gpui::test]
async fn embedded_audio_and_resources_are_not_lost(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(
        &launcher,
        says(json!({"type": "audio", "data": "AAAA", "mimeType": "audio/wav"})),
        cx,
    );
    send(
        &launcher,
        says(json!({"type": "resource", "resource":
            {"uri": "memory://notes.txt", "text": "remember", "mimeType": "text/plain"}})),
        cx,
    );
    send(
        &launcher,
        finished_tool(
            "made",
            json!({"content": [{"type": "content", "content":
                {"type": "resource", "resource": {"uri": "memory://data.bin", "blob": "AAAA"}}}]}),
        ),
        cx,
    );

    assert_bounds(cx, "answer-0-file-0");
    assert_bounds(cx, "answer-0-file-1");
    assert_bounds(cx, "tool-made-file-0");
}

#[gpui::test]
async fn files_named_in_an_answer_are_cards_and_source_links_are_not(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/out/shot.png"), &png()).await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::KiroCli, &launcher, &app_state, cx);
    let text = "![shot](out/shot.png)\n\n[the video](out/demo.mp4), see `out/build.zip` and \
        /tmp/sound.mp3.\n\n[source](src/main.rs:3), `cargo test`, `clip.mp4`\n\n\
        ```sh\nplay /tmp/inside-code.mp4\n```\n\nAgain [shot](out/shot.png).";
    send(&launcher, says(json!({"type": "text", "text": text})), cx);

    for index in 0..4 {
        assert_bounds(cx, &format!("answer-0-file-{index}"));
    }
    assert!(!has_bounds(cx, "answer-0-file-4"));
    assert_bounds(cx, "answer-0-file-1-missing");
}

#[gpui::test]
async fn pictures_are_bare_in_their_own_size_and_stand_side_by_side(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/one.png"), &png()).await;
    write(&app_state, Path::new("/code/app/two.png"), &png()).await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(Path::new("/code/app/one.png"))), cx);
    send(&launcher, says(link(Path::new("/code/app/two.png"))), cx);

    let first = assert_bounds(cx, "answer-0-file-0");
    let second = assert_bounds(cx, "answer-0-file-1");
    assert_eq!(first.size, gpui::size(px(20.), px(10.)));
    assert_eq!(first.top(), second.top());
    assert_eq!(second.left(), first.right() + px(16.));
}

#[gpui::test]
async fn other_files_and_those_that_cannot_be_shown_are_rows(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/build.zip"), b"PK").await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(Path::new("/code/app/build.zip"))), cx);
    send(&launcher, says(link(Path::new("/code/app/gone.mp4"))), cx);

    let file = assert_bounds(cx, "answer-0-file-0");
    let missing = assert_bounds(cx, "answer-0-file-1");
    assert_bounds(cx, "answer-0-file-1-missing");
    assert!(file.size.height < px(40.));
    // The row has the width of the column, so a short name is never cut off.
    assert!(file.size.width > px(400.));
    assert_eq!(file.size.height, missing.size.height);
    assert_eq!(file.left(), missing.left());
    assert_eq!(missing.top(), file.bottom() + px(16.));
}

#[gpui::test]
async fn a_remote_picture_is_only_fetched_on_a_click(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    send(
        &launcher,
        says(json!({"type": "text", "text": "![chart](https://example.com/chart.png)"})),
        cx,
    );
    assert_eq!(cx.opened_url(), None);
    click_at(cx, "answer-0-file-0");
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/chart.png")
    );
}

#[gpui::test]
async fn a_cards_menu_copies_its_path(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/build.zip"), b"PK").await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(Path::new("/code/app/build.zip"))), cx);
    let card = assert_bounds(cx, "answer-0-file-0");
    cx.simulate_event(MouseDownEvent {
        position: card.center(),
        button: MouseButton::Right,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "MENU_ITEM-Open in Editor");
    click_at(cx, "MENU_ITEM-Copy Path");
    assert_eq!(copied(cx).as_deref(), Some("/code/app/build.zip"));
}

#[gpui::test]
async fn the_disk_is_left_alone_while_the_answer_that_names_a_file_is_typed(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/shot.png"), &png()).await;
    let launcher = working_agent();
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    send(
        &launcher,
        says(json!({"type": "text", "text": "![shot](shot.png)"})),
        cx,
    );
    assert_bounds(cx, "answer-1-file-0");
    assert!(!has_bounds(cx, "answer-1-file-0-thumbnail-ready"));

    send(&launcher, finished_tool("next", json!({})), cx);
    assert_bounds(cx, "answer-1-file-0-thumbnail-ready");
}

/// An agent whose turn never ends on its own.
fn working_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => {
                agent.respond(id, json!({"protocolVersion": 1, "agentCapabilities": {}}))
            }
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }))
}

#[gpui::test]
async fn a_closed_panel_stops_its_video(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_folder, path) = clip(&app_state).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(&path)), cx);
    click_at(cx, "answer-0-file-0");
    draw(cx);
    click_at(cx, "video-play-pause");
    let is_playing = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let inspector = view.inspector.as_ref().expect("the panel is open");
            inspector.read(cx).is_playing(cx)
        })
    };
    assert!(is_playing(cx));

    view.update_in(cx, |view, window, cx| {
        view.toggle_review(&crate::ToggleReview, window, cx)
    });
    cx.run_until_parked();
    assert!(!is_playing(cx));
}

#[gpui::test]
async fn a_picture_written_again_is_read_again(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder.path().join("shot.png");
    std::fs::write(&path, png()).expect("the picture is written");
    write(&app_state, &path, &png()).await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(&path)), cx);
    click_at(cx, "answer-0-file-0");
    draw(cx);
    let resource = gpui::Resource::from(path.clone());
    let width = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let picture = cx.update(|_, cx| cx.fetch_asset::<gpui::ImgResourceLoader>(&resource));
        cx.run_until_parked();
        let picture = picture
            .or_else(|| cx.update(|_, cx| cx.fetch_asset::<gpui::ImgResourceLoader>(&resource)));
        picture
            .and_then(Result::ok)
            .map(|picture| picture.size(0).width.0)
    };
    assert_eq!(width(cx), Some(20));

    let mut wider = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(30, 10)
        .write_to(&mut wider, image::ImageFormat::Png)
        .expect("a png can be written");
    std::fs::write(&path, wider.get_ref()).expect("the picture is written again");
    write(&app_state, &path, wider.get_ref()).await;
    click_at(cx, "answer-0-file-0");
    draw(cx);
    assert_eq!(width(cx), Some(30));
}

#[gpui::test]
async fn a_hidden_window_stops_its_video(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_folder, path) = clip(&app_state).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(&path)), cx);
    click_at(cx, "answer-0-file-0");
    draw(cx);
    click_at(cx, "video-play-pause");
    let is_playing = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let inspector = view.inspector.as_ref().expect("the panel is open");
            inspector.read(cx).is_playing(cx)
        })
    };
    assert!(is_playing(cx));

    cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    cx.run_until_parked();
    assert!(!is_playing(cx));
}

#[gpui::test]
async fn a_sent_file_is_hashed_once_however_often_it_is_drawn(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let before = crate::thread::HASHED_FILES.get();
    send(
        &launcher,
        says(json!({"type": "audio", "data": "AAAA", "mimeType": "audio/wav"})),
        cx,
    );
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        draw(cx);
    }
    assert_eq!(crate::thread::HASHED_FILES.get() - before, 1);
}

fn tall_png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(100, 300, image::Rgba([0, 0, 255, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a png can be written");
    bytes.into_inner()
}

fn long_text() -> Value {
    says(json!({"type": "text", "text": "A paragraph to scroll past.\n\n".repeat(80)}))
}

#[gpui::test]
async fn a_picture_shown_before_has_its_size_at_once(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/tall.png"), &tall_png()).await;
    let launcher = working_agent();
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let tall = link(Path::new("/code/app/tall.png"));
    send(
        &launcher,
        finished_tool(
            "first",
            json!({"content": [{"type": "content", "content": tall}]}),
        ),
        cx,
    );
    let loaded = assert_bounds(cx, "tool-first-file-0").size;
    assert_eq!(loaded, gpui::size(px(100.), px(300.)));

    // The answer that is being typed reads nothing from the disk.
    send(&launcher, says(tall), cx);
    assert_eq!(assert_bounds(cx, "answer-2-file-0").size, loaded);
}

#[gpui::test]
async fn a_picture_that_loads_leaves_the_end_in_sight(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/tall.png"), &tall_png()).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, long_text(), cx);
    send(&launcher, says(link(Path::new("/code/app/tall.png"))), cx);
    draw(cx);

    let picture = assert_bounds(cx, "answer-0-file-0");
    assert_eq!(picture.size.height, px(300.));
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(picture.bottom() < viewport.height);
    view.read_with(cx, |view, cx| {
        assert!(view.timeline.read(cx).list.is_following_tail());
    });
}

#[gpui::test]
async fn a_picture_that_loads_below_leaves_what_is_read_in_place(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/tall.png"), &tall_png()).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, long_text(), cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    let middle = gpui::point(viewport.width / 2., viewport.height / 3.);
    scroll_wheel(cx, middle, 0., 600.);
    draw(cx);
    let read = scroll_top(&view, cx);

    send(&launcher, says(link(Path::new("/code/app/tall.png"))), cx);
    assert_eq!(scroll_top(&view, cx), read);
    assert!(is_read(Path::new("/code/app/tall.png"), cx));
}

#[gpui::test]
async fn a_picture_unfolds_once_and_stays(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/tall.png"), &tall_png()).await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, says(link(Path::new("/code/app/tall.png"))), cx);
    let shown = assert_bounds(cx, "answer-0-file-0");
    assert_bounds(cx, "answer-0-file-0-thumbnail-ready");

    for update in [
        says(json!({"type": "text", "text": "More."})),
        finished_tool("next", json!({})),
    ] {
        launcher.agent().update("session-1", update);
        cx.run_until_parked();
        draw(cx);
        assert_eq!(assert_bounds(cx, "answer-0-file-0").size, shown.size);
        assert_bounds(cx, "answer-0-file-0-thumbnail-ready");
    }
}

fn is_read(path: &Path, cx: &mut VisualTestContext) -> bool {
    let source = FileSource::Local(path.to_path_buf());
    cx.update(|_, cx| file_cards::has_known_size(&source, cx))
}

fn scroll_to_entry(view: &Entity<ThreadView>, item_ix: usize, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.timeline.update(cx, |timeline, cx| {
            timeline.list.scroll_to(gpui::ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
            cx.notify();
        });
    });
}

/// Where the entry `ix` is on the screen.
fn entry_top(view: &Entity<ThreadView>, ix: usize, cx: &mut VisualTestContext) -> gpui::Pixels {
    view.read_with(cx, |view, cx| {
        let bounds = view.timeline.read(cx).list.bounds_for_item(ix);
        bounds.expect("the entry is laid out").top()
    })
}

#[gpui::test]
async fn a_picture_above_the_screen_is_not_read_and_moves_nothing(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/tall.png"), &tall_png()).await;
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    let tall = link(Path::new("/code/app/tall.png"));
    launcher.agent().update(
        "session-1",
        finished_tool(
            "first",
            json!({"content": [{"type": "content", "content": tall}]}),
        ),
    );
    launcher.agent().update("session-1", long_text());
    cx.run_until_parked();

    scroll_to_entry(&view, 1, cx);
    // Drawn without letting the background read the file yet.
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let read = scroll_top(&view, cx);
    assert_eq!(read.0, 1);
    let top = entry_top(&view, 1, cx);
    cx.run_until_parked();
    draw(cx);
    assert_eq!(scroll_top(&view, cx), read);
    assert_eq!(entry_top(&view, 1, cx), top);
    assert!(!is_read(Path::new("/code/app/tall.png"), cx));

    // Once read, the picture is there at once when its step comes back into sight.
    scroll_to_entry(&view, 0, cx);
    draw(cx);
    scroll_to_entry(&view, 1, cx);
    draw(cx);
    draw(cx);
    scroll_to_entry(&view, 0, cx);
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert_bounds(cx, "tool-first-file-0-thumbnail-ready");
}

#[gpui::test]
async fn a_picture_drawn_again_is_there_at_once_while_the_answer_is_typed(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/code/app/tall.png"), &tall_png()).await;
    let launcher = working_agent();
    let (_view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let tall = link(Path::new("/code/app/tall.png"));
    send(
        &launcher,
        finished_tool(
            "first",
            json!({"content": [{"type": "content", "content": tall}]}),
        ),
        cx,
    );
    send(&launcher, says(tall), cx);
    assert_bounds(cx, "answer-2-file-0-thumbnail-ready");
}

/// As large as a picture is shown at all, so that a few of them fill what is kept of frames.
fn wide_png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(1440, 800, image::Rgba([0, 255, 0, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a png can be written");
    bytes.into_inner()
}

#[gpui::test]
async fn a_picture_whose_frame_was_let_go_keeps_its_place(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let bytes = wide_png();
    for index in 0..9 {
        write(
            &app_state,
            Path::new(&format!("/code/app/{index}.png")),
            &bytes,
        )
        .await;
    }
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    for index in 0..9 {
        let picture = link(Path::new(&format!("/code/app/{index}.png")));
        send(
            &launcher,
            finished_tool(
                &format!("shot{index}"),
                json!({"content": [{"type": "content", "content": picture}]}),
            ),
            cx,
        );
    }

    scroll_to_entry(&view, 0, cx);
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert!(!has_bounds(cx, "tool-shot0-file-0-thumbnail-ready"));
    let place = assert_bounds(cx, "tool-shot0-file-0").size;
    assert_eq!(place, gpui::size(px(720.), px(400.)));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "tool-shot0-file-0-thumbnail-ready");
    assert_eq!(assert_bounds(cx, "tool-shot0-file-0").size, place);
}
