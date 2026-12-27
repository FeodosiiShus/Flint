// Tests for the `async_block_without_await` lint.

#![allow(unused)]

async fn returns_42() -> i32 {
    42
}

fn sync_fn() -> i32 {
    42
}

fn main() {
    // --- Should warn ---

    // Empty async block.
    let _f = async {};

    // Async block with a pure expression.
    let _f = async { 42 };

    // Async move block without await.
    let _f = async move {
        let x = 1;
        x + 2
    };

    // Async block calling a sync function.
    let _f = async { sync_fn() };

    // Nested: the *inner* async block has no await (should warn on it).
    // The outer block awaits the inner future, so the outer is fine.
    let _f = async {
        let inner = async { 42 };
        inner.await
    };

    let _f = async {
        async { 42 }.await;
        async { 42 };
        let f = async { 42 };
        f.await;
    };

    // --- Should NOT warn ---

    // Async block with an await.
    let _f = async { returns_42().await };

    // Async block with await in a let binding.
    let _f = async {
        let x = returns_42().await;
        x + 1
    };

    // Async move block with await.
    let _f = async move { returns_42().await };

    // Regular closure (not async at all).
    let _f = || 42;

    let x = Payload;
    let executor = Executor;
    executor.spawn({
        let x = x.clone();
        async move { work(x) }
    });

    let scope = Scope;
    scope.spawn(async { heavy() });

    let context = BackgroundContext;
    context.background_spawn(async move { heavy() });

    let client = Client;
    client.set_request_handler(|_, _| async move { Ok(()) });

    let response = 42;
    FakeHttpClient::create(|_| async move { Ok(response) });

    on_main_thread(|cx| { async move { heavy() }.boxed_local() });
}

// --- Trait impl cases ---

use std::future::Future;

trait AsyncWork {
    fn do_work(&self) -> impl Future<Output = i32>;
}

struct Worker;

// Should NOT warn: the trait requires returning a future, so the
// implementor has no choice but to use `async { ... }`.
impl AsyncWork for Worker {
    fn do_work(&self) -> impl Future<Output = i32> {
        async { 42 }
    }
}

// Should warn: inherent impl — the author chose `async` freely.
impl Worker {
    fn compute(&self) -> impl Future<Output = i32> {
        async { 42 }
    }
}

// Should NOT warn: a default body in the trait is bound by the same
// signature; `#[async_trait]` default methods expand to this shape.
trait AsyncWorkWithDefault {
    fn do_default_work(&self) -> impl Future<Output = i32> {
        async { 42 }
    }
}

#[derive(Clone)]
struct Payload;

fn work(_payload: Payload) {}

fn heavy() {}

struct Executor;

impl Executor {
    fn spawn<F: Future<Output = ()> + 'static>(&self, _task: F) {}
}

struct Scope;

impl Scope {
    fn spawn<F: Future<Output = ()> + 'static>(&self, _task: F) {}
}

struct BackgroundContext;

impl BackgroundContext {
    fn background_spawn<F: Future<Output = ()> + 'static>(&self, _task: F) {}
}

struct Client;

impl Client {
    fn set_request_handler<F, Fut>(&self, _handler: F)
    where
        F: Fn(usize, usize) -> Fut,
        Fut: Future<Output = Result<(), ()>> + 'static,
    {
    }
}

struct FakeHttpClient;

impl FakeHttpClient {
    fn create<F, Fut>(_handler: F) -> Self
    where
        F: Fn(usize) -> Fut,
        Fut: Future<Output = Result<i32, ()>> + 'static,
    {
        FakeHttpClient
    }
}

trait LocalBox: Future + Sized {
    fn boxed_local(self) -> Self {
        self
    }
}

impl<T: Future> LocalBox for T {}

fn on_main_thread<F, Fut>(_f: F)
where
    F: FnOnce(&mut BackgroundContext) -> Fut,
    Fut: Future<Output = ()> + 'static,
{
}
