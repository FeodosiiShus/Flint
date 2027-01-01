use super::*;
use editor::{
    Bias, DiffViewStyle, EditorSettings,
    display_map::{Block, DisplayRow},
};
use gpui::{Modifiers, MouseButton};
use language::{BufferId, Point};
use settings::Settings as _;

mod add_to_message;
mod diff_note_counts_tests;
mod diff_notes;
mod diff_notes_edit_tests;
mod diff_notes_returning_tests;
mod migration_tests;
mod outdated_notes;

fn init_with_keymap(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| {
        let bindings = match settings::KeymapFile::load(
            include_str!("../../../../../assets/keymaps/default-macos.json"),
            cx,
        ) {
            settings::KeymapFileLoadResult::Success { key_bindings }
            | settings::KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => key_bindings,
            settings::KeymapFileLoadResult::JsonParseFailure { error } => {
                panic!("the default keymap does not parse: {error}")
            }
        };
        cx.bind_keys(bindings);
    });
}

fn use_unified_view(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = EditorSettings::get_global(cx).clone();
        settings.diff_view_style = DiffViewStyle::Unified;
        settings.minimum_split_diff_width = 100.;
        EditorSettings::override_global(settings, cx);
    });
}

fn use_split_view(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = EditorSettings::get_global(cx).clone();
        settings.diff_view_style = DiffViewStyle::Split;
        settings.minimum_split_diff_width = 1.;
        EditorSettings::override_global(settings, cx);
    });
}

fn display_row_of(
    editor: &Entity<editor::Editor>,
    text: &str,
    cx: &mut VisualTestContext,
) -> Option<u32> {
    editor.update(cx, |editor, cx| {
        let snapshot = editor.display_snapshot(cx);
        let max_row = snapshot.max_point().row().0;
        (0..=max_row).find(|row| snapshot.line(DisplayRow(*row)).as_str() == text)
    })
}

fn lhs_position_of_line(
    inspector: &Entity<Inspector>,
    line: &str,
    cx: &mut VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    let bounds = assert_bounds(cx, "inspector-changes-document");
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let lhs = editor.read_with(cx, |editor, _| {
        editor
            .lhs_editor()
            .expect("the split view has a left column")
            .clone()
    });
    lhs.update_in(cx, |lhs, window, cx| {
        let (font_id, line_height, font_size) = {
            let style = lhs.style(cx);
            (
                window.text_system().resolve_font(&style.text.font()),
                style.text.line_height_in_pixels(window.rem_size()),
                style.text.font_size.to_pixels(window.rem_size()),
            )
        };
        let snapshot = lhs.snapshot(window, cx);
        let row = (0..=snapshot.display_snapshot.max_point().row().0)
            .find(|row| snapshot.display_snapshot.line(DisplayRow(*row)).as_str() == line)
            .expect("the left column shows the line");
        let display_point = editor::DisplayPoint::new(DisplayRow(row), 0);
        let gutter = snapshot.gutter_dimensions(font_id, font_size, window, cx);
        let relative = lhs
            .display_to_pixel_point(display_point, &snapshot, window, cx)
            .expect("the line is visible");
        bounds.origin
            + gpui::point(gutter.width, gpui::Pixels::ZERO)
            + relative
            + gpui::point(gpui::Pixels::ZERO, line_height * 0.5)
    })
}

fn rhs_editor(inspector: &Entity<Inspector>, cx: &mut VisualTestContext) -> Entity<editor::Editor> {
    let changes = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    changes.read_with(cx, |editor, _| editor.rhs_editor().clone())
}

fn changes_display_text(inspector: &Entity<Inspector>, cx: &mut VisualTestContext) -> String {
    let rhs = rhs_editor(inspector, cx);
    rhs.update(cx, |rhs, cx| rhs.display_text(cx))
}

