use super::*;

use crate::{
    AgentsServices, AgentsWindow, NewAgentSession,
    acp::{
        AgentCommand, AgentLauncher,
        tests::{FakeAgentHandle, FakeLauncher, method},
    },
    agents_window_handle,
    harness::Harness,
    open_agents_window,
    tests::TestServices,
    thread::{ChangesState, FolderChangeSet, StartOptions, changed_files::CommitTarget},
    usage::{UsageEnvironment, tests::FakeCommands},
};
use git::status::{FileStatus, StatusCode, TrackedStatus};
use gpui::{
    AnyWindowHandle, Bounds, DevicePixels, EntityId, Font, FontId, FontMetrics, FontRun, GlyphId,
    Hsla, LineLayout, NoopTextSystem, Pixels, PlatformTextSystem, RenderGlyphParams, Size,
    TestDispatcher, TextRenderingMode, UpdateGlobal as _, WindowHandle,
};
use parking_lot::Mutex;
use project::Project;
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use workspace::{MultiWorkspace, Workspace};
use zed_actions::git::ViewUncommittedChanges;

const PARENT: &str = "/code";
const MAIN: &str = "/code/app";
const SUBFOLDER: &str = "/code/app/packages/app";
const PARKED_REPO: &str = "/code/deep/repo";
const WORKTREE: &str = "/code/trees/fix-login";
const OTHER: &str = "/code/other";
const PLAIN: &str = "/code/plain";

fn worktree_statuses(editing: bool) -> Vec<(&'static str, FileStatus)> {
    let mut statuses = vec![
        ("modified.txt", FileStatus::worktree(StatusCode::Modified)),
        (
            "partial.txt",
            FileStatus::Tracked(TrackedStatus {
                index_status: StatusCode::Modified,
                worktree_status: StatusCode::Modified,
            }),
        ),
        ("staged.txt", FileStatus::index(StatusCode::Modified)),
        ("new-staged.txt", FileStatus::index(StatusCode::Added)),
        (
            "new-draft.txt",
            FileStatus::Tracked(TrackedStatus {
                index_status: StatusCode::Added,
                worktree_status: StatusCode::Modified,
            }),
        ),
        ("untracked.txt", FileStatus::Untracked),
    ];
    if editing {
        statuses.push(("src/main.rs", FileStatus::worktree(StatusCode::Modified)));
    }
    statuses
}

fn expected_statuses(editing: bool) -> Vec<(String, FileStatus)> {
    let mut statuses = worktree_statuses(editing)
        .into_iter()
        .map(|(path, status)| (path.to_string(), status))
        .collect::<Vec<_>>();
    statuses.sort_by(|left, right| left.0.cmp(&right.0));
    statuses
}

fn expected_parked_statuses() -> Vec<(String, FileStatus)> {
    vec![("dirty.txt".to_string(), FileStatus::Untracked)]
}

fn expected_main_statuses() -> Vec<(String, FileStatus)> {
    [
        ("main-only.txt".to_string(), FileStatus::Untracked),
        ("packages/app/notes.txt".to_string(), FileStatus::Untracked),
    ]
    .into_iter()
    .collect()
}

fn expected_worktree_changes(editing: bool) -> Vec<(PathBuf, usize, usize)> {
    let mut changes = vec![
        ("modified.txt", 4, 2),
        ("new-draft.txt", 8, 1),
        ("new-staged.txt", 7, 0),
        ("partial.txt", 5, 3),
        ("staged.txt", 6, 4),
        ("untracked.txt", 9, 0),
    ];
    if editing {
        changes.push(("src/main.rs", 3, 1));
    }
    changes.sort_by(|left, right| left.0.cmp(right.0));
    changes
        .into_iter()
        .map(|(path, added, removed)| (Path::new(WORKTREE).join(path), added, removed))
        .collect()
}

fn expected_main_changes() -> Vec<(PathBuf, usize, usize)> {
    [("main-only.txt", 1, 0), ("packages/app/notes.txt", 2, 0)]
        .into_iter()
        .map(|(path, added, removed)| (Path::new(MAIN).join(path), added, removed))
        .collect()
}

