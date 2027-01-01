pub struct Timer;
impl Timer {
    pub fn after(_duration: std::time::Duration) -> Timer { Timer }
    pub fn at(_instant: std::time::Instant) -> Timer { Timer }
}
