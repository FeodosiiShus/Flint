use performance_checks::{OpenAgents, OpenEditor};

const TYPED_TEXT: &str = "let total = ";

/// The frames are counted and not timed, so one more redraw of something shows on every machine.
/// A higher number needs a reason in the pull request that changes it here.
fn main() {
    let counts = [
        (
            "typing in a file",
            36,
            OpenEditor::with_file(1_000).type_text(TYPED_TEXT),
        ),
        (
            "scrolling in a file",
            50,
            OpenEditor::with_file(1_000).scroll(20, 3.0),
        ),
        (
            "typing in a diff",
            36,
            OpenEditor::with_diff(10, 400).type_text(TYPED_TEXT),
        ),
        (
            "scrolling in a diff",
            40,
            OpenEditor::with_diff(10, 400).scroll(20, 3.0),
        ),
        (
            "typing to an agent",
            24,
            OpenAgents::with_running_turn(10).type_text(TYPED_TEXT),
        ),
        (
            "an answer that is being written",
            60,
            OpenAgents::with_running_turn(10).stream(20),
        ),
        (
            "an agent that edits files",
            30,
            OpenAgents::with_running_turn(10).edit_files(10),
        ),
        (
            "scrolling in a conversation",
            40,
            OpenAgents::with_still_conversation(10).scroll(20, -60.0),
        ),
        (
            "switching between sessions",
            29,
            OpenAgents::with_stored_sessions(10).switch_sessions(10),
        ),
    ];

    let mut is_expected = true;
    for (name, expected, count) in counts {
        println!("{name}: {count} frames");
        if count != expected {
            is_expected = false;
            println!(
                "::error title=Different number of frames::{name} takes {count} frames, not {expected}"
            );
        }
    }
    assert!(
        is_expected,
        "the window redraws more or less often than before"
    );
}
