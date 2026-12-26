use git_ui::changes_panel;
use performance_checks::{EditorWindow, OpenAgents, OpenEditor, Shown};
use zed_actions::{search_everywhere, search_panel};

const TYPED_TEXT: &str = "let total = ";

/// The frames are counted and not timed, so one more redraw of something shows on every machine.
/// A higher number needs a reason in the pull request that changes it here.
fn main() {
    // Runs first, because the others keep the timers from firing.
    let idle_frames = EditorWindow::with_running_timers().stay_idle();
    let window_counts = editor_window();
    let counts = [
        ("an idle window", 0, idle_frames),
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
            59,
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
    let is_window_expected = check_window(window_counts);
    assert!(
        is_expected,
        "the window redraws more or less often than before"
    );
    assert!(
        is_window_expected,
        "the editor window redraws differently: more than one look for one action is a flicker"
    );
}

fn check_window(scenarios: Vec<(&'static str, Shown, Shown)>) -> bool {
    let mut is_expected = true;
    for (name, expected, shown) in scenarios {
        println!(
            "{name}: {} frames, at most {} looks for one action",
            shown.frames, shown.looks
        );
        if shown != expected {
            is_expected = false;
            println!(
                "::error title=Different frames::{name} takes {} frames and {} looks, not {} and {}",
                shown.frames, shown.looks, expected.frames, expected.looks
            );
        }
    }
    is_expected
}

/// What the user does in the window of the editor, by the actions and keys they use, so that the
/// same scenarios measure every design of the window.
///
/// One look means that the first frame after an action already shows its result. Where it is more,
/// the window already flickered so when the scenario was added; the number must not grow.
fn editor_window() -> Vec<(&'static str, Shown, Shown)> {
    let expected = |frames, looks| Shown { frames, looks };
    let mut window = EditorWindow::open();
    assert_eq!(window.tab_count(), 20);
    let mut scenarios = Vec::new();

    window.prepare(zed_actions::project_panel::ToggleFocus);
    scenarios.push((
        "scrolling in the project tree",
        expected(10, 1),
        window.scroll_sidebar(10),
    ));
    window.prepare(changes_panel::ToggleFocus);
    scenarios.push((
        "scrolling in the list of changes",
        expected(10, 1),
        window.scroll_sidebar(10),
    ));
    scenarios.push((
        "switching the tabs of the left side",
        expected(6, 1),
        window.repeat(
            &[
                &zed_actions::project_panel::ToggleFocus,
                &changes_panel::ToggleFocus,
            ],
            3,
        ),
    ));
    // What git says about a file is loaded when its tab is first shown, which takes as long as
    // git does, so every tab is shown once before the frames are counted.
    window.repeat(&[&workspace::pane::ActivatePreviousItem::default()], 20);
    scenarios.push((
        "switching file tabs",
        expected(10, 1),
        window.repeat(&[&workspace::pane::ActivatePreviousItem::default()], 10),
    ));
    scenarios.push((
        "closing and opening the left side",
        expected(9, 2),
        window.repeat(&[&workspace::ToggleLeftDock, &workspace::ToggleLeftDock], 3),
    ));

    window.prepare(search_panel::ToggleFocus);
    window.prepare(workspace::ToggleBottomDock);
    scenarios.push((
        "opening and closing the bottom side",
        expected(12, 2),
        window.repeat(
            &[&workspace::ToggleBottomDock, &workspace::ToggleBottomDock],
            3,
        ),
    ));
    window.prepare(workspace::ToggleBottomDock);
    // As with the file tabs, what git says is loaded when its tab is first shown.
    window.repeat(
        &[
            &zed_actions::git_panel::ToggleFocus,
            &search_panel::ToggleFocus,
        ],
        1,
    );
    scenarios.push((
        "switching the tabs of the bottom side",
        expected(12, 3),
        window.repeat(
            &[
                &zed_actions::git_panel::ToggleFocus,
                &search_panel::ToggleFocus,
            ],
            3,
        ),
    ));

    window.prepare(diagnostics::Deploy);
    window.prepare(workspace::ToggleRightDock);
    scenarios.push((
        "opening and closing the right side",
        expected(9, 2),
        window.repeat(
            &[&workspace::ToggleRightDock, &workspace::ToggleRightDock],
            3,
        ),
    ));
    window.prepare(workspace::ToggleRightDock);
    assert_eq!(window.open_panels().len(), 3, "{:?}", window.open_panels());
    scenarios.push((
        "hiding all sides and showing them again",
        expected(12, 2),
        window.repeat(&[&workspace::ToggleAllDocks, &workspace::ToggleAllDocks], 3),
    ));

    window.prepare(workspace::pane::ActivateLastItem);
    scenarios.push((
        "typing with the sides open",
        expected(28, 3),
        window.type_text("let total = "),
    ));
    scenarios.push((
        "scrolling with the sides open",
        expected(10, 1),
        window.scroll_editor(10),
    ));

    scenarios.push((
        "opening and closing Search Everywhere",
        expected(12, 1),
        window.repeat(&[&search_everywhere::Toggle::default(), &menu::Cancel], 3),
    ));
    window.prepare(search_everywhere::Toggle::default());
    scenarios.push((
        "typing in Search Everywhere",
        expected(18, 2),
        window.type_text("file_0123"),
    ));
    scenarios.push((
        "switching the tabs of Search Everywhere",
        expected(12, 2),
        window.repeat(&[&search_everywhere::NextTab], 6),
    ));
    scenarios
}
