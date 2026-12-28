use anyhow::Result;
use gpui::{AsyncApp, PromptLevel};

use super::Inner;
use crate::ProjectPanel;
use crate::prompts::RemovalKind;

impl Inner {
    /// Prompts the user to confirm whether they actually want to trash the
    /// file.
    ///
    /// Returns `true` if the user confirms, `false` otherwise.
    pub(super) async fn trash_prompt<S>(
        &self,
        names: &[S],
        dirty_buffers: usize,
        cx: &mut AsyncApp,
    ) -> Result<bool>
    where
        S: AsRef<str>,
    {
        let prompt = ProjectPanel::build_removal_prompt(RemovalKind::Trash, names, dirty_buffers);
        let answer = self
            .panel
            .update_in(cx, |_panel, window, cx| {
                let detail = prompt.shown_detail(cx);
                window.prompt(
                    PromptLevel::Warning,
                    &prompt.message,
                    detail.as_deref(),
                    &[prompt.confirmation_label, "Cancel"],
                    cx,
                )
            })?
            .await?;

        Ok(answer == 0)
    }
}
