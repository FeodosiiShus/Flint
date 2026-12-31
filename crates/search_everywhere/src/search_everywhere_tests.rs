use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use editor::Editor;
use futures::StreamExt;
use gpui::{
    App, AppContext as _, Entity, Focusable, TestAppContext, UpdateGlobal as _, VisualContext,
    VisualTestContext,
};
use language::{FakeLspAdapter, Language, LanguageConfig, LanguageMatcher};
use lsp::OneOf;
use picker::{Direction, Picker, PickerDelegate};
use project::{FakeFs, Project, ProjectEntryId, ProjectPath};
use serde_json::json;
use settings::KeymapFile;
use util::{path, rel_path::rel_path};
use workspace::{AppState, MultiWorkspace, Workspace, dock::DockPosition};
use zed_actions::search_everywhere::{Tab, Toggle};

use crate::{
    SearchEverywhere, SearchPanel,
    delegate::{Entry, SEARCH_DEBOUNCE, SearchEverywhereDelegate, Section},
};

mod smallest_window;
mod text_search_row_beginning;

pub(crate) fn init_test(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        // Or a preview that one test opens is stored for all of them.
        cx.set_global(db::AppDatabase::test_new());
        let app_state = AppState::test(cx);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        crate::init(cx);
        cx.bind_keys(KeymapFile::load_panic_on_failure(
            r#"[
                {
                    "context": "Picker > Editor",
                    "bindings": {
                        "tab": "picker::ConfirmCompletion",
                        "enter": "menu::Confirm",
                        "up": "menu::SelectPrevious",
                        "down": "menu::SelectNext"
                    }
                },
                {
                    "context": "SearchEverywhere > Picker > Editor",
                    "bindings": {
                        "tab": "search_everywhere::NextTab",
                        "shift-tab": "search_everywhere::PreviousTab"
                    }
                }
            ]"#,
            cx,
        ));
        app_state
    })
}

pub(crate) fn build_workspace(
    project: Entity<Project>,
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    (workspace, cx)
}

fn active_picker(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Entity<Picker<SearchEverywhereDelegate>> {
    workspace.update(cx, |workspace, cx| {
        workspace
            .active_modal::<SearchEverywhere>(cx)
            .expect("search everywhere is not open")
            .read(cx)
            .picker
            .clone()
    })
}

fn open_search_everywhere(
    tab: Option<Tab>,
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Entity<Picker<SearchEverywhereDelegate>> {
    cx.dispatch_action(Toggle { tab });
    cx.run_until_parked();
    active_picker(workspace, cx)
}

pub(crate) fn settle(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(SEARCH_DEBOUNCE);
    cx.run_until_parked();
}

pub(crate) fn type_query(cx: &mut VisualTestContext, query: &str) {
    cx.simulate_input(query);
    settle(cx);
}

fn bind_shipped_jetbrains_keymaps(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        for asset_path in [
            "keymaps/default-macos.json",
            "keymaps/macos/jetbrains.json",
            "keymaps/specific-overrides-macos.json",
        ] {
            cx.bind_keys(KeymapFile::load_asset_allow_partial_failure(asset_path, cx).unwrap());
        }
    });
}

fn describe_entry(delegate: &SearchEverywhereDelegate, entry: Entry) -> String {
    match entry {
        Entry::Header(section) => format!("# {section:?}"),
        Entry::More(section) => format!("more {section:?}"),
        Entry::OpenInTextFinder => "open in text finder".to_string(),
        Entry::Item(section, index) => match section {
            Section::RecentFiles => delegate.recent_files[index]
                .project
                .path
                .as_unix_str()
                .to_string(),
            Section::Files => delegate.results.files[index].path.as_unix_str().to_string(),
            Section::Classes => {
                let candidate_id = delegate.results.classes[index].candidate_id;
                delegate.results.symbols[candidate_id].name.clone()
            }
            Section::Symbols => {
                let candidate_id = delegate.results.other_symbols[index].candidate_id;
                delegate.results.symbols[candidate_id].name.clone()
            }
            Section::Actions => delegate.results.actions[index].string.to_string(),
            Section::Text => {
                let search_match = &delegate.results.text[index];
                format!(
                    "{}:{}",
                    search_match.path.path.as_unix_str(),
                    search_match.line_number
                )
            }
        },
    }
}

pub(crate) fn entries(
    picker: &Entity<Picker<SearchEverywhereDelegate>>,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    picker.read_with(cx, |picker, _| {
        picker
            .delegate
            .entries
            .iter()
            .map(|entry| describe_entry(&picker.delegate, *entry))
            .collect()
    })
}

pub(crate) fn selected_entry(
    picker: &Entity<Picker<SearchEverywhereDelegate>>,
    cx: &mut VisualTestContext,
) -> String {
    picker.read_with(cx, |picker, _| {
        let delegate = &picker.delegate;
        describe_entry(delegate, delegate.entries[delegate.selected_index])
    })
}

fn symbol_information(name: &str, kind: lsp::SymbolKind, path: &str) -> lsp::SymbolInformation {
    #[allow(deprecated)]
    lsp::SymbolInformation {
        name: name.to_string(),
        kind,
        tags: None,
        deprecated: None,
        container_name: None,
        location: lsp::Location::new(
            lsp::Uri::from_file_path(path).unwrap(),
            lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 0)),
        ),
    }
}

