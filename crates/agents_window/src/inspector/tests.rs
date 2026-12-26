use std::cell::Cell;

use super::*;
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    thread::{ComputedDiff, DiffState, StartOptions},
};
use fs::FakeFs;
use gpui::{TestAppContext, VisualTestContext, px};
use serde_json::{Value, json};
use workspace::AppState;

const ROOT: &str = "/code/app";

fn root() -> PathBuf {
    PathBuf::from(ROOT)
}

fn path(relative: &str) -> PathBuf {
    root().join(relative)
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        AppState::test(cx);
        editor::init(cx);
    });
}

/// An agent that edits `src/main.rs` and creates `notes.md` on every prompt.
fn editing_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call", "toolCallId": "edit-1",
                            "title": "Edit main.rs", "kind": "edit", "status": "in_progress"}),
                    );
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call_update", "toolCallId": "edit-1",
                        "status": "completed", "content": [
                            {"type": "diff", "path": format!("{ROOT}/src/main.rs"),
                                "oldText": "fn main() {}\n",
                                "newText": "fn main() {\n    run();\n}\n"},
                            {"type": "diff", "path": format!("{ROOT}/notes.md"),
                                "oldText": null, "newText": "# Notes\n"},
                        ]}),
                    );
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
                _ => {}
            }
        },
    ))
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
        Inspector::new(root(), thread, fs, language_registry, window, cx)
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

fn listing(inspector: &Inspector, directory: &Path) -> Vec<String> {
    match inspector.listings.get(directory) {
        Some(Listing::Loaded(entries)) => names(entries),
        Some(Listing::Loading) => vec!["<loading>".to_string()],
        Some(Listing::Failed(error)) => vec![format!("<failed: {error}>")],
        None => Vec::new(),
    }
}

fn tab_text(inspector: &Inspector, file: &Path, cx: &App) -> Option<String> {
    let tab = inspector.tabs.iter().find(|tab| tab.path == file)?;
    match &tab.content {
        FileContent::Loaded { editor, .. } => Some(editor.read(cx).text(cx)),
        FileContent::Loading => Some("<loading>".to_string()),
        FileContent::Failed(error) => Some(format!("<failed: {error}>")),
        FileContent::Image(_) => Some("<image>".to_string()),
        FileContent::Video(_) => Some("<video>".to_string()),
    }
}

fn tab_paths(inspector: &Inspector) -> Vec<PathBuf> {
    inspector.tabs.iter().map(|tab| tab.path.clone()).collect()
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
        assert!(!inspector.listings.contains_key(&path("src")));
        inspector.toggle_directory(path("src"), cx);
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        assert!(inspector.expanded.contains(&path("src")));
        assert_eq!(listing(inspector, &path("src")), ["deep/", "main.rs"]);
        inspector.toggle_directory(path("src"), cx);
        assert!(!inspector.expanded.contains(&path("src")));
    });
}

#[gpui::test]
async fn the_filter_finds_nested_files_outside_skipped_folders(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    let filter_editor = inspector.read_with(cx, |inspector, _| inspector.filter_editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("Widget", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.filter_searching);
        assert_eq!(inspector.filter_results, [path("src/deep/widget.rs")]);
    });

    filter_editor.update_in(cx, |editor, window, cx| editor.set_text("sdw", window, cx));
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.filter_results, [path("src/deep/widget.rs")]);
    });

    filter_editor.update_in(cx, |editor, window, cx| editor.set_text("", window, cx));
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(inspector.filter_results.is_empty());
    });
}

#[test]
fn matches_in_file_names_rank_above_matches_in_folders() {
    assert_eq!(match_score("src/deep/widget.rs", "widget"), Some(0));
    assert_eq!(match_score("widget/index.js", "widget"), Some(1));
    assert_eq!(match_score("src/deep/widget.rs", "sdw"), Some(2));
    assert_eq!(match_score("src/deep/widget.rs", "src deep"), Some(2));
    assert_eq!(match_score("src/deep/widget.rs", "zz"), None);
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
        let Some(FileContent::Loaded { buffer, editor }) =
            inspector.tabs.first().map(|tab| &tab.content)
        else {
            panic!("the file did not load");
        };
        assert!(editor.read(cx).read_only(cx));
        assert_eq!(
            buffer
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
async fn binary_and_missing_files_say_why_they_are_not_shown(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(path("data.bin"), vec![0x89, b'P', b'N', b'G', 0, 1, 2])
        .await;
    fs.insert_file(path("logo.png"), vec![0x89, b'P', b'N', b'G', 0, 1, 2])
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("data.bin"), window, cx);
        inspector.open_file(path("logo.png"), window, cx);
        inspector.open_file(path("gone.rs"), window, cx);
        inspector.open_file(path("gone.mp4"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(
            tab_text(inspector, &path("data.bin"), cx).as_deref(),
            Some("<failed: This is a binary file.>")
        );
        assert_eq!(
            tab_text(inspector, &path("logo.png"), cx).as_deref(),
            Some("<image>")
        );
        assert_eq!(
            tab_text(inspector, &path("gone.mp4"), cx).as_deref(),
            Some("<failed: The file no longer exists.>")
        );
        assert_eq!(
            tab_text(inspector, &path("gone.rs"), cx).as_deref(),
            Some("<failed: The file no longer exists.>")
        );
    });
}

#[gpui::test]
async fn changes_mark_files_and_refresh_what_is_shown(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = cx.add_window_view({
        let fs = fs.clone();
        let thread = thread.clone();
        |window, cx| Inspector::new(root(), thread, fs, None, window, cx)
    });
    cx.run_until_parked();
    inspector.update_in(cx, |inspector, window, cx| {
        assert!(inspector.changes.is_empty());
        inspector.open_file(path("src/main.rs"), window, cx);
        inspector.show_changes(cx);
    });
    cx.run_until_parked();

    // The agent writes the files before it reports the edit.
    fs.insert_file(
        path("src/main.rs"),
        b"fn main() {\n    run();\n}\n".to_vec(),
    )
    .await;
    fs.insert_file(path("notes.md"), b"# Notes\n".to_vec())
        .await;
    thread.update(cx, |thread, cx| thread.send("edit".to_string(), cx));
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
            inspector.change_status(&path("src/main.rs")),
            Some(Color::Modified)
        );
        assert_eq!(
            inspector.change_status(&path("notes.md")),
            Some(Color::Created)
        );
        assert_eq!(inspector.change_status(&path("b.txt")), None);
        assert!(inspector.contains_changes(&path("src")));
        assert!(!inspector.contains_changes(&path("Docs")));
        assert!(listing(inspector, &root()).contains(&"notes.md".to_string()));
        assert_eq!(
            tab_text(inspector, &path("src/main.rs"), cx).as_deref(),
            Some("fn main() {\n    run();\n}\n")
        );
    });
}