fn expected_parked_changes() -> Vec<(PathBuf, usize, usize)> {
    vec![(Path::new(PARKED_REPO).join("dirty.txt"), 1, 0)]
}

async fn populate_repositories(fs: &FakeFs, editing: bool) {
    fs.insert_tree(
        "/code",
        json!({
            "app": {
                ".git": {},
                "main-only.txt": "main\n",
                "packages": {"app": {"notes.txt": "notes\n"}},
                "src": {"main.rs": "fn main() {}\n"},
            },
            "other": {
                ".git": {},
                "other-only.txt": "other\n",
                "lib.rs": "pub fn other() {}\n",
            },
            "plain": {"notes.txt": "plain\n"},
            "deep": {
                "repo": {
                    ".git": {},
                    "dirty.txt": "dirty\n",
                    "src": {"lib.rs": "pub fn parked() {}\n"},
                },
            },
        }),
    )
    .await;
    fs.insert_tree(
        WORKTREE,
        json!({
            "committed.txt": "committed\n",
            "src": {"main.rs": "fn main() {}\n"},
            "modified.txt": "modified\n",
            "partial.txt": "partial\n",
            "staged.txt": "staged\n",
            "new-staged.txt": "new staged\n",
            "new-draft.txt": "new draft\n",
            "untracked.txt": "untracked\n",
        }),
    )
    .await;

    let main_dot_git = Path::new(MAIN).join(".git");
    fs.set_branch_name(&main_dot_git, Some("main"));
    let main_committed = [("src/main.rs", "fn main() {}\n".to_string())];
    fs.set_head_and_index_for_repo(&main_dot_git, &main_committed);
    fs.set_head_for_repo(&main_dot_git, &main_committed, "first");
    fs.set_status_for_repo(
        &main_dot_git,
        &[
            ("main-only.txt", FileStatus::Untracked),
            ("packages/app/notes.txt", FileStatus::Untracked),
        ],
    );
    fs.set_diff_stat_for_repo(&main_dot_git, "main-only.txt", 1, 0);
    fs.set_diff_stat_for_repo(&main_dot_git, "packages/app/notes.txt", 2, 0);

    let other_dot_git = Path::new(OTHER).join(".git");
    let other_committed = [("lib.rs", "pub fn other() {}\n".to_string())];
    fs.set_head_and_index_for_repo(&other_dot_git, &other_committed);
    fs.set_head_for_repo(&other_dot_git, &other_committed, "first");
    fs.set_status_for_repo(&other_dot_git, &[("other-only.txt", FileStatus::Untracked)]);
    fs.set_diff_stat_for_repo(&other_dot_git, "other-only.txt", 3, 0);

    fs.add_linked_worktree_for_repo(
        &main_dot_git,
        true,
        git::repository::Worktree {
            path: PathBuf::from(WORKTREE),
            ref_name: Some("refs/heads/topic".into()),
            sha: "first".into(),
            is_main: false,
            is_bare: false,
        },
    )
    .await;

    let worktree_dot_git = Path::new(WORKTREE).join(".git");
    let worktree_committed = [
        ("src/main.rs", "fn main() {}\n".to_string()),
        ("committed.txt", "committed\n".to_string()),
    ];
    fs.set_head_and_index_for_repo(&worktree_dot_git, &worktree_committed);
    fs.set_head_for_repo(&worktree_dot_git, &worktree_committed, "first");
    fs.set_status_for_repo(&worktree_dot_git, &worktree_statuses(editing));
    for (path, added, removed) in [
        ("modified.txt", 4, 2),
        ("partial.txt", 5, 3),
        ("staged.txt", 6, 4),
        ("new-staged.txt", 7, 0),
        ("new-draft.txt", 8, 1),
        ("untracked.txt", 9, 0),
    ] {
        fs.set_diff_stat_for_repo(&worktree_dot_git, path, added, removed);
    }
    if editing {
        fs.set_diff_stat_for_repo(&worktree_dot_git, "src/main.rs", 3, 1);
    }

    let parked_dot_git = Path::new(PARKED_REPO).join(".git");
    let parked_committed = [("src/lib.rs", "pub fn parked() {}\n".to_string())];
    fs.set_head_and_index_for_repo(&parked_dot_git, &parked_committed);
    fs.set_head_for_repo(&parked_dot_git, &parked_committed, "first");
    fs.set_status_for_repo(&parked_dot_git, &[("dirty.txt", FileStatus::Untracked)]);
    fs.set_diff_stat_for_repo(&parked_dot_git, "dirty.txt", 1, 0);
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Captured {
    project_id: EntityId,
    repository: Option<PathBuf>,
    statuses: Vec<(String, FileStatus)>,
}

fn capture_uncommitted_changes(workspace: &mut Workspace, captures: Arc<Mutex<Vec<Captured>>>) {
    workspace.register_action(move |workspace, _: &ViewUncommittedChanges, _window, cx| {
        let project = workspace.project().clone();
        let project_id = project.entity_id();
        let active_repository = project.read(cx).active_repository(cx);
        let (repository, statuses) = match active_repository {
            Some(repository) => {
                let snapshot = repository.read(cx).snapshot();
                let statuses = snapshot
                    .statuses_by_path
                    .iter()
                    .map(|entry| (entry.repo_path.as_unix_str().to_string(), entry.status))
                    .collect();
                (
                    Some(snapshot.work_directory_abs_path.to_path_buf()),
                    statuses,
                )
            }
            None => (None, Vec::new()),
        };
        captures.lock().push(Captured {
            project_id,
            repository,
            statuses,
        });
    });
}

fn init_worktree_app(cx: &mut TestAppContext, launcher: Arc<dyn AgentLauncher>) -> Arc<AppState> {
    cx.update(|cx| {
        let app_state = AppState::test(cx);
        cx.set_global(db::AppDatabase::test_new());
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        workspace::init(app_state.clone(), cx);
        crate::init(cx);
        AppState::set_global(app_state.clone(), cx);
        cx.set_global(TestServices(Arc::new(move || AgentsServices {
            commands: FakeCommands::new([]),
            launcher: launcher.clone(),
            usage_environment: UsageEnvironment {
                home: PathBuf::from("/home/nobody"),
                claude_config_dir: None,
                codex_home: None,
                data_home: None,
                use_keychain: false,
            },
            search_path: Some(std::ffi::OsString::new()),
            git_binary: None,
        })));
        app_state
    })
}

fn worktree_launcher(editing: bool) -> Arc<dyn AgentLauncher> {
    Arc::new(FakeLauncher::new(
        move |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => {
                    if editing {
                        agent.update(
                            "session-1",
                            json!({
                                "sessionUpdate": "tool_call",
                                "toolCallId": "edit-1",
                                "title": "Edit main.rs",
                                "kind": "edit",
                                "status": "completed",
                                "content": [{
                                    "type": "diff",
                                    "path": format!("{WORKTREE}/src/main.rs"),
                                    "oldText": "fn main() {}\n",
                                    "newText": "fn main() {\n    run();\n}\n",
                                }],
                            }),
                        );
                    } else {
                        agent.update(
                            "session-1",
                            json!({
                                "sessionUpdate": "agent_message_chunk",
                                "content": {"type": "text", "text": "echo: read only"},
                            }),
                        );
                    }
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
                _ => {}
            }
        },
    ))
}