async fn project_with_symbols(
    symbols: Vec<lsp::SymbolInformation>,
    slow_query: Option<&'static str>,
    cx: &mut TestAppContext,
) -> (
    Entity<Project>,
    (
        Entity<language::Buffer>,
        project::lsp_store::OpenLspBufferHandle,
    ),
) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "test.rs": "" }))
        .await;
    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;

    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(Arc::new(Language::new(
        LanguageConfig {
            name: "Rust".into(),
            matcher: LanguageMatcher {
                path_suffixes: vec!["rs".to_string()],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        },
        None,
    )));
    let mut fake_servers = language_registry.register_fake_lsp(
        "Rust",
        FakeLspAdapter {
            capabilities: lsp::ServerCapabilities {
                workspace_symbol_provider: Some(OneOf::Left(true)),
                ..Default::default()
            },
            ..Default::default()
        },
    );

    let buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(path!("/dir/test.rs"), cx)
        })
        .await
        .unwrap();

    let fake_server = fake_servers.next().await.unwrap();
    fake_server.set_request_handler::<lsp::WorkspaceSymbolRequest, _, _>(
        move |params: lsp::WorkspaceSymbolParams, cx| {
            let executor = cx.background_executor().clone();
            let symbols = symbols.clone();
            async move {
                if slow_query == Some(params.query.as_str()) {
                    executor.timer(Duration::from_secs(1)).await;
                }
                let query = params.query.to_lowercase();
                Ok(Some(lsp::WorkspaceSymbolResponse::Flat(
                    symbols
                        .into_iter()
                        .filter(|symbol| is_subsequence(&query, &symbol.name.to_lowercase()))
                        .collect(),
                )))
            }
        },
    );
    (project, buffer)
}

fn is_subsequence(query: &str, candidate: &str) -> bool {
    let mut candidate_chars = candidate.chars();
    query
        .chars()
        .all(|query_char| candidate_chars.any(|candidate_char| candidate_char == query_char))
}

#[gpui::test]
async fn test_empty_query_lists_recent_files(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({ "first.txt": "", "second.txt": "", "third.txt": "" }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project.clone(), cx);
    let worktree_id = cx.read(|cx| project.read(cx).worktrees(cx).next().unwrap().read(cx).id());

    for file_name in ["first.txt", "second.txt"] {
        workspace
            .update_in(cx, |workspace, window, cx| {
                workspace.open_path(
                    ProjectPath {
                        worktree_id,
                        path: rel_path(file_name).into(),
                    },
                    None,
                    true,
                    window,
                    cx,
                )
            })
            .await
            .unwrap();
    }

    let picker = open_search_everywhere(None, &workspace, cx);
    assert_eq!(
        entries(&picker, cx),
        vec!["# RecentFiles", "second.txt", "first.txt"],
        "an empty query on the All tab lists recently opened files, most recent first"
    );
    assert_eq!(selected_entry(&picker, cx), "second.txt");

    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    cx.run_until_parked();
    assert_eq!(
        entries(&picker, cx),
        vec!["second.txt", "first.txt"],
        "the Files tab lists recent files without a section header"
    );

    cx.dispatch_action(Toggle {
        tab: Some(Tab::Classes),
    });
    cx.run_until_parked();
    assert!(
        entries(&picker, cx).is_empty(),
        "tabs other than All and Files have nothing to show for an empty query"
    );
}

