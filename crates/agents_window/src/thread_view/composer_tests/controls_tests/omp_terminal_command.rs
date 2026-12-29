use super::*;

const LONG_TERMINAL_GOAL: &str =
    "/goal All tests in tests/cart pass and the README describes the discount rules";

fn clipboard_note_is_shown(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, cx| {
        view.thread.read(cx).entries.iter().any(|entry| {
            matches!(
                entry,
                ThreadEntry::Notice { text, kind }
                    if !kind.is_error()
                        && text.contains("clipboard")
                        && text.contains("paste")
            )
        })
    })
}

#[gpui::test]
async fn terminal_only_commands_are_copied_for_omps_terminal(cx: &mut TestAppContext) {
    let app_state = init(cx);
    for command in [
        LONG_TERMINAL_GOAL,
        "/guided-goal Make the discount tests pass before the README is rewritten",
        "/open /code/app/README.md",
    ] {
        let (_launcher, cli, view, cx) = open_omp(&app_state, cx);
        cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
        cx.simulate_input(command);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.write_to_clipboard(ClipboardItem::new_string("old clipboard".to_string()));
        click_at(cx, "omp-open-terminal");
        assert_eq!(copied(cx).as_deref(), Some(command), "{command}");
        assert_eq!(
            cli.terminals.lock().len(),
            1,
            "{command} opens omp's terminal"
        );
        assert!(
            clipboard_note_is_shown(&view, cx),
            "{command} tells the user the command is ready to paste"
        );
    }
}

#[gpui::test]
async fn continuing_in_the_terminal_without_a_typed_command_keeps_the_clipboard(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let (_launcher, cli, view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
    cx.write_to_clipboard(ClipboardItem::new_string("keep this".to_string()));
    press_composer_menu(cx, "Continue in omp's terminal…");
    assert_eq!(copied(cx).as_deref(), Some("keep this"));
    assert_eq!(cli.terminals.lock().len(), 1);
    assert!(!clipboard_note_is_shown(&view, cx));
}

#[gpui::test]
async fn a_later_continuation_does_not_copy_the_command_of_an_earlier_one(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, cli, view, cx) = open_omp(&app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
    cx.simulate_input(LONG_TERMINAL_GOAL);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    click_at(cx, "omp-open-terminal");
    assert_eq!(copied(cx).as_deref(), Some(LONG_TERMINAL_GOAL));
    click_at(cx, "omp-pick-up");
    cx.write_to_clipboard(ClipboardItem::new_string("later clipboard".to_string()));
    press_composer_menu(cx, "Continue in omp's terminal…");
    assert_eq!(copied(cx).as_deref(), Some("later clipboard"));
    assert_eq!(cli.terminals.lock().len(), 2);
    let continuation_notice = view.read_with(cx, |view, cx| {
        view.thread.read(cx).entries.iter().rev().find_map(|entry| {
            if let ThreadEntry::Notice { text, kind } = entry
                && !kind.is_error()
                && text.starts_with("Continued in omp's terminal.")
            {
                Some(text.to_string())
            } else {
                None
            }
        })
    });
    let continuation_notice = continuation_notice.expect("the continuation says so");
    assert!(
        !continuation_notice.contains("clipboard"),
        "{continuation_notice}"
    );
}
