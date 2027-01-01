#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2586 lines")
)]
use std::cell::Cell;

use super::change_refresh::editing_agent;
use super::file_tree::{
    TREE_WIDTH, TREE_WIDTH_KEY, TREE_WIDTH_SAVE_DELAY, TreeEntry, TreeRow, sort_entries,
};
use super::*;
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    thread::{ChangesState, ComputedDiff, DiffState, FolderChangeSet, StartOptions},
};
use fs::FakeFs;
use gpui::{TestAppContext, VisualTestContext, px};
use serde_json::{Value, json};
use workspace::AppState;

pub(super) const ROOT: &str = "/code/app";

fn root() -> PathBuf {
    PathBuf::from(ROOT)
}

fn path(relative: &str) -> PathBuf {
    root().join(relative)
}

mod changed_files;
use changed_files::{changed, changed_file, computed_file, folder_changes};
mod change_file_menu;
mod change_stats;
mod changes_search_bar;
mod changes_view;
mod disk;
mod file_actions;
mod file_tree;
mod file_view;
mod media;
mod toolbar;
mod worktree_changes;
fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        AppState::test(cx);
        editor::init(cx);
    });
}

fn start_thread(cx: &mut TestAppContext) -> Entity<AgentThread> {
    start_thread_with(editing_agent(), cx)
}

fn start_thread_with(launcher: Arc<FakeLauncher>, cx: &mut TestAppContext) -> Entity<AgentThread> {
    cx.new(|cx| {
        AgentThread::start(
            StartOptions {
                harness: Harness::KiroCli,
                command: AgentCommand {
                    program: PathBuf::from("kiro-cli"),
                    arguments: vec!["acp".to_string()],
                    environment: Vec::new(),
                },
                directory: root(),
                model: None,
                effort: None,
                mode: None,
                client_version: "0.0.0".into(),
            },
            None,
            launcher,
            None,
            cx,
        )
    })
}

async fn project_fs(cx: &mut TestAppContext) -> Arc<FakeFs> {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        ROOT,
        json!({
            ".git": {"HEAD": "ref: refs/heads/main", "widget": ""},
            "b.txt": "b",
            "A.md": "a",
            "zeta": {},
            "Docs": {"guide.md": "guide"},
            "src": {
                "main.rs": "fn main() {}\n",
                "deep": {"widget.rs": "struct Widget;\n"},
            },
            "node_modules": {"widget": {"index.js": "module.exports = 1;\n"}},
            "target": {"widget.rs": ""},
        }),
    )
    .await;
    fs
}

fn open_inspector(
    fs: Arc<FakeFs>,
    language_registry: Option<Arc<LanguageRegistry>>,
    cx: &mut TestAppContext,
) -> (Entity<Inspector>, &mut VisualTestContext) {
    let thread = start_thread(cx);
    cx.add_window_view(|window, cx| {
        let mut inspector = Inspector::new(
            InspectorRegistration {
                directory: root(),
                thread,
                fs,
                language_registry,
            },
            window,
            cx,
        );
        inspector.file_tree.display.request(cx);
        inspector
    })
}

fn names(entries: &[TreeEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            let name = entry
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if entry.is_dir {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect()
}

fn filter_paths(inspector: &Inspector) -> Vec<PathBuf> {
    inspector
        .file_tree
        .filter
        .results
        .iter()
        .map(|found| found.path.clone())
        .collect()
}

fn listing(inspector: &Inspector, directory: &Path) -> Vec<String> {
    match inspector.file_tree.listings.listing(directory) {
        Some(Listing::Loaded(entries)) => names(&entries),
        Some(Listing::Loading) => vec!["<loading>".to_string()],
        Some(Listing::Failed(error)) => vec![format!("<failed: {error}>")],
        None => Vec::new(),
    }
}

fn tab_text(inspector: &Inspector, file: &Path, cx: &App) -> Option<String> {
    let tab = inspector.tabs.iter().find(|tab| tab.path() == file)?;
    match &tab.content {
        FileContent::Loaded { text_diff, .. } => Some(text_diff.buffer.read(cx).text()),
        FileContent::Loading => Some("<loading>".to_string()),
        FileContent::Failed(error) => Some(format!("<failed: {error}>")),
        FileContent::Image(_) => Some("<image>".to_string()),
        FileContent::Video(_) => Some("<video>".to_string()),
    }
}

fn tab_paths(inspector: &Inspector) -> Vec<PathBuf> {
    inspector
        .tabs
        .iter()
        .map(|tab| tab.path().to_path_buf())
        .collect()
}

#[gpui::test]
async fn the_tree_lists_folders_first_in_name_order(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    inspector.read_with(cx, |inspector, _| {
        assert_eq!(
            listing(inspector, &root()),
            [
                "Docs/",
                "node_modules/",
                "src/",
                "target/",
                "zeta/",
                "A.md",
                "b.txt"
            ]
        );
    });
}

#[gpui::test]
async fn expanding_a_folder_loads_its_children(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    inspector.update(cx, |inspector, cx| {
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let mut panel = super::disk_sync::panel_of!(inspector);
            inspector.disk_sync.sync_watch(&mut panel, cx);
        }
        cx.notify();
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        assert!(inspector.file_tree.listings.is_expanded(&path("src")));
        assert_eq!(listing(inspector, &path("src")), ["deep/", "main.rs"]);
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let mut panel = super::disk_sync::panel_of!(inspector);
            inspector.disk_sync.sync_watch(&mut panel, cx);
        }
        cx.notify();
        assert!(!inspector.file_tree.listings.is_expanded(&path("src")));
    });
}

