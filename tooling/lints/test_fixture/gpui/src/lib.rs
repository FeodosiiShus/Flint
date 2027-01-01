//! Minimal stand-in for the real `gpui` crate. The lints key off the crate
//! name and the type names, so we only need to reproduce the relevant API
//! surface.

use std::marker::PhantomData;

// --- Things from other crates that tests of the lints need ---

pub use serde_json;

/// A macro whose code the user of the crate can't change.
#[macro_export]
macro_rules! first_or_panic {
    ($items:expr) => {
        $items.first().expect("not empty")
    };
}

// --- AppContext ---

pub trait AppContext {
    fn as_app_mut(&mut self) -> &mut App;

    fn update_window<R>(&mut self, _window: AnyWindowHandle, _f: impl FnOnce(AnyView, &mut Window, &mut App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    fn read_window<R>(&self, _window: &WindowHandle<Thing>, _f: impl FnOnce(Entity<Thing>, &App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }
}

// --- App ---

pub struct App;

impl App {
    pub fn update_window<R>(&mut self, _window: AnyWindowHandle, _f: impl FnOnce(AnyView, &mut Window, &mut App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn new<T: 'static>(&mut self, _build: impl FnOnce(&mut App) -> T) -> Entity<T> {
        unimplemented!()
    }
}

impl AppContext for App {
    fn as_app_mut(&mut self) -> &mut App {
        self
    }
}

// --- Context ---

pub struct Context<'a, T> {
    _marker: PhantomData<&'a mut T>,
}

impl<T> AppContext for Context<'_, T> {
    fn as_app_mut(&mut self) -> &mut App {
        unimplemented!()
    }
}

impl<T> VisualContext for Context<'_, T> {
    type Result<R> = Result<R, anyhow::Error>;

    fn window_handle(&self) -> AnyWindowHandle {
        unimplemented!()
    }

    fn update_window_entity<T2: 'static, R>(
        &mut self,
        _entity: &Entity<T2>,
        _update: impl FnOnce(&mut T2, &mut Window, &mut Context<T2>) -> R,
    ) -> Self::Result<R> {
        unimplemented!()
    }

    fn new_window_entity<T2: 'static>(
        &mut self,
        _build_entity: impl FnOnce(&mut Window, &mut Context<T2>) -> T2,
    ) -> Self::Result<Entity<T2>> {
        unimplemented!()
    }

    fn replace_root_view<V: 'static + Render>(
        &mut self,
        _build_view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self::Result<Entity<V>> {
        unimplemented!()
    }

    fn focus<V>(&mut self, _entity: &Entity<V>) -> Self::Result<()>
    where
        V: Focusable,
    {
        unimplemented!()
    }
}

