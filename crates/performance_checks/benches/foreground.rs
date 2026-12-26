use git_ui::changes_panel;
use gungraun::{
    Callgrind, EventKind, LibraryBenchmarkConfig, library_benchmark, library_benchmark_group, main,
};
use performance_checks::{ClosedEditor, EditorWindow, OpenAgents, OpenEditor};
use zed_actions::search_everywhere;

const ALLOWED_GROWTH_PERCENT: f64 = 10.0;
const TYPED_TEXT: &str = "let total = ";
const SCROLLED_FRAMES: usize = 20;
const ROWS_PER_FRAME: f64 = 3.0;
const PIXELS_PER_FRAME: f32 = 60.0;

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

#[library_benchmark]
#[bench::steps_10(args = (10), setup = OpenAgents::with_running_turn)]
#[bench::steps_400(args = (400), setup = OpenAgents::with_running_turn)]
#[bench::paragraphs_200(args = (200), setup = OpenAgents::with_long_answer)]
fn stream_answer(mut agents: OpenAgents) -> OpenAgents {
    agents.stream(20);
    agents
}

#[library_benchmark]
#[bench::steps_10(args = (10), setup = OpenAgents::with_running_turn)]
#[bench::steps_400(args = (400), setup = OpenAgents::with_running_turn)]
fn edit_files(mut agents: OpenAgents) -> OpenAgents {
    agents.edit_files(10);
    agents
}

#[library_benchmark]
#[bench::steps_10(args = (10), setup = OpenAgents::with_running_turn)]
#[bench::steps_400(args = (400), setup = OpenAgents::with_running_turn)]
fn type_in_composer(mut agents: OpenAgents) -> OpenAgents {
    agents.type_text(TYPED_TEXT);
    agents
}

#[library_benchmark]
#[bench::steps_10(args = (10), setup = OpenAgents::with_still_conversation)]
#[bench::steps_400(args = (400), setup = OpenAgents::with_still_conversation)]
fn scroll_conversation(mut agents: OpenAgents) -> OpenAgents {
    agents.scroll(SCROLLED_FRAMES, -PIXELS_PER_FRAME);
    agents
}

#[library_benchmark]
#[bench::stored_10(args = (10), setup = OpenAgents::with_stored_sessions)]
#[bench::stored_1000(args = (1_000), setup = OpenAgents::with_stored_sessions)]
fn switch_sessions(mut agents: OpenAgents) -> OpenAgents {
    agents.switch_sessions(10);
    agents
}

fn window_with_tree() -> EditorWindow {
    let mut window = EditorWindow::open();
    window.prepare(zed_actions::project_panel::ToggleFocus);
    window
}

fn window_with_changes() -> EditorWindow {
    let mut window = EditorWindow::open();
    window.prepare(changes_panel::ToggleFocus);
    window
}

fn window_with_search() -> EditorWindow {
    let mut window = EditorWindow::open();
    window.prepare(search_everywhere::Toggle::default());
    window
}

#[library_benchmark]
#[bench::tree(args = (), setup = window_with_tree)]
#[bench::changes(args = (), setup = window_with_changes)]
fn scroll_sidebar(mut window: EditorWindow) -> EditorWindow {
    window.scroll_sidebar(SCROLLED_FRAMES);
    window
}

#[library_benchmark]
#[bench::tabs_20(args = (), setup = window_with_tree)]
fn switch_file_tabs(mut window: EditorWindow) -> EditorWindow {
    window.repeat(&[&workspace::pane::ActivatePreviousItem::default()], 10);
    window
}

#[library_benchmark]
#[bench::left_and_all(args = (), setup = window_with_tree)]
fn toggle_sides(mut window: EditorWindow) -> EditorWindow {
    window.repeat(&[&workspace::ToggleLeftDock, &workspace::ToggleLeftDock], 3);
    window.repeat(&[&workspace::ToggleAllDocks, &workspace::ToggleAllDocks], 3);
    window
}

#[library_benchmark]
#[bench::tree(args = (), setup = window_with_tree)]
fn type_in_window(mut window: EditorWindow) -> EditorWindow {
    window.prepare(workspace::pane::ActivateLastItem);
    window.type_text(TYPED_TEXT);
    window
}

#[library_benchmark]
#[bench::files_2000(args = (), setup = window_with_search)]
fn search_in_everything(mut window: EditorWindow) -> EditorWindow {
    window.type_text("file_0123");
    window
}

library_benchmark_group!(
    name = window,
    benchmarks = [
        scroll_sidebar,
        switch_file_tabs,
        toggle_sides,
        type_in_window,
        search_in_everything
    ]
);

library_benchmark_group!(
    name = file,
    benchmarks = [open_file, type_in_file, scroll_file]
);

library_benchmark_group!(
    name = diff,
    benchmarks = [open_diff, type_in_diff, scroll_diff]
);

library_benchmark_group!(
    name = agents,
    benchmarks = [
        stream_answer,
        edit_files,
        type_in_composer,
        scroll_conversation,
        switch_sessions
    ]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .pass_through_env("HOME")
        .tool(
            Callgrind::with_args(["--cache-sim=no"])
                .soft_limits([(EventKind::Ir, ALLOWED_GROWTH_PERCENT)])
        ),
    library_benchmark_groups = [file, diff, agents, window]
);
