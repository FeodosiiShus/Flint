//! Tests for the standalone commit window: with a real repository and a
//! linked worktree, opening `git_ui_core::commit_window::open_commit_window`
//! for the worktree's folder commits there and leaves the main folder alone,
//! a chosen staged file is the only one committed, and a failing hook keeps
//! the message and shows its output.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fs::RealFs;
use gpui::{Modifiers, TestAppContext, VisualContext, VisualTestContext};
use settings::SettingsStore;
use workspace::{AppState, MultiWorkspace};

use super::*;
use crate::git_panel::workflow_tests::{git, head, install_hook, new_repository, status, write};
use futures::channel::oneshot::Receiver;
use std::path::PathBuf;
use util::test::TempTree;

const COMMIT_BUTTON: &str = "commit-modal-commit-button";
const COMMIT_AND_PUSH_BUTTON: &str = "commit-modal-commit-and-push-button";
const TIMEOUT: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_millis(20);

fn init_app(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        crate::init(cx);
        project::trusted_worktrees::init(project::trusted_worktrees::DbTrustedPaths::default(), cx);
        // `AppState::test` builds its own fake filesystem; what the standalone
        // window needs from the global is the language registry and the client
        // stack, so rebuild the state on the real filesystem, which the
        // folder's repository is read from.
        let test_state = AppState::test(cx);
        let app_state = Arc::new(AppState {
            languages: test_state.languages.clone(),
            client: test_state.client.clone(),
            user_store: test_state.user_store.clone(),
            workspace_store: test_state.workspace_store.clone(),
            fs: RealFs::new(None, cx.background_executor().clone()),
            build_window_options: test_state.build_window_options,
            node_runtime: test_state.node_runtime.clone(),
            session: test_state.session.clone(),
        });
        AppState::set_global(app_state, cx);
    });
}

async fn wait_for(
    cx: &mut VisualTestContext,
    description: &str,
    mut reached: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        cx.run_until_parked();
        if reached(cx) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}"
        );
        cx.executor().timer(TICK).await;
    }
}

/// The message field takes the focus through a double defer after the
/// modal opens; wait until input actually reaches it instead of assuming
/// the frame that first paints the commit button has focused it yet.
/// Clicking the field is how a user lands there when it was missed.
async fn type_message(cx: &mut VisualTestContext, message: &str) {
    wait_for(cx, "the message field", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds("INPUT_FIELD").is_some()
    })
    .await;
    let bounds = cx
        .debug_bounds("INPUT_FIELD")
        .unwrap_or_else(|| panic!("the message field is not rendered"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input(message);
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not rendered"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

/// The Git panel behind the commit window, once it has been built.
fn panel(cx: &mut VisualTestContext) -> Option<Entity<GitPanel>> {
    cx.update(|window, cx| {
        let binding = window.root::<super::CommitWindowView>()?;
        binding.as_ref().map(|view| {
            let state = &view.read(cx).state;
            state.built().map(|built| built.panel.clone())
        })
    })
    .flatten()
}

/// Whether the panel has something to commit: staged or tracked changes,
/// a pending amend, or a merge waiting to be concluded. Mirrors the check
/// behind the commit button's enabled state.
fn has_something_to_commit(panel: &GitPanel, cx: &gpui::App) -> bool {
    let has_merge = panel
        .active_repository
        .as_ref()
        .is_some_and(|repository| repository.read(cx).merge.message.is_some());
    panel.changes.has_staged_changes()
        || panel.changes.has_tracked_changes()
        || panel.commit_toggles.amend_pending()
        || has_merge
}

/// Whether the panel is ready to commit `message`: a repository is active,
/// its message buffer has loaded and holds the typed message, there is
/// something to commit, and no commit is already running. The commit
/// button is rendered while these still fail (the repository scan and the
/// message buffer load behind it), and a click then starts nothing, so
/// waiting for the button to exist alone races that scan under load.
fn commit_can_run(cx: &mut VisualTestContext, message: &str) -> bool {
    let Some(panel) = panel(cx) else {
        return false;
    };
    panel.read_with(cx, |panel, cx| {
        let has_repository = panel.active_repository.is_some();
        has_repository
            && !panel.commit_message.is_loading(has_repository)
            && !panel.pending.commit_running()
            && !panel.changes.has_unstaged_conflicts()
            && has_something_to_commit(panel, cx)
            && !panel.project.read(cx).is_read_only(cx)
            && panel.commit_message.buffer().read(cx).text() == message
    })
}

/// Whether a click on the commit button started the work it asks for: a
/// commit (and push) is running, it failed and showed its error, it
/// finished and cleared the message, or the window already closed.
fn commit_started(cx: &mut VisualTestContext, message: &str) -> bool {
    if cx.debug_bounds("commit-modal-error-banner").is_some() {
        return true;
    }
    let Some(panel) = panel(cx) else {
        return true;
    };
    panel.read_with(cx, |panel, cx| {
        panel.pending.commit_running()
            || panel.pending.commit_and_push_running()
            || panel.pending.remote_operation().is_some()
            || panel.commit_message.buffer().read(cx).text() != message
    })
}

/// Clicks `selector` once the panel can commit `message`, and keeps
/// clicking until the click actually starts the commit — a click that
/// lands while the button is still disabled is lost, and nothing after it
/// (the close included) would ever happen.
async fn click_when_commit_runs(cx: &mut VisualTestContext, message: &str, selector: &'static str) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if cx.debug_bounds(selector).is_some() && commit_can_run(cx, message) {
            click(cx, selector);
            if commit_started(cx, message) {
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {selector} to start a commit"
        );
        cx.executor().timer(TICK).await;
    }
}

fn current_branch(root: &Path) -> String {
    git(root, &["branch", "--show-current"])
}

struct FileToCommit<'a> {
    root: &'a Path,
    name: &'a str,
    content: &'a str,
    message: &'a str,
}

