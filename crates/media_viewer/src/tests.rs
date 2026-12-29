use std::{
    any::TypeId,
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use fs::FakeFs;
use gpui::{
    BorrowAppContext as _, Entity, Focusable as _, Modifiers, MouseButton, Point, RenderImage,
    SharedString, TestAppContext, VisualTestContext, point, px, size,
};
use project::{Project, ProjectPath, WorktreeId};
use serde_json::json;
use settings::SettingsStore;
use util::rel_path::rel_path;
use workspace::{
    ItemHandle, Pane, Workspace,
    invalid_item_view::InvalidItemView,
    item::{ItemBufferKind, TabContentParams},
    pane,
};

use crate::{
    ImageView, VideoView, is_video_file, tab_title,
    video_player::{PlaybackStatus, VideoBackend, VideoFrame, create_video_backend},
    video_view::format_time,
};

mod picture_faults_tests;
mod video_seek_pixels;

const TEST_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

const FAILED_VIDEO_MESSAGE: &str = "Could not play this video.";
const VIDEO_DURATION: f64 = 100.0;
const INITIAL_VIDEO_TIME: f64 = 10.0;

fn png_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(width, height, image::Rgba(color))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a png can be written");
    bytes.into_inner()
}

fn painted_checkerboards(cx: &mut VisualTestContext) -> Vec<gpui::Bounds<gpui::Pixels>> {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .filter(|quad| format!("{:?}", quad.background).starts_with("Checkerboard"))
            .map(|quad| quad.bounds.map(|side| px(side.as_f32() / scale)))
            .collect()
    })
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        crate::init(cx);
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.preview_tabs.get_or_insert_default().enabled = Some(true);
            });
        });
    });
}

fn first_worktree_id(project: &Entity<Project>, cx: &TestAppContext) -> WorktreeId {
    cx.update(|cx| {
        project
            .read(cx)
            .worktrees(cx)
            .next()
            .expect("the project has a worktree")
            .read(cx)
            .id()
    })
}

async fn open_workspace<'a>(
    cx: &'a mut TestAppContext,
    tree: serde_json::Value,
    binary_files: &[(&'static str, &[u8])],
) -> (
    Entity<Workspace>,
    Entity<Project>,
    WorktreeId,
    &'a mut VisualTestContext,
) {
    open_workspace_at(cx, Path::new("/root"), tree, binary_files).await
}

async fn open_workspace_at<'a>(
    cx: &'a mut TestAppContext,
    root: &Path,
    tree: serde_json::Value,
    binary_files: &[(&'static str, &[u8])],
) -> (
    Entity<Workspace>,
    Entity<Project>,
    WorktreeId,
    &'a mut VisualTestContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(root, tree).await;
    for &(path, contents) in binary_files {
        fs.insert_file(path, contents.to_vec()).await;
    }
    let project = Project::test(fs.clone(), [root], cx).await;
    let worktree_id = first_worktree_id(&project, cx);
    let (workspace, cx) =
        cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
    (workspace, project, worktree_id, cx)
}

fn draw_window(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn focus_pane(pane: &Entity<Pane>, cx: &mut VisualTestContext) {
    pane.update_in(cx, |pane, window, cx| {
        let focus_handle = pane.focus_handle(cx);
        window.focus(&focus_handle, cx);
    });
    cx.run_until_parked();
    draw_window(cx);
}

fn dispatch_pane_action<A: gpui::Action>(action: A, cx: &mut VisualTestContext) {
    cx.dispatch_action(action);
    cx.run_until_parked();
    draw_window(cx);
}

fn active_pane(workspace: &Entity<Workspace>, cx: &VisualTestContext) -> Entity<Pane> {
    workspace.read_with(cx, |workspace, _| workspace.active_pane().clone())
}

async fn open_path(
    workspace: &Entity<Workspace>,
    worktree_id: WorktreeId,
    file_name: &'static str,
    allow_preview: bool,
    cx: &mut VisualTestContext,
) -> Box<dyn ItemHandle> {
    let project_path = ProjectPath {
        worktree_id,
        path: rel_path(file_name).into(),
    };
    workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_path_preview(project_path, None, true, allow_preview, true, window, cx)
        })
        .await
        .expect("media file opens in the workspace")
}

fn assert_media_item(
    handle: &dyn ItemHandle,
    expected_type: TypeId,
    file_name: &str,
    worktree_id: WorktreeId,
    cx: &VisualTestContext,
) {
    assert_eq!(handle.to_any_view().entity_type(), expected_type);
    let (tab_text, project_path, buffer_kind) = cx.read(|cx| {
        (
            handle.tab_content_text(0, cx),
            handle.project_path(cx),
            handle.buffer_kind(cx),
        )
    });
    assert_eq!(tab_text.to_string(), file_name);
    assert_eq!(
        project_path,
        Some(ProjectPath {
            worktree_id,
            path: rel_path(file_name).into(),
        })
    );
    assert_eq!(buffer_kind, ItemBufferKind::Singleton);
}

fn exercise_tab_content(handle: &dyn ItemHandle, cx: &mut VisualTestContext) {
    let cases = [
        TabContentParams {
            detail: Some(0),
            preview: true,
            selected: true,
            max_title_len: Some(12),
            ..Default::default()
        },
        TabContentParams {
            detail: None,
            preview: false,
            selected: true,
            ..Default::default()
        },
    ];
    for params in cases {
        cx.draw(
            point(px(0.), px(0.)),
            size(px(240.), px(24.)),
            |window, cx| handle.tab_content(params, window, cx),
        );
    }
}

fn assert_seek_approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.6,
        "expected seek near {expected}, got {actual}"
    );
}

