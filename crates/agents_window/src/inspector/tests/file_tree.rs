use super::super::file_tree::ignored_paths;
use super::*;
use crate::worktree_scenario_tests::git;
use fs::{FakeFs, RealFs};
use gpui::{
    Modifiers, MouseButton, TestAppContext, UpdateGlobal as _, VisualTestContext, point, px, size,
};
use serde_json::json;
use std::sync::Arc;

const TREE_MIN_DRAGGED_WIDTH: f32 = 280.;

fn init_with_keys(cx: &mut TestAppContext) {
    crate::tests::window::init(cx);
}

async fn simple_tree(cx: &mut TestAppContext, tree: serde_json::Value) -> Arc<FakeFs> {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(ROOT, tree).await;
    fs
}

fn tab_editor(inspector: &Inspector, file: &Path) -> Option<Entity<SplittableEditor>> {
    let tab = inspector.tabs.iter().find(|tab| tab.path() == file)?;
    match &tab.content {
        FileContent::Loaded { editor, .. } => Some(editor.clone()),
        FileContent::Loading
        | FileContent::Image(_)
        | FileContent::Video(_)
        | FileContent::Failed(_) => None,
    }
}

fn request_tree(inspector: &Entity<Inspector>, cx: &mut VisualTestContext) {
    inspector.update(cx, |inspector, cx| inspector.file_tree.display.request(cx));
    cx.run_until_parked();
    draw(cx);
}

fn tree_width(inspector: &Entity<Inspector>, cx: &mut VisualTestContext) -> gpui::Pixels {
    inspector.read_with(cx, |_inspector, cx| {
        crate::inspector::file_tree::size::TreeWidth::at(px(1400.), cx)
    })
}

fn double_click_at(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    for click_count in [1, 2] {
        cx.simulate_event(gpui::MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
        });
        draw(cx);
    }
}

#[gpui::test]
async fn folded_single_folder_chains_open_to_their_files(cx: &mut TestAppContext) {
    init(cx);
    let fs = simple_tree(
        cx,
        json!({
            ".git": {},
            "src": {"main": {"java": {"Main.java": "class Main {}\n"}}}
        }),
    )
    .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    assert_bounds(cx, "inspector-tree-java");
    assert!(!has_bounds(cx, "inspector-tree-Main.java"));
    click_at(cx, "inspector-tree-java");
    assert_bounds(cx, "inspector-tree-Main.java");
}

