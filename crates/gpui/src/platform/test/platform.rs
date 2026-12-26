#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1120 lines")
)]
#[cfg(any(test, feature = "test-support"))]
use crate::NoopTextSystem;
#[cfg(any(test, feature = "test-support"))]
use crate::PathPromptOptions;
use crate::{
    ActivityGuard, AnyWindowHandle, BackgroundExecutor, ClipboardItem, CursorStyle, DevicePixels,
    DummyKeyboardMapper, ForegroundExecutor, Keymap, OwnedMenu, Platform, PlatformDisplay,
    PlatformHeadlessRenderer, PlatformKeyboardLayout, PlatformKeyboardMapper, PlatformTextSystem,
    PromptButton, ScreenCaptureFrame, ScreenCaptureSource, ScreenCaptureStream, SharedString,
    SourceMetadata, SystemNotification, SystemNotificationResponse, Task, TestDisplay, TestWindow,
    TestWindowState, ThermalState, WindowAppearance, WindowParams, WindowPlaces, WindowSwap,
    WindowSwapId, WindowVisibility, size,
};
use anyhow::Result;
#[cfg(any(test, feature = "test-support"))]
use collections::VecDeque;
use futures::channel::oneshot;
use parking_lot::Mutex;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// TestPlatform implements the Platform trait for use in tests.
pub(crate) struct TestPlatform {
    background_executor: BackgroundExecutor,
    foreground_executor: ForegroundExecutor,

    pub(crate) active_window: RefCell<Option<TestWindow>>,
    /// The normal windows on screen, front to back. Weak so that a closed window's callbacks
    /// are released with it.
    window_stack: RefCell<Vec<Weak<Mutex<TestWindowState>>>>,
    /// Every window, also the ones that are not on screen.
    windows: RefCell<Vec<Weak<Mutex<TestWindowState>>>>,
    window_places: RefCell<WindowPlaces>,
    cannot_take_places: Cell<bool>,
    #[cfg(any(test, feature = "test-support"))]
    activations: RefCell<Vec<TestActivation>>,
    active_display: Rc<dyn PlatformDisplay>,
    active_cursor: Mutex<CursorStyle>,
    current_clipboard_item: Mutex<Option<ClipboardItem>>,
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    current_primary_item: Mutex<Option<ClipboardItem>>,
    #[cfg(target_os = "macos")]
    current_find_pasteboard_item: Mutex<Option<ClipboardItem>>,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) prompts: RefCell<TestPrompts>,
    screen_capture_sources: RefCell<Vec<TestScreenCaptureSource>>,
    pub opened_url: RefCell<Option<String>>,
    pub opened_with_system: RefCell<Vec<PathBuf>>,
    pub revealed_paths: RefCell<Vec<PathBuf>>,
    pub(crate) system_notifications: RefCell<TestSystemNotifications>,
    pub text_system: Arc<dyn PlatformTextSystem>,
    pub expect_restart:
        RefCell<Option<oneshot::Sender<(Option<PathBuf>, Vec<std::ffi::OsString>)>>>,
    idle_sleep_prevention_count: Arc<AtomicUsize>,
    idle_sleep_prevention_delay: Cell<Duration>,
    idle_sleep_prevention_fails: Cell<bool>,
    reduce_transparency: Cell<bool>,
    headless_renderer_factory:
        Option<Box<dyn Fn() -> anyhow::Result<Option<Box<dyn PlatformHeadlessRenderer>>>>>,
    weak: Weak<Self>,
    menus: RefCell<Vec<OwnedMenu>>,
}

/// A request to bring something to the front, recorded by the test platform.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestActivation {
    /// [`App::activate`](crate::App::activate) asked for the foreground.
    App,
    /// [`Window::activate_window`](crate::Window::activate_window), or opening the window with
    /// both `show` and `focus`, asked for this window to be in front of the app's other windows.
    Window(AnyWindowHandle),
}

#[derive(Clone, Default)]
/// A fake screen capture source, used for testing.
pub struct TestScreenCaptureSource {}

/// A fake screen capture stream, used for testing.
pub struct TestScreenCaptureStream {}

impl ScreenCaptureSource for TestScreenCaptureSource {
    fn metadata(&self) -> Result<SourceMetadata> {
        Ok(SourceMetadata {
            id: 0,
            is_main: None,
            label: None,
            resolution: size(DevicePixels(1), DevicePixels(1)),
        })
    }

