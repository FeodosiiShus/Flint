use bench_metrics::{CountingAllocator, allocation_stats};
use performance_checks::{ClosedEditor, OpenAgents};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator::new(std::alloc::System);

const WARM_UP_ROUNDS: usize = 40;
const SERIES: usize = 8;
const ROUNDS_PER_SERIES: usize = 20;
const STEPS_OF_AGENT: usize = 20;
/// The timers that limit how long an agent may take to answer are kept until they are due, up to
/// two minutes after the session is gone, which is longer than this check runs.
const TIMERS_OF_SESSION_BYTES: i64 = 512;

fn has_to_fail(name: &str, check: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    println!("== {name}");
    let failed = std::panic::catch_unwind(check).is_err();
    println!("== {name}: {}", if failed { "red" } else { "GREEN" });
    failed
}

fn main() {
    measured();
    println!("== the normal check: green");

    let mut editor = open_and_close(ClosedEditor::with_file(100));
    editor.wait_for_timers();
    println!("== control, an editor that is closed normally: green");

    let held = has_to_fail("a closed editor that is still held", || {
        let (mut editor, held) = ClosedEditor::with_file(100).hold_an_editor();
        editor.wait_for_timers();
        drop(held);
    });
    let long = has_to_fail("a timer of 5 seconds", || {
        let mut editor = ClosedEditor::with_file(100);
        editor.arm_timer(5, false);
        editor.wait_for_timers();
    });
    // The dispatcher is the same for the whole process, so the timer has to be over first.
    std::thread::sleep(std::time::Duration::from_secs(6));
    let mut editor = open_and_close(ClosedEditor::with_file(100));
    editor.wait_for_timers();
    println!("== control after the long timer: green");
    let endless = has_to_fail("a timer of 1 second that is armed again and again", || {
        let mut editor = ClosedEditor::with_file(100);
        editor.arm_timer(1, true);
        editor.wait_for_timers();
    });
    assert!(held && long && endless);
    println!("== every case ended as it has to");
}

fn measured() {
    let growth = [
        (
            "file",
            0,
            growth_per_series(
                ClosedEditor::with_file(2_000),
                open_and_close,
                ClosedEditor::wait_for_timers,
            ),
        ),
        (
            "diff",
            0,
            growth_per_series(
                ClosedEditor::with_diff(20, 400),
                open_and_close,
                ClosedEditor::wait_for_timers,
            ),
        ),
        (
            "agent session",
            TIMERS_OF_SESSION_BYTES,
            growth_per_series(
                OpenAgents::with_conversation(STEPS_OF_AGENT),
                start_and_delete_session,
                |_| (),
            ),
        ),
    ];

    println!(
        "bytes added by every {ROUNDS_PER_SERIES} times something is opened and closed: {growth:?}"
    );
    for (name, allowed_bytes, growth) in growth {
        let allowed_bytes = allowed_bytes * ROUNDS_PER_SERIES as i64;
        assert!(
            growth.iter().any(|bytes| *bytes <= allowed_bytes),
            "memory grows every time this is opened and closed: {name}, {growth:?}"
        );
    }
}

/// `finish` runs before the memory is read. What is only kept for a limited time would otherwise
/// count as growth on a machine that is faster than that time.
fn growth_per_series<State>(
    mut state: State,
    round: fn(State) -> State,
    finish: fn(&mut State),
) -> [i64; SERIES] {
    let run = |state, rounds| (0..rounds).fold(state, |state, _| round(state));
    state = run(state, WARM_UP_ROUNDS);
    finish(&mut state);
    let mut state = Some(state);
    std::array::from_fn(|_| {
        let before = live_bytes();
        state = state.take().map(|state| {
            let mut state = run(state, ROUNDS_PER_SERIES);
            finish(&mut state);
            state
        });
        live_bytes() - before
    })
}

fn open_and_close(editor: ClosedEditor) -> ClosedEditor {
    let mut editor = editor.open();
    editor.scroll(5, 10.0);
    editor.close()
}

fn start_and_delete_session(mut agents: OpenAgents) -> OpenAgents {
    agents.add_session();
    agents.scroll(5, -200.0);
    agents.delete_shown_session();
    agents
}

fn live_bytes() -> i64 {
    allocation_stats()
        .expect("the counting allocator is installed")
        .live_bytes()
}
