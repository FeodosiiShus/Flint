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

fn store_worktree_session(cx: &mut TestAppContext) -> ThreadId {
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
                    title: Some("stored worktree session".into()),
                    title_override: None,
                    project: Path::new(WORKTREE).into(),
                    directory: PathBuf::from(WORKTREE),
                    branch: Some("topic".into()),
                    is_linked_worktree: true,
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

fn open_window(
    app_state: Arc<AppState>,
    folders: Vec<PathBuf>,
    cx: &mut TestAppContext,
) -> TestWindow {
    let launcher = silent_agent();
    let (view, cx) = open(app_state.clone(), folders, launcher.clone(), cx);
    let mut window = TestWindow {
        app_state,
        view,
        launcher,
        cx,
    };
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
        Some(Path::new(REPOSITORY)),
        "the stored session's project is normalized"
    );
    assert_tooltip_names(&mut window, id, "feature_wt-one");
}