    fn stream(
        &self,
        _foreground_executor: &ForegroundExecutor,
        _frame_callback: Box<dyn Fn(ScreenCaptureFrame) + Send>,
    ) -> oneshot::Receiver<Result<Box<dyn ScreenCaptureStream>>> {
        let (mut tx, rx) = oneshot::channel();
        let stream = TestScreenCaptureStream {};
        tx.send(Ok(Box::new(stream) as Box<dyn ScreenCaptureStream>))
            .ok();
        rx
    }
}

impl ScreenCaptureStream for TestScreenCaptureStream {
    fn metadata(&self) -> Result<SourceMetadata> {
        TestScreenCaptureSource {}.metadata()
    }
}

#[cfg(any(test, feature = "test-support"))]
struct TestPrompt {
    msg: String,
    detail: Option<String>,
    answers: Vec<String>,
    tx: oneshot::Sender<usize>,
}

#[derive(Default)]
pub(crate) struct TestSystemNotifications {
    pub(crate) app_identity: Option<(SharedString, SharedString)>,
    pub(crate) shown: Vec<SystemNotification>,
    pub(crate) delivered: Vec<SystemNotification>,
    pub(crate) dismissed: Vec<SharedString>,
    response_callback: Option<Box<dyn FnMut(SystemNotificationResponse)>>,
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub(crate) struct TestPrompts {
    multiple_choice: VecDeque<TestPrompt>,
    new_path: VecDeque<(PathBuf, oneshot::Sender<Result<Option<PathBuf>>>)>,
    paths: VecDeque<(
        PathPromptOptions,
        oneshot::Sender<Result<Option<Vec<PathBuf>>>>,
    )>,
}

impl TestPlatform {
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(executor: BackgroundExecutor, foreground_executor: ForegroundExecutor) -> Rc<Self> {
        Self::with_platform(
            executor,
            foreground_executor,
            Arc::new(NoopTextSystem),
            None,
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_text_system(
        executor: BackgroundExecutor,
        foreground_executor: ForegroundExecutor,
        text_system: Arc<dyn PlatformTextSystem>,
    ) -> Rc<Self> {
        Self::with_platform(executor, foreground_executor, text_system, None)
    }

    pub fn with_platform(
        executor: BackgroundExecutor,
        foreground_executor: ForegroundExecutor,
        text_system: Arc<dyn PlatformTextSystem>,
        headless_renderer_factory: Option<
            Box<dyn Fn() -> anyhow::Result<Option<Box<dyn PlatformHeadlessRenderer>>>>,
        >,
    ) -> Rc<Self> {
        Rc::new_cyclic(|weak| TestPlatform {
            background_executor: executor,
            foreground_executor,
            #[cfg(any(test, feature = "test-support"))]
            prompts: Default::default(),
            screen_capture_sources: Default::default(),
            active_cursor: Default::default(),
            active_display: Rc::new(TestDisplay::new()),
            active_window: Default::default(),
            window_stack: Default::default(),
            windows: Default::default(),
            window_places: Default::default(),
            cannot_take_places: Cell::new(false),
            #[cfg(any(test, feature = "test-support"))]
            activations: Default::default(),
            expect_restart: Default::default(),
            current_clipboard_item: Mutex::new(None),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            current_primary_item: Mutex::new(None),
            #[cfg(target_os = "macos")]
            current_find_pasteboard_item: Mutex::new(None),
            idle_sleep_prevention_count: Arc::new(AtomicUsize::new(0)),
            idle_sleep_prevention_delay: Cell::new(Duration::ZERO),
            idle_sleep_prevention_fails: Cell::new(false),
            reduce_transparency: Cell::new(false),
            weak: weak.clone(),
            opened_url: Default::default(),
            opened_with_system: Default::default(),
            revealed_paths: Default::default(),
            system_notifications: Default::default(),
            text_system,
            headless_renderer_factory,
            menus: Default::default(),
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn simulate_new_path_selection(
        &self,
        select_path: impl FnOnce(&std::path::Path) -> Option<std::path::PathBuf>,
    ) {
        let (path, tx) = self
            .prompts
            .borrow_mut()
            .new_path
            .pop_front()
            .expect("no pending new path prompt");
        tx.send(Ok(select_path(&path))).ok();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn simulate_path_prompt_response(
        &self,
        select_paths: impl FnOnce(&PathPromptOptions) -> Option<Vec<std::path::PathBuf>>,
    ) {
        let (options, tx) = self
            .prompts
            .borrow_mut()
            .paths
            .pop_front()
            .expect("no pending paths prompt");
        let selection = select_paths(&options);
        if let Some(paths) = &selection
            && !options.multiple
            && paths.len() > 1
        {
            panic!(
                "selected {} paths for a prompt that does not allow multiple selection",
                paths.len()
            );
        }
        tx.send(Ok(selection)).ok();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn did_prompt_for_paths(&self) -> bool {
        !self.prompts.borrow().paths.is_empty()
    }

    #[cfg(any(test, feature = "test-support"))]
    #[track_caller]
    pub(crate) fn simulate_prompt_answer(&self, response: &str) {
        let prompt = self
            .prompts
            .borrow_mut()
            .multiple_choice
            .pop_front()
            .expect("no pending multiple choice prompt");
        let Some(ix) = prompt.answers.iter().position(|a| a == response) else {
            panic!(
                "PROMPT: {}\n{:?}\n{:?}\nCannot respond with {}",
                prompt.msg, prompt.detail, prompt.answers, response
            )
        };
        prompt.tx.send(ix).ok();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn has_pending_prompt(&self) -> bool {
        !self.prompts.borrow().multiple_choice.is_empty()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn pending_prompt(&self) -> Option<(String, String)> {
        let prompts = self.prompts.borrow();
        let prompt = prompts.multiple_choice.front()?;
        Some((
            prompt.msg.clone(),
            prompt.detail.clone().unwrap_or_default(),
        ))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_screen_capture_sources(&self, sources: Vec<TestScreenCaptureSource>) {
        *self.screen_capture_sources.borrow_mut() = sources;
    }

    /// Queues the prompt so a test can later inspect or answer it through
    /// [`Self::pending_prompt`] and [`Self::simulate_prompt_answer`].
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn prompt(
        &self,
        msg: &str,
        detail: Option<&str>,
        answers: &[PromptButton],
    ) -> oneshot::Receiver<usize> {
        let (tx, rx) = oneshot::channel();
        let answers: Vec<String> = answers.iter().map(|s| s.label().to_string()).collect();
        self.prompts
            .borrow_mut()
            .multiple_choice
            .push_back(TestPrompt {
                msg: msg.to_string(),
                detail: detail.map(|s| s.to_string()),
                answers,
                tx,
            });
        rx
    }

    /// Benchmarks have no API to answer a prompt, so this doesn't retain it
    /// for later inspection; dropping the sender immediately cancels the
    /// returned receiver instead of leaving it pending indefinitely.
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn prompt(
        &self,
        _msg: &str,
        _detail: Option<&str>,
        _answers: &[PromptButton],
    ) -> oneshot::Receiver<usize> {
        oneshot::channel().1
    }

    /// Makes the window key and puts it in front of the others, restoring it if it was minimized.
    /// A window that is hidden in the place of another one swaps with it.
    pub(crate) fn activate_window(&self, window: TestWindow) {
        self.record_activation(&window);
        let swap = self.window_places.borrow_mut().show(window.handle());
        match swap {
            Some(swap) => self.swap_windows(window, swap),
            None => self.bring_to_front(window),
        }
    }

    pub(crate) fn set_cannot_take_places(&self) {
        self.cannot_take_places.set(true);
    }

    pub(crate) fn can_take_places(&self) -> bool {
        !self.cannot_take_places.get()
    }

    pub(crate) fn take_place(&self, window: TestWindow, other: AnyWindowHandle, stays: bool) {
        if !self.can_take_places() {
            self.activate_window(window);
            return;
        }
        self.record_activation(&window);
        let stays = stays && self.stack_index(&window).is_some();
        let swap = self
            .window_places
            .borrow_mut()
            .swap(window.handle(), other, stays);
        match swap {
            Some(swap) => self.swap_windows(window, swap),
            None => self.bring_to_front(window),
        }
    }

    pub(crate) fn wait_behind(&self, window: &TestWindow, other: AnyWindowHandle) {
        if let Some(other) = self.window(other) {
            window.place_at(other.0.lock().bounds);
        }
        self.window_places
            .borrow_mut()
            .displace(window.handle(), other);
        self.remove_from_window_stack(window);
    }

    pub(crate) fn displaced_by(&self, window: AnyWindowHandle) -> Option<AnyWindowHandle> {
        self.window_places.borrow().replacer_of(window)
    }

    /// Shows the windows again that are hidden in the place of a window that closes.
    pub(crate) fn window_removed(&self, window: &TestWindow) {
        self.window_places.borrow_mut().forget(window.handle());
        self.windows
            .borrow_mut()
            .retain(|candidate| !std::ptr::eq(candidate.as_ptr(), Rc::as_ptr(&window.0)));
        let is_replacer = self
            .window_places
            .borrow()
            .displaced_by(window.handle())
            .next()
            .is_some();
        if !is_replacer {
            return;
        }
        let was_active = self.is_active(window);
        let bounds = window.0.lock().bounds;
        let window = window.clone();
        let platform = self.weak.clone();
        self.foreground_executor
            .spawn(async move {
                let Some(platform) = platform.upgrade() else {
                    return;
                };
                let returning = platform
                    .window_places
                    .borrow_mut()
                    .take_displaced_by(window.handle());
                for returning in returning {
                    let Some(returning) = platform.window(returning) else {
                        continue;
                    };
                    returning.place_at(bounds);
                    if was_active {
                        platform.bring_to_front(returning.clone());
                    } else {
                        let index = platform.stack_index(&window).unwrap_or_default();
                        platform.insert_into_window_stack(index, &returning);
                    }
                    returning.simulate_shown();
                }
                platform.remove_from_window_stack(&window);
            })
            .detach();
    }

    fn swap_windows(&self, target: TestWindow, swap: WindowSwap) {
        let Some(source) = self.window(swap.source) else {
            self.window_places.borrow_mut().forget(swap.source);
            self.bring_to_front(target);
            return;
        };
        if source.0.lock().minimized {
            // It is out of the way already and keeps its place in the dock.
            self.window_places.borrow_mut().forget(swap.source);
        }
        let returning = swap
            .returning
            .into_iter()
            .filter_map(|(returning, place_of)| {
                Some((
                    self.window(returning)?,
                    self.window(place_of)?.0.lock().bounds,
                ))
            })
            .collect::<Vec<_>>();

        if swap.takes_frame && !target.0.lock().is_fullscreen {
            let (bounds, is_fullscreen, is_simple_fullscreen) = {
                let source = source.0.lock();
                (
                    source.bounds,
                    source.is_fullscreen,
                    source.is_simple_fullscreen,
                )
            };
            target.place_at(bounds);
            let mut target = target.0.lock();
            target.is_fullscreen = is_fullscreen;
            target.is_simple_fullscreen = is_simple_fullscreen;
        }
        self.bring_to_front(target.clone());
        for (returning, bounds) in &returning {
            returning.place_at(*bounds);
            self.insert_into_window_stack(1, returning);
        }

        let platform = self.weak.clone();
        self.foreground_executor
            .spawn(async move {
                target.simulate_shown();
                for (returning, _) in returning {
                    returning.simulate_shown();
                }
                let Some(this) = platform.upgrade() else {
                    return;
                };
                // Hidden in a step of its own, as the platform waits for the frame that is on
                // screen by now.
                this.foreground_executor
                    .spawn(async move {
                        if let Some(platform) = platform.upgrade() {
                            platform.hide_displaced_window(&source, swap.id);
                        }
                    })
                    .detach();
            })
            .detach();
    }

    /// The windows whose place a window took in full screen leave it together with that window,
    /// and can only be hidden then.
    pub(crate) fn left_fullscreen(&self, window: &TestWindow) {
        let displaced = self
            .window_places
            .borrow()
            .displaced_by(window.handle())
            .collect::<Vec<_>>();
        for displaced in displaced {
            let swap = self.window_places.borrow().swap_of(displaced);
            if let Some(displaced) = self.window(displaced)
                && let Some(swap) = swap
            {
                displaced.0.lock().is_fullscreen = false;
                let platform = self.weak.clone();
                self.foreground_executor
                    .spawn(async move {
                        if let Some(platform) = platform.upgrade() {
                            platform.hide_displaced_window(&displaced, swap);
                        }
                    })
                    .detach();
            }
        }
    }

    fn hide_displaced_window(&self, window: &TestWindow, swap: WindowSwapId) {
        let is_displaced = self
            .window_places
            .borrow()
            .is_displaced_by_swap(window.handle(), swap);
        if !is_displaced || window.0.lock().is_fullscreen {
            return;
        }
        self.remove_from_window_stack(window);
        window.0.lock().is_simple_fullscreen = false;
        window.simulate_visibility_change(WindowVisibility::Hidden);
    }

    /// Whether the user can see the window, unless another one covers it. Full screen windows
    /// are on a screen of their own.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn is_window_on_screen(&self, window: &TestWindow) -> bool {
        let front_window = self
            .window_stack
            .borrow()
            .first()
            .and_then(|window| window.upgrade());
        let is_front_window = front_window
            .as_ref()
            .is_some_and(|front_window| Rc::ptr_eq(front_window, &window.0));
        let is_front_window_fullscreen =
            front_window.is_some_and(|front_window| front_window.lock().is_fullscreen);
        is_front_window
            || (!is_front_window_fullscreen
                && !window.0.lock().is_fullscreen
                && self.stack_index(window).is_some())
    }

    fn window(&self, handle: AnyWindowHandle) -> Option<TestWindow> {
        self.windows
            .borrow()
            .iter()
            .filter_map(|window| window.upgrade())
            .map(TestWindow)
            .find(|window| window.handle() == handle)
    }

    fn is_active(&self, window: &TestWindow) -> bool {
        self.active_window
            .borrow()
            .as_ref()
            .is_some_and(|active_window| Rc::ptr_eq(&active_window.0, &window.0))
    }

    fn record_activation(&self, _window: &TestWindow) {
        #[cfg(any(test, feature = "test-support"))]
        self.activations
            .borrow_mut()
            .push(TestActivation::Window(_window.handle()));
    }

    fn bring_to_front(&self, window: TestWindow) {
        window.0.lock().minimized = false;
        self.insert_into_window_stack(0, &window);
        self.set_active_window(Some(window));
    }

    fn stack_index(&self, window: &TestWindow) -> Option<usize> {
        self.window_stack
            .borrow()
            .iter()
            .position(|candidate| std::ptr::eq(candidate.as_ptr(), Rc::as_ptr(&window.0)))
    }

    fn insert_into_window_stack(&self, index: usize, window: &TestWindow) {
        self.remove_from_window_stack(window);
        if window.is_in_window_stack() {
            self.window_stack
                .borrow_mut()
                .insert(index, Rc::downgrade(&window.0));
        }
    }

    pub(crate) fn minimize_window(&self, window: &TestWindow) {
        window.0.lock().minimized = true;
        self.remove_from_window_stack(window);
        if self.is_active(window) {
            self.set_active_window(None);
        }
    }

    fn remove_from_window_stack(&self, window: &TestWindow) {
        self.window_stack
            .borrow_mut()
            .retain(|candidate| !std::ptr::eq(candidate.as_ptr(), Rc::as_ptr(&window.0)));
    }

    /// Orders a window that was opened with `show`. Without `focus` it goes behind the window
    /// the user is working in.
    fn show_new_window(&self, window: &TestWindow, focus: bool) {
        if !window.is_in_window_stack() {
            return;
        }
        let active_window = self.active_window.borrow();
        let mut window_stack = self.window_stack.borrow_mut();
        let index = active_window
            .as_ref()
            .filter(|_| !focus)
            .and_then(|active_window| {
                window_stack.iter().position(|candidate| {
                    std::ptr::eq(candidate.as_ptr(), Rc::as_ptr(&active_window.0))
                })
            })
            .map_or(0, |active_index| active_index + 1);
        window_stack.insert(index, Rc::downgrade(&window.0));
        if focus {
            self.record_activation(window);
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn take_activations(&self) -> Vec<TestActivation> {
        std::mem::take(&mut *self.activations.borrow_mut())
    }

    pub(crate) fn set_active_window(&self, window: Option<TestWindow>) {
        let executor = self.foreground_executor();
        let previous_window = self.active_window.borrow_mut().take();
        self.active_window.borrow_mut().clone_from(&window);

        executor
            .spawn(async move {
                if let Some(previous_window) = previous_window {
                    if let Some(window) = window.as_ref()
                        && Rc::ptr_eq(&previous_window.0, &window.0)
                    {
                        return;
                    }
                    previous_window.simulate_active_status_change(false);
                }
                if let Some(window) = window {
                    window.simulate_active_status_change(true);
                }
            })
            .detach();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn did_prompt_for_new_path(&self) -> bool {
        !self.prompts.borrow().new_path.is_empty()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn active_idle_sleep_preventions(&self) -> usize {
        self.idle_sleep_prevention_count.load(Ordering::SeqCst)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_idle_sleep_prevention_delay(&self, delay: Duration) {
        self.idle_sleep_prevention_delay.set(delay);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_idle_sleep_prevention_fails(&self, fails: bool) {
        self.idle_sleep_prevention_fails.set(fails);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_reduce_transparency(&self, reduce_transparency: bool) {
        self.reduce_transparency.set(reduce_transparency);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn app_identity(&self) -> Option<(SharedString, SharedString)> {
        self.system_notifications.borrow().app_identity.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn shown_system_notifications(&self) -> Vec<SystemNotification> {
        self.system_notifications.borrow().shown.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn delivered_system_notifications(&self) -> Vec<SystemNotification> {
        self.system_notifications.borrow().delivered.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn dismissed_system_notifications(&self) -> Vec<SharedString> {
        self.system_notifications.borrow().dismissed.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn simulate_system_notification_response(
        &self,
        response: SystemNotificationResponse,
    ) {
        let callback = self
            .system_notifications
            .borrow_mut()
            .response_callback
            .take();
        if let Some(mut callback) = callback {
            callback(response);
            self.system_notifications
                .borrow_mut()
                .response_callback
                .get_or_insert(callback);
        }
    }
}

impl Platform for TestPlatform {
    fn background_executor(&self) -> BackgroundExecutor {
        self.background_executor.clone()
    }

    fn foreground_executor(&self) -> ForegroundExecutor {
        self.foreground_executor.clone()
    }

    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.text_system.clone()
    }

    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(TestKeyboardLayout)
    }

    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }

    fn on_keyboard_layout_change(&self, _: Box<dyn FnMut()>) {}

    fn on_thermal_state_change(&self, _: Box<dyn FnMut()>) {}

    fn thermal_state(&self) -> ThermalState {
        ThermalState::Nominal
    }

    fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>> {
        let count = self.idle_sleep_prevention_count.clone();
        let fails = self.idle_sleep_prevention_fails.get();
        let reason = reason.to_owned();
        let acquire = move || {
            if fails {
                anyhow::bail!("Idle sleep prevention for {reason:?} is set to fail in this test");
            }
            count.fetch_add(1, Ordering::SeqCst);
            Ok(ActivityGuard::new(move || {
                count.fetch_sub(1, Ordering::SeqCst);
            }))
        };

        let delay = self.idle_sleep_prevention_delay.get();
        if delay.is_zero() {
            Task::ready(acquire())
        } else {
            let delay = self.background_executor.timer(delay);
            self.foreground_executor.spawn(async move {
                delay.await;
                acquire()
            })
        }
    }

    fn run(&self, _on_finish_launching: Box<dyn FnOnce()>) {
        unimplemented!()
    }

    fn quit(&self) {}

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn restart(&self, path: Option<PathBuf>, arguments: Vec<std::ffi::OsString>) {
        if let Some(tx) = self.expect_restart.take() {
            tx.send((path, arguments)).unwrap();
        }
    }

    fn activate(&self, _ignoring_other_apps: bool) {
        #[cfg(any(test, feature = "test-support"))]
        self.activations.borrow_mut().push(TestActivation::App);
    }

    fn hide(&self) {
        unimplemented!()
    }

    fn hide_other_apps(&self) {
        unimplemented!()
    }

    fn unhide_other_apps(&self) {
        unimplemented!()
    }

    fn displays(&self) -> Vec<std::rc::Rc<dyn crate::PlatformDisplay>> {
        vec![self.active_display.clone()]
    }

    fn primary_display(&self) -> Option<std::rc::Rc<dyn crate::PlatformDisplay>> {
        Some(self.active_display.clone())
    }

    fn is_screen_capture_supported(&self) -> bool {
        true
    }

    fn screen_capture_sources(
        &self,
    ) -> oneshot::Receiver<Result<Vec<Rc<dyn ScreenCaptureSource>>>> {
        let (mut tx, rx) = oneshot::channel();
        tx.send(Ok(self
            .screen_capture_sources
            .borrow()
            .iter()
            .map(|source| Rc::new(source.clone()) as Rc<dyn ScreenCaptureSource>)
            .collect()))
            .ok();
        rx
    }

    fn active_window(&self) -> Option<crate::AnyWindowHandle> {
        self.active_window
            .borrow()
            .as_ref()
            .map(|window| window.0.lock().handle)
    }

    fn window_stack(&self) -> Option<Vec<AnyWindowHandle>> {
        let window_stack = self
            .window_stack
            .borrow()
            .iter()
            .filter_map(|window| Some(window.upgrade()?.lock().handle))
            .collect();
        Some(
            self.window_places
                .borrow()
                .with_displaced_windows(window_stack),
        )
    }

    fn open_window(
        &self,
        handle: AnyWindowHandle,
        params: WindowParams,
    ) -> anyhow::Result<Box<dyn crate::PlatformWindow>> {
        let renderer = match self.headless_renderer_factory.as_ref() {
            Some(factory) => factory()?,
            None => None,
        };
        let WindowParams { focus, show, .. } = params;
        let window = TestWindow::new(
            handle,
            params,
            self.weak.clone(),
            self.active_display.clone(),
            renderer,
        );
        self.windows
            .borrow_mut()
            .retain(|window| window.strong_count() > 0);
        self.windows.borrow_mut().push(Rc::downgrade(&window.0));
        if show {
            self.show_new_window(&window, focus);
        }
        Ok(Box::new(window))
    }

    fn window_appearance(&self) -> WindowAppearance {
        WindowAppearance::Light
    }

    fn open_url(&self, url: &str) {
        *self.opened_url.borrow_mut() = Some(url.to_string())
    }

    fn on_open_urls(&self, _callback: Box<dyn FnMut(Vec<String>)>) {
        unimplemented!()
    }

    /// Queues the prompt so a test can later answer it through
    /// [`Self::simulate_path_prompt_response`].
    #[cfg(any(test, feature = "test-support"))]
    fn prompt_for_paths(
        &self,
        options: crate::PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<std::path::PathBuf>>>> {
        let (tx, rx) = oneshot::channel();
        self.prompts.borrow_mut().paths.push_back((options, tx));
        rx
    }

    /// Benchmarks have no API to answer a path prompt, so this doesn't
    /// retain it for later inspection; dropping the sender immediately
    /// cancels the returned receiver instead of leaving it pending
    /// indefinitely.
    #[cfg(not(any(test, feature = "test-support")))]
    fn prompt_for_paths(
        &self,
        _options: crate::PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<std::path::PathBuf>>>> {
        oneshot::channel().1
    }

    /// Queues the prompt so a test can later answer it through
    /// [`Self::simulate_new_path_selection`].
    #[cfg(any(test, feature = "test-support"))]
    fn prompt_for_new_path(
        &self,
        directory: &std::path::Path,
        _suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<std::path::PathBuf>>> {
        let (tx, rx) = oneshot::channel();
        self.prompts
            .borrow_mut()
            .new_path
            .push_back((directory.to_path_buf(), tx));
        rx
    }

    /// Benchmarks have no API to answer a new-path prompt, so this doesn't
    /// retain it for later inspection; dropping the sender immediately
    /// cancels the returned receiver instead of leaving it pending
    /// indefinitely.
    #[cfg(not(any(test, feature = "test-support")))]
    fn prompt_for_new_path(
        &self,
        _directory: &std::path::Path,
        _suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<std::path::PathBuf>>> {
        oneshot::channel().1
    }

    fn can_select_mixed_files_and_dirs(&self) -> bool {
        true
    }

    fn reveal_path(&self, path: &std::path::Path) {
        self.revealed_paths.borrow_mut().push(path.to_path_buf());
    }

    fn on_quit(&self, _callback: Box<dyn FnMut() -> bool>) {}

    fn on_reopen(&self, _callback: Box<dyn FnMut()>) {
        unimplemented!()
    }

    fn on_system_sleep(&self, _callback: Box<dyn FnMut()>) {}

    fn on_system_wake(&self, _callback: Box<dyn FnMut()>) {}

    fn set_app_identity(&self, identifier: &str, name: &str) {
        self.system_notifications.borrow_mut().app_identity =
            Some((identifier.to_string().into(), name.to_string().into()));
    }

    fn show_system_notification(&self, notification: SystemNotification) {
        let mut system_notifications = self.system_notifications.borrow_mut();
        if system_notifications.app_identity.is_none() {
            return;
        }

        let delivered = system_notifications
            .delivered
            .iter_mut()
            .find(|delivered| delivered.tag == notification.tag);
        if let Some(delivered) = delivered {
            *delivered = notification.clone();
        } else {
            system_notifications.delivered.push(notification.clone());
        }
        system_notifications.shown.push(notification);
    }

    fn dismiss_system_notification(&self, tag: &str) {
        let mut system_notifications = self.system_notifications.borrow_mut();
        system_notifications
            .delivered
            .retain(|notification| notification.tag != tag);
        system_notifications
            .dismissed
            .push(SharedString::from(tag.to_string()));
    }

    fn on_system_notification_response(
        &self,
        callback: Box<dyn FnMut(SystemNotificationResponse)>,
    ) {
        self.system_notifications.borrow_mut().response_callback = Some(callback);
    }

    fn set_menus(&self, menus: Vec<crate::Menu>, _keymap: &Keymap) {
        *self.menus.borrow_mut() = menus.into_iter().map(|menu| menu.owned()).collect()
    }

    fn get_menus(&self) -> Option<Vec<OwnedMenu>> {
        Some(self.menus.borrow().clone())
    }

    fn set_dock_menu(&self, _menu: Vec<crate::MenuItem>, _keymap: &Keymap) {}

    fn add_recent_document(&self, _paths: &Path) {}

    fn on_app_menu_action(&self, _callback: Box<dyn FnMut(&dyn crate::Action)>) {}

    fn on_will_open_app_menu(&self, _callback: Box<dyn FnMut()>) {}

    fn on_validate_app_menu_command(&self, _callback: Box<dyn FnMut(&dyn crate::Action) -> bool>) {}

    fn app_path(&self) -> Result<std::path::PathBuf> {
        unimplemented!()
    }

    fn path_for_auxiliary_executable(&self, _name: &str) -> Result<std::path::PathBuf> {
        unimplemented!()
    }

    fn set_cursor_style(&self, style: crate::CursorStyle) {
        *self.active_cursor.lock() = style;
    }

    fn hide_cursor_until_mouse_moves(&self) {}

    fn is_cursor_visible(&self) -> bool {
        true
    }

    fn should_auto_hide_scrollbars(&self) -> bool {
        false
    }

    fn should_reduce_transparency(&self) -> bool {
        self.reduce_transparency.get()
    }

    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        self.current_clipboard_item.lock().clone()
    }

    fn write_to_clipboard(&self, item: ClipboardItem) {
        *self.current_clipboard_item.lock() = Some(item);
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn read_from_primary(&self) -> Option<ClipboardItem> {
        self.current_primary_item.lock().clone()
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn write_to_primary(&self, item: ClipboardItem) {
        *self.current_primary_item.lock() = Some(item);
    }

    #[cfg(target_os = "macos")]
    fn read_from_find_pasteboard(&self) -> Option<ClipboardItem> {
        self.current_find_pasteboard_item.lock().clone()
    }

    #[cfg(target_os = "macos")]
    fn write_to_find_pasteboard(&self, item: ClipboardItem) {
        *self.current_find_pasteboard_item.lock() = Some(item);
    }

    fn write_credentials(&self, _url: &str, _username: &str, _password: &[u8]) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn read_credentials(&self, _url: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        Task::ready(Ok(None))
    }

    fn delete_credentials(&self, _url: &str) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn register_url_scheme(&self, _: &str) -> Task<anyhow::Result<()>> {
        unimplemented!()
    }

    fn open_with_system(&self, path: &Path) {
        self.opened_with_system
            .borrow_mut()
            .push(path.to_path_buf());
    }
}

impl TestScreenCaptureSource {
    /// Create a fake screen capture source, for testing.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new() -> Self {
        Self {}
    }
}

struct TestKeyboardLayout;

impl PlatformKeyboardLayout for TestKeyboardLayout {
    fn id(&self) -> &str {
        "zed.keyboard.example"
    }

    fn name(&self) -> &str {
        "zed.keyboard.example"
    }
}
