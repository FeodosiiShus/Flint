use super::*;
use crate::{
    acp::{
        AgentCommand,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    harness::Harness,
    thread::StartOptions,
};
use fs::FakeFs;
use gpui::{TestAppContext, VisualTestContext};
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
    let launcher = editing_agent();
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

        inspector.close_file(&path("src/main.rs"), cx);
        assert_eq!(inspector.active_file, Some(path("b.txt")));

        inspector.close_file(&path("A.md"), cx);
        assert_eq!(inspector.active_file, Some(path("b.txt")));
        assert_eq!(tab_paths(inspector), [path("b.txt")]);

        inspector.close_file(&path("b.txt"), cx);
        assert_eq!(inspector.active_file, None);
        assert!(inspector.tabs.is_empty());
    });
}

#[gpui::test]
async fn binary_and_missing_files_say_why_they_are_not_shown(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(path("logo.png"), vec![0x89, b'P', b'N', b'G', 0, 1, 2])
        .await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.run_until_parked();

    inspector.update_in(cx, |inspector, window, cx| {
        inspector.open_file(path("logo.png"), window, cx);
        inspector.open_file(path("gone.rs"), window, cx);
    });
    cx.run_until_parked();
    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(
            tab_text(inspector, &path("logo.png"), cx).as_deref(),
            Some("<failed: This is a binary file.>")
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
        assert_eq!(inspector.total_line_counts(), (2000, 4000));
    });
}

#[test]
fn the_terminal_is_ghostty_when_it_is_installed() {
    let directory = Path::new("/code/my app");
    assert_eq!(
        terminal_command(
            Some(PathBuf::from("/Applications/Ghostty.app")),
            None,
            directory,
            true
        ),
        (
            "open".to_string(),
            vec![
                "-na".to_string(),
                "/Applications/Ghostty.app".to_string(),
                "--args".to_string(),
                "--working-directory=/code/my app".to_string(),
            ]
        )
    );
    assert_eq!(
        terminal_command(None, None, directory, true),
        (
            "open".to_string(),
            vec![
                "-a".to_string(),
                "Terminal".to_string(),
                "/code/my app".to_string()
            ]
        )
    );
    assert_eq!(
        terminal_command(
            None,
            Some(PathBuf::from("/usr/bin/ghostty")),
            directory,
            false
        ),
        (
            "/usr/bin/ghostty".to_string(),
            vec!["--working-directory=/code/my app".to_string()]
        )
    );
    assert_eq!(
        terminal_command(None, None, directory, false),
        ("x-terminal-emulator".to_string(), Vec::new())
    );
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
        lines: diff.lines().into(),
        diff: Arc::new(diff),
        added,
        removed,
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
    assert_eq!(total_line_counts(&[]), (0, 0));
    assert_eq!(
        total_line_counts(&[changed("/a", None, 3, 0), changed("/b", Some("x"), 2, 5)]),
        (5, 5)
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
fn matching_ignores_the_paths_case_but_not_the_querys() {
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

#[test]
fn the_terminal_opens_unicode_folders() {
    assert_eq!(
        terminal_command(None, None, Path::new("/код/проект"), true).1,
        ["-a", "Terminal", "/код/проект"]
    );
    assert_eq!(
        terminal_command(
            None,
            Some(PathBuf::from("/bin/ghostty")),
            Path::new("/код"),
            false
        )
        .1,
        ["--working-directory=/код"]
    );
}

#[test]
fn ghostty_on_the_path_is_not_used_on_macos() {
    assert_eq!(
        terminal_command(
            None,
            Some(PathBuf::from("/bin/ghostty")),
            Path::new("/x"),
            true
        )
        .0,
        "open"
    );
    assert_eq!(
        terminal_command(
            Some(PathBuf::from("/Applications/Ghostty.app")),
            None,
            Path::new("/x"),
            false
        )
        .0,
        "x-terminal-emulator"
    );
}
