use super::*;
use futures::channel::oneshot;
use git::repository::{Branch as GitBranch, CommitSummary};
use gpui::{TestAppContext, VisualTestContext};
use language::language_settings::AllLanguageSettings;
use project::{FakeFs, WorktreeSettings};
use settings::SettingsStore;
use std::cell::RefCell;
use std::rc::Rc;
use theme::LoadThemes;
use workspace::WorkspaceSettings;

fn branch(ref_name: &str, is_head: bool, commit_timestamp: i64) -> GitBranch {
    GitBranch {
        slashed_remote: None,
        is_head,
        ref_name: ref_name.to_string().into(),
        upstream: None,
        most_recent_commit: Some(CommitSummary {
            sha: "deadbeef".into(),
            subject: "commit".into(),
            commit_timestamp,
            author_name: "author".into(),
            has_parent: true,
        }),
    }
}

fn worktree(path: &str, branch: Option<&str>, is_main: bool) -> GitWorktree {
    GitWorktree {
        path: PathBuf::from(path),
        ref_name: branch.map(|branch| format!("refs/heads/{branch}").into()),
        sha: "deadbeef".into(),
        is_main,
        is_bare: false,
    }
}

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

#[derive(Default)]
struct ManualBackend {
    pending: RefCell<Vec<(PathBuf, oneshot::Sender<Result<RepositoryRefs>>)>>,
}

impl ManualBackend {
    fn answer(&self, path: &str, refs: RepositoryRefs) -> bool {
        let mut pending = self.pending.borrow_mut();
        let Some(index) = pending
            .iter()
            .position(|(pending_path, _)| pending_path == Path::new(path))
        else {
            panic!("no load of {path} is waiting");
        };
        let (_, sender) = pending.remove(index);
        sender.send(Ok(refs)).is_ok()
    }
}

impl WorktreeFormBackend for ManualBackend {
    fn load_refs(
        &self,
        repository: &WorktreeFormRepository,
        cx: &mut App,
    ) -> Task<Result<RepositoryRefs>> {
        let (sender, receiver) = oneshot::channel();
        self.pending
            .borrow_mut()
            .push((repository.work_directory.clone(), sender));
        cx.background_spawn(async move { receiver.await? })
    }
}

fn refs_for_repository(anchor: &str, branches: Vec<GitBranch>) -> RepositoryRefs {
    RepositoryRefs {
        branches,
        worktrees: vec![worktree(anchor, Some("main"), true)],
        default_branch: None,
        anchor_path: PathBuf::from(anchor),
    }
}

fn manual_form_with<'a>(
    repositories: &[&str],
    prefill: NewWorktreePrefill,
    cx: &'a mut TestAppContext,
) -> (
    Rc<ManualBackend>,
    Entity<NewWorktreeForm>,
    &'a mut VisualTestContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    let backend = Rc::new(ManualBackend::default());
    let repositories: Vec<WorktreeFormRepository> = repositories
        .iter()
        .map(|path| WorktreeFormRepository::new(PathBuf::from(path)))
        .collect();
    let (form, cx) = cx.add_window_view({
        let backend: Rc<dyn WorktreeFormBackend> = backend.clone();
        move |window, cx| NewWorktreeForm::new(backend, fs, repositories, prefill, window, cx)
    });
    (backend, form, cx)
}

fn manual_form<'a>(
    repositories: &[&str],
    cx: &'a mut TestAppContext,
) -> (
    Rc<ManualBackend>,
    Entity<NewWorktreeForm>,
    &'a mut VisualTestContext,
) {
    manual_form_with(repositories, NewWorktreePrefill::default(), cx)
}

#[gpui::test]
async fn a_prefilled_branch_name_fills_the_name_field(cx: &mut TestAppContext) {
    let (_backend, form, cx) = manual_form_with(
        &["/work/app"],
        NewWorktreePrefill {
            branch_name: Some("feature/prefilled".to_string()),
            ..NewWorktreePrefill::default()
        },
        cx,
    );
    cx.run_until_parked();
    let editor = form.read_with(cx, |form, _| form.branch_name_editor().clone());
    assert_eq!(
        editor.read_with(cx, |editor, cx| editor.text(cx)),
        "feature/prefilled"
    );
    form.read_with(cx, |form, _| assert_eq!(form.mode(), BranchMode::New));
}

