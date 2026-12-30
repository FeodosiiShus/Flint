use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use chrono::Utc;
use gpui::{Focusable as _, Role, TestAppContext, px, size};
use serde_json::json;
use workspace::AppState;

use crate::{
    CheckoutMode, Harness,
    acp::AgentCommand,
    sidebar::{
        ListEntry,
        tests::{TestWindow, silent_agent},
    },
    tests::window::{init, open},
    thread_store::{ThreadId, ThreadMetadata, ThreadStore},
};

const REPOSITORY: &str = "/code/app";
const WORKTREE: &str = "/code/trees/feature_wt-one";
const OTHER_REPOSITORY: &str = "/code/lib";
const SUBFOLDER: &str = "/code/app/src";
const NESTED_REPOSITORY: &str = "/code/app/nested";
const NESTED_FOLDER: &str = "/code/app/nested/src";
const LIB_WORKTREE: &str = "/code/trees/lib-one";
const BARE_REPOSITORY: &str = "/code/bare.git";
const BARE_WORKTREE: &str = "/code/trees/bare-one";

async fn repository_with_worktree(cx: &mut TestAppContext) -> Arc<AppState> {
    let app_state = init(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree(REPOSITORY, json!({".git": {}, "a.rs": "one\n"}))
        .await;
    fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
    fs.insert_tree(OTHER_REPOSITORY, json!({".git": {}, "lib.rs": "one\n"}))
        .await;
    fs.insert_branches(Path::new("/code/lib/.git"), &["trunk"]);
    fs.insert_tree(WORKTREE, json!({"a.rs": "one\n"})).await;
    fs.add_linked_worktree_for_repo(
        Path::new("/code/app/.git"),
        true,
        git::repository::Worktree {
            path: PathBuf::from(WORKTREE),
            ref_name: Some("refs/heads/topic".into()),
            sha: "deadbeef".into(),
            is_main: false,
            is_bare: false,
        },
    )
    .await;
    let committed = [("a.rs", "one\n".to_string())];
    let dot_git = Path::new(REPOSITORY).join(".git");
    fs.set_head_and_index_for_repo(&dot_git, &committed);
    fs.set_head_for_repo(&dot_git, &committed, "first");
    let worktree_dot_git = Path::new(WORKTREE).join(".git");
    fs.set_head_and_index_for_repo(&worktree_dot_git, &committed);
    fs.set_head_for_repo(&worktree_dot_git, &committed, "first");
    app_state
}

fn store_session(
    cx: &mut TestAppContext,
    project: &str,
    directory: &str,
    branch: Option<&str>,
    is_linked_worktree: bool,
    title: &str,
) -> ThreadId {
    let now = Utc::now();
    let id = cx.update(|cx| {
        let store = ThreadStore::global(cx);
        store.update(cx, |store, cx| {
            let id = ThreadId::new();
            store.save(
                ThreadMetadata {
                    id,
                    session_id: "stored-session".into(),
                    harness: Harness::KiroCli,
                    title: Some(title.into()),
                    title_override: None,
                    project: Path::new(project).into(),
                    directory: PathBuf::from(directory),
                    branch: branch.map(Into::into),
                    is_linked_worktree,
                    created_at: now,
                    interacted_at: now,
                    archived: false,
                    choices: Vec::new(),
                    draft: None,
                    lines_added: 0,
                    lines_removed: 0,
                },
                cx,
            );
            id
        })
    });
    cx.run_until_parked();
    id
}

fn store_worktree_session(cx: &mut TestAppContext) -> ThreadId {
    store_session(
        cx,
        WORKTREE,
        WORKTREE,
        Some("topic"),
        true,
        "stored worktree session",
    )
}

fn open_window_unsettled(
    app_state: Arc<AppState>,
    folders: Vec<PathBuf>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let launcher = silent_agent();
    let (view, cx) = open(app_state.clone(), folders, launcher.clone(), cx);
    TestWindow {
        app_state,
        view,
        launcher,
        cx,
    }
}

fn open_window(
    app_state: Arc<AppState>,
    folders: Vec<PathBuf>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let mut window = open_window_unsettled(app_state, folders, cx);
    window.cx.simulate_resize(size(px(1200.), px(800.)));
    window.draw();
    settle(&mut window);
    for _ in 0..20 {
        let loaded = window
            .view
            .read_with(&window.cx, |this, _| this.checkouts_folder.is_some());
        if loaded {
            break;
        }
        window
            .cx
            .executor()
            .advance_clock(Duration::from_millis(10));
        window.cx.run_until_parked();
    }
    window.draw();
    window
}

fn settle(window: &mut TestWindow) {
    for _ in 0..3 {
        window.cx.run_until_parked();
        window.cx.executor().advance_clock(Duration::from_secs(4));
    }
    window.cx.run_until_parked();
    window.draw();
}

fn install_kiro(window: &mut TestWindow) {
    window.view.update_in(&mut window.cx, |this, _, _| {
        this.installed = vec![(
            Harness::KiroCli,
            Some(AgentCommand {
                program: PathBuf::from("/bin/kiro-cli"),
                arguments: vec!["acp".to_string()],
                environment: Vec::new(),
            }),
        )];
        this.selected_harness = Harness::KiroCli;
    });
}

fn focus_prompt(window: &mut TestWindow) {
    window.view.update_in(&mut window.cx, |this, window, cx| {
        window.focus(&this.prompt_editor.focus_handle(cx), cx);
    });
    window.cx.run_until_parked();
}

fn choose_folder(window: &mut TestWindow, folder: &str) {
    window.view.update_in(&mut window.cx, |this, _, cx| {
        this.select_folder(PathBuf::from(folder), cx);
    });
    settle(window);
}

fn start_local_session(window: &mut TestWindow, prompt: &str) -> ThreadId {
    install_kiro(window);
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.set_checkout_mode(CheckoutMode::Local, None, window, cx);
    });
    focus_prompt(window);
    window.type_text(prompt);
    window.press("cmd-enter");
    settle(window);
    window.active().expect("a local session started")
}