struct FakeVideoState {
    status: PlaybackStatus,
    duration: Option<f64>,
    current_time: f64,
    playing: bool,
    seeks: Vec<f64>,
    plays: usize,
    pauses: usize,
    polls: usize,
    needs_animation_frame: bool,
}

struct FakeVideoBackend {
    state: Rc<RefCell<FakeVideoState>>,
    fallback: Option<Rc<RefCell<FakeVideoState>>>,
}

impl FakeVideoBackend {
    fn ready() -> (Self, Rc<RefCell<FakeVideoState>>) {
        Self::with_status(PlaybackStatus::Ready)
    }

    fn loading() -> (Self, Rc<RefCell<FakeVideoState>>) {
        Self::with_status(PlaybackStatus::Loading)
    }

    fn failed(message: &'static str) -> (Self, Rc<RefCell<FakeVideoState>>) {
        Self::with_status(PlaybackStatus::Failed(SharedString::new_static(message)))
    }

    fn with_status(status: PlaybackStatus) -> (Self, Rc<RefCell<FakeVideoState>>) {
        let state = Rc::new(RefCell::new(FakeVideoState {
            status,
            duration: Some(VIDEO_DURATION),
            current_time: INITIAL_VIDEO_TIME,
            playing: false,
            seeks: Vec::new(),
            plays: 0,
            pauses: 0,
            polls: 0,
            needs_animation_frame: false,
        }));
        (
            Self {
                state: state.clone(),
                fallback: None,
            },
            state,
        )
    }
}

impl VideoBackend for FakeVideoBackend {
    fn status(&self) -> PlaybackStatus {
        self.state.borrow().status.clone()
    }

    fn duration(&self) -> Option<f64> {
        self.state.borrow().duration
    }

    fn current_time(&self) -> f64 {
        self.state.borrow().current_time
    }

    fn is_playing(&self) -> bool {
        self.state.borrow().playing
    }

    fn frame(&self) -> Option<VideoFrame> {
        None
    }

    fn play(&mut self) {
        let mut state = self.state.borrow_mut();
        state.plays += 1;
        state.playing = true;
    }

    fn pause(&mut self) {
        let mut state = self.state.borrow_mut();
        state.pauses += 1;
        state.playing = false;
    }

    fn seek(&mut self, seconds: f64) {
        let mut state = self.state.borrow_mut();
        state.seeks.push(seconds);
        state.current_time = seconds;
    }

    fn poll(&mut self) {
        self.state.borrow_mut().polls += 1;
    }

    fn needs_animation_frame(&self) -> bool {
        self.state.borrow().needs_animation_frame
    }

    fn fallback(&self) -> Option<Box<dyn VideoBackend>> {
        Some(Box::new(Self {
            state: self.fallback.clone()?,
            fallback: None,
        }))
    }
}

async fn exercise_media_tab_lifecycle(
    workspace: &Entity<Workspace>,
    worktree_id: WorktreeId,
    expected_type: TypeId,
    names: (&'static str, &'static str, &'static str),
    cx: &mut VisualTestContext,
) {
    let (first_name, second_name, third_name) = names;
    let pane = active_pane(workspace, cx);

    let first = open_path(workspace, worktree_id, first_name, true, cx).await;
    assert_media_item(first.as_ref(), expected_type, first_name, worktree_id, cx);
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 1);
        assert_eq!(pane.preview_item_id(), Some(first.item_id()));
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(first.item_id())
        );
    });
    exercise_tab_content(first.as_ref(), cx);
    assert!(cx.opened_url().is_none());
    assert!(cx.opened_with_system().is_empty());

    let second = open_path(workspace, worktree_id, second_name, true, cx).await;
    assert_media_item(second.as_ref(), expected_type, second_name, worktree_id, cx);
    pane.read_with(cx, |pane, _| {
        assert_eq!(
            pane.items_len(),
            1,
            "opening another preview tab replaces the existing preview tab"
        );
        assert_eq!(pane.preview_item_id(), Some(second.item_id()));
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(second.item_id())
        );
        assert!(
            pane.items().all(|item| item.item_id() != first.item_id()),
            "the replaced preview tab is closed"
        );
    });
    assert!(cx.opened_url().is_none());

    focus_pane(&pane, cx);
    dispatch_pane_action(pane::TogglePinTab, cx);
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.pinned_count(), 1);
        assert_eq!(pane.preview_item_id(), None);
        assert!(!pane.is_active_preview_item(second.item_id()));
        assert_eq!(pane.items_len(), 1);
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(second.item_id())
        );
    });
    exercise_tab_content(second.as_ref(), cx);

    let third = open_path(workspace, worktree_id, third_name, true, cx).await;
    assert_media_item(third.as_ref(), expected_type, third_name, worktree_id, cx);
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 2);
        assert_eq!(pane.pinned_count(), 1);
        assert_eq!(pane.preview_item_id(), Some(third.item_id()));
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(third.item_id())
        );
    });

    focus_pane(&pane, cx);
    dispatch_pane_action(pane::CloseActiveItem::default(), cx);
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 1);
        assert_eq!(pane.preview_item_id(), None);
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(second.item_id())
        );
        assert!(pane.items().all(|item| item.item_id() != third.item_id()));
    });

    focus_pane(&pane, cx);
    dispatch_pane_action(pane::CloseActiveItem::default(), cx);
    pane.read_with(cx, |pane, _| {
        assert_eq!(
            pane.items_len(),
            1,
            "a pinned tab is not closed by default CloseActiveItem"
        );
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(second.item_id())
        );
    });

    focus_pane(&pane, cx);
    dispatch_pane_action(pane::SplitRight::default(), cx);
    let new_pane = workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.panes().len(), 2);
        workspace
            .panes()
            .iter()
            .find(|candidate| *candidate != &pane)
            .expect("splitting creates a second pane")
            .clone()
    });
    let clone = new_pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 1);
        pane.active_item().expect("the split pane has an item")
    });
    assert_media_item(clone.as_ref(), expected_type, second_name, worktree_id, cx);
    assert_ne!(clone.item_id(), second.item_id());
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 1);
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(second.item_id())
        );
    });
    assert!(cx.opened_url().is_none());

    focus_pane(&pane, cx);
    dispatch_pane_action(
        pane::CloseActiveItem {
            close_pinned: true,
            ..Default::default()
        },
        cx,
    );
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 0);
        assert!(pane.active_item().is_none());
    });
    new_pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 1);
    });
}

