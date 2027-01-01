use super::super::Harness;
use crate::branch_operations::operation_tests::trust_all_worktrees;
use crate::git_panel::GitPanel;
use crate::git_panel::workflow_tests::commit_message;
use fs::RealFs;
use gpui::{Focusable as _, TestAppContext, VisualTestContext};
use project::Project;
use settings::SettingsStore;
use util::test::TempTree;
use workspace::{MultiWorkspace, Workspace};

impl Harness {
    pub(in crate::git_panel::workflow_tests) async fn open(
        cx: &mut TestAppContext,
        directory: TempTree,
    ) -> Self {
        Self::open_roots(cx, directory, &["project"]).await
    }

    pub(in crate::git_panel::workflow_tests) async fn open_roots(
        cx: &mut TestAppContext,
        directory: TempTree,
        roots: &[&str],
    ) -> Self {
        let mut harness = Self::start(cx, directory, roots, |_, _, _| {}).await;
        harness.wait_for_commit_buffer().await;
        harness
    }

    pub(in crate::git_panel::workflow_tests) async fn open_without_repository(
        cx: &mut TestAppContext,
        directory: TempTree,
    ) -> Self {
        Self::start(cx, directory, &["project"], |_, _, _| {}).await
    }

    /// Opens the commit dialog in the same turn that creates the panel, as a user who presses
    /// the shortcut right after opening a project does.
    pub(in crate::git_panel::workflow_tests) async fn open_with_commit_modal_at_startup(
        cx: &mut TestAppContext,
        directory: TempTree,
    ) -> Self {
        Self::start(cx, directory, &["project"], |workspace, window, cx| {
            let focus_handle = workspace.focus_handle(cx);
            window.focus(&focus_handle, cx);
            window.dispatch_action(Box::new(git::Commit), cx);
        })
        .await
    }

    pub(in crate::git_panel::workflow_tests) async fn open_without_commit_languages(
        cx: &mut TestAppContext,
        directory: TempTree,
    ) -> Self {
        Self::start_without_commit_languages(cx, directory, &["project"]).await
    }

    pub(in crate::git_panel::workflow_tests) async fn start_without_commit_languages(
        cx: &mut TestAppContext,
        directory: TempTree,
        roots: &[&str],
    ) -> Self {
        Self::start_inner(cx, directory, roots, false, |_, _, _| {}).await
    }

    pub(in crate::git_panel::workflow_tests) async fn start(
        cx: &mut TestAppContext,
        directory: TempTree,
        roots: &[&str],
        after_panel: impl FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>),
    ) -> Self {
        Self::start_inner(cx, directory, roots, true, after_panel).await
    }

    pub(in crate::git_panel::workflow_tests) async fn start_inner(
        cx: &mut TestAppContext,
        directory: TempTree,
        roots: &[&str],
        register_commit_languages: bool,
        after_panel: impl FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>),
    ) -> Self {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
            project::trusted_worktrees::init(
                project::trusted_worktrees::DbTrustedPaths::default(),
                cx,
            );
        });
        let paths = roots
            .iter()
            .map(|root| directory.path().join(root))
            .collect::<Vec<_>>();
        let project = Project::test_with_worktree_trust(
            RealFs::new(None, cx.executor()),
            paths.iter().map(std::path::PathBuf::as_path),
            cx,
        )
        .await;
        project
            .update(cx, |project, cx| project.git_scans_complete(cx))
            .await;
        trust_all_worktrees(&project, cx);
        cx.run_until_parked();
        if register_commit_languages {
            commit_message::register_commit_languages(&project, cx);
        }
        cx.run_until_parked();
        let first_root = paths.first().expect("there is a root").clone();
        let repository = project.read_with(cx, |project, cx| {
            project
                .repositories(cx)
                .values()
                .find(|repository| {
                    repository.read(cx).work_directory_abs_path.as_ref() == first_root
                })
                .cloned()
        });
        if let Some(repository) = repository {
            repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));
        }
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .expect("the window is open");
        let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(&mut visual_cx, |workspace, window, cx| {
            let panel = GitPanel::new_test(workspace, window, cx);
            workspace.add_panel(panel.clone(), window, cx);
            after_panel(workspace, window, cx);
            panel
        });
        Self {
            directory,
            project,
            workspace,
            panel,
            cx: visual_cx,
        }
    }
}
