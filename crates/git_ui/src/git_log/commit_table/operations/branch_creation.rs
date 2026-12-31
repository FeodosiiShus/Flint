use futures::channel::oneshot;
use gpui::{App, Window};

use crate::branch_operations::BranchContext;
use crate::branch_operations::checkout::{CreateBranchRequest, create_branch_from};
use crate::branch_operations::new_branch_dialog::NewBranchRequest;

pub(super) fn create_branch(
    context: BranchContext,
    request: NewBranchRequest,
    start_point: String,
    window: &mut Window,
    cx: &mut App,
    completion: oneshot::Sender<anyhow::Result<()>>,
) {
    // A new branch from a commit starts at that commit itself, not at the
    // peeled end of a branch name, so no tracking branch is set up.
    let request = CreateBranchRequest {
        name: request.name,
        start: start_point,
        checkout: request.checkout,
        overwrite: request.overwrite,
        peel_start: true,
    };
    // The shared flow saves documents first, which updates the workspace this
    // call can already be inside. The deferred call is only dropped with the window, and the
    // dialog that waits for the result is gone with it.
    window.defer(cx, move |window, cx| {
        create_branch_from(context, request, window, cx, Some(completion));
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{TestAppContext, VisualTestContext};
    use project::{FakeFs, Project};
    use serde_json::json;
    use settings::SettingsStore;
    use util::path;

    use super::super::BatchNotices;
    use super::*;
    use crate::branch_operations::NoticeSeverity;

    const HEAD_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    async fn created_notice(
        checkout: bool,
        start_point: &str,
        cx: &mut TestAppContext,
    ) -> (NoticeSeverity, String) {
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
            cx.set_global(BatchNotices::default());
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            Path::new(path!("/root")),
            json!({ "project": { ".git": {}, "file.txt": "content" } }),
        )
        .await;
        let dot_git = Path::new(path!("/root/project/.git"));
        fs.set_head_for_repo(&dot_git, &[("file.txt", "content".to_string())], HEAD_SHA);
        fs.insert_branches(&dot_git, &["main"]);
        // The fake repository resolves only names it has a ref or a history for.
        fs.set_ref_for_repo(&dot_git, HEAD_SHA, HEAD_SHA);
        let project = Project::test(fs.clone(), [Path::new(path!("/root/project"))], cx).await;
        cx.run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project
                .active_repository(cx)
                .expect("the project has a repository")
        });
        let window = cx.add_window(|window, cx| {
            workspace::MultiWorkspace::test_new(project.clone(), window, cx)
        });
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .expect("the window is open");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let context = BranchContext::new(workspace.downgrade(), repository);
        let (sender, _receiver) = oneshot::channel();
        workspace.update_in(&mut cx, |_workspace, window, cx| {
            create_branch(
                context,
                NewBranchRequest {
                    name: "feature".to_string(),
                    checkout,
                    overwrite: false,
                },
                start_point.to_string(),
                window,
                cx,
                sender,
            );
        });
        cx.run_until_parked();
        // The shared checkout step reports through the workspace, not through
        // the log's BatchNotices, so read the notice the user would see.
        let notices: Vec<(NoticeSeverity, String)> = workspace.read_with(&cx, |workspace, cx| {
            workspace
                .notification_views()
                .into_iter()
                .filter_map(|view| view.downcast::<crate::branch_operations::branch_notification::BranchNotification>().ok())
                .map(|notification| {
                    notification.read_with(cx, |notification, _| {
                        let notice = notification.notice();
                        (notice.severity, notice.message.to_string())
                    })
                })
                .collect()
        });
        assert_eq!(
            notices.len(),
            1,
            "exactly one branch notice is shown: {notices:?}"
        );
        notices
            .first()
            .cloned()
            .expect("the branch creation is reported")
    }

    #[gpui::test]
    async fn creating_a_checked_out_branch_reports_success(cx: &mut TestAppContext) {
        let (severity, message) = created_notice(true, HEAD_SHA, cx).await;
        assert_eq!(severity, NoticeSeverity::Success);
        assert_eq!(message, "Checked out new branch feature from 01234567");
    }

    #[gpui::test]
    async fn creating_a_branch_without_checkout_reports_success(cx: &mut TestAppContext) {
        let (severity, message) = created_notice(false, "HEAD", cx).await;
        assert_eq!(severity, NoticeSeverity::Success);
        assert_eq!(message, "Branch feature was created");
    }
}