fn buffer_id_for_file(
    inspector: &Entity<Inspector>,
    file: &Path,
    cx: &mut VisualTestContext,
) -> BufferId {
    let rhs = rhs_editor(inspector, cx);
    rhs.update(cx, |rhs, cx| {
        let multibuffer = rhs.buffer().clone();
        let snapshot = multibuffer.read(cx).snapshot(cx);
        snapshot
            .excerpts()
            .find_map(|excerpt| {
                let id = excerpt.context.start.buffer_id;
                let buffer = snapshot.buffer_for_id(id)?;
                (buffer.file()?.full_path(cx).as_path() == file).then_some(id)
            })
            .expect("the file is shown")
    })
}

fn diff_entity_id(
    inspector: &Entity<Inspector>,
    file: &Path,
    cx: &mut VisualTestContext,
) -> Option<gpui::EntityId> {
    let buffer_id = buffer_id_for_file(inspector, file, cx);
    let rhs = rhs_editor(inspector, cx);
    rhs.update(cx, |rhs, cx| {
        let multibuffer = rhs.buffer().clone();
        multibuffer
            .read(cx)
            .diff_for(buffer_id)
            .map(|diff| diff.entity_id())
    })
}

fn position_of(
    inspector: &Entity<Inspector>,
    file: &Path,
    row: u32,
    column: u32,
    cx: &mut VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    let bounds = assert_bounds(cx, "inspector-changes-document");
    let rhs = rhs_editor(inspector, cx);
    rhs.update_in(cx, |rhs, window, cx| {
        let (font_id, line_height, font_size) = {
            let style = rhs.style(cx);
            (
                window.text_system().resolve_font(&style.text.font()),
                style.text.line_height_in_pixels(window.rem_size()),
                style.text.font_size.to_pixels(window.rem_size()),
            )
        };
        let multibuffer = rhs.buffer().clone();
        let multibuffer_snapshot = multibuffer.read(cx).snapshot(cx);
        let target_id = multibuffer_snapshot
            .excerpts()
            .find_map(|excerpt| {
                let id = excerpt.context.start.buffer_id;
                let buffer = multibuffer_snapshot.buffer_for_id(id)?;
                (buffer.file()?.full_path(cx).as_path() == file).then_some(id)
            })
            .expect("the file is shown");
        let mut multibuffer_point = None;
        for row_index in 0..=multibuffer_snapshot.max_point().row {
            if let Some((buffer, buffer_point)) =
                multibuffer_snapshot.point_to_buffer_point(Point::new(row_index, 0))
                && buffer.remote_id() == target_id
                && buffer_point.row == row
            {
                multibuffer_point = Some(Point::new(row_index, column));
                break;
            }
        }
        let multibuffer_point = multibuffer_point.expect("the line is shown");
        let editor_snapshot = rhs.snapshot(window, cx);
        let gutter = editor_snapshot.gutter_dimensions(font_id, font_size, window, cx);
        let display_point = editor_snapshot.point_to_display_point(multibuffer_point, Bias::Left);
        let relative = rhs
            .display_to_pixel_point(display_point, &editor_snapshot, window, cx)
            .expect("the line is visible");
        bounds.origin
            + gpui::point(gutter.width, gpui::Pixels::ZERO)
            + relative
            + gpui::point(gpui::Pixels::ZERO, line_height * 0.5)
    })
}

fn gutter_position_of(
    inspector: &Entity<Inspector>,
    file: &Path,
    row: u32,
    cx: &mut VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    let bounds = assert_bounds(cx, "inspector-changes-document");
    let rhs = rhs_editor(inspector, cx);
    rhs.update_in(cx, |rhs, window, cx| {
        let (font_id, line_height, font_size) = {
            let style = rhs.style(cx);
            (
                window.text_system().resolve_font(&style.text.font()),
                style.text.line_height_in_pixels(window.rem_size()),
                style.text.font_size.to_pixels(window.rem_size()),
            )
        };
        let multibuffer = rhs.buffer().clone();
        let multibuffer_snapshot = multibuffer.read(cx).snapshot(cx);
        let target_id = multibuffer_snapshot
            .excerpts()
            .find_map(|excerpt| {
                let id = excerpt.context.start.buffer_id;
                let buffer = multibuffer_snapshot.buffer_for_id(id)?;
                (buffer.file()?.full_path(cx).as_path() == file).then_some(id)
            })
            .expect("the file is shown");
        let mut multibuffer_point = None;
        for row_index in 0..=multibuffer_snapshot.max_point().row {
            if let Some((buffer, buffer_point)) =
                multibuffer_snapshot.point_to_buffer_point(Point::new(row_index, 0))
                && buffer.remote_id() == target_id
                && buffer_point.row == row
            {
                multibuffer_point = Some(Point::new(row_index, 0));
                break;
            }
        }
        let multibuffer_point = multibuffer_point.expect("the line is shown");
        let editor_snapshot = rhs.snapshot(window, cx);
        let gutter = editor_snapshot.gutter_dimensions(font_id, font_size, window, cx);
        let display_point = editor_snapshot.point_to_display_point(multibuffer_point, Bias::Left);
        let relative = rhs
            .display_to_pixel_point(display_point, &editor_snapshot, window, cx)
            .expect("the line is visible");
        bounds.origin
            + gpui::point(gutter.width * 0.5, gpui::Pixels::ZERO)
            + relative
            + gpui::point(gpui::Pixels::ZERO, line_height * 0.5)
    })
}