fn commit_file(file: FileToCommit<'_>) {
    write(file.root, file.name, file.content);
    git(file.root, &["add", "--all"]);
    git(file.root, &["commit", "-q", "-m", file.message]);
}

#[gpui::test]
async fn the_standalone_commit_window_commits_in_the_linked_worktree(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(FileToCommit {
        root: &root,
        name: "a.txt",
        content: "one\n",
        message: "base",
    });
    git(&root, &["branch", "-q", "topic"]);
    git(&root, &["worktree", "add", "-q", "../linked", "topic"]);
    let linked = directory.path().join("linked");
    write(&linked, "a.txt", "two\n");
    write(&linked, "b.txt", "two\n");
    git(&linked, &["add", "a.txt"]);
    let main_head = head(&root);
    assert_eq!(current_branch(&linked), "topic");
    assert_eq!(current_branch(&root), "main");

    init_app(cx);
    cx.run_until_parked();

    // An unrelated editor window, over the main folder, stands behind it.
    let editor_project =
        Project::test_with_worktree_trust(RealFs::new(None, cx.executor()), [root.as_path()], cx)
            .await;
    editor_project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let editor_window =
        cx.add_window(|window, cx| MultiWorkspace::test_new(editor_project.clone(), window, cx));
    let mut editor_cx = VisualTestContext::from_window(editor_window.into(), cx);

    let outcome: Receiver<git_ui_core::commit_window::CommitWindowOutcome> =
        editor_cx.update(|window, cx| {
            git_ui_core::commit_window::open_commit_window(linked.clone(), window, cx)
        });
    let mut commit_cx = VisualTestContext::from_window(
        cx.windows()
            .into_iter()
            .find(|handle| handle.window_id() != editor_window.window_id())
            .expect("the commit window opened"),
        cx,
    );

    wait_for(&mut commit_cx, "the commit button", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds(COMMIT_BUTTON).is_some()
    })
    .await;

    type_message(&mut commit_cx, "Worktree commit").await;
    click_when_commit_runs(&mut commit_cx, "Worktree commit", COMMIT_BUTTON).await;

    // The receiver is a oneshot: capture what it resolves with so a dropped
    // sender (closed without sending) cannot pass for a proper answer.
    let answered = std::rc::Rc::new(std::cell::RefCell::new(
        Option::<
            Result<
                git_ui_core::commit_window::CommitWindowOutcome,
                futures::channel::oneshot::Canceled,
            >,
        >::None,
    ));
    let answered_probe = answered.clone();
    commit_cx.update(|_, cx| {
        let outcome = outcome;
        cx.spawn(async move |_cx| {
            let result = outcome.await;
            *answered_probe.borrow_mut() = Some(result);
        })
        .detach();
    });
    wait_for(&mut commit_cx, "the window to close", |_cx| {
        answered.borrow().is_some()
    })
    .await;
    let outcome = answered
        .borrow()
        .as_ref()
        .expect("the caller was answered")
        .expect("the sender sent the outcome instead of being dropped");
    assert_eq!(
        outcome.clone(),
        git_ui_core::commit_window::CommitWindowOutcome {
            closed: true,
            may_have_changed: true,
        },
        "the caller is told the window closed after a commit"
    );

    assert_eq!(
        git(&linked, &["log", "-1", "--format=%s"]),
        "Worktree commit"
    );
    assert_eq!(current_branch(&linked), "topic");
    assert_eq!(head(&root), main_head, "the main folder is unchanged");
    assert_eq!(current_branch(&root), "main");
    assert_eq!(
        status(&linked),
        ["?? b.txt"],
        "the unchosen file stays uncommitted"
    );
    let _ = editor_cx;
}

