//! The buttons in a session's header that show and close the side panel.

use gpui::{
    Bounds, Modifiers, Pixels, ScrollDelta, ScrollWheelEvent, TestAppContext, point, px, size,
};
use serde_json::{Value, json};
use workspace::AppState;

use crate::sidebar::tests::TestWindow;

const REVIEW: &str = "toggle-review";
const BROWSE: &str = "browse-session-files";
/// Widths of a window where the panel has room for the tree, where it has none, and where it
/// covers the conversation.
const WIDE: f32 = 1600.;
const DEFAULT: f32 = 1180.;
const NARROW: f32 = 720.;

async fn open_session(width: f32, tree: Value, cx: &mut TestAppContext) -> TestWindow {
    let mut window = TestWindow::new(cx);
    // The panel reads the folder through the app's state.
    let app_state = window.app_state.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    window
        .app_state
        .fs
        .as_fake()
        .insert_tree("/code/app", tree)
        .await;
    window.add("/code/app", "first");
    window.cx.simulate_resize(size(px(width), px(760.)));
    window.draw();
    window
}

fn folder() -> Value {
    json!({"src": {"main.rs": "fn main() {}\n"}, "notes.md": "notes\n"})
}

fn shows(window: &mut TestWindow, selector: &str) -> bool {
    window.bounds(selector).is_some()
}

/// Whether a header button is filled as a toggled one, with the pointer away from it.
fn is_lit(window: &mut TestWindow, selector: &str) -> bool {
    window
        .cx
        .simulate_mouse_move(point(px(2.), px(400.)), None, Modifiers::none());
    window.draw();
    let button: Bounds<Pixels> = window.expect_bounds(selector);
    let (quads, scale) = window
        .cx
        .update(|window, _| (window.painted_quads(), window.scale_factor()));
    quads.iter().any(|quad| {
        let painted = [
            quad.bounds.left(),
            quad.bounds.top(),
            quad.bounds.right(),
            quad.bounds.bottom(),
        ];
        let wanted = [button.left(), button.top(), button.right(), button.bottom()];
        quad.background.as_solid().is_some_and(|color| color.a > 0.)
            && painted
                .iter()
                .zip(wanted)
                .all(|(edge, wanted)| (edge.as_f32() / scale - wanted.as_f32()).abs() < 1.)
    })
}

#[track_caller]
fn assert_panel(window: &mut TestWindow, open: bool, tree: bool) {
    assert_eq!(shows(window, "agents-inspector"), open, "the panel");
    assert_eq!(shows(window, "inspector-tree"), tree, "the tree");
    assert_eq!(is_lit(window, REVIEW), open, "Review Changes is lit");
    assert_eq!(is_lit(window, BROWSE), tree, "Browse Files is lit");
}

fn composer_text(window: &TestWindow) -> String {
    window.view.read_with(&window.cx, |this, cx| {
        let session = this.active_session().expect("a session is active");
        session.view.read(cx).composer.read(cx).text(cx)
    })
}

#[gpui::test]
async fn browse_files_opens_the_panel_with_the_tree_and_closes_a_panel_it_opened(
    cx: &mut TestAppContext,
) {
    let mut window = open_session(WIDE, folder(), cx).await;
    for width in [WIDE, DEFAULT, NARROW] {
        window.cx.simulate_resize(size(px(width), px(760.)));
        window.draw();
        for _ in 0..2 {
            window.click(BROWSE);
            assert_panel(&mut window, true, true);
            assert!(shows(&mut window, "inspector-changes"));
            window.click(BROWSE);
            assert!(!shows(&mut window, "inspector-changes"), "at {width}");
            assert_panel(&mut window, false, false);
        }
    }
}

#[gpui::test]
async fn browse_files_twice_closes_a_panel_it_opened_itself(cx: &mut TestAppContext) {
    let mut window = open_session(DEFAULT, folder(), cx).await;
    window.click(BROWSE);
    assert_panel(&mut window, true, true);
    window.click(BROWSE);
    assert_panel(&mut window, false, false);
}

#[gpui::test]
async fn browse_files_twice_leaves_a_panel_review_changes_opened_open_without_the_tree(
    cx: &mut TestAppContext,
) {
    let mut window = open_session(DEFAULT, folder(), cx).await;
    for width in [WIDE, DEFAULT, NARROW] {
        window.cx.simulate_resize(size(px(width), px(760.)));
        window.draw();
        window.click(REVIEW);
        assert_panel(&mut window, true, false);
        window.click(BROWSE);
        assert_panel(&mut window, true, true);
        window.click(BROWSE);
        assert_panel(&mut window, true, false);
        window.click(REVIEW);
        assert_panel(&mut window, false, false);
    }
}

#[gpui::test]
async fn review_changes_shows_no_tree_at_any_width(cx: &mut TestAppContext) {
    let mut window = open_session(WIDE, folder(), cx).await;
    for width in [WIDE, DEFAULT, NARROW] {
        window.cx.simulate_resize(size(px(width), px(760.)));
        window.draw();
        window.click(REVIEW);
        assert_panel(&mut window, true, false);
        window.click(REVIEW);
        assert_panel(&mut window, false, false);
    }
}