#[gpui::test]
async fn the_filter_finds_nested_files_outside_skipped_folders(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    let filter_editor =
        inspector.read_with(cx, |inspector, _| inspector.file_tree.filter.editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("Widget", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.file_tree.filter.searching);
        assert_eq!(filter_paths(inspector), [path("src/deep/widget.rs")]);
    });

    filter_editor.update_in(cx, |editor, window, cx| editor.set_text("sdw", window, cx));
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(filter_paths(inspector), [path("src/deep/widget.rs")]);
    });

    filter_editor.update_in(cx, |editor, window, cx| editor.set_text("", window, cx));
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(filter_paths(inspector).is_empty());
    });
}

#[gpui::test]
async fn opening_a_file_shows_its_text_with_its_language(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let language_registry = Arc::new(LanguageRegistry::test(cx.executor()));
    language_registry.add(language::rust_lang());
    let (inspector, cx) = open_inspector(fs, Some(language_registry), cx);
    cx.run_until_parked();

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(inspector.active_file, Some(path("src/main.rs")));
        assert_eq!(
            tab_text(inspector, &path("src/main.rs"), cx).as_deref(),
            Some("fn main() {}\n")
        );
        let Some(FileContent::Loaded { text_diff, editor }) =
            inspector.tabs.first().map(|tab| &tab.content)
        else {
            panic!("the file did not load");
        };
        assert!(editor.read(cx).rhs_editor().read(cx).read_only(cx));
        assert_eq!(
            text_diff
                .buffer
                .read(cx)
                .language()
                .map(|language| language.name().to_string()),
            Some("Rust".to_string())
        );
    });
}

#[gpui::test]
async fn opening_an_open_file_shows_its_tab(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("A.md"), window, cx);
        inspector.open_file(path("b.txt"), window, cx);
        inspector.open_file(path("A.md"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(tab_paths(inspector), [path("A.md"), path("b.txt")]);
        assert_eq!(inspector.active_file, Some(path("A.md")));
    });
}

#[gpui::test]
async fn closing_tabs_shows_a_neighbor_then_the_changes(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("A.md"), window, cx);
        inspector.open_file(path("b.txt"), window, cx);
        inspector.open_file(path("src/main.rs"), window, cx);

        inspector.close_file(&path("src/main.rs"), window, cx);
        assert_eq!(inspector.active_file, Some(path("b.txt")));

        inspector.close_file(&path("A.md"), window, cx);
        assert_eq!(inspector.active_file, Some(path("b.txt")));
        assert_eq!(tab_paths(inspector), [path("b.txt")]);

        inspector.close_file(&path("b.txt"), window, cx);
        assert_eq!(inspector.active_file, None);
        assert!(inspector.tabs.is_empty());
    });
}