#[gpui::test]
async fn test_all_tab_groups_results_and_more_row_switches_tab(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({
                "qzalpha1.txt": "qzalpha",
                "qzalpha2.txt": "",
                "qzalpha3.txt": "",
                "qzalpha4.txt": "",
                "qzalpha5.txt": "",
                "qzalpha6.txt": "",
                "qzalpha7.txt": "",
                "qzalpha8.txt": "",
            }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(None, &workspace, cx);
    type_query(cx, "qzalpha");

    let all_entries = entries(&picker, cx);
    assert_eq!(all_entries.first().map(String::as_str), Some("# Files"));
    assert_eq!(
        all_entries.len(),
        11,
        "two sections have headers, six files, a more row and the text finder row: {all_entries:?}"
    );
    assert_eq!(all_entries.get(7).map(String::as_str), Some("more Files"));
    assert_eq!(all_entries.get(8).map(String::as_str), Some("# Text"));
    assert_eq!(
        all_entries.get(10).map(String::as_str),
        Some("open in text finder")
    );

    picker.update_in(cx, |picker, window, cx| {
        assert_eq!(
            picker.delegate.selected_index, 1,
            "the first item is selected"
        );
        assert!(!picker.delegate.can_select(0, window, cx));
        picker.set_selected_index(0, Some(Direction::Up), true, window, cx);
        assert_eq!(
            picker.delegate.selected_index, 10,
            "moving up from the header skips it and wraps to the last row"
        );
        picker.set_selected_index(8, Some(Direction::Up), true, window, cx);
        assert_eq!(
            picker.delegate.selected_index, 7,
            "moving up onto a header goes on to the row above it"
        );
    });
    assert_eq!(selected_entry(&picker, cx), "more Files");

    cx.dispatch_action(menu::Confirm);
    settle(cx);

    picker.read_with(cx, |picker, cx| {
        assert_eq!(picker.delegate.tab(), Tab::Files);
        assert_eq!(picker.query(cx), "qzalpha");
    });
    let file_entries = entries(&picker, cx);
    assert_eq!(file_entries.len(), 8, "{file_entries:?}");
    assert!(
        file_entries
            .iter()
            .all(|entry| entry.starts_with("qzalpha")),
        "the Files tab lists every match without headers: {file_entries:?}"
    );
}

#[gpui::test]
async fn test_file_query_with_position_moves_caret(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/src"),
            json!({
                "test": {
                    "first.rs": "// First Rust file",
                    "second.rs": "// Second Rust file",
                }
            }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/src").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(Some(Tab::Files), &workspace, cx);
    type_query(cx, "first:1:3");
    assert_eq!(selected_entry(&picker, cx), "test/first.rs");

    cx.dispatch_action(menu::Confirm);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();

    let editor = cx.update(|_, cx| workspace.read(cx).active_item_as::<Editor>(cx).unwrap());
    editor.update(cx, |editor, cx| {
        assert_eq!(editor.title(cx), "first.rs");
        let selections = editor.selections.all_adjusted(&editor.display_snapshot(cx));
        assert_eq!(selections.len(), 1);
        let caret = &selections[0];
        assert_eq!(caret.start, caret.end, "the caret is collapsed");
        assert_eq!(caret.start.row, 0, "row 1 is the first line");
        assert_eq!(caret.start.column, 2, "column 3 is the third character");
    });
    workspace.read_with(cx, |workspace, cx| {
        assert!(workspace.active_modal::<SearchEverywhere>(cx).is_none());
    });
}

#[gpui::test]
async fn test_folder_confirm_reveals_it_in_project_panel(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(path!("/dir"), json!({ "qzfolder": { "inner.txt": "" } }))
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project.clone(), cx);

    let revealed: Rc<RefCell<Vec<ProjectEntryId>>> = Rc::default();
    cx.update(|_, cx| {
        let revealed = revealed.clone();
        cx.subscribe(&project, move |_, event, _| {
            if let project::Event::RevealInProjectPanel(entry_id) = event {
                revealed.borrow_mut().push(*entry_id);
            }
        })
        .detach();
    });

    let picker = open_search_everywhere(Some(Tab::Files), &workspace, cx);
    type_query(cx, "qzfolder");
    assert_eq!(entries(&picker, cx), vec!["qzfolder", "qzfolder/inner.txt"]);
    assert_eq!(selected_entry(&picker, cx), "qzfolder");

    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();

    let folder_entry = cx.read(|cx: &App| {
        let worktree = project.read(cx).worktrees(cx).next().unwrap();
        worktree
            .read(cx)
            .entry_for_path(rel_path("qzfolder"))
            .unwrap()
            .id
    });
    assert_eq!(*revealed.borrow(), vec![folder_entry]);
    workspace.read_with(cx, |workspace, cx| {
        assert!(workspace.active_modal::<SearchEverywhere>(cx).is_none());
        assert!(
            workspace.active_item(cx).is_none(),
            "confirming a folder does not open an editor"
        );
    });
}

#[gpui::test]
async fn test_symbol_tabs_filter_by_kind(cx: &mut TestAppContext) {
    init_test(cx);
    let (project, _buffer) = project_with_symbols(
        vec![
            symbol_information("QzWidget", lsp::SymbolKind::CLASS, path!("/dir/test.rs")),
            symbol_information(
                "qz_widget_factory",
                lsp::SymbolKind::FUNCTION,
                path!("/dir/test.rs"),
            ),
        ],
        None,
        cx,
    )
    .await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(Some(Tab::Classes), &workspace, cx);
    type_query(cx, "qzwid");
    assert_eq!(
        entries(&picker, cx),
        vec!["QzWidget"],
        "the Classes tab only lists class-like symbols"
    );

    cx.dispatch_action(Toggle {
        tab: Some(Tab::Symbols),
    });
    settle(cx);
    let mut symbol_entries = entries(&picker, cx);
    symbol_entries.sort();
    assert_eq!(
        symbol_entries,
        vec!["QzWidget", "qz_widget_factory"],
        "the Symbols tab lists every symbol kind"
    );

    cx.dispatch_action(Toggle {
        tab: Some(Tab::All),
    });
    settle(cx);
    assert_eq!(
        entries(&picker, cx),
        vec![
            "# Classes",
            "QzWidget",
            "# Symbols",
            "qz_widget_factory",
            "open in text finder"
        ],
        "the All tab shows classes and the remaining symbols in their own sections"
    );
    picker.read_with(cx, |picker, _| {
        assert!(
            !picker.delegate.include_non_project_items,
            "switching to a different tab does not toggle non-project items"
        );
    });
}

#[gpui::test]
async fn test_stale_symbol_results_are_dropped(cx: &mut TestAppContext) {
    init_test(cx);
    let (project, _buffer) = project_with_symbols(
        vec![symbol_information(
            "QzWidget",
            lsp::SymbolKind::CLASS,
            path!("/dir/test.rs"),
        )],
        Some("qzwid"),
        cx,
    )
    .await;
    let (workspace, cx) = build_workspace(project, cx);
    let picker = open_search_everywhere(Some(Tab::Classes), &workspace, cx);

    let first_search = picker.update_in(cx, |picker, window, cx| {
        picker
            .delegate
            .update_matches("qzwid".to_string(), window, cx)
    });
    cx.run_until_parked();
    let second_search = picker.update_in(cx, |picker, window, cx| {
        picker
            .delegate
            .update_matches("qzmissing".to_string(), window, cx)
    });
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();

    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.query, "qzmissing");
        assert!(
            picker.delegate.results.classes.is_empty(),
            "the slow response for the superseded query must not replace newer results"
        );
        assert!(picker.delegate.entries.is_empty());
    });
    drop(first_search);
    drop(second_search);
}

