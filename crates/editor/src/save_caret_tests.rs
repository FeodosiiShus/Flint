//! A save that formats must not move a caret at the end of the file behind the
//! final newline it adds, and an unasked-for save (idle, switching away) must
//! not remove the spaces in front of a caret. See #588 and #589.

use crate::{
    MoveDown, Redo, Undo, editor_tests::init_test,
    test::editor_lsp_test_context::EditorLspTestContext,
};
use fs::Fs as _;
use gpui::{TestAppContext, UpdateGlobal as _};
use pretty_assertions::assert_eq;
use project::FakeFs;
use settings::SettingsStore;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{sync::Arc, time::Duration};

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
    cx.assert_editor_state("// one two ˇ\n");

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

    cx.simulate_input("xy");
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

    cx.set_state("ˇ\nnext\n");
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
    cx.assert_editor_state("// one two ˇ\n");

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
    cx.assert_editor_state("\n// один два 🦀 ˇ\n");

    cx.simulate_input("три");
    cx.assert_editor_state("\n// один два 🦀 триˇ\n");
}

// Undoing the idle save brings back the text and the caret as they were before
// it, in one step with the format.
#[gpui::test]
async fn test_undo_after_idle_save_restores_text_and_caret(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("\nˇ");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);
    cx.assert_editor_state("\n// one two ˇ\n");

    cx.dispatch_action(Undo);
    cx.run_until_parked();
    cx.assert_editor_state("\n// one two ˇ");

    cx.dispatch_action(Redo);
    cx.run_until_parked();
    assert_eq!(cx.buffer_text(), "\n// one two \n");
    cx.assert_editor_state("\n// one two ˇ\n");
}

// An explicit save still removes trailing spaces in front of a caret in the
// middle of the file, because the user asked for that save.
#[gpui::test]
async fn test_save_removes_the_space_in_front_of_the_caret(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);

    cx.set_state("ˇ\nnext\n");
    cx.simulate_input("// one two ");
    cx.dispatch_action(workspace::Save { save_intent: None });
    cx.run_until_parked();

    assert_eq!(format_requests.load(Ordering::SeqCst), 1);
    assert_eq!(load_saved_file(&mut cx).await, "// one two\nnext\n");
    cx.assert_editor_state("// one twoˇ\nnext\n");
}

// A formatter that rewrites the caret's line: nothing is put back.
#[gpui::test]
async fn test_idle_save_does_not_put_spaces_back_on_a_rewritten_line(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.remove_trailing_whitespace_on_save = Some(false);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    cx.set_request_handler::<lsp::request::Formatting, _, _>(move |_, _, _| async move {
        Ok(Some(vec![lsp::TextEdit::new(
            lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 11)),
            "rewritten".to_string(),
        )]))
    });
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\nnext\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(load_saved_file(&mut cx).await, "rewritten\nnext\n");
    cx.assert_editor_state("rewrittenˇ\nnext\n");
}

// Text typed while the formatter runs is not changed by putting the spaces
// back: the format is dropped for the edited buffer and the typed text stays.
#[gpui::test]
async fn test_text_typed_while_formatting_is_not_changed(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.remove_trailing_whitespace_on_save = Some(false);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let started = Arc::new(AtomicUsize::new(0));
    let (release_tx, release_rx) = futures::channel::oneshot::channel();
    let mut release_rx = Some(release_rx);
    {
        let started = started.clone();
        cx.set_request_handler::<lsp::request::Formatting, _, _>(move |_, _, _| {
            started.fetch_add(1, Ordering::SeqCst);
            let release_rx = release_rx.take();
            async move {
                if let Some(release_rx) = release_rx {
                    release_rx.await.ok();
                }
                Ok(Some(vec![lsp::TextEdit::new(
                    lsp::Range::new(lsp::Position::new(0, 10), lsp::Position::new(0, 11)),
                    String::new(),
                )]))
            }
        });
    }
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\nnext\n");
    cx.simulate_input("// one two ");
    // Second by second, so that the save stops while the formatter still runs:
    // advancing further would let the format time out.
    for _ in 0..30 {
        if started.load(Ordering::SeqCst) == 0 {
            cx.executor().advance_clock(Duration::from_secs(1));
        }
    }
    assert_eq!(
        started.load(Ordering::SeqCst),
        1,
        "the formatter is running"
    );
    assert_eq!(load_saved_file(&mut cx).await, "", "the save waits for it");
    cx.update_editor(|editor, window, cx| {
        editor.handle_input("!", window, cx);
    });
    assert!(release_tx.send(()).is_ok(), "the formatter still waits");
    cx.run_until_parked();

    cx.assert_editor_state("// one two !ˇ\nnext\n");
    assert_eq!(load_saved_file(&mut cx).await, "// one two !\nnext\n");
}

