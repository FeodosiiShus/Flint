use super::*;
use gpui::{TestAppContext, VisualTestContext};
use language::language_settings::AllLanguageSettings;
use project::{FakeFs, WorktreeSettings};
use serde_json::json;
use settings::SettingsStore;
use std::cell::RefCell;
use std::rc::Rc;
use theme::LoadThemes;
use util::path;
use workspace::{MultiWorkspace, WorkspaceSettings};

const DOT_GIT: &str = path!("/root/project/.git");

fn init_test(cx: &mut TestAppContext) {
    zlog::init_test();
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(LoadThemes::JustBase, cx);
        AllLanguageSettings::register(cx);
        editor::init(cx);
        ProjectSettings::register(cx);
        WorktreeSettings::register(cx);
        WorkspaceSettings::register(cx);
        cx.set_global(db::AppDatabase::test_new());
    });
}

async fn repository_project(
    branches: &[String],
    cx: &mut TestAppContext,
) -> (Arc<FakeFs>, Entity<Project>) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
    fs.insert_tree(
        path!("/root"),
        json!({
            "project": { ".git": {}, "src": { "main.rs": "fn main() {}" } },
            "other": { ".git": {}, "lib.rs": "" },
        }),
    )
    .await;
    let branch_refs: Vec<&str> = branches.iter().map(String::as_str).collect();
    fs.insert_branches(Path::new(DOT_GIT), &branch_refs);
    fs.insert_branches(Path::new(path!("/root/other/.git")), &["trunk", "api"]);
    let project = Project::test(
        fs.clone(),
        [
            path!("/root/project").as_ref(),
            path!("/root/other").as_ref(),
        ],
        cx,
    )
    .await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    (fs, project)
}

fn project_repository(project: &Entity<Project>, cx: &mut VisualTestContext) -> Entity<Repository> {
    project.read_with(cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .find(|repository| {
                repository.read(cx).work_directory_abs_path.as_ref()
                    == Path::new(path!("/root/project"))
            })
            .cloned()
            .expect("the project repository is open")
    })
}

fn open_dialog(
    workspace: &Entity<Workspace>,
    prefill: NewWorktreePrefill,
    cx: &mut VisualTestContext,
) -> Entity<NewWorktreeForm> {
    let prefill = NewWorktreePrefill {
        repository: prefill
            .repository
            .or_else(|| Some(PathBuf::from(path!("/root/project")))),
        ..prefill
    };
    workspace.update_in(cx, |workspace, window, cx| {
        open_new_worktree_dialog(workspace, prefill, window, cx)
    });
    cx.run_until_parked();
    dialog_form(workspace, cx).expect("the New Worktree dialog is open")
}

fn dialog_form(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<Entity<NewWorktreeForm>> {
    workspace.read_with(cx, |workspace, cx| {
        workspace
            .active_modal::<NewWorktreeModal>(cx)
            .map(|modal| modal.read(cx).form().clone())
    })
}

async fn worktree_refs(
    repository: &Entity<Repository>,
    cx: &mut VisualTestContext,
) -> Vec<(PathBuf, Option<String>)> {
    repository
        .update(cx, |repository, _| repository.worktrees())
        .await
        .expect("the job ran")
        .expect("git listed the worktrees")
        .into_iter()
        .map(|worktree| {
            (
                worktree.path,
                worktree.ref_name.map(|ref_name| ref_name.to_string()),
            )
        })
        .collect()
}

fn large_branch_names() -> Vec<String> {
    const BULK_BRANCHES: usize = 2_001;
    let mut names = Vec::with_capacity(BULK_BRANCHES + 3);
    names.push("main".to_string());
    names.push("worktree-target-one".to_string());
    names.push("worktree-target-two".to_string());
    names.extend((0..BULK_BRANCHES).map(|index| format!("bulk-branch-{index:04}")));
    names
}

async fn large_existing_dialog(
    cx: &mut TestAppContext,
) -> (
    Entity<Workspace>,
    Entity<Repository>,
    Entity<NewWorktreeForm>,
    VisualTestContext,
) {
    let branches = large_branch_names();
    let (_fs, project) = repository_project(&branches, cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("window is alive");
    let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
    visual_cx.run_until_parked();
    let repository = project_repository(&project, &mut visual_cx);
    let form = open_dialog(
        &workspace,
        NewWorktreePrefill {
            mode: Some(BranchMode::Existing),
            ..NewWorktreePrefill::default()
        },
        &mut visual_cx,
    );
    (workspace, repository, form, visual_cx)
}

fn bind_confirm_keys(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        cx.bind_keys([
            gpui::KeyBinding::new("enter", menu::Confirm, None),
            gpui::KeyBinding::new("cmd-enter", menu::SecondaryConfirm, None),
        ]);
    });
}