#[gpui::test]
async fn test_actions_run_on_previously_focused_editor(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let editor = cx.new_window_entity(|window, cx| {
        let mut editor = Editor::single_line(window, cx);
        editor.set_text("abc", window, cx);
        editor
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_item_to_active_pane(Box::new(editor.clone()), None, true, window, cx);
        editor.update(cx, |editor, cx| window.focus(&editor.focus_handle(cx), cx));
    });

    let picker = open_search_everywhere(Some(Tab::Actions), &workspace, cx);
    picker.read_with(cx, |picker, _| {
        assert!(
            picker.delegate.entries.len() > 5,
            "the Actions tab lists all actions for an empty query"
        );
    });
    type_query(cx, "bcksp");
    assert_eq!(selected_entry(&picker, cx), "editor: backspace");

    cx.dispatch_action(menu::Confirm);
    cx.run_until_parked();

    workspace.update(cx, |workspace, cx| {
        assert!(workspace.active_modal::<SearchEverywhere>(cx).is_none());
        assert_eq!(editor.read(cx).text(cx), "ab");
    });
}

#[gpui::test]
async fn test_alt_enter_on_action_opens_keymap_editor_for_it(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let editor = cx.new_window_entity(|window, cx| {
        let mut editor = Editor::single_line(window, cx);
        editor.set_text("abc", window, cx);
        editor
    });
    let requested_keybindings: Rc<RefCell<Vec<String>>> = Rc::default();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_item_to_active_pane(Box::new(editor.clone()), None, true, window, cx);
        editor.update(cx, |editor, cx| window.focus(&editor.focus_handle(cx), cx));
        let requested_keybindings = requested_keybindings.clone();
        workspace.register_action(move |_, action: &zed_actions::ChangeKeybinding, _, _| {
            requested_keybindings
                .borrow_mut()
                .push(action.action.clone());
        });
        cx.notify();
    });
    cx.run_until_parked();

    let picker = open_search_everywhere(Some(Tab::Actions), &workspace, cx);
    type_query(cx, "bcksp");
    assert_eq!(selected_entry(&picker, cx), "editor: backspace");

    bind_shipped_jetbrains_keymaps(cx);
    cx.simulate_keystrokes("alt-enter");
    cx.run_until_parked();

    assert_eq!(
        *requested_keybindings.borrow(),
        vec!["editor::Backspace".to_string()],
        "Alt-Enter on an action opens the keymap editor for it, like IntelliJ's assign shortcut"
    );
    workspace.update(cx, |workspace, cx| {
        assert!(workspace.active_modal::<SearchEverywhere>(cx).is_none());
        assert_eq!(
            editor.read(cx).text(cx),
            "abc",
            "Alt-Enter does not run the action"
        );
    });
}

#[gpui::test]
async fn test_tab_keys_cycle_tabs_and_keep_query(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(None, &workspace, cx);
    type_query(cx, "qz");

    let tab_after = |keystrokes: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(keystrokes);
        settle(cx);
        picker.read_with(cx, |picker, cx| {
            assert_eq!(picker.query(cx), "qz", "switching tabs keeps the query");
            picker.delegate.tab()
        })
    };

    assert_eq!(tab_after("tab", cx), Tab::Classes);
    assert_eq!(tab_after("tab", cx), Tab::Files);
    assert_eq!(tab_after("shift-tab", cx), Tab::Classes);
    assert_eq!(tab_after("shift-tab", cx), Tab::All);
    assert_eq!(
        tab_after("shift-tab", cx),
        Tab::Text,
        "moving back from the first tab wraps to the last one"
    );
    assert_eq!(tab_after("tab", cx), Tab::All);
}

#[gpui::test]
async fn test_toggle_with_tab_preselects_and_repeat_toggles_non_project_items(
    cx: &mut TestAppContext,
) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({
                ".gitignore": "qzignored.txt",
                "qzignored.txt": "",
                "qzvisible.txt": "",
            }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(Some(Tab::Files), &workspace, cx);
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.tab(), Tab::Files);
        assert!(!picker.delegate.include_non_project_items);
    });
    type_query(cx, "qz");
    assert_eq!(entries(&picker, cx), vec!["qzvisible.txt"]);

    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    settle(cx);
    picker.read_with(cx, |picker, _| {
        assert!(
            picker.delegate.include_non_project_items,
            "toggling the active tab again includes non-project items"
        );
        assert_eq!(picker.delegate.tab(), Tab::Files);
    });
    let mut file_entries = entries(&picker, cx);
    file_entries.sort();
    assert_eq!(file_entries, vec!["qzignored.txt", "qzvisible.txt"]);

    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    settle(cx);
    assert_eq!(
        entries(&picker, cx),
        vec!["qzvisible.txt"],
        "toggling again excludes non-project items"
    );
}

#[gpui::test]
async fn test_toggle_without_tab_switches_to_all_before_toggling_non_project_items(
    cx: &mut TestAppContext,
) {
    let app_state = init_test(cx);
    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(Some(Tab::Files), &workspace, cx);

    cx.dispatch_action(Toggle { tab: None });
    settle(cx);
    picker.read_with(cx, |picker, _| {
        assert_eq!(
            picker.delegate.tab(),
            Tab::All,
            "double Shift on another tab switches to the All tab"
        );
        assert!(
            !picker.delegate.include_non_project_items,
            "switching to the All tab does not toggle non-project items"
        );
    });

    cx.dispatch_action(Toggle { tab: None });
    settle(cx);
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.delegate.tab(), Tab::All);
        assert!(
            picker.delegate.include_non_project_items,
            "double Shift on the All tab toggles non-project items"
        );
    });
}