#[gpui::test]
async fn the_changes_tab_closes_like_a_file_and_the_last_tab_closes_the_panel(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    let closed = Rc::new(Cell::new(0));
    let _closes = cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&inspector, move |_, event: &InspectorEvent, _| {
            if matches!(event, InspectorEvent::Close) {
                closed.set(closed.get() + 1);
            }
        })
    });
    let click = |selector: &str, cx: &mut VisualTestContext| {
        draw(cx);
        let bounds = assert_bounds(cx, selector);
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        draw(cx);
    };

    click("inspector-close-changes", cx);
    assert_eq!(closed.get(), 1, "the only tab takes the panel with it");
    assert_bounds(cx, "inspector-changes-tab");

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("A.md"), window, cx);
        inspector.open_file(path("b.txt"), window, cx);
        inspector.show_changes(cx);
    });
    click("inspector-close-changes", cx);
    assert!(!has_bounds(cx, "inspector-changes-tab"));
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.active_file(), Some(path("A.md").as_path()));
    });
    assert_eq!(closed.get(), 1);

    inspector.update(cx, |inspector, cx| inspector.show_changes(cx));
    draw(cx);
    assert_bounds(cx, "inspector-changes-tab");

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("b.txt"), window, cx)
    });
    draw(cx);
    let changes_tab = assert_bounds(cx, "inspector-changes-tab");
    cx.simulate_mouse_move(changes_tab.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    click("inspector-close-changes", cx);
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.active_file(), Some(path("b.txt").as_path()));
    });
    click("inspector-close-tab-1", cx);
    assert_eq!(closed.get(), 1);
    click("inspector-close-tab-0", cx);
    assert_eq!(closed.get(), 2);
    assert_bounds(cx, "inspector-changes-tab");
}

#[gpui::test]
async fn changes_mark_files_and_refresh_what_is_shown(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = cx.add_window_view({
        let fs = fs.clone();
        let thread = thread.clone();
        |window, cx| {
            Inspector::new(
                InspectorRegistration {
                    directory: root(),
                    thread,
                    fs,
                    language_registry: None,
                },
                window,
                cx,
            )
        }
    });
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        assert!(inspector.changes.is_empty());
        inspector.open_file(path("src/main.rs"), window, cx);
        inspector.show_changes(cx);
    });
    cx.run_until_parked();

    // The agent writes the files before it reports the edit.
    let main_text = "fn main() {\n    run();\n}\n";
    let notes_text = "# Notes\n";
    fs.insert_file(path("src/main.rs"), main_text.as_bytes().to_vec())
        .await;
    fs.insert_file(path("notes.md"), notes_text.as_bytes().to_vec())
        .await;
    let changes = folder_changes(vec![
        computed_file("src/main.rs", Some("fn main() {}\n"), main_text),
        computed_file("notes.md", None, notes_text),
    ]);
    thread.update(cx, |thread, cx| thread.set_folder_changes(changes, cx));
    cx.run_until_parked();

    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(inspector.active_file, None);
        let changes = inspector
            .changes
            .iter()
            .map(|change| (change.diff.path.clone(), change.added, change.removed))
            .collect::<Vec<_>>();
        assert_eq!(
            changes,
            [(path("src/main.rs"), 3, 1), (path("notes.md"), 1, 0)]
        );
        assert_eq!(
            inspector.file_tree.status_of(&path("src/main.rs")),
            Some(Color::Modified)
        );
        assert_eq!(
            inspector.file_tree.status_of(&path("notes.md")),
            Some(Color::Created)
        );
        assert_eq!(inspector.file_tree.status_of(&path("b.txt")), None);
        assert!(listing(inspector, &root()).contains(&"notes.md".to_string()));
        assert_eq!(
            tab_text(inspector, &path("src/main.rs"), cx).as_deref(),
            Some("fn main() {\n    run();\n}\n")
        );
    });
    inspector.update(cx, |inspector, _| {
        let rows = inspector.file_tree.tree_rows(
            &inspector.changes.clone(),
            inspector.file_actions.edit().cloned().as_ref(),
        );
        inspector.changes = vec![
            changed_file("src/main.rs", Some("fn main() {}\n"), main_text),
            changed_file("notes.md", None, "# Notes\n"),
        ];
        inspector.sync_changes();
        assert!(Rc::ptr_eq(
            &rows,
            inspector
                .file_tree
                .display
                .cached_rows()
                .as_ref()
                .expect("cached tree")
        ));
        inspector.changes = vec![
            changed_file("src/main.rs", Some("fn main() {}\n"), "x\n"),
            changed_file("notes.md", None, "# Notes\n"),
        ];
        inspector.sync_changes();
        assert!(
            inspector.file_tree.display.cached_rows().is_none(),
            "the rows show the new counts"
        );
        inspector.file_tree.tree_rows(
            &inspector.changes.clone(),
            inspector.file_actions.edit().cloned().as_ref(),
        );
        inspector.changes = vec![
            changed_file("src/main.rs", None, "x\n"),
            changed_file("notes.md", None, "# Notes\n"),
        ];
        inspector.sync_changes();
        assert!(
            inspector.file_tree.display.cached_rows().is_none(),
            "same-path status change invalidates the tree"
        );
    });
}