#[gpui::test]
async fn a_failing_hook_keeps_the_message_and_shows_its_output(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(FileToCommit {
        root: &root,
        name: "a.txt",
        content: "a\n",
        message: "base",
    });
    install_hook(&root, "pre-commit", "echo refused >&2\nexit 1");
    write(&root, "a.txt", "changed\n");
    let before = head(&root);

    init_app(cx);
    cx.run_until_parked();

    let editor_project =
        Project::test_with_worktree_trust(RealFs::new(None, cx.executor()), [root.as_path()], cx)
            .await;
    editor_project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let editor_window =
        cx.add_window(|window, cx| MultiWorkspace::test_new(editor_project.clone(), window, cx));
    let mut editor_cx = VisualTestContext::from_window(editor_window.into(), cx);

    let _outcome = editor_cx.update(|window, cx| {
        git_ui_core::commit_window::open_commit_window(root.clone(), window, cx)
    });
    let mut commit_cx = VisualTestContext::from_window(
        cx.windows()
            .into_iter()
            .find(|handle| handle.window_id() != editor_window.window_id())
            .expect("the commit window opened"),
        cx,
    );

    wait_for(&mut commit_cx, "the commit button", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds(COMMIT_BUTTON).is_some()
    })
    .await;

    type_message(&mut commit_cx, "Refused by the hook").await;
    click_when_commit_runs(&mut commit_cx, "Refused by the hook", COMMIT_BUTTON).await;
    wait_for(&mut commit_cx, "the hook to fail", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds(COMMIT_BUTTON).is_some()
            && cx.debug_bounds("commit-modal-error-banner").is_some()
    })
    .await;

    assert_eq!(head(&root), before, "nothing was committed");
    assert!(
        commit_cx.debug_bounds(COMMIT_BUTTON).is_some(),
        "the commit window stays open after the hook fails"
    );
    assert!(
        commit_cx
            .debug_bounds("commit-modal-error-banner")
            .is_some(),
        "the hook's output is shown in the commit window"
    );

    // The typed message survives the failure in the message field itself.
    let message = commit_message_text(&mut commit_cx);
    assert_eq!(message, "Refused by the hook", "the typed message is kept");

    // And the error shown is the hook's own output, not some other failure.
    let texts = dialog_texts(&mut commit_cx);
    assert!(
        texts.iter().any(|text| text.contains("refused")),
        "the hook's output is shown: {texts:?}"
    );
    let _ = directory;
}

fn commit_message_text(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        let Some(binding) = window.root::<super::CommitWindowView>() else {
            return String::new();
        };
        let Some(view) = binding.as_ref() else {
            return String::new();
        };
        let Some(built) = view.read(cx).state.built() else {
            return String::new();
        };
        built
            .panel
            .read(cx)
            .commit_message
            .buffer()
            .clone()
            .read(cx)
            .text()
    })
}

