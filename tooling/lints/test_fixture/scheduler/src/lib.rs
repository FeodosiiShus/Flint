//! Minimal stand-in for the real `scheduler` crate.

use std::sync::Arc;
use std::time::Duration;

pub struct SessionId;

pub trait Scheduler {}

pub struct PlatformScheduler;

impl PlatformScheduler {
    pub fn new<T>(_dispatcher: T) -> Self {
        Self
    }
}

impl Scheduler for PlatformScheduler {}

pub struct TestScheduler;

impl Scheduler for TestScheduler {}

pub struct LocalExecutor;

impl LocalExecutor {
    pub fn new(
        _session_id: SessionId,
        _scheduler: Arc<dyn Scheduler>,
        _dispatch: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self
    }

    pub fn timer(&self, _duration: Duration) {}
}