fn lhs_gutter_position_of_line(
    inspector: &Entity<Inspector>,
    line: &str,
    cx: &mut VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    let bounds = assert_bounds(cx, "inspector-changes-document");
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let lhs = editor.read_with(cx, |editor, _| {
        editor
            .lhs_editor()
            .expect("the split view has a left column")
            .clone()
    });
    lhs.update_in(cx, |lhs, window, cx| {
        let (font_id, line_height, font_size) = {
            let style = lhs.style(cx);
            (
                window.text_system().resolve_font(&style.text.font()),
                style.text.line_height_in_pixels(window.rem_size()),
                style.text.font_size.to_pixels(window.rem_size()),
            )
        };
        let snapshot = lhs.snapshot(window, cx);
        let row = (0..=snapshot.display_snapshot.max_point().row().0)
            .find(|row| snapshot.display_snapshot.line(DisplayRow(*row)).as_str() == line)
            .expect("the left column shows the line");
        let display_point = editor::DisplayPoint::new(DisplayRow(row), 0);
        let gutter = snapshot.gutter_dimensions(font_id, font_size, window, cx);
        let relative = lhs
            .display_to_pixel_point(display_point, &snapshot, window, cx)
            .expect("the line is visible");
        bounds.origin
            + gpui::point(gutter.width * 0.5, gpui::Pixels::ZERO)
            + relative
            + gpui::point(gpui::Pixels::ZERO, line_height * 0.5)
    })
}

