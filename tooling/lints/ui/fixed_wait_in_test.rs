// compile-flags: --test --force-warn fixed_wait_in_test
// Tests for the `fixed_wait_in_test` lint.

#![allow(unused)]

extern crate gpui;
extern crate scheduler;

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
fn ok_sleep_in_a_while_loop_with_a_deadline() {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(std::time::Instant::now() < deadline);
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
    let (tx, mut rx) = futures_channel_fixture();
    std::thread::spawn(move || {
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(10));
        }
        tx.send(1);
    });
    assert!(rx.next().is_some());
}

#[test]
fn ok_sleep_in_spawned_producer_delivering_over_channel() {
    let (tx, mut rx) = futures_channel_fixture();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        tx.send(1);
    });
    assert!(rx.next().is_some());
}

#[test]
fn ok_sleep_measuring_elapsed_time_in_spawned_task() {
    let executor = gpui::ForegroundExecutor;
    let started = std::time::Instant::now();
    let task = executor.spawn(async move {
        std::thread::sleep(Duration::from_millis(60));
    });
    let _ = task;
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(55));
}

#[test]
fn ok_sleep_measuring_elapsed_time_in_bench_task() {
    let executor = gpui::ForegroundExecutor;
    let started = std::time::Instant::now();
    let mut run_bench = |executor: gpui::ForegroundExecutor| {
        executor.spawn(async move {
            std::thread::sleep(Duration::from_millis(20));
        })
    };
    let _task = run_bench(executor);
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(15));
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
}
struct ChannelRx;
impl ChannelRx {
    fn next(&mut self) -> Option<u8> {
        None
    }
}
fn futures_channel_fixture() -> (ChannelTx, ChannelRx) {
    (ChannelTx, ChannelRx)
}

fn main() {}