fn dialog_texts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window
            .read_accessibility_tree(cx)
            .into_iter()
            .filter_map(|node| node.value().or(node.label()).map(|text| text.to_string()))
            .collect()
    })
}

fn publish(root: &Path) -> std::path::PathBuf {
    let base = root.parent().expect("the repository has a parent");
    let remote = base.join("remote.git");
    git(base, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
    git(
        root,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().expect("the path is valid"),
        ],
    );
    git(root, &["push", "-q", "-u", "origin", "main"]);
    remote
}

fn resolve(root: &Path, revision: &str) -> String {
    git(root, &["rev-parse", revision])
}

async fn open_standalone(
    cx: &mut TestAppContext,
    folder: std::path::PathBuf,
) -> (
    VisualTestContext,
    VisualTestContext,
    Receiver<git_ui_core::commit_window::CommitWindowOutcome>,
) {
    init_app(cx);
    cx.run_until_parked();
    let editor_root = folder
        .parent()
        .expect("the folder has a parent")
        .to_path_buf();
    let editor_project = Project::test_with_worktree_trust(
        RealFs::new(None, cx.executor()),
        [editor_root.as_path()],
        cx,
    )
    .await;
    editor_project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    let editor_window =
        cx.add_window(|window, cx| MultiWorkspace::test_new(editor_project.clone(), window, cx));
    let mut editor_cx = VisualTestContext::from_window(editor_window.into(), cx);
    let outcome = editor_cx.update(|window, cx| {
        git_ui_core::commit_window::open_commit_window(folder.clone(), window, cx)
    });
    let commit_handle = cx
        .windows()
        .into_iter()
        .find(|handle| handle.window_id() != editor_window.window_id())
        .expect("the commit window opened");
    let commit_cx = VisualTestContext::from_window(commit_handle, cx);
    (editor_cx, commit_cx, outcome)
}

#[gpui::test]
async fn commit_and_push_in_the_standalone_window_pushes_before_closing(cx: &mut TestAppContext) {
    let (directory, root) = new_repository(cx);
    commit_file(FileToCommit {
        root: &root,
        name: "a.txt",
        content: "one\n",
        message: "base",
    });
    let remote = publish(&root);
    let published = head(&root);
    write(&root, "a.txt", "two\n");

    let (_editor_cx, mut commit_cx, outcome) = open_standalone(cx, root.clone()).await;

    wait_for(&mut commit_cx, "the commit button", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds(COMMIT_BUTTON).is_some()
    })
    .await;
    type_message(&mut commit_cx, "Pushed commit").await;
    click_when_commit_runs(&mut commit_cx, "Pushed commit", COMMIT_AND_PUSH_BUTTON).await;

    let answered = std::rc::Rc::new(std::cell::RefCell::new(
        None::<
            Result<
                git_ui_core::commit_window::CommitWindowOutcome,
                futures::channel::oneshot::Canceled,
            >,
        >,
    ));
    let probe = answered.clone();
    commit_cx.update(|_, cx| {
        let outcome = outcome;
        cx.spawn(async move |_cx| {
            let result = outcome.await;
            *probe.borrow_mut() = Some(result);
        })
        .detach();
    });
    wait_for(&mut commit_cx, "the push to land", |cx| {
        let _ = cx;
        resolve(&remote, "main") != published && answered.borrow().is_some()
    })
    .await;
    assert_eq!(
        resolve(&remote, "main"),
        head(&root),
        "the commit was pushed"
    );
    let outcome = answered
        .borrow()
        .as_ref()
        .expect("the caller was answered")
        .expect("the sender sent the outcome");
    assert_eq!(
        outcome,
        git_ui_core::commit_window::CommitWindowOutcome {
            closed: true,
            may_have_changed: true,
        }
    );
    let _ = directory;
}