fn drag_lines(
    inspector: &Entity<Inspector>,
    from_file: &Path,
    from_row: u32,
    to_file: &Path,
    to_row: u32,
    cx: &mut VisualTestContext,
) {
    draw(cx);
    let start = position_of(inspector, from_file, from_row, 0, cx);
    let end = position_of(inspector, to_file, to_row, 0, cx);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn click_line(
    inspector: &Entity<Inspector>,
    file: &Path,
    row: u32,
    column: u32,
    cx: &mut VisualTestContext,
) {
    draw(cx);
    let position = position_of(inspector, file, row, column, cx);
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn header_row_for_file(
    inspector: &Entity<Inspector>,
    file: &Path,
    cx: &mut VisualTestContext,
) -> Option<u32> {
    let rhs = rhs_editor(inspector, cx);
    rhs.update(cx, |rhs, cx| {
        let snapshot = rhs.display_snapshot(cx);
        let max_row = snapshot.max_point().row().0;
        snapshot
            .blocks_in_range(DisplayRow(0)..DisplayRow(max_row.saturating_add(1)))
            .find_map(|(row, block)| match block {
                Block::BufferHeader { excerpt, .. } => {
                    let buffer = excerpt.buffer(snapshot.buffer_snapshot());
                    (buffer.file()?.full_path(cx).as_path() == file).then_some(row.0)
                }
                Block::Custom(_)
                | Block::FoldedBuffer { .. }
                | Block::ExcerptBoundary { .. }
                | Block::Spacer { .. } => None,
            })
    })
}

#[gpui::test]
async fn selecting_two_lines_with_the_mouse_copies_exactly_them(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let old_text = "alpha\nbeta\ngamma\ndelta\n";
    let new_text = "ALPHA\nbeta\ngamma\ndelta\n";
    set_inspector_changes(
        &inspector,
        vec![changed_file("src/main.rs", Some(old_text), new_text)],
        cx,
    );
    drag_lines(
        &inspector,
        &path("src/main.rs"),
        1,
        &path("src/main.rs"),
        3,
        cx,
    );
    cx.simulate_keystrokes("cmd-c");
    cx.run_until_parked();
    assert_eq!(clipboard_text(cx).as_deref(), Some("beta\ngamma\n"));
}

#[gpui::test]
async fn a_selection_over_two_files_copies_both(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_inspector_changes(
        &inspector,
        vec![
            changed_file("src/main.rs", Some("a\nb\n"), "a\nc\n"),
            changed_file("znotes.md", None, "# Notes\nBody\n"),
        ],
        cx,
    );
    drag_lines(
        &inspector,
        &path("src/main.rs"),
        1,
        &path("znotes.md"),
        1,
        cx,
    );
    cx.simulate_keystrokes("cmd-c");
    cx.run_until_parked();
    let copied = clipboard_text(cx).unwrap_or_default();
    assert!(copied.contains('c'), "{copied}");
    assert!(copied.contains("# Notes"), "{copied}");
    assert!(!copied.contains("src/main.rs"), "{copied}");
}

#[gpui::test]
async fn removed_lines_can_be_copied(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_inspector_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some("top\nremoved\nbottom\n"),
            "top\nbottom\n",
        )],
        cx,
    );
    click_line(&inspector, &path("src/main.rs"), 0, 0, cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_keystrokes("cmd-c");
    cx.run_until_parked();
    let copied = clipboard_text(cx).unwrap_or_default();
    assert!(copied.contains("removed"), "{copied}");
}

#[gpui::test]
async fn updating_one_file_keeps_scroll_selection_and_fold_of_another(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(700.)));
    cx.run_until_parked();
    let mut old_main = String::new();
    let mut new_main = String::new();
    for row in 0..120 {
        old_main.push_str(&format!("line {row}\n"));
        if row % 6 == 0 {
            new_main.push_str(&format!("changed line {row}\n"));
        } else {
            new_main.push_str(&format!("line {row}\n"));
        }
    }
    let main = changed_file("src/main.rs", Some(old_main.as_str()), &new_main);
    let notes = changed_file("znotes.md", Some("old\n"), "new\n");
    set_inspector_changes(&inspector, vec![main.clone(), notes], cx);
    draw(cx);
    let notes_id = buffer_id_for_file(&inspector, &path("znotes.md"), cx);
    let rhs = rhs_editor(&inspector, cx);
    rhs.update(cx, |rhs, cx| rhs.fold_buffer(notes_id, cx));
    draw(cx);
    assert!(rhs.read_with(cx, |rhs, cx| rhs.is_buffer_folded(notes_id, cx)));

    drag_lines(
        &inspector,
        &path("src/main.rs"),
        2,
        &path("src/main.rs"),
        4,
        cx,
    );
    cx.simulate_keystrokes("cmd-c");
    cx.run_until_parked();
    let selected = clipboard_text(cx).expect("the selection is copied");
    assert!(selected.starts_with("line 2"), "{selected}");
    let center = assert_bounds(cx, "inspector-changes").center();
    scroll_wheel(cx, center, 0., -500.);
    draw(cx);
    let scrolled = scroll_y(
        &inspector.read_with(cx, |inspector, cx| {
            inspector.changes_view.read(cx).editor().clone()
        }),
        cx,
    );
    assert!(scrolled > 0.);

    set_inspector_changes(
        &inspector,
        vec![main, changed_file("znotes.md", Some("old\n"), "newer\n")],
        cx,
    );
    draw(cx);
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    assert_eq!(scroll_y(&editor, cx), scrolled);
    assert!(rhs.read_with(cx, |rhs, cx| rhs.is_buffer_folded(notes_id, cx)));
    cx.simulate_keystrokes("cmd-c");
    cx.run_until_parked();
    assert_eq!(clipboard_text(cx).as_deref(), Some(selected.as_str()));
}

