//! Activates real AppKit windows and reads back from AppKit which one is in front. The test
//! platform can only prove that Flint asks for the right window.
//!
//! AppKit needs the main thread, so this binary has no libtest harness: it exits with a non-zero
//! status when a check fails.

fn main() {
    #[cfg(target_os = "macos")]
    macos::run();
}

#[cfg(target_os = "macos")]
mod macos {
    use anyhow::{Context as _, Result, anyhow, bail, ensure};
    use cocoa::{
        appkit::NSApplication,
        base::{BOOL, YES, id, nil},
        foundation::{NSPoint, NSRect, NSSize, NSUInteger},
    };
    use gpui::{
        AnyWindowHandle, AppContext as _, Application, AsyncApp, Bounds, Context, IntoElement,
        Render, Styled as _, Window, WindowBounds, WindowOptions, div, point, px, size,
    };
    use objc::{msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        process,
        rc::Rc,
        thread,
        time::{Duration, Instant},
    };

    const TEST_TIMEOUT: Duration = Duration::from_secs(120);
    const STEP_TIMEOUT: Duration = Duration::from_secs(10);
    const POLL_INTERVAL: Duration = Duration::from_millis(50);
    /// How long a window has to stay in front, so that a late reordering is noticed.
    const SETTLE_TIME: Duration = Duration::from_millis(300);

    struct Contents;

