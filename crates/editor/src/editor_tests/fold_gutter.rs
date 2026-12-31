use pretty_assertions::assert_eq;
use unindent::Unindent;

use super::*;

#[gpui::test]
fn test_intellij_gutter_fold_region_stays_foldable_after_unfold(cx: &mut TestAppContext) {
    init_test(cx, |_| {});

    const SOURCE: &str = "import { alpha } from \"module\";\nimport { beta } from \"module\";\n\nconst ready = true;\n";
    const IMPORTS_LEN: usize =
        "import { alpha } from \"module\";\nimport { beta } from \"module\";".len();

    let editor = cx.add_window(|window, cx| {
        let buffer = MultiBuffer::build_simple(SOURCE, cx);
        build_editor(buffer, window, cx)
    });

    editor
        .update(cx, |editor, window, cx| {
            editor.fold_ranges(
                vec![MultiBufferOffset(0)..MultiBufferOffset(IMPORTS_LEN)],
                false,
                window,
                cx,
            );
            assert!(
                editor.display_text(cx).contains("⋯"),
                "the imports are folded"
            );

            editor.unfold_lines(&UnfoldLines, window, cx);
            assert_eq!(editor.display_text(cx), SOURCE, "the imports are expanded");

            let snapshot = editor.snapshot(window, cx);
            assert!(
                snapshot.crease_for_buffer_row(MultiBufferRow(0)).is_some(),
                "the folded region must stay registered so the gutter can fold it again"
            );
            assert!(
                snapshot
                    .render_crease_toggle(
                        MultiBufferRow(0),
                        true,
                        window.line_height(),
                        None,
                        cx.entity(),
                        window,
                        cx,
                    )
                    .is_some(),
                "the gutter offers a fold arrow for the expanded region"
            );

            editor.fold_at(MultiBufferRow(0), window, cx);
            assert!(
                editor.display_text(cx).contains("⋯"),
                "the gutter fold arrow collapses the expanded region again"
            );
        })
        .unwrap();
}

#[gpui::test]
fn test_fold_at_level_with_single_row_crease(cx: &mut TestAppContext) {
    init_test(cx, |_| {});

    let editor = cx.add_window(|window, cx| {
        let buffer = MultiBuffer::build_simple("aaaaaa\n@file.txt and more\ncccccc\n", cx);
        build_editor(buffer, window, cx)
    });

    editor
        .update(cx, |editor, window, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let range =
                snapshot.anchor_before(Point::new(1, 0))..snapshot.anchor_after(Point::new(1, 9));

            editor.insert_creases(Some(Crease::simple(range, FoldPlaceholder::test())), cx);

            editor.fold_at_level(&FoldAtLevel(1), window, cx);

            assert_eq!(
                editor.display_text(cx),
                "
                aaaaaa
                ⋯ and more
                cccccc
            "
                .unindent(),
            );
        })
        .unwrap();
}

#[gpui::test]
fn test_fold_at_level_with_crease_on_boundary_row(cx: &mut TestAppContext) {
    init_test(cx, |_| {});

    let editor = cx.add_window(|window, cx| {
        let buffer = MultiBuffer::build_simple("aaa\nbbb\nccc\nddd eee\nfff\n", cx);
        build_editor(buffer, window, cx)
    });

    editor
        .update(cx, |editor, window, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let outer =
                snapshot.anchor_before(Point::new(1, 0))..snapshot.anchor_after(Point::new(3, 7));
            let inner =
                snapshot.anchor_before(Point::new(3, 0))..snapshot.anchor_after(Point::new(3, 3));

            editor.insert_creases(
                [
                    Crease::simple(outer, FoldPlaceholder::test()),
                    Crease::simple(inner, FoldPlaceholder::test()),
                ],
                cx,
            );

            editor.fold_at_level(&FoldAtLevel(1), window, cx);
            assert_eq!(editor.display_text(cx), "aaa\n⋯\nfff\n");

            editor.unfold_all(&UnfoldAll, window, cx);
            editor.fold_at_level(&FoldAtLevel(2), window, cx);
            assert_eq!(editor.display_text(cx), "aaa\nbbb\nccc\nddd eee\nfff\n");
        })
        .unwrap();
}

