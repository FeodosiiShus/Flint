use super::*;
use crate::sidebar::tests::TestWindow;
use gpui::{
    AnyWindowHandle, ExternalPaths, Modifiers, TestAppContext, UpdateGlobal as _,
    VisualTestContext, px, size,
};
use serde_json::{Value, json};
use std::time::Duration;
use workspace::{AppState, OpenOptions};

fn init_with_keys(cx: &mut TestAppContext) {
    crate::tests::window::init(cx);
}

fn click_with(cx: &mut VisualTestContext, selector: &str, modifiers: Modifiers) {
    draw(cx);
    let bounds = assert_bounds(cx, selector);
    cx.simulate_click(bounds.center(), modifiers);
    cx.run_until_parked();
    draw(cx);
}

fn prompt(cx: &VisualTestContext) -> (String, String) {
    cx.pending_prompt().expect("a prompt is waiting")
}

fn menu_has(cx: &mut VisualTestContext, entries: &[&str]) {
    for entry in entries {
        assert_bounds(cx, &format!("MENU_ITEM-{entry}"));
    }
}

fn menu_lacks(cx: &mut VisualTestContext, entries: &[&str]) {
    for entry in entries {
        assert!(
            !has_bounds(cx, &format!("MENU_ITEM-{entry}")),
            "{entry} should not be in the menu"
        );
    }
}

fn composer_text(window: &TestWindow) -> String {
    window.view.read_with(&window.cx, |this, cx| {
        this.active_session()
            .expect("the session is active")
            .view
            .read(cx)
            .composer()
            .read(cx)
            .text(cx)
    })
}

fn draw_window(window: &mut TestWindow) {
    window.cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    window.cx.run_until_parked();
}

#[gpui::test]
async fn new_file_in_a_folder_and_new_nested_path_are_created(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    right_click_at(cx, "inspector-tree-src");
    click_at(cx, "MENU_ITEM-New File…");
    draw(cx);
    assert_bounds(cx, "inspector-name-editor");
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_some()));
    cx.simulate_input("added.rs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(
        fs.metadata(&path("src/added.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/added.rs"))
    );

    right_click_at(cx, "inspector-tree-src");
    click_at(cx, "MENU_ITEM-New File…");
    cx.simulate_input("nested/deep/new.rs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        fs.metadata(&path("src/nested/deep/new.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    inspector.read_with(cx, |inspector, _| {
        assert!(inspector.file_actions.edit().is_none());
        let entries = listing(inspector, &path("src"));
        assert!(
            entries.iter().any(|entry| entry == "nested/"),
            "{entries:?}"
        );
        assert!(
            entries.iter().any(|entry| entry == "added.rs"),
            "{entries:?}"
        );
    });
}

#[gpui::test]
async fn empty_and_taken_names_show_why_and_take_nothing(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    right_click_at(cx, "inspector-tree-src");
    click_at(cx, "MENU_ITEM-New File…");
    cx.simulate_input("main.rs");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_bounds(cx, "inspector-name-error");
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_some()));
    assert_eq!(
        fs.load(&path("src/main.rs"))
            .await
            .expect("the file is there"),
        "fn main() {}\n"
    );
    inspector.read_with(cx, |inspector, _| {
        assert_eq!(listing(inspector, &path("src")), ["deep/", "main.rs"]);
    });

    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-name-editor"));
    right_click_at(cx, "inspector-tree-src");
    click_at(cx, "MENU_ITEM-New File…");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_bounds(cx, "inspector-name-error");
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_some()));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-name-editor"));
}

#[gpui::test]
async fn an_absolute_or_escaping_name_is_rejected_not_reinterpreted(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    fs.insert_file(&path("sentinel.ts"), b"known content\n".to_vec())
        .await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    right_click_at(cx, "inspector-tree-src");
    click_at(cx, "MENU_ITEM-New File…");

    for typed in ["/code/app/sentinel.ts", "../sentinel.ts"] {
        cx.simulate_input(typed);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        draw(cx);
        assert_bounds(cx, "inspector-name-error");
        assert!(
            inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_some()),
            "{typed:?} must stay in the editor"
        );
        assert!(
            fs.metadata(&path("src/code/app/sentinel.ts"))
                .await
                .expect("the disk is readable")
                .is_none(),
            "{typed:?} must not be created under src"
        );
        cx.simulate_keystrokes("cmd-a backspace");
        cx.run_until_parked();
    }
    assert_eq!(
        fs.load(&path("sentinel.ts"))
            .await
            .expect("the sentinel is still there"),
        "known content\n"
    );

    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!has_bounds(cx, "inspector-name-editor"));
}

