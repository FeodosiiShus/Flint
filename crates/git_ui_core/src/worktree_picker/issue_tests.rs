use super::*;
use fs::FakeFs;
use gpui::{TestAppContext, VisualTestContext};
use project::{WorktreeSettings, project_settings::ProjectSettings};
use serde_json::json;
use settings::{Settings as _, SettingsStore};
use util::path;

struct Fixture {
    fs: Arc<FakeFs>,
    project: Entity<Project>,
    workspace: Entity<Workspace>,
    worktree_path: PathBuf,
    cx: VisualTestContext,
}

/// A project in one window and a linked worktree of it that is not open there.
async fn fixture(cx: &mut TestAppContext) -> Fixture {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        ProjectSettings::register(cx);
        WorktreeSettings::register(cx);
        workspace::WorkspaceSettings::register(cx);
        cx.set_global(db::AppDatabase::test_new());
    });
    let fs = FakeFs::new(cx.executor());
    cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
    fs.insert_tree(
        path!("/root"),
        json!({ "project": { ".git": {}, "file.txt": "" }, "worktrees": {} }),
    )
    .await;
    fs.insert_branches(path!("/root/project/.git").as_ref(), &["main"]);
    let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
    cx.executor().run_until_parked();
    let repository = project.read_with(cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .next()
            .expect("the repository is found")
            .clone()
    });
    let worktree_path = PathBuf::from(path!("/root/worktrees/linked"));
    cx.update(|cx| {
        repository.update(cx, |repository, _| {
            repository.create_worktree(
                git::repository::CreateWorktreeTarget::NewBranch {
                    branch_name: "linked".to_string(),
                    base_sha: Some("deadbeef".to_string()),
                },
                worktree_path.clone(),
            )
        })
    })
    .await
    .expect("the job ran")
    .expect("the worktree is created");
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let cx = VisualTestContext::from_window(window.into(), cx);
    Fixture {
        fs,
        project,
        workspace,
        worktree_path,
        cx,
    }
}

fn open_picker(fixture: &mut Fixture) -> Entity<WorktreePicker> {
    let project = fixture.project.clone();
    let workspace = fixture.workspace.clone();
    let picker = workspace.update_in(&mut fixture.cx, |workspace, window, cx| {
        let handle = workspace.weak_handle();
        workspace.toggle_modal(window, cx, |window, cx| {
            WorktreePicker::new_modal(project, handle, None, window, cx)
        });
        workspace
            .active_modal::<WorktreePicker>(cx)
            .expect("the picker is open")
    });
    fixture.cx.run_until_parked();
    picker
}

fn delete(picker: &Entity<WorktreePicker>, path: &Path, force: bool, cx: &mut VisualTestContext) {
    picker.update_in(cx, |picker, window, cx| {
        picker.picker.update(cx, |picker, cx| {
            let index = picker
                .delegate
                .matches
                .iter()
                .position(|entry| {
                    matches!(entry, WorktreeEntry::Worktree { worktree, .. } if worktree.path == path)
                })
                .expect("the worktree is listed");
            picker.delegate.delete_worktree(index, force, window, cx);
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
async fn deleting_a_worktree_closes_the_project_open_on_it_in_another_window(
    cx: &mut TestAppContext,
) {
    let mut fixture = fixture(cx).await;
    let worktree_path = fixture.worktree_path.clone();
    let worktree_project = Project::test(
        fixture.fs.clone(),
        [worktree_path.as_path()],
        &mut fixture.cx,
    )
    .await;
    let other_window = fixture
        .cx
        .add_window(|window, cx| MultiWorkspace::test_new(worktree_project, window, cx));
    let picker = open_picker(&mut fixture);

    delete(&picker, &worktree_path, false, &mut fixture.cx);

    let roots = other_window
        .read_with(&fixture.cx, |multi_workspace, cx| {
            multi_workspace
                .workspaces()
                .flat_map(|workspace| workspace.read(cx).root_paths(cx))
                .collect::<Vec<_>>()
        })
        .expect("the window stays open");
    assert!(
        roots.is_empty(),
        "the deleted worktree is still open: {roots:?}"
    );
}

#[gpui::test]
async fn create_now_says_that_it_detaches_head_and_where(cx: &mut TestAppContext) {
    let mut fixture = fixture(cx).await;
    let picker = open_picker(&mut fixture);
    let update = picker.update_in(&mut fixture.cx, |picker, window, cx| {
        picker.picker.update(cx, |picker, cx| {
            picker
                .delegate
                .update_matches("spike".to_string(), window, cx)
        })
    });
    update.await;
    picker.update(&mut fixture.cx, |picker, cx| {
        picker.picker.update(cx, |_, cx| cx.notify())
    });
    fixture.cx.run_until_parked();

    fixture.cx.update(|window, _| window.refresh());
    fixture.cx.run_until_parked();
    let row = fixture
        .cx
        .debug_bounds_with_prefix("worktree-create-row: ")
        .into_iter()
        .next()
        .map(|(_, bounds)| bounds)
        .expect("the create row is painted");
    assert_eq!(row.size.height, gpui::px(28.), "the create row is one line");
    fixture
        .cx
        .simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    fixture
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    fixture.cx.run_until_parked();
    fixture.cx.update(|window, _| window.refresh());
    fixture.cx.run_until_parked();

    let path = PathBuf::from(path!("/root/worktrees/project/spike/project"));
    let expected = format!(
        "worktree-create-outcome: Create Now: detached HEAD, no new branch · {}",
        path.compact().display()
    );
    assert!(
        fixture.cx.debug_bounds(expected.leak()).is_some(),
        "the create row's tooltip says what Create Now does"
    );
}

#[gpui::test]
async fn deleting_a_locked_worktree_says_why_it_cannot(cx: &mut TestAppContext) {
    let mut fixture = fixture(cx).await;
    let worktree_path = fixture.worktree_path.clone();
    let dot_git = fixture
        .fs
        .load(&worktree_path.join(".git"))
        .await
        .expect("the worktree has a .git file");
    let entry = PathBuf::from(dot_git.trim_start_matches("gitdir:").trim());
    fixture
        .fs
        .insert_file(entry.join("locked"), b"test lock\n".to_vec())
        .await;
    let picker = open_picker(&mut fixture);

    delete(&picker, &worktree_path, false, &mut fixture.cx);

    let (message, detail) = fixture.cx.pending_prompt().expect("the lock is reported");
    assert_eq!(
        message,
        "Worktree \"linked\" is locked and was not deleted."
    );
    assert!(detail.contains("test lock"), "{detail}");
    assert!(detail.contains("git worktree unlock"), "{detail}");
}
