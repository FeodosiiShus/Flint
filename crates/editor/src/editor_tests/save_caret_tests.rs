//! A save that formats must not move a caret at the end of the file behind the
//! final newline it adds, and an unasked-for save (idle, switching away) must
//! not remove the spaces in front of a caret. See #588 and #589.

use super::*;
use pretty_assertions::assert_eq;
use std::sync::atomic::{AtomicUsize, Ordering};

fn formatting_capabilities() -> lsp::ServerCapabilities {
    lsp::ServerCapabilities {
        document_formatting_provider: Some(lsp::OneOf::Left(true)),
        document_range_formatting_provider: Some(lsp::OneOf::Left(true)),
        ..Default::default()
    }
}

/// Idle autosave after 15 seconds, like the default settings. The delayed
/// autosave is off, so nothing writes the file between typing and the idle
/// save.
fn idle_autosave_every_15_seconds(cx: &mut EditorLspTestContext) {
    cx.update(|_, cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(settings::AutosaveSetting::OnWindowChange);
                settings.workspace.autosave_when_idle = Some(settings::AutosaveWhenIdleContent {
                    enabled: Some(true),
                    seconds: Some(15),
                });
            });
        });
    });
}

fn fake_fs(cx: &mut EditorLspTestContext) -> Arc<FakeFs> {
    cx.update_workspace(|workspace, _, cx| workspace.project().read(cx).fs().as_fake())
}

fn saved_file_path() -> std::path::PathBuf {
    EditorLspTestContext::root_path().join("dir/file.rs")
}

async fn load_saved_file(cx: &mut EditorLspTestContext) -> String {
    fake_fs(cx)
        .load(&saved_file_path())
        .await
        .expect("the saved file reads back")
}

fn idle_save(cx: &mut EditorLspTestContext) {
    cx.executor().advance_clock(Duration::from_secs(15));
    cx.run_until_parked();
}

/// Counts formatting requests and answers them without changing anything, so a
/// test can tell the language server really formatted the file.
fn count_formatting_requests(cx: &mut EditorLspTestContext) -> Arc<AtomicUsize> {
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    cx.set_request_handler::<lsp::request::Formatting, _, _>(move |_, _, _| {
        let counted = counted.clone();
        async move {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }
    });
    requests
}

// #588: stopping typing at the end of a file lets the idle save add the final
// newline. The caret belongs behind the typed text, not behind the newline.
#[gpui::test]
async fn test_idle_save_keeps_caret_at_the_end_of_the_file(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("\nˇ");
    cx.simulate_input("// one two");
    idle_save(&mut cx);

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the idle save ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "\n// one two\n");
    cx.assert_editor_state("\n// one twoˇ\n");

    cx.simulate_input(" three");
    cx.assert_editor_state("\n// one two threeˇ\n");
    assert_eq!(load_saved_file(&mut cx).await, "\n// one two\n");
}

// #588 with an explicit save: ⌘S formats too, and the same final newline is
// added. Unlike the idle save, ⌘S still removes trailing spaces.
#[gpui::test]
async fn test_save_keeps_caret_at_the_end_of_the_file(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);

    cx.set_state("\nˇ");
    cx.simulate_input("// one two ");
    cx.dispatch_action(workspace::Save { save_intent: None });
    cx.run_until_parked();

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the explicit save ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "\n// one two\n");
    cx.assert_editor_state("\n// one twoˇ\n");

    cx.simulate_input("three");
    cx.assert_editor_state("\n// one twothreeˇ\n");
}

// #588 with CRLF: the idle save adds a CRLF final newline, and the caret stays
// in front of it.
#[gpui::test]
async fn test_idle_save_keeps_caret_at_the_end_of_a_crlf_file(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.line_ending =
            Some(language::language_settings::LineEndingSetting::EnforceCrlf);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("\nˇ");
    cx.simulate_input("// one two");
    idle_save(&mut cx);

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the idle save ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "\r\n// one two\r\n");
    cx.assert_editor_state("\n// one twoˇ\n");

    cx.simulate_input(" three");
    cx.assert_editor_state("\n// one two threeˇ\n");
}