#[gpui::test]
async fn thread_updates_do_not_diff_unchanged_files_again(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = cx.add_window_view({
        let thread = thread.clone();
        |window, cx| Inspector::new(root(), thread, fs, None, window, cx)
    });
    thread.update(cx, |thread, cx| thread.send("edit".to_string(), cx));
    cx.run_until_parked();

    // Counts no diff could produce show whether a later update diffed the files again.
    inspector.update(cx, |inspector, _| {
        assert_eq!(inspector.changes.len(), 2);
        for change in &mut inspector.changes {
            change.added = 1000;
            change.removed = 2000;
        }
    });
    thread.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();

    inspector.read_with(cx, |inspector, _| {
        let counts = inspector
            .changes
            .iter()
            .map(|change| (change.added, change.removed))
            .collect::<Vec<_>>();
        assert_eq!(counts, [(1000, 2000), (1000, 2000)]);
        assert_eq!(inspector.total_line_counts(), Some((2000, 4000)));
    });
}

#[gpui::test]
async fn thread_updates_share_the_threads_diffs_instead_of_copying_them(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = cx.add_window_view({
        let thread = thread.clone();
        |window, cx| Inspector::new(root(), thread, fs, None, window, cx)
    });
    thread.update(cx, |thread, cx| thread.send("edit".to_string(), cx));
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

fn changed(path: &str, old_text: Option<&str>, added: usize, removed: usize) -> ChangedFile {
    let diff = FileDiff {
        path: PathBuf::from(path),
        old_text: old_text.map(ToOwned::to_owned),
        new_text: String::new(),
    };
    ChangedFile {
        renamed_from: None,
        lines: diff.lines().into(),
        diff: Arc::new(diff),
        added,
        removed,
        writes: 1,
        state: DiffState::Ready,
    }
}

#[test]
fn created_and_modified_files_are_told_apart() {
    let changes = [
        changed("/code/app/new.rs", None, 3, 0),
        changed("/code/app/old.rs", Some("x"), 1, 1),
    ];
    assert_eq!(
        change_status(&changes, Path::new("/code/app/new.rs")),
        Some(Color::Created)
    );
    assert_eq!(
        change_status(&changes, Path::new("/code/app/old.rs")),
        Some(Color::Modified)
    );
    assert_eq!(
        change_status(&changes, Path::new("/code/app/other.rs")),
        None
    );
    assert_eq!(change_status(&[], Path::new("/code/app/new.rs")), None);
}

#[test]
fn an_emptied_file_still_counts_as_modified() {
    let changes = [changed("/a.rs", Some(""), 0, 0)];
    assert_eq!(
        change_status(&changes, Path::new("/a.rs")),
        Some(Color::Modified)
    );
}

#[test]
fn folders_holding_changes_are_marked() {
    let changes = [changed("/code/app/src/deep/x.rs", None, 1, 0)];
    assert!(contains_changes(&changes, Path::new("/code/app")));
    assert!(contains_changes(&changes, Path::new("/code/app/src/deep")));
    assert!(contains_changes(
        &changes,
        Path::new("/code/app/src/deep/x.rs")
    ));
    assert!(!contains_changes(&changes, Path::new("/code/app/tests")));
    assert!(
        !contains_changes(&changes, Path::new("/code/app/sr")),
        "whole folder names only"
    );
    assert!(!contains_changes(&[], Path::new("/")));
}

#[test]
fn total_counts_add_every_change() {
    assert_eq!(total_line_counts(&[]), Some((0, 0)));
    assert_eq!(
        total_line_counts(&[changed("/a", None, 3, 0), changed("/b", Some("x"), 2, 5)]),
        Some((5, 5))
    );
}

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
fn folders_come_before_files() {
    assert_eq!(
        sorted(vec![
            entry("/r/a.rs", false),
            entry("/r/z", true),
            entry("/r/b", true)
        ]),
        ["/r/b", "/r/z", "/r/a.rs"]
    );
}

#[test]
fn names_sort_without_regard_to_case() {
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

#[test]
fn an_empty_query_matches_every_name() {
    assert_eq!(match_score("src/a.rs", ""), Some(0));
}

#[test]
fn matching_ignores_the_paths_case_but_not_the_queries() {
    assert_eq!(match_score("Src/Widget.RS", "widget"), Some(0));
    assert_eq!(
        match_score("src/widget.rs", "Widget"),
        None,
        "the caller lowercases the query"
    );
}

#[test]
fn letters_in_order_match_across_folders() {
    assert_eq!(match_score("crates/ui/src/button.rs", "cubt"), Some(2));
    assert_eq!(match_score("crates/ui/src/button.rs", "tbuc"), None);
}

#[test]
fn a_match_in_a_folder_name_ranks_below_one_in_the_file_name() {
    assert_eq!(match_score("tests/fixtures/data.json", "fixtures"), Some(1));
    assert_eq!(
        match_score("tests/fixtures/fixtures.json", "fixtures"),
        Some(0)
    );
}

#[test]
fn unicode_paths_match() {
    assert_eq!(match_score("доки/Заметки.md", "заметки"), Some(0));
    assert_eq!(match_score("доки/Заметки.md", "дз"), Some(2));
}

#[test]
fn whitespace_in_a_query_is_skipped_only_for_letters_in_order() {
    assert_eq!(match_score("a b/c.rs", "a b"), Some(1));
    assert_eq!(match_score("ab/c.rs", "a b"), Some(2));
    assert_eq!(match_score("x.rs", "   "), Some(2));
}

#[test]
fn a_query_longer_than_the_path_does_not_match() {
    assert_eq!(match_score("a.rs", "a.rs.bak"), None);
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn the_panels_dividers_use_the_border_that_shows_on_light_themes(cx: &mut TestAppContext) {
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
        dividers
            .iter()
            .any(|widths| widths.bottom.as_f32() > 0. && widths.top.as_f32() == 0.),
        "under the tabs and the header: {dividers:?}"
    );
    assert!(
        dividers
            .iter()
            .any(|widths| widths.left.as_f32() > 0. && widths.right.as_f32() == 0.),
        "beside the tree: {dividers:?}"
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
                .filter_editor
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

fn changed_file(relative: &str, old_text: Option<&str>, new_text: &str) -> ChangedFile {
    let computed = ComputedDiff::new(FileDiff {
        path: path(relative),
        old_text: old_text.map(str::to_string),
        new_text: new_text.to_string(),
    });
    ChangedFile {
        renamed_from: None,
        diff: computed.file,
        lines: computed.lines,
        added: computed.added,
        removed: computed.removed,
        writes: 1,
        state: computed.state,
    }
}

fn open_inspector_with_thread(
    fs: Arc<FakeFs>,
    thread: Entity<AgentThread>,
    cx: &mut TestAppContext,
) -> (Entity<Inspector>, &mut VisualTestContext) {
    cx.add_window_view(move |window, cx| Inspector::new(root(), thread, fs, None, window, cx))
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
    for index in 0..60 {
        if index == 5 {
            main_text.push_str(&format!("    {long_line}\n"));
        } else {
            main_text.push_str(&format!("    let line_{index} = {index};\n"));
        }
    }
    main_text.push_str("}\n");
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![
            changed_file("src/main.rs", Some("fn main() {}\n"), &main_text),
            changed_file("notes.md", None, "# Notes\n\nBody\n"),
        ];
        inspector.sync_changes();
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);

    let inspector_bounds = assert_bounds(cx, "agents-inspector");
    assert!(inspector_bounds.size.width.as_f32() >= 560.);
    assert!(inspector_bounds.size.width.as_f32() <= INSPECTOR_WIDTH);
    let card0 = assert_bounds(cx, "inspector-change-card-0");
    assert!(card0.size.width.as_f32() > 380.);
    assert!(card0.right() <= inspector_bounds.right());
    assert_bounds(cx, "inspector-changes-header");
    assert_bounds(cx, "inspector-change-0");
    assert_bounds(cx, "inspector-change-diff-0");
    assert!(
        !has_bounds(cx, "inspector-change-1"),
        "files far below the panel are not drawn"
    );
    let tree = assert_bounds(cx, "inspector-tree");
    assert!(tree.right() <= inspector_bounds.right());
    let diff_scroll = assert_bounds(cx, "diff-scroll");
    assert!(diff_scroll.size.width <= card0.size.width + px(2.));
    let scroll_position = gpui::point(diff_scroll.center().x, diff_scroll.top() + px(40.));

    let before_x = inspector.read_with(cx, |inspector, _| {
        inspector
            .diff_scrolls
            .get(&path("src/main.rs"))
            .map(|handle| handle.offset().x)
            .unwrap_or(px(0.))
    });
    scroll_wheel(cx, scroll_position, -240., 0.);
    let after_x = inspector.read_with(cx, |inspector, _| {
        inspector
            .diff_scrolls
            .get(&path("src/main.rs"))
            .map(|handle| handle.offset().x)
            .unwrap_or(px(0.))
    });
    assert!(
        after_x < before_x,
        "long diff lines should scroll horizontally: {before_x:?} -> {after_x:?}"
    );

    let before_changes_y = inspector.read_with(cx, |inspector, _| {
        inspector.changes_list.scroll_px_offset_for_scrollbar().y
    });
    scroll_wheel(cx, scroll_position, 0., -180.);
    let after_changes_y = inspector.read_with(cx, |inspector, _| {
        inspector.changes_list.scroll_px_offset_for_scrollbar().y
    });
    let after_x2 = inspector.read_with(cx, |inspector, _| {
        inspector
            .diff_scrolls
            .get(&path("src/main.rs"))
            .map(|handle| handle.offset().x)
            .unwrap_or(px(0.))
    });
    assert!(
        after_changes_y < before_changes_y,
        "vertical wheel over a diff should scroll the changes list: {before_changes_y:?} -> {after_changes_y:?}"
    );
    assert_eq!(
        after_x2, after_x,
        "vertical wheel over a diff must not scroll it sideways"
    );

    scroll_wheel(cx, scroll_position, 0., -5000.);
    draw(cx);
    let card1 = assert_bounds(cx, "inspector-change-card-1");
    assert!(card1.right() <= inspector_bounds.right());
    assert_bounds(cx, "inspector-change-1");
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
    inspector.update(cx, |inspector, cx| {
        inspector.changes = changes;
        inspector.sync_changes();
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);

    let viewport = cx.update(|window, _| window.viewport_size());
    let inspector_bounds = assert_bounds(cx, "agents-inspector");
    assert!(inspector_bounds.right() <= viewport.width);
    let changes_bounds = assert_bounds(cx, "inspector-changes");
    let tree_bounds = assert_bounds(cx, "inspector-tree");
    assert!(changes_bounds.size.height < viewport.height);
    assert!(tree_bounds.size.height < viewport.height);
    assert_bounds(cx, "inspector-tree-row");

    let before_changes = inspector.read_with(cx, |inspector, _| {
        inspector.changes_list.scroll_px_offset_for_scrollbar().y
    });
    scroll_wheel(cx, changes_bounds.center(), 0., -300.);
    let after_changes = inspector.read_with(cx, |inspector, _| {
        inspector.changes_list.scroll_px_offset_for_scrollbar().y
    });
    assert!(
        after_changes < before_changes,
        "changes scroll handle should move: {before_changes:?} -> {after_changes:?}"
    );

    let before_tree = inspector.read_with(cx, |inspector, _| {
        inspector.tree_scroll.0.borrow().base_handle.offset().y
    });
    scroll_wheel(cx, tree_bounds.center(), 0., -300.);
    let after_tree = inspector.read_with(cx, |inspector, _| {
        inspector.tree_scroll.0.borrow().base_handle.offset().y
    });
    assert!(
        after_tree < before_tree,
        "tree scroll handle should move: {before_tree:?} -> {after_tree:?}"
    );

    cx.simulate_resize(gpui::size(px(800.), px(600.)));
    cx.run_until_parked();
    draw(cx);
    let narrow_inspector = assert_bounds(cx, "agents-inspector");
    assert!(narrow_inspector.size.width.as_f32() <= 380.);
    assert!(!has_bounds(cx, "inspector-tree"));
    let narrow_changes = assert_bounds(cx, "inspector-changes");
    let before_narrow = inspector.read_with(cx, |inspector, _| {
        inspector.changes_list.scroll_px_offset_for_scrollbar().y
    });
    scroll_wheel(cx, narrow_changes.center(), 0., 120.);
    let after_narrow = inspector.read_with(cx, |inspector, _| {
        inspector.changes_list.scroll_px_offset_for_scrollbar().y
    });
    assert!(after_narrow != before_narrow);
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
    assert!(matches!(
        too_large.lines.first(),
        Some(DiffLine::Hunk(note)) if note.contains("Too large")
    ));
    let pending = ComputedDiff::deferred(FileDiff {
        path: path("pending.bin"),
        old_text: Some("a".repeat(80 * 1024)),
        new_text: "b".repeat(80 * 1024),
    });
    assert_eq!(pending.state, DiffState::Pending);
    assert!(matches!(
        pending.lines.first(),
        Some(DiffLine::Hunk(note)) if note.contains("Comparing")
    ));
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![
            ChangedFile {
                renamed_from: None,
                diff: too_large.file,
                lines: too_large.lines,
                added: too_large.added,
                removed: too_large.removed,
                writes: 1,
                state: too_large.state,
            },
            ChangedFile {
                renamed_from: None,
                diff: pending.file,
                lines: pending.lines,
                added: pending.added,
                removed: pending.removed,
                writes: 1,
                state: pending.state,
            },
        ];
        inspector.sync_changes();
        assert_eq!(inspector.total_line_counts(), None);
        cx.notify();
    });
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-change-card-0");
    assert_bounds(cx, "inspector-change-card-1");
    let card = assert_bounds(cx, "inspector-change-card-0");
    assert!(card.right() <= inspector_bounds.right());
    assert!(card.size.width.as_f32() > 380.);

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
    assert_bounds(cx, "inspector-change-card-0");
}

#[test]
fn match_score_file_name_with_extension_scores_best() {
    assert_eq!(match_score("src/main.rs", "main.rs"), Some(0));
}

#[test]
fn match_score_folder_component_scores_one() {
    assert_eq!(match_score("src/main.rs", "src/"), Some(1));
}

#[test]
fn match_score_subsequence_across_slash_scores_two() {
    assert_eq!(match_score("src/main.rs", "smr"), Some(2));
}

#[test]
fn match_score_repeated_query_characters_need_enough_occurrences() {
    assert_eq!(match_score("abc", "aa"), None);
    assert_eq!(match_score("aab", "aa"), Some(0));
}

#[test]
fn match_score_empty_query_matches_any_path() {
    assert_eq!(match_score("", ""), Some(0));
    assert_eq!(match_score("a/b.rs", ""), Some(0));
}

#[test]
fn match_score_query_with_space_ignores_space_in_subsequence() {
    assert_eq!(match_score("src/a.rs", "s a"), Some(2));
}

#[test]
fn match_score_case_folds_path_only() {
    assert_eq!(match_score("A/B.RS", "b.rs"), Some(0));
    assert_eq!(match_score("A/B.RS", "B"), None);
}

#[test]
fn match_score_trailing_slash_has_no_name_component() {
    assert_eq!(match_score("src/", "src"), Some(1));
}

#[test]
fn match_score_unicode_subsequence() {
    assert_eq!(match_score("доки/файл.md", "дф"), Some(2));
}

#[test]
fn sort_entries_groups_folders_before_files_case_insensitively() {
    assert_eq!(
        sorted(vec![
            entry("/r/zeta", true),
            entry("/r/alpha", true),
            entry("/r/A.txt", false),
        ]),
        ["/r/alpha", "/r/zeta", "/r/A.txt"]
    );
}

#[test]
fn sort_entries_orders_mixed_case_names_alphabetically() {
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
fn change_status_duplicate_path_uses_first_entry() {
    let changes = [
        changed("/a.rs", None, 1, 0),
        changed("/a.rs", Some("x"), 2, 1),
    ];
    assert_eq!(
        change_status(&changes, Path::new("/a.rs")),
        Some(Color::Created)
    );
}

#[test]
fn change_status_matches_exact_path_only() {
    let changes = [changed("/code/app/a.rs", None, 1, 0)];
    assert_eq!(change_status(&changes, Path::new("/code/app")), None);
    assert_eq!(change_status(&changes, Path::new("/code/app/b.rs")), None);
}

#[test]
fn contains_changes_nested_file_marks_all_ancestor_folders() {
    let changes = [changed("/code/app/src/deep/x.rs", None, 1, 0)];
    assert!(contains_changes(&changes, Path::new("/code")));
    assert!(contains_changes(&changes, Path::new("/code/app/src")));
    assert!(contains_changes(
        &changes,
        Path::new("/code/app/src/deep/x.rs")
    ));
}

#[test]
fn contains_changes_does_not_match_partial_folder_name() {
    let changes = [changed("/code/app/src/x.rs", None, 1, 0)];
    assert!(!contains_changes(&changes, Path::new("/code/app/s")));
}

#[test]
fn total_line_counts_single_change() {
    assert_eq!(
        total_line_counts(&[changed("/a", None, 7, 3)]),
        Some((7, 3))
    );
}

#[test]
fn total_line_counts_zero_counts() {
    assert_eq!(
        total_line_counts(&[changed("/a", None, 0, 0), changed("/b", None, 0, 0)]),
        Some((0, 0))
    );
}

#[gpui::test]
async fn filtering_with_no_matches_leaves_results_empty(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    let filter_editor = inspector.read_with(cx, |inspector, _| inspector.filter_editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("zzzz-no-such-file", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.filter_searching);
        assert!(inspector.filter_results.is_empty());
    });
}

#[gpui::test]
async fn filter_ignores_skipped_directories(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    let filter_editor = inspector.read_with(cx, |inspector, _| inspector.filter_editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("index.js", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(inspector.filter_results.is_empty());
    });
}

#[gpui::test]
async fn filter_results_are_bounded_and_deduplicated_across_queries(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    let filter_editor = inspector.read_with(cx, |inspector, _| inspector.filter_editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("widget", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.filter_results, [path("src/deep/widget.rs")]);
    });
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("guide", window, cx)
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.filter_results, [path("Docs/guide.md")]);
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
async fn diff_scroll_handles_track_current_changes(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread, cx);
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![changed_file("src/a.rs", None, "a\n")];
        inspector.sync_changes();
        inspector.changes = vec![changed_file("src/b.rs", None, "b\n")];
        inspector.sync_changes();
        cx.notify();
    });
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.diff_scrolls.contains_key(&path("src/a.rs")));
        assert!(inspector.diff_scrolls.contains_key(&path("src/b.rs")));
        assert_eq!(inspector.diff_scrolls.len(), 1);
    });
}

