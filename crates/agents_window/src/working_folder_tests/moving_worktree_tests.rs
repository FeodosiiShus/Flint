use super::*;

use std::borrow::Cow;

use crate::{
    acp::tests::method,
    thread::ThreadEntry,
    thread_view::{MENTION_SEARCH_DELAY, Suggestion},
};
use gpui::{
    AppContext as _, Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, Hsla,
    LineLayout, Modifiers, MouseButton, NoopTextSystem, Pixels, PlatformTextSystem,
    RenderGlyphParams, Size, TestDispatcher, TextRenderingMode, point, px, size,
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
    prepare_worktree(&checkout).await;
    checkout
}

async fn prepare_worktree(checkout: &Checkout) {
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
                        Suggestion::Command(_)
                        | Suggestion::CommandOption(_)
                        | Suggestion::CommandHint(_)
                        | Suggestion::Model { .. }
                        | Suggestion::Language(_) => None,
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

fn bounds_of_painted(checkout: &mut Checkout, selector: &str) -> Bounds<Pixels> {
    draw_worktree_window(&mut checkout.cx);
    checkout
        .cx
        .debug_bounds_with_prefix(selector)
        .into_iter()
        .find(|(painted, _)| painted == selector)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("{selector} is painted"))
}

fn click_painted_named(checkout: &mut Checkout, selector: &str) {
    let bounds = bounds_of_painted(checkout, selector);
    checkout
        .cx
        .simulate_click(bounds.center(), Modifiers::none());
    checkout.cx.run_until_parked();
    draw_worktree_window(&mut checkout.cx);
}

fn click_first_word(checkout: &mut Checkout, row: usize) {
    let selector = format!("timeline-row-content-{row}");
    draw_worktree_window(&mut checkout.cx);
    let bounds = bounds_of_painted(checkout, &selector);
    let word = point(bounds.left() + px(24.), bounds.bottom() - px(11.));
    checkout
        .cx
        .simulate_mouse_move(word, None::<MouseButton>, Modifiers::none());
    checkout.cx.simulate_click(word, Modifiers::none());
    checkout.cx.run_until_parked();
}

fn opened_editor(cx: &mut VisualTestContext) -> (PathBuf, Vec<PathBuf>) {
    let window = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<workspace::MultiWorkspace>())
        .expect("an editor window opened");
    window
        .update(cx, |multi_workspace, _, cx| {
            let workspace = multi_workspace.workspace().read(cx);
            let item = workspace.active_item(cx)?;
            let path = item.project_path(cx)?;
            let path = workspace.project().read(cx).absolute_path(&path, cx)?;
            let folders: Vec<PathBuf> = workspace
                .visible_worktrees(cx)
                .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                .collect();
            Some((path, folders))
        })
        .expect("the editor window is open")
        .expect("a file is open in the editor")
}

fn assert_worktree_opened(cx: &mut VisualTestContext, file: &str) {
    let (path, folders) = opened_editor(cx);
    assert_eq!(
        path,
        Path::new(WORKTREE).join(file),
        "the worktree file opens"
    );
    assert!(
        folders
            .iter()
            .any(|folder| folder.as_path() == Path::new(WORKTREE)),
        "the worktree is the editor's project: {folders:?}"
    );
    assert!(
        !folders
            .iter()
            .any(|folder| folder.as_path() == Path::new(FOLDER)),
        "the old checkout is not the editor's project: {folders:?}"
    );
}

fn initialize_for_opening(checkout: &mut Checkout) {
    let app_state = checkout.cx.update(|_, cx| crate::AppState::global(cx));
    checkout.cx.update(|_, cx| workspace::init(app_state, cx));
}

fn start_idle(checkout: &mut Checkout, harness: Harness) -> ThreadId {
    let id = checkout.start(harness);
    checkout.cx.run_until_parked();
    let prompt = checkout
        .agent()
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| method(message) == Some("session/prompt"))
        .map(|message| message["id"].clone());
    if let Some(prompt) = prompt {
        checkout
            .agent()
            .respond(&prompt, json!({"stopReason": "end_turn"}));
    }
    checkout.settle();
    id
}

fn enter_worktree(checkout: &mut Checkout, id: ThreadId) {
    claude_tool(
        checkout,
        "enter",
        "EnterWorktree",
        json!({"worktreePath": WORKTREE, "message": "Entered"}),
    );
    checkout.settle();
    assert_shown(checkout, id, "fix-login", "topic", true);
}