#[gpui::test]
async fn hiding_and_showing_the_sidebar_keeps_the_tree_closed(cx: &mut TestAppContext) {
    let mut window = open_session(DEFAULT, folder(), cx).await;
    window.click(REVIEW);
    assert_panel(&mut window, true, false);
    window.click("hide-agents-sidebar");
    assert_panel(&mut window, true, false);
    window.click("show-agents-sidebar");
    assert_panel(&mut window, true, false);
}

#[gpui::test]
async fn the_close_button_of_the_tree_hides_only_the_tree(cx: &mut TestAppContext) {
    let mut window = open_session(DEFAULT, folder(), cx).await;
    window.click(REVIEW);
    window.click("inspector-find-file");
    window.type_text("notes");
    assert!(shows(&mut window, "CLOSE_BUTTON-inspector-clear-filter"));
    window.click("inspector-hide-tree");
    assert_panel(&mut window, true, false);
    assert!(!shows(&mut window, "CLOSE_BUTTON-inspector-clear-filter"));
    window.type_text("x");
    assert_eq!(composer_text(&window), "");
    window.click("inspector-find-file");
    assert_panel(&mut window, true, true);
    assert!(!shows(&mut window, "CLOSE_BUTTON-inspector-clear-filter"));
}

#[gpui::test]
async fn resizing_keeps_the_tree_as_the_user_left_it(cx: &mut TestAppContext) {
    let mut window = open_session(WIDE, folder(), cx).await;
    window.click(BROWSE);
    assert_panel(&mut window, true, true);
    for width in [NARROW, WIDE] {
        window.cx.simulate_resize(size(px(width), px(760.)));
        window.draw();
        assert_panel(&mut window, true, true);
    }
    window.click("inspector-hide-tree");
    assert_panel(&mut window, true, false);
    for width in [NARROW, WIDE] {
        window.cx.simulate_resize(size(px(width), px(760.)));
        window.draw();
        assert_panel(&mut window, true, false);
    }
}

#[gpui::test]
async fn a_closed_panel_forgets_that_the_tree_was_asked_for(cx: &mut TestAppContext) {
    let mut window = open_session(DEFAULT, folder(), cx).await;
    for close in ["inspector-close-changes", REVIEW, "cmd-shift-r", BROWSE] {
        window.click(BROWSE);
        assert_panel(&mut window, true, true);
        if close == "cmd-shift-r" {
            window.press(close);
        } else {
            window.click(close);
        }
        assert_panel(&mut window, false, false);
        window.press("cmd-shift-r");
        assert_panel(&mut window, true, false);
        window.press("cmd-shift-r");
        assert_panel(&mut window, false, false);
    }
}

#[gpui::test]
async fn the_find_button_of_the_panel_lights_browse_files(cx: &mut TestAppContext) {
    let mut window = open_session(DEFAULT, folder(), cx).await;
    window.click(REVIEW);
    window.click("inspector-find-file");
    assert_panel(&mut window, true, true);
}

#[gpui::test]
async fn closing_with_the_keyboard_in_the_tree_leaves_it_to_the_message(cx: &mut TestAppContext) {
    let mut window = open_session(DEFAULT, folder(), cx).await;
    let mut typed = String::new();
    for (width, letter) in [(WIDE, "a"), (DEFAULT, "b"), (NARROW, "c")] {
        window.cx.simulate_resize(size(px(width), px(760.)));
        window.draw();
        window.click(BROWSE);
        window.click("inspector-find-file");
        window.click(BROWSE);
        window.cx.simulate_input(letter);
        window.draw();
        typed.push_str(letter);
        let text = window.view.read_with(&window.cx, |this, cx| {
            let session = this.active_session().expect("a session is active");
            session.view.read(cx).composer.read(cx).text(cx)
        });
        assert_eq!(text, typed, "at {width}");
    }
}

#[gpui::test]
async fn the_panel_opens_again_as_it_was_left(cx: &mut TestAppContext) {
    let mut tree = json!({"src": {"main.rs": "fn main() {}\n"}});
    for index in 0..60 {
        tree[format!("f{index:02}.rs")] = json!("");
    }
    let mut window = open_session(WIDE, tree, cx).await;
    window.click(BROWSE);
    window.click("inspector-tree-src");
    window.click("inspector-tree-main.rs");
    let position = window.expect_bounds("inspector-tree").center();
    window.cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
        ..Default::default()
    });
    window.draw();
    let row = window.expect_bounds("inspector-tree-f15.rs");
    let panel = window.expect_bounds("agents-inspector");

    window.click(BROWSE);
    assert_panel(&mut window, false, false);
    window.click(BROWSE);

    assert_eq!(window.expect_bounds("agents-inspector"), panel);
    assert_eq!(window.expect_bounds("inspector-tree-f15.rs"), row);
    assert!(shows(&mut window, "inspector-file-tab-0"));
    assert!(shows(&mut window, "inspector-file-body"));
}