#[gpui::test]
async fn exiting_folder_expansion_keeps_loaded_listing(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        inspector.toggle_directory(path("src"), cx);
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        inspector.toggle_directory(path("src"), cx);
        assert!(!inspector.expanded.contains(&path("src")));
        inspector.toggle_directory(path("src"), cx);
        assert!(inspector.expanded.contains(&path("src")));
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
        cx.notify();
    });
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(
            inspector.change_status(Path::new("/code/app/new.rs")),
            Some(Color::Created)
        );
        assert_eq!(
            inspector.change_status(Path::new("/code/app/mod.rs")),
            Some(Color::Modified)
        );
        assert_eq!(
            inspector.change_status(Path::new("/code/app/none.rs")),
            None
        );
        assert_eq!(inspector.total_line_counts(), Some((3, 1)));
    });
}

#[gpui::test]
async fn a_changed_files_diff_can_be_copied(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![changed_file("notes.md", Some("old\n"), "new\n")];
        inspector.sync_changes();
        cx.notify();
    });
    draw(cx);
    let copy = assert_bounds(cx, "copy-inspector-diff-0");
    cx.simulate_mouse_move(
        copy.center(),
        None::<gpui::MouseButton>,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    cx.simulate_click(copy.center(), gpui::Modifiers::none());
    let copied = cx
        .update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text())
        .expect("the diff is copied");
    assert!(copied.contains("-old\n+new\n"), "{copied}");
}