fn push_answer(checkout: &mut Checkout, id: ThreadId, text: &str) -> usize {
    let thread = checkout.view.read_with(&checkout.cx, |this, _| {
        this.session(id)
            .expect("the session is there")
            .thread
            .clone()
    });
    let row = thread.read_with(&checkout.cx, |thread, _| thread.shown_entries().len());
    let markdown = checkout.cx.update(|_, cx| {
        cx.new(|cx| markdown::Markdown::new(text.to_string().into(), None, None, cx))
    });
    thread.update(&mut checkout.cx, |thread, cx| {
        thread.entries.push(ThreadEntry::Assistant {
            text: text.to_string(),
            markdown,
        });
        cx.notify();
    });
    checkout.cx.run_until_parked();
    row
}

fn embedded_worktree_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({
                    "protocolVersion": 1,
                    "agentCapabilities": {"promptCapabilities": {"embeddedContext": true}},
                    "_meta": {"steering": {"supported": true}}
                }),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "s"})),
            Some("session/prompt") => {
                let text = message["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or_default();
                if text == "go on" {
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
            }
            Some("_session/steering") => {
                agent.respond(id, json!({"outcome": "injected"}));
            }
            _ => {}
        }
    }))
}

async fn checkout_with_launcher(launcher: Arc<FakeLauncher>, cx: &mut TestAppContext) -> Checkout {
    let app_state = init(cx);
    cx.update(|cx| crate::AppState::set_global(app_state.clone(), cx));
    let fs = app_state.fs.as_fake();
    fs.insert_tree(FOLDER, json!({".git": {}})).await;
    let (view, cx) = open(app_state, Vec::new(), launcher.clone(), cx);
    Checkout {
        fs,
        launcher,
        view,
        cx,
    }
}

async fn repository_with(launcher: Arc<FakeLauncher>, cx: &mut TestAppContext) -> Checkout {
    let checkout = checkout_with_launcher(launcher, cx).await;
    checkout.commit(&[("a.rs", "one\n")], "first");
    checkout.write("a.rs", "one\n").await;
    let fs = &checkout.fs;
    let dot_git = Path::new(FOLDER).join(".git");
    fs.set_branch_name(&dot_git, Some("main"));
    fs.insert_tree(WORKTREE, json!({"a.rs": "one\n"})).await;
    fs.add_linked_worktree_for_repo(
        &dot_git,
        true,
        git::repository::Worktree {
            path: PathBuf::from(WORKTREE),
            ref_name: Some("refs/heads/topic".into()),
            sha: "deadbeef".into(),
            is_main: false,
            is_bare: false,
        },
    )
    .await;
    let committed = [("a.rs", "one\n".to_string())];
    let worktree_dot_git = Path::new(WORKTREE).join(".git");
    fs.set_head_and_index_for_repo(&worktree_dot_git, &committed);
    fs.set_head_for_repo(&worktree_dot_git, &committed, "first");
    checkout
}

async fn worktree_checkout_with(launcher: Arc<FakeLauncher>, cx: &mut TestAppContext) -> Checkout {
    let checkout = repository_with(launcher, cx).await;
    prepare_worktree(&checkout).await;
    checkout
}

fn last_prompt_blocks(checkout: &Checkout, method_name: &str) -> Vec<serde_json::Value> {
    checkout
        .agent()
        .received
        .lock()
        .iter()
        .rev()
        .find(|message| method(message) == Some(method_name))
        .and_then(|message| message["params"]["prompt"].as_array().cloned())
        .unwrap_or_else(|| panic!("{method_name} was sent with prompt blocks"))
}

fn assert_embedded_mentions(blocks: &[serde_json::Value], label: &str) {
    let resources: Vec<(&str, &str)> = blocks
        .iter()
        .filter_map(|block| {
            let resource = &block["resource"];
            let uri = resource["uri"].as_str().or(block["uri"].as_str())?;
            Some((uri, resource["text"].as_str().unwrap_or_default()))
        })
        .collect();
    let wt_check = format!("file://{WORKTREE}/wt-check.txt");
    let readme = format!("file://{WORKTREE}/README.md");
    assert!(
        resources
            .iter()
            .any(|(uri, text)| *uri == wt_check.as_str() && *text == "check\n"),
        "{label} attaches the worktree's new file: {blocks:?}"
    );
    assert!(
        resources
            .iter()
            .any(|(uri, text)| *uri == readme.as_str() && *text == "old line\nnew line\n"),
        "{label} attaches the worktree's README: {blocks:?}"
    );
    assert!(
        resources.iter().all(|(uri, _)| !uri.contains(FOLDER)),
        "{label} attaches nothing from the old checkout: {blocks:?}"
    );
}

