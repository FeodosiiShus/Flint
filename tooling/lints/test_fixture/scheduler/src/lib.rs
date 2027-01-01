//! Minimal stand-in for the real `scheduler` crate, for the
//! `fixed_wait_in_test` UI test.

pub struct TestScheduler;

impl TestScheduler {
    pub fn timer(&self, _duration: std::time::Duration) {}
}

pub trait Scheduler {
    fn timer(&self, _duration: std::time::Duration);
}

impl Scheduler for TestScheduler {
    fn timer(&self, _duration: std::time::Duration) {}
}

pub struct BackgroundExecutor;

impl BackgroundExecutor {
    pub fn timer(&self, _duration: std::time::Duration) {}
}

pub struct LocalExecutor;

impl LocalExecutor {
    pub fn timer(&self, _duration: std::time::Duration) {}
}

/// A real-clock scheduler whose `.timer(..)` is not a test scheduler.
pub struct PlatformScheduler;

impl PlatformScheduler {
    pub fn timer(&self, _duration: std::time::Duration) {}
}

impl Scheduler for PlatformScheduler {
    fn timer(&self, _duration: std::time::Duration) {}
}