#[test]
fn format_time_formats_finite_and_non_finite_seconds() {
    assert_eq!(format_time(0.0), "0:00");
    assert_eq!(format_time(5.0), "0:05");
    assert_eq!(format_time(59.9), "0:59");
    assert_eq!(format_time(65.0), "1:05");
    assert_eq!(format_time(100.0), "1:40");
    assert_eq!(format_time(3600.0), "1:00:00");
    assert_eq!(format_time(3661.0), "1:01:01");
    assert_eq!(format_time(-5.0), "0:00");
    assert_eq!(format_time(f64::NAN), "0:00");
    assert_eq!(format_time(f64::INFINITY), "0:00");
    assert_eq!(format_time(f64::NEG_INFINITY), "0:00");
}

#[gpui::test]
fn tab_title_disambiguates_with_detail_depth(cx: &mut TestAppContext) {
    cx.read(|cx| {
        assert_eq!(tab_title(None, 0, cx).to_string(), "Media");
        assert_eq!(tab_title(None, 4, cx).to_string(), "Media");

        let nested = ProjectPath {
            worktree_id: WorktreeId::from_usize(0),
            path: rel_path("dir/sub/file.png").into(),
        };
        assert_eq!(tab_title(Some(&nested), 0, cx).to_string(), "file.png");
        assert_eq!(tab_title(Some(&nested), 1, cx).to_string(), "sub/file.png");
        assert_eq!(
            tab_title(Some(&nested), 2, cx).to_string(),
            "dir/sub/file.png"
        );
        assert_eq!(
            tab_title(Some(&nested), 3, cx).to_string(),
            "dir/sub/file.png"
        );
        assert_eq!(
            tab_title(Some(&nested), 12, cx).to_string(),
            "dir/sub/file.png"
        );

        let single = ProjectPath {
            worktree_id: WorktreeId::from_usize(0),
            path: rel_path("clip.mp4").into(),
        };
        assert_eq!(tab_title(Some(&single), 0, cx).to_string(), "clip.mp4");
        assert_eq!(tab_title(Some(&single), 5, cx).to_string(), "clip.mp4");
    });
}

#[gpui::test]
async fn is_video_file_detects_extensions_and_worktree_root_fallback(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root",
        json!({
            "clip.mp4": "",
            "clip.MOV": "",
            "clip.m4v": "",
            "clip.webm": "",
            "still.png": "",
            "notes.txt": "",
            "README": ""
        }),
    )
    .await;
    fs.insert_tree(
        "/capture.mov",
        json!({
            "clip": "",
            "still.png": ""
        }),
    )
    .await;

    let project = Project::test(fs.clone(), [Path::new("/root")], cx).await;
    let worktree_id = first_worktree_id(&project, cx);
    cx.update(|cx| {
        for name in ["clip.mp4", "clip.MOV", "clip.m4v", "clip.webm"] {
            let path = ProjectPath {
                worktree_id,
                path: rel_path(name).into(),
            };
            assert!(is_video_file(&project, &path, cx), "{name} is a video");
        }
        for name in ["still.png", "notes.txt", "README"] {
            let path = ProjectPath {
                worktree_id,
                path: rel_path(name).into(),
            };
            assert!(!is_video_file(&project, &path, cx), "{name} is not a video");
        }
    });

    let capture_project = Project::test(fs.clone(), [Path::new("/capture.mov")], cx).await;
    let capture_worktree_id = first_worktree_id(&capture_project, cx);
    cx.update(|cx| {
        let extensionless = ProjectPath {
            worktree_id: capture_worktree_id,
            path: rel_path("clip").into(),
        };
        assert!(
            is_video_file(&capture_project, &extensionless, cx),
            "files without an extension inherit the worktree root extension"
        );
        let text = ProjectPath {
            worktree_id: capture_worktree_id,
            path: rel_path("still.png").into(),
        };
        assert!(!is_video_file(&capture_project, &text, cx));
    });
}

#[gpui::test]
async fn image_preview_renders_in_an_editor_tab_without_opening_external_app(
    cx: &mut TestAppContext,
) {
    let (workspace, _project, worktree_id, cx) = open_workspace(
        cx,
        json!({ "photo.png": "" }),
        &[("/root/photo.png", TEST_PNG)],
    )
    .await;

    let handle = open_path(&workspace, worktree_id, "photo.png", false, cx).await;
    assert_media_item(
        handle.as_ref(),
        TypeId::of::<ImageView>(),
        "photo.png",
        worktree_id,
        cx,
    );
    assert!(handle.downcast::<ImageView>().is_some());
    assert!(handle.downcast::<VideoView>().is_none());
    let pane = active_pane(&workspace, cx);
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.items_len(), 1);
        assert_eq!(
            pane.active_item().map(|item| item.item_id()),
            Some(handle.item_id())
        );
    });

    draw_window(cx);
    assert!(cx.debug_bounds("image-preview").is_some());
    assert!(cx.opened_url().is_none());
    assert!(cx.opened_with_system().is_empty());

    exercise_tab_content(handle.as_ref(), cx);
    assert!(cx.opened_url().is_none());
    assert!(cx.opened_with_system().is_empty());
}

