use super::*;
use crate::{
    ToggleReview,
    tests::window::{self, add_session, click_painted, draw, echo_agent},
    thread::{AgentFile, FileSource, ThreadEntry},
};

#[gpui::test]
async fn binary_and_missing_files_say_why_they_are_not_shown(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(path("data.bin"), vec![0x89, b'P', b'N', b'G', 0, 1, 2])
        .await;
    fs.insert_file(path("logo.png"), vec![0x89, b'P', b'N', b'G', 0, 1, 2])
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("data.bin"), window, cx);
        inspector.open_file(path("logo.png"), window, cx);
        inspector.open_file(path("gone.rs"), window, cx);
        inspector.open_file(path("gone.mp4"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(
            tab_text(inspector, &path("data.bin"), cx).as_deref(),
            Some("<failed: This is a binary file.>")
        );
        assert_eq!(
            tab_text(inspector, &path("logo.png"), cx).as_deref(),
            Some("<image>")
        );
        assert_eq!(
            tab_text(inspector, &path("gone.mp4"), cx).as_deref(),
            Some("<failed: The file no longer exists.>")
        );
        assert_eq!(
            tab_text(inspector, &path("gone.rs"), cx).as_deref(),
            Some("<failed: The file no longer exists.>")
        );
    });
}

#[gpui::test]
async fn a_video_stops_when_another_session_is_shown(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let folder = tempfile::tempdir().expect("a temporary folder");
    let video = folder.path().join("demo.webm");
    let clip = include_bytes!("../../../test_data/red_then_blue.webm");
    std::fs::write(&video, clip).expect("the video is written");
    let fs = app_state.fs.as_fake();
    fs.create_dir(folder.path())
        .await
        .expect("the folder is made");
    fs.insert_file(&video, clip.to_vec()).await;
    let (view, mut cx) = window::open(app_state, Vec::new(), echo_agent(), cx);
    let first = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
    let second = add_session(&view, Harness::Codex, "second", &mut cx);
    let inspector = view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(first), window, cx);
        let session = this.active_session().expect("a session is shown");
        let inspector = session.view.clone().update(cx, |view, cx| {
            view.toggle_review(&ToggleReview, window, cx);
            view.review_panel().cloned()
        });
        let inspector = inspector.expect("the panel is open");
        inspector.update(cx, |inspector, cx| inspector.open_file(video, window, cx));
        inspector
    });
    cx.run_until_parked();
    draw(&mut cx);
    click_painted("video-play-pause", &mut cx);
    assert!(inspector.read_with(&cx, |inspector, cx| {
        inspector.tabs.iter().any(|tab| tab.content.is_playing(cx))
    }));

    view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(second), window, cx)
    });
    cx.run_until_parked();
    assert!(!inspector.read_with(&cx, |inspector, cx| {
        inspector.tabs.iter().any(|tab| tab.content.is_playing(cx))
    }));
}

#[gpui::test]
async fn a_picture_has_its_place_at_once_when_its_session_is_shown_again(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(100, 60, image::Rgba([255, 0, 0, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a png can be written");
    let fs = app_state.fs.as_fake();
    fs.create_dir(Path::new("/pictures"))
        .await
        .expect("the folder is made");
    fs.insert_file("/pictures/shot.png", bytes.into_inner())
        .await;
    let (view, mut cx) = window::open(app_state, Vec::new(), echo_agent(), cx);
    let first = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
    let second = add_session(&view, Harness::Codex, "second", &mut cx);
    view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(first), window, cx);
        let session = this.active_session().expect("a session is shown");
        let thread = session.thread.clone();
        thread.update(cx, |thread, cx| {
            let mut tool = crate::tests::simple_tool();
            tool.id = "shot".into();
            tool.files = vec![AgentFile {
                source: FileSource::Local("/pictures/shot.png".into()),
                name: "shot.png".into(),
            }];
            thread.entries.extend([ThreadEntry::Tool(tool)]);
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(&mut cx);
    let shown = cx
        .debug_bounds("tool-shot-file-0")
        .expect("the picture is shown");
    assert_eq!(shown.size, gpui::size(px(100.), px(60.)));

    view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(second), window, cx)
    });
    draw(&mut cx);
    draw(&mut cx);
    view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(first), window, cx)
    });
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let again = cx
        .debug_bounds("tool-shot-file-0")
        .expect("the picture has its place");
    assert_eq!(again.size, shown.size);
}

