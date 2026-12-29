use super::*;
use editor::{DiffViewStyle, EditorSettings};
use settings::Settings as _;

fn load_changes_search_keymap(cx: &mut TestAppContext) {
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

fn use_unified_diff_style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = EditorSettings::get_global(cx).clone();
        settings.diff_view_style = DiffViewStyle::Unified;
        settings.minimum_split_diff_width = 1.;
        EditorSettings::override_global(settings, cx);
    });
}

async fn open_changes_with_search(
    fs: Arc<FakeFs>,
    changes: Vec<crate::thread::ComputedDiff>,
    cx: &mut TestAppContext,
) -> (Entity<Inspector>, &mut VisualTestContext) {
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(folder_changes(changes), cx);
    });
    cx.run_until_parked();
    draw(cx);
    (inspector, cx)
}

fn click_panel_document(cx: &mut VisualTestContext) {
    draw(cx);
    let bounds = assert_bounds(cx, "agents-inspector");
    cx.simulate_click(
        gpui::point(bounds.left() + px(160.), bounds.top() + px(300.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    draw(cx);
}

fn open_changes_search(cx: &mut VisualTestContext) {
    click_panel_document(cx);
    cx.simulate_keystrokes("cmd-f");
    draw(cx);
}

fn open_file_and_search(inspector: &Entity<Inspector>, file: &str, cx: &mut VisualTestContext) {
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path(file), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    open_changes_search(cx);
}

fn bounds_of_selector(
    cx: &mut VisualTestContext,
    selector: &str,
) -> Vec<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds_with_prefix(selector)
        .into_iter()
        .filter(|(name, _)| name.as_str() == selector)
        .map(|(_, bounds)| bounds)
        .collect()
}

fn inside(bounds: gpui::Bounds<gpui::Pixels>, row: gpui::Bounds<gpui::Pixels>) -> bool {
    let center = bounds.center();
    center.x >= row.left()
        && center.x <= row.right()
        && center.y >= row.top()
        && center.y <= row.bottom()
}

fn assert_only_in_row(
    cx: &mut VisualTestContext,
    selector: &str,
    row_selector: &str,
    row_name: &str,
) {
    let row = assert_bounds(cx, row_selector);
    let found = bounds_of_selector(cx, selector);
    assert_eq!(
        found.len(),
        1,
        "{selector} is shown once in the {row_name}, not repeated in the search bar: {found:?}"
    );
    assert!(
        inside(found[0], row),
        "{selector} is in the {row_name}, not the search bar: {:?} outside {:?}",
        found[0],
        row
    );
}

fn assert_search_row_has_only_search_controls(cx: &mut VisualTestContext) {
    let search_row = assert_bounds(cx, "inspector-search-row");
    for selector in ["buffer-search-query", "ICON-Close"] {
        let found = bounds_of_selector(cx, selector);
        assert!(
            found.iter().any(|bounds| inside(*bounds, search_row)),
            "{selector} stays in the search row: {found:?}"
        );
    }
    for selector in [
        "ICON-ChevronDownUp",
        "ICON-ChevronUpDown",
        "ICON-DiffUnified",
        "ICON-DiffSplit",
        "ICON-DiffSplitAuto",
    ] {
        let repeated: Vec<_> = bounds_of_selector(cx, selector)
            .into_iter()
            .filter(|bounds| inside(*bounds, search_row))
            .collect();
        assert!(
            repeated.is_empty(),
            "{selector} belongs to the panel toolbar, not the search bar: {repeated:?}"
        );
    }
}

#[gpui::test]
async fn changes_search_shows_fold_and_diff_controls_only_in_the_panel_header(
    cx: &mut TestAppContext,
) {
    load_changes_search_keymap(cx);
    use_unified_diff_style(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_changes_with_search(
        fs,
        vec![
            computed_file("b.txt", Some("old text\n"), "new text\n"),
            computed_file("src/main.rs", Some("old text\n"), "new text\n"),
        ],
        cx,
    )
    .await;
    open_changes_search(cx);
    assert!(inspector.read_with(cx, |inspector, cx| inspector.toolbar.is_searching(cx)));
    assert_search_row_has_only_search_controls(cx);
    for selector in ["ICON-ChevronDownUp", "ICON-DiffUnified", "ICON-DiffSplit"] {
        assert_only_in_row(cx, selector, "inspector-changes-header", "changes header");
    }
    let header = assert_bounds(cx, "inspector-changes-header");
    let collapse_all = assert_bounds(cx, "inspector-toggle-all-changes");
    assert!(
        inside(collapse_all, header),
        "Collapse All sits in the changes header while searching: {collapse_all:?}"
    );

    click_at(cx, "inspector-toggle-all-changes");
    let folded = inspector.read_with(cx, |inspector, cx| {
        let editor = inspector.changes_view.read(cx).editor().clone();
        editor
            .read(cx)
            .rhs_editor()
            .read(cx)
            .folded_buffers(cx)
            .len()
    });
    assert_eq!(
        folded, 2,
        "Collapse All in the changes header folds every file during a search"
    );
    assert_only_in_row(
        cx,
        "ICON-ChevronUpDown",
        "inspector-changes-header",
        "changes header",
    );
    assert_search_row_has_only_search_controls(cx);

    click_at(cx, "ICON-DiffSplit");
    let split = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().read(cx).is_split()
    });
    assert!(
        split,
        "Split in the changes header switches the diff view during a search"
    );
    assert!(inspector.read_with(cx, |inspector, cx| inspector.toolbar.is_searching(cx)));
    assert_search_row_has_only_search_controls(cx);
}

#[gpui::test]
async fn file_search_shows_fold_and_diff_controls_only_in_the_panel_header(
    cx: &mut TestAppContext,
) {
    load_changes_search_keymap(cx);
    use_unified_diff_style(cx);
    let fs = project_fs(cx).await;
    let new_main = "fn main() {\n    let needle = 1;\n}\n";
    fs.insert_file(path("src/main.rs"), new_main.as_bytes().to_vec())
        .await;
    let (inspector, cx) = open_changes_with_search(
        fs,
        vec![computed_file(
            "src/main.rs",
            Some("fn main() {\n    let old = 1;\n}\n"),
            new_main,
        )],
        cx,
    )
    .await;
    open_file_and_search(&inspector, "src/main.rs", cx);
    assert!(inspector.read_with(cx, |inspector, cx| inspector.toolbar.is_searching(cx)));
    assert_search_row_has_only_search_controls(cx);
    for selector in ["ICON-ChevronDownUp", "ICON-DiffUnified", "ICON-DiffSplit"] {
        assert_only_in_row(cx, selector, "inspector-file-header", "file header");
    }
    let header = assert_bounds(cx, "inspector-file-header");
    let collapse_all = assert_bounds(cx, "inspector-toggle-all-changes");
    assert!(
        inside(collapse_all, header),
        "Collapse All sits in the file header while searching: {collapse_all:?}"
    );
}

#[gpui::test]
async fn switching_tabs_keeps_search_controls_in_the_shown_panel_header(cx: &mut TestAppContext) {
    load_changes_search_keymap(cx);
    use_unified_diff_style(cx);
    let fs = project_fs(cx).await;
    let new_main = "fn main() {\n    let needle = 1;\n}\n";
    fs.insert_file(path("src/main.rs"), new_main.as_bytes().to_vec())
        .await;
    let (inspector, cx) = open_changes_with_search(
        fs,
        vec![computed_file(
            "src/main.rs",
            Some("fn main() {\n    let old = 1;\n}\n"),
            new_main,
        )],
        cx,
    )
    .await;
    open_changes_search(cx);
    assert_search_row_has_only_search_controls(cx);
    for selector in ["ICON-ChevronDownUp", "ICON-DiffUnified", "ICON-DiffSplit"] {
        assert_only_in_row(cx, selector, "inspector-changes-header", "changes header");
    }

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert!(inspector.read_with(cx, |inspector, cx| inspector.toolbar.is_searching(cx)));
    assert_search_row_has_only_search_controls(cx);
    for selector in ["ICON-ChevronDownUp", "ICON-DiffUnified", "ICON-DiffSplit"] {
        assert_only_in_row(cx, selector, "inspector-file-header", "file header");
    }

    click_at(cx, "inspector-changes-tab");
    assert!(inspector.read_with(cx, |inspector, cx| inspector.toolbar.is_searching(cx)));
    assert_search_row_has_only_search_controls(cx);
    for selector in ["ICON-ChevronDownUp", "ICON-DiffUnified", "ICON-DiffSplit"] {
        assert_only_in_row(cx, selector, "inspector-changes-header", "changes header");
    }
}

#[gpui::test]
async fn narrow_changes_search_has_no_fold_or_diff_controls(cx: &mut TestAppContext) {
    load_changes_search_keymap(cx);
    use_unified_diff_style(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_changes_with_search(
        fs,
        vec![
            computed_file("b.txt", Some("old text\n"), "new text\n"),
            computed_file("src/main.rs", Some("old text\n"), "new text\n"),
        ],
        cx,
    )
    .await;
    cx.simulate_resize(gpui::size(px(820.), px(760.)));
    cx.run_until_parked();
    draw(cx);
    open_changes_search(cx);
    assert!(inspector.read_with(cx, |inspector, cx| inspector.toolbar.is_searching(cx)));
    let search_row = assert_bounds(cx, "inspector-search-row");
    assert!(
        search_row.size.width < px(560.),
        "the search row uses the narrow layout: {search_row:?}"
    );
    assert_search_row_has_only_search_controls(cx);
    for selector in ["ICON-ChevronDownUp", "ICON-DiffUnified", "ICON-DiffSplit"] {
        assert_only_in_row(cx, selector, "inspector-changes-header", "changes header");
    }
    let query = assert_bounds(cx, "buffer-search-query");
    assert!(
        query.left() <= search_row.left() + px(16.),
        "the query field starts at the search row inset, with no control block in front: query {query:?} in {search_row:?}"
    );
}
