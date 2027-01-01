// compile-flags: --test --force-warn fixed_wait_in_test
// Tests for the `fixed_wait_in_test` lint.

#![allow(unused)]

extern crate gpui;
extern crate scheduler;
extern crate smol;

use std::time::Duration;

const FIXED: Duration = Duration::from_millis(10);

struct Ready;
impl Ready {
    fn is_ready(&self) -> bool {
        true
    }
}

fn ready() -> bool {
    true
}

fn helper() -> bool {
    ready()
}

// ==================== SHOULD FIRE ====================

#[test]
fn fire_plain_sleep() {
    std::thread::sleep(Duration::from_millis(10));
}

#[test]
fn fire_sleep_via_import() {
    std::thread::sleep(FIXED);
}

#[test]
fn fire_sleep_in_spawned_thread() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(10));
    });
}

#[test]
fn fire_sleep_after_advance_clock() {
    let mut cx = gpui::TestAppContext;
    cx.advance_clock(Duration::from_millis(10));
    std::thread::sleep(Duration::from_millis(10));
}

#[test]
fn fire_sleep_guarded_by_if() {
    if ready() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fire_real_clock_timer_method() {
    let clock = gpui::RealClock;
    clock.timer(Duration::from_millis(10));
}

#[test]
fn fire_real_clock_timer_constant() {
    let clock = gpui::RealClock;
    clock.timer(FIXED);
}

#[test]
fn fire_real_clock_timer_associated_after() {
    let _t = smol::Timer::after(Duration::from_millis(10));
}

#[test]
fn fire_platform_scheduler_timer() {
    let scheduler = scheduler::PlatformScheduler;
    scheduler.timer(Duration::from_secs(1));
}

#[test]
fn fire_sleep_in_count_only_loop() {
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fire_sleep_in_unconditional_loop() {
    loop {
        std::thread::sleep(Duration::from_millis(10));
        break;
    }
}

// The shape `#[gpui::test]` expands to (see `crates/gpui_macros/src/test.rs`):
// an outer `#[test]` function holding the renamed inner function.
#[test]
fn fire_gpui_test_outer() {
    async fn __fire_gpui_test_inner() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = __fire_gpui_test_inner;
}

#[test]
fn fire_sleep_in_spawn_closure_without_send() {
    let executor = gpui::ForegroundExecutor;
    executor.spawn(async move {
        std::thread::sleep(Duration::from_millis(10));
    });
}

#[test]
fn fire_sleep_in_while_without_deadline() {
    while !ready() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fire_arc_gpui_platform_scheduler_timer() {
    use scheduler::Scheduler as _;
    let scheduler: std::sync::Arc<gpui::PlatformScheduler> =
        std::sync::Arc::new(gpui::PlatformScheduler);
    scheduler.timer(Duration::from_secs(1));
}

#[test]
fn fire_local_sleep_helper_is_not_thread_sleep() {
    fn sleep(_duration: Duration) {}
    sleep(Duration::from_millis(10));
}

#[test]
fn fire_spawned_send_without_await() {
    let (tx, _rx) = futures_channel_fixture();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        tx.send(1);
    });
}

#[test]
fn fire_sleep_spawned_task_dropped_not_awaited() {
    let executor = gpui::ForegroundExecutor;
    let started = std::time::Instant::now();
    let task = executor.spawn(async move {
        std::thread::sleep(Duration::from_millis(10));
    });
    drop(task);
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(5));
}