#[gpui::test]
async fn files_are_opened_shown_and_closed_with_clicks(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![changed_file("b.txt", Some("old\n"), "new\n")];
        inspector.sync_changes();
        cx.notify();
    });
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

    click(cx, "inspector-change-0");
    assert!(!has_bounds(cx, "inspector-change-diff-0"));
    click(cx, "inspector-change-0");
    assert_bounds(cx, "inspector-change-diff-0");
    let name = assert_bounds(cx, "inspector-change-name-0");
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
            inspector.listings.insert(root(), Listing::Loading);
            inspector.tree_rows = None;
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
            .listings
            .insert(root(), Listing::Loaded(Vec::new()));
        inspector.tree_rows = None;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("inspector-tree-loading"), None);
}

#[gpui::test]
async fn a_folder_the_agent_creates_appears_in_the_tree(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call", "toolCallId": "edit-1",
                            "title": "Edit", "kind": "edit", "status": "completed",
                            "content": [{"type": "diff",
                                "path": format!("{ROOT}/src/newmod/foo.rs"),
                                "oldText": null, "newText": "fn foo() {}\n"}]}),
                    );
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher, cx);
    let (inspector, cx) = cx.add_window_view({
        let fs = fs.clone();
        let thread = thread.clone();
        |window, cx| Inspector::new(root(), thread, fs, None, window, cx)
    });
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| {
        inspector.load_directory(path("src"), cx)
    });
    cx.run_until_parked();

    fs.create_dir(&path("src/newmod"))
        .await
        .expect("the new folder");
    fs.insert_file(path("src/newmod/foo.rs"), b"fn foo() {}\n".to_vec())
        .await;
    thread.update(cx, |thread, cx| thread.send("edit".to_string(), cx));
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