/// A published repository with a linked worktree on `topic`, whose remote
/// `topic` has moved on through another clone, and a local change in the
/// worktree waiting to be committed: committing and pushing there is
/// rejected until the remote change is taken in.
fn diverged_linked_worktree(cx: &mut TestAppContext) -> (TempTree, PathBuf, PathBuf, PathBuf) {
    let (directory, root) = new_repository(cx);
    commit_file(FileToCommit {
        root: &root,
        name: "a.txt",
        content: "one\n",
        message: "base",
    });
    let remote = publish(&root);
    git(&root, &["branch", "-q", "topic"]);
    git(&root, &["push", "-q", "-u", "origin", "topic"]);
    git(&root, &["worktree", "add", "-q", "../linked", "topic"]);
    let linked = root
        .parent()
        .expect("the repository has a parent")
        .join("linked");
    let base = remote
        .parent()
        .expect("the remote has a parent")
        .to_path_buf();
    git(&base, &["clone", "-q", "remote.git", "other"]);
    let other = base.join("other");
    for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com")] {
        git(&other, &["config", key, value]);
    }
    git(&other, &["checkout", "-q", "topic"]);
    write(&other, "remote.txt", "remote\n");
    git(&other, &["add", "--all"]);
    git(&other, &["commit", "-q", "-m", "remote change"]);
    git(&other, &["push", "-q", "origin", "topic"]);
    write(&linked, "a.txt", "two\n");
    (directory, root, linked, remote)
}

type OutcomeProbe = std::rc::Rc<
    std::cell::RefCell<
        Option<
            Result<
                git_ui_core::commit_window::CommitWindowOutcome,
                futures::channel::oneshot::Canceled,
            >,
        >,
    >,
>;

fn track_outcome(
    commit_cx: &mut VisualTestContext,
    outcome: Receiver<git_ui_core::commit_window::CommitWindowOutcome>,
) -> OutcomeProbe {
    let answered = new_probe();
    let probe = answered.clone();
    commit_cx.update(|_, cx| {
        cx.spawn(async move |_cx| {
            let result = outcome.await;
            *probe.borrow_mut() = Some(result);
        })
        .detach();
    });
    answered
}

fn new_probe() -> OutcomeProbe {
    std::rc::Rc::new(std::cell::RefCell::new(None))
}

async fn open_diverged_linked(
    cx: &mut TestAppContext,
    message: &str,
) -> (TempTree, PathBuf, PathBuf, VisualTestContext, OutcomeProbe) {
    let (directory, _root, linked, remote) = diverged_linked_worktree(cx);
    let (_editor_cx, mut commit_cx, outcome) = open_standalone(cx, linked.clone()).await;
    wait_for(&mut commit_cx, "the commit button", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds(COMMIT_BUTTON).is_some()
    })
    .await;
    type_message(&mut commit_cx, message).await;
    click_when_commit_runs(&mut commit_cx, message, COMMIT_AND_PUSH_BUTTON).await;
    let answered = track_outcome(&mut commit_cx, outcome);
    (directory, linked, remote, commit_cx, answered)
}

async fn wait_for_rejection_prompt(commit_cx: &mut VisualTestContext) {
    wait_for(commit_cx, "the Push Rejected prompt", |cx| {
        cx.has_pending_prompt()
    })
    .await;
}

#[gpui::test]
async fn a_rejected_push_in_the_standalone_window_offers_merge_and_pushes_again(
    cx: &mut TestAppContext,
) {
    let (_directory, linked, remote, mut commit_cx, answered) =
        open_diverged_linked(cx, "Local topic commit").await;
    wait_for_rejection_prompt(&mut commit_cx).await;

    assert_eq!(
        commit_cx.pending_prompt(),
        Some((
            "Push Rejected".to_string(),
            "Push of the current branch \"topic\" was rejected. Remote changes need to be merged before pushing."
                .to_string()
        ))
    );
    assert!(
        answered.borrow().is_none(),
        "the caller is not told the window closed before the question is answered"
    );
    let panel = panel(&mut commit_cx).expect("the panel is behind the prompt");
    panel.read_with(&commit_cx, |panel, _| {
        assert!(
            panel.pending.commit_and_push_running(),
            "the commit-and-push sequence is still running while its prompt is unanswered"
        );
    });

    commit_cx.simulate_prompt_answer("Merge");
    wait_for(&mut commit_cx, "the window to close after merging", |_cx| {
        answered.borrow().is_some()
    })
    .await;

    assert_eq!(
        resolve(&remote, "topic"),
        head(&linked),
        "the merge was pushed"
    );
    assert_eq!(
        answered
            .borrow()
            .as_ref()
            .expect("the caller was answered")
            .expect("the sender sent the outcome")
            .clone(),
        git_ui_core::commit_window::CommitWindowOutcome {
            closed: true,
            may_have_changed: true,
        }
    );
}