#[gpui::test]
async fn test_text_results_in_text_tab_and_all_tab(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({ "notes.md": "first line\nfind the qzneedle here\n" }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(Some(Tab::Text), &workspace, cx);
    type_query(cx, "qzneedle");
    assert_eq!(
        entries(&picker, cx),
        vec!["notes.md:2", "open in text finder"]
    );

    cx.dispatch_action(Toggle {
        tab: Some(Tab::All),
    });
    settle(cx);
    assert_eq!(
        entries(&picker, cx),
        vec!["notes.md:2", "open in text finder"],
        "the All tab shows text matches, and one section needs no header"
    );
}

#[gpui::test]
async fn test_all_tab_shows_text_matches_even_when_other_sections_are_full(
    cx: &mut TestAppContext,
) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({
                "notes.md": "qzneedle",
                "qzneedle1.txt": "",
                "qzneedle2.txt": "",
                "qzneedle3.txt": "",
                "qzneedle4.txt": "",
                "qzneedle5.txt": "",
                "qzneedle6.txt": "",
                "qzneedle7.txt": "",
            }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(None, &workspace, cx);
    type_query(cx, "qzneedle");
    let all_entries = entries(&picker, cx);
    assert_eq!(all_entries.first().map(String::as_str), Some("# Files"));
    assert!(
        all_entries.iter().any(|entry| entry == "more Files"),
        "the files section is capped and offers a more row: {all_entries:?}"
    );
    assert_eq!(
        &all_entries[all_entries.len() - 3..],
        ["# Text", "notes.md:1", "open in text finder"],
        "text matches are listed after the full files section: {all_entries:?}"
    );
}

#[gpui::test]
async fn test_all_tab_aggregates_files_classes_symbols_actions_and_text(cx: &mut TestAppContext) {
    init_test(cx);
    let (project, _buffer) = project_with_symbols(
        vec![
            symbol_information("BckspWidget", lsp::SymbolKind::CLASS, path!("/dir/test.rs")),
            symbol_information(
                "bcksp_factory",
                lsp::SymbolKind::FUNCTION,
                path!("/dir/test.rs"),
            ),
        ],
        None,
        cx,
    )
    .await;
    project
        .read_with(cx, |project, _| project.fs().clone())
        .as_fake()
        .insert_file(path!("/dir/bcksp_notes.md"), "a bcksp line".into())
        .await;
    cx.run_until_parked();
    let (workspace, cx) = build_workspace(project, cx);
    let editor = cx.new_window_entity(|window, cx| Editor::single_line(window, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_item_to_active_pane(Box::new(editor.clone()), None, true, window, cx);
        editor.update(cx, |editor, cx| window.focus(&editor.focus_handle(cx), cx));
    });

    let picker = open_search_everywhere(None, &workspace, cx);
    type_query(cx, "bcksp");

    let headers = entries(&picker, cx)
        .into_iter()
        .filter(|entry| entry.starts_with("# "))
        .collect::<Vec<_>>();
    assert_eq!(
        headers,
        ["# Classes", "# Files", "# Symbols", "# Actions", "# Text"],
        "every provider contributes a section to the All tab"
    );
}

#[gpui::test]
async fn test_section_navigation_jumps_between_sections(cx: &mut TestAppContext) {
    init_test(cx);
    let (project, _buffer) = project_with_symbols(
        vec![
            symbol_information("QzWidget", lsp::SymbolKind::CLASS, path!("/dir/test.rs")),
            symbol_information(
                "qz_widget_factory",
                lsp::SymbolKind::FUNCTION,
                path!("/dir/test.rs"),
            ),
        ],
        None,
        cx,
    )
    .await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(None, &workspace, cx);
    type_query(cx, "qzwid");
    assert_eq!(selected_entry(&picker, cx), "QzWidget");

    bind_shipped_jetbrains_keymaps(cx);

    cx.simulate_keystrokes("cmd-down");
    assert_eq!(selected_entry(&picker, cx), "qz_widget_factory");
    cx.simulate_keystrokes("cmd-down");
    assert_eq!(
        selected_entry(&picker, cx),
        "open in text finder",
        "the last section is Text"
    );
    cx.simulate_keystrokes("cmd-down");
    assert_eq!(
        selected_entry(&picker, cx),
        "QzWidget",
        "jumping past the last section wraps to the first"
    );
    cx.simulate_keystrokes("cmd-up");
    assert_eq!(selected_entry(&picker, cx), "open in text finder");
    cx.simulate_keystrokes("cmd-up");
    assert_eq!(selected_entry(&picker, cx), "qz_widget_factory");

    cx.simulate_keystrokes("pageup");
    assert_eq!(
        selected_entry(&picker, cx),
        "QzWidget",
        "PageUp jumps to the previous section like IntelliJ's macOS keymap"
    );
    cx.simulate_keystrokes("pagedown");
    assert_eq!(
        selected_entry(&picker, cx),
        "qz_widget_factory",
        "PageDown jumps to the next section like IntelliJ's macOS keymap"
    );
}

#[gpui::test]
async fn test_secondary_confirm_on_text_match_opens_it_in_a_split(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({ "open.md": "", "notes.md": "find the qzneedle here\n" }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project.clone(), cx);
    let worktree_id = project.update(cx, |project, cx| {
        project.worktrees(cx).next().unwrap().read(cx).id()
    });
    workspace
        .update_in(cx, |workspace, window, cx| {
            let path = ProjectPath {
                worktree_id,
                path: rel_path("open.md").into(),
            };
            workspace.open_path(path, None, true, window, cx)
        })
        .await
        .unwrap();

    let picker = open_search_everywhere(Some(Tab::Text), &workspace, cx);
    type_query(cx, "qzneedle");
    assert_eq!(selected_entry(&picker, cx), "notes.md:1");

    cx.dispatch_action(menu::SecondaryConfirm);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();

    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.panes().len(), 2);
    });
}

