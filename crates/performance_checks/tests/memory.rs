use bench_metrics::{CountingAllocator, allocation_stats};
use performance_checks::ClosedEditor;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator::new(std::alloc::System);

const WARM_UP_ROUNDS: usize = 40;
const SERIES: usize = 8;
const ROUNDS_PER_SERIES: usize = 20;

fn main() {
    let growth = [
        ("file", ClosedEditor::with_file(2_000)),
        ("diff", ClosedEditor::with_diff(20, 400)),
    ]
    .map(|(name, editor)| (name, growth_per_series(editor)));

    println!(
        "bytes added by every {ROUNDS_PER_SERIES} times an editor is opened and closed: {growth:?}"
    );
    for (name, growth) in growth {
        assert!(
            growth.iter().any(|bytes| *bytes <= 0),
            "memory grows every time a {name} is opened and closed: {growth:?}"
        );
    }
}

fn growth_per_series(editor: ClosedEditor) -> [i64; SERIES] {
    let mut editor = Some(open_and_close(editor, WARM_UP_ROUNDS));
    std::array::from_fn(|_| {
        let before = live_bytes();
        editor = editor
            .take()
            .map(|editor| open_and_close(editor, ROUNDS_PER_SERIES));
        live_bytes() - before
    })
}

fn open_and_close(editor: ClosedEditor, rounds: usize) -> ClosedEditor {
    (0..rounds).fold(editor, |editor, _| {
        let mut editor = editor.open();
        editor.scroll(5, 10.0);
        editor.close()
    })
}

fn live_bytes() -> i64 {
    allocation_stats()
        .expect("the counting allocator is installed")
        .live_bytes()
}