struct WorktreeSession {
    code_window: AnyWindowHandle,
    agents: WindowHandle<AgentsWindow>,
    captures: Arc<Mutex<Vec<Captured>>>,
    session_folder: PathBuf,
    cx: VisualTestContext,
}

fn draw_handle(window: AnyWindowHandle, cx: &mut TestAppContext) {
    window
        .update(cx, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .expect("the window is open");
    cx.run_until_parked();
}

fn run_next_frame(window: AnyWindowHandle, cx: &mut TestAppContext) {
    window
        .update(cx, |_, window, cx| {
            window.simulate_next_frame(cx);
        })
        .expect("the window is open");
    cx.run_until_parked();
}

async fn open_worktree_session(
    session_folder: &str,
    branch: Option<&str>,
    is_linked_worktree: bool,
    editor_folders: &[&str],
    editing: bool,
    file_scan_depth: Option<u32>,
    cx: &mut TestAppContext,
) -> WorktreeSession {
    let app_state = init_worktree_app(cx, worktree_launcher(editing));
    if let Some(depth) = file_scan_depth {
        cx.update(|cx| {
            settings::SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.project.worktree.file_scan_depth = Some(depth);
                });
            });
        });
    }
    let fs = app_state.fs.as_fake();
    populate_repositories(&fs, editing).await;

    let captures = Arc::new(Mutex::new(Vec::new()));
    let code_project = Project::test(
        app_state.fs.clone(),
        editor_folders.iter().map(|folder| Path::new(*folder)),
        cx,
    )
    .await;
    code_project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let initial_worktree_id = code_project.read_with(cx, |project, cx| {
        project
            .visible_worktrees(cx)
            .find_map(|worktree| {
                let worktree = worktree.read(cx);
                (worktree.abs_path().as_ref() == Path::new(editor_folders[0]))
                    .then(|| worktree.id())
            })
            .expect("the editor folder is open")
    });
    code_project.update(cx, |project, cx| {
        project.git_store().update(cx, |git_store, cx| {
            git_store.set_active_repo_for_worktree(initial_worktree_id, cx);
        });
    });
    let code_window_handle =
        cx.add_window(|window, cx| MultiWorkspace::test_new(code_project.clone(), window, cx));
    let code_window: AnyWindowHandle = code_window_handle.into();
    let code_workspace = code_window_handle
        .update(cx, |multi_workspace, _, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the code window is open");

    let other_project = Project::test(app_state.fs.clone(), [Path::new(OTHER)], cx).await;
    other_project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let other_window_handle =
        cx.add_window(|window, cx| MultiWorkspace::test_new(other_project, window, cx));
    let other_window: AnyWindowHandle = other_window_handle.into();
    let other_workspace = other_window_handle
        .update(cx, |multi_workspace, _, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the other code window is open");

    code_workspace.update(cx, |workspace, cx| {
        capture_uncommitted_changes(workspace, captures.clone());
        cx.notify();
    });
    other_workspace.update(cx, |workspace, cx| {
        capture_uncommitted_changes(workspace, captures.clone());
        cx.notify();
    });

    let observer_captures = captures.clone();
    cx.update(|cx| {
        cx.observe_new(move |workspace: &mut Workspace, _, _| {
            capture_uncommitted_changes(workspace, observer_captures.clone());
        })
        .detach();
    });

    draw_handle(code_window, cx);
    draw_handle(other_window, cx);

    cx.update(|cx| open_agents_window(Vec::new(), Some(code_window), cx));
    cx.run_until_parked();
    let agents = cx.update(|cx| agents_window_handle(cx).expect("the agents window opens"));
    let session_view = agents
        .update(cx, |this, window, cx| {
            let thread = this.start_thread(
                StartOptions {
                    harness: Harness::KiroCli,
                    command: AgentCommand {
                        program: PathBuf::from("kiro-cli"),
                        arguments: vec!["acp".into()],
                        environment: Vec::new(),
                    },
                    directory: PathBuf::from(session_folder),
                    model: None,
                    effort: None,
                    mode: None,
                    client_version: "0.0.0".into(),
                },
                Some("what changed?".into()),
                cx,
            );
            this.add_session(
                NewAgentSession {
                    harness: Harness::KiroCli,
                    project: PathBuf::from(session_folder),
                    directory: PathBuf::from(session_folder),
                    branch: branch.map(Into::into),
                    is_linked_worktree,
                    thread,
                },
                window,
                cx,
            );
            this.active_session()
                .expect("the session is active")
                .view
                .clone()
        })
        .expect("the agents window is open");
    if editing {
        fs.insert_file(
            Path::new(WORKTREE).join("src/main.rs"),
            b"fn main() {\n    run();\n}\n".to_vec(),
        )
        .await;
    }

    for _ in 0..3 {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(4));
        cx.run_until_parked();
    }

    let mut window_cx = VisualTestContext::from_window(agents.into(), cx);
    window_cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    window_cx.run_until_parked();
    session_view.update_in(&mut window_cx, |view, window, cx| {
        view.show_panel(window, cx)
    });
    for _ in 0..4 {
        window_cx.run_until_parked();
        window_cx
            .cx
            .executor()
            .advance_clock(Duration::from_millis(400));
        window_cx.run_until_parked();
        draw(&mut window_cx);
    }

    WorktreeSession {
        code_window,
        agents,
        captures,
        session_folder: PathBuf::from(session_folder),
        cx: window_cx,
    }
}