impl<T> Context<'_, T> {
    pub fn notify(&mut self) {}

    pub fn spawn<R>(&self, _f: impl FnOnce(WeakEntity<T>, &mut AsyncApp) -> R + 'static) -> Task<R>
    where
        R: std::future::Future<Output = ()> + 'static,
    {
        unimplemented!()
    }

    pub fn defer(&mut self, _f: impl FnOnce(&mut App) + 'static) {}

    pub fn spawn_in<R>(
        &self,
        _window: &Window,
        _f: impl FnOnce(WeakEntity<T>, &mut AsyncApp) -> R + 'static,
    ) -> Task<R>
    where
        R: std::future::Future<Output = ()> + 'static,
    {
        unimplemented!()
    }

    pub fn defer_in(&mut self, _window: &Window, _f: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static) {}

    pub fn subscribe(&mut self, _f: impl FnMut(&mut T) + 'static) -> Subscription {
        Subscription
    }

    pub fn observe_release<T2>(
        &self,
        _entity: &Entity<T2>,
        _f: impl FnOnce(&mut T, &mut T2, &mut Context<T>) + 'static,
    ) -> Subscription {
        Subscription
    }

    pub fn observe_pending_input(
        &self,
        _window: &mut Window,
        _f: impl FnMut(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        Subscription
    }

    pub fn observe_keystrokes(
        &mut self,
        _f: impl FnMut(&mut T, &KeystrokeEvent, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        Subscription
    }

    pub fn subscribe_in<Emitter, Evt>(
        &mut self,
        _emitter: &Entity<Emitter>,
        _window: &mut Window,
        _f: impl FnMut(&mut T, &Entity<Emitter>, &Evt, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription
    where
        Emitter: EventEmitter<Evt>,
        Evt: 'static,
    {
        Subscription
    }

    pub fn subscribe_self<Evt>(
        &mut self,
        _f: impl FnMut(&mut T, &Evt, &mut Context<T>) + 'static,
    ) -> Subscription
    where
        Evt: 'static,
    {
        Subscription
    }

    pub fn on_next_frame(&self, _window: &mut Window, _f: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static) {}

    pub fn listener<E: ?Sized>(
        &self,
        _listener: impl Fn(&mut T, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        |_, _, _| {}
    }
}

pub struct Task<R> {
    _marker: PhantomData<fn() -> R>,
}

impl<R> std::future::Future for Task<R> {
    type Output = R;
    fn poll(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<R> {
        std::task::Poll::Pending
    }
}

pub struct Subscription;

impl Window {
    pub fn defer(&self, _f: impl FnOnce(&mut Window, &mut App) + 'static) {}
}

// --- Window ---

pub struct Window;

// --- Async contexts ---

pub struct AsyncApp;

impl AsyncApp {
    pub fn update_window<R>(&mut self, _window: AnyWindowHandle, _f: impl FnOnce(AnyView, &mut Window, &mut App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn read_window<R>(&self, _window: &WindowHandle<Thing>, _f: impl FnOnce(Entity<Thing>, &App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }
}

pub struct AsyncWindowContext;

impl AsyncWindowContext {
    pub fn update<R>(&mut self, _f: impl FnOnce(&mut Window, &mut App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn update_root<R>(&mut self, _f: impl FnOnce(AnyView, &mut Window, &mut App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn update_window<R>(&mut self, _window: AnyWindowHandle, _f: impl FnOnce(AnyView, &mut Window, &mut App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn read_global<R>(&mut self, _f: impl FnOnce(&Thing, &mut Window, &App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn update_global<R>(&mut self, _f: impl FnOnce(&mut Thing, &mut Window, &mut App) -> R) -> Result<R, anyhow::Error> {
        unimplemented!()
    }
}

impl VisualContext for AsyncWindowContext {
    type Result<T> = Result<T, anyhow::Error>;

    fn window_handle(&self) -> AnyWindowHandle {
        unimplemented!()
    }

    fn update_window_entity<T: 'static, R>(
        &mut self,
        _entity: &Entity<T>,
        _update: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> Self::Result<R> {
        unimplemented!()
    }

    fn new_window_entity<T: 'static>(
        &mut self,
        _build_entity: impl FnOnce(&mut Window, &mut Context<T>) -> T,
    ) -> Self::Result<Entity<T>> {
        unimplemented!()
    }

    fn replace_root_view<V: 'static + Render>(
        &mut self,
        _build_view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self::Result<Entity<V>> {
        unimplemented!()
    }

    fn focus<V>(&mut self, _entity: &Entity<V>) -> Self::Result<()>
    where
        V: Focusable,
    {
        unimplemented!()
    }
}

pub trait Focusable {
    fn focus_handle(&self) -> ();
}

impl AppContext for AsyncWindowContext {
    fn as_app_mut(&mut self) -> &mut App {
        unimplemented!()
    }
}

pub struct BenchWindowContext2;

impl AppContext for BenchWindowContext2 {
    fn as_app_mut(&mut self) -> &mut App {
        unimplemented!()
    }
}

// --- Executors, for the `fixed_wait_in_test` UI test ---

pub struct BackgroundExecutor;

impl BackgroundExecutor {
    pub fn timer(&self, _duration: std::time::Duration) {}
}

pub struct ForegroundExecutor;

impl ForegroundExecutor {
    pub fn scheduler_executor(&self) -> scheduler::BackgroundExecutor {
        scheduler::BackgroundExecutor
    }

    pub fn spawn<R>(&self, _future: impl std::future::Future<Output = R> + 'static) -> Task<R> {
        unimplemented!()
    }
}

pub struct LocalExecutor;

impl LocalExecutor {
    pub fn timer(&self, _duration: std::time::Duration) {}
}

pub struct TestAppContext;

impl TestAppContext {
    pub fn executor(&self) -> BackgroundExecutor {
        BackgroundExecutor
    }

    pub fn background_executor(&self) -> BackgroundExecutor {
        BackgroundExecutor
    }

    pub fn foreground_executor(&self) -> ForegroundExecutor {
        ForegroundExecutor
    }

    pub fn run_until_parked(&mut self) {}

    pub fn advance_clock(&mut self, _duration: std::time::Duration) {}
}

/// The real platform scheduler, in the `gpui` crate like the real one.
pub struct PlatformScheduler;

impl scheduler::Scheduler for PlatformScheduler {
    fn timer(&self, _duration: std::time::Duration) {}
}

/// A real-clock timer whose `.timer(..)` method is not a GPUI executor.
pub struct RealClock;

impl RealClock {
    pub fn timer(&self, _duration: std::time::Duration) {}
}

impl VisualContext for BenchWindowContext2 {
    type Result<T> = Result<T, anyhow::Error>;

    fn window_handle(&self) -> AnyWindowHandle {
        unimplemented!()
    }

    fn update_window_entity<T: 'static, R>(
        &mut self,
        _entity: &Entity<T>,
        _update: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> Self::Result<R> {
        unimplemented!()
    }

    fn new_window_entity<T: 'static>(
        &mut self,
        _build_entity: impl FnOnce(&mut Window, &mut Context<T>) -> T,
    ) -> Self::Result<Entity<T>> {
        unimplemented!()
    }

    fn replace_root_view<V: 'static + Render>(
        &mut self,
        _build_view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self::Result<Entity<V>> {
        unimplemented!()
    }

    fn focus<V>(&mut self, _entity: &Entity<V>) -> Self::Result<()>
    where
        V: Focusable,
    {
        unimplemented!()
    }
}

pub trait VisualContext: AppContext {
    type Result<T>;

    fn window_handle(&self) -> AnyWindowHandle;

    fn update_window_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        update: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> Self::Result<R>;

    fn new_window_entity<T: 'static>(
        &mut self,
        build_entity: impl FnOnce(&mut Window, &mut Context<T>) -> T,
    ) -> Self::Result<Entity<T>>;

    fn replace_root_view<V>(
        &mut self,
        build_view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self::Result<Entity<V>>
    where
        V: 'static + Render;

    fn focus<V>(&mut self, entity: &Entity<V>) -> Self::Result<()>
    where
        V: Focusable;
}

pub struct TestApp;

pub struct VisualTestContext;

pub struct VisualTestAppContext;

pub struct BenchAppContext<'a, 'measurement> {
    _marker: PhantomData<(&'a (), &'measurement ())>,
}

pub struct BenchWindowContext<'a, 'measurement> {
    _marker: PhantomData<(&'a (), &'measurement ())>,
}

pub struct HeadlessAppContext;

impl AppContext for HeadlessAppContext {
    fn as_app_mut(&mut self) -> &mut App {
        unimplemented!()
    }
}

// --- Entity ---

pub struct Entity<T> {
    _marker: PhantomData<T>,
}

impl<T> Entity<T> {
    pub fn update<R, C: AppContext>(
        &self,
        _cx: &mut C,
        _f: impl FnOnce(&mut T, &mut Context<T>) -> R,
    ) -> R {
        unimplemented!()
    }

    pub fn read<'a>(&self, _cx: &'a App) -> &'a T {
        unimplemented!()
    }

    pub fn read_with<R, C: AppContext>(&self, _cx: &C, _f: impl FnOnce(&T, &App) -> R) -> R {
        unimplemented!()
    }

    pub fn update_in<R, C: VisualContext>(
        &self,
        _cx: &mut C,
        _f: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> C::Result<R> {
        unimplemented!()
    }

    pub fn downgrade(&self) -> WeakEntity<T> {
        unimplemented!()
    }

    pub fn new_invalid() -> Self {
        unimplemented!()
    }
}

pub trait EventEmitter<E: std::any::Any>: 'static {}

pub struct KeystrokeEvent;

impl<T> Clone for Entity<T> {
    fn clone(&self) -> Self {
        unimplemented!()
    }
}

// --- WeakEntity ---

pub struct WeakEntity<T> {
    _marker: PhantomData<T>,
}

impl<T> WeakEntity<T> {
    pub fn update<R, C: AppContext>(
        &self,
        _cx: &mut C,
        _f: impl FnOnce(&mut T, &mut Context<T>) -> R,
    ) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn update_in<R, C: AppContext>(
        &self,
        _cx: &mut C,
        _f: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn read_with<R, C: AppContext>(
        &self,
        _cx: &C,
        _f: impl FnOnce(&T, &App) -> R,
    ) -> Result<R, anyhow::Error> {
        unimplemented!()
    }
}

pub use anyhow;

// --- AnyView and window handles ---

pub struct AnyView;

pub struct Thing;

pub struct WindowHandle<V> {
    _marker: PhantomData<V>,
}

impl<V> WindowHandle<V> {
    pub fn update<R, C: AppContext>(
        &self,
        _cx: &mut C,
        _f: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
    ) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn read_with<R, C: AppContext>(
        &self,
        _cx: &C,
        _f: impl FnOnce(&V, &App) -> R,
    ) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn read<'a>(&self, _cx: &'a App) -> Result<&'a V, anyhow::Error> {
        unimplemented!()
    }

    pub fn entity<C: AppContext>(&self, _cx: &C) -> Result<Entity<V>, anyhow::Error> {
        unimplemented!()
    }

    pub fn root<C: AppContext>(&self, _cx: &mut C) -> Result<Entity<V>, anyhow::Error> {
        unimplemented!()
    }
}

pub struct AnyWindowHandle;

impl AnyWindowHandle {
    pub fn update<R, C: AppContext>(
        self,
        _cx: &mut C,
        _f: impl FnOnce(AnyView, &mut Window, &mut App) -> R,
    ) -> Result<R, anyhow::Error> {
        unimplemented!()
    }

    pub fn read<T, C: AppContext, R>(
        self,
        _cx: &C,
        _f: impl FnOnce(Entity<T>, &App) -> R,
    ) -> Result<R, anyhow::Error> {
        unimplemented!()
    }
}

// --- Priority queue ---

#[derive(Debug)]
pub struct RecvError;

impl std::fmt::Display for RecvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "recv error")
    }
}

impl std::error::Error for RecvError {}

pub struct PriorityQueueReceiver<T> {
    _marker: PhantomData<T>,
}

impl<T> PriorityQueueReceiver<T> {
    pub fn pop(&mut self) -> Result<T, RecvError> {
        unimplemented!()
    }
}

// --- Render traits ---

pub trait IntoElement {}

pub trait Render: 'static + Sized {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement;
}

pub trait RenderOnce: 'static {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement;
}

impl IntoElement for () {}
impl IntoElement for &str {}

impl Render for Thing {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        ()
    }
}
