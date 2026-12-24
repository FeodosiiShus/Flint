use gungraun::{
    Callgrind, EventKind, LibraryBenchmarkConfig, library_benchmark, library_benchmark_group, main,
};
use performance_checks::{ClosedEditor, OpenEditor};

const ALLOWED_GROWTH_PERCENT: f64 = 10.0;
const TYPED_TEXT: &str = "let total = ";
const SCROLLED_FRAMES: usize = 20;
const ROWS_PER_FRAME: f64 = 3.0;

#[library_benchmark]
#[bench::lines_1k(args = (1_000), setup = ClosedEditor::with_file)]
#[bench::lines_50k(args = (50_000), setup = ClosedEditor::with_file)]
fn open_file(editor: ClosedEditor) -> OpenEditor {
    editor.open()
}

#[library_benchmark]
#[bench::lines_1k(args = (1_000), setup = OpenEditor::with_file)]
#[bench::lines_50k(args = (50_000), setup = OpenEditor::with_file)]
fn type_in_file(mut editor: OpenEditor) -> OpenEditor {
    editor.type_text(TYPED_TEXT);
    editor
}

#[library_benchmark]
#[bench::lines_1k(args = (1_000), setup = OpenEditor::with_file)]
#[bench::lines_50k(args = (50_000), setup = OpenEditor::with_file)]
fn scroll_file(mut editor: OpenEditor) -> OpenEditor {
    editor.scroll(SCROLLED_FRAMES, ROWS_PER_FRAME);
    editor
}

#[library_benchmark]
#[bench::files_10(args = (10, 400), setup = ClosedEditor::with_diff)]
#[bench::files_300(args = (300, 400), setup = ClosedEditor::with_diff)]
fn open_diff(editor: ClosedEditor) -> OpenEditor {
    editor.open()
}

#[library_benchmark]
#[bench::files_10(args = (10, 400), setup = OpenEditor::with_diff)]
#[bench::files_300(args = (300, 400), setup = OpenEditor::with_diff)]
fn type_in_diff(mut editor: OpenEditor) -> OpenEditor {
    editor.type_text(TYPED_TEXT);
    editor
}

#[library_benchmark]
#[bench::files_10(args = (10, 400), setup = OpenEditor::with_diff)]
#[bench::files_300(args = (300, 400), setup = OpenEditor::with_diff)]
fn scroll_diff(mut editor: OpenEditor) -> OpenEditor {
    editor.scroll(SCROLLED_FRAMES, ROWS_PER_FRAME);
    editor
}

library_benchmark_group!(
    name = file,
    benchmarks = [open_file, type_in_file, scroll_file]
);

library_benchmark_group!(
    name = diff,
    benchmarks = [open_diff, type_in_diff, scroll_diff]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .pass_through_env("HOME")
        .tool(
            Callgrind::with_args(["--cache-sim=no"])
                .soft_limits([(EventKind::Ir, ALLOWED_GROWTH_PERCENT)])
        ),
    library_benchmark_groups = [file, diff]
);