#[gpui::test]
async fn a_transparent_picture_draws_one_checkerboard_quad_in_its_bounds(cx: &mut TestAppContext) {
    let transparent = png_bytes(40, 20, [0, 0, 0, 0]);
    let opaque = png_bytes(40, 20, [255, 255, 255, 255]);
    let (workspace, _project, worktree_id, cx) = open_workspace(
        cx,
        json!({ "clear.png": "", "solid.png": "" }),
        &[
            ("/root/clear.png", &transparent),
            ("/root/solid.png", &opaque),
        ],
    )
    .await;

    let _clear = open_path(&workspace, worktree_id, "clear.png", false, cx).await;
    draw_window(cx);
    draw_window(cx);
    draw_window(cx);
    let checkered = painted_checkerboards(cx);
    assert_eq!(checkered.len(), 1);
    assert_eq!(checkered[0].size, size(px(40.), px(20.)));

    let pane = active_pane(&workspace, cx);
    focus_pane(&pane, cx);
    dispatch_pane_action(pane::CloseActiveItem::default(), cx);
    let _solid = open_path(&workspace, worktree_id, "solid.png", false, cx).await;
    draw_window(cx);
    draw_window(cx);
    draw_window(cx);
    assert!(painted_checkerboards(cx).is_empty());
}

#[gpui::test]
async fn a_tall_picture_is_limited_to_the_pane(cx: &mut TestAppContext) {
    let tall = png_bytes(40, 4000, [255, 255, 255, 255]);
    let (workspace, _project, worktree_id, cx) =
        open_workspace(cx, json!({ "tall.png": "" }), &[("/root/tall.png", &tall)]).await;

    let _tall = open_path(&workspace, worktree_id, "tall.png", false, cx).await;
    draw_window(cx);
    draw_window(cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    let preview = cx
        .debug_bounds("image-preview")
        .expect("the tall picture is shown");
    assert!(
        preview.size.height <= viewport.height - px(32.),
        "the tall picture is limited to the pane: {preview:?} in {viewport:?}"
    );
}

#[gpui::test]
async fn a_broken_picture_offers_the_shared_empty_state_action(cx: &mut TestAppContext) {
    init_test(cx);
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("broken.png");
    std::fs::write(&path, b"this is not an image").expect("the file can be written");
    let (_view, cx) = cx.add_window_view(move |_, cx| ImageView::for_file(path, cx));
    draw_window(cx);
    draw_window(cx);

    assert!(cx.debug_bounds("image-error").is_some());
    let action = cx
        .debug_bounds("EMPTY_STATE-action")
        .expect("the picture error offers opening with the default app");
    cx.simulate_click(action.center(), Modifiers::none());
    cx.run_until_parked();
    let opened = cx.opened_with_system();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].ends_with("broken.png"));
}

#[gpui::test]
async fn a_transparent_file_picture_draws_one_checkerboard_quad(cx: &mut TestAppContext) {
    init_test(cx);
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("clear.png");
    std::fs::write(&path, png_bytes(40, 20, [0, 0, 0, 0])).expect("the file can be written");
    let (_view, cx) = cx.add_window_view(move |_, cx| ImageView::for_file(path, cx));
    draw_window(cx);
    draw_window(cx);
    draw_window(cx);

    let checkered = painted_checkerboards(cx);
    assert_eq!(checkered.len(), 1);
    assert_eq!(checkered[0].size, size(px(40.), px(20.)));
}

#[gpui::test]
async fn image_tabs_preview_pin_close_and_split(cx: &mut TestAppContext) {
    let (workspace, _project, worktree_id, cx) = open_workspace(
        cx,
        json!({
            "first.png": "",
            "second.png": "",
            "third.png": ""
        }),
        &[
            ("/root/first.png", TEST_PNG),
            ("/root/second.png", TEST_PNG),
            ("/root/third.png", TEST_PNG),
        ],
    )
    .await;

    exercise_media_tab_lifecycle(
        &workspace,
        worktree_id,
        TypeId::of::<ImageView>(),
        ("first.png", "second.png", "third.png"),
        cx,
    )
    .await;
    assert!(cx.opened_url().is_none());
    assert!(cx.opened_with_system().is_empty());
}

#[gpui::test]
async fn video_tabs_preview_pin_close_and_split(cx: &mut TestAppContext) {
    let (workspace, project, worktree_id, cx) = open_workspace(
        cx,
        json!({
            "first.mp4": "",
            "second.mp4": "",
            "third.mp4": ""
        }),
        &[],
    )
    .await;
    let first_path = ProjectPath {
        worktree_id,
        path: rel_path("first.mp4").into(),
    };
    cx.update(|_, cx| assert!(is_video_file(&project, &first_path, cx)));

    exercise_media_tab_lifecycle(
        &workspace,
        worktree_id,
        TypeId::of::<VideoView>(),
        ("first.mp4", "second.mp4", "third.mp4"),
        cx,
    )
    .await;
    assert!(cx.opened_url().is_none());
    assert!(cx.opened_with_system().is_empty());
}