#[gpui::test]
async fn thread_updates_do_not_diff_unchanged_files_again(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let main_text = "fn main() {\n    run();\n}\n";
    let notes_text = "# Notes\n";
    fs.insert_file(path("src/main.rs"), main_text.as_bytes().to_vec())
        .await;
    fs.insert_file(path("notes.md"), notes_text.as_bytes().to_vec())
        .await;
    let launcher = editing_agent();
    let thread = start_thread_with(launcher.clone(), cx);
    let changes = folder_changes(vec![
        computed_file("src/main.rs", Some("fn main() {}\n"), main_text),
        computed_file("notes.md", None, notes_text),
    ]);
    thread.update(cx, |thread, cx| {
        thread.send("edit".to_string(), cx);
        thread.set_folder_changes(changes, cx);
    });
    cx.run_until_parked();
    let (inspector, cx) = cx.add_window_view({
        let thread = thread.clone();
        |window, cx| {
            Inspector::new(
                InspectorRegistration {
                    directory: root(),
                    thread,
                    fs,
                    language_registry: None,
                },
                window,
                cx,
            )
        }
    });
    let revision = thread.read_with(cx, |thread, _| thread.changes_revision());
    let reads = inspector.read_with(cx, |inspector, _| inspector.changes_reads);

    // Counts no diff could produce show whether a later update diffed the files again.
    inspector.update(cx, |inspector, _| {
        assert_eq!(inspector.changes.len(), 2);
        for change in &mut inspector.changes {
            change.added = 1000;
            change.removed = 2000;
        }
    });
    thread.update(cx, |_, cx| cx.notify());
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "streamed"}}),
    );
    cx.run_until_parked();
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.changes_revision()),
        revision
    );

    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.changes_reads, reads);
        let counts = inspector
            .changes
            .iter()
            .map(|change| (change.added, change.removed))
            .collect::<Vec<_>>();
        assert_eq!(counts, [(1000, 2000), (1000, 2000)]);
        assert_eq!(
            crate::inspector::file_tree::total_line_counts(&inspector.changes),
            Some((2000, 4000))
        );
    });
}

#[gpui::test]
async fn thread_updates_share_the_threads_diffs_instead_of_copying_them(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let main_text = "fn main() {\n    run();\n}\n";
    let notes_text = "# Notes\n";
    fs.insert_file(path("src/main.rs"), main_text.as_bytes().to_vec())
        .await;
    fs.insert_file(path("notes.md"), notes_text.as_bytes().to_vec())
        .await;
    let thread = start_thread(cx);
    let (inspector, cx) = cx.add_window_view({
        let thread = thread.clone();
        |window, cx| {
            Inspector::new(
                InspectorRegistration {
                    directory: root(),
                    thread,
                    fs,
                    language_registry: None,
                },
                window,
                cx,
            )
        }
    });
    let changes = folder_changes(vec![
        computed_file("src/main.rs", Some("fn main() {}\n"), main_text),
        computed_file("notes.md", None, notes_text),
    ]);
    thread.update(cx, |thread, cx| thread.set_folder_changes(changes, cx));
    cx.run_until_parked();
    // Every streamed chunk notifies, so copying each changed file's texts per update would cost
    // as much as the files are long.
    thread.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();

    let thread_diffs = thread.read_with(cx, |thread, _| {
        thread
            .changed_diffs()
            .iter()
            .map(|computed| computed.file.clone())
            .collect::<Vec<_>>()
    });
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.changes.len(), thread_diffs.len());
        for (change, thread_diff) in inspector.changes.iter().zip(&thread_diffs) {
            assert!(Arc::ptr_eq(&change.diff, thread_diff));
        }
    });
}

