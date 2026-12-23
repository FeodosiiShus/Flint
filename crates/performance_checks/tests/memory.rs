use bench_metrics::{CountingAllocator, allocation_stats};
use performance_checks::ClosedEditor;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator::new(std::alloc::System);

const WARM_UP_ROUNDS: usize = 20;
const MEASURED_ROUNDS: usize = 100;
const ALLOWED_BYTES_PER_ROUND: i64 = 1024;

fn main() {
    let bytes_per_round = [
        ("file", ClosedEditor::with_file(2_000)),
        ("diff", ClosedEditor::with_diff(20, 400)),
    ]
    .map(|(name, editor)| (name, bytes_kept_per_round(editor)));

    println!("bytes kept every time an editor is opened and closed: {bytes_per_round:?}");
    assert!(
        bytes_per_round
            .iter()
            .all(|(_, bytes)| *bytes <= ALLOWED_BYTES_PER_ROUND),
        "opening and closing an editor leaks memory: {bytes_per_round:?}"
    );
}

fn bytes_kept_per_round(editor: ClosedEditor) -> i64 {
    let editor = open_and_close(editor, WARM_UP_ROUNDS);
    let before = live_bytes();
    let editor = open_and_close(editor, MEASURED_ROUNDS);
    let kept = live_bytes() - before;
    drop(editor);
    kept / MEASURED_ROUNDS as i64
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