fn session_inspector(session: &WorktreeSession) -> Entity<Inspector> {
    session
        .agents
        .read_with(&session.cx, |this, cx| {
            this.active_session()
                .expect("the session is active")
                .view
                .read(cx)
                .review_panel()
                .expect("the review panel is open")
                .clone()
        })
        .expect("the agents window is open")
}

fn change_entries(session: &WorktreeSession) -> Vec<(PathBuf, usize, usize)> {
    session_inspector(session).read_with(&session.cx, |inspector, _| {
        inspector
            .changes
            .iter()
            .map(|change| (change.diff.path.clone(), change.added, change.removed))
            .collect()
    })
}

fn session_changes_state(session: &WorktreeSession) -> ChangesState {
    session
        .agents
        .read_with(&session.cx, |this, cx| {
            this.active_session()
                .expect("the session is active")
                .thread
                .read(cx)
                .changes_state()
                .clone()
        })
        .expect("the agents window is open")
}

fn click_uncommitted_changes(session: &mut WorktreeSession) {
    draw(&mut session.cx);
    let bounds = assert_bounds(&mut session.cx, "inspector-worktree-changes");
    session
        .cx
        .simulate_click(bounds.center(), gpui::Modifiers::none());
    session.cx.run_until_parked();
    for _ in 0..12 {
        if !session.captures.lock().is_empty() || session.cx.cx.has_pending_prompt() {
            break;
        }
        run_next_frame(session.code_window, &mut session.cx.cx);
        draw_handle(session.code_window, &mut session.cx.cx);
        draw(&mut session.cx);
        session
            .cx
            .cx
            .executor()
            .advance_clock(Duration::from_millis(200));
        session.cx.run_until_parked();
    }
    draw(&mut session.cx);
}

