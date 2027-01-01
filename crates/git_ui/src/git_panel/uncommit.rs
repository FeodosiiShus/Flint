use super::*;

/// Undoing the last commit, after confirming it was not pushed.
pub(crate) struct Uncommit;

impl Uncommit {
    pub(crate) fn uncommit(
        &self,
        panel: &mut GitPanel,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        // Replacing a running commit or uncommit would drop its completion.
        if panel.pending.commit_running() {
            return;
        }
        let Some(repo) = panel.active_repository.clone() else {
            return;
        };

        let confirmation = self.check_for_pushed_commits(panel, window, cx);
        let prior_head = CommitTextSuggester.load_commit_details(panel, "HEAD".to_string(), cx);

        let task = cx.spawn_in(window, async move |this, cx| {
            let result = undo_confirmed_commit(&repo, cx, confirmation, prior_head).await;

            this.update_in(cx, |this, window, cx| {
                this.pending.clear_commit_task();
                cx.notify();
                match result {
                    Ok(None) => {}
                    Ok(Some(prior_commit)) => {
                        // Leaving amend mode restores the draft, so it has to come first.
                        AmendAndToggles::set_amend_pending(this, false, cx);
                        this.commit_message.editor().update(cx, |editor, cx| {
                            editor.set_text(prior_commit.message, window, cx)
                        });
                        CommitTextSuggester.refresh_commit_message_language(this, cx);
                    }
                    Err(e) => panel_show_error_toast(this, "reset", e, cx),
                }
            })
            .ok();
        });

        panel.pending.set_commit_task(task);
    }

    fn check_for_pushed_commits(
        &self,
        panel: &mut GitPanel,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> impl Future<Output = anyhow::Result<bool>> + use<> {
        let repo = panel.active_repository.clone();
        let mut cx = window.to_async(cx);

        async move {
            let repo = repo.context("No active repository")?;

            let pushed_to: Vec<SharedString> = repo
                .update(&mut cx, |repo, _| repo.check_for_pushed_commits())
                .await??;

            if pushed_to.is_empty() {
                Ok(true)
            } else {
                #[derive(strum::EnumIter, strum::VariantNames)]
                #[strum(serialize_all = "title_case")]
                enum CancelUncommit {
                    Cancel,
                    Uncommit,
                }
                let detail = format!(
                    "This commit was already pushed to {}.",
                    pushed_to.into_iter().join(", ")
                );
                let result = cx
                    .update(|window, cx| prompt("Are you sure?", Some(&detail), window, cx))?
                    .await?;

                match result {
                    CancelUncommit::Cancel => Ok(false),
                    CancelUncommit::Uncommit => Ok(true),
                }
            }
        }
    }
}