#[gpui::test]
async fn test_single_file_worktree_preview_points_at_the_file(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(path!("/dir"), json!({ "a.txt": "" })).await;
    fs.insert_tree(path!("/external"), json!({ "notes.txt": "" }))
        .await;
    let project = Project::test(
        app_state.fs.clone(),
        [
            path!("/dir").as_ref(),
            path!("/external/notes.txt").as_ref(),
        ],
        cx,
    )
    .await;
    let (workspace, cx) = build_workspace(project, cx);

    let picker = open_search_everywhere(Some(Tab::Files), &workspace, cx);
    type_query(cx, "notes");
    picker.update(cx, |picker, cx| {
        let delegate = &picker.delegate;
        let path_match = delegate.results.files.first().expect("a file match");
        assert_eq!(
            delegate.abs_path_for_file_match(path_match, cx),
            Some(std::path::PathBuf::from(path!("/external/notes.txt")))
        );
    });
}

pub(crate) fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

pub(crate) fn bounds(cx: &mut VisualTestContext, selector: &str) -> gpui::Bounds<gpui::Pixels> {
    let selector: &'static str = Box::leak(selector.to_string().into_boxed_str());
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

pub(crate) async fn open_over_files(
    files: serde_json::Value,
    cx: &mut TestAppContext,
) -> (
    Entity<Workspace>,
    Entity<Picker<SearchEverywhereDelegate>>,
    &mut VisualTestContext,
) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(path!("/dir"), files)
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);
    let picker = open_search_everywhere(None, &workspace, cx);
    (workspace, picker, cx)
}

#[gpui::test]
async fn the_window_has_the_sizes_of_the_design(cx: &mut TestAppContext) {
    let files = json!({ "button.tsx": "", "button.css": "" });
    let (_, picker, cx) = open_over_files(files, cx).await;
    // The pictures are drawn at the default UI font size.
    cx.update(|_, cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.ui_font_size = Some(15.0.into());
            });
        });
    });
    type_query(cx, "button");
    draw(cx);
    assert_eq!(
        entries(&picker, cx).len(),
        3,
        "a query that matches one section has two files and the text finder row, with no header"
    );

    let surface = bounds(cx, "picker_shell_surface");
    cx.update(|window, _| assert_eq!(window.rem_size(), gpui::px(15.)));
    assert_eq!(surface.size.width, gpui::px(640.));
    let field = bounds(cx, "search_everywhere_field");
    assert_eq!(field.size.height, gpui::px(46.));
    let tabs = bounds(cx, "search_everywhere_tabs");
    assert_eq!(tabs.top(), field.bottom(), "the tabs stand under the field");
    assert_eq!(tabs.size.height, gpui::px(36.));
    let first_tab = bounds(cx, "search_everywhere_tab-0");
    let second_tab = bounds(cx, "search_everywhere_tab-1");
    // Each focus outline reaches 4 px beyond its text on both sides.
    assert_eq!(second_tab.left() - first_tab.right(), gpui::px(14. - 8.));

    let row = bounds(cx, "search_everywhere_row-0");
    let next_row = bounds(cx, "search_everywhere_row-1");
    assert_eq!(row.size.height, gpui::px(30.));
    assert_eq!(next_row.top(), row.bottom());
    assert_eq!(
        row.top() - tabs.bottom(),
        gpui::px(1. + 6.),
        "the line, then 6 px"
    );
    let selected = bounds(cx, "search_everywhere_selected_row");
    assert_eq!(selected.left() - surface.left(), gpui::px(1. + 5.));
    assert_eq!(surface.right() - selected.right(), gpui::px(1. + 5.));

    let last_row = bounds(cx, "search_everywhere_row-2");
    let footer = bounds(cx, "picker_shell_footer");
    assert_eq!(footer.size.height, gpui::px(30.));
    assert_eq!(footer.top() - last_row.bottom(), gpui::px(6.));
}