#[gpui::test]
fn test_crease_insertion_and_rendering(cx: &mut TestAppContext) {
    init_test(cx, |_| {});

    let editor = cx.add_window(|window, cx| {
        let buffer = MultiBuffer::build_simple("aaaaaa\nbbbbbb\ncccccc\nddddddd\n", cx);
        build_editor(buffer, window, cx)
    });

    let render_args = Arc::new(Mutex::new(None));
    let snapshot = editor
        .update(cx, |editor, window, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let range =
                snapshot.anchor_before(Point::new(1, 0))..snapshot.anchor_after(Point::new(2, 6));

            struct RenderArgs {
                row: MultiBufferRow,
                folded: bool,
                callback: Arc<dyn Fn(bool, &mut Window, &mut App) + Send + Sync>,
            }

            let crease = Crease::inline(
                range,
                FoldPlaceholder::test(),
                {
                    let toggle_callback = render_args.clone();
                    move |row, folded, callback, _window, _cx| {
                        *toggle_callback.lock() = Some(RenderArgs {
                            row,
                            folded,
                            callback,
                        });
                        div()
                    }
                },
                |_row, _folded, _window, _cx| div(),
            );

            editor.insert_creases(Some(crease), cx);
            let snapshot = editor.snapshot(window, cx);
            let _div = snapshot.render_crease_toggle(
                MultiBufferRow(1),
                false,
                window.line_height(),
                None,
                cx.entity(),
                window,
                cx,
            );
            snapshot
        })
        .unwrap();

    let render_args = render_args.lock().take().unwrap();
    assert_eq!(render_args.row, MultiBufferRow(1));
    assert!(!render_args.folded);
    assert!(!snapshot.is_line_folded(MultiBufferRow(1)));

    cx.update_window(*editor, |_, window, cx| {
        (render_args.callback)(true, window, cx)
    })
    .unwrap();
    let snapshot = editor
        .update(cx, |editor, window, cx| editor.snapshot(window, cx))
        .unwrap();
    assert!(snapshot.is_line_folded(MultiBufferRow(1)));

    cx.update_window(*editor, |_, window, cx| {
        (render_args.callback)(false, window, cx)
    })
    .unwrap();
    let snapshot = editor
        .update(cx, |editor, window, cx| editor.snapshot(window, cx))
        .unwrap();
    assert!(!snapshot.is_line_folded(MultiBufferRow(1)));
}

const FOLD_GUTTER_SOURCE: &str = concat!(
    "class Example {\n",
    "    method() {\n",
    "        const first = 1;\n",
    "        const second = 2;\n",
    "        return first + second;\n",
    "    }\n",
    "}\n",
);

fn draw_editor(cx: &mut EditorTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = window.draw(cx);
    });
}

fn fold_area_position(cx: &mut EditorTestContext, buffer_row: u32) -> gpui::Point<Pixels> {
    cx.update_editor(|editor, window, cx| {
        let style = editor.style(cx);
        let font_id = window.text_system().resolve_font(&style.text.font());
        let font_size = style.text.font_size.to_pixels(window.rem_size());
        let snapshot = editor.snapshot(window, cx);
        let fold_area_x = snapshot
            .gutter_dimensions(font_id, font_size, window, cx)
            .fold_area_x;
        let position_map = editor
            .last_position_map
            .as_ref()
            .expect("expected editor position map");
        let line_height = position_map.line_height;
        let x = position_map.gutter_hitbox.origin.x + fold_area_x + px(4.);
        let y = position_map.gutter_hitbox.origin.y
            + line_height * ((buffer_row as f64 - position_map.scroll_position.y) as f32)
            + line_height / 2.;
        gpui::Point { x, y }
    })
}

fn text_area_position(cx: &mut EditorTestContext) -> gpui::Point<Pixels> {
    cx.update_editor(|editor, _, _| {
        editor
            .last_position_map
            .as_ref()
            .expect("expected editor position map")
            .text_hitbox
            .bounds
            .center()
    })
}

