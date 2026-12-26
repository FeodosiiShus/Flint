use super::*;
use crate::{
    ToggleReview,
    tests::window::{self, add_session, click_painted, draw, echo_agent},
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
    assert!(inspector.read_with(&cx, |inspector, cx| inspector.is_playing(cx)));

    view.update_in(&mut cx, |this, window, cx| {
        this.activate_session(Some(second), window, cx)
    });
    cx.run_until_parked();
    assert!(!inspector.read_with(&cx, |inspector, cx| inspector.is_playing(cx)));
}
