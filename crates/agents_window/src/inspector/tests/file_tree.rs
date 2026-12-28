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
    let tab = inspector.tabs.iter().find(|tab| tab.path == file)?;
    match &tab.content {
        FileContent::Loaded { editor, .. } => Some(editor.clone()),
        FileContent::Loading
        | FileContent::Image(_)
        | FileContent::Video(_)
        | FileContent::Failed(_) => None,
    }
}

fn request_tree(inspector: &Entity<Inspector>, cx: &mut VisualTestContext) {
    inspector.update(cx, |inspector, cx| inspector.request_tree(cx));
    cx.run_until_parked();
    draw(cx);
}

fn tree_width(inspector: &Entity<Inspector>, cx: &mut VisualTestContext) -> gpui::Pixels {
    inspector.read_with(cx, |inspector, cx| inspector.tree_width(px(1400.), cx))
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
        inspector.check_deleted_files(window, cx);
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
        inspector.file_tree.ignored = HashSet::from_iter([path("ignored.log")]);
        inspector.file_tree.tree_rows = None;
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
            .filter_editor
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
        let context = inspector.read(cx).tree_key_context(window, cx);
        assert!(context.contains("InspectorTree"));
    });
    cx.simulate_keystrokes("f2");
    cx.run_until_parked();
    draw(cx);
    assert!(inspector.read_with(cx, |inspector, _| inspector.name_edit().is_some()));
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
            .filter_results
            .iter()
            .map(|result| result.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(found.first(), Some(&path("src/deep/widget.rs")));
    assert_bounds(cx, "inspector-tree-widget.rs");
    let marks = inspector.read_with(cx, |inspector, _| {
        inspector.file_tree.filter_results.iter().any(|result| {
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