#[gpui::test]
async fn video_tab_follows_a_renamed_file(cx: &mut TestAppContext) {
    let (workspace, project, worktree_id, cx) =
        open_workspace(cx, json!({ "clip.mp4": "" }), &[]).await;
    let handle = open_path(&workspace, worktree_id, "clip.mp4", false, cx).await;
    let entry_id = cx.update(|_, cx| {
        project
            .read(cx)
            .entry_for_path(
                &ProjectPath {
                    worktree_id,
                    path: rel_path("clip.mp4").into(),
                },
                cx,
            )
            .expect("the video has an entry")
            .id
    });

    project
        .update(cx, |project, cx| {
            project.rename_entry(
                entry_id,
                ProjectPath {
                    worktree_id,
                    path: rel_path("renamed.mp4").into(),
                },
                cx,
            )
        })
        .await
        .expect("the file is renamed");
    cx.run_until_parked();

    assert_media_item(
        handle.as_ref(),
        TypeId::of::<VideoView>(),
        "renamed.mp4",
        worktree_id,
        cx,
    );
}

#[gpui::test]
async fn video_controls_play_pause_and_seek_with_fake_backend(cx: &mut TestAppContext) {
    let (workspace, _project, worktree_id, cx) =
        open_workspace(cx, json!({ "clip.mp4": "" }), &[]).await;

    let handle = open_path(&workspace, worktree_id, "clip.mp4", false, cx).await;
    assert_media_item(
        handle.as_ref(),
        TypeId::of::<VideoView>(),
        "clip.mp4",
        worktree_id,
        cx,
    );
    let view = handle
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    let (backend, state) = FakeVideoBackend::loading();
    view.update(cx, |view, cx| {
        view.replace_backend(Box::new(backend), cx);
    });
    cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
    cx.run_until_parked();
    assert!(cx.debug_bounds("video-loading").is_some());
    state.borrow_mut().status = PlaybackStatus::Failed(SharedString::new_static("broken"));
    draw_window(cx);
    assert_eq!(cx.debug_bounds("video-loading"), None);

    let (backend, state) = FakeVideoBackend::ready();
    view.update(cx, |view, cx| {
        view.replace_backend(Box::new(backend), cx);
    });
    draw_window(cx);
    assert_eq!(cx.debug_bounds("video-loading"), None);
    assert!(state.borrow().polls > 0);
    assert!(!view.read_with(cx, |view, _| view.player().is_playing()));

    let play_bounds = cx
        .debug_bounds("video-play-pause")
        .expect("play/pause control is rendered");
    cx.simulate_click(play_bounds.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(state.borrow().playing);
    assert_eq!(state.borrow().plays, 1);
    assert_eq!(state.borrow().pauses, 0);
    assert!(view.read_with(cx, |view, _| view.player().is_playing()));

    draw_window(cx);
    let play_bounds = cx
        .debug_bounds("video-play-pause")
        .expect("play/pause control is still rendered");
    cx.simulate_click(play_bounds.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(!state.borrow().playing);
    assert_eq!(state.borrow().plays, 1);
    assert_eq!(state.borrow().pauses, 1);
    assert!(!view.read_with(cx, |view, _| view.player().is_playing()));

    draw_window(cx);
    let seek_bounds = cx.debug_bounds("video-seek").expect("seek bar is rendered");
    assert!(
        seek_bounds.size.width > px(10.0) && seek_bounds.size.height > px(1.0),
        "the seek bar has a measurable hit area, got {:?}",
        seek_bounds
    );
    let y = seek_bounds.center().y;
    let click_quarter = Point::new(seek_bounds.origin.x + seek_bounds.size.width * 0.25, y);
    cx.simulate_click(click_quarter, Modifiers::none());
    cx.run_until_parked();
    {
        let state = state.borrow();
        assert_eq!(state.seeks.len(), 1);
        assert_seek_approx(state.seeks[0], 25.0);
        assert_seek_approx(state.current_time, 25.0);
    }

    draw_window(cx);
    let seek_bounds = cx
        .debug_bounds("video-seek")
        .expect("seek bar is rendered after seeking");
    let y = seek_bounds.center().y;
    let drag_start = Point::new(seek_bounds.origin.x + seek_bounds.size.width * 0.2, y);
    let drag_end = Point::new(seek_bounds.origin.x + seek_bounds.size.width * 0.75, y);
    cx.simulate_mouse_down(drag_start, MouseButton::Left, Modifiers::none());
    {
        let state = state.borrow();
        assert_eq!(
            state.seeks.len(),
            1,
            "pressing the seek bar only previews a seek"
        );
        assert_seek_approx(state.current_time, 25.0);
    }
    cx.simulate_mouse_move(drag_end, Some(MouseButton::Left), Modifiers::none());
    {
        let state = state.borrow();
        assert_eq!(
            state.seeks.len(),
            1,
            "dragging the seek bar keeps previewing without committing"
        );
        assert_seek_approx(state.current_time, 25.0);
    }
    cx.simulate_mouse_up(drag_end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    {
        let state = state.borrow();
        assert_eq!(state.seeks.len(), 2);
        assert_seek_approx(state.seeks[1], 75.0);
        assert_seek_approx(state.current_time, 75.0);
    }

    draw_window(cx);
    let seek_bounds = cx
        .debug_bounds("video-seek")
        .expect("seek bar is rendered after dragging");
    let y = seek_bounds.center().y;
    let left_edge = Point::new(seek_bounds.origin.x + seek_bounds.size.width * 0.005, y);
    cx.simulate_click(left_edge, Modifiers::none());
    cx.run_until_parked();
    assert_seek_approx(
        *state
            .borrow()
            .seeks
            .last()
            .expect("left edge seek recorded"),
        0.0,
    );

    let right_edge = Point::new(seek_bounds.origin.x + seek_bounds.size.width * 0.995, y);
    cx.simulate_click(right_edge, Modifiers::none());
    cx.run_until_parked();
    assert_seek_approx(
        *state
            .borrow()
            .seeks
            .last()
            .expect("right edge seek recorded"),
        VIDEO_DURATION,
    );

    view.update(cx, |view, cx| view.commit_seek(1.5, cx));
    assert_eq!(state.borrow().seeks.last().copied(), Some(VIDEO_DURATION));
    view.update(cx, |view, cx| view.commit_seek(-0.5, cx));
    assert_eq!(state.borrow().seeks.last().copied(), Some(0.0));
    view.update(cx, |view, cx| view.preview_seek(2.0, cx));
    view.update(cx, |view, cx| view.preview_seek(-1.0, cx));
    view.update(cx, |view, cx| view.commit_seek(0.0, cx));
    assert!(cx.opened_url().is_none());
}

#[gpui::test]
async fn ready_video_plays_without_duration_and_seeks_once_duration_is_known(
    cx: &mut TestAppContext,
) {
    let (workspace, _project, worktree_id, cx) =
        open_workspace(cx, json!({ "clip.mp4": "" }), &[]).await;
    let view = open_path(&workspace, worktree_id, "clip.mp4", false, cx)
        .await
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    let (backend, state) = FakeVideoBackend::ready();
    state.borrow_mut().duration = None;
    view.update(cx, |view, cx| {
        view.replace_backend(Box::new(backend), cx);
    });
    draw_window(cx);

    let play_bounds = cx
        .debug_bounds("video-play-pause")
        .expect("play/pause control is rendered");
    cx.simulate_click(play_bounds.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        state.borrow().playing,
        "Play starts without a known duration"
    );
    assert_eq!(state.borrow().plays, 1);

    draw_window(cx);
    let seek_bounds = cx.debug_bounds("video-seek").expect("seek bar is rendered");
    cx.simulate_click(
        Point::new(
            seek_bounds.origin.x + seek_bounds.size.width * 0.5,
            seek_bounds.center().y,
        ),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(
        state.borrow().seeks.is_empty(),
        "seeking stays off until the duration is known"
    );

    state.borrow_mut().duration = Some(VIDEO_DURATION);
    draw_window(cx);
    let seek_bounds = cx
        .debug_bounds("video-seek")
        .expect("seek bar is rendered after the duration is known");
    cx.simulate_click(
        Point::new(
            seek_bounds.origin.x + seek_bounds.size.width * 0.5,
            seek_bounds.center().y,
        ),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(state.borrow().seeks.len(), 1);
    assert_seek_approx(state.borrow().seeks[0], VIDEO_DURATION * 0.5);
}

#[gpui::test]
async fn failed_video_shows_error_and_controls_without_opening_external_app(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().expect("a temporary folder");
    std::fs::write(directory.path().join("broken.mp4"), "").expect("the video can be written");
    let (workspace, _project, worktree_id, cx) =
        open_workspace_at(cx, directory.path(), json!({ "broken.mp4": "" }), &[]).await;

    let handle = open_path(&workspace, worktree_id, "broken.mp4", false, cx).await;
    assert_media_item(
        handle.as_ref(),
        TypeId::of::<VideoView>(),
        "broken.mp4",
        worktree_id,
        cx,
    );
    let view = handle
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    let (backend, state) = FakeVideoBackend::failed(FAILED_VIDEO_MESSAGE);
    view.update(cx, |view, cx| {
        view.replace_backend(Box::new(backend), cx);
    });
    draw_window(cx);

    assert!(cx.debug_bounds("video-error").is_some());
    assert!(cx.debug_bounds("EMPTY_STATE-action").is_some());
    assert!(cx.debug_bounds("video-play-pause").is_some());
    assert!(cx.debug_bounds("video-seek").is_some());
    assert!(cx.debug_bounds("video-time").is_some());
    assert!(cx.opened_url().is_none());
    assert!(cx.opened_with_system().is_empty());
    {
        let state = state.borrow();
        assert_eq!(state.plays, 0);
        assert_eq!(state.pauses, 0);
        assert!(state.seeks.is_empty());
        assert!(state.polls > 0);
    }
    match view.read_with(cx, |view, _| view.player().status()) {
        PlaybackStatus::Failed(message) => {
            assert_eq!(message.to_string(), FAILED_VIDEO_MESSAGE)
        }
        _ => panic!("expected the video backend to report a failure"),
    }
    assert!(cx.opened_url().is_none());
    assert!(cx.opened_with_system().is_empty());

    let open_bounds = cx
        .debug_bounds("EMPTY_STATE-action")
        .expect("failed video offers opening with the default app");
    cx.simulate_click(open_bounds.center(), Modifiers::none());
    cx.run_until_parked();
    let opened = cx.opened_with_system();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].ends_with("broken.mp4"));

    exercise_tab_content(handle.as_ref(), cx);
    assert!(cx.opened_url().is_none());
}

#[cfg(unix)]
#[gpui::test]
async fn a_program_behind_a_video_link_is_shown_in_its_folder_instead_of_opened(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let program = directory.path().join("tool.sh");
    std::fs::write(&program, "#!/bin/sh\n").expect("the program can be written");
    std::os::unix::fs::symlink(&program, directory.path().join("broken.mp4"))
        .expect("the link can be made");
    let program = std::fs::canonicalize(program).expect("the program is there");
    let (workspace, _project, worktree_id, cx) =
        open_workspace_at(cx, directory.path(), json!({ "broken.mp4": "" }), &[]).await;

    let handle = open_path(&workspace, worktree_id, "broken.mp4", false, cx).await;
    let view = handle
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    let (backend, _state) = FakeVideoBackend::failed(FAILED_VIDEO_MESSAGE);
    view.update(cx, |view, cx| view.replace_backend(Box::new(backend), cx));
    draw_window(cx);
    let button = cx
        .debug_bounds("EMPTY_STATE-action")
        .expect("failed video offers opening with the default app");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(cx.opened_with_system().is_empty());
    assert_eq!(cx.revealed_paths(), [program]);
}

#[gpui::test]
async fn invalid_image_falls_back_to_invalid_item_view_and_text_is_unsupported(
    cx: &mut TestAppContext,
) {
    let (workspace, project, worktree_id, cx) = open_workspace(
        cx,
        json!({
            "broken.png": "",
            "notes.txt": ""
        }),
        &[("/root/broken.png", b"this is not an image".as_slice())],
    )
    .await;

    let broken_path = ProjectPath {
        worktree_id,
        path: rel_path("broken.png").into(),
    };
    cx.update(|_, cx| assert!(!is_video_file(&project, &broken_path, cx)));

    let handle = open_path(&workspace, worktree_id, "broken.png", false, cx).await;
    assert_eq!(
        handle.to_any_view().entity_type(),
        TypeId::of::<InvalidItemView>()
    );
    assert!(handle.downcast::<ImageView>().is_none());
    assert!(handle.downcast::<VideoView>().is_none());
    let title = cx.read(|cx| handle.tab_content_text(0, cx));
    assert!(title.to_string().contains("broken.png"));
    draw_window(cx);
    assert!(cx.debug_bounds("image-preview").is_none());
    assert!(cx.opened_url().is_none());

    let notes_path = ProjectPath {
        worktree_id,
        path: rel_path("notes.txt").into(),
    };
    cx.update(|_, cx| assert!(!is_video_file(&project, &notes_path, cx)));
    let notes_result = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_path_preview(notes_path, None, true, false, true, window, cx)
        })
        .await;
    assert!(notes_result.is_err());
    let items_len = cx.read(|cx| workspace.read(cx).active_pane().read(cx).items_len());
    assert_eq!(items_len, 1, "an unsupported text file does not open a tab");
    assert!(cx.opened_url().is_none());
}

/// VP9 and Opus: a second of red, then a second of blue.
fn webm_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("test_data/red_then_blue.webm")
}

