use crate::ProjectPanel;
use git::status::FileStatus;
use gpui::{AsyncWindowContext, Context, PromptLevel, WeakEntity, Window};
use language::Buffer;
use notifications::status_toast::StatusToast;
use project::ProjectPath;
use ui::{Color, Icon, IconName, IconSize, prelude::*};
use util::{ResultExt as _, maybe};

impl ProjectPanel {
    pub(crate) fn restore_file(
        &mut self,
        action: &git::RestoreFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        maybe!({
            let selection = self.selection?;
            let project = self.project.read(cx);

            let (_worktree, entry) = self.selected_sub_entry(cx)?;
            if entry.is_dir() {
                return None;
            }

            let project_path = project.path_for_entry(selection.entry_id, cx)?;

            let git_store = project.git_store();
            let (repository, repo_path) = git_store
                .read(cx)
                .repository_and_path_for_project_path(&project_path, cx)?;

            let snapshot = repository.read(cx).snapshot();
            let status: FileStatus = snapshot.status_for_path(&repo_path)?.status;
            if !status.is_modified() && !status.is_deleted() {
                return None;
            }

            let file_name = entry.path.file_name()?.to_string();

            let answer = if !action.skip_prompt {
                let prompt = format!("Discard changes to “{file_name}”?");
                Some(window.prompt(
                    PromptLevel::Warning,
                    &prompt,
                    None,
                    &["Restore", "Cancel"],
                    cx,
                ))
            } else {
                None
            };

            cx.spawn_in(window, async move |panel, cx| {
                if let Some(answer) = answer
                    && answer.await != Ok(0)
                {
                    return anyhow::Ok(());
                }

                let task = panel.update(cx, |_panel, cx| {
                    repository.update(cx, |repo, cx| {
                        repo.checkout_files("HEAD", vec![repo_path], cx)
                    })
                })?;

                // The file is as it was, so reloading it would only drop unsaved text.
                if let Err(error) = task.await {
                    let message = format!("Failed to restore {file_name}: {error}");
                    return show_error(&panel, message, cx);
                }

                reload_buffer(&panel, project_path, &file_name, cx).await
            })
            .detach_and_log_err(cx);

            Some(())
        });
    }
}

async fn reload_buffer(
    panel: &WeakEntity<ProjectPanel>,
    project_path: ProjectPath,
    file_name: &str,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let reload = panel.update(cx, |panel, cx| {
        let buffer: gpui::Entity<Buffer> =
            panel.project.read(cx).get_open_buffer(&project_path, cx)?;
        Some(buffer.update(cx, |buffer, cx| buffer.reload(cx)))
    })?;
    let Some(reload) = reload else {
        return Ok(());
    };
    // Cancelled means that a newer reload took over, which is not a failure.
    if let Ok(Err(error)) = reload.await {
        let message = format!("Restored {file_name}, but failed to reload it: {error}");
        show_error(panel, message, cx)?;
    }
    Ok(())
}

fn show_error(
    panel: &WeakEntity<ProjectPanel>,
    message: String,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    panel.update(cx, |panel, cx| {
        let toast = StatusToast::new(message, cx, |this, cx| {
            this.icon(
                Icon::new(IconName::XCircle)
                    .size(IconSize::Small)
                    .color(Color::Custom(ui::danger_color(cx))),
            )
        });
        panel
            .workspace
            .update(cx, |workspace, cx| {
                workspace.toggle_status_toast(toast, cx);
            })
            .log_err();
    })
}