#[gpui::test]
async fn the_review_shows_a_long_diff_to_its_last_line(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let text = |word: &str| {
        (0..500)
            .map(|line| format!("{word} {line}\n"))
            .collect::<String>()
    };
    let last_row = inspector.update(cx, |inspector, cx| {
        let change = changed_file("src/main.rs", Some(&text("old")), &text("new"));
        let last_row = change.lines.len() - 1;
        inspector.changes = vec![change];
        inspector.sync_changes();
        cx.notify();
        last_row
    });
    assert!(last_row >= 1000);
    draw(cx);
    let assert_only_shown_rows_are_drawn = |cx: &mut VisualTestContext| {
        let drawn = cx.debug_bounds_with_prefix("diff-row-").len();
        assert!((10..100).contains(&drawn), "{drawn} rows are drawn");
    };
    assert_only_shown_rows_are_drawn(cx);

    let list = assert_bounds(cx, "inspector-changes");
    scroll_wheel(cx, list.center(), 0., -100_000.);
    draw(cx);
    let last = assert_bounds(cx, &format!("diff-row-{last_row}"));
    assert!(last.top() >= list.top() && last.bottom() <= list.bottom());
    assert_only_shown_rows_are_drawn(cx);
}

#[gpui::test]
async fn an_open_file_is_read_again_when_its_tab_is_clicked(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let file = path("b.txt");
    let shown = |cx: &mut VisualTestContext| {
        inspector.read_with(cx, |inspector, cx| tab_text(inspector, &path("b.txt"), cx))
    };
    click_at(cx, "inspector-tree-b.txt");
    assert_eq!(shown(cx).as_deref(), Some("b"));

    fs.insert_file(&file, b"b\nmore\n".to_vec()).await;
    click_at(cx, "inspector-file-tab-0");
    assert_eq!(shown(cx).as_deref(), Some("b\nmore\n"));

    fs.remove_file(&file, Default::default())
        .await
        .expect("the file is there");
    click_at(cx, "inspector-file-tab-0");
    assert_eq!(
        shown(cx).as_deref(),
        Some("<failed: The file no longer exists.>")
    );

    fs.insert_file(&file, b"back\n".to_vec()).await;
    click_at(cx, "inspector-file-tab-0");
    assert_eq!(shown(cx).as_deref(), Some("back\n"));
}

#[gpui::test]
async fn coming_back_to_the_window_shows_what_changed_on_disk(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-main.rs");

    cx.deactivate_window();
    fs.insert_file(path("src/main.rs"), b"fn main() { run() }\n".to_vec())
        .await;
    fs.insert_file(path("src/run.rs"), b"fn run() {}\n".to_vec())
        .await;
    fs.remove_file(&path("A.md"), Default::default())
        .await
        .expect("the file is there");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(
            inspector,
            &path("src/main.rs"),
            cx
        )),
        Some("fn main() { run() }\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-run.rs");
    assert!(!has_bounds(cx, "inspector-tree-A.md"));
}

#[gpui::test]
async fn a_command_of_the_agent_refreshes_the_open_file_and_the_tree(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => agent.update(
                    "session-1",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "run-1",
                        "title": "cargo fmt", "kind": "execute", "status": "in_progress"}),
                ),
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher.clone(), cx);
    let (inspector, cx) = open_inspector_with_thread(fs.clone(), thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-main.rs");
    thread.update(cx, |thread, cx| thread.send("format".to_string(), cx));
    cx.run_until_parked();

    fs.insert_file(path("src/main.rs"), b"fn main() {\n}\n".to_vec())
        .await;
    fs.insert_file(path("src/made.rs"), b"".to_vec()).await;
    launcher.agent().update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "run-1",
            "status": "completed"}),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(
            inspector,
            &path("src/main.rs"),
            cx
        )),
        Some("fn main() {\n}\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-made.rs");
}