fn start_worktree_session(window: &mut TestWindow, prompt: &str, branch: &str) -> ThreadId {
    install_kiro(window);
    focus_prompt(window);
    window.type_text(prompt);
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx);
    });
    settle(window);
    let form = window.view.read_with(&window.cx, |this, _| {
        this.worktree_form
            .clone()
            .expect("New worktree shows the form")
    });
    form.update_in(&mut window.cx, |form, window, cx| {
        form.branch_name_editor()
            .update(cx, |editor, cx| editor.set_text(branch, window, cx));
    });
    window.press("cmd-enter");
    settle(window);
    window.active().expect("a worktree session started")
}

fn sidebar_groups(window: &mut TestWindow) -> Vec<(String, Vec<ThreadId>)> {
    settle(window);
    let sidebar = window.sidebar();
    sidebar.read_with(&window.cx, |sidebar, _| {
        let mut groups = Vec::<(String, Vec<ThreadId>)>::new();
        for entry in &sidebar.entries {
            match entry {
                ListEntry::ProjectHeader(header) => {
                    groups.push((header.label.to_string(), Vec::new()));
                }
                ListEntry::Session(session) => {
                    if let Some((_, sessions)) = groups.last_mut() {
                        sessions.push(session.summary.id);
                    }
                }
                ListEntry::ShowMore(_) => {}
            }
        }
        groups
    })
}

fn assert_tooltip_names(window: &mut TestWindow, id: ThreadId, expected: &str) {
    window.cx.update(|_, cx| cx.set_reduce_motion(true));
    window.hover(&format!("agent-session-row-{id}"));
    window.cx.executor().advance_clock(Duration::from_secs(2));
    window.cx.run_until_parked();
    window.draw();
    assert!(
        window.bounds("thread-item-tooltip").is_some(),
        "the row shows its tooltip"
    );
    let texts = window.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .flat_map(|node| {
                [
                    node.label().map(str::to_string),
                    node.value().map(str::to_string),
                ]
            })
            .flatten()
            .collect::<Vec<_>>()
    });
    assert!(
        texts.iter().any(|text| text.contains(expected)),
        "the tooltip names the worktree {expected}: {texts:?}"
    );
}

