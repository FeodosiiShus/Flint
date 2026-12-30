//! The preview of a web link in its menu. The pages come from a fake client.

use std::sync::Arc;

use gpui::UpdateGlobal as _;
use http_client::{AsyncBody, FakeHttpClient, Response};
use parking_lot::Mutex;
use settings::SettingsStore;

use super::super::*;
use super::{click_link, menu_is_open, start};
use crate::thread_view::links::preview::PreviewClient;

const PAGE: &str = r#"<html><head><title>Plain title</title>
<meta property="og:title" content="The &amp; docs">
<meta property="og:site_name" content="Example">
<meta name="description" content="All about **it**.">
</head><body></body></html>"#;

/// Serves `PAGE`, or what a path asks for, and keeps the addresses it was asked for.
fn serve(cx: &mut TestAppContext) -> Arc<Mutex<Vec<String>>> {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let executor = cx.executor();
    let client = FakeHttpClient::create(move |request| {
        let address = request.uri().to_string();
        log.lock().push(address.clone());
        let executor = executor.clone();
        async move {
            let response = Response::builder().header("content-type", "text/html");
            if address.ends_with("/slow") {
                executor.timer(Duration::from_secs(10)).await;
            }
            let response = if address.ends_with("/away") {
                response
                    .status(302)
                    .header("location", "http://192.168.0.1/secret")
                    .body(AsyncBody::empty())
            } else if address.ends_with("/data") {
                Response::builder()
                    .header("content-type", "application/json")
                    .body(AsyncBody::from(PAGE))
            } else {
                response.body(AsyncBody::from(PAGE))
            };
            Ok(response?)
        }
    });
    cx.update(|cx| cx.set_global(PreviewClient(client)));
    asked
}

fn title_is_shown(cx: &mut VisualTestContext) -> bool {
    has_bounds(cx, "link-preview-title: The & docs")
}

#[gpui::test]
async fn a_click_fetches_the_page_and_shows_what_it_says_as_plain_text(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve(cx);
    let (_view, cx) = start("[the docs](https://example.com/docs)", &app_state, cx);
    let position = super::link(cx);
    cx.simulate_mouse_move(position, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*asked.lock(), Vec::<String>::new(), "only a click fetches");

    click_link(cx);
    assert_eq!(*asked.lock(), ["https://example.com/docs"]);
    assert!(menu_is_open(cx));
    assert!(title_is_shown(cx));
    assert!(has_bounds(cx, "link-preview-site: Example"));
    assert!(has_bounds(
        cx,
        "link-preview-description: All about **it**."
    ));
}

#[gpui::test]
async fn local_and_private_addresses_are_never_asked(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve(cx);
    for address in [
        "http://localhost:3000/",
        "http://127.0.0.1/",
        "http://10.0.0.1/",
        "http://169.254.169.254/latest",
        "http://[::1]/",
        "http://printer.local/",
        "http://user:secret@example.com/",
        "mailto:me@example.com",
    ] {
        let (_view, cx) = start(&format!("[link]({address})"), &app_state, cx);
        click_link(cx);
        assert!(menu_is_open(cx), "{address}");
    }
    assert_eq!(*asked.lock(), Vec::<String>::new());

    // A redirect is checked like the link itself.
    let (_view, cx) = start("[link](https://example.com/away)", &app_state, cx);
    click_link(cx);
    assert_eq!(*asked.lock(), ["https://example.com/away"]);
    assert!(!title_is_shown(cx));
}

#[gpui::test]
async fn the_menu_stays_as_it_is_without_a_page_in_time(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve(cx);
    let (_view, cx) = start("[link](https://example.com/slow)", &app_state, cx);
    click_link(cx);
    assert!(menu_is_open(cx));
    assert!(has_bounds(cx, "link-preview-loading"), "room is kept");
    cx.executor().advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    draw(cx);
    assert!(menu_is_open(cx));
    assert!(!has_bounds(cx, "link-preview-loading"));
    assert!(!title_is_shown(cx));

    let (_view, cx) = start("[link](https://example.com/data)", &app_state, cx);
    click_link(cx);
    assert!(!has_bounds(cx, "link-preview-loading"));
    assert!(!title_is_shown(cx));
    assert_eq!(asked.lock().len(), 2);
}

#[gpui::test]
async fn the_setting_turns_the_preview_off(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve(cx);
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.agents_window_link_preview = Some(false);
            });
        });
    });
    let (_view, cx) = start("[link](https://example.com/docs)", &app_state, cx);
    click_link(cx);
    assert!(menu_is_open(cx));
    assert!(!has_bounds(cx, "link-preview-loading"));
    assert_eq!(*asked.lock(), Vec::<String>::new());
}
