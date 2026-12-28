use super::*;
use editor::{DiffViewStyle, EditorSettings, SelectionEffects};
use language::Point;
use settings::Settings as _;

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

fn set_diff_view_style(
    cx: &mut TestAppContext,
    style: DiffViewStyle,
    minimum_split_diff_width: f32,
) {
    cx.update(|cx| {
        let mut settings = EditorSettings::get_global(cx).clone();
        settings.diff_view_style = style;
        settings.minimum_split_diff_width = minimum_split_diff_width;
        EditorSettings::override_global(settings, cx);
    });
}

fn set_changes(
    inspector: &Entity<Inspector>,
    changes: Vec<ChangedFile>,
    cx: &mut VisualTestContext,
) {
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.changes = changes;
        inspector.sync_changes();
        inspector.sync_file_diffs(window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
}

fn open_file_in_panel(inspector: &Entity<Inspector>, file: &str, cx: &mut VisualTestContext) {
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path(file), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

fn loaded_editor(
    inspector: &Entity<Inspector>,
    file: &Path,
    cx: &mut VisualTestContext,
) -> Entity<SplittableEditor> {
    inspector.read_with(cx, |inspector, _| {
        inspector
            .tabs
            .iter()
            .find(|tab| tab.path.as_path() == file)
            .and_then(|tab| match &tab.content {
                FileContent::Loaded { editor, .. } => Some(editor.clone()),
                FileContent::Loading
                | FileContent::Image(_)
                | FileContent::Video(_)
                | FileContent::Failed(_) => None,
            })
            .expect("the file is loaded")
    })
}

fn display_text(editor: &Entity<SplittableEditor>, cx: &mut VisualTestContext) -> String {
    editor.update(cx, |editor, cx| {
        let rhs = editor.rhs_editor().clone();
        rhs.update(cx, |rhs, cx| rhs.display_text(cx))
    })
}

fn diff_hunk_rows(editor: &Entity<SplittableEditor>, cx: &mut VisualTestContext) -> Vec<u32> {
    editor.update(cx, |editor, cx| {
        let multibuffer = editor.rhs_editor().read(cx).buffer().clone();
        multibuffer
            .read(cx)
            .snapshot(cx)
            .diff_hunks()
            .map(|hunk| hunk.row_range.start.0)
            .collect()
    })
}

fn cursor_row(editor: &Entity<SplittableEditor>, cx: &mut VisualTestContext) -> u32 {
    editor.update(cx, |editor, cx| {
        let rhs = editor.rhs_editor().clone();
        rhs.update(cx, |rhs, cx| {
            let snapshot = rhs.display_snapshot(cx);
            rhs.selections.newest::<Point>(&snapshot).head().row
        })
    })
}

fn scroll_y(editor: &Entity<SplittableEditor>, cx: &mut VisualTestContext) -> f64 {
    editor.update(cx, |editor, cx| {
        let rhs = editor.rhs_editor().clone();
        rhs.update(cx, |rhs, cx| rhs.scroll_position(cx).y)
    })
}

fn is_split(editor: &Entity<SplittableEditor>, cx: &mut VisualTestContext) -> bool {
    editor.read_with(cx, |editor, _| editor.is_split())
}

fn changed_main_file() -> (String, String) {
    let mut old_text = String::new();
    let mut new_text = String::new();
    for row in 0..80 {
        if row == 60 {
            old_text.push_str("old line\n");
            new_text.push_str("new line\n");
        } else {
            old_text.push_str(&format!("line {row}\n"));
            new_text.push_str(&format!("line {row}\n"));
        }
    }
    (old_text, new_text)
}

#[gpui::test]
async fn opening_a_changed_file_shows_added_and_removed_lines_at_its_first_change(
    cx: &mut TestAppContext,
) {
    init(cx);
    set_diff_view_style(cx, DiffViewStyle::Unified, 100.);
    let fs = project_fs(cx).await;
    let (old_text, new_text) = changed_main_file();
    fs.insert_file(path("src/main.rs"), new_text.clone().into_bytes())
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some(old_text.as_str()),
            new_text.as_str(),
        )],
        cx,
    );
    open_file_in_panel(&inspector, "src/main.rs", cx);

    let editor = loaded_editor(&inspector, &path("src/main.rs"), cx);
    let text = display_text(&editor, cx);
    assert!(text.contains("old line"), "{text}");
    assert!(text.contains("new line"), "{text}");
    let hunk_rows = diff_hunk_rows(&editor, cx);
    assert!(!hunk_rows.is_empty(), "the changes are marked");
    assert_eq!(cursor_row(&editor, cx), hunk_rows[0]);
    assert!(
        scroll_y(&editor, cx) > 0.,
        "the file is scrolled to the change"
    );
}