#[gpui::test]
async fn sessions_of_all_worktrees_are_under_the_repository(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let mut window = open_window(app_state, vec![PathBuf::from(WORKTREE)], cx);

    let first = start_worktree_session(&mut window, "first", "another-branch");

    window.press("cmd-n");
    settle(&mut window);
    choose_folder(&mut window, WORKTREE);
    let second = start_local_session(&mut window, "second");

    window.press("cmd-n");
    settle(&mut window);
    choose_folder(&mut window, REPOSITORY);
    let third = start_local_session(&mut window, "third");

    let groups = sidebar_groups(&mut window);
    assert_eq!(
        groups.len(),
        1,
        "the sessions of one repository share one group: {groups:?}"
    );
    assert_eq!(groups[0].0, "app", "the group has the repository's name");
    let mut shown = groups[0].1.clone();
    shown.sort();
    let mut expected = vec![first, second, third];
    expected.sort();
    assert_eq!(shown, expected, "all sessions are in the repository group");

    assert_tooltip_names(&mut window, first, "another-branch");
    assert_tooltip_names(&mut window, second, "feature_wt-one");
}

#[gpui::test]
async fn the_new_worktree_form_names_the_repository(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let mut window = open_window(
        app_state,
        vec![PathBuf::from(WORKTREE), PathBuf::from(OTHER_REPOSITORY)],
        cx,
    );

    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx);
    });
    settle(&mut window);

    let form = window.view.read_with(&window.cx, |this, _| {
        this.worktree_form
            .clone()
            .expect("New worktree shows the form")
    });
    form.read_with(&window.cx, |form, _| {
        assert_eq!(
            form.repository().map(|repository| repository.name.as_ref()),
            Some("app"),
            "the Repository field names the repository, not the worktree folder"
        );
        let names = form
            .repositories()
            .iter()
            .map(|repository| repository.name.as_ref())
            .collect::<Vec<_>>();
        assert!(names.contains(&"app"), "{names:?}");
        assert!(names.contains(&"lib"), "{names:?}");
        assert!(!names.contains(&"feature_wt-one"), "{names:?}");
    });

    let field = window.cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter(|node| node.role() == Role::ComboBox)
            .find_map(|node| node.value().or(node.label()).map(str::to_string))
    });
    assert_eq!(
        field.as_deref(),
        Some("app"),
        "the Repository field shows the repository's name"
    );
}

#[gpui::test]
async fn pre_existing_sessions_in_a_worktree_are_under_the_repository(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let id = store_worktree_session(cx);
    let mut window = open_window(app_state, vec![PathBuf::from(WORKTREE)], cx);
    settle(&mut window);

    assert_eq!(
        window.rows(),
        ["app", "  stored worktree session"],
        "a stored session from a worktree folder is grouped under the repository"
    );
    let project = window.view.read_with(&window.cx, |this, cx| {
        this.store
            .read(cx)
            .entry(id)
            .map(|thread| thread.project.clone())
    });
    assert_eq!(
        project.as_deref(),
        Some(Path::new(WORKTREE)),
        "the stored session keeps its worktree folder"
    );
    assert_tooltip_names(&mut window, id, "feature_wt-one");
}