fn cursor_is_empty_at_eof(cx: &mut EditorTestContext) -> bool {
    cx.update_editor(|editor, _, cx| {
        let display_snapshot = editor.display_snapshot(cx);
        let buffer_snapshot = display_snapshot.buffer_snapshot();
        let selections = editor.selections.all::<Point>(&display_snapshot);
        selections.len() == 1
            && selections[0].is_empty()
            && selections[0].head() == buffer_snapshot.max_point()
    })
}

fn restore_cursor_at_eof(cx: &mut EditorTestContext) {
    cx.update_editor(|editor, window, cx| {
        editor.move_to_end(&MoveToEnd, window, cx);
    });
    cx.run_until_parked();
    assert!(
        cursor_is_empty_at_eof(cx),
        "cursor must be at EOF with an empty selection before clicking the fold arrow"
    );
}

fn move_pointer_away(cx: &mut EditorTestContext) {
    let position = text_area_position(cx);
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.run_until_parked();
    draw_editor(cx);
}

async fn fold_gutter_fixture(cx: &mut TestAppContext) -> EditorTestContext {
    let mut cx = EditorTestContext::new(cx).await;
    cx.update_buffer(|buffer, cx| {
        buffer.set_language(
            Some(language(
                "typescript",
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            )),
            cx,
        );
    });
    cx.set_state(&format!("{FOLD_GUTTER_SOURCE}ˇ"));
    cx.run_until_parked();
    draw_editor(&mut cx);
    cx
}

async fn run_fold_arrow_cycle(
    app_cx: &mut TestAppContext,
    mode: &str,
    hover_first: bool,
    failures: &mut Vec<String>,
) {
    let mut cx = fold_gutter_fixture(app_cx).await;

    restore_cursor_at_eof(&mut cx);
    move_pointer_away(&mut cx);
    if hover_first {
        let fold_position = fold_area_position(&mut cx, 1);
        cx.simulate_mouse_move(fold_position, None, Modifiers::none());
        cx.run_until_parked();
        draw_editor(&mut cx);
    } else {
        let reveal_position = fold_area_position(&mut cx, 7);
        cx.simulate_mouse_move(reveal_position, None, Modifiers::none());
        cx.run_until_parked();
        draw_editor(&mut cx);
    }

    let fold_position = fold_area_position(&mut cx, 1);
    cx.simulate_click(fold_position, Modifiers::none());
    cx.run_until_parked();

    if !cx.display_text().contains('⋯') {
        failures.push(format!(
            "{mode}: clicking the gutter fold arrow must fold the method"
        ));
    }
    if !cursor_is_empty_at_eof(&mut cx) {
        failures.push(format!(
            "{mode}: clicking the gutter fold arrow must keep the cursor at EOF with an empty selection"
        ));
    }

    restore_cursor_at_eof(&mut cx);
    move_pointer_away(&mut cx);
    let unfold_position = fold_area_position(&mut cx, 1);
    if hover_first {
        cx.simulate_mouse_move(unfold_position, None, Modifiers::none());
        cx.run_until_parked();
        draw_editor(&mut cx);
    }
    cx.simulate_click(unfold_position, Modifiers::none());
    cx.run_until_parked();

    if cx.display_text() != FOLD_GUTTER_SOURCE {
        failures.push(format!(
            "{mode}: clicking the gutter unfold arrow must restore the method"
        ));
    }
    if !cursor_is_empty_at_eof(&mut cx) {
        failures.push(format!(
            "{mode}: clicking the gutter unfold arrow must keep the cursor at EOF with an empty selection"
        ));
    }

    cx.simulate_input("x");
    cx.run_until_parked();

    let actual_text = cx.buffer_text();
    let expected_text = format!("{FOLD_GUTTER_SOURCE}x");
    if actual_text != expected_text {
        failures.push(format!(
            "{mode}: typing after unfolding must insert at EOF and leave the method intact\nexpected: {expected_text:?}\nactual:   {actual_text:?}"
        ));
    }
}