// format_on_save limited to modified lines, with no git diff available to
// limit by: formatting is skipped and the caret line is left alone.
#[gpui::test]
async fn test_modifications_format_on_save_without_a_diff_keeps_the_caret_line(
    cx: &mut TestAppContext,
) {
    init_test(cx, |settings| {
        settings.defaults.format_on_save =
            Some(language::language_settings::FormatOnSave::Modifications);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(format_requests.load(Ordering::SeqCst), 0);
    assert_eq!(load_saved_file(&mut cx).await, "// one two \n");
    cx.assert_editor_state("// one two ˇ\n");
}

// format_on_save limited to modified lines when a diff is available but
// empty: nothing is formatted and the caret's space survives the save.
// (The fallback to whole-file formatting applies only when no diff is
// available at all, which this test context, with its empty repository,
// does not produce.)
#[gpui::test]
async fn test_modifications_if_available_with_an_empty_diff_keeps_the_caret_space(
    cx: &mut TestAppContext,
) {
    init_test(cx, |settings| {
        settings.defaults.format_on_save =
            Some(language::language_settings::FormatOnSave::ModificationsIfAvailable);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(format_requests.load(Ordering::SeqCst), 0);
    assert_eq!(load_saved_file(&mut cx).await, "// one two \n");
    cx.assert_editor_state("// one two ˇ\n");
}

/// Answers every formatting request with these edits, given as start line and
/// column, end line and column, and the new text.
fn format_with(
    cx: &mut EditorLspTestContext,
    edits: &'static [(u32, u32, u32, u32, &'static str)],
) {
    cx.set_request_handler::<lsp::request::Formatting, _, _>(move |_, _, _| async move {
        Ok(Some(
            edits
                .iter()
                .map(|&(start_line, start, end_line, end, text)| {
                    lsp::TextEdit::new(
                        lsp::Range::new(
                            lsp::Position::new(start_line, start),
                            lsp::Position::new(end_line, end),
                        ),
                        text.to_string(),
                    )
                })
                .collect(),
        ))
    });
}

// A formatter that changes something next to the caret's spaces: only what is
// missing comes back, and nothing comes back once the caret's line is gone.
#[gpui::test]
async fn test_idle_save_puts_back_only_what_the_formatter_removed(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.remove_trailing_whitespace_on_save = Some(false);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    idle_autosave_every_15_seconds(&mut cx);

    let cases: [(&'static [(u32, u32, u32, u32, &'static str)], &str, &str); 3] = [
        // One of two spaces is removed.
        (
            &[(0, 10, 0, 11, "")],
            "// one two  \nnext\n",
            "// one two  ˇ\nnext\n",
        ),
        // A line is added above.
        (
            &[(0, 0, 0, 0, "// header\n")],
            "// header\n// one two  \nnext\n",
            "// header\n// one two  ˇ\nnext\n",
        ),
        // The caret's line is deleted.
        (&[(0, 0, 1, 0, "")], "next\n", "ˇnext\n"),
    ];
    for (edits, saved, state) in cases {
        format_with(&mut cx, edits);
        cx.set_state("ˇ\nnext\n");
        cx.simulate_input("// one two  ");
        idle_save(&mut cx);

        assert_eq!(load_saved_file(&mut cx).await, saved);
        cx.assert_editor_state(state);
    }
}

