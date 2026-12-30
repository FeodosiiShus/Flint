//! Activates real AppKit windows and reads back from AppKit which one is in front. The test
//! platform can only prove that Flint asks for the right window.
//!
//! AppKit needs the main thread and one application per process, so this binary has no libtest
//! harness. It speaks the part of libtest's command line that nextest and `cargo test` use, and
//! runs every test in a process of its own.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(target_os = "macos")]
    return macos::run();
    #[cfg(not(target_os = "macos"))]
    ExitCode::SUCCESS
}

#[cfg(target_os = "macos")]
mod macos {
    use anyhow::{Context as _, Result, anyhow, bail, ensure};
    use cocoa::{
        appkit::NSApplication,
        base::{BOOL, NO, YES, id, nil},
        foundation::{NSPoint, NSRect, NSSize, NSUInteger},
    };
    use core_foundation::{
        base::{CFRelease, CFTypeRef},
        dictionary::CFDictionaryRef,
    };
    use futures::{FutureExt as _, future::LocalBoxFuture};
    use gpui::{
        AnyWindowHandle, AppContext as _, Application, AsyncApp, Bounds, Context, IntoElement,
        Render, Styled as _, Window, WindowBounds, WindowOptions, div, point, px, size,
    };
    use objc::{class, msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        cell::{Cell, RefCell},
        env,
        process::{self, Command, ExitCode},
        rc::Rc,
        thread,
        time::{Duration, Instant},
    };

    /// Shorter than nextest's patience, so that a hanging test says where it hangs.
    const TEST_TIMEOUT: Duration = Duration::from_secs(50);
    const STEP_TIMEOUT: Duration = Duration::from_secs(10);
    const POLL_INTERVAL: Duration = Duration::from_millis(50);
    const FRAME_POLL_INTERVAL: Duration = Duration::from_millis(2);
    /// How long a window has to stay in front, so that a late reordering is noticed.
    const SETTLE_TIME: Duration = Duration::from_millis(300);
    const FULLSCREEN_ANIMATION: Duration = Duration::from_millis(1500);
    const FULLSCREEN_STYLE: NSUInteger = 1 << 14;
    const CAN_JOIN_ALL_SPACES: NSUInteger = 1 << 0;
    const MOVE_TO_ACTIVE_SPACE: NSUInteger = 1 << 1;
    const GITHUB_ACTIONS_VARIABLE: &str = "GITHUB_ACTIONS";