fn observe_events(
    form: &Entity<NewWorktreeForm>,
    cx: &mut VisualTestContext,
) -> (Rc<RefCell<Vec<NewWorktreeFormEvent>>>, Subscription) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let subscription = cx.update(|_, cx| {
        cx.subscribe(form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    (events, subscription)
}

#[gpui::test]
async fn enter_after_typing_with_many_branches_creates_the_typed_branch_once(
    cx: &mut TestAppContext,
) {
    let (workspace, repository, form, mut cx) = large_existing_dialog(cx).await;
    bind_confirm_keys(&mut cx);
    let (events, _subscription) = observe_events(&form, &mut cx);
    let expected_path = PathBuf::from(path!("/root/worktrees/project/worktree-target-one"));
    form.update_in(&mut cx, |form, window, cx| {
        assert!(
            form.branch_filter_is_focused(window, cx),
            "the branch filter has focus"
        );
    });

    cx.simulate_input("worktree-target-one");
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        events.borrow().is_empty(),
        "Enter waits for the filter: {:?}",
        events.borrow()
    );
    cx.executor().advance_clock(FILTER_DEBOUNCE);
    cx.run_until_parked();

    {
        let submits = events.borrow();
        assert_eq!(submits.len(), 1, "Enter submits once: {submits:?}");
        match &submits[0] {
            NewWorktreeFormEvent::Submit {
                request,
                in_new_window,
            } => {
                assert!(!in_new_window);
                assert_eq!(request.path, expected_path);
                assert_eq!(
                    request.branch,
                    WorktreeBranch::Existing {
                        name: "worktree-target-one".to_string()
                    }
                );
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
    assert!(
        dialog_form(&workspace, &mut cx).is_none(),
        "the dialog closes after creating"
    );
    let worktrees = worktree_refs(&repository, &mut cx).await;
    assert!(
        worktrees.contains(&(
            expected_path,
            Some("refs/heads/worktree-target-one".to_string())
        )),
        "{worktrees:?}"
    );
}

#[gpui::test]
async fn cmd_enter_after_typing_with_many_branches_creates_the_typed_branch_once(
    cx: &mut TestAppContext,
) {
    let (_workspace, repository, form, mut cx) = large_existing_dialog(cx).await;
    bind_confirm_keys(&mut cx);
    let (events, _subscription) = observe_events(&form, &mut cx);
    let windows_before = cx.update(|_, cx| cx.windows().len());
    let expected_path = PathBuf::from(path!("/root/worktrees/project/worktree-target-two"));

    cx.simulate_input("worktree-target-two");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    assert!(
        events.borrow().is_empty(),
        "Cmd+Enter waits for the filter: {:?}",
        events.borrow()
    );
    cx.executor().advance_clock(FILTER_DEBOUNCE);
    cx.run_until_parked();

    {
        let submits = events.borrow();
        assert_eq!(submits.len(), 1, "Cmd+Enter submits once: {submits:?}");
        match &submits[0] {
            NewWorktreeFormEvent::Submit {
                request,
                in_new_window,
            } => {
                assert!(*in_new_window);
                assert_eq!(request.path, expected_path);
                assert_eq!(
                    request.branch,
                    WorktreeBranch::Existing {
                        name: "worktree-target-two".to_string()
                    }
                );
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
    assert_eq!(cx.update(|_, cx| cx.windows().len()), windows_before + 1);
    let worktrees = worktree_refs(&repository, &mut cx).await;
    assert!(
        worktrees.contains(&(
            expected_path,
            Some("refs/heads/worktree-target-two".to_string())
        )),
        "{worktrees:?}"
    );
}

#[gpui::test]
async fn typing_more_after_enter_waits_for_the_new_filter(cx: &mut TestAppContext) {
    let (workspace, repository, form, mut cx) = large_existing_dialog(cx).await;
    bind_confirm_keys(&mut cx);
    let (events, _subscription) = observe_events(&form, &mut cx);
    let expected_path = PathBuf::from(path!("/root/worktrees/project/worktree-target-two"));

    cx.simulate_input("worktree-target");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("-two");
    cx.run_until_parked();
    assert!(
        events.borrow().is_empty(),
        "the waiting submit waits for the newer filter: {:?}",
        events.borrow()
    );
    cx.executor().advance_clock(FILTER_DEBOUNCE);
    cx.run_until_parked();

    {
        let submits = events.borrow();
        assert_eq!(submits.len(), 1, "Enter submits once: {submits:?}");
        match &submits[0] {
            NewWorktreeFormEvent::Submit {
                request,
                in_new_window,
            } => {
                assert!(!in_new_window);
                assert_eq!(request.path, expected_path);
                assert_eq!(
                    request.branch,
                    WorktreeBranch::Existing {
                        name: "worktree-target-two".to_string()
                    }
                );
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
    assert!(
        dialog_form(&workspace, &mut cx).is_none(),
        "the dialog closes after creating"
    );
    let worktrees = worktree_refs(&repository, &mut cx).await;
    assert!(
        worktrees.contains(&(
            expected_path,
            Some("refs/heads/worktree-target-two".to_string())
        )),
        "{worktrees:?}"
    );
    assert!(
        !worktrees
            .iter()
            .any(|(path, _)| path.ends_with("worktree-target-one")),
        "only the newer typed branch is made: {worktrees:?}"
    );
}

#[gpui::test]
async fn enter_with_a_filter_that_settles_to_no_match_creates_nothing_and_shows_the_error(
    cx: &mut TestAppContext,
) {
    let (workspace, _repository, form, mut cx) = large_existing_dialog(cx).await;
    bind_confirm_keys(&mut cx);
    let (events, _subscription) = observe_events(&form, &mut cx);

    cx.simulate_input("zzzzzzzz");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.executor().advance_clock(FILTER_DEBOUNCE);
    cx.run_until_parked();

    assert!(
        events.borrow().is_empty(),
        "an invalid form creates nothing: {:?}",
        events.borrow()
    );
    assert!(
        dialog_form(&workspace, &mut cx).is_some(),
        "the dialog stays open"
    );
    form.read_with(&mut cx, |form, cx| {
        assert_eq!(
            form.shown_branch_problem(cx).as_deref(),
            Some("Choose the branch to check out")
        );
    });
}
