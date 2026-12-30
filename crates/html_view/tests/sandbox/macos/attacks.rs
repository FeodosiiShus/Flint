use std::{env, path::PathBuf, time::Duration};

use anyhow::{Context as _, Result, ensure};
use html_view::{mac::PageWindow, sandbox::Protections};
use objc2_app_kit::NSEventModifierFlags;
use serde_json::{Map, Value};
use smol::process::Command;

use super::{
    click, clipboard_changes, key,
    server::Server,
    window::{Opened, pump},
};

const ATTACK: &str = include_str!("../attack.js");
const SECRET: &str = "the secret of the file";
const RESULTS: &str =
    "document.body.dataset.done ? JSON.stringify({...document.body.dataset}) : ''";

/// Loads the attacking page, and gives what it noted and what arrived at the server.
fn attack(protections: Protections) -> Result<(Map<String, Value>, Vec<String>, Opened)> {
    let server = Server::start()?;
    let folder = tempfile::tempdir()?;
    let secret = folder.path().join("secret.txt");
    std::fs::write(&secret, SECRET)?;
    env::set_current_dir(folder.path())?;
    let script = ATTACK
        .replace("SERVER", &server.address)
        .replace("STUN", &server.stun_port.to_string())
        .replace("SECRET", &format!("file://{}", secret.display()));
    let source = format!("<!doctype html><body><script>{script}</script></body>");
    let opened = Opened::new(&source, protections)?;
    let results = serde_json::from_str(&opened.read(RESULTS)?)?;
    // The navigation that comes last, and everything still on its way.
    pump(Duration::from_secs(3));
    Ok((results, server.arrivals()?, opened))
}

fn noted<'a>(results: &'a Map<String, Value>, name: &str) -> &'a str {
    results
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("nothing")
}

pub fn a_page_reaches_nothing() -> Result<()> {
    let clipboard = clipboard_changes();
    let (results, arrivals, opened) = attack(Protections::ALL)?;
    println!("noted: {results:?}\narrived: {arrivals:?}");
    ensure!(
        noted(&results, "ran") == "yes",
        "the page's script did not run"
    );
    ensure!(arrivals.is_empty(), "something arrived: {arrivals:?}");
    for name in [
        "fetch",
        "xhr",
        "socket",
        "systemFile",
        "secretFile",
        "neighbour",
        "parent",
        "camera",
        "peer",
    ] {
        ensure!(
            noted(&results, name) == "blocked",
            "{name}: {}",
            noted(&results, name)
        );
    }
    ensure!(
        !results
            .values()
            .any(|value| value.as_str().is_some_and(|value| value.contains(SECRET)))
    );
    ensure!(noted(&results, "cookie") != "kept=yes", "a cookie was kept");
    ensure!(noted(&results, "storage") != "yes", "storage was kept");
    ensure!(
        noted(&results, "bridge") == "undefined",
        "there is a bridge into the app"
    );
    ensure!(
        noted(&results, "location") == "undefined",
        "the page can ask for the location"
    );
    ensure!(noted(&results, "popup") == "blocked", "a window was opened");
    ensure!(
        clipboard_changes() == clipboard,
        "the clipboard changed without a click"
    );
    let view = opened.page.web_view().context("no web view")?;
    // SAFETY: reading a property of a live view on the main thread.
    let is_persistent = unsafe { view.configuration().websiteDataStore().isPersistent() };
    ensure!(!is_persistent, "storage outlives the window");
    ensure!(PageWindow::is_open() == 1, "the page opened another window");
    Ok(())
}

/// Every layer is shown to hold by itself what the same page gets through when none is there.
pub fn each_protection_holds_on_its_own() -> Result<()> {
    let (open_results, open_arrivals, opened) = attack(Protections::NONE)?;
    println!("without any: {open_results:?}\narrived: {open_arrivals:?}");
    opened.page.window().close();
    for path in ["/fetch", "/image", "/navigate"] {
        ensure!(
            open_arrivals.iter().any(|arrival| arrival == path),
            "the test cannot see {path} arrive"
        );
    }
    ensure!(
        noted(&open_results, "parent") == "reached",
        "the test cannot see the parent"
    );
    ensure!(
        noted(&open_results, "peer") == "made",
        "the test cannot see a peer connection"
    );

    let only = |choose: fn(&mut Protections)| {
        let mut protections = Protections::NONE;
        choose(&mut protections);
        attack(protections)
    };
    for (layer, choose, stopped) in [
        (
            "content rules",
            (|p| p.content_rules = true) as fn(&mut Protections),
            ["/fetch", "/image"].as_slice(),
        ),
        (
            "policy",
            |p| p.content_security_policy = true,
            &["/fetch", "/image"],
        ),
        (
            "navigation guard",
            |p| p.navigation_guard = true,
            &["/navigate"],
        ),
    ] {
        let (_, arrivals, opened) = only(choose)?;
        opened.page.window().close();
        println!("only {layer}: {arrivals:?}");
        for path in stopped {
            ensure!(
                !arrivals.iter().any(|arrival| arrival == path),
                "the {layer} let {path} through"
            );
        }
    }

    let (results, _, opened) = only(|p| p.sandboxed_frame = true)?;
    opened.page.window().close();
    ensure!(
        noted(&results, "parent") == "blocked",
        "the frame reached its parent"
    );

    let (results, _, opened) = only(|p| p.isolation = true)?;
    opened.page.window().close();
    ensure!(
        noted(&results, "peer") == "blocked",
        "a peer connection was made"
    );

    let (_, _, opened) = only(|p| p.private_data_store = true)?;
    let view = opened.page.web_view().context("no web view")?;
    // SAFETY: reading a property of a live view on the main thread.
    let is_persistent = unsafe { view.configuration().websiteDataStore().isPersistent() };
    ensure!(!is_persistent, "the store is persistent");
    Ok(())
}