fn set_inspector_changes(
    inspector: &Entity<Inspector>,
    changes: Vec<ChangedFile>,
    cx: &mut VisualTestContext,
) {
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.changes = changes.clone();
        inspector.sync_changes();
        let view = inspector.changes_view.clone();
        let deleted = inspector.file_tree.deleted.snapshot();
        view.update(cx, |view, cx| {
            view.set_changes(&changes, &deleted, window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();
}

fn set_changes_view(
    inspector: &Entity<Inspector>,
    changes: Vec<ChangedFile>,
    cx: &mut VisualTestContext,
) {
    inspector.update_in(cx, |inspector, window, cx| {
        let view = inspector.changes_view.clone();
        let deleted = inspector.file_tree.deleted.snapshot();
        view.update(cx, |view, cx| {
            view.set_changes(&changes, &deleted, window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();
}

fn scroll_y(editor: &Entity<SplittableEditor>, cx: &mut VisualTestContext) -> f64 {
    editor.update(cx, |editor, cx| {
        let rhs = editor.rhs_editor().clone();
        rhs.update(cx, |rhs, cx| rhs.scroll_position(cx).y)
    })
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn the_review_panel_has_no_divider_lines(cx: &mut TestAppContext) {
    use theme::ActiveTheme as _;

    init(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1600.), px(760.)));
    let border = gpui::red();
    cx.update(|_, cx| {
        let mut theme = cx.theme().as_ref().clone();
        theme.appearance = theme::Appearance::Light;
        theme.styles.colors.border = border;
        theme::GlobalTheme::update_theme(cx, Arc::new(theme));
    });
    cx.run_until_parked();
    draw(cx);
    let quads = cx.update(|window, _| window.painted_quads());
    let dividers = quads
        .iter()
        .filter(|quad| quad.border_color == border)
        .map(|quad| quad.border_widths)
        .collect::<Vec<_>>();
    assert!(
        dividers.is_empty(),
        "the review panel has no divider lines: {dividers:?}"
    );
}

#[gpui::test]
async fn find_file_button_focuses_filter_without_terminal_button(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1180.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    assert!(
        cx.debug_bounds("ICON-Terminal").is_none(),
        "terminal button should be removed from the inspector"
    );
    let find_file = cx
        .debug_bounds("ICON-Plus")
        .expect("find file button bounds");
    cx.simulate_click(find_file.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    cx.update(|window, cx| {
        assert!(
            inspector
                .read(cx)
                .file_tree
                .filter
                .editor
                .focus_handle(cx)
                .is_focused(window)
        );
    });
}

fn bounds_for(cx: &mut VisualTestContext, selector: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds_with_prefix(selector)
        .into_iter()
        .find(|(name, _)| name.as_str() == selector)
        .map(|(_, bounds)| bounds)
}

fn has_bounds(cx: &mut VisualTestContext, selector: &str) -> bool {
    bounds_for(cx, selector).is_some()
}

fn assert_bounds(cx: &mut VisualTestContext, selector: &str) -> gpui::Bounds<gpui::Pixels> {
    assert!(
        has_bounds(cx, selector),
        "expected rendered bounds for selector {selector}"
    );
    bounds_for(cx, selector).unwrap_or_default()
}

fn scroll_wheel(
    cx: &mut VisualTestContext,
    position: gpui::Point<gpui::Pixels>,
    delta_x: f32,
    delta_y: f32,
) {
    cx.simulate_event(gpui::ScrollWheelEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(delta_x), px(delta_y))),
        modifiers: gpui::Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    cx.run_until_parked();
}

fn open_inspector_with_thread(
    fs: Arc<FakeFs>,
    thread: Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> (Entity<Inspector>, &mut VisualTestContext) {
    cx.add_window_view(move |window, cx| {
        let mut inspector = Inspector::new(
            InspectorRegistration {
                directory: root(),
                thread,
                fs,
                language_registry: None,
            },
            window,
            cx,
        );
        inspector.file_tree.display.request(cx);
        inspector
    })
}

#[gpui::test]
async fn changes_panel_is_wide_readable_and_scrolls_long_diffs(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let long_line = format!("let value = {};", "x".repeat(300));
    let mut main_text = String::from("fn main() {\n");
    for index in 0..120 {
        if index == 5 {
            main_text.push_str(&format!("    {long_line}\n"));
        } else {
            main_text.push_str(&format!("    let line_{index} = {index};\n"));
        }
    }
    main_text.push_str("}\n");
    set_inspector_changes(
        &inspector,
        vec![
            changed_file("src/main.rs", Some("fn main() {}\n"), &main_text),
            changed_file("notes.md", None, "# Notes\n\nBody\n"),
        ],
        cx,
    );
    draw(cx);
    let inspector_bounds = assert_bounds(cx, "agents-inspector");
    assert!(inspector_bounds.size.width.as_f32() >= 560.);
    assert_bounds(cx, "inspector-changes-header");
    assert_bounds(cx, "inspector-changes");
    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let before = scroll_y(&editor, cx);
    let position = assert_bounds(cx, "inspector-changes").center();
    scroll_wheel(cx, position, 0., -180.);
    draw(cx);
    assert_ne!(scroll_y(&editor, cx), before, "the diff scrolls");
}

#[gpui::test]
async fn changes_and_tree_scroll_handles_move_and_stay_bounded(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    for index in 0..80 {
        fs.insert_file(
            path(&format!("extra-{index:03}.txt")),
            format!("file {index}").into_bytes(),
        )
        .await;
    }
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(600.)));
    cx.run_until_parked();
    let changes = (0..24)
        .map(|index| {
            let mut text = String::new();
            for line in 0..30 {
                text.push_str(&format!("line {line} of file {index}\n"));
            }
            changed_file(&format!("src/file_{index}.rs"), None, &text)
        })
        .collect::<Vec<_>>();
    set_inspector_changes(&inspector, changes, cx);
    draw(cx);

    let viewport = cx.update(|window, _| window.viewport_size());
    let inspector_bounds = assert_bounds(cx, "agents-inspector");
    assert!(inspector_bounds.right() <= viewport.width);
    let changes_bounds = assert_bounds(cx, "inspector-changes");
    let tree_bounds = assert_bounds(cx, "inspector-tree");
    assert!(changes_bounds.size.height < viewport.height);
    assert!(tree_bounds.size.height < viewport.height);
    assert_bounds(cx, "inspector-tree-row");

    let editor = inspector.read_with(cx, |inspector, cx| {
        inspector.changes_view.read(cx).editor().clone()
    });
    let before_changes = scroll_y(&editor, cx);
    scroll_wheel(cx, changes_bounds.center(), 0., -300.);
    draw(cx);
    assert_ne!(scroll_y(&editor, cx), before_changes);

    let before_tree = inspector.read_with(cx, |inspector, _| {
        inspector
            .file_tree
            .display
            .scroll_handle()
            .0
            .borrow()
            .base_handle
            .offset()
            .y
    });
    scroll_wheel(cx, tree_bounds.center(), 0., -300.);
    let after_tree = inspector.read_with(cx, |inspector, _| {
        inspector
            .file_tree
            .display
            .scroll_handle()
            .0
            .borrow()
            .base_handle
            .offset()
            .y
    });
    assert!(after_tree < before_tree);

    cx.simulate_resize(gpui::size(px(800.), px(600.)));
    cx.run_until_parked();
    draw(cx);
    let narrow_inspector = assert_bounds(cx, "agents-inspector");
    assert!(narrow_inspector.size.width.as_f32() <= 380.);
    assert_bounds(cx, "inspector-tree");
    assert_bounds(cx, "inspector-changes");
}

#[gpui::test]
async fn empty_and_pending_changes_and_file_tabs_render_bounded(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    let inspector_bounds = assert_bounds(cx, "agents-inspector");
    assert!(inspector_bounds.size.width.as_f32() >= 560.);
    assert_bounds(cx, "inspector-changes-empty");
    assert_bounds(cx, "inspector-filter");

    let too_large = ComputedDiff::deferred(FileDiff {
        path: path("huge.bin"),
        old_text: Some("a".repeat(crate::thread::MAX_DIFF_BYTES + 1)),
        new_text: String::new(),
    });
    assert_eq!(too_large.state, DiffState::TooLarge);
    let pending = ComputedDiff::deferred(FileDiff {
        path: path("pending.bin"),
        old_text: Some("a".repeat(80 * 1024)),
        new_text: "b".repeat(80 * 1024),
    });
    assert_eq!(pending.state, DiffState::Pending);
    let files = vec![
        ChangedFile {
            diff: too_large.file,
            lines: too_large.lines,
            added: too_large.added,
            removed: too_large.removed,
            version: 1,
            state: too_large.state,
            renamed_from: too_large.renamed_from,
        },
        ChangedFile {
            diff: pending.file,
            lines: pending.lines,
            added: pending.added,
            removed: pending.removed,
            version: 1,
            state: pending.state,
            renamed_from: pending.renamed_from,
        },
    ];
    inspector.update(cx, |inspector, cx| {
        inspector.changes = files.clone();
        inspector.sync_changes();
        assert_eq!(
            crate::inspector::file_tree::total_line_counts(&inspector.changes),
            None
        );
        cx.notify();
    });
    set_changes_view(&inspector, files, cx);
    draw(cx);
    assert_bounds(cx, "inspector-changes");

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-file-header");
    let body = assert_bounds(cx, "inspector-file-body");
    assert!(body.size.height.as_f32() > 200.);
    assert!(body.size.width.as_f32() > 300.);
    assert!(body.right() <= inspector_bounds.right());

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.close_file(&path("src/main.rs"), window, cx);
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-changes");
}

#[gpui::test]
async fn filtering_with_no_matches_leaves_results_empty(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    let filter_editor =
        inspector.read_with(cx, |inspector, _| inspector.file_tree.filter.editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("zzzz-no-such-file", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.file_tree.filter.searching);
        assert!(filter_paths(inspector).is_empty());
    });
}

#[gpui::test]
async fn filter_ignores_skipped_directories(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    let filter_editor =
        inspector.read_with(cx, |inspector, _| inspector.file_tree.filter.editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("index.js", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(filter_paths(inspector).is_empty());
    });
}

#[gpui::test]
async fn filter_results_are_bounded_and_deduplicated_across_queries(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    let filter_editor =
        inspector.read_with(cx, |inspector, _| inspector.file_tree.filter.editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("widget", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(filter_paths(inspector), [path("src/deep/widget.rs")]);
    });
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("guide", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(filter_paths(inspector), [path("Docs/guide.md")]);
    });
}

#[gpui::test]
async fn opening_a_folder_as_a_file_reports_that_it_is_a_folder(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("Docs"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(
            tab_text(inspector, &path("Docs"), cx).as_deref(),
            Some("<failed: This is a folder.>")
        );
    });
}

#[gpui::test]
async fn opening_an_oversized_file_reports_its_size(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(path("big.txt"), vec![b'a'; 2 * 1024 * 1024 + 1])
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("big.txt"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, cx| {
        let text = tab_text(inspector, &path("big.txt"), cx).unwrap_or_default();
        assert!(
            text.starts_with("<failed: This file is too large"),
            "{text}"
        );
    });
}

#[gpui::test]
async fn opening_a_file_with_invalid_utf8_reports_binary(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(path("broken.bin"), vec![0xff, 0xfe, 0xfd])
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("broken.bin"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(
            tab_text(inspector, &path("broken.bin"), cx).as_deref(),
            Some("<failed: This is a binary file.>")
        );
    });
}

#[gpui::test]
async fn closing_an_inactive_tab_keeps_the_active_one(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("A.md"), window, cx);
        inspector.open_file(path("b.txt"), window, cx);
        inspector.close_file(&path("A.md"), window, cx);
    });
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.active_file, Some(path("b.txt")));
        assert_eq!(tab_paths(inspector), [path("b.txt")]);
    });
}