#[gpui::test]
async fn cancelling_a_rejected_push_in_the_standalone_window_leaves_the_commit_unpushed(
    cx: &mut TestAppContext,
) {
    let (_directory, linked, remote, mut commit_cx, answered) =
        open_diverged_linked(cx, "Local topic commit").await;
    wait_for_rejection_prompt(&mut commit_cx).await;
    assert!(answered.borrow().is_none());

    commit_cx.simulate_prompt_answer("Cancel");
    // Cancelling reports the rejection as a warning notice that stays until
    // closed; dismissing it lets the window close.
    wait_for(&mut commit_cx, "the rejection notice", |cx| {
        !branch_notices(cx).is_empty()
    })
    .await;
    assert!(answered.borrow().is_none());
    let close = commit_cx
        .debug_bounds("CLOSE_BUTTON-balloon-close")
        .expect("the notice can be closed");
    commit_cx.simulate_click(close.center(), Modifiers::none());
    wait_for(
        &mut commit_cx,
        "the window to close after cancelling",
        |_cx| answered.borrow().is_some(),
    )
    .await;

    assert_eq!(
        git(&linked, &["log", "-1", "--format=%s"]),
        "Local topic commit",
        "the commit landed locally"
    );
    assert_ne!(
        resolve(&remote, "topic"),
        head(&linked),
        "cancelling leaves the commit unpushed"
    );
    assert!(!linked.join("remote.txt").exists(), "nothing was merged in");
}

/// The shown branch notices of the commit window's hidden workspace. A
/// window that is already gone has none to show, so this returns empty
/// instead of failing to enter it.
fn branch_notices(cx: &mut VisualTestContext) -> Vec<(Option<String>, String)> {
    let handle = cx.window_handle();
    if !cx.cx.read(|app| app.windows().contains(&handle)) {
        return Vec::new();
    }
    let Some(workspace) = cx.update(|window, cx| {
        let binding = window.root::<super::CommitWindowView>()?;
        binding.as_ref().and_then(|view| {
            view.read(cx)
                .state
                .built()
                .and_then(|built| built.workspace.upgrade())
        })
    }) else {
        return Vec::new();
    };
    workspace.read_with(cx, |workspace, cx| {
        workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| {
                view.downcast::<crate::branch_operations::branch_notification::BranchNotification>()
                    .ok()
            })
            .map(|notice| {
                let notice = notice.read(cx).notice();
                (
                    notice.title.as_ref().map(|title| title.to_string()),
                    notice.message.to_string(),
                )
            })
            .collect()
    })
}

