use futures::channel::oneshot;
use gpui::{App, Window};

use super::{error_output, notify};
use crate::branch_operations::new_branch_dialog::NewBranchRequest;
use crate::branch_operations::{BranchContext, BranchNotice};
use crate::merge_tool::conflict_resolution::labels::short_hash;

pub(super) fn create_branch(
    context: BranchContext,
    request: NewBranchRequest,
    start_point: String,
    window: &mut Window,
    cx: &mut App,
    completion: oneshot::Sender<anyhow::Result<()>>,
) {
    let short = short_hash(&start_point);
    let NewBranchRequest {
        name,
        checkout,
        overwrite,
    } = request;
    let receiver = context.repository.update(cx, |repository, _| {
        repository.create_branch_at(name.clone(), start_point, checkout, overwrite)
    });
    window
        .spawn(cx, async move |cx| {
            let result = match receiver.await {
                Ok(Ok(())) if checkout => {
                    notify(
                        &context,
                        BranchNotice::success(format!(
                            "Checked out new branch {name} from {short}"
                        )),
                        cx,
                    );
                    Ok(())
                }
                Ok(Ok(())) => {
                    notify(
                        &context,
                        BranchNotice::success(format!("Branch {name} was created")),
                        cx,
                    );
                    Ok(())
                }
                Ok(Err(error)) => {
                    let message = error_output(&error);
                    notify(
                        &context,
                        BranchNotice::error(message.clone())
                            .title(format!("Could not create new branch {name}")),
                        cx,
                    );
                    Err(anyhow::anyhow!(message))
                }
                Err(_) => Err(anyhow::anyhow!("The git operation was cancelled")),
            };
            completion.send(result).ok();
        })
        .detach();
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

    async fn created_severity(checkout: bool, cx: &mut TestAppContext) -> NoticeSeverity {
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
        fs.set_head_for_repo(&dot_git, &[("file.txt", "content".to_string())], "deadbeef");
        fs.insert_branches(&dot_git, &["main"]);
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
                "HEAD".to_string(),
                window,
                cx,
                sender,
            );
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let notices = cx.global::<BatchNotices>().0.borrow();
            assert_eq!(notices.len(), 1);
            notices[0].severity
        })
    }

    #[gpui::test]
    async fn creating_a_checked_out_branch_reports_success(cx: &mut TestAppContext) {
        assert_eq!(created_severity(true, cx).await, NoticeSeverity::Success);
    }

    #[gpui::test]
    async fn creating_a_branch_without_checkout_reports_success(cx: &mut TestAppContext) {
        assert_eq!(created_severity(false, cx).await, NoticeSeverity::Success);
    }
}