#[gpui::test]
async fn closing_a_missing_tab_changes_nothing(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("A.md"), window, cx);
        inspector.close_file(&path("missing.txt"), window, cx);
        inspector.show_changes(cx);
    });
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(tab_paths(inspector), [path("A.md")]);
        assert_eq!(inspector.active_file, None);
    });
}

#[gpui::test]
async fn show_changes_switches_back_from_a_file_tab(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("A.md"), window, cx);
        inspector.show_changes(cx);
    });
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.active_file(), None);
        assert_eq!(inspector.tabs.len(), 1);
    });
}

#[gpui::test]
async fn exiting_folder_expansion_keeps_loaded_listing(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let mut panel = super::disk_sync::panel_of!(inspector);
            inspector.disk_sync.sync_watch(&mut panel, cx);
        }
        cx.notify();
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let mut panel = super::disk_sync::panel_of!(inspector);
            inspector.disk_sync.sync_watch(&mut panel, cx);
        }
        cx.notify();
        assert!(!inspector.file_tree.listings.is_expanded(&path("src")));
        if let Some(to_load) = crate::inspector::file_tree::selection::toggle_directory(
            &mut crate::inspector::file_tree::selection::SelectionParts {
                selection: &mut inspector.file_tree.selection,
                listings: &mut inspector.file_tree.listings,
                display: &mut inspector.file_tree.display,
            },
            &path("src"),
        ) {
            for directory in to_load {
                inspector
                    .file_tree
                    .listings
                    .load(inspector.disk_sync.fs.clone(), directory, cx);
            }
        }
        {
            let mut panel = super::disk_sync::panel_of!(inspector);
            inspector.disk_sync.sync_watch(&mut panel, cx);
        }
        cx.notify();
        assert!(inspector.file_tree.listings.is_expanded(&path("src")));
        assert_eq!(listing(inspector, &path("src")), ["deep/", "main.rs"]);
    });
}