#[gpui::test]
async fn a_command_in_a_batch_with_another_entry_refreshes_the_open_file_and_the_tree(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fs = project_fs(cx).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher.clone(), cx);
    let (inspector, cx) = open_inspector_with_thread(fs.clone(), thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-main.rs");
    thread.update(cx, |thread, cx| thread.send("format".to_string(), cx));
    cx.run_until_parked();

    fs.insert_file(
        path("src/main.rs"),
        b"fn main() {\n    run();\n}\n".to_vec(),
    )
    .await;
    fs.insert_file(path("src/made.rs"), b"".to_vec()).await;
    let agent = launcher.agent();
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call", "toolCallId": "run-1",
            "title": "cargo fmt", "kind": "execute", "status": "in_progress"}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "run-1",
            "status": "completed"}),
    );
    agent.update(
        "session-1",
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "formatted"}}),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(
            inspector,
            &path("src/main.rs"),
            cx
        )),
        Some("fn main() {\n    run();\n}\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-made.rs");
}

#[gpui::test]
async fn clicking_a_tree_row_makes_it_the_selected_row(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-find-file");
    cx.simulate_input("rs");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector.selected_row.clone()),
        Some(path("src/main.rs"))
    );
    click_at(cx, "inspector-tree-widget.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector.selected_row.clone()),
        Some(path("src/deep/widget.rs"))
    );
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/deep/widget.rs"))
    );
    let selected = assert_bounds(cx, "inspector-tree-selected");
    let row = assert_bounds(cx, "inspector-tree-widget.rs");
    assert!(selected.contains(&row.center()));
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/deep/widget.rs")),
        "Enter opens the row that was clicked"
    );
}

#[gpui::test]
async fn a_filtered_tree_shows_the_new_files_and_keeps_the_selected_one(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-find-file");
    cx.simulate_input("rs");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-main.rs");
    assert_bounds(cx, "inspector-tree-widget.rs");
    click_at(cx, "inspector-tree-widget.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector.selected_row.clone()),
        Some(path("src/deep/widget.rs"))
    );

    fs.remove_file(&path("src/main.rs"), Default::default())
        .await
        .expect("the file is there");
    fs.insert_file(path("0.rs"), Vec::new()).await;
    fs.insert_file(path("made.rs"), Vec::new()).await;
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.read_disk_again(window, cx)
    });
    cx.run_until_parked();
    draw(cx);

    assert!(!has_bounds(cx, "inspector-tree-main.rs"));
    assert_bounds(cx, "inspector-tree-0.rs");
    assert_bounds(cx, "inspector-tree-made.rs");
    assert_bounds(cx, "inspector-tree-widget.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector.selected_row.clone()),
        Some(path("src/deep/widget.rs")),
        "the selected file stays selected when it is still found"
    );
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/deep/widget.rs")),
        "Enter still opens the row that was selected"
    );
}

#[gpui::test]
async fn a_filtered_tree_keeps_its_rows_until_the_new_search_is_done(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-find-file");
    cx.simulate_input("later");
    cx.run_until_parked();
    draw(cx);
    let rows_are_old = |cx: &mut VisualTestContext| {
        let rows = inspector.update(cx, |inspector, _| inspector.tree_rows());
        matches!(&rows[..], [TreeRow::Message { text, .. }] if text.as_ref() == "No matching files")
    };
    assert!(rows_are_old(cx));

    fs.insert_file(path("Docs/later.rs"), Vec::new()).await;
    let (send, blocked) = futures::channel::oneshot::channel::<()>();
    fs.before_read_dir(
        path("Docs"),
        Box::pin(async move {
            blocked.await.ok();
        }),
    );
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.read_disk_again(window, cx)
    });
    cx.run_until_parked();
    draw(cx);
    assert!(
        rows_are_old(cx),
        "the old rows stay until the new search has its files"
    );
    fs.insert_file(path("Docs/later_still.rs"), Vec::new())
        .await;
    inspector.update_in(cx, |inspector, window, cx| {
        inspector.read_disk_again(window, cx)
    });
    cx.run_until_parked();
    assert!(rows_are_old(cx), "the running search is not started over");

    send.send(()).ok();
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-later.rs");
    assert_bounds(cx, "inspector-tree-later_still.rs");
}

async fn window_with_a_reviewed_file(
    cx: &mut TestAppContext,
) -> (
    crate::sidebar::tests::TestWindow,
    crate::thread_store::ThreadId,
    crate::thread_store::ThreadId,
    Entity<Inspector>,
) {
    let mut window = crate::sidebar::tests::TestWindow::new(cx);
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    fs.as_fake()
        .insert_tree(ROOT, json!({"a.rs": "old\n", "docs": {}}))
        .await;
    window.cx.simulate_resize(gpui::size(px(1900.), px(900.)));
    let first = window.add(ROOT, "one");
    let second = window.add(ROOT, "two");
    window.click(&format!("agent-session-row-{first}"));
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.click("toggle-review");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.expect_bounds("inspector-tree-a.rs");
    window.click("inspector-tree-a.rs");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    let inspector = window.view.read_with(&window.cx, |this, cx| {
        this.session(first)
            .expect("the first session is there")
            .view
            .read(cx)
            .review_panel()
            .expect("the review is open")
            .clone()
    });
    assert_eq!(
        inspector.read_with(&window.cx, |inspector, cx| tab_text(
            inspector,
            &path("a.rs"),
            cx
        )),
        Some("old\n".to_string())
    );
    (window, first, second, inspector)
}

#[gpui::test]
async fn stepping_between_sessions_shows_the_open_file_and_tree_as_they_are_now(
    cx: &mut TestAppContext,
) {
    let (mut window, first, second, inspector) = window_with_a_reviewed_file(cx).await;
    window.press("cmd-}");
    assert_eq!(window.active(), Some(second));
    let fs = window.app_state.fs.clone();
    fs.as_fake()
        .insert_file(path("a.rs"), b"new\n".to_vec())
        .await;
    fs.as_fake().insert_file(path("b.rs"), Vec::new()).await;
    window.press("cmd-}");
    assert_eq!(window.active(), Some(first));
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();

    assert_eq!(
        inspector.read_with(&window.cx, |inspector, cx| tab_text(
            inspector,
            &path("a.rs"),
            cx
        )),
        Some("new\n".to_string())
    );
    window.expect_bounds("inspector-tree-b.rs");
}

#[gpui::test]
async fn returning_from_the_session_switcher_shows_the_open_file_and_tree_as_they_are_now(
    cx: &mut TestAppContext,
) {
    let (mut window, first, _second, inspector) = window_with_a_reviewed_file(cx).await;
    let fs = window.app_state.fs.clone();
    fs.as_fake()
        .insert_file(path("a.rs"), b"new\n".to_vec())
        .await;
    fs.as_fake().insert_file(path("b.rs"), Vec::new()).await;

    window
        .cx
        .simulate_modifiers_change(gpui::Modifiers::control());
    window.press("ctrl-tab");
    window.press("ctrl-escape");
    window.cx.simulate_modifiers_change(gpui::Modifiers::none());
    window.draw();
    assert_eq!(window.active(), Some(first));
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();

    assert_eq!(
        inspector.read_with(&window.cx, |inspector, cx| tab_text(
            inspector,
            &path("a.rs"),
            cx
        )),
        Some("new\n".to_string())
    );
    window.expect_bounds("inspector-tree-b.rs");
}