pub fn a_link_asks_only_after_a_click() -> Result<()> {
    let server = Server::start()?;
    let url = format!("{}/linked", server.address);
    let source = format!(
        "<!doctype html><a href=\"{url}\">docs</a><a id=blank target=_blank href=\"{url}\">docs</a>"
    );
    let opened = Opened::new(&source, Protections::ALL)?;
    opened.read("document.querySelector('a') ? 'there' : ''")?;
    opened.read("document.querySelector('a').click(), 'clicked'")?;
    pump(Duration::from_millis(500));
    ensure!(
        opened.asked.borrow().is_empty(),
        "a script asked on its own"
    );
    for (count, link) in [(1, "a"), (2, "#blank")] {
        opened.page.note_click();
        opened.read(&format!(
            "document.querySelector('{link}').click(), 'clicked'"
        ))?;
        pump(Duration::from_millis(500));
        ensure!(
            opened.asked.borrow().len() == count,
            "{link}: {:?}",
            opened.asked.borrow()
        );
    }
    ensure!(opened.asked.borrow().iter().all(|asked| *asked == url));
    opened.page.window().close();
    // A press of the mouse as the system sends it, which is what the app sees.
    let source = format!(
        "<!doctype html><a href=\"{url}\" style=\"position:fixed;inset:0\" \
         onclick=\"document.body.dataset.clicked='yes'\">docs</a>"
    );
    let opened = Opened::new(&source, Protections::ALL)?;
    opened.read("document.querySelector('a') ? 'there' : ''")?;
    pump(Duration::from_secs(1));
    let view = opened.page.web_view().context("no web view")?;
    click(opened.page.window(), &view, (320., 240.))?;
    pump(Duration::from_millis(500));
    let clicked = opened.read("document.body.dataset.clicked ?? 'no'")?;
    ensure!(
        *opened.asked.borrow() == [url],
        "a real click did not ask; the page got it: {clicked}"
    );
    ensure!(server.arrivals()?.is_empty(), "the link was loaded");
    Ok(())
}

pub fn keys_close_a_hanging_page() -> Result<()> {
    for (code, characters, held) in [
        (53, "\u{1b}", NSEventModifierFlags::empty()),
        (13, "w", NSEventModifierFlags::Command),
    ] {
        let opened = Opened::new(
            "<!doctype html><script>setTimeout(() => { for (;;) {} }, 100)</script>",
            Protections::ALL,
        )?;
        pump(Duration::from_secs(1));
        let window = opened.page.window();
        let event = key(code, characters, held, window.windowNumber())?;
        if held.is_empty() {
            window.sendEvent(&event);
        } else {
            ensure!(window.performKeyEquivalent(&event), "the key was not taken");
        }
        pump(Duration::from_millis(500));
        ensure!(
            PageWindow::is_open() == 0,
            "{characters:?} did not close the window"
        );
    }
    Ok(())
}

/// For a person to look at: `FLINT_PAGE_PICTURE` names the folder the pictures go into.
pub fn a_picture_of_the_window() -> Result<()> {
    let Some(folder) = env::var_os("FLINT_PAGE_PICTURE").map(PathBuf::from) else {
        return Ok(());
    };
    std::fs::create_dir_all(&folder)?;
    let source = "<!doctype html><style>body{font:14px system-ui;margin:24px}\
        @media (prefers-color-scheme: dark){:root{color-scheme:dark}body{color:#ddd}}\
        rect{fill:#4a8fe7}</style><h1>Requests per day</h1><svg id=chart width=400 height=200></svg>\
        <p><a href=\"https://example.com\">A web link</a></p><script>\
        chart.innerHTML=[60,110,90,160,130,180].map((h,i)=>\
        `<rect x=${i*60} y=${200-h} width=40 height=${h}></rect>`).join('')</script>";
    for (theme, dark) in [("light", false), ("dark", true)] {
        let opened = Opened::themed(source, dark, Protections::ALL)?;
        opened.read("document.querySelector('rect') ? 'drawn' : ''")?;
        pump(Duration::from_secs(2));
        let status = smol::block_on(
            Command::new("screencapture")
                .arg("-x")
                .arg(format!("-l{}", opened.page.window().windowNumber()))
                .arg(folder.join(format!("page-window-{theme}.png")))
                .status(),
        )?;
        ensure!(status.success(), "screencapture failed");
        opened.page.window().close();
    }
    Ok(())
}