#[gpui::test]
async fn a_deleted_file_in_a_missing_folder_is_struck_out_and_opens_its_text(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    set_inspector_changes(
        &inspector,
        vec![changed_file("gone/deep/file.rs", Some("bye\n"), "")],
        cx,
    );
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.file_tree.check_deleted_files(
            &inspector.changes.clone(),
            inspector.disk_sync.fs.clone(),
            inspector.changes_view.clone(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-gone");
    click_at(cx, "inspector-tree-gone");
    assert_bounds(cx, "inspector-tree-deep");
    click_at(cx, "inspector-tree-deep");
    assert_bounds(cx, "inspector-tree-file.rs");
    assert_bounds(cx, "inspector-tree-deleted");
    click_at(cx, "inspector-tree-file.rs");
    let editor = inspector.read_with(cx, |inspector, _| {
        assert_eq!(
            inspector.active_file(),
            Some(path("gone/deep/file.rs").as_path())
        );
        tab_editor(inspector, &path("gone/deep/file.rs")).expect("the file is shown")
    });
    let shown = editor.update(cx, |editor, cx| {
        editor
            .rhs_editor()
            .clone()
            .update(cx, |editor, cx| editor.display_text(cx))
    });
    assert!(shown.contains("bye"), "{shown}");
}

#[gpui::test]
async fn git_names_the_ignored_files_and_folders(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path();
    git(root, &["init", "-b", "main"]);
    for (file, text) in [
        (".gitignore", "target/\n*.log\n!kept.log\n"),
        ("target/debug/app", ""),
        ("crates/one/error.log", ""),
        ("crates/one/kept.log", ""),
        ("crates/one/main.rs", ""),
    ] {
        let file = root.join(file);
        let folder = file.parent().expect("the file has a folder");
        std::fs::create_dir_all(folder).expect("the folder is made");
        std::fs::write(file, text).expect("the file is written");
    }
    let real_fs: Arc<dyn Fs> = RealFs::new(None, cx.executor());

    let mut ignored = ignored_paths(&real_fs, root)
        .await
        .expect("git lists them")
        .into_iter()
        .collect::<Vec<_>>();
    ignored.sort();
    assert_eq!(
        ignored,
        [root.join("crates/one/error.log"), root.join("target")]
    );

    let folder = root.join("crates");
    assert_eq!(
        ignored_paths(&real_fs, &folder)
            .await
            .expect("git lists them")
            .into_iter()
            .collect::<Vec<_>>(),
        [folder.join("one/error.log")]
    );
}

#[gpui::test]
async fn ignored_files_are_dimmed_and_still_open(cx: &mut TestAppContext) {
    init(cx);
    let fs = simple_tree(
        cx,
        json!({
            "ignored.log": "ignored\n",
            "kept.rs": "fn main() {}\n"
        }),
    )
    .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    inspector.update(cx, |inspector, _| {
        inspector
            .file_tree
            .ignored
            .set_paths(HashSet::from_iter([path("ignored.log")]));
        inspector.file_tree.display.invalidate_rows();
    });
    request_tree(&inspector, cx);
    assert_bounds(cx, "inspector-tree-ignored");
    click_at(cx, "inspector-tree-ignored.log");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("ignored.log"))
    );
}

#[gpui::test]
async fn a_folded_folder_shows_how_many_files_changed_in_it(cx: &mut TestAppContext) {
    init(cx);
    let fs = simple_tree(
        cx,
        json!({
            ".git": {},
            "src": {"main": {"java": {"A.java": "", "B.java": ""}}}
        }),
    )
    .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    set_inspector_changes(
        &inspector,
        vec![
            changed_file("src/main/java/A.java", Some("a"), "a\n"),
            changed_file("src/main/java/B.java", Some("b"), "b\n"),
        ],
        cx,
    );
    draw(cx);
    assert_bounds(cx, "inspector-tree-java");
    assert_bounds(cx, "inspector-tree-count-java");
}

#[gpui::test]
async fn opening_a_file_reveals_it_when_auto_reveal_is_on(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    cx.update(|cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .project_panel
                    .get_or_insert_default()
                    .auto_reveal_entries = Some(true);
            });
        });
    });
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/deep/widget.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-widget.rs");
    assert_bounds(cx, "inspector-tree-active");
}

#[gpui::test]
async fn changed_files_only_lists_changed_files_and_their_folders_open(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    set_inspector_changes(
        &inspector,
        vec![changed_file("src/main.rs", Some("old\n"), "new\n")],
        cx,
    );
    click_at(cx, "inspector-changed-only");
    assert_bounds(cx, "inspector-tree-src");
    assert_bounds(cx, "inspector-tree-main.rs");
    assert!(!has_bounds(cx, "inspector-tree-b.txt"));
    assert!(!has_bounds(cx, "inspector-tree-guide.md"));
}

#[gpui::test]
async fn collapse_all_folds_every_open_folder(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    click_at(cx, "inspector-tree-src");
    assert_bounds(cx, "inspector-tree-main.rs");
    click_at(cx, "inspector-collapse-all-folders");
    assert!(!has_bounds(cx, "inspector-tree-main.rs"));
    assert_bounds(cx, "inspector-tree-src");
}