#[gpui::test]
async fn an_unchanged_file_has_no_marks_and_is_not_split_in_a_wide_panel(cx: &mut TestAppContext) {
    init(cx);
    set_diff_view_style(cx, DiffViewStyle::Split, 1.);
    let fs = project_fs(cx).await;
    let (old_text, new_text) = changed_main_file();
    fs.insert_file(path("src/main.rs"), new_text.clone().into_bytes())
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some(old_text.as_str()),
            new_text.as_str(),
        )],
        cx,
    );
    open_file_in_panel(&inspector, "src/main.rs", cx);
    draw(cx);
    let changed_editor = loaded_editor(&inspector, &path("src/main.rs"), cx);
    assert!(
        is_split(&changed_editor, cx),
        "the changed file is split in a wide panel"
    );

    open_file_in_panel(&inspector, "b.txt", cx);
    draw(cx);
    let editor = loaded_editor(&inspector, &path("b.txt"), cx);
    assert!(diff_hunk_rows(&editor, cx).is_empty());
    assert!(!is_split(&editor, cx));
    assert!(!has_bounds(cx, "inspector-next-change"));
    assert_bounds(cx, "inspector-copy-path");
}

#[gpui::test]
async fn a_deleted_changed_file_shows_its_removed_text(cx: &mut TestAppContext) {
    init(cx);
    set_diff_view_style(cx, DiffViewStyle::Unified, 100.);
    let fs = project_fs(cx).await;
    fs.insert_file(path("removed.txt"), b"gone text\n".to_vec())
        .await;
    fs.remove_file(&path("removed.txt"), Default::default())
        .await
        .expect("the file is there");
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_changes(
        &inspector,
        vec![changed_file("removed.txt", Some("gone text\n"), "")],
        cx,
    );
    open_file_in_panel(&inspector, "removed.txt", cx);

    let shown_text = inspector.read_with(cx, |inspector, cx| {
        tab_text(inspector, &path("removed.txt"), cx)
    });
    assert_eq!(shown_text.as_deref(), Some(""));
    let editor = loaded_editor(&inspector, &path("removed.txt"), cx);
    let text = display_text(&editor, cx);
    assert!(text.contains("gone text"), "{text}");
}

#[gpui::test]
async fn a_commit_takes_the_marks_away_and_keeps_the_scroll_position(cx: &mut TestAppContext) {
    init(cx);
    set_diff_view_style(cx, DiffViewStyle::Unified, 100.);
    let fs = project_fs(cx).await;
    let (old_text, new_text) = changed_main_file();
    fs.insert_file(path("src/main.rs"), new_text.clone().into_bytes())
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some(old_text.as_str()),
            new_text.as_str(),
        )],
        cx,
    );
    open_file_in_panel(&inspector, "src/main.rs", cx);
    let editor = loaded_editor(&inspector, &path("src/main.rs"), cx);
    assert!(!diff_hunk_rows(&editor, cx).is_empty());

    editor.update_in(cx, |editor, window, cx| {
        let rhs = editor.rhs_editor().clone();
        rhs.update(cx, |rhs, cx| {
            rhs.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
                selections.select_ranges([Point::new(10, 0)..Point::new(10, 0)]);
            });
            rhs.set_scroll_position(gpui::Point::new(0., 20.), window, cx);
        });
    });
    draw(cx);
    let before = scroll_y(&editor, cx);
    assert!(before > 0., "the file scrolled");

    set_changes(&inspector, Vec::new(), cx);
    assert!(diff_hunk_rows(&editor, cx).is_empty(), "the marks are gone");
    assert_eq!(scroll_y(&editor, cx), before);
}

