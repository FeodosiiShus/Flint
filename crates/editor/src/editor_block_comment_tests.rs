use crate::editor_tests::init_test;
use crate::test::editor_test_context::EditorTestContext;
use crate::{ToggleBlockComments, ToggleComments, actions::Newline};
use gpui::TestAppContext;
use indoc::indoc;
use language::{BlockCommentConfig, Language, LanguageConfig};
use std::sync::Arc;

async fn setup_rust_context(cx: &mut TestAppContext) -> EditorTestContext {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;

    let rust_language = Arc::new(Language::new(
        LanguageConfig {
            name: "Rust".into(),
            block_comment: Some(BlockCommentConfig {
                start: "/* ".into(),
                prefix: "".into(),
                end: " */".into(),
                tab_size: 0,
            }),
            ..Default::default()
        },
        Some(tree_sitter_rust::LANGUAGE.into()),
    ));

    cx.language_registry().add(rust_language.clone());
    cx.update_buffer(|buffer, cx| {
        buffer.set_language(Some(rust_language), cx);
    });

    cx
}

// The two tests below use nodes longer than the 16 KiB around the cursor that syntax queries were
// limited to.
#[gpui::test]
async fn test_toggle_comments_inside_a_long_jsx_element(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;
    let language = languages::language("tsx", tree_sitter_typescript::LANGUAGE_TSX.into());
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(language), cx));

    let items = "      <Item />\n".repeat(700);
    let start = "export function List() {\n  return (\n    <div>\n";
    let end = "    </div>\n  );\n}\n";
    cx.set_state(&format!("{start}{items}      <Laˇst />\n{items}{end}"));
    cx.run_until_parked();

    cx.dispatch_action(ToggleComments::default());
    cx.assert_editor_state(&format!(
        "{start}{items}      {{/*<Laˇst />*/}}\n{items}{end}"
    ));

    cx.dispatch_action(ToggleComments::default());
    cx.assert_editor_state(&format!("{start}{items}      <Laˇst />\n{items}{end}"));
}

#[gpui::test]
async fn test_newline_at_the_edges_of_a_long_block(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    let mut cx = EditorTestContext::new(cx).await;
    let language = languages::language("rust", tree_sitter_rust::LANGUAGE.into());
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(language), cx));

    let body = "    fn method(&self) {}\n".repeat(1000);
    cx.set_state(&format!("impl Long {{ˇ\n{body}}}\n"));
    cx.run_until_parked();
    cx.dispatch_action(Newline);
    cx.run_until_parked();
    cx.assert_editor_state(&format!("impl Long {{\n    ˇ\n{body}}}\n"));

    let body = body.trim_end();
    cx.set_state(&format!("impl Long {{\n{body}ˇ}}\n"));
    cx.run_until_parked();
    cx.dispatch_action(Newline);
    cx.run_until_parked();
    cx.assert_editor_state(&format!("impl Long {{\n{body}\nˇ}}\n"));
}

#[gpui::test]
async fn test_toggle_block_comments(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state(indoc! {"
        fn main() {
            let x = «1ˇ» + 2;
        }
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        fn main() {
            let x = «/* 1 */ˇ» + 2;
        }
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        fn main() {
            let x = «1ˇ» + 2;
        }
    "});
}

#[gpui::test]
async fn test_toggle_block_comments_with_selection(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state(indoc! {"
        fn main() {
            «let x = 1 + 2;ˇ»
        }
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        fn main() {
            «/* let x = 1 + 2; */ˇ»
        }
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        fn main() {
            «let x = 1 + 2;ˇ»
        }
    "});
}

#[gpui::test]
async fn test_toggle_block_comments_multiline(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state(indoc! {"
        «fn main() {
            let x = 1;
        }ˇ»
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        «/* fn main() {
            let x = 1;
        } */ˇ»
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        «fn main() {
            let x = 1;
        }ˇ»
    "});
}

#[gpui::test]
async fn test_toggle_block_comments_cursor_inside(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state(indoc! {"
            fn main() {
                let x = /* 1ˇ */ + 2;
            }
        "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
            fn main() {
                let x = 1ˇ + 2;
            }
        "});
}

#[gpui::test]
async fn test_toggle_block_comments_multiple_cursors(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state(indoc! {"
            fn main() {
                let x = «1ˇ» + 2;
                let y = «3ˇ» + 4;
            }
        "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
            fn main() {
                let x = «/* 1 */ˇ» + 2;
                let y = «/* 3 */ˇ» + 4;
            }
        "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        fn main() {
            let x = «1ˇ» + 2;
            let y = «3ˇ» + 4;
        }
    "});
}

#[gpui::test]
async fn test_toggle_block_comments_selection_ending_on_empty_line(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state(indoc! {"
        «fn main() {
        ˇ»
            let x = 1;
        }
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        «/* fn main() {
         */ˇ»
            let x = 1;
        }
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        «fn main() {
        ˇ»
            let x = 1;
        }
    "});
}

#[gpui::test]
async fn test_toggle_block_comments_empty_selection_roundtrip(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state(indoc! {"
        fn main() {
            let x = ˇ1 + 2;
        }
    "});

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state(indoc! {"
        fn main() {
            let x = ˇ1 + 2;
        }
    "});
}

// Multi-byte Unicode characters (√ is 3 bytes in UTF-8) must not cause
// incorrect offset arithmetic or panics.
#[gpui::test]
async fn test_toggle_block_comments_unicode_before_selection(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state("let √ = «42ˇ»;");

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state("let √ = «/* 42 */ˇ»;");

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state("let √ = «42ˇ»;");
}

#[gpui::test]
async fn test_toggle_block_comments_unicode_in_selection(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state("«√√√ˇ»");

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state("«/* √√√ */ˇ»");

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state("«√√√ˇ»");
}

#[gpui::test]
async fn test_toggle_block_comments_cursor_inside_unicode_comment(cx: &mut TestAppContext) {
    let mut cx = setup_rust_context(cx).await;

    cx.set_state("/* √√√ˇ */");

    cx.update_editor(|editor, window, cx| {
        editor.toggle_block_comments(&ToggleBlockComments, window, cx);
    });

    cx.assert_editor_state("√√√ˇ");
}