#[gpui::test]
async fn left_and_right_keys_fold_open_and_move_to_children_or_text(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    click_at(cx, "inspector-tree-src");
    assert_bounds(cx, "inspector-tree-main.rs");
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "inspector-tree-main.rs"));
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-main.rs");
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src/deep"))
    );
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src"))
    );

    click_at(cx, "inspector-find-file");
    cx.simulate_input("sr");
    cx.run_until_parked();
    cx.simulate_keystrokes("left");
    cx.simulate_input("X");
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, cx| inspector
            .file_tree
            .filter
            .editor
            .read(cx)
            .text(cx)),
        "sXr"
    );
}

#[gpui::test]
async fn f2_renames_the_selected_tree_row_with_the_tree_key_context(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    click_at(cx, "inspector-tree-b.txt");
    cx.update(|window, cx| {
        let context = inspector.read(cx).file_tree.key_context(
            window,
            cx,
            inspector.read(cx).file_actions.edit().is_some(),
        );
        assert!(context.contains("InspectorTree"));
    });
    cx.simulate_keystrokes("f2");
    cx.run_until_parked();
    draw(cx);
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_some()));
}

#[gpui::test]
async fn fuzzy_search_puts_the_best_match_first_and_marks_letters(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    click_at(cx, "inspector-find-file");
    cx.simulate_input("sdw");
    cx.run_until_parked();
    draw(cx);
    let found = inspector.read_with(cx, |inspector, _| {
        inspector
            .file_tree
            .filter
            .results
            .iter()
            .map(|result| result.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(found.first(), Some(&path("src/deep/widget.rs")));
    assert_bounds(cx, "inspector-tree-widget.rs");
    let marks = inspector.read_with(cx, |inspector, _| {
        inspector.file_tree.filter.results.iter().any(|result| {
            !result.name_highlights.is_empty() || !result.parent_highlights.is_empty()
        })
    });
    assert!(marks);
}

#[gpui::test]
async fn dragging_the_tree_edge_changes_and_remembers_its_width(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    let before = assert_bounds(cx, "inspector-tree").size.width;
    assert!(before.as_f32() <= TREE_WIDTH);
    let handle = assert_bounds(cx, "inspector-tree-resize-handle");
    let start = handle.center();
    let end = start - point(px(80.), px(0.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        start - point(px(20.), px(0.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    let dragged = assert_bounds(cx, "inspector-tree").size.width;
    assert!(dragged > before);
    assert!(dragged.as_f32() >= TREE_MIN_DRAGGED_WIDTH);
    cx.executor().advance_clock(TREE_WIDTH_SAVE_DELAY);
    cx.run_until_parked();
    let stored = cx
        .update(|_, cx| db::kvp::KeyValueStore::global(cx).read_kvp(TREE_WIDTH_KEY))
        .expect("the store is readable");
    assert!(stored.is_some());
    let remembered = tree_width(&inspector, cx).as_f32();
    assert!((remembered - dragged.as_f32()).abs() < 2.);

    let (second, second_cx) = open_inspector(fs, None, cx);
    second_cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&second, second_cx);
    let kept = assert_bounds(second_cx, "inspector-tree").size.width;
    assert!((kept.as_f32() - dragged.as_f32()).abs() < 2.);
    let second_handle = assert_bounds(second_cx, "inspector-tree-resize-handle");
    double_click_at(second_cx, second_handle.center());
    second_cx.run_until_parked();
    draw(second_cx);
    let reset = assert_bounds(second_cx, "inspector-tree").size.width;
    assert!((reset.as_f32() - before.as_f32()).abs() < 2.);
}

#[gpui::test]
async fn a_deleted_file_in_a_folder_with_one_subfolder_keeps_its_row(cx: &mut TestAppContext) {
    init(cx);
    let fs = simple_tree(
        cx,
        json!({"src": {"old.rs": "old\n", "main": {"A.java": ""}}}),
    )
    .await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    click_at(cx, "inspector-tree-src");
    assert_bounds(cx, "inspector-tree-old.rs");
    fs.remove_file(&path("src/old.rs"), Default::default())
        .await
        .expect("the file is there");
    inspector.update(cx, |inspector, cx| {
        inspector.file_tree.reload_directory(
            inspector.disk_sync.fs.clone(),
            path("."),
            &path("src"),
            cx,
        );
    });
    cx.run_until_parked();
    set_inspector_changes(
        &inspector,
        vec![changed_file("src/old.rs", Some("old\n"), "")],
        cx,
    );
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.file_tree.check_deleted_files(
            &inspector.changes.clone(),
            inspector.disk_sync.fs.clone(),
            inspector.changes_view.clone(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-old.rs");
    assert_bounds(cx, "inspector-tree-deleted");
}

#[gpui::test]
async fn a_search_with_several_words_finds_the_file_and_marks_every_word(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    click_at(cx, "inspector-find-file");
    cx.simulate_input("widget deep");
    cx.run_until_parked();
    draw(cx);
    let first = inspector.read_with(cx, |inspector, _| {
        inspector.file_tree.filter.results.first().cloned()
    });
    let first = first.expect("the file is found");
    assert_eq!(first.path, path("src/deep/widget.rs"));
    assert!(
        !first.name_highlights.is_empty(),
        "the name is marked: {:?}",
        first.name_highlights
    );
    assert!(
        !first.parent_highlights.is_empty(),
        "the folder is marked: {:?}",
        first.parent_highlights
    );
}

#[gpui::test]
async fn a_narrow_tree_moves_its_header_buttons_into_a_menu(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    let handle = assert_bounds(cx, "inspector-tree-resize-handle");
    let start = handle.center();
    let end = start + point(px(400.), px(0.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        start + point(px(40.), px(0.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    let tree = assert_bounds(cx, "inspector-tree");
    assert!(
        tree.size.width.as_f32() <= 110.,
        "the tree is narrow: {:?}",
        tree.size
    );
    assert_bounds(cx, "inspector-tree-more");
    assert!(!has_bounds(cx, "inspector-changed-only"));
    assert!(!has_bounds(cx, "inspector-select-opened-file"));
    assert!(!has_bounds(cx, "inspector-collapse-all-folders"));
    let hide = assert_bounds(cx, "inspector-hide-tree");
    assert!(
        hide.right() <= tree.right() + px(1.),
        "the hide button is cut off: {hide:?} in {tree:?}"
    );
    click_at(cx, "inspector-tree-more");
    assert_bounds(cx, "MENU_ITEM-Changed Files Only");
    assert_bounds(cx, "MENU_ITEM-Select Opened File");
    assert_bounds(cx, "MENU_ITEM-Collapse All");
    click_at(cx, "MENU_ITEM-Changed Files Only");
    assert!(inspector.read_with(cx, |inspector, _| {
        inspector.file_tree.settings.is_changed_only()
    }));
    click_at(cx, "inspector-tree-more");
    let toggled = cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .find(|node| node.label() == Some("Changed Files Only"))
            .and_then(|node| node.toggled())
    });
    assert_eq!(toggled, Some(gpui::Toggled::True));
}

#[gpui::test]
async fn select_opened_file_clears_a_search_that_hides_it(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/deep/widget.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    click_at(cx, "inspector-find-file");
    cx.simulate_input("guide");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "inspector-tree-widget.rs"));
    click_at(cx, "inspector-select-opened-file");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .filter
            .query
            .as_str()
            .to_string()),
        ""
    );
    assert_bounds(cx, "inspector-tree-widget.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src/deep/widget.rs"))
    );
}

#[gpui::test]
async fn created_modified_and_deleted_files_show_a_m_d(cx: &mut TestAppContext) {
    init(cx);
    let fs = simple_tree(cx, json!({"added.rs": "new\n", "modified.rs": "old\n"})).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    set_inspector_changes(
        &inspector,
        vec![
            changed_file("added.rs", None, "new\n"),
            changed_file("modified.rs", Some("old\n"), "new\n"),
            changed_file("deleted.rs", Some("gone\n"), ""),
        ],
        cx,
    );
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.file_tree.check_deleted_files(
            &inspector.changes.clone(),
            inspector.disk_sync.fs.clone(),
            inspector.changes_view.clone(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    draw(cx);
    let letters = inspector.read_with(cx, |inspector, _| {
        ["added.rs", "modified.rs", "deleted.rs"].map(|name| {
            inspector
                .file_tree
                .status_of(&path(name))
                .map(crate::inspector::messages::status_letter)
        })
    });
    assert_eq!(letters, [Some("A"), Some("M"), Some("D")]);
    assert_bounds(cx, "inspector-tree-status-added.rs");
    assert_bounds(cx, "inspector-tree-status-modified.rs");
    assert_bounds(cx, "inspector-tree-status-deleted.rs");
}

#[gpui::test]
async fn the_tree_keys_move_select_open_and_fold(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    request_tree(&inspector, cx);
    click_at(cx, "inspector-tree-b.txt");
    for (key, expected) in [
        ("up", "A.md"),
        ("down", "b.txt"),
        ("home", "Docs"),
        ("end", "b.txt"),
        ("cmd-up", "Docs"),
        ("cmd-down", "b.txt"),
    ] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        draw(cx);
        assert_eq!(
            inspector.read_with(cx, |inspector, _| inspector
                .file_tree
                .selection
                .focused
                .clone()),
            Some(path(expected)),
            "after {key}"
        );
    }
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("b.txt"))
    );
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("A.md")),
        "space leaves the keyboard in the tree"
    );
    click_at(cx, "inspector-tree-src");
    assert_bounds(cx, "inspector-tree-main.rs");
    cx.simulate_keystrokes("cmd-left");
    cx.run_until_parked();
    draw(cx);
    assert!(!has_bounds(cx, "inspector-tree-main.rs"));
}

mod file_tree_tooltip_menu;

fn entry(path: &str, is_dir: bool) -> TreeEntry {
    TreeEntry {
        path: PathBuf::from(path),
        is_dir,
    }
}

fn sorted(mut entries: Vec<TreeEntry>) -> Vec<String> {
    sort_entries(&mut entries);
    entries
        .into_iter()
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn sort_entries_orders_folders_first_ignoring_case() {
    assert_eq!(
        sorted(vec![
            entry("/r/zeta", true),
            entry("/r/alpha", true),
            entry("/r/A.txt", false),
        ]),
        ["/r/alpha", "/r/zeta", "/r/A.txt"]
    );
    assert_eq!(
        sorted(vec![
            entry("/r/B.txt", false),
            entry("/r/a.txt", false),
            entry("/r/C.txt", false),
        ]),
        ["/r/a.txt", "/r/B.txt", "/r/C.txt"]
    );
}

#[test]
fn sort_entries_unicode_folders_before_files() {
    assert_eq!(
        sorted(vec![entry("/r/файл", false), entry("/r/Папка", true),]),
        ["/r/Папка", "/r/файл"]
    );
}

#[test]
fn entries_are_sorted_by_kind_then_name() {
    assert_eq!(
        sorted(vec![
            entry("/r/a.rs", false),
            entry("/r/z", true),
            entry("/r/b", true)
        ]),
        ["/r/b", "/r/z", "/r/a.rs"]
    );
    assert_eq!(
        sorted(vec![
            entry("/r/b.rs", false),
            entry("/r/A.rs", false),
            entry("/r/C.rs", false)
        ]),
        ["/r/A.rs", "/r/b.rs", "/r/C.rs"]
    );
}

#[test]
fn hidden_and_unicode_names_sort_by_their_text() {
    assert_eq!(
        sorted(vec![
            entry("/r/яблоко", false),
            entry("/r/.env", false),
            entry("/r/Арбуз", false),
            entry("/r/main.rs", false),
        ]),
        ["/r/.env", "/r/main.rs", "/r/Арбуз", "/r/яблоко"]
    );
}

#[test]
fn sorting_nothing_or_one_entry_is_fine() {
    assert!(sorted(Vec::new()).is_empty());
    assert_eq!(sorted(vec![entry("/", true)]), ["/"]);
}
