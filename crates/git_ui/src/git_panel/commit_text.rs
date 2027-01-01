use super::*;

/// Describing the commit being written: suggesting its message, loading the
/// previous commit's message for an amend, and asking the repository for
/// commit details and templates.
pub(crate) struct CommitTextSuggester;

impl CommitTextSuggester {
    pub(crate) fn load_last_commit_message(
        &self,
        panel: &mut GitPanel,
        cx: &mut Context<GitPanel>,
    ) {
        let Some(head_commit) = CommitTextSuggester.head_commit(panel, cx) else {
            return;
        };

        let recent_sha = head_commit.sha.to_string();
        let detail_task = self.load_commit_details(panel, recent_sha, cx);
        let version = panel.commit_message.buffer().clone().read(cx).version();
        cx.spawn(async move |this, cx| {
            if let Ok(message) = detail_task.await.map(|detail| detail.message) {
                this.update(cx, |this, cx| {
                    let buffer = this.commit_message.buffer().clone();
                    // Amend was left, or the message typed over, while the commit loaded.
                    if !this.commit_toggles.amend_pending()
                        || buffer.read(cx).has_edits_since(&version)
                    {
                        return;
                    }
                    buffer.update(cx, |buffer, cx| {
                        let start = buffer.anchor_before(0);
                        let end = buffer.anchor_after(buffer.len());
                        buffer.edit([(start..end, message)], None, cx);
                    });
                    CommitTextSuggester.refresh_commit_message_language(this, cx);
                })
                .log_err();
            }
        })
        .detach();
    }

    pub(crate) fn custom_or_suggested_commit_message(
        &self,
        panel: &GitPanel,

        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> Option<String> {
        let git_commit_language = panel
            .commit_message
            .editor()
            .read(cx)
            .language_at(MultiBufferOffset(0), cx);
        let message = panel.commit_message.editor().read(cx).text(cx);
        if message.is_empty() {
            return self
                .suggest_commit_message(panel, cx)
                .filter(|message| !message.trim().is_empty());
        } else if message.trim().is_empty() {
            return None;
        }
        let buffer = cx.new(|cx| {
            let mut buffer = Buffer::local(message, cx);
            buffer.set_language(git_commit_language, cx);
            buffer
        });
        let editor = cx.new(|cx| Editor::for_buffer(buffer, None, window, cx));
        let wrapped_message = editor.update(cx, |editor, cx| {
            editor.select_all(&Default::default(), window, cx);
            editor.rewrap(
                RewrapOptions {
                    override_language_settings: false,
                    preserve_existing_whitespace: true,
                    line_length: None,
                },
                cx,
            );
            editor.text(cx)
        });
        if wrapped_message.trim().is_empty() {
            return None;
        }
        Some(wrapped_message)
    }

    pub(crate) fn has_commit_message(&self, panel: &GitPanel, cx: &mut Context<GitPanel>) -> bool {
        let text = panel.commit_message.editor().read(cx).text(cx);
        if !text.trim().is_empty() {
            true
        } else if text.is_empty() {
            self.suggest_commit_message(panel, cx)
                .is_some_and(|text| !text.trim().is_empty())
        } else {
            false
        }
    }

    pub(crate) fn message_keeps_git_comment_lines(&self, panel: &GitPanel, cx: &App) -> bool {
        let mut message = panel.commit_message.editor().read(cx).text(cx);
        if message.is_empty() {
            message = CommitTextSuggester
                .suggest_commit_message(panel, cx)
                .unwrap_or_default();
        }
        panel
            .commit_message
            .message_has_template_or_merge_comment_lines(&panel.active_repository, &message, cx)
    }

    /// The repository's files with edits that aren't saved yet. A file that changed on disk
    /// after it was loaded is left alone, as IntelliJ never saves a document over a file
    /// that changed externally; so are git-ignored files and files of other repositories.
    pub(crate) fn suggest_commit_message(&self, panel: &GitPanel, cx: &App) -> Option<String> {
        if let Some(merge_message) = panel
            .active_repository
            .as_ref()
            .and_then(|repo| repo.read(cx).merge.message.as_ref())
        {
            return Some(merge_message.to_string());
        }

        let git_status_entry = self.suggested_entry(panel)?;
        let action_text = suggested_action(git_status_entry)?;

        let file_name = git_status_entry
            .repo_path
            .file_name()
            .unwrap_or_default()
            .to_string();

        Some(format!("{} {}", action_text, file_name))
    }

    pub(crate) fn suggested_entry<'a>(&self, panel: &'a GitPanel) -> Option<&'a GitStatusEntry> {
        if let Some(staged_entry) = panel.changes.single_staged_entry() {
            return Some(staged_entry);
        }
        if panel.changes.total_staged_count() == 0 {
            return panel.changes.single_tracked_entry();
        }
        None
    }

    pub(crate) fn head_commit(&self, panel: &GitPanel, cx: &App) -> Option<CommitDetails> {
        panel
            .active_repository
            .as_ref()
            .and_then(|repo| repo.read(cx).head_commit.as_ref())
            .cloned()
    }

    pub(crate) fn load_commit_details(
        &self,
        panel: &GitPanel,
        sha: String,
        cx: &mut Context<GitPanel>,
    ) -> Task<anyhow::Result<CommitDetails>> {
        let Some(repo) = panel.active_repository.clone() else {
            return Task::ready(Err(anyhow::anyhow!("no active repo")));
        };
        repo.update(cx, |repo, cx| repo.show_commit(sha, cx))
    }

    pub(crate) fn load_commit_template(
        &self,
        panel: &GitPanel,
        cx: &mut Context<GitPanel>,
    ) -> Task<anyhow::Result<Option<GitCommitTemplate>>> {
        let Some(repo) = panel.active_repository.clone() else {
            return Task::ready(Err(anyhow::anyhow!("no active repo")));
        };
        repo.update(cx, |repo, cx| {
            let rx = repo.load_commit_template_text();
            cx.spawn(async move |_, _| rx.await?)
        })
    }
    pub(crate) fn refresh_commit_message_language(
        &self,
        panel: &mut GitPanel,
        cx: &mut Context<GitPanel>,
    ) {
        let buffer = panel.commit_message.buffer().clone();
        let text = buffer.read(cx).text();
        let language = if text.trim().is_empty() {
            match self.suggest_commit_message(panel, cx) {
                Some(message)
                    if panel
                        .commit_message
                        .message_has_template_or_merge_comment_lines(
                            &panel.active_repository,
                            &message,
                            cx,
                        ) =>
                {
                    self.git_commit_language(panel, cx)
                }
                _ => self.cached_git_commit_message_language(panel, cx),
            }
        } else if panel
            .commit_message
            .message_has_template_or_merge_comment_lines(&panel.active_repository, &text, cx)
        {
            self.git_commit_language(panel, cx)
        } else {
            self.cached_git_commit_message_language(panel, cx)
        };
        if let Some(language) = language
            && buffer.read(cx).language() != Some(&language)
        {
            buffer.update(cx, |buffer, cx| buffer.set_language(Some(language), cx));
        }
    }

    fn git_commit_language(&self, panel: &GitPanel, cx: &App) -> Option<Arc<Language>> {
        let languages = panel.project.read(cx).languages();
        futures::FutureExt::now_or_never(languages.language_for_name("Git Commit"))?.ok()
    }

    fn cached_git_commit_message_language(
        &self,
        panel: &mut GitPanel,
        cx: &mut Context<GitPanel>,
    ) -> Option<Arc<Language>> {
        let project = panel.project.clone();
        panel
            .commit_message
            .git_commit_message_language(&project, cx)
    }
}