#[gpui::test]
async fn changes_status_colors_created_and_modified_tabs(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread, cx);
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![
            changed("/code/app/new.rs", None, 2, 0),
            changed("/code/app/mod.rs", Some("x"), 1, 1),
        ];
        inspector.sync_changes();
        cx.notify();
    });
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(
            inspector.file_tree.status_of(Path::new("/code/app/new.rs")),
            Some(Color::Created)
        );
        assert_eq!(
            inspector.file_tree.status_of(Path::new("/code/app/mod.rs")),
            Some(Color::Modified)
        );
        assert_eq!(
            inspector
                .file_tree
                .status_of(Path::new("/code/app/none.rs")),
            None
        );
        assert_eq!(
            crate::inspector::file_tree::total_line_counts(&inspector.changes),
            Some((3, 1))
        );
    });
}

#[gpui::test]
async fn files_are_opened_shown_and_closed_with_clicks(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let change = changed_file("b.txt", Some("old\n"), "new\n");
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![change.clone()];
        inspector.sync_changes();
        cx.notify();
    });
    set_changes_view(&inspector, vec![change], cx);
    let click = |cx: &mut VisualTestContext, selector: &str| {
        draw(cx);
        let bounds = assert_bounds(cx, selector);
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        draw(cx);
    };
    let shown = |cx: &mut VisualTestContext| {
        inspector.read_with(cx, |inspector, _| {
            (tab_paths(inspector), inspector.active_file.clone())
        })
    };

    let name = assert_bounds(cx, "file-head-file-name");
    cx.simulate_click(
        name.left_center() + gpui::point(px(4.), px(0.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(shown(cx), (vec![path("b.txt")], Some(path("b.txt"))));

    click(cx, "inspector-tree-src");
    click(cx, "inspector-tree-main.rs");
    let both = vec![path("b.txt"), path("src/main.rs")];
    assert_eq!(shown(cx), (both.clone(), Some(path("src/main.rs"))));
    click(cx, "inspector-copy-path");
    let copied = cx
        .update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text());
    assert_eq!(
        copied,
        Some(path("src/main.rs").to_string_lossy().into_owned())
    );
    click(cx, "inspector-tree-src");
    assert!(!has_bounds(cx, "inspector-tree-main.rs"));

    click(cx, "inspector-changes-tab");
    assert_eq!(shown(cx), (both.clone(), None));
    click(cx, "inspector-file-tab-0");
    assert_eq!(shown(cx), (both, Some(path("b.txt"))));
    click(cx, "inspector-close-tab-0");
    assert_eq!(
        shown(cx),
        (vec![path("src/main.rs")], Some(path("src/main.rs")))
    );

    click(cx, "inspector-find-file");
    cx.simulate_input("widget");
    cx.run_until_parked();
    click(cx, "inspector-tree-widget.rs");
    assert_eq!(shown(cx).1, Some(path("src/deep/widget.rs")));
}

#[gpui::test]
async fn a_folder_that_takes_long_to_read_says_so_and_a_quick_one_does_not(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1600.), px(900.)));
    cx.run_until_parked();
    let read_again = |cx: &mut VisualTestContext| {
        inspector.update(cx, |inspector, cx| {
            inspector
                .file_tree
                .listings
                .insert_folder(root(), Listing::Loading);
            inspector.file_tree.display.invalidate_rows();
            cx.notify();
        });
        cx.run_until_parked();
    };
    read_again(cx);
    assert_eq!(
        cx.debug_bounds("inspector-tree-loading"),
        None,
        "nothing says that it loads until that takes a while"
    );
    cx.executor().advance_clock(ui::LOADING_SHOW_DELAY);
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-tree-loading").is_some());

    inspector.update(cx, |inspector, cx| {
        inspector
            .file_tree
            .listings
            .insert_folder(root(), Listing::Loaded(Vec::new()));
        inspector.file_tree.display.invalidate_rows();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("inspector-tree-loading"), None);
}