#[gpui::test]
async fn a_session_in_a_subfolder_keeps_its_folder_but_groups_under_the_repository(
    cx: &mut TestAppContext,
) {
    let app_state = repository_with_worktree(cx).await;
    app_state
        .fs
        .as_fake()
        .insert_tree(SUBFOLDER, json!({"main.rs": "one\n"}))
        .await;
    let mut window = open_window(app_state, vec![PathBuf::from(SUBFOLDER)], cx);
    let id = start_local_session(&mut window, "in subfolder");
    let groups = sidebar_groups(&mut window);
    assert_eq!(groups.len(), 1, "one repository group: {groups:?}");
    assert_eq!(groups[0].0, "app");
    assert_eq!(groups[0].1, vec![id]);
    let (project, stored) = window.view.read_with(&window.cx, |this, cx| {
        let project = this.session(id).map(|session| session.project.clone());
        let stored = this
            .store
            .read(cx)
            .entry(id)
            .map(|thread| thread.project.clone());
        (project, stored)
    });
    assert_eq!(
        project.as_deref(),
        Some(Path::new(SUBFOLDER)),
        "the live session keeps the chosen subfolder"
    );
    assert_eq!(
        stored.as_deref(),
        Some(Path::new(SUBFOLDER)),
        "the stored session keeps the chosen subfolder"
    );
    window.press("cmd-n");
    settle(&mut window);
    let selected = window
        .view
        .read_with(&window.cx, |this, _| this.selected_folder.clone());
    assert_eq!(
        selected,
        Some(PathBuf::from(SUBFOLDER)),
        "cmd-N keeps the chosen subfolder"
    );
}

#[gpui::test]
async fn a_stored_session_in_a_nested_repository_keeps_the_nested_group(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let fs = app_state.fs.as_fake();
    fs.insert_tree(
        NESTED_REPOSITORY,
        json!({".git": {}, "src": {"main.rs": "one\n"}}),
    )
    .await;
    let nested_dot_git = Path::new(NESTED_REPOSITORY).join(".git");
    fs.insert_branches(&nested_dot_git, &["main"]);
    let committed = [("src/main.rs", "one\n".to_string())];
    fs.set_head_and_index_for_repo(&nested_dot_git, &committed);
    fs.set_head_for_repo(&nested_dot_git, &committed, "first");
    let mut window = open_window(app_state, vec![PathBuf::from(REPOSITORY)], cx);
    let id = store_session(
        cx,
        NESTED_FOLDER,
        NESTED_FOLDER,
        None,
        false,
        "nested session",
    );
    settle(&mut window);
    assert_eq!(
        window.rows(),
        ["nested", "  nested session"],
        "a nested repository is not grouped under the outer repository"
    );
    let project = window.view.read_with(&window.cx, |this, cx| {
        this.store
            .read(cx)
            .entry(id)
            .map(|thread| thread.project.clone())
    });
    assert_eq!(
        project.as_deref(),
        Some(Path::new(NESTED_FOLDER)),
        "the nested session keeps its folder"
    );
}

#[gpui::test]
async fn picking_a_worktree_folder_in_the_form_keeps_that_folder(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let fs = app_state.fs.as_fake();
    fs.insert_branches(Path::new("/code/lib/.git"), &["trunk", "topic2"]);
    fs.insert_tree(LIB_WORKTREE, json!({"lib.rs": "one\n"}))
        .await;
    fs.add_linked_worktree_for_repo(
        Path::new("/code/lib/.git"),
        true,
        git::repository::Worktree {
            path: PathBuf::from(LIB_WORKTREE),
            ref_name: Some("refs/heads/topic2".into()),
            sha: "deadbeef".into(),
            is_main: false,
            is_bare: false,
        },
    )
    .await;
    let committed = [("lib.rs", "one\n".to_string())];
    let lib_worktree_dot_git = Path::new(LIB_WORKTREE).join(".git");
    fs.set_head_and_index_for_repo(&lib_worktree_dot_git, &committed);
    fs.set_head_for_repo(&lib_worktree_dot_git, &committed, "first");
    let mut window = open_window(
        app_state,
        vec![PathBuf::from(WORKTREE), PathBuf::from(LIB_WORKTREE)],
        cx,
    );
    window.view.update_in(&mut window.cx, |this, window, cx| {
        this.set_checkout_mode(CheckoutMode::NewWorktree, None, window, cx);
    });
    settle(&mut window);
    let form = window.view.read_with(&window.cx, |this, _| {
        this.worktree_form
            .clone()
            .expect("New worktree shows the form")
    });
    form.read_with(&window.cx, |form, _| {
        assert_eq!(
            form.repository().map(|repository| repository.name.as_ref()),
            Some("app")
        );
    });
    choose_folder(&mut window, LIB_WORKTREE);
    let selected = window
        .view
        .read_with(&window.cx, |this, _| this.selected_folder.clone());
    assert_eq!(
        selected,
        Some(PathBuf::from(LIB_WORKTREE)),
        "picking another repository's worktree folder keeps that folder"
    );
    form.read_with(&window.cx, |form, _| {
        assert_eq!(
            form.repository().map(|repository| repository.name.as_ref()),
            Some("lib"),
            "the form follows the chosen folder's repository"
        );
    });
}