// #588 and #589 together: at the end of a file the save both adds the final
// newline and would remove the space in front of the caret. Neither may
// happen to an unasked-for save.
#[gpui::test]
async fn test_idle_save_keeps_the_caret_and_its_space_at_the_end_of_the_file(
    cx: &mut TestAppContext,
) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("\nˇ");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the idle save ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "\n// one two \n");
    cx.assert_editor_state("\n// one two ˇ\n");

    cx.simulate_input("three");
    cx.assert_editor_state("\n// one two threeˇ\n");
}

// #589: a space typed at the end of a line survives the idle save because the
// caret is still behind it. Once the caret has left the line, the next idle
// save removes the space as before.
#[gpui::test]
async fn test_idle_save_keeps_the_space_in_front_of_the_caret(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the idle save ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "// one two \n");
    cx.assert_editor_state("// one twoˇ \n");

    cx.simulate_input("three");
    cx.assert_editor_state("// one two threeˇ\n");

    cx.dispatch_action(workspace::Save { save_intent: None });
    cx.run_until_parked();
    cx.dispatch_action(MoveDown);
    cx.assert_editor_state("// one two three\nˇ");

    idle_save(&mut cx);
    assert_eq!(load_saved_file(&mut cx).await, "// one two three\n");
    cx.assert_editor_state("// one two three\nˇ");
    assert_eq!(format_requests.load(Ordering::SeqCst), 2);
}

// #589 with several carets: every line with a caret keeps its spaces, and a
// line without one is trimmed in the same save.
#[gpui::test]
async fn test_idle_save_keeps_the_spaces_of_every_caret_line(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("firstˇ\nsecondˇ\nthird  \n");
    cx.simulate_input("  ");
    idle_save(&mut cx);

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the idle save ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "first  \nsecond  \nthird\n");
    cx.assert_editor_state("first  ˇ\nsecond  ˇ\nthird\n");

    cx.simulate_input("y");
    cx.assert_editor_state("first  xyˇ\nsecond  xyˇ\nthird\n");
}

// #589 with a language server formatter that removes trailing spaces itself:
// the idle save keeps the caret's space even then. The local trim is off, so
// only the formatter can remove the space. The formatter sees `// one two \nnext\n`
// because the final newline is already there, and deletes the space at
// position 10.
#[gpui::test]
async fn test_idle_save_keeps_caret_spaces_from_a_language_server_formatter(
    cx: &mut TestAppContext,
) {
    init_test(cx, |settings| {
        settings.defaults.remove_trailing_whitespace_on_save = Some(false);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = Arc::new(AtomicUsize::new(0));
    {
        let counted = format_requests.clone();
        cx.set_request_handler::<lsp::request::Formatting, _, _>(move |_, _, _| {
            let counted = counted.clone();
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok(Some(vec![lsp::TextEdit::new(
                    lsp::Range::new(lsp::Position::new(0, 10), lsp::Position::new(0, 11)),
                    String::new(),
                )]))
            }
        });
    }
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇnext\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the language server really formatted the file"
    );
    assert_eq!(load_saved_file(&mut cx).await, "// one two \nnext\n");
    cx.assert_editor_state("// one two ˇ\nnext\n");

    cx.simulate_input("three");
    cx.assert_editor_state("// one two threeˇ\nnext\n");
}

// #589 on switching away: deactivating the window saves like the idle save, so
// the caret's space survives it too.
#[gpui::test]
async fn test_switching_away_keeps_the_space_in_front_of_the_caret(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\n");
    cx.simulate_input("// one two ");
    cx.deactivate_window();
    cx.run_until_parked();

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "switching away ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "// one two \n");
    cx.assert_editor_state("// one twoˇ \n");

    cx.simulate_input("three");
    cx.assert_editor_state("// one two threeˇ\n");
}

// #588 and #589 with multi-byte text at the end of the file: no index inside
// a character, and the caret and its space survive the idle save.
#[gpui::test]
async fn test_idle_save_keeps_caret_after_cyrillic_and_an_emoji(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("\nˇ");
    cx.simulate_input("// один два 🦀 ");
    idle_save(&mut cx);

    assert_eq!(
        format_requests.load(Ordering::SeqCst),
        1,
        "the idle save ran through the formatter"
    );
    assert_eq!(load_saved_file(&mut cx).await, "\n// один два 🦀 \n");
    cx.assert_editor_state("\n// один два 🦀ˇ \n");

    cx.simulate_input("три");
    cx.assert_editor_state("\n// один два 🦀 триˇ\n");
}