#[gpui::test]
async fn a_push_without_a_remote_keeps_its_error_notice_in_the_standalone_window(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(FileToCommit {
        root: &root,
        name: "a.txt",
        content: "one\n",
        message: "base",
    });
    write(&root, "a.txt", "two\n");

    let (_editor_cx, mut commit_cx, outcome) = open_standalone(cx, root.clone()).await;
    wait_for(&mut commit_cx, "the commit button", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds(COMMIT_BUTTON).is_some()
    })
    .await;
    type_message(&mut commit_cx, "Local commit").await;
    click_when_commit_runs(&mut commit_cx, "Local commit", COMMIT_AND_PUSH_BUTTON).await;
    let answered = track_outcome(&mut commit_cx, outcome);

    // Wait for the notice itself, or for the window to be gone: a window
    // that closed at once never shows it, and then the still-open
    // assertion below is the failure, not this wait.
    let commit_handle = commit_cx.window_handle();
    wait_for(&mut commit_cx, "the push failure notice", |cx| {
        cx.cx.read(|app| !app.windows().contains(&commit_handle))
            || branch_notices(cx)
                .iter()
                .any(|(title, _)| title.as_deref() == Some("Push failed"))
    })
    .await;
    // The window itself is still in the app's window list while the notice
    // shows, not merely flagged removed: flush parked tasks so a removal
    // request has been processed by the framework, then the handle must
    // still be there. Reading the list this way also works when the window
    // is already gone, so this assertion is the failure, not a helper.
    commit_cx.run_until_parked();
    let still_open = commit_cx
        .cx
        .read(|cx| cx.windows().contains(&commit_handle));
    assert!(
        still_open,
        "the commit window is still open while its notice shows"
    );
    let notices = branch_notices(&mut commit_cx);
    assert_eq!(
        notices,
        vec![(
            Some("Push failed".to_string()),
            "No remote available to push to. Add a remote to be able to publish changes."
                .to_string()
        )]
    );
    assert_eq!(
        git(&root, &["log", "-1", "--format=%s"]),
        "Local commit",
        "the commit landed locally"
    );
    assert!(
        answered.borrow().is_none(),
        "the caller is not told the window closed while its error is still shown"
    );
    // Dismissing the notice (its close button) lets the window close.
    let close = commit_cx
        .debug_bounds("CLOSE_BUTTON-balloon-close")
        .expect("the notice can be closed");
    commit_cx.simulate_click(close.center(), Modifiers::none());
    wait_for(
        &mut commit_cx,
        "the window to close after the notice",
        |_cx| answered.borrow().is_some(),
    )
    .await;
    let _ = directory;
}

#[gpui::test]
async fn a_clean_folder_still_opens_the_commit_dialog(cx: &mut TestAppContext) {
    let (_directory, root) = new_repository(cx);
    commit_file(FileToCommit {
        root: &root,
        name: "a.txt",
        content: "one\n",
        message: "base",
    });
    let (_editor_cx, mut commit_cx, _outcome) = open_standalone(cx, root.clone()).await;
    wait_for(
        &mut commit_cx,
        "the commit button on a clean folder",
        |cx| {
            cx.update(|window, _| window.refresh());
            cx.debug_bounds(COMMIT_BUTTON).is_some()
        },
    )
    .await;
}

/// Dismissing the dialog while a plain commit that goes on to fail is
/// running: the window waits for the commit task to settle, and the
/// failure clearing that task must wake it up even though it reports
/// nothing on the panel (a cancellation notice is suppressed).
#[gpui::test]
async fn dismissing_the_dialog_while_a_failing_commit_runs_still_closes_the_window(
    cx: &mut TestAppContext,
) {
    let (directory, root) = new_repository(cx);
    commit_file(FileToCommit {
        root: &root,
        name: "a.txt",
        content: "a\n",
        message: "base",
    });
    install_hook(&root, "pre-commit", "sleep 1\nexit 1");
    write(&root, "a.txt", "changed\n");
    let before = head(&root);

    let (_editor_cx, mut commit_cx, outcome) = open_standalone(cx, root.clone()).await;
    wait_for(&mut commit_cx, "the commit button", |cx| {
        cx.update(|window, _| window.refresh());
        cx.debug_bounds(COMMIT_BUTTON).is_some()
    })
    .await;
    type_message(&mut commit_cx, "Refused while closing").await;
    click_when_commit_runs(&mut commit_cx, "Refused while closing", COMMIT_BUTTON).await;
    // The commit is running; dismissing now leaves the window waiting on it.
    commit_cx.dispatch_action(menu::Cancel);
    commit_cx.run_until_parked();

    let answered = std::rc::Rc::new(std::cell::RefCell::new(
        Option::<
            Result<
                git_ui_core::commit_window::CommitWindowOutcome,
                futures::channel::oneshot::Canceled,
            >,
        >::None,
    ));
    let answered_probe = answered.clone();
    commit_cx.update(|_, cx| {
        let outcome = outcome;
        cx.spawn(async move |_cx| {
            let result = outcome.await;
            *answered_probe.borrow_mut() = Some(result);
        })
        .detach();
    });
    wait_for(
        &mut commit_cx,
        "the window to close after the commit fails",
        |_cx| answered.borrow().is_some(),
    )
    .await;
    assert_eq!(head(&root), before, "nothing was committed");
    let _ = directory;
}
