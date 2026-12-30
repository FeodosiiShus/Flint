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
    cx.update(|cx| cx.set_global(PreviewClient(Some(client))));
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

/// A page with a picture at `/picture`, which is `bytes` long, behind a redirect.
fn serve_picture(length: usize, cx: &mut TestAppContext) {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("the picture is written");
    let mut picture = png.into_inner();
    picture.resize(length.max(picture.len()), 0);
    let client = FakeHttpClient::create(move |request| {
        let picture = picture.clone();
        async move {
            let response = match request.uri().path() {
                "/picture" => Response::builder()
                    .header("content-type", "image/png")
                    .body(AsyncBody::from(picture)),
                "/moved" => Response::builder()
                    .status(301)
                    .header("location", "/page")
                    .body(AsyncBody::empty()),
                _ => Response::builder()
                    .header("content-type", "text/html; charset=utf-8")
                    .body(AsyncBody::from(
                        r#"<title>Pictured</title><meta property="og:image" content="/picture">"#,
                    )),
            };
            Ok(response?)
        }
    });
    cx.update(|cx| cx.set_global(PreviewClient(Some(client))));
}

#[gpui::test]
async fn the_picture_of_a_page_is_shown_unless_it_is_too_large(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for (length, is_shown) in [(0, true), (3 * 1024 * 1024, false)] {
        serve_picture(length, cx);
        let (_view, cx) = start("[link](https://example.com/moved)", &app_state, cx);
        click_link(cx);
        assert!(has_bounds(cx, "link-preview-title: Pictured"), "{length}");
        assert_eq!(has_bounds(cx, "link-preview-picture"), is_shown, "{length}");
    }
}

type Asked = Arc<Mutex<Vec<(String, Vec<String>)>>>;

/// Answers `answer` to each path, and keeps the addresses asked with the names of their headers.
fn serve_with(
    answer: fn(&str) -> (u16, &'static str, &'static str, Vec<u8>),
    cx: &mut TestAppContext,
) -> Asked {
    let asked = Asked::default();
    let log = asked.clone();
    let client = FakeHttpClient::create(move |request| {
        let names = request.headers().keys().map(|name| name.to_string());
        log.lock()
            .push((request.uri().to_string(), names.collect()));
        let (status, content_type, location, body) = answer(request.uri().path());
        async move {
            Ok(Response::builder()
                .status(status)
                .header("content-type", content_type)
                .header("location", location)
                .header("set-cookie", "session=1")
                .body(AsyncBody::from(body))?)
        }
    });
    cx.update(|cx| cx.set_global(PreviewClient(Some(client))));
    asked
}

fn html(body: String) -> (u16, &'static str, &'static str, Vec<u8>) {
    (200, "text/html", "", body.into_bytes())
}

fn picture_page(address: &str) -> (u16, &'static str, &'static str, Vec<u8>) {
    html(format!(
        r#"<title>Pictured</title><meta property="og:image" content="{address}">"#
    ))
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(width, height))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("the picture is written");
    png.into_inner()
}

fn click_on<'a>(
    address: &str,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> &'a mut VisualTestContext {
    let (_view, cx) = start(&format!("[link]({address})"), app_state, cx);
    click_link(cx);
    cx
}

#[gpui::test]
async fn only_the_default_ports_are_asked(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve_with(
        |path| match path {
            "/away" => (302, "text/html", "https://example.com:8443/", Vec::new()),
            _ => picture_page("http://example.com:8080/picture"),
        },
        cx,
    );
    click_on("https://example.com:8443/", &app_state, cx);
    assert_eq!(asked.lock().len(), 0);
    click_on("https://example.com:443/away", &app_state, cx);
    click_on("http://example.com:80/", &app_state, cx);
    let addresses: Vec<_> = asked.lock().iter().map(|asked| asked.0.clone()).collect();
    assert_eq!(
        addresses,
        ["https://example.com/away", "http://example.com/"]
    );
}

#[gpui::test]
async fn a_picture_on_a_private_address_is_not_asked(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve_with(|_| picture_page("http://[::ffff:10.0.0.1]/picture"), cx);
    let cx = click_on("https://example.com/", &app_state, cx);
    assert!(has_bounds(cx, "link-preview-title: Pictured"));
    assert_eq!(asked.lock().len(), 1);
}

#[gpui::test]
async fn no_cookie_login_or_referrer_is_sent(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve_with(
        |path| match path {
            "/away" => (302, "text/html", "/page", Vec::new()),
            "/picture" => (200, "image/png", "", png(8, 8)),
            _ => picture_page("/picture"),
        },
        cx,
    );
    click_on("https://example.com/away", &app_state, cx);
    let asked = asked.lock();
    assert_eq!(asked.len(), 3);
    for (address, headers) in asked.iter() {
        assert_eq!(headers, &["accept"], "{address}");
    }
}

#[gpui::test]
async fn redirects_and_the_bytes_of_a_page_have_limits(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let asked = serve_with(|_| (302, "text/html", "/again", Vec::new()), cx);
    click_on("https://example.com/", &app_state, cx);
    assert_eq!(asked.lock().len(), 6);

    serve_with(
        |_| html(format!("{}<title>Late</title>", " ".repeat(512 * 1024))),
        cx,
    );
    let cx = click_on("https://example.com/", &app_state, cx);
    assert!(!has_bounds(cx, "link-preview-title: Late"));
}

#[gpui::test]
async fn huge_and_vector_pictures_are_not_shown(cx: &mut TestAppContext) {
    let app_state = init(cx);
    serve_with(
        |path| match path {
            "/huge" => (200, "image/png", "", png(5000, 8)),
            "/vector" => (
                200,
                "image/svg+xml",
                "",
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#.to_vec(),
            ),
            "/first" => picture_page("/huge"),
            _ => picture_page("/vector"),
        },
        cx,
    );
    for address in ["https://example.com/first", "https://example.com/second"] {
        let cx = click_on(address, &app_state, cx);
        assert!(has_bounds(cx, "link-preview-title: Pictured"), "{address}");
        assert!(!has_bounds(cx, "link-preview-picture"), "{address}");
    }
}