#[gpui::test]
async fn submitting_an_invalid_form_requests_nothing(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    form.update(cx, |form, cx| form.submit(false, cx));
    cx.run_until_parked();
    assert!(events.borrow().is_empty());
}

#[gpui::test]
async fn the_current_branch_has_no_other_worktree_to_open(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository(
            "/work/app",
            vec![
                branch("refs/heads/main", true, 2),
                branch("refs/heads/topic", false, 1),
            ]
        )
    ));
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        form.set_mode(BranchMode::Existing, window, cx)
    });
    cx.run_until_parked();
    let list = form.read_with(cx, |form, _| form.branch_list().clone());
    list.update_in(cx, |picker, window, cx| {
        let index = picker
            .delegate
            .visible_entries()
            .iter()
            .position(|entry| entry.name.as_ref() == "main")
            .expect("main listed");
        picker.set_selected_index(index, None, true, window, cx);
    });
    cx.run_until_parked();
    let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
    cx.run_until_parked();
    assert!(events.borrow().is_empty());
    form.read_with(cx, |form, cx| {
        assert_eq!(
            form.branch_problem(cx).as_deref(),
            Some("main is checked out in this worktree")
        );
    });
}

#[gpui::test]
async fn a_checked_out_branch_opens_its_worktree_only_in_existing_mode(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    let refs = RepositoryRefs {
        branches: vec![
            branch("refs/heads/main", true, 2),
            branch("refs/heads/topic", false, 1),
        ],
        worktrees: vec![
            worktree("/work/app", Some("main"), true),
            worktree("/work/trees/topic", Some("topic"), false),
        ],
        default_branch: None,
        anchor_path: PathBuf::from("/work/app"),
    };
    assert!(backend.answer("/work/app", refs));
    cx.run_until_parked();
    let events: Rc<RefCell<Vec<NewWorktreeFormEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&form, move |_, event: &NewWorktreeFormEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
    });
    form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
    assert!(events.borrow().is_empty());
    form.update_in(cx, |form, window, cx| {
        form.set_mode(BranchMode::Existing, window, cx)
    });
    cx.run_until_parked();
    let list = form.read_with(cx, |form, _| form.branch_list().clone());
    list.update_in(cx, |picker, window, cx| {
        let index = picker
            .delegate
            .visible_entries()
            .iter()
            .position(|entry| entry.name.as_ref() == "topic")
            .expect("topic listed");
        picker.set_selected_index(index, None, true, window, cx);
    });
    cx.run_until_parked();
    form.update(cx, |form, cx| form.open_checked_out_worktree(cx));
    cx.run_until_parked();
    assert_eq!(
        events.borrow().as_slice(),
        [NewWorktreeFormEvent::OpenWorktree(PathBuf::from(
            "/work/trees/topic"
        ))]
    );
}

#[gpui::test]
async fn switching_the_mode_moves_focus_to_its_field(cx: &mut TestAppContext) {
    let (backend, form, cx) = manual_form(&["/work/app"], cx);
    cx.run_until_parked();
    assert!(backend.answer(
        "/work/app",
        refs_for_repository("/work/app", vec![branch("refs/heads/main", true, 2)])
    ));
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        form.set_mode(BranchMode::Existing, window, cx)
    });
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        assert!(
            form.branch_filter()
                .focus_handle(cx)
                .contains_focused(window, cx)
        );
        form.set_mode(BranchMode::New, window, cx);
    });
    cx.run_until_parked();
    form.update_in(cx, |form, window, cx| {
        assert!(
            form.branch_name_editor()
                .focus_handle(cx)
                .contains_focused(window, cx)
        );
    });
}