#[gpui::test]
async fn a_worktree_of_a_bare_repository_keeps_its_folder(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let fs = app_state.fs.as_fake();
    fs.insert_tree(BARE_REPOSITORY, json!({})).await;
    fs.insert_tree(BARE_WORKTREE, json!({"a.rs": "one\n"}))
        .await;
    fs.add_linked_worktree_for_repo(
        Path::new(BARE_REPOSITORY),
        true,
        git::repository::Worktree {
            path: PathBuf::from(BARE_WORKTREE),
            ref_name: Some("refs/heads/topic".into()),
            sha: "deadbeef".into(),
            is_main: false,
            is_bare: false,
        },
    )
    .await;
    let bare_root =
        crate::repository_root::checkout_root(fs.as_ref(), Path::new(BARE_WORKTREE)).await;
    assert_eq!(
        bare_root,
        PathBuf::from(BARE_WORKTREE),
        "a bare repository's worktree keeps its own folder"
    );
    let repository_root =
        crate::repository_root::checkout_root(fs.as_ref(), Path::new(WORKTREE)).await;
    assert_eq!(
        repository_root,
        PathBuf::from(REPOSITORY),
        "a normal repository's worktree groups under the main folder"
    );
}

#[gpui::test]
async fn a_local_session_in_a_linked_worktree_names_the_worktree(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let mut window = open_window(app_state, vec![PathBuf::from(WORKTREE)], cx);
    install_kiro(&mut window);
    focus_prompt(&mut window);
    window.type_text("local");
    window.press("cmd-enter");
    let (project, worktree, subtitle) = window.view.read_with(&window.cx, |this, _| {
        let session = this.active_session().expect("a local session started");
        (
            session.project.clone(),
            session.worktree.clone(),
            crate::session_subtitle(session),
        )
    });
    assert_eq!(
        project.as_ref(),
        Path::new(WORKTREE),
        "the session keeps the chosen worktree folder"
    );
    assert_eq!(subtitle, "feature_wt-one · topic");
    assert_eq!(
        worktree.as_ref().map(|worktree| worktree.name.as_ref()),
        Some("feature_wt-one"),
        "the session names its worktree before Git is read again"
    );
}

#[gpui::test]
async fn pending_worktree_roots_do_not_become_cached_roots(cx: &mut TestAppContext) {
    let app_state = repository_with_worktree(cx).await;
    let id = store_worktree_session(cx);
    let mut window = open_window_unsettled(app_state, vec![PathBuf::from(REPOSITORY)], cx);
    let worktree = PathBuf::from(WORKTREE);
    window.view.read_with(&window.cx, |this, _| {
        assert!(
            this.checkouts.repository_roots_pending.contains(&worktree),
            "the stored worktree session waits for its root"
        );
        assert!(
            !this.checkouts.repository_roots.contains_key(&worktree),
            "a pending folder is not cached as its own root"
        );
    });
    window.cx.simulate_resize(size(px(1200.), px(800.)));
    window.draw();
    settle(&mut window);
    assert_eq!(window.rows(), ["app", "  stored worktree session"]);
    let project = window.view.read_with(&window.cx, |this, cx| {
        this.store
            .read(cx)
            .entry(id)
            .map(|thread| thread.project.clone())
    });
    assert_eq!(project.as_deref(), Some(Path::new(WORKTREE)));
    choose_folder(&mut window, REPOSITORY);
    assert_eq!(
        window.rows(),
        ["app", "  stored worktree session"],
        "refreshing checkouts keeps the resolved worktree group"
    );
}
