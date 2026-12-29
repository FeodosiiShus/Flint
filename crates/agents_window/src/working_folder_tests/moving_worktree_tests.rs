use super::*;

use std::borrow::Cow;

use crate::thread_view::{MENTION_SEARCH_DELAY, Suggestion};
use gpui::{
    Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, Hsla, LineLayout, Modifiers,
    NoopTextSystem, Pixels, PlatformTextSystem, RenderGlyphParams, Size, TestDispatcher,
    TextRenderingMode, px, size,
};
use parking_lot::Mutex;
use serde_json::json;

#[derive(Default)]
struct WorktreePathTextSystem {
    recorded: Arc<Mutex<Vec<String>>>,
}

impl PlatformTextSystem for WorktreePathTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> gpui::Result<()> {
        NoopTextSystem.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        NoopTextSystem.all_font_names()
    }

    fn font_id(&self, descriptor: &Font) -> gpui::Result<FontId> {
        NoopTextSystem.font_id(descriptor)
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        NoopTextSystem.font_metrics(font_id)
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> gpui::Result<Bounds<f32>> {
        NoopTextSystem.typographic_bounds(font_id, glyph_id)
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> gpui::Result<Size<f32>> {
        NoopTextSystem.advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, character: char) -> Option<GlyphId> {
        NoopTextSystem.glyph_for_char(font_id, character)
    }

    fn glyph_raster_bounds(
        &self,
        params: &RenderGlyphParams,
    ) -> gpui::Result<Bounds<DevicePixels>> {
        NoopTextSystem.glyph_raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> gpui::Result<(Size<DevicePixels>, Vec<u8>)> {
        NoopTextSystem.rasterize_glyph(params, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.recorded.lock().push(text.to_string());
        NoopTextSystem.layout_line(text, font_size, runs)
    }

    fn recommended_rendering_mode(&self, font_id: FontId, font_size: Pixels) -> TextRenderingMode {
        NoopTextSystem.recommended_rendering_mode(font_id, font_size)
    }

    fn glyph_dilation_for_color(&self, color: Hsla) -> u8 {
        NoopTextSystem.glyph_dilation_for_color(color)
    }
}

async fn worktree_checkout(cx: &mut TestAppContext) -> Checkout {
    let checkout = repository(cx).await;
    let fs = &checkout.fs;
    for (path, text) in [
        ("/code/app/README.md", "old line\n"),
        ("/code/app/main-only.txt", "main\n"),
        ("/code/trees/fix-login/README.md", "old line\nnew line\n"),
        ("/code/trees/fix-login/wt-check.txt", "check\n"),
    ] {
        fs.insert_file(path, text.as_bytes().to_vec()).await;
    }
    let main_dot_git = Path::new(FOLDER).join(".git");
    let main_committed = [
        ("a.rs", "one\n".to_string()),
        ("README.md", "old line\n".to_string()),
        ("main-only.txt", "main\n".to_string()),
    ];
    fs.set_head_and_index_for_repo(&main_dot_git, &main_committed);
    fs.set_head_for_repo(&main_dot_git, &main_committed, "first");
    let worktree_dot_git = Path::new(WORKTREE).join(".git");
    let worktree_committed = [
        ("a.rs", "one\n".to_string()),
        ("README.md", "old line\n".to_string()),
    ];
    fs.set_head_and_index_for_repo(&worktree_dot_git, &worktree_committed);
    fs.set_head_for_repo(&worktree_dot_git, &worktree_committed, "first");
    checkout
}

fn draw_worktree_window(cx: &mut VisualTestContext) {
    crate::tests::window::draw(cx);
    crate::tests::window::draw(cx);
}

fn painted(checkout: &mut Checkout, selector: &'static str) -> bool {
    draw_worktree_window(&mut checkout.cx);
    checkout.cx.debug_bounds(selector).is_some()
}

fn click_agents_control(checkout: &mut Checkout, selector: &'static str) {
    draw_worktree_window(&mut checkout.cx);
    let bounds = checkout
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"));
    checkout
        .cx
        .simulate_click(bounds.center(), Modifiers::none());
    checkout.cx.run_until_parked();
    draw_worktree_window(&mut checkout.cx);
}

fn open_browse_files(checkout: &mut Checkout) {
    click_agents_control(checkout, "browse-session-files");
    checkout.settle();
    draw_worktree_window(&mut checkout.cx);
}

fn move_to_folder(checkout: &mut Checkout, call: &str, folder: &str) {
    report(
        checkout,
        call,
        json!({"rawOutput": {"details": {"flintCwd": folder}}}),
    );
}

fn suggested_files(checkout: &Checkout, id: ThreadId) -> Vec<String> {
    checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        let completion = &session.view.read(cx).composer_area.read(cx).completion;
        completion
            .suggestions
            .as_ref()
            .map(|suggestions| {
                suggestions
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        Suggestion::File { path, .. } => Some(path.to_string()),
                        Suggestion::Command(_) | Suggestion::Model { .. } => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    })
}

fn mention_files(checkout: &mut Checkout, id: ThreadId, text: &str) -> Vec<String> {
    click_agents_control(checkout, "thread-composer");
    checkout.cx.simulate_keystrokes("cmd-a backspace");
    checkout.cx.run_until_parked();
    checkout.cx.simulate_input(text);
    checkout.cx.run_until_parked();
    checkout.cx.executor().advance_clock(MENTION_SEARCH_DELAY);
    checkout.cx.run_until_parked();
    draw_worktree_window(&mut checkout.cx);
    suggested_files(checkout, id)
}

fn open_file_in_panel(checkout: &Checkout, id: ThreadId) -> (Option<PathBuf>, Option<String>) {
    checkout.view.read_with(&checkout.cx, |this, cx| {
        let session = this.session(id).expect("the session is there");
        let panel = session.view.read(cx);
        let inspector = panel.review_panel().expect("the panel is open");
        inspector.read_with(cx, |inspector, cx| {
            (
                inspector.active_file().map(Path::to_path_buf),
                inspector.active_file_text(cx),
            )
        })
    })
}

fn changes_headers(checkout: &mut Checkout) -> usize {
    draw_worktree_window(&mut checkout.cx);
    checkout
        .cx
        .debug_bounds_with_prefix("file-head-file-name")
        .into_iter()
        .filter(|(name, _)| name.as_str() == "file-head-file-name")
        .count()
}

fn expect_changes_headers(checkout: &mut Checkout, expected: usize) {
    for _ in 0..10 {
        if changes_headers(checkout) == expected {
            return;
        }
        checkout.settle();
    }
    assert_eq!(
        changes_headers(checkout),
        expected,
        "Changes lists the changed files"
    );
}

#[gpui::test]
async fn moving_to_a_worktree_updates_the_tree_open_files_and_mentions(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let id = checkout.start(Harness::Omp);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();
    open_browse_files(&mut checkout);
    assert!(
        painted(&mut checkout, "inspector-tree-main-only.txt"),
        "the session's folder is listed before the move"
    );
    assert!(
        !painted(&mut checkout, "inspector-tree-wt-check.txt"),
        "the worktree is not listed before the move"
    );

    let before = mention_files(&mut checkout, id, "@main");
    assert!(
        before.iter().any(|path| path == "main-only.txt"),
        "the session's file is mentioned before the move: {before:?}"
    );

    move_to_folder(&mut checkout, "moving", WORKTREE);
    assert!(
        painted(&mut checkout, "inspector-tree-wt-check.txt"),
        "the new worktree's file is listed after the move"
    );
    assert!(
        !painted(&mut checkout, "inspector-tree-main-only.txt"),
        "the old folder's file leaves the tree after the move"
    );

    click_agents_control(&mut checkout, "inspector-tree-README.md");
    checkout.settle();
    let (path, text) = open_file_in_panel(&checkout, id);
    assert_eq!(
        path,
        Some(Path::new(WORKTREE).join("README.md")),
        "opening README.md from the tree opens the new worktree's file"
    );
    assert_eq!(
        text.as_deref(),
        Some("old line\nnew line\n"),
        "README.md has the new line"
    );

    let after = mention_files(&mut checkout, id, "@wt");
    assert!(
        after.iter().any(|path| path == "wt-check.txt"),
        "the new worktree's file is mentioned after the move: {after:?}"
    );
    assert!(
        painted(&mut checkout, "suggestion-0"),
        "the matching file is listed above the message field"
    );

    move_to_folder(&mut checkout, "returning", FOLDER);
    assert!(
        painted(&mut checkout, "inspector-tree-main-only.txt"),
        "the tree returns to the session's folder"
    );
    assert!(
        !painted(&mut checkout, "inspector-tree-wt-check.txt"),
        "the worktree's file leaves the tree"
    );
    let back = mention_files(&mut checkout, id, "@main");
    assert!(
        back.iter().any(|path| path == "main-only.txt"),
        "the session's file is mentioned again after returning: {back:?}"
    );
}

#[gpui::test]
async fn opening_the_file_tree_after_the_move_shows_the_new_worktree(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let id = checkout.start(Harness::Omp);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();

    move_to_folder(&mut checkout, "moving", WORKTREE);
    open_browse_files(&mut checkout);
    assert!(
        painted(&mut checkout, "inspector-tree-wt-check.txt"),
        "the new worktree's file is listed"
    );
    assert!(
        !painted(&mut checkout, "inspector-tree-main-only.txt"),
        "the old folder's file is not listed"
    );

    click_agents_control(&mut checkout, "inspector-tree-README.md");
    checkout.settle();
    let (path, text) = open_file_in_panel(&checkout, id);
    assert_eq!(
        path,
        Some(Path::new(WORKTREE).join("README.md")),
        "opening README.md from the tree opens the new worktree's file"
    );
    assert_eq!(
        text.as_deref(),
        Some("old line\nnew line\n"),
        "README.md has the new line"
    );
}

async fn paint_changes_relative_to_the_worktree(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let _session = checkout.start(Harness::Omp);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();
    open_browse_files(&mut checkout);

    move_to_folder(&mut checkout, "moving", WORKTREE);
    checkout.settle();
    expect_changes_headers(&mut checkout, 2);
}

#[test]
fn moving_to_a_worktree_shows_changes_relative_to_it() {
    let dispatcher = TestDispatcher::new(0);
    let text_system = WorktreePathTextSystem::default();
    let recorded = text_system.recorded.clone();
    let mut cx =
        TestAppContext::build_with_text_system(dispatcher.clone(), None, Arc::new(text_system));
    let executor = cx.foreground_executor().clone();
    executor.block_test(paint_changes_relative_to_the_worktree(&mut cx));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();

    let drawn = recorded.lock().join("\n");
    assert!(
        drawn.contains("README.md") && drawn.contains("wt-check.txt"),
        "the changed files are shown: {drawn}"
    );
    assert!(
        !drawn.contains("trees/fix-login"),
        "Changes names files relative to the worktree: {drawn}"
    );
}
