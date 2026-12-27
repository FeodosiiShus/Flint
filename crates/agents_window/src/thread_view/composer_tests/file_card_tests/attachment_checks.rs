//! Attachments both ways, only through what a user does: the plus menu, the clipboard, a drop and
//! clicks.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use workspace::{MultiWorkspace, invalid_item_view::InvalidItemView};

use super::*;

/// Bytes that are not text, as in any PDF, archive or video.
const BINARY: &[u8] = &[0x25, 0x50, 0xff, 0xfe, 0x00, 0x00];
const FILES: [&str; 6] = [
    "report.pdf",
    "bundle.zip",
    "take.mp4",
    "sound.wav",
    "blob",
    "notes.txt",
];

#[derive(Clone, Copy)]
enum Way {
    PlusMenu,
    Paste,
    Drop,
}

fn taking_agent(takes_images: bool) -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(move |message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {"promptCapabilities":
                    {"image": takes_images, "embeddedContext": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

fn paths() -> Vec<PathBuf> {
    FILES
        .iter()
        .chain(&["shot.png"])
        .map(|name| Path::new("/outside").join(name))
        .collect()
}

fn drop_at(position: gpui::Point<gpui::Pixels>, paths: Vec<PathBuf>, cx: &mut VisualTestContext) {
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: gpui::ExternalPaths(paths.into()),
    });
    draw(cx);
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
}

fn bubble(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| {
        view.timeline
            .read(cx)
            .messages
            .first()
            .and_then(Option::as_ref)
            .map(|message| message.markdown.read(cx).source().to_string())
            .unwrap_or_default()
    })
}

async fn every_type_reaches_the_agent_and_the_bubble(way: Way, cx: &mut TestAppContext) {
    let app_state = init(cx);
    for name in FILES {
        let bytes: &[u8] = if name == "notes.txt" {
            b"notes"
        } else {
            BINARY
        };
        write(&app_state, &Path::new("/outside").join(name), bytes).await;
    }
    write(&app_state, Path::new("/outside/shot.png"), &png()).await;
    for harness in Harness::ALL {
        let launcher = taking_agent(true);
        let (view, cx) = open(harness, &launcher, &app_state, cx);
        draw(cx);
        match way {
            Way::PlusMenu => {
                press_composer_menu(cx, "Attach files…");
                cx.simulate_path_prompt_response(|_| Some(paths()));
                cx.run_until_parked();
            }
            Way::Paste => {
                cx.write_to_clipboard(gpui::ClipboardItem {
                    entries: vec![gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                        paths().into(),
                    ))],
                });
                cx.simulate_keystrokes("cmd-v");
                cx.run_until_parked();
            }
            Way::Drop => {
                let position = assert_bounds(cx, "thread-composer").center();
                drop_at(position, paths(), cx);
            }
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        draw(cx);

        let sent = prompts(&launcher);
        assert_eq!(sent.len(), 1, "{harness:?}");
        let blocks = sent[0].as_array().expect("the prompt has blocks");
        let text = blocks[0]["text"].as_str().unwrap_or_default().to_string();
        let shown = bubble(&view, cx);
        for name in FILES {
            let path = format!("/outside/{name}");
            assert!(text.contains(&path), "{harness:?}: {name} in {text}");
            assert!(shown.contains(&path), "{harness:?}: {name} in {shown}");
            if harness != Harness::Omp {
                let uri = format!("file://{path}");
                assert!(
                    blocks.iter().any(|block| block["uri"] == uri.as_str()
                        || block["resource"]["uri"] == uri.as_str()),
                    "{harness:?}: {name} is linked in {blocks:?}"
                );
            }
        }
        assert!(
            blocks.iter().any(|block| block["type"] == "image"
                && block["data"] == BASE64_STANDARD.encode(png()).as_str()),
            "{harness:?}: the picture is sent"
        );
        assert_bounds(cx, "message-text-0");
        assert_bounds(cx, "sent-image-0-1");
    }
}

#[gpui::test]
async fn sent_from_the_plus_menu(cx: &mut TestAppContext) {
    every_type_reaches_the_agent_and_the_bubble(Way::PlusMenu, cx).await;
}

#[gpui::test]
async fn sent_after_pasting(cx: &mut TestAppContext) {
    every_type_reaches_the_agent_and_the_bubble(Way::Paste, cx).await;
}