#[gpui::test]
async fn a_binary_file_shows_its_note(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let file = ChangedFile {
        diff: Arc::new(FileDiff {
            path: path("image.bin"),
            old_text: Some(String::new()),
            new_text: String::new(),
        }),
        lines: Arc::from([DiffLine::Hunk("Not a text file".to_string())]),
        added: 0,
        removed: 0,
        version: 1,
        state: DiffState::Ready,
        renamed_from: None,
    };
    set_inspector_changes(&inspector, vec![file], cx);
    draw(cx);
    let text = changes_display_text(&inspector, cx);
    assert!(text.contains("Not a text file"), "{text}");
}

#[gpui::test]
async fn new_emptied_and_deleted_files_show_their_lines(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let files = vec![
        changed_file("new.rs", None, "brand new\n"),
        changed_file("emptied.rs", Some("emptied line\n"), ""),
        changed_file("deleted.rs", Some("deleted line\n"), ""),
    ];
    inspector.update(cx, |inspector, _| {
        inspector.file_tree.deleted.apply_check_result(
            [path("deleted.rs")].into_iter().collect(),
            collections::HashSet::default(),
        );
    });
    set_inspector_changes(&inspector, files, cx);
    draw(cx);
    let text = changes_display_text(&inspector, cx);
    assert!(text.contains("brand new"), "{text}");
    assert!(text.contains("emptied line"), "{text}");
    assert!(text.contains("deleted line"), "{text}");
    let deleted_id = buffer_id_for_file(&inspector, &path("deleted.rs"), cx);
    let rhs = rhs_editor(&inspector, cx);
    let status = rhs.read_with(cx, |rhs, cx| rhs.status_for_buffer_id(deleted_id, cx));
    assert!(status.is_some_and(|status| status.is_deleted()));
}

#[gpui::test]
async fn revealing_a_file_puts_its_header_at_the_top(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(500.)));
    cx.run_until_parked();
    let mut main_text = String::new();
    for row in 0..100 {
        main_text.push_str(&format!("line {row}\n"));
    }
    let notes_text = (0..60)
        .map(|row| format!("note {row}\n"))
        .collect::<String>();
    set_inspector_changes(
        &inspector,
        vec![
            changed_file("src/main.rs", None, &main_text),
            changed_file("znotes.md", None, &notes_text),
        ],
        cx,
    );
    draw(cx);
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.show_change(&path("znotes.md"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    let row =
        header_row_for_file(&inspector, &path("znotes.md"), cx).expect("the file has a header");
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let scroll_top = scroll_y(&editor, cx);
    assert!(
        (scroll_top - f64::from(row)).abs() <= 1.0,
        "{scroll_top} != {row}"
    );
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        None
    );
}

#[gpui::test]
async fn revealing_a_file_that_is_not_loaded_yet_happens_once_it_loads(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(500.)));
    cx.run_until_parked();
    let mut main_text = String::new();
    for row in 0..100 {
        main_text.push_str(&format!("line {row}\n"));
    }
    let notes_text = (0..60)
        .map(|row| format!("note {row}\n"))
        .collect::<String>();
    let files = vec![
        changed_file("src/main.rs", None, &main_text),
        changed_file("znotes.md", None, &notes_text),
    ];
    inspector.update(cx, |inspector, cx| {
        inspector.changes = files.clone();
        inspector.sync_changes();
        cx.notify();
    });
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.show_change(&path("znotes.md"), window, cx);
    });
    set_changes_view(&inspector, files, cx);
    cx.run_until_parked();
    draw(cx);
    let row =
        header_row_for_file(&inspector, &path("znotes.md"), cx).expect("the file has a header");
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let scroll_top = scroll_y(&editor, cx);
    assert!(
        (scroll_top - f64::from(row)).abs() <= 1.0,
        "{scroll_top} != {row}"
    );
}