#[gpui::test]
async fn test_gutter_fold_arrow_fold_and_unfold_keep_cursor_and_selection(cx: &mut TestAppContext) {
    init_test(cx, |_| {});

    let mut failures = Vec::new();
    for (mode, hover_first) in [("hover-first", true), ("immediate-entry", false)] {
        run_fold_arrow_cycle(cx, mode, hover_first, &mut failures).await;
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn shown_keystrokes(bindings: &[gpui::KeyBinding]) -> Vec<Vec<(gpui::Modifiers, String)>> {
    bindings
        .iter()
        .map(|binding| {
            binding
                .keystrokes()
                .iter()
                .map(|keystroke: &gpui::KeybindingKeystroke| {
                    (*keystroke.modifiers(), keystroke.key().to_string())
                })
                .collect()
        })
        .collect()
}

fn parsed(source: &str) -> Vec<(gpui::Modifiers, String)> {
    source
        .split_whitespace()
        .map(|keystroke| {
            let parsed = gpui::Keystroke::parse(keystroke).unwrap();
            (parsed.modifiers, parsed.key)
        })
        .collect()
}

#[gpui::test]
async fn test_jetbrains_folding_keys_press_what_the_menu_shows(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    cx.update(|cx| {
        for asset_path in [
            "keymaps/default-macos.json",
            "keymaps/macos/jetbrains.json",
            "keymaps/specific-overrides-macos.json",
        ] {
            let key_bindings =
                settings::KeymapFile::load_asset_allow_partial_failure(asset_path, cx).unwrap();
            cx.bind_keys(key_bindings);
        }
    });

    let mut cx = EditorTestContext::new(cx).await;
    cx.update_buffer(|buffer, cx| buffer.set_language(Some(rust_lang()), cx));

    // Collapse All
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }
        }
        fn other() {
            let y = 2;
        }ˇ
    "});
    cx.simulate_keystroke("cmd-_");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {⋯}\nfn other() {⋯}\n"
    );

    // Collapse Recursively, with the cursor inside the outer block
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }ˇ
        }
    "});
    cx.simulate_keystroke("alt-cmd--");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {⋯}\n"
    );

    // Expand Recursively unfolds the folded block at the cursor
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }
        }ˇ
    "});
    cx.update_editor(|editor, window, cx| editor.fold_all(&FoldAll, window, cx));
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {⋯}\n"
    );
    cx.simulate_keystroke("alt-cmd-=");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {\n    if true {\n        let x = 1;\n    }\n}\n"
    );

    // `cmd-+` is still Expand (one level), not Expand All.
    cx.set_state(indoc! {"
        fn outer() {
            if true {
                let x = 1;
            }ˇ
        }
    "});
    cx.update_editor(|editor, window, cx| editor.fold_all(&FoldAll, window, cx));
    cx.simulate_keystroke("cmd-+");
    cx.run_until_parked();
    assert_eq!(
        cx.editor(|editor, _, cx| editor.display_text(cx)),
        "fn outer() {\n    if true {\n        let x = 1;\n    }\n}\n"
    );

    // What the Folding menu shows in a Workspace, with the JetBrains keymap:
    // the three keys pressed above, and no shortcut for Expand All, whose only
    // keymap binding starts with the taken `cmd-k`.
    let context = gpui::KeyContext::parse("Workspace Editor mode=full").unwrap();
    let (fold_all, fold_recursive, unfold_recursive, unfold_all, unfold_lines) =
        cx.update_editor(|_, window, _| {
            (
                window.bindings_for_action_in_context(&FoldAll, context.clone()),
                window.bindings_for_action_in_context(&FoldRecursive, context.clone()),
                window.bindings_for_action_in_context(&UnfoldRecursive, context.clone()),
                window.bindings_for_action_in_context(&UnfoldAll, context.clone()),
                window.bindings_for_action_in_context(&UnfoldLines, context),
            )
        });
    assert_eq!(shown_keystrokes(&fold_all), vec![parsed("cmd-_")]);
    assert_eq!(shown_keystrokes(&fold_recursive), vec![parsed("alt-cmd--")]);
    assert_eq!(
        shown_keystrokes(&unfold_recursive),
        vec![parsed("alt-cmd-=")]
    );
    assert!(unfold_all.is_empty(), "Expand All must show no shortcut");
    assert_eq!(
        shown_keystrokes(&unfold_lines)
            .last()
            .cloned()
            .unwrap_or_default(),
        parsed("cmd-+")
    );
}