#[gpui::test]
async fn sent_after_dropping_on_the_message_field(cx: &mut TestAppContext) {
    every_type_reaches_the_agent_and_the_bubble(Way::Drop, cx).await;
}

#[gpui::test]
async fn a_file_dropped_on_the_conversation_is_attached(cx: &mut TestAppContext) {
    let app_state = init(cx);
    write(&app_state, Path::new("/outside/notes.txt"), b"notes").await;
    let launcher = taking_agent(true);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    send(
        &launcher,
        says(json!({"type": "text", "text": "Hello."})),
        cx,
    );
    let position = assert_bounds(cx, "timeline-row-content-0").center();
    drop_at(position, vec!["/outside/notes.txt".into()], cx);
    assert_eq!(composer_text(&view, cx), "@/outside/notes.txt ");
}

#[gpui::test]
async fn a_pasted_screenshot_is_not_lost_with_an_agent_without_pictures(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = taking_agent(false);
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.simulate_input("look");
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    assert_bounds(cx, "pictures-not-taken");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(prompts(&launcher).is_empty(), "nothing is sent");
    assert_eq!(composer_text(&view, cx), "[Image #1] look");

    click_at(cx, "remove-attached-image-1");
    draw(cx);
    assert!(!has_bounds(cx, "pictures-not-taken"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        prompts(&launcher),
        [json!([{"type": "text", "text": "look"}])]
    );
}

fn panel_file(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, cx| {
        let inspector = view.inspector.as_ref()?;
        let path = inspector.read(cx).active_file()?;
        Some(path.file_name()?.to_string_lossy().into_owned())
    })
}

fn blob(uri: &str, bytes: &[u8]) -> Value {
    says(json!({"type": "resource", "resource":
        {"uri": uri, "blob": BASE64_STANDARD.encode(bytes)}}))
}

#[gpui::test]
async fn an_embedded_picture_file_is_shown_and_opens(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, blob("memory://chart.png", &png()), cx);
    assert_bounds(cx, "answer-0-file-0-thumbnail-ready");
    click_at(cx, "answer-0-file-0");
    draw(cx);
    assert_eq!(panel_file(&view, cx).as_deref(), Some("chart.png"));
}

#[gpui::test]
async fn an_embedded_video_is_a_card_that_opens_in_the_panel(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::Omp, &launcher, &app_state, cx);
    send(&launcher, blob("memory://clip.webm", CLIP), cx);
    click_at(cx, "answer-0-file-0");
    draw(cx);
    assert_eq!(panel_file(&view, cx).as_deref(), Some("clip.webm"));
}

/// What the editor shows after the card of `name` was clicked: `Ok` for the file itself.
async fn clicked_open(name: &str, bytes: &[u8], cx: &mut TestAppContext) -> Result<(), String> {
    let app_state = init(cx);
    cx.executor().allow_parking();
    cx.update(|cx| {
        cx.set_global(db::AppDatabase::test_new());
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        workspace::init(app_state.clone(), cx);
    });
    let path = Path::new("/code/app").join(name);
    write(&app_state, &path, bytes).await;
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    send(&launcher, says(link(&path)), cx);
    click_at(cx, "answer-0-file-0");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let window = cx
            .windows()
            .into_iter()
            .find_map(|window| window.downcast::<MultiWorkspace>())
            .ok_or("no editor window opened")?;
        let workspace = window
            .read(cx)
            .map_err(|error| error.to_string())?
            .workspace();
        let item = workspace
            .read(cx)
            .active_item(cx)
            .ok_or("the editor shows nothing")?;
        match item.downcast::<InvalidItemView>() {
            Some(_) => Err("the editor says \"Could not open file\"".to_string()),
            None => Ok(()),
        }
    })
}

#[gpui::test]
async fn a_text_file_of_the_answer_opens(cx: &mut TestAppContext) {
    assert_eq!(clicked_open("notes.txt", b"notes", cx).await, Ok(()));
}

/// A folder on the real disk, which the check of a file's type reads, and in the fake one.
struct Files {
    folder: tempfile::TempDir,
    app_state: Arc<AppState>,
}