#[gpui::test]
async fn a_narrow_window_keeps_the_tabs_and_rows_inside(cx: &mut TestAppContext) {
    let files = json!({ "a_very_long_folder_name_for_the_components_of_the_interface": {
        "and_one_more_level_with_a_long_name_as_well": {
            "a_button_component_with_a_name_that_does_not_fit_either.tsx": ""
        }
    } });
    let (_, _, cx) = open_over_files(files, cx).await;
    cx.simulate_resize(gpui::size(gpui::px(420.), gpui::px(600.)));
    type_query(cx, "button");
    draw(cx);
    let surface = bounds(cx, "picker_shell_surface");
    assert!(surface.size.width <= gpui::px(420.), "{surface:?}");
    assert_eq!(
        bounds(cx, "search_everywhere_tab-0").top(),
        bounds(cx, "search_everywhere_tab-1").top(),
        "tabs that fit stand beside each other"
    );
    for selector in [
        "search_everywhere_tab-5",
        "search_everywhere_row-0",
        "search_everywhere_field",
    ] {
        let part = bounds(cx, selector);
        assert!(
            part.left() >= surface.left() && part.right() <= surface.right(),
            "{selector} {part:?} leaves {surface:?}"
        );
    }
    let name = bounds(cx, "search_everywhere_file_name");
    let directory = bounds(cx, "search_everywhere_directory");
    assert!(directory.right() <= surface.right(), "{directory:?}");
    assert!(
        directory.top() >= name.bottom()
            || (directory.top() == name.top() && directory.size.width >= gpui::px(80.)),
        "the folder is shown with room or not at all: {name:?} {directory:?}"
    );
}

#[gpui::test]
async fn beside_a_preview_the_tabs_and_the_box_share_a_row(cx: &mut TestAppContext) {
    let (_, _, cx) = open_over_files(json!({ "button.tsx": "" }), cx).await;
    cx.simulate_resize(gpui::size(gpui::px(1512.), gpui::px(945.)));
    type_query(cx, "button");
    cx.dispatch_action(picker::TogglePreview);
    cx.run_until_parked();
    draw(cx);
    draw(cx);

    let surface = bounds(cx, "picker_shell_surface");
    assert_eq!(surface.size.width, gpui::px(1080.), "the preview is beside");
    let first = bounds(cx, "search_everywhere_tab-0");
    let last = bounds(cx, "search_everywhere_tab-5");
    let checkbox = bounds(cx, "search_everywhere_non_project_items");
    assert_eq!(last.top(), first.top());
    assert_eq!(checkbox.center().y, first.center().y);
    assert!(
        checkbox.left() >= last.right(),
        "{checkbox:?} over {last:?}"
    );
}

#[gpui::test]
async fn opening_and_switching_a_tab_take_one_frame(cx: &mut TestAppContext) {
    let files = json!({ "button.tsx": "" });
    let (_, picker, cx) = open_over_files(files, cx).await;
    for selector in ["search_everywhere_field", "search_everywhere_tabs"] {
        bounds(cx, selector);
    }
    type_query(cx, "button");

    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    // No clock moves: what follows is what the first frame draws.
    draw(cx);
    assert_eq!(entries(&picker, cx), vec!["button.tsx"]);
    bounds(cx, "search_everywhere_row-0");
}

#[gpui::test]
async fn typing_never_blanks_the_list_while_sources_search(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let (project, _buffer) = project_with_symbols(
        vec![symbol_information(
            "zzz_target",
            lsp::SymbolKind::FUNCTION,
            path!("/dir/test.rs"),
        )],
        Some("zzz"),
        cx,
    )
    .await;
    drop(app_state);
    let (workspace, cx) = build_workspace(project, cx);
    let picker = open_search_everywhere(None, &workspace, cx);

    picker.update_in(cx, |picker, window, cx| {
        picker.set_query("test", window, cx)
    });
    cx.run_until_parked();
    settle(cx);
    assert!(entries(&picker, cx).contains(&"test.rs".to_string()));

    picker.update_in(cx, |picker, window, cx| picker.set_query("zzz", window, cx));
    cx.run_until_parked();
    settle(cx);
    draw(cx);
    assert!(
        !entries(&picker, cx).is_empty(),
        "old rows stay until something answers with rows"
    );
    bounds(cx, "search_everywhere_row-0");
    assert!(cx.debug_bounds("picker_shell_empty").is_none());

    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(
        entries(&picker, cx),
        vec!["zzz_target", "open in text finder"]
    );
}

#[gpui::test]
async fn a_query_without_matches_says_so_after_the_search(cx: &mut TestAppContext) {
    let files = json!({ "button.tsx": "" });
    let (_, picker, cx) = open_over_files(files, cx).await;
    type_query(cx, "qqqqqq");
    settle(cx);
    draw(cx);
    assert!(entries(&picker, cx).is_empty());
    bounds(cx, "picker_shell_empty");
    bounds(cx, "picker_shell_footer");
}

#[gpui::test]
async fn a_click_on_include_non_project_items_switches_it(cx: &mut TestAppContext) {
    let files = json!({
        ".gitignore": "qzignored.txt",
        "qzignored.txt": "",
        "qzvisible.txt": "",
    });
    let (workspace, picker, cx) = open_over_files(files, cx).await;
    cx.dispatch_action(Toggle {
        tab: Some(Tab::Files),
    });
    cx.run_until_parked();
    type_query(cx, "qz");
    assert_eq!(entries(&picker, cx), vec!["qzvisible.txt"]);
    draw(cx);

    let checkbox = bounds(cx, "search_everywhere_non_project_items");
    cx.simulate_click(checkbox.center(), gpui::Modifiers::none());
    settle(cx);
    assert!(picker.read_with(cx, |picker, _| picker.delegate.include_non_project_items));
    assert!(
        workspace.read_with(cx, |workspace, cx| {
            workspace.active_modal::<SearchEverywhere>(cx).is_some()
        }),
        "clicking the checkbox must keep the picker open"
    );
    let mut refreshed = entries(&picker, cx);
    refreshed.sort();
    assert_eq!(refreshed, vec!["qzignored.txt", "qzvisible.txt"]);

    type_query(cx, "visible");
    assert_eq!(
        picker.read_with(cx, |picker, cx| picker.query(cx)),
        "qzvisible",
        "typing after the click must still change the query"
    );
    assert_eq!(entries(&picker, cx), vec!["qzvisible.txt"]);
}