#[gpui::test]
async fn clicking_a_file_name_opens_its_tab_at_that_line(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let old_text = (0..40)
        .map(|row| format!("line {row}\n"))
        .collect::<String>();
    let new_text = old_text.replace("line 20\n", "line twenty\n");
    fs.insert_file(path("src/main.rs"), new_text.clone().into_bytes())
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_inspector_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some(old_text.as_str()),
            new_text.as_str(),
        )],
        cx,
    );
    click_line(&inspector, &path("src/main.rs"), 18, 0, cx);
    click_at(cx, "file-head-file-name");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/main.rs"))
    );
    let tab = inspector.read_with(cx, |inspector, _| {
        inspector
            .tabs
            .iter()
            .find(|tab| tab.path() == path("src/main.rs"))
            .and_then(|tab| match &tab.content {
                FileContent::Loaded { editor, .. } => Some(editor.clone()),
                FileContent::Loading
                | FileContent::Image(_)
                | FileContent::Video(_)
                | FileContent::Failed(_) => None,
            })
            .expect("the tab loaded")
    });
    let cursor_row = tab.update(cx, |editor, cx| {
        let rhs = editor.rhs_editor().clone();
        rhs.update(cx, |rhs, cx| {
            let snapshot = rhs.display_snapshot(cx);
            rhs.selections.newest::<Point>(&snapshot).head().row
        })
    });
    assert_eq!(cursor_row, 18);
}

#[gpui::test]
async fn a_long_diff_shows_its_last_line(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let text = |word: &str| {
        (0..500)
            .map(|line| format!("{word} {line}\n"))
            .collect::<String>()
    };
    let old = text("old");
    let new = text("new");
    set_inspector_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some(old.as_str()),
            new.as_str(),
        )],
        cx,
    );
    draw(cx);
    let shown = changes_display_text(&inspector, cx);
    assert!(shown.contains("new 0"), "{shown}");
    assert!(shown.contains("new 499"), "{}", shown.len());
}

#[gpui::test]
async fn the_code_menu_and_header_menu_have_the_file_actions(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_inspector_changes(
        &inspector,
        vec![changed_file("src/main.rs", Some("old\n"), "new\n")],
        cx,
    );
    draw(cx);
    let position = position_of(&inspector, &path("src/main.rs"), 0, 1, cx);
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    draw(cx);
    for entry in [
        "Copy",
        "Open",
        "Open in Flint",
        "Copy Path",
        "Copy Relative Path",
        ui::utils::reveal_in_file_manager_label(false),
    ] {
        assert_bounds(cx, &format!("MENU_ITEM-{entry}"));
    }
    click_at(cx, "MENU_ITEM-Copy Path");
    assert_eq!(
        clipboard_text(cx),
        path("src/main.rs").to_str().map(str::to_string)
    );

    right_click_at(cx, "file-head-file-name");
    for entry in [
        "Open",
        "Open in Flint",
        "Copy Relative Path",
        ui::utils::reveal_in_file_manager_label(false),
    ] {
        assert_bounds(cx, &format!("MENU_ITEM-{entry}"));
    }
}

#[gpui::test]
async fn an_update_does_not_rebuild_an_unchanged_file(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let main = changed_file("src/main.rs", Some("a\n"), "b\n");
    let notes = changed_file("znotes.md", Some("old\n"), "new\n");
    set_inspector_changes(&inspector, vec![main.clone(), notes], cx);
    let main_buffer = buffer_id_for_file(&inspector, &path("src/main.rs"), cx);
    let main_diff = diff_entity_id(&inspector, &path("src/main.rs"), cx);
    set_inspector_changes(
        &inspector,
        vec![main, changed_file("znotes.md", Some("old\n"), "newer\n")],
        cx,
    );
    assert_eq!(
        buffer_id_for_file(&inspector, &path("src/main.rs"), cx),
        main_buffer
    );
    assert_eq!(
        diff_entity_id(&inspector, &path("src/main.rs"), cx),
        main_diff
    );
}