fn active_editor_workspace(session: &WorktreeSession) -> Entity<Workspace> {
    session
        .code_window
        .downcast::<MultiWorkspace>()
        .expect("the editor window")
        .read_with(&session.cx, |multi_workspace, _| {
            multi_workspace.workspace().clone()
        })
        .expect("the editor window is open")
}

fn assert_worktree_changes_dispatched(
    session: &WorktreeSession,
    repository: &Path,
    expected_statuses: Vec<(String, FileStatus)>,
) {
    let captures = session.captures.lock();
    assert_eq!(
        captures.len(),
        1,
        "the button invokes ViewUncommittedChanges once: {:?}",
        *captures
    );
    let captured = &captures[0];
    let workspace = active_editor_workspace(session);
    let project_id =
        workspace.read_with(&session.cx, |workspace, _| workspace.project().entity_id());
    assert_eq!(
        captured.project_id, project_id,
        "the action goes to the editor workspace with the session folder open"
    );
    assert_eq!(
        captured.repository.as_deref(),
        Some(repository),
        "the repository holding the session folder is active"
    );
    let mut statuses = captured.statuses.clone();
    statuses.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(
        statuses, expected_statuses,
        "the active repository sees every uncommitted file in the repository"
    );
    assert_eq!(
        session.cx.cx.update(|cx| cx.active_window()),
        Some(session.code_window),
        "the editor comes forward"
    );
    let folders = workspace.read_with(&session.cx, |workspace, cx| {
        workspace
            .visible_worktrees(cx)
            .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
            .collect::<Vec<_>>()
    });
    assert!(
        folders
            .iter()
            .any(|folder| session.session_folder.starts_with(folder)),
        "the session folder is open in the editor: {folders:?}"
    );
}