// A formatter that adds lines above a caret at the end of the file: the caret
// still stays in front of the final newline.
#[gpui::test]
async fn test_idle_save_keeps_the_end_caret_when_lines_are_added_above(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    format_with(&mut cx, &[(0, 0, 0, 0, "// header\n")]);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("\nˇ");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(load_saved_file(&mut cx).await, "// header\n\n// one two \n");
    cx.assert_editor_state("// header\n\n// one two ˇ\n");
}

// The language server fails after the spaces were already trimmed.
#[gpui::test]
async fn test_idle_save_keeps_the_caret_space_when_formatting_fails(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    cx.set_request_handler::<lsp::request::Formatting, _, _>(move |_, _, _| async move {
        Err(anyhow::anyhow!("the formatter broke"))
    });
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\nnext\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(load_saved_file(&mut cx).await, "// one two \nnext\n");
    cx.assert_editor_state("// one two ˇ\nnext\n");
}

// Once the caret has left the line, the next save that formats removes the
// space.
#[gpui::test]
async fn test_idle_save_removes_the_space_after_the_caret_left_the_line(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let format_requests = count_formatting_requests(&mut cx);
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\nnext\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);
    assert_eq!(load_saved_file(&mut cx).await, "// one two \nnext\n");

    cx.dispatch_action(MoveDown);
    cx.simulate_input("!");
    idle_save(&mut cx);

    assert_eq!(format_requests.load(Ordering::SeqCst), 2);
    assert!(load_saved_file(&mut cx).await.starts_with("// one two\n"));
    assert!(cx.buffer_text().starts_with("// one two\n"));
}

// Several carets typing at once, one of them at the end of the file.
#[gpui::test]
async fn test_idle_save_keeps_several_carets_with_one_at_the_end(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("firstˇ\nsecond\nˇ");
    cx.simulate_input("x ");
    idle_save(&mut cx);

    assert_eq!(load_saved_file(&mut cx).await, "firstx \nsecond\nx \n");
    cx.assert_editor_state("firstx ˇ\nsecond\nx ˇ\n");

    cx.simulate_input("y");
    cx.assert_editor_state("firstx yˇ\nsecond\nx yˇ\n");
}

// #589 with CRLF line endings.
#[gpui::test]
async fn test_idle_save_keeps_the_caret_space_in_a_crlf_file(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.line_ending =
            Some(language::language_settings::LineEndingSetting::EnforceCrlf);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\nnext\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(load_saved_file(&mut cx).await, "// one two \r\nnext\r\n");
    cx.assert_editor_state("// one two ˇ\nnext\n");
}

// format_on_save limited to modified lines, with a line that really is
// formatted: the caret line keeps its space.
#[gpui::test]
async fn test_modifications_format_on_save_keeps_the_caret_space(cx: &mut TestAppContext) {
    init_test(cx, |settings| {
        settings.defaults.format_on_save =
            Some(language::language_settings::FormatOnSave::Modifications);
    });
    let mut cx = EditorLspTestContext::new_rust(formatting_capabilities(), cx).await;
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    cx.set_request_handler::<lsp::request::RangeFormatting, _, _>(move |_, _, _| {
        counted.fetch_add(1, Ordering::SeqCst);
        async move { Ok(None) }
    });
    idle_autosave_every_15_seconds(&mut cx);

    cx.set_state("ˇ\nnext\n");
    cx.set_head_text("\nnext\n");
    cx.set_index_text("\nnext\n");
    cx.simulate_input("// one two ");
    idle_save(&mut cx);

    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert_eq!(load_saved_file(&mut cx).await, "// one two \nnext\n");
    cx.assert_editor_state("// one two ˇ\nnext\n");
}
