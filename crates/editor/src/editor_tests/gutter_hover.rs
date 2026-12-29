use gpui::point;
use serde_json::json;

use super::*;

fn draw_editor(cx: &mut EditorTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn gutter_row_center(cx: &mut EditorTestContext, row: DisplayRow) -> (Pixels, Pixels) {
    cx.update_editor(|editor, _, _| {
        let position_map = editor
            .last_position_map
            .as_ref()
            .expect("expected editor position map");
        let top = position_map.gutter_hitbox.top()
            + (row.as_f64() - position_map.scroll_position.y) as f32 * position_map.line_height;
        (
            position_map.gutter_hitbox.bounds.center().x,
            top + position_map.line_height / 2.,
        )
    })
}

fn hover_gutter_row(cx: &mut EditorTestContext, row: DisplayRow) {
    let (x, y) = gutter_row_center(cx, row);
    cx.simulate_mouse_move(point(x, y), None, Modifiers::none());
}

fn move_pointer_off_gutter(cx: &mut EditorTestContext) {
    let text_center = cx.update_editor(|editor, _, _| {
        editor
            .last_position_map
            .as_ref()
            .expect("expected editor position map")
            .text_hitbox
            .bounds
            .center()
    });
    cx.simulate_mouse_move(text_center, None, Modifiers::none());
}

async fn build_diff_editor(cx: &mut TestAppContext) -> EditorTestContext {
    init_test(cx, |_| {});

    let fs = FakeFs::new(cx.executor());
    let root_path = path!("/root");
    fs.insert_tree(
        root_path,
        json!({
            "first.rs": "fn one() {}\nfn two() {}\n",
            "second.rs": "fn four() {}\nfn five() {}\n",
        }),
    )
    .await;

    let project = Project::test(fs, [root_path.as_ref()], cx).await;
    let worktree_id = project.read_with(cx, |project, cx| {
        project.worktrees(cx).next().unwrap().read(cx).id()
    });
    let first_buffer = project
        .update(cx, |project, cx| {
            project.open_buffer((worktree_id, rel_path("first.rs")), cx)
        })
        .await
        .unwrap();
    let second_buffer = project
        .update(cx, |project, cx| {
            project.open_buffer((worktree_id, rel_path("second.rs")), cx)
        })
        .await
        .unwrap();

    let multi_buffer = cx.new(|cx| {
        let mut multi_buffer = MultiBuffer::new(ReadWrite);
        multi_buffer.set_excerpts_for_path(
            PathKey::sorted(0),
            first_buffer.clone(),
            [Point::new(0, 0)..Point::new(2, 0)],
            0,
            cx,
        );
        multi_buffer.set_excerpts_for_path(
            PathKey::sorted(1),
            second_buffer.clone(),
            [Point::new(0, 0)..Point::new(2, 0)],
            0,
            cx,
        );
        multi_buffer
    });

    let window = cx.add_window(|window, cx| {
        let editor = build_editor_with_project(project.clone(), multi_buffer, window, cx);
        window.focus(&editor.focus_handle(cx), cx);
        editor
    });

    let mut cx = EditorTestContext::for_editor(window, cx).await;
    cx.update_editor(|editor, _, cx| {
        let multibuffer_snapshot = editor.buffer().read(cx).snapshot(cx);
        let buffer_anchor = second_buffer
            .read(cx)
            .snapshot()
            .anchor_before(Point::new(1, 0));
        let anchor = multibuffer_snapshot
            .anchor_in_buffer(buffer_anchor)
            .expect("the second file's line is excerpted");
        editor.insert_blocks(
            [BlockProperties {
                style: BlockStyle::Sticky,
                placement: BlockPlacement::Above(anchor),
                height: Some(1),
                render: Arc::new(|_| div().into_any()),
                priority: 0,
            }],
            None,
            cx,
        );
    });
    cx.run_until_parked();
    draw_editor(&mut cx);
    cx
}

fn laid_out_rows(cx: &mut EditorTestContext) -> (Vec<DisplayRow>, Vec<DisplayRow>, DisplayRow) {
    let snapshot = cx.update_editor(|editor, _, cx| editor.display_snapshot(cx));
    let max_row = snapshot.max_point().row().next_row();
    let mut header_rows = Vec::new();
    let mut conflict_button_rows = Vec::new();
    let mut header_count = 0;

    for (row, block) in snapshot.blocks_in_range(DisplayRow(0)..max_row) {
        match block {
            Block::BufferHeader { height, .. } => {
                header_count += 1;
                header_rows.extend((0..*height).map(|offset| DisplayRow(row.0 + offset)));
            }
            Block::Custom(_) => {
                conflict_button_rows
                    .extend((0..block.height()).map(|offset| DisplayRow(row.0 + offset)));
            }
            _ => {}
        }
    }

    assert!(
        header_count >= 2,
        "several files should each lay out a file header"
    );
    assert!(
        !conflict_button_rows.is_empty(),
        "the conflict button row should be laid out"
    );
    let code_row = snapshot
        .row_infos(DisplayRow(0))
        .enumerate()
        .find_map(|(index, row_info)| row_info.buffer_row.map(|_| DisplayRow(index as u32)))
        .expect("a code row should be laid out");

    (header_rows, conflict_button_rows, code_row)
}

fn assert_no_breakpoint_hint(cx: &mut EditorTestContext, row: DisplayRow) {
    move_pointer_off_gutter(cx);
    cx.run_until_parked();
    hover_gutter_row(cx, row);
    assert!(
        cx.editor(|editor, _, _| editor.gutter_hover_button.0.is_none()),
        "hovering the non-code row {row:?} must not arm the breakpoint hint"
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    cx.run_until_parked();
    draw_editor(cx);
    assert!(
        cx.debug_bounds("ICON-DebugBreakpoint").is_none(),
        "hovering the non-code row {row:?} must not draw the breakpoint hint"
    );
}

fn assert_code_row_shows_breakpoint_hint(cx: &mut EditorTestContext, row: DisplayRow) {
    move_pointer_off_gutter(cx);
    cx.run_until_parked();
    hover_gutter_row(cx, row);
    assert!(
        cx.editor(|editor, _, _| editor.gutter_hover_button.0.is_some()),
        "hovering the code row {row:?} should arm the breakpoint hint"
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    cx.run_until_parked();
    draw_editor(cx);
    let hint_bounds = cx
        .debug_bounds("ICON-DebugBreakpoint")
        .expect("hovering a code row should draw the breakpoint hint");
    let (row_top, row_bottom) = cx.update_editor(|editor, _, _| {
        let position_map = editor
            .last_position_map
            .as_ref()
            .expect("expected editor position map");
        let top = position_map.gutter_hitbox.top()
            + (row.as_f64() - position_map.scroll_position.y) as f32 * position_map.line_height;
        (top, top + position_map.line_height)
    });
    assert!(
        hint_bounds.center().y >= row_top && hint_bounds.center().y <= row_bottom,
        "the breakpoint hint should sit on the hovered code row {row:?}"
    );
}

#[gpui::test]
async fn breakpoint_hint_is_not_shown_on_file_headers(cx: &mut TestAppContext) {
    let mut cx = build_diff_editor(cx).await;
    let (header_rows, _, code_row) = laid_out_rows(&mut cx);

    for row in header_rows {
        assert_no_breakpoint_hint(&mut cx, row);
    }
    assert_code_row_shows_breakpoint_hint(&mut cx, code_row);
}

#[gpui::test]
async fn breakpoint_hint_is_not_shown_on_conflict_button_row(cx: &mut TestAppContext) {
    let mut cx = build_diff_editor(cx).await;
    let (_, conflict_button_rows, code_row) = laid_out_rows(&mut cx);

    for row in conflict_button_rows {
        assert_no_breakpoint_hint(&mut cx, row);
    }
    assert_code_row_shows_breakpoint_hint(&mut cx, code_row);
}