impl Files {
    fn new(cx: &mut TestAppContext) -> Self {
        let app_state = init(cx);
        cx.update(|cx| {
            cx.set_global(db::AppDatabase::test_new());
            release_channel::init(semver::Version::new(0, 0, 0), cx);
            workspace::init(app_state.clone(), cx);
        });
        cx.executor().allow_parking();
        Self {
            folder: tempfile::tempdir().expect("a temporary folder"),
            app_state,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        let folder = std::fs::canonicalize(self.folder.path()).expect("the folder is there");
        folder.join(name)
    }

    async fn add(&self, name: &str) -> PathBuf {
        let path = self.path(name);
        std::fs::write(&path, BINARY).expect("the file is written");
        write(&self.app_state, &path, BINARY).await;
        path
    }

    async fn link(&self, name: &str, target: &str) -> PathBuf {
        let (path, target) = (self.path(name), self.add(target).await);
        std::os::unix::fs::symlink(&target, &path).expect("the link is made");
        let fs = self.app_state.fs.as_fake();
        fs.create_symlink(&path, target)
            .await
            .expect("the link is made");
        path
    }

    /// Clicks the card of `path` in an answer, and says what the system was asked to open.
    async fn click(&self, path: &Path, cx: &mut TestAppContext) -> Vec<PathBuf> {
        let launcher = agent(json!([]), json!([]));
        let (_view, cx) = open(Harness::ClaudeCode, &launcher, &self.app_state, cx);
        send(&launcher, says(link(path)), cx);
        click_at(cx, "answer-0-file-0");
        cx.run_until_parked();
        cx.opened_with_system()
    }
}

#[gpui::test]
async fn a_pdf_of_the_answer_opens(cx: &mut TestAppContext) {
    let files = Files::new(cx);
    let path = files.add("report.pdf").await;
    assert_eq!(files.click(&path, cx).await, [path]);
}

#[gpui::test]
async fn an_archive_of_the_answer_opens(cx: &mut TestAppContext) {
    let files = Files::new(cx);
    let path = files.add("build.zip").await;
    assert_eq!(files.click(&path, cx).await, [path]);
}

#[gpui::test]
async fn a_sound_of_the_answer_opens(cx: &mut TestAppContext) {
    let files = Files::new(cx);
    let path = files.add("sound.wav").await;
    assert_eq!(files.click(&path, cx).await, [path]);
}

#[gpui::test]
async fn a_document_name_that_leads_to_a_program_does_not_open_it(cx: &mut TestAppContext) {
    let files = Files::new(cx);
    let path = files.link("report.pdf", "run.command").await;
    assert_eq!(files.click(&path, cx).await, Vec::<PathBuf>::new());
    assert_eq!(cx.revealed_paths(), [files.path("run.command")]);
}

#[gpui::test]
async fn a_document_name_that_leads_to_another_type_only_shows_it(cx: &mut TestAppContext) {
    let files = Files::new(cx);
    let path = files.link("report.pdf", "page.html").await;
    assert_eq!(files.click(&path, cx).await, Vec::<PathBuf>::new());
    assert_eq!(cx.revealed_paths(), [files.path("page.html")]);
}

#[gpui::test]
async fn a_program_of_the_answer_is_not_opened(cx: &mut TestAppContext) {
    let files = Files::new(cx);
    let path = files.add("run.command").await;
    assert_eq!(files.click(&path, cx).await, Vec::<PathBuf>::new());
}

#[gpui::test]
async fn an_application_of_the_answer_is_not_opened(cx: &mut TestAppContext) {
    let files = Files::new(cx);
    let path = files.add("Tool.app").await;
    assert_eq!(files.click(&path, cx).await, Vec::<PathBuf>::new());
}

#[gpui::test]
async fn a_screenshot_pasted_into_a_waiting_message_is_not_lost(cx: &mut TestAppContext) {
    let app_state = init(cx);
    // Its turn never ends, so the second message waits.
    let launcher = Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            _ => {}
        }
    }));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    for text in ["first", "second"] {
        cx.simulate_input(text);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    click_at(cx, "thread-queue-change-0");
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        png(),
    )));
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "attached-image-1");
    assert_bounds(cx, "queued-pictures-not-taken");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "thread-queue-edit-0");

    click_at(cx, "remove-attached-image-1");
    draw(cx);
    assert!(!has_bounds(cx, "queued-pictures-not-taken"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "thread-queue-edit-0"));
}