#[gpui::test]
async fn rename_keeps_the_open_tab_and_its_text(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    click_at(cx, "inspector-tree-b.txt");
    cx.run_until_parked();
    assert_eq!(
        inspector.read_with(cx, |inspector, cx| tab_text(inspector, &path("b.txt"), cx)),
        Some("b".to_string())
    );

    cx.simulate_keystrokes("f2");
    draw(cx);
    assert_bounds(cx, "inspector-name-editor");
    cx.simulate_input("renamed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);

    assert!(
        fs.metadata(&path("renamed.txt"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    assert!(
        fs.metadata(&path("b.txt"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
    inspector.read_with(cx, |inspector, cx| {
        assert_eq!(tab_paths(inspector), [path("renamed.txt")]);
        assert_eq!(
            tab_text(inspector, &path("renamed.txt"), cx),
            Some("b".to_string())
        );
        assert_eq!(inspector.active_file(), Some(path("renamed.txt").as_path()));
    });
}

#[gpui::test]
async fn rename_that_only_changes_case_works_on_a_case_insensitive_disk(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    fs.set_case_sensitive(false);
    fs.insert_file(&path("readme"), b"hello".to_vec()).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    click_at(cx, "inspector-tree-readme");
    cx.run_until_parked();
    cx.simulate_keystrokes("f2");
    draw(cx);
    cx.simulate_input("README");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);

    inspector.read_with(cx, |inspector, cx| {
        let entries = listing(inspector, &root());
        assert!(entries.iter().any(|entry| entry == "README"), "{entries:?}");
        assert!(
            !entries.iter().any(|entry| entry == "readme"),
            "{entries:?}"
        );
        assert_eq!(
            tab_text(inspector, &path("README"), cx),
            Some("hello".to_string())
        );
    });
}

#[gpui::test]
async fn trash_asks_first_and_does_nothing_after_cancel(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    click_at(cx, "inspector-tree-b.txt");
    cx.run_until_parked();

    right_click_at(cx, "inspector-tree-b.txt");
    click_at(cx, "MENU_ITEM-Move to Trash");
    let (message, detail) = prompt(cx);
    assert_eq!(message, "Do you want to trash “b.txt”?");
    assert!(detail.is_empty());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    draw(cx);
    assert!(
        fs.metadata(&path("b.txt"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    inspector.read_with(cx, |inspector, _| {
        assert!(
            listing(inspector, &root())
                .iter()
                .any(|entry| entry == "b.txt")
        );
        assert_eq!(tab_paths(inspector), [path("b.txt")]);
    });

    right_click_at(cx, "inspector-tree-b.txt");
    click_at(cx, "MENU_ITEM-Move to Trash");
    assert_eq!(prompt(cx).0, "Do you want to trash “b.txt”?");
    cx.simulate_prompt_answer("Trash");
    cx.run_until_parked();
    draw(cx);
    assert!(
        fs.metadata(&path("b.txt"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
    inspector.read_with(cx, |inspector, _| {
        assert!(
            !listing(inspector, &root())
                .iter()
                .any(|entry| entry == "b.txt")
        );
        assert!(tab_paths(inspector).is_empty());
    });
}

#[gpui::test]
async fn several_rows_are_copied_and_trashed_together(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (_inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    click_with(cx, "inspector-tree-A.md", Modifiers::none());
    click_with(cx, "inspector-tree-b.txt", Modifiers::secondary_key());
    right_click_at(cx, "inspector-tree-A.md");
    click_at(cx, "MENU_ITEM-Copy Path");
    let copied = clipboard_text(cx).expect("the paths are copied");
    let mut copied = copied.lines().map(str::to_string).collect::<Vec<_>>();
    copied.sort();
    assert_eq!(
        copied,
        [
            path("A.md").to_string_lossy().into_owned(),
            path("b.txt").to_string_lossy().into_owned(),
        ]
    );

    click_with(cx, "inspector-tree-A.md", Modifiers::none());
    click_with(cx, "inspector-tree-b.txt", Modifiers::shift());
    right_click_at(cx, "inspector-tree-A.md");
    click_at(cx, "MENU_ITEM-Copy Relative Path");
    let copied = clipboard_text(cx).expect("the paths are copied");
    let mut copied = copied.lines().map(str::to_string).collect::<Vec<_>>();
    copied.sort();
    assert_eq!(copied, ["A.md", "b.txt"]);

    right_click_at(cx, "inspector-tree-A.md");
    click_at(cx, "MENU_ITEM-Move to Trash");
    assert_eq!(prompt(cx).0, "Do you want to trash the following 2 files?");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(
        fs.metadata(&path("A.md"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    right_click_at(cx, "inspector-tree-A.md");
    click_at(cx, "MENU_ITEM-Move to Trash");
    cx.simulate_prompt_answer("Trash");
    cx.run_until_parked();
    assert!(
        fs.metadata(&path("A.md"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
    assert!(
        fs.metadata(&path("b.txt"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
}

#[gpui::test]
async fn menu_entries_suit_the_row(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    fs.remove_file(&path("b.txt"), Default::default())
        .await
        .expect("the file is there");
    let changes = folder_changes(vec![computed_file("b.txt", Some("b"), "")]);
    let (_inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    thread.update(cx, |thread, cx| thread.set_folder_changes(changes, cx));
    cx.run_until_parked();
    draw(cx);
    let reveal = ui::utils::reveal_in_file_manager_label(false);

    right_click_at(cx, "inspector-tree-A.md");
    menu_has(
        cx,
        &[
            "Open",
            "Open in Flint",
            "Add to Message",
            "New File…",
            "New Folder…",
            "Rename…",
            "Duplicate",
            "Move to Trash",
            "Copy Path",
            "Copy Relative Path",
            reveal,
            "Open in Terminal",
        ],
    );
    click_at(cx, "MENU_ITEM-Copy Path");

    right_click_at(cx, "inspector-tree-src");
    menu_lacks(cx, &["Open", "Open in Flint"]);
    menu_has(
        cx,
        &[
            "Add to Message",
            "New File…",
            "New Folder…",
            "Rename…",
            "Duplicate",
            "Move to Trash",
            "Copy Path",
            "Copy Relative Path",
            reveal,
            "Open in Terminal",
        ],
    );
    click_at(cx, "MENU_ITEM-Copy Relative Path");

    right_click_at(cx, "inspector-tree-b.txt");
    menu_has(cx, &["Copy Path", "Copy Relative Path"]);
    menu_lacks(
        cx,
        &[
            "Open",
            "Open in Flint",
            "Add to Message",
            "New File…",
            "New Folder…",
            "Rename…",
            "Duplicate",
            "Move to Trash",
            reveal,
            "Open in Terminal",
        ],
    );
    click_at(cx, "MENU_ITEM-Copy Relative Path");
}

#[gpui::test]
async fn add_to_message_inserts_the_same_text_as_dropping_the_file(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    fs.as_fake()
        .insert_tree(ROOT, json!({"note.txt": "note", "src": {}}))
        .await;
    window.cx.simulate_resize(size(px(1900.), px(900.)));
    let _session = window.add(ROOT, "one");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.click("browse-session-files");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.expect_bounds("inspector-tree-note.txt");

    click_at(&mut window.cx, "thread-composer");
    window.cx.simulate_input("check ");
    let position = assert_bounds(&mut window.cx, "thread-composer").center();
    window.cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: ExternalPaths(vec![path("note.txt")].into()),
    });
    draw(&mut window.cx);
    window
        .cx
        .simulate_event(gpui::FileDropEvent::Submit { position });
    window.cx.run_until_parked();
    let dropped = composer_text(&window);
    assert_eq!(dropped, "check @note.txt ");

    click_at(&mut window.cx, "thread-composer");
    window.cx.simulate_keystrokes("cmd-a backspace");
    window.cx.simulate_input("check ");
    assert_eq!(composer_text(&window), "check ");

    right_click_at(&mut window.cx, "inspector-tree-note.txt");
    click_at(&mut window.cx, "MENU_ITEM-Add to Message");
    assert_eq!(composer_text(&window), dropped);
    window.cx.simulate_input("!");
    assert_eq!(composer_text(&window), "check @note.txt !");
}

#[gpui::test]
async fn unsaved_editor_changes_refuse_rename_and_trash(cx: &mut TestAppContext) {
    let app_state = cx.update(|cx| {
        let app_state = AppState::test(cx);
        cx.set_global(db::AppDatabase::test_new());
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        workspace::init(app_state.clone(), cx);
        crate::init(cx);
        AppState::set_global(app_state.clone(), cx);
        app_state
    });
    app_state
        .fs
        .as_fake()
        .insert_tree(ROOT, json!({"a.rs": "a\n"}))
        .await;
    let editor_window = cx
        .update(|cx| {
            workspace::open_paths(
                &[root(), path("a.rs")],
                app_state.clone(),
                OpenOptions::default(),
                cx,
            )
        })
        .await
        .expect("the file opens")
        .window;
    editor_window
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().clone();
            workspace.update(cx, |workspace, cx| {
                if let Some(item) = workspace.active_item(cx) {
                    window.focus(&item.item_focus_handle(cx), cx);
                }
            });
        })
        .expect("the editor is open");
    let editor: AnyWindowHandle = editor_window.into();
    cx.run_until_parked();
    cx.update(|cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(workspace::AutosaveSetting::Off);
            });
        });
    });
    VisualTestContext::from_window(editor, cx).simulate_input("typed ");
    cx.run_until_parked();

    let mut window = TestWindow::open(app_state.clone(), cx);
    window.cx.simulate_resize(size(px(1900.), px(900.)));
    window.draw();
    let _session = window.add(ROOT, "one");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.click("browse-session-files");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.expect_bounds("inspector-tree-a.rs");

    right_click_at(&mut window.cx, "inspector-tree-a.rs");
    click_at(&mut window.cx, "MENU_ITEM-Rename…");
    let (message, _) = prompt(&mut window.cx);
    assert!(message.contains("unsaved changes"), "{message}");
    window.cx.simulate_prompt_answer("OK");
    window.cx.run_until_parked();
    draw_window(&mut window);
    let inspector = window
        .view
        .read_with(&window.cx, |this, cx| {
            this.active_session()
                .expect("the session is active")
                .view
                .read(cx)
                .review_panel()
                .cloned()
        })
        .expect("the review is open");
    assert!(inspector.read_with(&window.cx, |inspector, _| {
        inspector.file_actions.edit().is_none()
    }));

    right_click_at(&mut window.cx, "inspector-tree-a.rs");
    click_at(&mut window.cx, "MENU_ITEM-Move to Trash");
    let (message, _) = prompt(&mut window.cx);
    assert!(message.contains("unsaved changes"), "{message}");
    window.cx.simulate_prompt_answer("OK");
    window.cx.run_until_parked();
    assert!(
        app_state
            .fs
            .metadata(&path("a.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
}

fn sent_prompts(window: &TestWindow) -> usize {
    window
        .launcher
        .agent()
        .received_methods()
        .into_iter()
        .filter(|method| method == "session/prompt")
        .count()
}

async fn open_full_window(cx: &mut TestAppContext, tree: Value) -> (TestWindow, Entity<Inspector>) {
    let mut window = TestWindow::new(cx);
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| AppState::set_global(app_state, cx));
    fs.as_fake().insert_tree(ROOT, tree).await;
    window.cx.simulate_resize(size(px(1900.), px(900.)));
    let _session = window.add(ROOT, "one");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    window.click("browse-session-files");
    window
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    window.draw();
    let inspector = window
        .view
        .read_with(&window.cx, |this, cx| {
            this.active_session()
                .expect("the session is active")
                .view
                .read(cx)
                .review_panel()
                .cloned()
        })
        .expect("the review is open");
    (window, inspector)
}

#[gpui::test]
async fn renaming_from_search_and_changed_only_shows_the_field_and_keeps_text_out_of_the_message(
    cx: &mut TestAppContext,
) {
    let (mut window, inspector) = open_full_window(
        cx,
        json!({"src": {"main.rs": "fn main() {}\n"}, "notes.md": "notes\n"}),
    )
    .await;
    let fs = window.app_state.fs.clone();
    window.expect_bounds("inspector-tree-notes.md");

    click_at(&mut window.cx, "inspector-find-file");
    window.cx.simulate_input("notes");
    window.cx.run_until_parked();
    draw(&mut window.cx);
    right_click_at(&mut window.cx, "inspector-tree-notes.md");
    click_at(&mut window.cx, "MENU_ITEM-Rename…");
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-name-editor");
    let prompts_before = sent_prompts(&window);
    window.cx.simulate_input("renamed");
    window.cx.simulate_keystrokes("enter");
    window.cx.run_until_parked();
    draw_window(&mut window);

    assert!(
        fs.metadata(&path("renamed.md"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    assert!(
        fs.metadata(&path("notes.md"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
    assert_eq!(composer_text(&window), "");
    assert_eq!(sent_prompts(&window), prompts_before);

    click_at(&mut window.cx, "inspector-tree-renamed.md");
    window.cx.run_until_parked();
    draw_window(&mut window);
    assert_eq!(
        inspector.read_with(&window.cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("renamed.md"))
    );

    let thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .clone()
    });
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_folder_changes(
            folder_changes(vec![computed_file("src/main.rs", Some("old\n"), "new\n")]),
            cx,
        );
    });
    window.cx.run_until_parked();
    draw_window(&mut window);
    click_at(&mut window.cx, "inspector-changed-only");
    right_click_at(&mut window.cx, "inspector-tree-main.rs");
    click_at(&mut window.cx, "MENU_ITEM-Rename…");
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "inspector-name-editor");
    assert!(
        inspector.read_with(&window.cx, |inspector, _| inspector
            .file_tree
            .settings
            .is_changed_only()),
        "Changed Files Only stays on while a changed file is renamed from it"
    );
    window.cx.simulate_input("engine");
    window.cx.simulate_keystrokes("enter");
    window.cx.run_until_parked();
    draw_window(&mut window);
    assert!(
        fs.metadata(&path("src/engine.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    assert!(
        fs.metadata(&path("src/main.rs"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
}

#[gpui::test]
async fn selection_commands_use_the_focused_row_and_forget_removed_paths(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    for name in ["p.rs", "q.rs", "r.rs"] {
        fs.insert_file(&path(name), b"".to_vec()).await;
    }
    let (_, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    click_with(cx, "inspector-tree-r.rs", Modifiers::none());
    click_with(cx, "inspector-tree-p.rs", Modifiers::secondary_key());
    click_with(cx, "inspector-tree-q.rs", Modifiers::secondary_key());
    cx.simulate_keystrokes("f2");
    draw(cx);
    assert_bounds(cx, "inspector-name-editor");
    cx.simulate_input("renamed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(
        fs.metadata(&path("renamed.rs"))
            .await
            .expect("the disk is readable")
            .is_some(),
        "F2 renames the focused row, not the first mark in sorted order"
    );
    assert!(
        fs.metadata(&path("p.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    assert!(
        fs.metadata(&path("r.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    assert!(
        fs.metadata(&path("q.rs"))
            .await
            .expect("the disk is readable")
            .is_none()
    );

    click_with(cx, "inspector-tree-A.md", Modifiers::none());
    click_with(cx, "inspector-tree-b.txt", Modifiers::secondary_key());
    cx.simulate_keystrokes("cmd-backspace");
    draw(cx);
    assert_eq!(prompt(cx).0, "Do you want to trash the following 2 files?");
    cx.simulate_prompt_answer("Trash");
    cx.run_until_parked();
    draw(cx);
    assert!(
        fs.metadata(&path("A.md"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
    assert!(
        fs.metadata(&path("b.txt"))
            .await
            .expect("the disk is readable")
            .is_none()
    );
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    draw(cx);
    cx.simulate_keystrokes("cmd-backspace");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(prompt(cx).0, "Do you want to trash “Docs”?");
    cx.simulate_prompt_answer("Trash");
    cx.run_until_parked();
    draw(cx);
    assert!(
        fs.metadata(&path("Docs"))
            .await
            .expect("the disk is readable")
            .is_none()
    );

    click_with(cx, "inspector-tree-r.rs", Modifiers::none());
    click_with(cx, "inspector-tree-r.rs", Modifiers::secondary_key());
    cx.simulate_keystrokes("cmd-backspace");
    cx.run_until_parked();
    draw(cx);
    assert!(
        !cx.has_pending_prompt(),
        "cmd-click on the only selected row leaves nothing to trash"
    );
    assert!(
        fs.metadata(&path("r.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
}

#[gpui::test]
async fn new_and_renamed_items_are_revealed_and_selected(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    right_click_at(cx, "inspector-tree-src");
    click_at(cx, "MENU_ITEM-New File…");
    draw(cx);
    cx.simulate_input("added.rs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-added.rs");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("src/added.rs"))
    );

    right_click_at(cx, "inspector-tree-Docs");
    click_at(cx, "MENU_ITEM-New Folder…");
    draw(cx);
    cx.simulate_input("folder");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-folder");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("Docs/folder"))
    );

    right_click_at(cx, "inspector-tree-b.txt");
    click_at(cx, "MENU_ITEM-Rename…");
    draw(cx);
    cx.simulate_input("nested/renamed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-nested");
    assert_bounds(cx, "inspector-tree-renamed.txt");
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        Some(path("nested/renamed.txt"))
    );
}

#[gpui::test]
async fn renaming_an_open_folder_keeps_it_and_its_open_subfolders_open(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    fs.create_dir(&path("Docs/sub"))
        .await
        .expect("the subfolder is created");
    fs.insert_file(&path("Docs/sub/deep.rs"), b"fn deep() {}\n".to_vec())
        .await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);
    click_at(cx, "inspector-tree-Docs");
    click_at(cx, "inspector-tree-sub");
    assert_bounds(cx, "inspector-tree-deep.rs");

    right_click_at(cx, "inspector-tree-Docs");
    click_at(cx, "MENU_ITEM-Rename…");
    draw(cx);
    cx.simulate_input("Manual");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-Manual");
    assert_bounds(cx, "inspector-tree-sub");
    assert_bounds(cx, "inspector-tree-deep.rs");
    inspector.read_with(cx, |inspector, _| {
        assert!(inspector.file_tree.listings.is_expanded(&path("Manual")));
        assert!(
            inspector
                .file_tree
                .listings
                .is_expanded(&path("Manual/sub"))
        );
    });
}

#[gpui::test]
async fn the_arrow_keys_work_after_rename_and_escape(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    click_at(cx, "inspector-tree-b.txt");
    cx.simulate_keystrokes("f2");
    draw(cx);
    cx.simulate_input("renamed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.update(|window, cx| { inspector.read(cx).file_tree.focus_handle.is_focused(window) })
    );
    let focused = inspector.read_with(cx, |inspector, _| {
        inspector
            .file_tree
            .selection
            .focused()
            .map(Path::to_path_buf)
    });
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_ne!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        focused
    );

    click_at(cx, "inspector-tree-A.md");
    cx.simulate_keystrokes("f2");
    draw(cx);
    cx.simulate_input("x");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    draw(cx);
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_none()));
    assert!(
        cx.update(|window, cx| { inspector.read(cx).file_tree.focus_handle.is_focused(window) })
    );
    let focused = inspector.read_with(cx, |inspector, _| {
        inspector
            .file_tree
            .selection
            .focused()
            .map(Path::to_path_buf)
    });
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_ne!(
        inspector.read_with(cx, |inspector, _| inspector
            .file_tree
            .selection
            .focused
            .clone()),
        focused
    );
}

#[gpui::test]
async fn a_trashed_file_leaves_an_open_search(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);
    click_at(cx, "inspector-find-file");
    cx.simulate_input("b.txt");
    cx.run_until_parked();
    draw(cx);
    assert_bounds(cx, "inspector-tree-b.txt");

    right_click_at(cx, "inspector-tree-b.txt");
    click_at(cx, "MENU_ITEM-Move to Trash");
    cx.simulate_prompt_answer("Trash");
    cx.run_until_parked();
    draw(cx);
    assert!(
        !has_bounds(cx, "inspector-tree-b.txt"),
        "the trashed file leaves the search results"
    );
    assert!(!inspector.read_with(cx, |inspector, _| {
        inspector
            .file_tree
            .filter
            .results
            .iter()
            .any(|result| result.path == path("b.txt"))
    }));
}

#[gpui::test]
async fn hiding_the_tree_keeps_the_keyboard_in_the_panel(cx: &mut TestAppContext) {
    let (mut window, inspector) =
        open_full_window(cx, json!({"note.txt": "note", "other.txt": "other"})).await;
    window.click("inspector-tree-note.txt");
    window.cx.run_until_parked();
    window.draw();
    assert_eq!(
        inspector.read_with(&window.cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("note.txt"))
    );

    window.click("inspector-hide-tree");
    window.press("cmd-w");
    window.cx.run_until_parked();
    window.draw();
    assert!(
        window
            .view
            .read_with(&window.cx, |this, _| this.active_session().is_some()),
        "the session stays open"
    );
    assert!(
        inspector.read_with(&window.cx, |inspector, _| inspector.active_file().is_none()),
        "the tab closes"
    );
}

#[gpui::test]
async fn a_deleted_folders_menu_leaves_out_what_cannot_work(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs, None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);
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

    right_click_at(cx, "inspector-tree-gone");
    menu_lacks(
        cx,
        &[
            "Open",
            "Open in Flint",
            "Add to Message",
            "New File…",
            "New Folder…",
            "Rename…",
            "Duplicate",
            "Move to Trash",
            ui::utils::reveal_in_file_manager_label(false),
            "Open in Terminal",
        ],
    );
    menu_has(cx, &["Copy Path", "Copy Relative Path"]);
}

#[test]
fn names_that_differ_only_in_case_are_the_same_file_in_every_language() {
    assert!(
        crate::inspector::file_actions::helpers::same_path_ignoring_case(
            &path("über.txt"),
            &path("Über.txt")
        )
    );
    assert!(
        !crate::inspector::file_actions::helpers::same_path_ignoring_case(
            &path("über.txt"),
            &path("uber.txt")
        )
    );
}

#[gpui::test]
async fn a_failed_folder_duplicate_removes_what_it_copied(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    fs.create_dir(&path("Docs/a"))
        .await
        .expect("the folder a is created");
    fs.create_dir(&path("Docs/b"))
        .await
        .expect("the folder b is created");
    fs.insert_file(&path("Docs/a/one.txt"), b"one".to_vec())
        .await;
    fs.insert_file(&path("Docs/b/two.txt"), b"two".to_vec())
        .await;
    let hook_fs = fs.clone();
    fs.before_read_dir(
        path("Docs/b"),
        Box::pin(async move {
            hook_fs
                .remove_file(&path("Docs/a/one.txt"), Default::default())
                .await
                .expect("the hook removes the file");
        }),
    );
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();
    draw(cx);

    right_click_at(cx, "inspector-tree-Docs");
    click_at(cx, "MENU_ITEM-Duplicate");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(prompt(cx).0, "Could not duplicate");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    draw(cx);
    assert!(
        !fs.path_exists(&path("Docs copy")),
        "the partial copy is removed"
    );
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_none()));
}

#[gpui::test]
async fn file_actions_run_the_tree_menus_and_the_name_field(cx: &mut TestAppContext) {
    init_with_keys(cx);
    let fs = project_fs(cx).await;
    let (inspector, cx) = open_inspector(fs.clone(), None, cx);
    cx.simulate_resize(size(px(1400.), px(760.)));
    cx.run_until_parked();

    right_click_at(cx, "inspector-tree-src");
    click_at(cx, "MENU_ITEM-New File…");
    draw(cx);
    assert_bounds(cx, "inspector-name-editor");
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_some()));

    cx.simulate_input("via_actions.rs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    assert!(
        fs.metadata(&path("src/via_actions.rs"))
            .await
            .expect("the disk is readable")
            .is_some()
    );
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector
            .active_file()
            .map(Path::to_path_buf)),
        Some(path("src/via_actions.rs"))
    );
    assert!(inspector.read_with(cx, |inspector, _| inspector.file_actions.edit().is_none()));
}
