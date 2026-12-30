use std::{
    env,
    process::{self, ExitCode},
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow, ensure};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags, NSEventType,
    NSPasteboard, NSView, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSProcessInfo, NSString};
use smol::process::Command;

mod attacks;
mod server;
mod window;

/// Shorter than nextest's patience, so that a hanging test says where it hangs.
const TEST_TIMEOUT: Duration = Duration::from_secs(50);

const TESTS: &[(&str, fn() -> Result<()>)] = &[
    ("a_page_reaches_nothing", attacks::a_page_reaches_nothing),
    (
        "each_protection_holds_on_its_own",
        attacks::each_protection_holds_on_its_own,
    ),
    (
        "a_link_asks_only_after_a_click",
        attacks::a_link_asks_only_after_a_click,
    ),
    (
        "escape_and_command_w_close_a_page_that_hangs",
        attacks::keys_close_a_hanging_page,
    ),
    ("a_picture_of_the_window", attacks::a_picture_of_the_window),
];

pub fn run() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let has = |flag: &str| arguments.iter().any(|argument| argument == flag);
    if has("--list") {
        if !has("--ignored") {
            for (name, _) in TESTS {
                println!("{name}: test");
            }
        }
        return ExitCode::SUCCESS;
    }
    let filters: Vec<&String> = arguments
        .iter()
        .filter(|argument| !argument.starts_with('-'))
        .collect();
    if let [name] = filters.as_slice()
        && has("--exact")
    {
        return match run_test(name) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{name}: {error:?}");
                ExitCode::FAILURE
            }
        };
    }
    let mut failed = false;
    for (name, _) in TESTS {
        if !filters.is_empty() && !filters.iter().any(|filter| name.contains(filter.as_str())) {
            continue;
        }
        let status = env::current_exe()
            .and_then(|test| smol::block_on(Command::new(test).args([name, "--exact"]).status()));
        let passed = status.is_ok_and(|status| status.success());
        println!("test {name} ... {}", if passed { "ok" } else { "FAILED" });
        failed |= !passed;
    }
    ExitCode::from(u8::from(failed))
}

fn run_test(name: &str) -> Result<()> {
    let (_, test) = TESTS
        .iter()
        .find(|(known, _)| *known == name)
        .ok_or_else(|| anyhow!("there is no test called {name}"))?;
    thread::spawn(|| {
        thread::sleep(TEST_TIMEOUT);
        eprintln!("the test did not finish within {TEST_TIMEOUT:?}");
        process::exit(1);
    });
    let mtm = MainThreadMarker::new().context("not on the main thread")?;
    let application = NSApplication::sharedApplication(mtm);
    // The one way that works on every system the app runs on.
    #[allow(deprecated)]
    application.activateIgnoringOtherApps(true);
    ensure!(
        application.setActivationPolicy(NSApplicationActivationPolicy::Regular),
        "the test could not become an application"
    );
    test()
}

/// A key as the system would send it to `window_number`.
pub fn key(
    code: u16,
    characters: &str,
    held: NSEventModifierFlags,
    window_number: isize,
) -> Result<objc2::rc::Retained<NSEvent>> {
    let characters = NSString::from_str(characters);
    NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::new(0., 0.),
        held,
        0.,
        window_number,
        None,
        &characters,
        &characters,
        false,
        code,
    )
    .context("the key could not be made")
}

/// Presses and releases the mouse at `at`: through `window`, where the app notes the press, and
/// at `view`, as a test on a runner is not the active app, whose window would pass the press on.
pub fn click(window: &NSWindow, view: &NSView, at: (f64, f64)) -> Result<()> {
    for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            NSPoint::new(at.0, at.1),
            NSEventModifierFlags::empty(),
            NSProcessInfo::processInfo().systemUptime(),
            window.windowNumber(),
            None,
            0,
            1,
            1.,
        )
        .context("the press could not be made")?;
        window.sendEvent(&event);
        if kind == NSEventType::LeftMouseDown {
            view.mouseDown(&event);
        } else {
            view.mouseUp(&event);
        }
    }
    Ok(())
}

pub fn clipboard_changes() -> isize {
    NSPasteboard::generalPasteboard().changeCount()
}