#[gpui::test]
async fn mentions_after_a_move_send_the_worktree_files(cx: &mut TestAppContext) {
    let launcher = embedded_worktree_agent();
    let mut checkout = worktree_checkout_with(launcher, cx).await;
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    let id = checkout.start(Harness::ClaudeCode);
    checkout.settle();
    enter_worktree(&mut checkout, id);
    let thread = checkout.view.read_with(&checkout.cx, |this, _| {
        this.session(id)
            .expect("the session is there")
            .thread
            .clone()
    });
    let text = "compare @wt-check.txt and @README.md";
    thread.update(&mut checkout.cx, |thread, cx| thread.send(text.into(), cx));
    checkout.cx.run_until_parked();
    let prompt = last_prompt_blocks(&checkout, "session/prompt");
    assert_embedded_mentions(&prompt, "the prompt");
    thread.update(&mut checkout.cx, |thread, cx| thread.send(text.into(), cx));
    checkout.cx.run_until_parked();
    let steer = last_prompt_blocks(&checkout, "_session/steering");
    assert_embedded_mentions(&steer, "the steering message");
}

#[gpui::test]
async fn answer_links_after_a_move_open_the_worktree(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let id = start_idle(&mut checkout, Harness::ClaudeCode);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();
    enter_worktree(&mut checkout, id);
    initialize_for_opening(&mut checkout);
    let row = push_answer(&mut checkout, id, "[notes](README.md:1)");
    click_first_word(&mut checkout, row);
    assert_worktree_opened(&mut checkout.cx, "README.md");
}

#[gpui::test]
async fn code_spans_after_a_move_open_the_worktree(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let id = start_idle(&mut checkout, Harness::ClaudeCode);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();
    enter_worktree(&mut checkout, id);
    initialize_for_opening(&mut checkout);
    let row = push_answer(&mut checkout, id, "`README.md:1` has notes.");
    click_first_word(&mut checkout, row);
    assert_worktree_opened(&mut checkout.cx, "README.md");
}

#[gpui::test]
async fn tool_rows_after_a_move_open_the_worktree(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let id = start_idle(&mut checkout, Harness::ClaudeCode);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();
    enter_worktree(&mut checkout, id);
    initialize_for_opening(&mut checkout);
    // Two steps in a row are one line that only counts them, so an answer separates them.
    push_answer(&mut checkout, id, "Reading the notes.");
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "read",
            "title": "Read README.md", "kind": "read", "status": "completed",
            "locations": [{"path": "README.md", "line": 1}]}),
    );
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "read",
            "locations": [{"path": "README.md", "line": 1}]}),
    );
    checkout.settle();
    draw_worktree_window(&mut checkout.cx);
    let selector = checkout
        .cx
        .debug_bounds_with_prefix("thread-tool-location-")
        .into_iter()
        .map(|(painted, _)| painted)
        .next()
        .expect("the tool location is painted");
    click_painted_named(&mut checkout, &selector);
    assert_worktree_opened(&mut checkout.cx, "README.md");
}

#[gpui::test]
async fn file_cards_after_a_move_open_worktree_files(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let id = start_idle(&mut checkout, Harness::ClaudeCode);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();
    enter_worktree(&mut checkout, id);
    initialize_for_opening(&mut checkout);
    checkout.agent().update(
        "s",
        json!({"sessionUpdate": "tool_call", "toolCallId": "sent", "title": "Send",
            "kind": "other", "status": "completed",
            "_meta": {"claudeCode": {"toolName": "SendUserFile"}},
            "rawInput": {"files": ["README.md"]}}),
    );
    checkout.settle();
    click_painted_named(&mut checkout, "tool-sent-file-0");
    assert_worktree_opened(&mut checkout.cx, "README.md");
}

async fn paint_worktree_files_strip(cx: &mut TestAppContext) {
    let mut checkout = worktree_checkout(cx).await;
    let id = start_idle(&mut checkout, Harness::ClaudeCode);
    checkout.cx.simulate_resize(size(px(1400.), px(900.)));
    checkout.settle();
    enter_worktree(&mut checkout, id);
    for _ in 0..10 {
        draw_worktree_window(&mut checkout.cx);
        if checkout.cx.debug_bounds("thread-edits-header").is_some() {
            break;
        }
        checkout.settle();
    }
    let header = checkout
        .cx
        .debug_bounds("thread-edits-header")
        .expect("the changed files header is painted");
    checkout.cx.simulate_click(
        header.left_center() + point(px(12.), px(0.)),
        Modifiers::none(),
    );
    checkout.cx.run_until_parked();
    draw_worktree_window(&mut checkout.cx);
}

#[test]
fn changed_files_in_the_activity_bar_omit_the_worktree_path() {
    let dispatcher = TestDispatcher::new(0);
    let text_system = WorktreePathTextSystem::default();
    let recorded = text_system.recorded.clone();
    let mut cx =
        TestAppContext::build_with_text_system(dispatcher.clone(), None, Arc::new(text_system));
    let executor = cx.foreground_executor().clone();
    executor.block_test(paint_worktree_files_strip(&mut cx));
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
        "the changed files are listed: {drawn}"
    );
    assert!(
        !drawn.contains("trees/fix-login"),
        "the changed files are relative to the worktree: {drawn}"
    );
}