#[gpui::test]
async fn dirty_linked_worktree_lists_all_uncommitted_files_with_git_numbers(
    cx: &mut TestAppContext,
) {
    let mut session = open_worktree_session(
        WORKTREE,
        Some("topic"),
        true,
        &[MAIN, WORKTREE],
        false,
        None,
        cx,
    )
    .await;
    let expected = expected_worktree_changes(false);
    assert_eq!(change_entries(&session), expected);
    draw(&mut session.cx);
    assert!(!has_bounds(&mut session.cx, "inspector-changes-empty"));
    assert_bounds(&mut session.cx, "inspector-changes");
    assert_bounds(&mut session.cx, "inspector-worktree-changes");

    click_uncommitted_changes(&mut session);
    assert_worktree_changes_dispatched(&session, Path::new(WORKTREE), expected_statuses(false));
    assert_eq!(
        change_entries(&session),
        expected,
        "the tab keeps listing the repository's files"
    );
}

#[gpui::test]
async fn the_uncommitted_changes_button_opens_every_file_in_the_editor(cx: &mut TestAppContext) {
    let mut session = open_worktree_session(
        WORKTREE,
        Some("topic"),
        true,
        &[MAIN, WORKTREE],
        true,
        None,
        cx,
    )
    .await;
    let expected = expected_worktree_changes(true);
    assert_eq!(change_entries(&session), expected);
    draw(&mut session.cx);
    assert!(!has_bounds(&mut session.cx, "inspector-changes-empty"));
    assert_bounds(&mut session.cx, "inspector-worktree-changes");

    click_uncommitted_changes(&mut session);
    assert_worktree_changes_dispatched(&session, Path::new(WORKTREE), expected_statuses(true));
    assert_eq!(change_entries(&session), expected);
}

#[gpui::test]
async fn unopened_linked_worktree_lists_and_opens_its_uncommitted_changes(cx: &mut TestAppContext) {
    let mut session =
        open_worktree_session(WORKTREE, Some("topic"), true, &[MAIN], false, None, cx).await;
    assert_eq!(change_entries(&session), expected_worktree_changes(false));
    draw(&mut session.cx);
    assert_bounds(&mut session.cx, "inspector-worktree-changes");

    click_uncommitted_changes(&mut session);
    assert_worktree_changes_dispatched(&session, Path::new(WORKTREE), expected_statuses(false));
}

#[gpui::test]
async fn session_folder_inside_a_repository_subfolder_lists_the_repository_files(
    cx: &mut TestAppContext,
) {
    let mut session =
        open_worktree_session(SUBFOLDER, None, false, &[OTHER], false, None, cx).await;
    assert_eq!(change_entries(&session), expected_main_changes());
    draw(&mut session.cx);
    assert_bounds(&mut session.cx, "inspector-worktree-changes");

    click_uncommitted_changes(&mut session);
    assert_worktree_changes_dispatched(&session, Path::new(MAIN), expected_main_statuses());
}

#[gpui::test]
async fn session_folder_outside_a_repository_says_so_and_leaves_agents_in_front(
    cx: &mut TestAppContext,
) {
    let mut session = open_worktree_session(PLAIN, None, false, &[MAIN], false, None, cx).await;
    assert_eq!(session_changes_state(&session), ChangesState::NoRepository);
    assert!(change_entries(&session).is_empty());
    draw(&mut session.cx);
    assert_bounds(&mut session.cx, "inspector-changes-empty");
    assert!(!has_bounds(&mut session.cx, "file-head-file-name"));
    click_uncommitted_changes(&mut session);

    assert!(
        session.captures.lock().is_empty(),
        "no ViewUncommittedChanges action is dispatched outside a repository"
    );
    assert_eq!(
        session.cx.cx.update(|cx| cx.active_window()),
        Some(session.agents.into()),
        "the agents window stays in front"
    );
    assert_eq!(
        session.cx.cx.pending_prompt(),
        Some((
            format!("Could not open uncommitted changes in {PLAIN}"),
            format!("{PLAIN} is not in a Git repository."),
        ))
    );
    session.cx.cx.simulate_prompt_answer("OK");
    session.cx.run_until_parked();
}