#[gpui::test]
async fn a_new_conversation_shows_the_open_file_and_tree_as_they_are_now(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher, cx);
    let (inspector, cx) = open_inspector_with_thread(fs.clone(), thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-b.txt");
    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(inspector, &path("b.txt"), cx)),
        Some("b".to_string())
    );
    thread.update(cx, |thread, cx| thread.send("hello".to_string(), cx));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();

    fs.insert_file(path("b.txt"), b"new\n".to_vec()).await;
    fs.insert_file(path("c.txt"), Vec::new()).await;
    thread.update(cx, |thread, cx| thread.new_conversation(cx));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(cx);

    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(inspector, &path("b.txt"), cx)),
        Some("new\n".to_string())
    );
    assert_bounds(cx, "inspector-tree-c.txt");
}

#[gpui::test]
async fn opening_a_folder_again_shows_the_files_that_came_and_went(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-src");
    click_at(cx, "inspector-tree-deep");
    assert_bounds(cx, "inspector-tree-widget.rs");
    click_at(cx, "inspector-tree-src");

    fs.insert_file(path("src/new.rs"), Vec::new()).await;
    fs.insert_file(path("src/deep/button.rs"), Vec::new()).await;
    fs.remove_file(&path("src/main.rs"), Default::default())
        .await
        .expect("the file is there");
    click_at(cx, "inspector-tree-src");
    assert_bounds(cx, "inspector-tree-new.rs");
    assert!(!has_bounds(cx, "inspector-tree-main.rs"));
    assert_bounds(cx, "inspector-tree-button.rs");
}

#[gpui::test]
async fn the_review_stays_at_the_file_being_read(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(600.)));
    cx.run_until_parked();
    let change = |name: &str, lines: usize| {
        let text = (0..lines)
            .map(|line| format!("line {line} of {name}\n"))
            .collect::<String>();
        changed_file(name, None, &text)
    };
    let update = |cx: &mut VisualTestContext, change: &dyn Fn(&mut Vec<ChangedFile>)| {
        inspector.update(cx, |inspector, cx| {
            change(&mut inspector.changes);
            inspector.sync_changes();
            cx.notify();
        });
        cx.run_until_parked();
        draw(cx);
    };
    let place_of = |cx: &mut VisualTestContext, name: &str| {
        let index = inspector.read_with(cx, |inspector, _| {
            inspector
                .changes
                .iter()
                .position(|change| change.diff.path == path(name))
        });
        let index = index.expect("the file is in the review");
        bounds_for(cx, &format!("inspector-change-card-{index}")).map(|card| card.top())
    };
    update(cx, &|changes| {
        changes.extend((0..24).map(|index| change(&format!("file_{index}.rs"), 30)))
    });
    inspector.update(cx, |inspector, cx| {
        inspector.changes_list.scroll_to(ListOffset {
            item_ix: 5,
            offset_in_item: px(40.),
        });
        cx.notify();
    });
    draw(cx);
    let place = place_of(cx, "file_5.rs");
    assert!(place.is_some());

    update(cx, &|changes| {
        changes.drain(..2);
    });
    assert_eq!(place_of(cx, "file_5.rs"), place, "two files were committed");
    update(cx, &|changes| {
        let changed_again = changes.remove(0);
        changes.push(changed_again);
    });
    assert_eq!(place_of(cx, "file_5.rs"), place, "a file moved to the end");
    update(cx, &|changes| {
        changes.insert(0, change("first.rs", 10));
        changes.push(change("last.rs", 80));
    });
    assert_eq!(place_of(cx, "file_5.rs"), place, "files were added");
    update(cx, &|changes| {
        if let Some(above) = changes.get_mut(1) {
            *above = change("file_3.rs", 90);
        }
    });
    assert_eq!(place_of(cx, "file_5.rs"), place, "a file above grew");

    let list = assert_bounds(cx, "inspector-changes");
    scroll_wheel(cx, list.center(), 0., -100_000.);
    draw(cx);
    let last_row = inspector.read_with(cx, |inspector, _| {
        let last = inspector.changes.last().expect("there are changes");
        last.lines.len() - 1
    });
    let row = assert_bounds(cx, &format!("diff-row-{last_row}"));
    assert!(row.bottom() <= list.bottom(), "the end can be reached");
}

#[gpui::test]
async fn the_file_search_ignores_enter_until_it_has_the_files_of_what_was_typed(
    cx: &mut TestAppContext,
) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-find-file");
    cx.simulate_input("main");
    draw(cx);
    assert_bounds(cx, "inspector-tree-main.rs");

    let filter_editor = inspector.read_with(cx, |inspector, _| inspector.filter_editor.clone());
    filter_editor.update_in(cx, |editor, window, cx| {
        editor.set_text("widget", window, cx)
    });
    inspector.read_with(cx, |inspector, _| {
        assert!(inspector.filter_searching);
        assert_eq!(inspector.filter_results, [path("src/main.rs")]);
    });
    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert!(!inspector.filter_searching);
        assert!(
            inspector.tabs.is_empty(),
            "the file of the last search stays closed"
        );
    });

    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(inspector.active_file(), Some(&*path("src/deep/widget.rs")));
    });
}

#[gpui::test]
async fn a_search_that_does_not_show_everything_says_so(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let search = |cx: &mut VisualTestContext, query: &str| {
        click_at(cx, "inspector-find-file");
        cx.dispatch_action(editor::actions::SelectAll);
        cx.dispatch_action(editor::actions::Backspace);
        cx.simulate_input(query);
        draw(cx);
    };
    search(cx, "nowhere");
    assert!(!has_bounds(cx, "inspector-search-note"));

    for index in 0..=MAX_FILTER_RESULTS {
        fs.insert_file(path(&format!("Docs/{index}.log")), Vec::new())
            .await;
    }
    search(cx, "log");
    assert_bounds(cx, "inspector-search-note");
    search(cx, "7.log");
    assert!(!has_bounds(cx, "inspector-search-note"));

    fs.create_dir(&path("vendor")).await.expect("a new folder");
    for index in 0..MAX_WALK_ENTRIES {
        fs.insert_file(path(&format!("vendor/{index}.txt")), Vec::new())
            .await;
    }
    fs.insert_file(path("zeta/late.rs"), Vec::new()).await;
    search(cx, "guide");
    assert_bounds(cx, "inspector-tree-guide.md");
    let note = assert_bounds(cx, "inspector-search-note");
    let tree = assert_bounds(cx, "inspector-tree");
    assert!(note.size.width <= tree.size.width && note.bottom() <= tree.top());

    search(cx, "late");
    assert!(!has_bounds(cx, "inspector-tree-late.rs"));
    assert_bounds(cx, "inspector-search-note");
    search(cx, "");
    assert!(!has_bounds(cx, "inspector-search-note"));
}