#[gpui::test]
async fn a_new_edit_on_disk_adds_marks(cx: &mut TestAppContext) {
    init(cx);
    set_diff_view_style(cx, DiffViewStyle::Unified, 100.);
    let fs = project_fs(cx).await;
    fs.insert_file(path("src/main.rs"), b"alpha\nbeta\n".to_vec())
        .await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    open_file_in_panel(&inspector, "src/main.rs", cx);
    let editor = loaded_editor(&inspector, &path("src/main.rs"), cx);
    assert!(diff_hunk_rows(&editor, cx).is_empty());

    fs.insert_file(path("src/main.rs"), b"alpha\nbeta changed\n".to_vec())
        .await;
    set_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some("alpha\nbeta\n"),
            "alpha\nbeta changed\n",
        )],
        cx,
    );
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.read_file_again(&path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert!(!diff_hunk_rows(&editor, cx).is_empty());
    let text = display_text(&editor, cx);
    assert!(text.contains("beta changed"), "{text}");
}

#[gpui::test]
async fn open_file_at_shows_a_line_in_the_middle_of_the_view(cx: &mut TestAppContext) {
    init(cx);
    set_diff_view_style(cx, DiffViewStyle::Unified, 100.);
    let fs = project_fs(cx).await;
    let lines = (0..80)
        .map(|row| format!("line {row}\n"))
        .collect::<String>();
    fs.insert_file(path("src/main.rs"), lines.into_bytes())
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file_at(path("src/main.rs"), Some(40), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    let editor = loaded_editor(&inspector, &path("src/main.rs"), cx);
    assert_eq!(cursor_row(&editor, cx), 40);
    assert!(scroll_y(&editor, cx) > 0.);

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        cursor_row(&editor, cx),
        40,
        "opening an open tab without a row keeps the place"
    );

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file_at(path("src/main.rs"), Some(5), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert_eq!(cursor_row(&editor, cx), 5);
}

#[gpui::test]
async fn removed_lines_can_be_selected_and_copied_with_cmd_c(cx: &mut TestAppContext) {
    init_with_keymap(cx);
    set_diff_view_style(cx, DiffViewStyle::Unified, 100.);
    let fs = project_fs(cx).await;
    let old_text = "top\nkept\nremoved line\nbottom\n";
    let new_text = "top\nkept\nadded line\nbottom\n";
    fs.insert_file(path("src/main.rs"), new_text.as_bytes().to_vec())
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_changes(
        &inspector,
        vec![changed_file("src/main.rs", Some(old_text), new_text)],
        cx,
    );
    open_file_in_panel(&inspector, "src/main.rs", cx);
    click_at(cx, "inspector-file-body");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_keystrokes("cmd-c");
    cx.run_until_parked();
    let copied = clipboard_text(cx).unwrap_or_default();
    assert!(copied.contains("removed line"), "{copied}");
    assert!(copied.contains("added line"), "{copied}");
}

#[gpui::test]
async fn next_and_previous_change_move_between_two_changes(cx: &mut TestAppContext) {
    init(cx);
    set_diff_view_style(cx, DiffViewStyle::Unified, 100.);
    let fs = project_fs(cx).await;
    let mut old_text = String::new();
    let mut new_text = String::new();
    for row in 0..100 {
        if row == 20 {
            old_text.push_str("first old\n");
            new_text.push_str("first new\n");
        } else if row == 70 {
            old_text.push_str("second old\n");
            new_text.push_str("second new\n");
        } else {
            old_text.push_str(&format!("line {row}\n"));
            new_text.push_str(&format!("line {row}\n"));
        }
    }
    fs.insert_file(path("src/main.rs"), new_text.clone().into_bytes())
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    set_changes(
        &inspector,
        vec![changed_file(
            "src/main.rs",
            Some(old_text.as_str()),
            new_text.as_str(),
        )],
        cx,
    );
    open_file_in_panel(&inspector, "src/main.rs", cx);
    let editor = loaded_editor(&inspector, &path("src/main.rs"), cx);
    let hunk_rows = diff_hunk_rows(&editor, cx);
    assert_eq!(hunk_rows.len(), 2);
    assert_eq!(cursor_row(&editor, cx), hunk_rows[0]);

    click_at(cx, "inspector-next-change");
    assert_eq!(cursor_row(&editor, cx), hunk_rows[1]);
    click_at(cx, "inspector-previous-change");
    assert_eq!(cursor_row(&editor, cx), hunk_rows[0]);
}