#[test]
fn fire_sleep_in_count_loop_with_exit_in_unused_closure() {
    for _ in 0..3 {
        let _unused = || {
            if ready() {
                return;
            }
        };
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fire_sleep_in_count_loop_with_break_in_unused_closure() {
    fn helper() {
        for _ in 0..3 {
            let _unused = || loop {
                break;
            };
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let _ = helper;
}

#[test]
fn fire_sleep_in_while_with_guarded_deadline_assert() {
    let started = std::time::Instant::now();
    while !ready() {
        if ready() {
            assert!(started.elapsed() < Duration::from_secs(5));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fire_sleep_in_while_with_unrelated_assert() {
    let x = 1;
    while !ready() {
        assert!(x > 0);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fire_sleep_in_while_with_assert_in_unused_closure() {
    while !ready() {
        let _unused = || {
            assert!(false);
        };
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fire_inside_cfg_test_module() {
        std::thread::sleep(Duration::from_millis(10));
    }

    fn helper_in_cfg_test() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

// ================== SHOULD NOT FIRE ====================

fn ok_sleep_outside_tests() {
    std::thread::sleep(Duration::from_millis(10));
}

#[test]
fn ok_sleep_between_two_looks_in_a_loop() {
    let ready = Ready;
    for _ in 0..100 {
        if ready.is_ready() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn ok_sleep_in_loop_with_tail_conditional_exit() {
    loop {
        std::thread::sleep(Duration::from_millis(10));
        if ready() { break; }
    }
}

#[test]
fn ok_sleep_in_a_while_loop_with_a_deadline() {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn ok_sleep_in_loop_with_elapsed_deadline() {
    let started = std::time::Instant::now();
    loop {
        if ready() {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn ok_sleep_in_polling_closure() {
    let values = [false];
    let found = values.iter().any(|value| {
        if *value {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
        ready()
    });
    assert!(found);
}

#[test]
fn ok_sleep_in_slow_writer_loop_in_spawned_thread() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = tx.send(1);
    });
    let _ = rx.recv();
}

#[allow(async_fn_in_trait)]
trait NextAwait {
    fn next(&mut self) -> impl std::future::Future<Output = Option<u8>>;
}
impl NextAwait for ChannelRx {
    async fn next(&mut self) -> Option<u8> {
        None
    }
}

#[test]
fn ok_sleep_in_spawned_producer_delivering_over_channel() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        let _ = tx.send(1);
    });
    let _ = rx.recv();
}

#[test]
fn ok_sleep_in_channel_producer_like_test_block_via_channel() {
    let _cx = gpui::TestAppContext;
    let (tx, rx) = std::sync::mpsc::channel();
    let _thread = std::thread::spawn(move || {
        #[cfg(not(target_os = "windows"))]
        std::fs::metadata("/tmp").unwrap();
        #[cfg(target_os = "windows")]
        std::fs::metadata("C:/Windows").unwrap();
        std::thread::sleep(Duration::from_millis(1000));
        let _ = tx.send(1);
    });
    let _ = rx.recv();
}

struct ProducerHelper;
impl ProducerHelper {
    fn run() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            let _ = tx.send(1);
        });
        let _ = rx.recv();
    }
}

#[test]
fn ok_sleep_in_producer_helper_method_is_test_code_via_caller() {
    let _unused = ProducerHelper::run;
}

fn run_task_to_completion(task: gpui::Task<()>) -> () {
    let _ = task;
    ()
}

#[test]
fn ok_sleep_measuring_elapsed_time_in_spawned_task() {
    async fn inner() {
        let executor = gpui::ForegroundExecutor;
        let started = std::time::Instant::now();
        let task = executor.spawn(async move {
            std::thread::sleep(Duration::from_millis(60));
        });
        task.await;
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(55));
    }
    let _ = inner;
}

#[test]
fn ok_sleep_measuring_elapsed_time_in_bench_task() {
    async fn inner() {
        let executor = gpui::ForegroundExecutor;
        let started = std::time::Instant::now();
        let task = executor.spawn(async move {
            std::thread::sleep(Duration::from_millis(20));
        });
        task.await;
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(15));
    }
    let _ = inner;
}

#[test]
fn ok_gpui_executor_timer() {
    let cx = gpui::TestAppContext;
    cx.executor().timer(Duration::from_millis(10));
    cx.background_executor().timer(Duration::from_secs(1));
}

#[test]
fn ok_test_scheduler_timer() {
    let scheduler = scheduler::TestScheduler;
    scheduler.timer(Duration::from_millis(10));
}

#[test]
fn ok_scheduler_background_timer() {
    let executor = scheduler::BackgroundExecutor;
    executor.timer(Duration::from_millis(10));
}

#[test]
fn ok_arc_test_scheduler_timer() {
    use scheduler::Scheduler as _;
    let scheduler: std::sync::Arc<scheduler::TestScheduler> =
        std::sync::Arc::new(scheduler::TestScheduler);
    scheduler.timer(Duration::from_millis(100));
}

#[test]
fn ok_scheduler_trait_object_timer() {
    use scheduler::Scheduler as _;
    let scheduler: std::sync::Arc<dyn scheduler::Scheduler> =
        std::sync::Arc::new(scheduler::TestScheduler);
    scheduler.timer(Duration::from_millis(100));
}

#[test]
fn ok_foreground_scheduler_executor_timer() {
    let cx = gpui::TestAppContext;
    cx.foreground_executor()
        .scheduler_executor()
        .timer(Duration::from_millis(10));
}

#[test]
fn ok_local_executor_timer() {
    let executor = scheduler::LocalExecutor;
    executor.timer(Duration::from_millis(10));
}

#[test]
fn ok_timer_with_computed_duration() {
    let clock = gpui::RealClock;
    let delay = Duration::from_millis(10);
    clock.timer(delay);
}

#[test]
fn ok_run_until_parked_and_advance_clock() {
    let mut cx = gpui::TestAppContext;
    cx.advance_clock(Duration::from_millis(10));
    cx.run_until_parked();
}

#[cfg(test)]
mod ok_tests {
    use super::*;

    fn helper_polling_in_cfg_test() {
        for _ in 0..10 {
            if ready() {
                break;
            }
            let _ = std::thread::sleep(Duration::from_millis(10));
        }
    }
}

struct ChannelTx;
impl ChannelTx {
    fn send(&self, _value: u8) {}
    fn unbounded_send(&self, _value: u8) -> Result<(), ()> {
        Ok(())
    }
}
struct ChannelRx;
impl ChannelRx {
    fn next_sync(&mut self) -> Option<u8> {
        None
    }
}
fn futures_channel_fixture() -> (ChannelTx, ChannelRx) {
    (ChannelTx, ChannelRx)
}

fn main() {}