#[gpui::test]
async fn parked_repository_under_an_open_parent_folder_is_activated_and_opens_changes(
    cx: &mut TestAppContext,
) {
    let mut session =
        open_worktree_session(PARKED_REPO, None, false, &[PARENT], false, Some(3), cx).await;
    let workspace = active_editor_workspace(&session);
    workspace.read_with(&session.cx, |workspace, cx| {
        let project = workspace.project().read(cx);
        let git_store = project.git_store().read(cx);
        let active_repositories = project
            .repositories(cx)
            .values()
            .map(|repository| repository.read(cx).work_directory_abs_path.to_path_buf())
            .collect::<Vec<_>>();
        assert!(
            !active_repositories
                .iter()
                .any(|repository| repository == Path::new(PARKED_REPO)),
            "the deep repository is not active yet: {active_repositories:?}"
        );
        assert!(
            git_store
                .parked_repositories()
                .iter()
                .any(|parked| parked.work_directory_abs_path() == Path::new(PARKED_REPO)),
            "the deep repository is parked"
        );
    });
    assert_eq!(change_entries(&session), expected_parked_changes());
    draw(&mut session.cx);
    assert_bounds(&mut session.cx, "inspector-worktree-changes");

    click_uncommitted_changes(&mut session);
    assert_worktree_changes_dispatched(
        &session,
        Path::new(PARKED_REPO),
        expected_parked_statuses(),
    );
}

#[derive(Clone, Default)]
struct RecordingTextSystem {
    recorded: Arc<Mutex<Vec<String>>>,
}