    struct Test {
        name: &'static str,
        run: for<'a> fn(&'a mut AsyncApp) -> LocalBoxFuture<'a, Result<()>>,
    }

    const TESTS: &[Test] = &[
        Test {
            name: "activating_a_window_brings_it_to_the_front",
            run: |cx| activating_a_window_brings_it_to_the_front(cx).boxed_local(),
        },
        Test {
            name: "activating_a_miniaturized_window_restores_it",
            run: |cx| activating_a_miniaturized_window_restores_it(cx).boxed_local(),
        },
        Test {
            name: "a_window_opened_without_focus_stays_behind",
            run: |cx| a_window_opened_without_focus_stays_behind(cx).boxed_local(),
        },
        Test {
            name: "windows_switch_in_one_place",
            run: |cx| windows_switch_in_one_place(cx).boxed_local(),
        },
        Test {
            name: "a_window_appears_as_an_active_one",
            run: |cx| a_window_appears_as_an_active_one(cx).boxed_local(),
        },
        Test {
            name: "switching_quickly_ends_with_one_window",
            run: |cx| switching_quickly_ends_with_one_window(cx).boxed_local(),
        },
        Test {
            name: "a_larger_minimum_size_keeps_the_top_left_corner",
            run: |cx| a_larger_minimum_size_keeps_the_top_left_corner(cx).boxed_local(),
        },
        Test {
            name: "simple_full_screen_moves_along",
            run: |cx| simple_full_screen_moves_along(cx).boxed_local(),
        },
        Test {
            name: "native_full_screen_shows_both_windows_in_one_space",
            run: |cx| native_full_screen_shows_both_windows_in_one_space(cx).boxed_local(),
        },
        Test {
            name: "agents_entered_full_screen_first_swaps_with_hidden_editor_in_same_space",
            run: |cx| {
                agents_entered_full_screen_first_swaps_with_hidden_editor_in_same_space(cx)
                    .boxed_local()
            },
        },
        Test {
            name: "a_windowed_editor_taken_over_from_full_screen_agents_stays_on_the_desktop",
            run: |cx| {
                a_windowed_editor_taken_over_from_full_screen_agents_stays_on_the_desktop(cx)
                    .boxed_local()
            },
        },
        Test {
            name: "returning_to_a_full_screen_editor_hides_agents_with_the_first_frame",
            run: |cx| {
                returning_to_a_full_screen_editor_hides_agents_with_the_first_frame(cx)
                    .boxed_local()
            },
        },
        Test {
            name: "a_switch_during_the_full_screen_animation_waits_for_its_end",
            run: |cx| a_switch_during_the_full_screen_animation_waits_for_its_end(cx).boxed_local(),
        },
        Test {
            name: "closing_a_window_in_a_shared_full_screen_space_shows_the_other",
            run: |cx| {
                closing_a_window_in_a_shared_full_screen_space_shows_the_other(cx).boxed_local()
            },
        },
        Test {
            name: "a_window_with_a_sheet_is_hidden_once_the_sheet_ends",
            run: |cx| a_window_with_a_sheet_is_hidden_once_the_sheet_ends(cx).boxed_local(),
        },
        Test {
            name: "removing_a_window_brings_the_hidden_one_back",
            run: |cx| removing_a_window_brings_the_hidden_one_back(cx).boxed_local(),
        },
        Test {
            name: "the_close_button_never_leaves_the_place_empty",
            run: |cx| the_close_button_never_leaves_the_place_empty(cx).boxed_local(),
        },
    ];

    #[derive(Default)]
    struct Arguments {
        list: bool,
        only_ignored: bool,
        include_ignored: bool,
        exact: bool,
        filters: Vec<String>,
        skipped: Vec<String>,
    }

    impl Arguments {
        fn parse(mut arguments: impl Iterator<Item = String>) -> Self {
            let mut parsed = Self::default();
            while let Some(argument) = arguments.next() {
                match argument.as_str() {
                    "--list" => parsed.list = true,
                    "--ignored" => parsed.only_ignored = true,
                    "--include-ignored" => parsed.include_ignored = true,
                    "--exact" => parsed.exact = true,
                    "--skip" => parsed.skipped.extend(arguments.next()),
                    "--format" | "--test-threads" | "--color" | "--logfile" | "-Z" => {
                        arguments.next();
                    }
                    option if option.starts_with('-') => {}
                    _ => parsed.filters.push(argument),
                }
            }
            parsed
        }

        fn selects(&self, name: &str) -> bool {
            let matches = |filter: &String| {
                if self.exact {
                    name == filter
                } else {
                    name.contains(filter.as_str())
                }
            };
            (self.filters.is_empty() || self.filters.iter().any(matches))
                && !self.skipped.iter().any(matches)
        }
    }

    fn would_disturb_a_person() -> bool {
        env::var_os(GITHUB_ACTIONS_VARIABLE).is_none()
    }

    pub fn run() -> ExitCode {
        let arguments = Arguments::parse(env::args().skip(1));
        let are_ignored = would_disturb_a_person();
        let tests = TESTS
            .iter()
            .filter(|test| arguments.selects(test.name))
            .filter(|_| are_ignored || !arguments.only_ignored)
            .collect::<Vec<_>>();
        if arguments.list {
            for test in tests {
                println!("{}: test", test.name);
            }
            return ExitCode::SUCCESS;
        }
        if are_ignored && !arguments.only_ignored && !arguments.include_ignored {
            println!(
                "ignored {} tests, because they open windows and take the focus; add --ignored to \
                 run them",
                tests.len()
            );
            return ExitCode::SUCCESS;
        }
        match tests.as_slice() {
            [test] => run_in_this_process(test),
            tests => run_in_own_processes(tests),
        }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "nothing else runs in this process while it waits for a test"
    )]
    fn run_in_own_processes(tests: &[&Test]) -> ExitCode {
        let mut exit_code = ExitCode::SUCCESS;
        for test in tests {
            let status = env::current_exe().and_then(|binary| {
                Command::new(binary)
                    .args(["--exact", test.name, "--include-ignored"])
                    .status()
            });
            match status {
                Ok(status) if status.success() => {}
                Ok(status) => {
                    eprintln!("{}: {status}", test.name);
                    exit_code = ExitCode::FAILURE;
                }
                Err(error) => {
                    eprintln!("{}: could not start the test: {error}", test.name);
                    exit_code = ExitCode::FAILURE;
                }
            }
        }
        exit_code
    }

    fn run_in_this_process(test: &'static Test) -> ExitCode {
        let name = test.name;
        // Started first, as connecting to the window server can hang as well.
        thread::spawn(move || {
            thread::sleep(TEST_TIMEOUT);
            eprintln!("{name}: timed out after {TEST_TIMEOUT:?}");
            process::exit(1);
        });
        if !has_user_interface_session() {
            eprintln!(
                "{name}: FAILED: there is no logged-in user interface session, so AppKit cannot \
                 show windows. Run the tests from a session of a user who is logged in."
            );
            return ExitCode::FAILURE;
        }
        let run = test.run;
        Application::with_platform(Rc::new(gpui_macos::MacPlatform::new(false))).run(move |cx| {
            cx.spawn(async move |cx| match run(cx).await {
                Ok(()) => {
                    println!("{name}: ok");
                    process::exit(0);
                }
                Err(error) => {
                    eprintln!("{name}: FAILED: {error:#}");
                    process::exit(1);
                }
            })
            .detach();
        });
        eprintln!("{name}: the event loop ended before the test did");
        ExitCode::FAILURE
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
    }

    fn has_user_interface_session() -> bool {
        // SAFETY: the function takes no arguments and returns null or a dictionary that is ours to
        // release.
        unsafe {
            let session = CGSessionCopyCurrentDictionary();
            if session.is_null() {
                return false;
            }
            CFRelease(session as CFTypeRef);
        }
        true
    }

    thread_local! {
        /// The windows in the order they were drawn, and whether they were active then.
        static DRAWN: RefCell<Vec<(AnyWindowHandle, bool)>> = RefCell::default();
        static DRAWN_AT: RefCell<Vec<Instant>> = RefCell::default();
    }

    fn first_drawn_at(window: AnyWindowHandle) -> Option<Instant> {
        DRAWN.with_borrow(|drawn| {
            DRAWN_AT.with_borrow(|drawn_at| {
                drawn
                    .iter()
                    .zip(drawn_at.iter())
                    .find(|((drawn_window, _), _)| *drawn_window == window)
                    .map(|(_, instant)| *instant)
            })
        })
    }

    struct Contents;

    impl Render for Contents {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            DRAWN.with_borrow_mut(|drawn| {
                drawn.push((Window::window_handle(window), window.is_window_active()));
            });
            DRAWN_AT.with_borrow_mut(|drawn_at| drawn_at.push(Instant::now()));
            div().size_full().bg(gpui::white())
        }
    }

    #[derive(Clone, Copy)]
    struct TestWindow {
        name: &'static str,
        handle: AnyWindowHandle,
        native: id,
    }

    impl TestWindow {
        fn open(name: &'static str, focus: bool, cx: &mut AsyncApp) -> Result<Self> {
            Self::open_with(
                name,
                WindowOptions {
                    focus,
                    ..Default::default()
                },
                cx,
            )
        }

        fn open_with(
            name: &'static str,
            options: WindowOptions,
            cx: &mut AsyncApp,
        ) -> Result<Self> {
            // The windows overlap, as only then does it matter which one is in front.
            let bounds = Bounds::new(point(px(120.), px(120.)), size(px(480.), px(320.)));
            let handle: AnyWindowHandle = cx
                .update(|cx| {
                    cx.open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            ..options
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

        /// Moves the window like the user does. Returns the frame AppKit gave it.
        async fn set_frame(
            &self,
            [left, bottom, width, height]: [f64; 4],
            cx: &mut AsyncApp,
        ) -> [f64; 4] {
            let frame = NSRect::new(NSPoint::new(left, bottom), NSSize::new(width, height));
            // AppKit reports the new frame synchronously, so App must not be borrowed.
            let native = self.native;
            cx.foreground_executor()
                .spawn(async move {
                    // SAFETY: see `is_visible`.
                    let _: () = unsafe { msg_send![native, setFrame: frame display: YES] };
                })
                .await;
            cx.background_executor().timer(SETTLE_TIME).await;
            self.frame()
        }

        fn alpha(&self) -> f64 {
            // SAFETY: see `is_visible`.
            unsafe { msg_send![self.native, alphaValue] }
        }

        fn collection_behavior(&self) -> NSUInteger {
            // SAFETY: see `is_visible`.
            unsafe { msg_send![self.native, collectionBehavior] }
        }

        fn owns_fullscreen_space(&self) -> bool {
            // SAFETY: see `is_visible`.
            let style_mask: NSUInteger = unsafe { msg_send![self.native, styleMask] };
            style_mask & FULLSCREEN_STYLE != 0
        }

        fn is_on_active_space(&self) -> bool {
            // SAFETY: see `is_visible`.
            let is_on_active_space: BOOL = unsafe { msg_send![self.native, isOnActiveSpace] };
            is_on_active_space == YES
        }

        async fn assert_covers(
            &self,
            host: &Self,
            frame: [f64; 4],
            has_key_status: bool,
            cx: &mut AsyncApp,
        ) -> Result<()> {
            let covers = || {
                self.is_visible()
                    && self.frame() == frame
                    && self.is_in_front()
                    && self.is_on_active_space()
                    && host.is_on_active_space()
                    && host.owns_fullscreen_space()
                    && !self.owns_fullscreen_space()
                    && host.alpha() == 0.
                    && (!has_key_status || self.is_key())
            };
            let is_covered = wait_until(covers, cx).await;
            let reports_fullscreen = self
                .handle
                .update(cx, |_, window, _| window.is_fullscreen())?;
            ensure!(
                is_covered && reports_fullscreen,
                "{} should cover {} at {frame:?} in the same Space: visible {}, frame {:?}, in \
                 front {}, on the active Space {} and {}, own Space {}, alpha of the other {}, \
                 key {}, reports full screen {reports_fullscreen}",
                self.name,
                host.name,
                self.is_visible(),
                self.frame(),
                self.is_in_front(),
                self.is_on_active_space(),
                host.is_on_active_space(),
                self.owns_fullscreen_space(),
                host.alpha(),
                self.is_key(),
            );
            Ok(())
        }

        /// Whether the window server asks the window for frames.
        async fn draws_frames(&self, cx: &mut AsyncApp) -> Result<bool> {
            let was_drawn = Rc::new(Cell::new(false));
            self.handle.update(cx, |_, window, _| {
                let was_drawn = was_drawn.clone();
                window.on_next_frame(move |_, _| was_drawn.set(true));
                window.refresh();
            })?;
            Ok(wait_until(|| was_drawn.get(), cx).await)
        }

        fn take_place_of(&self, other: &Self, cx: &mut AsyncApp) -> Result<()> {
            self.handle.update(cx, |_, window, cx| {
                window.take_place_of(other.handle);
                cx.activate(true);
            })
        }

        fn take_over_from(&self, other: &Self, cx: &mut AsyncApp) -> Result<()> {
            self.handle.update(cx, |_, window, cx| {
                window.take_over_from(other.handle);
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

    /// Makes this process the active app. Without that, macOS still orders the windows, but none
    /// of them becomes the key window.
    async fn activate_app(cx: &mut AsyncApp) -> bool {
        cx.update(|cx| cx.activate(true));
        let has_key_status = wait_until(is_app_active, cx).await;
        if !has_key_status {
            println!(
                "SKIPPED the key window checks, because macOS did not let this process become the \
                 active app; the window order is still checked"
            );
        }
        has_key_status
    }

    async fn activating_a_window_brings_it_to_the_front(cx: &mut AsyncApp) -> Result<()> {
        let first = TestWindow::open("the first window", true, cx)?;
        let second = TestWindow::open("the second window", true, cx)?;
        let has_key_status = activate_app(cx).await;
        for _ in 0..3 {
            first.assert_raises(has_key_status, cx).await?;
            second.assert_raises(has_key_status, cx).await?;
        }
        Ok(())
    }

    async fn activating_a_miniaturized_window_restores_it(cx: &mut AsyncApp) -> Result<()> {
        let first = TestWindow::open("the first window", true, cx)?;
        let second = TestWindow::open("the second window", true, cx)?;
        let has_key_status = activate_app(cx).await;
        first
            .handle
            .update(cx, |_, window, _| window.minimize_window())?;
        if !wait_until(|| first.is_miniaturized(), cx).await {
            println!("SKIPPED, because this macOS session does not miniaturize windows");
            return Ok(());
        }
        ensure!(
            !first.is_in_front(),
            "a miniaturized window cannot be in front"
        );
        first.assert_raises(has_key_status, cx).await?;
        second.assert_raises(has_key_status, cx).await
    }

    async fn a_window_opened_without_focus_stays_behind(cx: &mut AsyncApp) -> Result<()> {
        let front = TestWindow::open("the front window", true, cx)?;
        let has_key_status = activate_app(cx).await;
        if !has_key_status {
            // AppKit only orders a window behind the main window, which an inactive app lacks.
            return Ok(());
        }
        front.assert_raises(has_key_status, cx).await?;
        let background = TestWindow::open("the background window", false, cx)?;
        cx.background_executor().timer(SETTLE_TIME).await;
        ensure!(
            front.is_in_front() && front.is_key(),
            "a window opened without focus should not cover the key window"
        );
        background.assert_raises(has_key_status, cx).await
    }

    struct Pair {
        editor: TestWindow,
        agents: TestWindow,
        /// The frame both windows switch in.
        frame: [f64; 4],
        has_key_status: bool,
    }

    /// Opens two windows and hides the editor in the place of the agents window.
    async fn open_pair(options: WindowOptions, cx: &mut AsyncApp) -> Result<Pair> {
        let editor = TestWindow::open("the editor", true, cx)?;
        let has_key_status = activate_app(cx).await;
        let agents = TestWindow::open_with(
            "the agents window",
            WindowOptions {
                focus: false,
                show: false,
                ..options
            },
            cx,
        )?;
        let frame = editor.set_frame([140., 160., 620., 420.], cx).await;
        ensure!(agents.frame() != frame, "the windows start apart");
        Ok(Pair {
            editor,
            agents,
            frame,
            has_key_status,
        })
    }

    async fn windows_switch_in_one_place(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;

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
        let frame = agents.set_frame([180., 130., 540., 460.], cx).await;
        editor
            .handle
            .update(cx, |_, window, _| window.activate_window())?;
        editor
            .assert_replaces(&agents, frame, has_key_status, cx)
            .await
    }

    async fn a_window_appears_as_an_active_one(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        if !has_key_status {
            println!("SKIPPED, because this session gives no window the keyboard");
            return Ok(());
        }
        for (shown, hidden) in [(&agents, &editor), (&editor, &agents), (&agents, &editor)] {
            DRAWN.with_borrow_mut(Vec::clear);
            shown.take_place_of(hidden, cx)?;
            shown
                .assert_replaces(hidden, frame, has_key_status, cx)
                .await?;
            let drawn = DRAWN.with_borrow(|drawn| {
                drawn
                    .iter()
                    .filter(|(window, _)| *window == shown.handle)
                    .map(|(_, is_active)| *is_active)
                    .collect::<Vec<_>>()
            });
            ensure!(
                drawn.first() == Some(&true) && !drawn.contains(&false),
                "{} should look active in every frame: {drawn:?}",
                shown.name
            );
            let (is_shown_active, is_hidden_active) = (
                shown
                    .handle
                    .update(cx, |_, window, _| window.is_window_active())?,
                hidden
                    .handle
                    .update(cx, |_, window, _| window.is_window_active())?,
            );
            ensure!(
                is_shown_active && !is_hidden_active,
                "only the shown window is active in the end"
            );
        }
        Ok(())
    }

    async fn switching_quickly_ends_with_one_window(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        let has_frames = editor.draws_frames(cx).await?;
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
        if has_frames {
            ensure!(
                editor.draws_frames(cx).await?,
                "the editor should draw again after it was hidden"
            );
        } else {
            println!("SKIPPED the frame check, because the display of this session is off");
        }
        Ok(())
    }

    async fn a_larger_minimum_size_keeps_the_top_left_corner(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame: [left, bottom, _, height],
            has_key_status,
        } = open_pair(
            WindowOptions {
                window_min_size: Some(size(px(700.), px(440.))),
                ..Default::default()
            },
            cx,
        )
        .await?;
        agents.take_place_of(&editor, cx)?;
        ensure!(
            wait_until(|| agents.is_visible() && !editor.is_visible(), cx).await,
            "the agents window should replace the editor"
        );
        let [agents_left, agents_bottom, agents_width, agents_height] = agents.frame();
        ensure!(
            agents_left == left
                && agents_bottom + agents_height == bottom + height
                && agents_width == 700.
                && agents_height >= 440.,
            "the agents window should keep the corner of the editor and its own minimum size, but \
             has the frame {:?}",
            agents.frame()
        );
        ensure!(!has_key_status || agents.is_key(), "it should be key");
        Ok(())
    }

    async fn simple_full_screen_moves_along(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        editor
            .handle
            .update(cx, |_, window, _| window.toggle_simple_fullscreen())?;
        ensure!(
            wait_until(|| editor.frame() != frame, cx).await,
            "the editor should fill the screen"
        );
        cx.background_executor().timer(SETTLE_TIME).await;
        let screen_frame = editor.frame();

        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, screen_frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.toggle_simple_fullscreen())?;
        ensure!(
            wait_until(|| agents.frame() == frame, cx).await,
            "leaving full screen should bring the editor's old frame {frame:?}, not {:?}",
            agents.frame()
        );
        editor.take_place_of(&agents, cx)?;
        editor
            .assert_replaces(&agents, frame, has_key_status, cx)
            .await
    }

    async fn native_full_screen_shows_both_windows_in_one_space(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        editor
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        if !wait_until(|| editor.owns_fullscreen_space(), cx).await {
            println!("SKIPPED, because this macOS session has no native full screen");
            return Ok(());
        }
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        let screen_frame = editor.frame();

        for _ in 0..2 {
            agents.take_place_of(&editor, cx)?;
            agents
                .assert_covers(&editor, screen_frame, has_key_status, cx)
                .await?;
            editor.take_place_of(&agents, cx)?;
            ensure!(
                wait_until(
                    || editor.alpha() == 1.
                        && editor.is_in_front()
                        && !agents.is_visible()
                        && (!has_key_status || editor.is_key()),
                    cx
                )
                .await,
                "the editor should be back: alpha {}, in front {}, the agents window visible {}, \
                 key {}",
                editor.alpha(),
                editor.is_in_front(),
                agents.is_visible(),
                editor.is_key(),
            );
        }

        agents.take_place_of(&editor, cx)?;
        agents
            .assert_covers(&editor, screen_frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        ensure!(
            wait_until(|| !editor.owns_fullscreen_space(), cx).await,
            "leaving full screen from the agents window should end the shared Space"
        );
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        editor.take_place_of(&agents, cx)?;
        editor
            .assert_replaces(&agents, frame, has_key_status, cx)
            .await
    }

    async fn agents_entered_full_screen_first_swaps_with_hidden_editor_in_same_space(
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        if !wait_until(|| agents.owns_fullscreen_space(), cx).await {
            println!("SKIPPED, because this macOS session has no native full screen");
            return Ok(());
        }
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        let screen_frame = agents.frame();

        DRAWN.with_borrow_mut(Vec::clear);
        editor.take_place_of(&agents, cx)?;
        editor
            .assert_covers(&agents, screen_frame, has_key_status, cx)
            .await?;
        ensure!(
            editor.collection_behavior() & (CAN_JOIN_ALL_SPACES | MOVE_TO_ACTIVE_SPACE) == 0,
            "the covering editor should keep no foreign collection behaviour once ordered \
             in: collectionBehavior {:#x}",
            editor.collection_behavior(),
        );
        let drawn = DRAWN.with_borrow(|drawn| {
            drawn
                .iter()
                .filter(|(window, _)| *window == editor.handle)
                .map(|(_, is_active)| *is_active)
                .collect::<Vec<_>>()
        });
        ensure!(
            drawn.first() == Some(&true) && !drawn.contains(&false),
            "the covering editor should look active in every frame: {drawn:?}"
        );

        agents.take_place_of(&editor, cx)?;
        ensure!(
            wait_until(
                || agents.alpha() == 1.
                    && agents.owns_fullscreen_space()
                    && agents.is_in_front()
                    && agents.is_on_active_space()
                    && !editor.is_visible()
                    && (!has_key_status || agents.is_key()),
                cx
            )
            .await,
            "the agents window should be back in its full screen Space: alpha {}, front {}, on \
             the active Space {}, the editor visible {}, key {}",
            agents.alpha(),
            agents.is_in_front(),
            agents.is_on_active_space(),
            editor.is_visible(),
            agents.is_key(),
        );

        editor.take_place_of(&agents, cx)?;
        editor
            .assert_covers(&agents, screen_frame, has_key_status, cx)
            .await?;

        agents.take_place_of(&editor, cx)?;
        ensure!(
            wait_until(
                || agents.alpha() == 1.
                    && agents.owns_fullscreen_space()
                    && agents.is_in_front()
                    && agents.is_on_active_space()
                    && !editor.is_visible()
                    && (!has_key_status || agents.is_key()),
                cx
            )
            .await,
            "the agents window should be back in its full screen Space: alpha {}, front {}, on \
             the active Space {}, the editor visible {}, key {}",
            agents.alpha(),
            agents.is_in_front(),
            agents.is_on_active_space(),
            editor.is_visible(),
            agents.is_key(),
        );

        editor.take_place_of(&agents, cx)?;
        editor
            .assert_covers(&agents, screen_frame, has_key_status, cx)
            .await?;
        editor
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        ensure!(
            wait_until(|| !agents.owns_fullscreen_space(), cx).await,
            "leaving full screen from the editor should end the shared Space"
        );
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        editor
            .assert_replaces(&agents, frame, has_key_status, cx)
            .await?;
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;

        agents
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        ensure!(
            wait_until(|| agents.owns_fullscreen_space(), cx).await,
            "the agents window should enter full screen again"
        );
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        let agents_screen_frame = agents.frame();
        editor.take_place_of(&agents, cx)?;
        editor
            .assert_covers(&agents, agents_screen_frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.remove_window())?;
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        ensure!(
            wait_until(
                || editor.is_visible()
                    && editor.frame() == frame
                    && editor.is_on_active_space()
                    && (!has_key_status || editor.is_key()),
                cx
            )
            .await,
            "closing the agents host should bring the editor back at {frame:?}: visible {}, \
             frame {:?}, on the active Space {}, key {}",
            editor.is_visible(),
            editor.frame(),
            editor.is_on_active_space(),
            editor.is_key(),
        );
        let editor_is_fullscreen = editor
            .handle
            .update(cx, |_, window, _| window.is_fullscreen())?;
        ensure!(
            !editor_is_fullscreen,
            "the editor should be windowed once its full-screen host closed"
        );
        Ok(())
    }

    async fn a_windowed_editor_taken_over_from_full_screen_agents_stays_on_the_desktop(
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        if !wait_until(|| agents.owns_fullscreen_space(), cx).await {
            println!("SKIPPED, because this macOS session has no native full screen");
            return Ok(());
        }
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        let native_editor = editor.native;
        cx.foreground_executor()
            .spawn(async move {
                let _: () = unsafe { msg_send![native_editor, orderFront: nil] };
            })
            .await;
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        ensure!(
            editor.is_visible() && editor.frame() == frame,
            "the editor should be shown windowed on the desktop before taking over: visible {}, \
             frame {:?}",
            editor.is_visible(),
            editor.frame(),
        );
        editor.take_over_from(&agents, cx)?;
        ensure!(
            wait_until(
                || editor.is_visible()
                    && editor.frame() == frame
                    && editor.is_on_active_space()
                    && !agents.is_on_active_space()
                    && (!has_key_status || editor.is_key()),
                cx
            )
            .await,
            "the editor should stay windowed on the desktop: visible {}, frame {:?}, editor on \
             the active Space {}, agents on the active Space {}, key {}",
            editor.is_visible(),
            editor.frame(),
            editor.is_on_active_space(),
            agents.is_on_active_space(),
            editor.is_key(),
        );
        let editor_is_fullscreen = editor
            .handle
            .update(cx, |_, window, _| window.is_fullscreen())?;
        ensure!(
            !editor_is_fullscreen,
            "the editor should not become full screen by taking over from the agents window"
        );
        Ok(())
    }

    async fn returning_to_a_full_screen_editor_hides_agents_with_the_first_frame(
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame: _,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        editor
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        if !wait_until(|| editor.owns_fullscreen_space(), cx).await {
            println!("SKIPPED, because this macOS session has no native full screen");
            return Ok(());
        }
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        let screen_frame = editor.frame();
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_covers(&editor, screen_frame, has_key_status, cx)
            .await?;

        DRAWN.with_borrow_mut(Vec::clear);
        DRAWN_AT.with_borrow_mut(Vec::clear);
        let dispatched_at = Instant::now();
        editor.take_over_from(&agents, cx)?;
        let mut first_frame_at = None;
        while agents.is_visible() && dispatched_at.elapsed() <= STEP_TIMEOUT {
            if first_frame_at.is_none() {
                first_frame_at = first_drawn_at(editor.handle);
            }
            cx.background_executor().timer(FRAME_POLL_INTERVAL).await;
        }
        if first_frame_at.is_none() {
            first_frame_at = first_drawn_at(editor.handle);
        }
        let hidden_at = Instant::now();
        let shown_for = hidden_at.duration_since(first_frame_at.unwrap_or(dispatched_at));
        ensure!(
            !agents.is_visible() && shown_for < Duration::from_millis(100),
            "the agents window should leave with the editor's first frame, but it was hidden \
             {shown_for:?} after it: visible {}, editor alpha {}, in front {}, key {}",
            agents.is_visible(),
            editor.alpha(),
            editor.is_in_front(),
            editor.is_key(),
        );
        ensure!(
            wait_until(
                || editor.alpha() == 1.
                    && editor.is_in_front()
                    && (!has_key_status || editor.is_key()),
                cx
            )
            .await,
            "the editor should be shown in full screen: alpha {}, in front {}, key {}",
            editor.alpha(),
            editor.is_in_front(),
            editor.is_key(),
        );
        Ok(())
    }

    async fn a_switch_during_the_full_screen_animation_waits_for_its_end(
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let Pair {
            editor,
            agents,
            has_key_status,
            ..
        } = open_pair(WindowOptions::default(), cx).await?;
        editor
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        if !wait_until(|| editor.owns_fullscreen_space(), cx).await {
            println!("SKIPPED, because this macOS session has no native full screen");
            return Ok(());
        }
        agents.take_place_of(&editor, cx)?;
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        agents
            .assert_covers(&editor, editor.frame(), has_key_status, cx)
            .await
    }

    async fn closing_a_window_in_a_shared_full_screen_space_shows_the_other(
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        let second_agents = TestWindow::open_with(
            "the second agents window",
            WindowOptions {
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
        )?;
        editor
            .handle
            .update(cx, |_, window, _| window.toggle_fullscreen())?;
        if !wait_until(|| editor.owns_fullscreen_space(), cx).await {
            println!("SKIPPED, because this macOS session has no native full screen");
            return Ok(());
        }
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        let screen_frame = editor.frame();

        agents.take_place_of(&editor, cx)?;
        agents
            .assert_covers(&editor, screen_frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.remove_window())?;
        ensure!(
            wait_until(
                || editor.alpha() == 1.
                    && editor.owns_fullscreen_space()
                    && (!has_key_status || editor.is_key()),
                cx
            )
            .await,
            "closing the window in front should show the editor in full screen again: alpha {}, \
             key {}",
            editor.alpha(),
            editor.is_key(),
        );

        second_agents.take_place_of(&editor, cx)?;
        second_agents
            .assert_covers(&editor, screen_frame, has_key_status, cx)
            .await?;
        editor
            .handle
            .update(cx, |_, window, _| window.remove_window())?;
        cx.background_executor().timer(FULLSCREEN_ANIMATION).await;
        ensure!(
            wait_until(
                || second_agents.is_visible()
                    && second_agents.frame() == frame
                    && second_agents.is_on_active_space()
                    && (!has_key_status || second_agents.is_key()),
                cx
            )
            .await,
            "closing the editor should leave the agents window at {frame:?}: visible {}, frame \
             {:?}, on the active Space {}, key {}",
            second_agents.is_visible(),
            second_agents.frame(),
            second_agents.is_on_active_space(),
            second_agents.is_key(),
        );
        Ok(())
    }

    async fn a_window_with_a_sheet_is_hidden_once_the_sheet_ends(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        let native_editor = editor.native;
        let sheet = cx
            .foreground_executor()
            .spawn(async move {
                let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(200., 100.));
                // SAFETY: a titled, buffered window that nothing releases before the process
                // exits; the editor stays open as well.
                unsafe {
                    let sheet: id = msg_send![class!(NSWindow), alloc];
                    let sheet: id = msg_send![
                        sheet,
                        initWithContentRect: frame
                        styleMask: 1 as NSUInteger
                        backing: 2 as NSUInteger
                        defer: NO
                    ];
                    let _: () = msg_send![native_editor, beginSheet: sheet completionHandler: nil];
                    sheet
                }
            })
            .await;
        cx.background_executor().timer(SETTLE_TIME).await;

        agents.take_place_of(&editor, cx)?;
        ensure!(
            wait_until(|| agents.is_in_front(), cx).await,
            "the agents window should cover the editor"
        );
        cx.background_executor().timer(SETTLE_TIME).await;
        ensure!(
            editor.is_visible() && agents.frame() == frame,
            "the editor should stay as long as it asks something"
        );
        cx.foreground_executor()
            .spawn(async move {
                // SAFETY: the sheet is attached to the editor, see above.
                let _: () = unsafe { msg_send![native_editor, endSheet: sheet] };
            })
            .await;
        ensure!(
            wait_until(|| !editor.is_visible(), cx).await,
            "the editor should be hidden after the sheet has ended"
        );
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await
    }

    async fn assert_returned(
        editor: &TestWindow,
        frame: [f64; 4],
        has_key_status: bool,
        cx: &mut AsyncApp,
    ) -> Result<()> {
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
        Ok(())
    }

    async fn removing_a_window_brings_the_hidden_one_back(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        agents
            .handle
            .update(cx, |_, window, _| window.remove_window())?;
        assert_returned(&editor, frame, has_key_status, cx).await
    }

    async fn the_close_button_never_leaves_the_place_empty(cx: &mut AsyncApp) -> Result<()> {
        let Pair {
            editor,
            agents,
            frame,
            has_key_status,
        } = open_pair(WindowOptions::default(), cx).await?;
        agents.take_place_of(&editor, cx)?;
        agents
            .assert_replaces(&editor, frame, has_key_status, cx)
            .await?;
        let native_agents = agents.native;
        let is_editor_visible = cx
            .foreground_executor()
            .spawn(async move {
                // SAFETY: the agents window is open until this closes it.
                let _: () = unsafe { msg_send![native_agents, performClose: nil] };
                editor.is_visible()
            })
            .await;
        ensure!(
            is_editor_visible,
            "the editor should be there as soon as the agents window is gone"
        );
        assert_returned(&editor, frame, has_key_status, cx).await
    }
}
