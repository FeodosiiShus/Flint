//! A page an agent wrote opens rendered, from its code block or from its file's menu.

use std::{cell::RefCell, rc::Rc};

use anyhow::Result;
use gpui::{App, Modifiers, MouseButton, Window};
use html_view::{Page, PageViewer};

use super::super::*;

#[derive(Default)]
struct FakeViewer(RefCell<Vec<Page>>);

impl PageViewer for FakeViewer {
    fn open(&self, page: Page, _window: &mut Window, _cx: &mut App) -> Result<()> {
        self.0.borrow_mut().push(page);
        Ok(())
    }
}

fn start<'a>(
    content: Value,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> (Rc<FakeViewer>, &'a mut VisualTestContext) {
    let viewer = Rc::new(FakeViewer::default());
    cx.update(|cx| html_view::set_viewer(viewer.clone(), cx));
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk", "content": content}),
    );
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
    draw(cx);
    (viewer, cx)
}

/// The button shows with the copy button, while the pointer is over the block.
fn hover_the_code(cx: &mut VisualTestContext) {
    let answer = assert_bounds(cx, "inner").center();
    cx.simulate_mouse_move(answer, None::<MouseButton>, Modifiers::none());
    draw(cx);
}

/// An answer of `text`. The line that may still grow is held back, so it ends with a new line.
fn text(text: &str) -> Value {
    json!({"type": "text", "text": format!("{text}\n")})
}

#[gpui::test]
async fn a_page_in_an_answer_has_a_button_that_opens_it(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (viewer, cx) = start(
        text("```html\n<!doctype html><title>Chart</title>\n```"),
        &app_state,
        cx,
    );
    hover_the_code(cx);
    click_at(cx, "open-rendered-page");
    cx.run_until_parked();
    let pages = viewer.0.borrow();
    assert_eq!(pages.len(), 1);
    assert_eq!(
        pages[0].source.as_ref(),
        "<!doctype html><title>Chart</title>"
    );
    assert_eq!(pages[0].title.as_ref(), "Chart");
}

#[gpui::test]
async fn code_that_is_no_finished_page_has_no_button(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for answer in [
        "```html\n<div>a fragment</div>\n```",
        "```rust\nfn main() {}\n```",
        "```html\n<!doctype html>\n<p>still being written",
    ] {
        let (_viewer, cx) = start(text(answer), &app_state, cx);
        hover_the_code(cx);
        assert!(!has_bounds(cx, "open-rendered-page"), "{answer}");
    }
}

#[gpui::test]
async fn without_a_viewer_there_is_no_button(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (_view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": text("```html\n<!doctype html>\n```")}),
    );
    cx.run_until_parked();
    draw(cx);
    hover_the_code(cx);
    assert!(!has_bounds(cx, "open-rendered-page"));
}

#[gpui::test]
async fn an_html_files_menu_opens_it_rendered(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(
        "/code/app",
        json!({"report.html": "<p>done</p>", "main.rs": ""}),
    )
    .await;
    for (name, offered) in [("report.html", true), ("main.rs", false)] {
        let (viewer, cx) = start(
            json!({"type": "resource_link", "name": name,
                "uri": format!("file:///code/app/{name}")}),
            &app_state,
            cx,
        );
        let card = assert_bounds(cx, "answer-0-file-0").center();
        cx.simulate_mouse_down(card, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(card, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        draw(cx);
        assert_eq!(has_bounds(cx, "MENU_ITEM-Open Rendered"), offered, "{name}");
        if offered {
            click_at(cx, "MENU_ITEM-Open Rendered");
            cx.run_until_parked();
            let pages = viewer.0.borrow();
            assert_eq!(pages.len(), 1);
            assert_eq!(pages[0].source.as_ref(), "<p>done</p>");
            assert_eq!(pages[0].title.as_ref(), "report.html");
        }
    }
}