impl PlatformTextSystem for RecordingTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> gpui::Result<()> {
        NoopTextSystem.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        NoopTextSystem.all_font_names()
    }

    fn font_id(&self, descriptor: &Font) -> gpui::Result<FontId> {
        NoopTextSystem.font_id(descriptor)
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        NoopTextSystem.font_metrics(font_id)
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> gpui::Result<Bounds<f32>> {
        NoopTextSystem.typographic_bounds(font_id, glyph_id)
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> gpui::Result<Size<f32>> {
        NoopTextSystem.advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, character: char) -> Option<GlyphId> {
        NoopTextSystem.glyph_for_char(font_id, character)
    }

    fn glyph_raster_bounds(
        &self,
        params: &RenderGlyphParams,
    ) -> gpui::Result<Bounds<DevicePixels>> {
        NoopTextSystem.glyph_raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> gpui::Result<(Size<DevicePixels>, Vec<u8>)> {
        NoopTextSystem.rasterize_glyph(params, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.recorded.lock().push(text.to_string());
        NoopTextSystem.layout_line(text, font_size, runs)
    }

    fn recommended_rendering_mode(&self, font_id: FontId, font_size: Pixels) -> TextRenderingMode {
        NoopTextSystem.recommended_rendering_mode(font_id, font_size)
    }

    fn glyph_dilation_for_color(&self, color: Hsla) -> u8 {
        NoopTextSystem.glyph_dilation_for_color(color)
    }
}

async fn draw_empty_changes(
    states: &[ChangesState],
    recorded: Arc<Mutex<Vec<String>>>,
    cx: &mut TestAppContext,
) -> Vec<String> {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| inspector.show_changes(cx));
    cx.run_until_parked();
    let mut drawn = Vec::new();
    for state in states {
        thread.update(cx, |thread, cx| {
            thread.set_folder_changes(
                FolderChangeSet {
                    diffs: Vec::new(),
                    versions: Vec::new(),
                    state: state.clone(),
                    commit_target: CommitTarget {
                        state: state.clone(),
                        has_uncommitted_changes: false,
                    },
                },
                cx,
            );
        });
        cx.run_until_parked();
        draw(cx);
        draw(cx);
        assert_bounds(cx, "inspector-worktree-changes");
        drawn.push(recorded.lock().join("\n"));
    }
    drawn
}

#[test]
fn the_empty_changes_list_says_why_it_is_empty() {
    let states = [
        ChangesState::Reading,
        ChangesState::NoRepository,
        ChangesState::Read,
        ChangesState::Failed("fatal: git status failed".into()),
    ];
    let dispatcher = TestDispatcher::new(0);
    let text_system = RecordingTextSystem::default();
    let recorded = text_system.recorded.clone();
    let mut cx =
        TestAppContext::build_with_text_system(dispatcher.clone(), None, Arc::new(text_system));
    let executor = cx.foreground_executor().clone();
    let drawn = executor.block_test(draw_empty_changes(&states, recorded, &mut cx));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();

    let reading = &drawn[0];
    for text in [
        "No Git repository",
        "No uncommitted changes",
        "Git could not read the changes",
    ] {
        assert!(
            !reading.contains(text),
            "nothing is said while reading: {reading}"
        );
    }
    let no_repository = &drawn[1];
    assert!(
        no_repository.contains("No Git repository"),
        "{no_repository}"
    );
    let read = &drawn[2];
    assert!(read.contains("No uncommitted changes"), "{read}");
    let failed = &drawn[3];
    assert!(
        failed.contains("Git could not read the changes"),
        "{failed}"
    );
    assert!(failed.contains("fatal: git status failed"), "{failed}");
}

async fn draw_old_changes_then_status_error(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| inspector.show_changes(cx));
    cx.run_until_parked();
    let diff = crate::thread::ComputedDiff::new(crate::thread::FileDiff {
        path: path("src/main.rs"),
        old_text: Some("old line\n".to_string()),
        new_text: "new line\n".to_string(),
    });
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            FolderChangeSet {
                diffs: vec![diff.clone()],
                versions: vec![1],
                state: ChangesState::Read,
                commit_target: CommitTarget {
                    state: ChangesState::Read,
                    has_uncommitted_changes: true,
                },
            },
            cx,
        );
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            FolderChangeSet {
                diffs: vec![diff],
                versions: vec![1],
                state: ChangesState::Failed("fatal: git status failed".into()),
                commit_target: CommitTarget {
                    state: ChangesState::Failed("fatal: git status failed".into()),
                    has_uncommitted_changes: true,
                },
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(
        !inspector.read_with(cx, |inspector, _| inspector.changes.is_empty()),
        "the old changes stay listed"
    );
    draw(cx);
    draw(cx);
}

#[test]
fn an_error_shows_above_the_old_changes() {
    let dispatcher = TestDispatcher::new(0);
    let text_system = RecordingTextSystem::default();
    let recorded = text_system.recorded.clone();
    let mut cx =
        TestAppContext::build_with_text_system(dispatcher.clone(), None, Arc::new(text_system));
    let executor = cx.foreground_executor().clone();
    executor.block_test(draw_old_changes_then_status_error(&mut cx));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();

    let drawn = recorded.lock().join("\n");
    assert!(
        drawn.contains("fatal: git status failed"),
        "the error is shown with the old changes listed: {drawn}"
    );
    assert!(
        drawn.contains("new line") || drawn.contains("old line"),
        "the old changes are still shown: {drawn}"
    );
}

async fn draw_while_git_reads(cx: &mut TestAppContext) {
    init(cx);
    let fs = project_fs(cx).await;
    let thread = start_thread(cx);
    let (inspector, cx) = open_inspector_with_thread(fs, thread.clone(), cx);
    cx.simulate_resize(gpui::size(px(1400.), px(760.)));
    cx.run_until_parked();
    inspector.update(cx, |inspector, cx| inspector.show_changes(cx));
    thread.update(cx, |thread, cx| {
        thread.set_folder_changes(
            FolderChangeSet {
                diffs: Vec::new(),
                versions: Vec::new(),
                state: ChangesState::Reading,
                commit_target: CommitTarget {
                    state: ChangesState::Reading,
                    has_uncommitted_changes: false,
                },
            },
            cx,
        );
    });
    cx.run_until_parked();
    draw(cx);
    draw(cx);
}

#[test]
fn while_git_reads_the_header_does_not_say_zero_files_changed() {
    let dispatcher = TestDispatcher::new(0);
    let text_system = RecordingTextSystem::default();
    let recorded = text_system.recorded.clone();
    let mut cx =
        TestAppContext::build_with_text_system(dispatcher.clone(), None, Arc::new(text_system));
    let executor = cx.foreground_executor().clone();
    executor.block_test(draw_while_git_reads(&mut cx));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();

    let drawn = recorded.lock().join("\n");
    assert!(
        !drawn.contains("0 files changed"),
        "no file count is shown while Git is reading: {drawn}"
    );
}
