// compile-flags: --test --force-warn fixed_wait_in_test
// Tests for the `fixed_wait_in_test` lint.

#![allow(unused, while_true)]

extern crate gpui;

use gpui::scheduler::{LocalExecutor, PlatformScheduler, SessionId};
use gpui::{BackgroundExecutor, TestAppContext, ThreadedDispatcher};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

// ==================== SHOULD FIRE ====================

#[test]
fn sleeps_in_a_test() {
    std::thread::sleep(Duration::from_millis(1));
    thread::sleep(Duration::from_secs(1));
}

#[gpui::test]
fn sleeps_in_a_gpui_test(cx: &mut TestAppContext) {
    std::thread::sleep(Duration::from_millis(10));
}

#[cfg(test)]
mod test_helpers {
    pub fn sleeps_in_a_cfg_test_module() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn sleeps_in_a_spawned_thread() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(5));
    });
}

#[test]
fn sleeps_in_a_fixed_for_loop() {
    for _ in 0..3 {
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn sleeps_in_a_fixed_while_loop() {
    let mut attempts = 0;
    while attempts < 3 {
        attempts += 1;
        thread::sleep(Duration::from_secs(1));
    }
}

#[test]
fn timer_on_the_real_clock() {
    let executor = BackgroundExecutor::new(Arc::new(ThreadedDispatcher::new()));
    executor.timer(Duration::from_millis(10));
    let executor = executor.clone();
    executor.timer(Duration::from_secs(2));
}

#[test]
fn timer_on_the_real_clock_with_a_const() {
    const PAUSE: Duration = Duration::from_millis(10);
    let executor = BackgroundExecutor::new(Arc::new(ThreadedDispatcher::new()));
    executor.timer(PAUSE);
    executor.timer(Duration::from_millis(2 * 10));
    executor.timer(Duration::from_mins(1));
    executor.timer(Duration::from_hours(1));
    executor.timer(Duration::from_nanos_u128(1));
    executor.timer(Duration::from_secs_f32(1.0));
    executor.timer(Duration::from_secs_f64(1.0));
}

#[test]
fn timer_on_a_local_executor_with_a_real_scheduler() {
    let executor = LocalExecutor::new(
        SessionId,
        Arc::new(PlatformScheduler::new(Arc::new(ThreadedDispatcher::new()))),
        || {},
    );
    executor.timer(Duration::from_millis(10));
}

#[test]
fn sleeps_in_a_fixed_while_loop_until_a_nonzero_bound() {
    let mut attempts = 0;
    while attempts != 3 {
        attempts += 1;
        thread::sleep(Duration::from_secs(1));
    }
}

#[test]
fn sleeps_in_a_fixed_while_loop_with_a_named_bound() {
    const LIMIT: usize = 3;
    let mut attempts = 0;
    while attempts < LIMIT {
        attempts += 1;
        thread::sleep(Duration::from_secs(1));
    }
}

// ================== SHOULD NOT FIRE ==================

fn outside_tests() {
    std::thread::sleep(Duration::from_millis(10));
    let executor = BackgroundExecutor::new(Arc::new(ThreadedDispatcher::new()));
    executor.timer(Duration::from_millis(10));
}

#[gpui::test]
fn simulated_clock_in_a_gpui_test(cx: &mut TestAppContext) {
    cx.background_executor.timer(Duration::from_millis(10));
    cx.background_executor().timer(Duration::from_millis(10));
    cx.executor().timer(Duration::from_millis(10));
    let executor = cx.executor();
    executor.timer(Duration::from_millis(10));
    let background = cx.background_executor.clone();
    background.timer(Duration::from_secs(1));
}

#[test]
fn timer_with_a_variable_duration_on_the_real_clock() {
    let pause = Duration::from_millis(10);
    let executor = BackgroundExecutor::new(Arc::new(ThreadedDispatcher::new()));
    executor.timer(pause);
}

#[test]
fn polls_until_ready() {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut ready = false;
    while !ready {
        assert!(std::time::Instant::now() < deadline);
        ready = true;
        thread::sleep(Duration::from_millis(1));
    }

    loop {
        if ready {
            return;
        }
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn polls_with_a_deadline_in_a_for_loop() {
    for _ in 0..100 {
        if true {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn while_true_ends_on_a_look() {
    let mut done = false;
    while true {
        if done {
            break;
        }
        done = true;
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn polls_inside_a_short_circuit_closure() {
    let mut ready = false;
    (0..10).any(|_| {
        if !ready {
            thread::sleep(Duration::from_millis(1));
        }
        ready = true;
        true
    });
}

#[test]
fn polls_with_a_real_timer_in_a_loop() {
    let executor = BackgroundExecutor::new(Arc::new(ThreadedDispatcher::new()));
    let mut done = false;
    while !done {
        done = true;
        executor.timer(Duration::from_millis(10));
    }
}

#[test]
fn polls_with_a_real_timer_inside_a_short_circuit_closure() {
    let executor = BackgroundExecutor::new(Arc::new(ThreadedDispatcher::new()));
    (0..10).any(|_| {
        executor.timer(Duration::from_millis(10));
        true
    });
}

#[test]
fn polls_while_work_is_pending() {
    let mut pending = 2;
    while pending > 0 {
        pending -= 1;
        thread::sleep(Duration::from_millis(5));
    }
    let queue = vec![1];
    while queue.len() > 0 {
        thread::sleep(Duration::from_millis(5));
    }
}