#[gpui::test]
async fn test_text_results_show_where_same_named_files_are(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({
                "first": { "sample.txt": "qzneedle\n" },
                "second": { "sample.txt": "qzneedle\n" },
            }),
        )
        .await;
    let project = Project::test(app_state.fs.clone(), [path!("/dir").as_ref()], cx).await;
    let (workspace, cx) = build_workspace(project, cx);

    open_search_everywhere(Some(Tab::Text), &workspace, cx);
    type_query(cx, "qzneedle");

    assert!(
        cx.debug_bounds("text-location:first/sample.txt:1")
            .is_some(),
        "the row names the folder of its file"
    );
    assert!(
        cx.debug_bounds("text-location:second/sample.txt:1")
            .is_some()
    );
}

fn add_active_editor(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<Editor> {
    let editor = cx.new_window_entity(|window, cx| {
        let mut editor = Editor::multi_line(window, cx);
        editor.set_text("abc", window, cx);
        editor
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_item_to_active_pane(Box::new(editor.clone()), None, true, window, cx);
        editor.update(cx, |editor, cx| window.focus(&editor.focus_handle(cx), cx));
    });
    editor
}

fn add_closed_bottom_search_panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = cx.new(|cx| SearchPanel::new(workspace, window, cx));
        workspace.add_panel(panel, window, cx);
    });
    workspace.update_in(cx, |workspace, window, cx| {
        if workspace.bottom_dock().read(cx).is_open() {
            workspace.toggle_dock(DockPosition::Bottom, window, cx);
        }
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn a_click_on_an_action_switch_toggles_once_and_keeps_the_window_open(
    cx: &mut TestAppContext,
) {
    let app_state = init_test(cx);
    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = build_workspace(project, cx);
    let editor = add_active_editor(&workspace, cx);
    let picker = open_search_everywhere(Some(Tab::Actions), &workspace, cx);
    type_query(cx, "toggle soft wrap");
    assert_eq!(selected_entry(&picker, cx), "editor: toggle soft wrap");
    draw(cx);

    let switch = bounds(cx, "search_everywhere_action_switch-0");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(
        matches!(
            editor.read_with(cx, |editor, cx| editor.soft_wrap_mode(cx)),
            editor::SoftWrap::EditorWidth
        ),
        "the switch toggled soft wrap exactly once"
    );
    assert!(
        workspace.read_with(cx, |workspace, cx| workspace
            .active_modal::<SearchEverywhere>(cx)
            .is_some()),
        "clicking the switch keeps the picker open"
    );
    type_query(cx, "line");
    assert_eq!(
        picker.read_with(cx, |picker, cx| picker.query(cx)),
        "toggle soft wrapline",
        "typing after the click still changes the query"
    );
}

#[gpui::test]
async fn toggling_a_dock_with_enter_keeps_search_everywhere_open(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = build_workspace(project, cx);
    add_closed_bottom_search_panel(&workspace, cx);
    let picker = open_search_everywhere(Some(Tab::Actions), &workspace, cx);
    type_query(cx, "toggle bottom dock");
    assert_eq!(selected_entry(&picker, cx), "workspace: toggle bottom dock");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(
        workspace.read_with(cx, |workspace, cx| workspace
            .bottom_dock()
            .read(cx)
            .is_open()),
        "the dock opened exactly once"
    );
    assert!(
        workspace.read_with(cx, |workspace, cx| workspace
            .active_modal::<SearchEverywhere>(cx)
            .is_some()),
        "toggling a dock keeps search everywhere open"
    );
    cx.update(|window, cx| {
        assert!(
            picker.focus_handle(cx).is_focused(window),
            "the query keeps the focus"
        );
    });
    type_query(cx, "left");
    assert_eq!(
        picker.read_with(cx, |picker, cx| picker.query(cx)),
        "toggle bottom dockleft",
        "typing after Enter still changes the query"
    );
}

#[gpui::test]
async fn clicking_a_dock_switch_keeps_search_everywhere_open(cx: &mut TestAppContext) {
    let app_state = init_test(cx);
    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = build_workspace(project, cx);
    add_closed_bottom_search_panel(&workspace, cx);
    let picker = open_search_everywhere(Some(Tab::Actions), &workspace, cx);
    type_query(cx, "toggle bottom dock");
    assert_eq!(selected_entry(&picker, cx), "workspace: toggle bottom dock");
    draw(cx);

    let switch = bounds(cx, "search_everywhere_action_switch-0");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(
        workspace.read_with(cx, |workspace, cx| workspace
            .bottom_dock()
            .read(cx)
            .is_open()),
        "the dock opened exactly once"
    );
    assert!(
        workspace.read_with(cx, |workspace, cx| workspace
            .active_modal::<SearchEverywhere>(cx)
            .is_some()),
        "toggling a dock keeps search everywhere open"
    );
    cx.update(|window, cx| {
        assert!(
            picker.focus_handle(cx).is_focused(window),
            "the query keeps the focus"
        );
    });
    type_query(cx, "left");
    assert_eq!(
        picker.read_with(cx, |picker, cx| picker.query(cx)),
        "toggle bottom dockleft",
        "typing after the click still changes the query"
    );
}