#[gpui::test]
async fn changed_files_and_rows_of_the_tree_have_a_menu(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    let opened_in_flint = Rc::new(std::cell::RefCell::new(Vec::new()));
    let _events = cx.update(|_, cx| {
        let opened_in_flint = opened_in_flint.clone();
        cx.subscribe(&inspector, move |_, event: &InspectorEvent, _| {
            if let InspectorEvent::OpenInFlint(path) = event {
                opened_in_flint.borrow_mut().push(path.clone());
            }
        })
    });
    inspector.update(cx, |inspector, cx| {
        inspector.changes = vec![changed_file("src/main.rs", Some("old\n"), "new\n")];
        inspector.sync_changes();
        cx.notify();
    });
    click_at(cx, "inspector-tree-src");
    let choose = |cx: &mut VisualTestContext, target: &str, entry: &str| {
        right_click_at(cx, target);
        click_at(cx, &format!("MENU_ITEM-{entry}"));
        assert!(!has_bounds(cx, &format!("MENU_ITEM-{entry}")));
    };
    let reveal = ui::utils::reveal_in_file_manager_label(false);
    let file = path("src/main.rs");
    for (index, target) in ["inspector-change-0", "inspector-tree-main.rs"]
        .into_iter()
        .enumerate()
    {
        choose(cx, target, "Copy Path");
        assert_eq!(clipboard_text(cx), file.to_str().map(str::to_string));
        choose(cx, target, "Copy Relative Path");
        assert_eq!(clipboard_text(cx).as_deref(), Some("src/main.rs"));
        choose(cx, target, reveal);
        assert_eq!(cx.revealed_paths(), vec![file.clone(); index + 1]);
        choose(cx, target, "Open in Flint");
        assert_eq!(*opened_in_flint.borrow(), vec![file.clone(); index + 1]);
        choose(cx, target, "Open");
        inspector.update_in(cx, |inspector, window, cx| {
            assert_eq!(inspector.active_file(), Some(file.as_path()));
            inspector.close_file(&file, window, cx);
        });
    }

    right_click_at(cx, "inspector-tree-src");
    assert!(!has_bounds(cx, "MENU_ITEM-Open"));
    assert_bounds(cx, &format!("MENU_ITEM-{reveal}"));
    click_at(cx, "MENU_ITEM-Copy Relative Path");
    assert_eq!(clipboard_text(cx).as_deref(), Some("src"));
}

#[gpui::test]
async fn a_deleted_file_is_marked_and_has_nothing_to_open(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    fs.remove_file(&path("b.txt"), Default::default())
        .await
        .expect("the file is there");
    fs.insert_file(path("A.md"), Vec::new()).await;
    let launcher = Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call", "toolCallId": "delete-1",
                            "title": "Clean up", "kind": "delete", "status": "completed",
                            "content": [
                                {"type": "diff", "path": format!("{ROOT}/b.txt"),
                                    "oldText": "b", "newText": ""},
                                {"type": "diff", "path": format!("{ROOT}/A.md"),
                                    "oldText": "a", "newText": ""},
                                {"type": "diff", "path": format!("{ROOT}/new.md"),
                                    "oldText": null, "newText": "new\n"}]}),
                    );
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
                _ => {}
            }
        },
    ));
    let thread = start_thread_with(launcher, cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    thread.update(cx, |thread, cx| thread.send("clean up".to_string(), cx));
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-change-status-0-D");
    assert_bounds(cx, "inspector-change-status-1-M");
    assert_bounds(cx, "inspector-change-status-2-A");
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(
            inspector.change_status(&path("b.txt")),
            Some(Color::Deleted)
        );
        assert_eq!(
            inspector.change_status(&path("A.md")),
            Some(Color::Modified)
        );
    });

    let reveal = ui::utils::reveal_in_file_manager_label(false);
    for entry in ["Open", "Open in Flint", reveal] {
        right_click_at(cx, "inspector-change-0");
        click_at(cx, &format!("MENU_ITEM-{entry}"));
        click_at(cx, "inspector-changes-header");
    }
    assert!(cx.revealed_paths().is_empty());
    inspector.read_with(cx, |inspector, _| assert!(inspector.tabs.is_empty()));
    right_click_at(cx, "inspector-change-0");
    click_at(cx, "MENU_ITEM-Copy Path");
    assert_eq!(
        clipboard_text(cx),
        path("b.txt").to_str().map(str::to_string)
    );
}

#[gpui::test]
async fn revealing_a_file_that_is_gone_says_so(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    right_click_at(cx, "inspector-tree-b.txt");
    fs.remove_file(&path("b.txt"), Default::default())
        .await
        .expect("the file is there");
    let reveal = ui::utils::reveal_in_file_manager_label(false);
    click_at(cx, &format!("MENU_ITEM-{reveal}"));
    assert_eq!(
        cx.pending_prompt(),
        Some((
            "This file does not exist.".to_string(),
            path("b.txt").to_string_lossy().into_owned()
        ))
    );
    assert!(cx.revealed_paths().is_empty());
}

#[gpui::test]
async fn going_back_to_a_session_shows_its_files_as_they_are_now(cx: &mut TestAppContext) {
    let mut window = crate::sidebar::tests::TestWindow::new(cx);
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    fs.as_fake()
        .insert_tree(ROOT, json!({"a.rs": "", "docs": {}}))
        .await;
    window.cx.simulate_resize(gpui::size(px(1900.), px(900.)));
    let first = window.add(ROOT, "one");
    let settle_motion = |window: &mut crate::sidebar::tests::TestWindow| {
        window
            .cx
            .executor()
            .advance_clock(Duration::from_millis(400));
        window.draw();
    };
    window.click("toggle-review");
    settle_motion(&mut window);
    window.expect_bounds("inspector-tree-a.rs");
    window.add(ROOT, "two");
    fs.as_fake().insert_file(path("b.rs"), Vec::new()).await;

    window.click(&format!("agent-session-row-{first}"));
    settle_motion(&mut window);
    window.expect_bounds("inspector-tree-a.rs");
    window.expect_bounds("inspector-tree-b.rs");
}