#[gpui::test]
async fn a_folder_the_agent_creates_appears_in_the_tree(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = cx.add_window_view({
        let fs = fs.clone();
        let thread = thread.clone();
        |window, cx| {
            Inspector::new(
                InspectorRegistration {
                    directory: root(),
                    thread,
                    fs,
                    language_registry: None,
                },
                window,
                cx,
            )
        }
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        inspector
            .file_tree
            .listings
            .load(inspector.disk_sync.fs.clone(), path("src"), cx)
    });
    cx.run_until_parked();

    fs.create_dir(&path("src/newmod"))
        .await
        .expect("the new folder");
    fs.insert_file(path("src/newmod/foo.rs"), b"fn foo() {}\n".to_vec())
        .await;
    let changes = folder_changes(vec![computed_file(
        "src/newmod/foo.rs",
        None,
        "fn foo() {}\n",
    )]);
    thread.update(cx, |thread, cx| thread.set_folder_changes(changes, cx));
    cx.run_until_parked();

    inspector.read_with(cx, |inspector, _| {
        assert_eq!(
            listing(inspector, &path("src")),
            ["deep/", "newmod/", "main.rs"]
        );
    });
}

fn click_at(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let bounds = assert_bounds(cx, selector);
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

fn right_click_at(cx: &mut VisualTestContext, selector: &str) {
    draw(cx);
    let position = assert_bounds(cx, selector).center();
    cx.simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.simulate_mouse_up(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    draw(cx);
}

fn clipboard_text(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text())
}

mod reopened_files;