fn is_red(image: &RenderImage) -> bool {
    let [blue, green, red, alpha] = center_pixel(image);
    red > 200 && green < 50 && blue < 50 && alpha == 255
}

fn is_blue(image: &RenderImage) -> bool {
    let [blue, green, red, alpha] = center_pixel(image);
    blue > 200 && green < 50 && red < 50 && alpha == 255
}

fn center_pixel(image: &RenderImage) -> [u8; 4] {
    let size = image.size(0);
    let (width, height) = (size.width.0 as usize, size.height.0 as usize);
    let offset = (height / 2 * width + width / 2) * 4;
    image
        .as_bytes(0)
        .and_then(|bytes| bytes.get(offset..)?.first_chunk())
        .copied()
        .expect("the frame has a center pixel")
}

fn wait_until(description: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out: {description}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_frame(
    description: &str,
    backend: &mut dyn VideoBackend,
    condition: fn(&RenderImage) -> bool,
) {
    wait_until(description, || {
        backend.poll();
        match backend.frame() {
            Some(VideoFrame::Image(image)) => condition(&image),
            #[cfg(target_os = "macos")]
            Some(VideoFrame::Surface(_)) => panic!("webm is not played by AVFoundation"),
            None => false,
        }
    });
}

#[test]
fn webm_plays_seeks_and_replays() {
    let mut backend = create_video_backend(Some(webm_path()));
    wait_for_frame("first frame while paused", backend.as_mut(), is_red);
    assert!(matches!(backend.status(), PlaybackStatus::Ready));
    assert!(!backend.is_playing());
    assert_eq!(backend.current_time(), 0.0);
    let duration = backend.duration().expect("the duration is known");
    assert!((duration - 2.0).abs() < 0.1, "{duration}");

    backend.seek(1.5);
    wait_for_frame("frame of a seek while paused", backend.as_mut(), is_blue);
    assert_eq!(backend.current_time(), 1.5);
    backend.seek(0.7);
    wait_for_frame("frame of a seek backwards", backend.as_mut(), is_red);

    backend.play();
    assert!(backend.is_playing());
    wait_for_frame("playback reaches blue", backend.as_mut(), is_blue);
    assert!(backend.current_time() >= 1.0, "{}", backend.current_time());
    wait_until("playback stops at the end", || {
        backend.poll();
        !backend.is_playing()
    });
    assert_eq!(backend.current_time(), duration);

    backend.play();
    wait_for_frame("replay starts over", backend.as_mut(), is_red);
    backend.pause();
    assert!(backend.current_time() < 1.0, "{}", backend.current_time());

    backend.seek(duration);
    wait_for_frame(
        "a seek to the end shows the last frame",
        backend.as_mut(),
        is_blue,
    );
}

#[test]
fn webm_without_a_decoder_fails() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("test_data/av1.webm");
    let mut backend = create_video_backend(Some(path));
    wait_until("the AV1 video fails", || {
        backend.poll();
        matches!(backend.status(), PlaybackStatus::Failed(_))
    });
}

