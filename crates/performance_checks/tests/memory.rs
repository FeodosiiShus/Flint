use bench_metrics::{CountingAllocator, allocation_stats};
use performance_checks::{ClosedEditor, OpenAgents};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator::new(std::alloc::System);

const WARM_UP_ROUNDS: usize = 40;
const SERIES: usize = 8;
const ROUNDS_PER_SERIES: usize = 20;
const STEPS_OF_AGENT: usize = 20;

fn main() {
    let growth = [
        (
            "file",
            growth_per_series(ClosedEditor::with_file(2_000), open_and_close),
        ),
        (
            "diff",
            growth_per_series(ClosedEditor::with_diff(20, 400), open_and_close),
        ),
        (
            "agent session",
            growth_per_series(
                OpenAgents::with_conversation(STEPS_OF_AGENT),
                start_and_delete_session,
            ),
        ),
    ];

    println!(
        "bytes added by every {ROUNDS_PER_SERIES} times something is opened and closed: {growth:?}"
    );
    for (name, growth) in growth {
        assert!(
            growth.iter().any(|bytes| *bytes <= 0),
            "memory grows every time a {name} is opened and closed: {growth:?}"
        );
    }
}

fn growth_per_series<State>(state: State, round: fn(State) -> State) -> [i64; SERIES] {
    let run = |state, rounds| (0..rounds).fold(state, |state, _| round(state));
    let mut state = Some(run(state, WARM_UP_ROUNDS));
    std::array::from_fn(|_| {
        let before = live_bytes();
        state = state.take().map(|state| run(state, ROUNDS_PER_SERIES));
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