#[gpui::test]
async fn a_video_stops_when_its_tab_is_no_longer_shown(cx: &mut TestAppContext) {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let folder = tempfile::tempdir().expect("a temporary folder");
    let video = folder.path().join("demo.webm");
    let note = folder.path().join("note.txt");
    let clip = include_bytes!("../../../test_data/red_then_blue.webm");
    std::fs::write(&video, clip).expect("the video is written");
    let fs = app_state.fs.as_fake();
    fs.create_dir(folder.path())
        .await
        .expect("the folder is made");
    fs.insert_file(&video, clip.to_vec()).await;
    fs.insert_file(&note, b"note\n".to_vec()).await;
    let (view, mut cx) = window::open(app_state, Vec::new(), echo_agent(), cx);
    let first = add_session(&view, Harness::ClaudeCode, "first", &mut cx);
    let inspector = view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(first), window, cx);
        let session = this.active_session().expect("a session is shown");
        let inspector = session.view.clone().update(cx, |view, cx| {
            view.toggle_review(&ToggleReview, window, cx);
            view.review_panel().cloned()
        });
        let inspector = inspector.expect("the panel is open");
        inspector.update(cx, |inspector, cx| inspector.open_file(video, window, cx));
        inspector
    });
    cx.run_until_parked();
    draw(&mut cx);
    click_painted("video-play-pause", &mut cx);
    assert!(inspector.read_with(&cx, |inspector, cx| {
        inspector.tabs.iter().any(|tab| tab.content.is_playing(cx))
    }));

    view.update_in(&mut cx, |this, window, cx| {
        let thread_view = this
            .active_session()
            .expect("a session is shown")
            .view
            .clone();
        let inspector = thread_view
            .read(cx)
            .review_panel()
            .cloned()
            .expect("the panel is open");
        inspector.update(cx, |inspector, cx| inspector.open_file(note, window, cx));
    });
    cx.run_until_parked();
    assert!(!inspector.read_with(&cx, |inspector, cx| {
        inspector.tabs.iter().any(|tab| tab.content.is_playing(cx))
    }));
}

fn tab_language(
    inspector: &Entity<Inspector>,
    file: &Path,
    cx: &mut VisualTestContext,
) -> Option<String> {
    inspector.read_with(cx, |inspector, cx| {
        let tab = inspector
            .tabs
            .iter()
            .find(|tab| tab.path == file)
            .expect("the tab is open");
        let FileContent::Loaded { text_diff, .. } = &tab.content else {
            panic!("the text is loaded");
        };
        text_diff
            .buffer
            .read(cx)
            .language()
            .map(|language| language.name().to_string())
    })
}

async fn rename_file(fs: &FakeFs, from: &Path, to: &Path, cx: &mut VisualTestContext) {
    fs.rename(from, to, fs::RenameOptions::default())
        .await
        .expect("the file is renamed");
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(250));
        cx.run_until_parked();
    }
}

#[gpui::test]
async fn a_renamed_file_takes_the_colors_of_its_new_name(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let language_registry = Arc::new(LanguageRegistry::test(cx.executor()));
    language_registry.add(language::rust_lang());
    let (inspector, cx) = open_inspector(fs.clone(), Some(language_registry), cx);
    inspector.update(cx, |inspector, cx| {
        super::disk_helpers::set_on_screen(inspector, true, cx);
    });
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("b.txt"), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        tab_language(&inspector, &path("b.txt"), cx).as_deref(),
        Some("Plain Text")
    );

    rename_file(&fs, &path("b.txt"), &path("b.rs"), cx).await;
    assert_eq!(
        tab_language(&inspector, &path("b.rs"), cx).as_deref(),
        Some("Rust")
    );

    rename_file(&fs, &path("b.rs"), &path("b.txt"), cx).await;
    assert_eq!(
        tab_language(&inspector, &path("b.txt"), cx).as_deref(),
        Some("Plain Text")
    );
}