#[test]
fn damaged_and_missing_videos_fail() {
    let mut missing = create_video_backend(Some("/missing/clip.webm".into()));
    missing.poll();
    assert!(matches!(missing.status(), PlaybackStatus::Failed(_)));

    let directory = tempfile::tempdir().expect("creating a directory");
    let path = directory.path().join("clip.webm");
    std::fs::write(&path, "not a video").expect("writing the file");
    let mut damaged = create_video_backend(Some(path));
    wait_until("the damaged video fails", || {
        damaged.poll();
        matches!(damaged.status(), PlaybackStatus::Failed(_))
    });
    assert!(!damaged.needs_animation_frame());
}

#[gpui::test]
async fn webm_frames_are_rendered_and_released(cx: &mut TestAppContext) {
    let (workspace, _project, worktree_id, cx) =
        open_workspace(cx, json!({ "clip.webm": "" }), &[]).await;
    let view = open_path(&workspace, worktree_id, "clip.webm", false, cx)
        .await
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    // The project has a fake file system, which the player can't read from.
    view.update(cx, |view, cx| {
        view.replace_backend(create_video_backend(Some(webm_path())), cx);
    });

    let displayed_image = |condition: fn(&RenderImage) -> bool, cx: &mut VisualTestContext| {
        let mut displayed = None;
        wait_until("the view shows the frame", || {
            draw_window(cx);
            displayed = view
                .read_with(cx, |view, _| view.displayed_image().cloned())
                .filter(|image| condition(image));
            displayed.is_some()
        });
        displayed.expect("the view shows a frame")
    };
    let is_in_atlas = |image: &RenderImage, cx: &mut VisualTestContext| {
        cx.update(|window, _| window.has_image_atlas_entry(image))
    };

    let red = displayed_image(is_red, cx);
    assert!(is_in_atlas(&red, cx));

    let seek_bounds = cx.debug_bounds("video-seek").expect("seek bar is rendered");
    cx.simulate_click(
        Point::new(
            seek_bounds.origin.x + seek_bounds.size.width * 0.75,
            seek_bounds.center().y,
        ),
        Modifiers::none(),
    );
    let blue = displayed_image(is_blue, cx);
    assert!(is_in_atlas(&blue, cx));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(!is_in_atlas(&red, cx), "the replaced frame is released");
    assert!(is_in_atlas(&blue, cx));
}

