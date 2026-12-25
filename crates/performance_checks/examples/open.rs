use performance_checks::ClosedAgents;
struct L;
impl log::Log for L {
    fn enabled(&self, _: &log::Metadata) -> bool { true }
    fn log(&self, r: &log::Record) { if r.target().starts_with("agents_window") || r.level() <= log::Level::Error { println!("  {}", r.args()) } }
    fn flush(&self) {}
}
fn main() {
    log::set_logger(&L).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let a: Vec<usize> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    let (steps, stored) = (a[0], a[1]);
    println!("steps {steps} stored {stored}");
    for _ in 0..4 {
    let mut agents = ClosedAgents::with_last_session(steps, stored).open();
    let t = std::time::Instant::now();
    agents.settle();
    println!("  settled after {:?} {:?}", t.elapsed(), agents.shown_work());
    agents.show_again();
    agents.show_again();
    }
}