    impl Render for Contents {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(gpui::white())
        }
    }

    pub fn run() {
        // Test runners such as nextest first ask a test binary for the names of its tests.
        if std::env::args().any(|argument| argument == "--list") {
            return;
        }
        thread::spawn(|| {
            thread::sleep(TEST_TIMEOUT);
            eprintln!("window_activation: timed out after {TEST_TIMEOUT:?}");
            process::exit(1);
        });
        Application::with_platform(Rc::new(gpui_macos::MacPlatform::new(false))).run(|cx| {
            cx.spawn(async move |cx| match check_activation(cx).await {
                Ok(()) => {
                    println!("window_activation: ok");
                    process::exit(0);
                }
                Err(error) => {
                    eprintln!("window_activation: FAILED: {error:#}");
                    process::exit(1);
                }
            })
            .detach();
        });
        eprintln!("window_activation: the event loop ended before the checks did");
        process::exit(1);
    }

    #[derive(Clone, Copy)]
    struct TestWindow {
        name: &'static str,
        handle: AnyWindowHandle,
        native: id,
    }

    impl TestWindow {
        fn open(name: &'static str, focus: bool, cx: &mut AsyncApp) -> Result<Self> {
            // The windows overlap, as only then does it matter which one is in front.
            let bounds = Bounds::new(point(px(120.), px(120.)), size(px(480.), px(320.)));
            let handle: AnyWindowHandle = cx
                .update(|cx| {
                    cx.open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            focus,
                            ..Default::default()
                        },
                        |_, cx| cx.new(|_| Contents),
                    )
                })?
                .into();
            let native = handle.update(cx, |_, window, _| -> Result<id> {
                let window_handle = HasWindowHandle::window_handle(window)
                    .map_err(|error| anyhow!("{name} has no native handle: {error}"))?;
                match window_handle.as_raw() {
                    RawWindowHandle::AppKit(handle) => {
                        let view = handle.ns_view.as_ptr() as id;
                        // SAFETY: the view belongs to the window that is being updated.
                        Ok(unsafe { msg_send![view, window] })
                    }
                    other => bail!("expected an AppKit window, got {other:?}"),
                }
            })??;
            ensure!(!native.is_null(), "{name} has no NSWindow");
            Ok(Self {
                name,
                handle,
                native,
            })
        }

        fn is_miniaturized(&self) -> bool {
            // SAFETY: the windows stay open until the process exits.
            let is_miniaturized: BOOL = unsafe { msg_send![self.native, isMiniaturized] };
            is_miniaturized == YES
        }

        fn is_visible(&self) -> bool {
            // SAFETY: the windows stay open until the process exits, or until the last check.
            let is_visible: BOOL = unsafe { msg_send![self.native, isVisible] };
            is_visible == YES
        }

        /// The frame in AppKit's coordinates, as left, bottom, width and height.
        fn frame(&self) -> [f64; 4] {
            // SAFETY: see `is_visible`.
            let frame: NSRect = unsafe { msg_send![self.native, frame] };
            [
                frame.origin.x,
                frame.origin.y,
                frame.size.width,
                frame.size.height,
            ]
        }

        /// Moves the window like the user does.
        fn set_frame(&self, [left, bottom, width, height]: [f64; 4], cx: &mut AsyncApp) {
            let frame = NSRect::new(NSPoint::new(left, bottom), NSSize::new(width, height));
            // AppKit reports the new frame synchronously, so App must not be borrowed.
            let native = self.native;
            cx.foreground_executor()
                .spawn(async move {
                    // SAFETY: see `is_visible`.
                    let _: () = unsafe { msg_send![native, setFrame: frame display: YES] };
                })
                .detach();
        }

        fn take_place_of(&self, other: &Self, cx: &mut AsyncApp) -> Result<()> {
            self.handle.update(cx, |_, window, cx| {
                window.take_place_of(other.handle);
                cx.activate(true);
            })
        }

        /// Checks that the window is shown with `frame` instead of `hidden`.
        async fn assert_replaces(
            &self,
            hidden: &Self,
            frame: [f64; 4],
            has_key_status: bool,
            cx: &mut AsyncApp,
        ) -> Result<()> {
            let is_replaced = || {
                self.is_visible()
                    && !hidden.is_visible()
                    && self.frame() == frame
                    && self.is_in_front()
                    && (!has_key_status || self.is_key())
            };
            let replaced = wait_until(is_replaced, cx).await;
            cx.background_executor().timer(SETTLE_TIME).await;
            ensure!(
                replaced && is_replaced(),
                "{} should be shown at {frame:?} instead of {}: visible {}, the other visible {}, \
                 frame {:?}, in front {}, key {}",
                self.name,
                hidden.name,
                self.is_visible(),
                hidden.is_visible(),
                self.frame(),
                self.is_in_front(),
                self.is_key(),
            );
            let window_stack = cx
                .update(|cx| cx.window_stack())
                .context("macOS reports the window stack")?;
            ensure!(
                window_stack.first() == Some(&self.handle) && window_stack.contains(&hidden.handle),
                "the window stack should start with {} and contain {}",
                self.name,
                hidden.name
            );
            println!(
                "window_activation: {} is shown instead of {}",
                self.name, hidden.name
            );
            Ok(())
        }

        fn is_in_front(&self) -> bool {
            front_window() == self.native
        }

        fn is_key(&self) -> bool {
            // SAFETY: called on the main thread, where the application was created.
            let key_window: id =
                unsafe { msg_send![NSApplication::sharedApplication(nil), keyWindow] };
            key_window == self.native
        }

        /// Raises the window the way Flint does when the user switches windows.
        async fn assert_raises(&self, has_key_status: bool, cx: &mut AsyncApp) -> Result<()> {
            self.handle.update(cx, |_, window, cx| {
                window.activate_window();
                cx.activate(true);
            })?;
            let is_raised = || {
                self.is_in_front() && !self.is_miniaturized() && (!has_key_status || self.is_key())
            };
            let raised = wait_until(is_raised, cx).await;
            cx.background_executor().timer(SETTLE_TIME).await;
            ensure!(
                raised && is_raised(),
                "activating {} should bring it to the front: in front {}, miniaturized {}, key {}",
                self.name,
                self.is_in_front(),
                self.is_miniaturized(),
                self.is_key(),
            );
            let window_stack = cx
                .update(|cx| cx.window_stack())
                .context("macOS reports the window stack")?;
            ensure!(
                window_stack.first() == Some(&self.handle),
                "GPUI should report {} as the front window",
                self.name
            );
            println!("window_activation: {} is in front", self.name);
            Ok(())
        }
    }

    fn front_window() -> id {
        // SAFETY: called on the main thread, where the application was created; the array is
        // only read while it is known to have a first element.
        unsafe {
            let windows: id = msg_send![NSApplication::sharedApplication(nil), orderedWindows];
            let count: NSUInteger = msg_send![windows, count];
            if count == 0 {
                return nil;
            }
            msg_send![windows, objectAtIndex: 0 as NSUInteger]
        }
    }

    fn is_app_active() -> bool {
        // SAFETY: called on the main thread, where the application was created.
        let is_active: BOOL = unsafe { msg_send![NSApplication::sharedApplication(nil), isActive] };
        is_active == YES
    }

    async fn wait_until(condition: impl Fn() -> bool, cx: &mut AsyncApp) -> bool {
        let started_at = Instant::now();
        while !condition() {
            if started_at.elapsed() > STEP_TIMEOUT {
                return false;
            }
            cx.background_executor().timer(POLL_INTERVAL).await;
        }
        true
    }

    async fn check_activation(cx: &mut AsyncApp) -> Result<()> {
        let first = TestWindow::open("the first window", true, cx)?;
        let second = TestWindow::open("the second window", true, cx)?;

        cx.update(|cx| cx.activate(true));
        let has_key_status = wait_until(is_app_active, cx).await;
        if !has_key_status {
            println!(
                "window_activation: SKIPPED the key window checks, because macOS did not let \
                 this process become the active app; the window order is still checked"
            );
        }

        for _ in 0..3 {
            first.assert_raises(has_key_status, cx).await?;
            second.assert_raises(has_key_status, cx).await?;
        }

        first
            .handle
            .update(cx, |_, window, _| window.minimize_window())?;
        if wait_until(|| first.is_miniaturized(), cx).await {
            ensure!(
                !first.is_in_front(),
                "a miniaturized window cannot be in front"
            );
            first.assert_raises(has_key_status, cx).await?;
            second.assert_raises(has_key_status, cx).await?;
        } else {
            println!(
                "window_activation: SKIPPED restoring a miniaturized window, because this macOS \
                 session does not miniaturize windows"
            );
        }

        if has_key_status {
            let background = TestWindow::open("the background window", false, cx)?;
            cx.background_executor().timer(SETTLE_TIME).await;
            ensure!(
                second.is_in_front() && second.is_key(),
                "a window opened without focus should not cover the key window"
            );
            background.assert_raises(has_key_status, cx).await?;
        }
        check_swaps(has_key_status, cx).await
    }

    /// Switches between two windows that share one place on screen.
    async fn check_swaps(has_key_status: bool, cx: &mut AsyncApp) -> Result<()> {
        let editor = TestWindow::open("the editor", true, cx)?;
        let agents = TestWindow::open("the agents window", false, cx)?;
        editor.set_frame([140., 160., 620., 420.], cx);
        cx.background_executor().timer(SETTLE_TIME).await;
        let frame = editor.frame();
        ensure!(agents.frame() != frame, "the windows start apart");

        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        editor.take_place_of(&agents, cx)?;
        editor
            .assert_replaces(&agents, frame, has_key_status, cx)
            .await?;

        // Moved and resized by the user, then switched back by plain activation, like the click
        // on a notification does.
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        agents.set_frame([180., 130., 540., 460.], cx);
        cx.background_executor().timer(SETTLE_TIME).await;
        let frame = agents.frame();
        editor
            .handle
            .update(cx, |_, window, _| window.activate_window())?;
        editor
            .assert_replaces(&agents, frame, has_key_status, cx)
            .await?;

        for round in 0..20 {
            let (shown, hidden) = if round % 2 == 0 {
                (&agents, &editor)
            } else {
                (&editor, &agents)
            };
            shown.take_place_of(hidden, cx)?;
            ensure!(
                editor.is_visible() || agents.is_visible(),
                "one of the windows is always visible"
            );
            // From no pause at all to longer than it takes to hide a window.
            let pause = Duration::from_millis(round * 10);
            cx.background_executor().timer(pause).await;
        }
        editor
            .assert_replaces(&agents, frame, has_key_status, cx)
            .await?;

        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.remove_window())?;
        let has_returned = || {
            editor.is_visible() && editor.frame() == frame && (!has_key_status || editor.is_key())
        };
        ensure!(
            wait_until(has_returned, cx).await,
            "closing the agents window should bring the editor back at {frame:?}: visible {}, \
             frame {:?}, key {}",
            editor.is_visible(),
            editor.frame(),
            editor.is_key(),
        );
        println!("window_activation: the editor is back after the agents window closed");
        Ok(())
    }
}