#[gpui::test]
async fn playback_redraws_only_when_the_picture_or_the_progress_changes(cx: &mut TestAppContext) {
    let (workspace, _project, worktree_id, cx) =
        open_workspace(cx, json!({ "clip.mp4": "" }), &[]).await;
    let view = open_path(&workspace, worktree_id, "clip.mp4", false, cx)
        .await
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    let (backend, state) = FakeVideoBackend::ready();
    {
        let mut state = state.borrow_mut();
        state.playing = true;
        state.needs_animation_frame = true;
    }
    view.update(cx, |view, cx| view.replace_backend(Box::new(backend), cx));
    draw_window(cx);

    let redraws = Rc::new(RefCell::new(0));
    let _subscription = cx.update(|_, cx| {
        cx.observe(&view, {
            let redraws = redraws.clone();
            move |_, _| *redraws.borrow_mut() += 1
        })
    });
    let present_frames = |count: usize, cx: &mut VisualTestContext| {
        for _ in 0..count {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
    };

    let polls_before = state.borrow().polls;
    present_frames(5, cx);
    assert_eq!(
        *redraws.borrow(),
        0,
        "the same picture is not drawn again for every frame of the display"
    );
    assert!(
        state.borrow().polls >= polls_before + 5,
        "the player is still asked for a new picture on every frame"
    );

    state.borrow_mut().current_time += 1.0;
    present_frames(1, cx);
    assert_eq!(*redraws.borrow(), 1, "the progress bar moves");

    draw_window(cx);
    state.borrow_mut().playing = false;
    present_frames(1, cx);
    assert_eq!(*redraws.borrow(), 2, "the end of playback is shown");
}

#[gpui::test]
async fn failed_backend_is_replaced_by_its_fallback(cx: &mut TestAppContext) {
    let (workspace, _project, worktree_id, cx) =
        open_workspace(cx, json!({ "clip.mp4": "" }), &[]).await;
    let view = open_path(&workspace, worktree_id, "clip.mp4", false, cx)
        .await
        .downcast::<VideoView>()
        .expect("active item is a VideoView");
    let (mut backend, _) = FakeVideoBackend::failed(FAILED_VIDEO_MESSAGE);
    let (fallback, fallback_state) = FakeVideoBackend::ready();
    backend.fallback = Some(fallback.state);
    view.update(cx, |view, cx| view.replace_backend(Box::new(backend), cx));
    draw_window(cx);

    assert!(cx.debug_bounds("video-error").is_none());
    let play_bounds = cx
        .debug_bounds("video-play-pause")
        .expect("play/pause control is rendered");
    cx.simulate_click(play_bounds.center(), Modifiers::none());
    assert_eq!(fallback_state.borrow().plays, 1);
}

#[gpui::test]
async fn single_image_file_tab_is_named_after_the_file(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", json!({ "photo.png": "" })).await;
    fs.insert_file("/root/photo.png", TEST_PNG.to_vec()).await;
    let project = Project::test(fs.clone(), [Path::new("/root/photo.png")], cx).await;
    let worktree_id = first_worktree_id(&project, cx);
    let (workspace, cx) =
        cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));

    let handle = open_path(&workspace, worktree_id, "", false, cx).await;

    let title = cx.read(|cx| handle.tab_content_text(0, cx));
    assert_eq!(title.to_string(), "photo.png");
}