#[gpui::test]
async fn line_endings_and_mode_only_changes_show_their_notes(cx: &mut TestAppContext) {
    init(cx);
    use_unified_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let from_computed = |computed: ComputedDiff| ChangedFile {
        diff: computed.file,
        lines: computed.lines,
        added: computed.added,
        removed: computed.removed,
        version: 1,
        state: computed.state,
        renamed_from: computed.renamed_from,
    };
    let line_endings = ComputedDiff::with_texts(
        FileDiff {
            path: path("line_endings.txt"),
            old_text: Some("one\ntwo\n".to_string()),
            new_text: "one\r\ntwo\r\n".to_string(),
        },
        None,
    );
    let mode_only = ComputedDiff::with_texts(
        FileDiff {
            path: path("mode.sh"),
            old_text: Some("echo hi\n".to_string()),
            new_text: "echo hi\n".to_string(),
        },
        None,
    );
    set_inspector_changes(
        &inspector,
        vec![from_computed(line_endings), from_computed(mode_only)],
        cx,
    );
    draw(cx);
    let text = changes_display_text(&inspector, cx);
    assert!(
        header_row_for_file(&inspector, &path("line_endings.txt"), cx).is_some(),
        "the file whose line endings changed is in the document: {text}"
    );
    assert!(
        text.contains("Only line endings changed"),
        "the line ending change has its note: {text}"
    );
    assert!(
        text.contains("No text changes"),
        "the identical text has a neutral note: {text}"
    );
}

#[gpui::test]
async fn a_note_file_in_split_view_keeps_both_columns_aligned(cx: &mut TestAppContext) {
    init(cx);
    use_split_view(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let note = ChangedFile {
        diff: Arc::new(FileDiff {
            path: path("a.bin"),
            old_text: Some(String::new()),
            new_text: String::new(),
        }),
        lines: Arc::from([DiffLine::Hunk("Not a text file".to_string())]),
        added: 0,
        removed: 0,
        version: 1,
        state: DiffState::Ready,
        renamed_from: None,
    };
    let changed = changed_file(
        "z/main.rs",
        Some("alpha\nbeta\ngamma\n"),
        "alpha\nBETA\ngamma\n",
    );
    set_inspector_changes(&inspector, vec![note, changed], cx);
    draw(cx);
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let (lhs, rhs) = editor.read_with(cx, |editor, _| {
        (
            editor.lhs_editor().expect("split view").clone(),
            editor.rhs_editor().clone(),
        )
    });
    for line in ["alpha", "gamma"] {
        let lhs_row = display_row_of(&lhs, line, cx);
        let rhs_row = display_row_of(&rhs, line, cx);
        assert!(lhs_row.is_some(), "the left column shows {line}");
        assert_eq!(
            lhs_row, rhs_row,
            "the rows of the columns stay aligned for {line}"
        );
    }
}

#[gpui::test]
async fn right_click_in_the_new_left_column_shows_the_menu(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| {
        let mut settings = EditorSettings::get_global(cx).clone();
        settings.diff_view_style = DiffViewStyle::Unified;
        settings.minimum_split_diff_width = 1.;
        EditorSettings::override_global(settings, cx);
    });
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_inspector_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some("top\nremoved\nbottom\n"),
            "top\nbottom\n",
        )],
        cx,
    );
    draw(cx);
    click_at(cx, "ICON-DiffSplit");
    cx.run_until_parked();
    draw(cx);
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    assert!(
        editor.read_with(cx, |editor, _| editor.is_split()),
        "clicking Split splits the view"
    );
    let lhs = editor.read_with(cx, |editor, _| {
        editor
            .lhs_editor()
            .expect("the split view has a left column")
            .clone()
    });
    let lhs_buffer_id = lhs.update(cx, |lhs, cx| {
        let multibuffer = lhs.buffer().clone();
        let snapshot = multibuffer.read(cx).snapshot(cx);
        snapshot
            .excerpts()
            .next()
            .map(|excerpt| excerpt.context.start.buffer_id)
            .expect("the left column shows the file")
    });
    assert!(
        lhs.read_with(cx, |lhs, cx| lhs.status_for_buffer_id(lhs_buffer_id, cx))
            .is_some(),
        "the left column has the panel's addon"
    );
    let position = lhs_position_of_line(&inspector, "removed", cx);
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    draw(cx);
    assert_bounds(cx, "MENU_ITEM-Open");
}
