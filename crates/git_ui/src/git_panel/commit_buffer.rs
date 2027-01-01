//! The commit message buffer the panel shows, also while a repository's own is loading.

use super::*;

/// The message after the repository's buffer takes over from the one shown while it loaded.
/// `typed` stays first, so that the cursor stays behind it. A draft that typing started from was
/// in view while it was edited, so what was made of it replaces it.
pub(super) fn merge_draft(typed: String, draft: String, started_with: &str) -> String {
    if typed.trim().is_empty() {
        draft
    } else if draft.trim().is_empty() || draft == typed || draft == started_with {
        typed
    } else {
        format!("{typed}\n\n{draft}")
    }
}

impl GitPanel {
    pub(super) fn serialized_commit_messages(
        &self,
        cx: &App,
    ) -> BTreeMap<String, SerializedCommitMessage> {
        // A buffer that stands in while loading says nothing about the repository's draft.
        let active_work_directory_abs_path = self
            .active_repository
            .as_ref()
            .filter(|_| !self.is_loading_commit_message())
            .map(|repository| {
                repository
                    .read(cx)
                    .work_directory_abs_path
                    .to_string_lossy()
                    .into_owned()
            });
        let git_store = self.project.read(cx).git_store().clone();
        let mut commit_messages = self.pending_commit_message_restores.clone();
        for repository in git_store.read(cx).repositories().values() {
            let repository_id = repository.entity_id();
            let repository = repository.read(cx);
            let work_directory_abs_path = repository
                .work_directory_abs_path
                .to_string_lossy()
                .into_owned();
            if active_work_directory_abs_path.as_deref() == Some(work_directory_abs_path.as_str()) {
                continue;
            }
            let stand_in = || {
                // Only once its draft has moved into the stand-in does that speak for it.
                self.loading_commit_buffers
                    .iter()
                    .find(|(id, buffer)| {
                        **id == repository_id
                            && !commit_messages.contains_key(&work_directory_abs_path)
                            && !buffer.read(cx).is_empty()
                    })
                    .map(|(_, buffer)| buffer)
            };
            if let Some(buffer) = repository.commit_message_buffer().or_else(stand_in) {
                let text = buffer.read(cx).text();
                if text.trim().is_empty() {
                    commit_messages.remove(&work_directory_abs_path);
                } else {
                    commit_messages.insert(
                        work_directory_abs_path,
                        SerializedCommitMessage {
                            message: Some(text),
                            original_message: None,
                            amend_pending: false,
                        },
                    );
                }
            }
        }
        if let Some(work_directory_abs_path) = active_work_directory_abs_path {
            let text = self.commit_message_buffer(cx).read(cx).text();
            let trimmed_text = text.trim();
            let use_buffer_text = !trimmed_text.is_empty()
                && self
                    .commit_template
                    .as_ref()
                    .is_none_or(|commit_template| commit_template.template.trim() != trimmed_text);
            let message = use_buffer_text.then_some(text);
            let original_message = self.original_commit_message.clone();
            let amend_pending = self.amend_pending;
            if message.is_some() || original_message.is_some() || amend_pending {
                commit_messages.insert(
                    work_directory_abs_path,
                    SerializedCommitMessage {
                        message,
                        original_message,
                        amend_pending,
                    },
                );
            } else {
                commit_messages.remove(&work_directory_abs_path);
            }
        }
        commit_messages
    }

    /// Until a repository's commit buffer loads, the editor shows a buffer of that repository's
    /// own, and nothing can be committed.
    pub(super) fn show_loading_commit_buffer(
        &mut self,
        repository: &Entity<Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.commit_message_buffer(cx);
        let loaded = repository.read(cx).commit_message_buffer();
        if loaded == Some(&current) {
            return;
        }
        let repository_id = repository.entity_id();
        if self.loading_commit_buffers.get(&repository_id) == Some(&current) {
            return;
        }
        // The buffer the panel starts with belongs to the first repository it sees.
        let unclaimed = self._commit_message_buffer_subscription.is_none()
            && !self
                .loading_commit_buffers
                .values()
                .any(|buffer| *buffer == current);
        let buffer = self
            .loading_commit_buffers
            .entry(repository_id)
            .or_insert_with(|| {
                if unclaimed {
                    current.clone()
                } else {
                    cx.new(|cx| Buffer::local("", cx))
                }
            })
            .clone();
        if buffer != current {
            let project = self.project.clone();
            self.commit_editor = cx.new(|cx| commit_message_editor(buffer, project, window, cx));
        }
        self._commit_message_buffer_subscription = None;
        cx.notify();
    }

    /// When a repository's commit buffer fails to load, the stand-in takes its place, so that
    /// the repository can still be committed to.
    pub(super) fn keep_loading_commit_buffer(
        &mut self,
        repository: &Entity<Repository>,
        work_directory_abs_path: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(buffer) = self
            .loading_commit_buffers
            .get(&repository.entity_id())
            .cloned()
        else {
            return;
        };
        if buffer != self.commit_message_buffer(cx) {
            return;
        }
        if let Some(restored) = self
            .pending_commit_message_restores
            .remove(work_directory_abs_path)
        {
            self.amend_pending = restored.amend_pending;
            self.original_commit_message = restored.original_message;
            if let Some(draft) = restored.message {
                buffer.update(cx, |buffer, cx| {
                    let started_with = buffer.base_text().to_string();
                    let message = merge_draft(buffer.text(), draft, &started_with);
                    buffer.set_text(message, cx);
                });
            }
        }
        self._commit_message_buffer_subscription = Some(Self::serialize_on_edit(&buffer, cx));
        self.refresh_commit_message_language(cx);
        cx.notify();
    }

    pub(super) fn serialize_on_edit(
        buffer: &Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe(buffer, |git_panel, _, event, cx| {
            if matches!(event, BufferEvent::Edited { .. }) {
                git_panel.refresh_commit_message_language(cx);
                git_panel.serialize(cx);
            }
        })
    }

    /// Whether the editor doesn't show the active repository's commit message yet.
    /// A detached panel additionally cannot commit from its stand-in after a
    /// failed load: the stand-in holds only what was typed in the dialog, never
    /// the repository's restored draft, so its commits stay blocked (and its
    /// typed draft is stashed on cancel) until the real buffer loads. The
    /// editor's own panel keeps the older fallback of committing from it.
    pub fn is_loading_commit_message(&self) -> bool {
        self.active_repository.is_some()
            && (self._commit_message_buffer_subscription.is_none()
                || (self.detached_repository.is_some() && self.commit_buffer_error.is_some()))
    }

    /// Whether the stand-in buffer is shown after a failed load, so nothing
    /// may commit from it: a detached panel, whose stand-in has no draft.
    pub(crate) fn commit_blocked_by_buffer_error(&self) -> bool {
        self.detached_repository.is_some() && self.commit_buffer_error.is_some()
    }

    pub(super) fn message_has_template_or_merge_comment_lines(
        &self,
        message: &str,
        cx: &App,
    ) -> bool {
        let template = self
            .commit_template
            .as_ref()
            .map(|commit_template| commit_template.template.as_str());
        let merge_message = self
            .active_repository
            .as_ref()
            .and_then(|repository| repository.read(cx).merge.message.as_ref())
            .map(SharedString::as_str);
        template
            .into_iter()
            .chain(merge_message)
            .flat_map(str::lines)
            .filter(|source_line| source_line.starts_with('#'))
            .any(|comment| {
                message
                    .lines()
                    .any(|line| line.trim_end() == comment.trim_end())
            })
    }

    /// Lines that came from the commit template or Git's merge message are comments Git will
    /// leave out, so they keep the Git Commit highlighting. A message of one's own keeps its
    /// # lines, so it gets the Git Commit Message language, which doesn't draw them as comments.
    pub(super) fn refresh_commit_message_language(&mut self, cx: &mut Context<Self>) {
        let buffer = self.commit_message_buffer(cx);
        let text = buffer.read(cx).text();
        let language = if text.trim().is_empty() {
            match self.suggest_commit_message(cx) {
                Some(message) if self.message_has_template_or_merge_comment_lines(&message, cx) => {
                    self.git_commit_language(cx)
                }
                _ => self.git_commit_message_language(cx),
            }
        } else if self.message_has_template_or_merge_comment_lines(&text, cx) {
            self.git_commit_language(cx)
        } else {
            self.git_commit_message_language(cx)
        };
        if let Some(language) = language
            && buffer.read(cx).language() != Some(&language)
        {
            buffer.update(cx, |buffer, cx| buffer.set_language(Some(language), cx));
        }
    }

    fn git_commit_language(&self, cx: &App) -> Option<Arc<Language>> {
        let languages = self.project.read(cx).languages();
        futures::FutureExt::now_or_never(languages.language_for_name("Git Commit"))?.ok()
    }

    fn git_commit_message_language(&mut self, cx: &mut Context<Self>) -> Option<Arc<Language>> {
        if self.git_commit_message_language.is_none() {
            let languages = self.project.read(cx).languages().clone();
            self.git_commit_message_language = futures::FutureExt::now_or_never(
                languages.language_for_name("Git Commit Message"),
            )?
            .ok();
        }
        self.git_commit_message_language.clone()
    }
    pub(super) fn serialization_key(workspace: &Workspace) -> Option<String> {
        workspace
            .database_id()
            .map(|id| i64::from(id).to_string())
            .or(workspace.session_id())
            .map(|id| format!("{}-{:?}", GIT_PANEL_KEY, id))
    }

    pub(super) fn serialize(&mut self, cx: &mut Context<Self>) {
        // A detached panel borrowed a workspace only to open its dialog; its drafts
        // belong to no editor window, so they are not serialized under that workspace.
        if self.detached_repository.is_some() {
            return;
        }
        let signoff_enabled = self.signoff_enabled;
        let commit_messages = self.serialized_commit_messages(cx);
        let kvp = KeyValueStore::global(cx);

        self.pending_serialization = cx.spawn(async move |git_panel, cx| {
            cx.background_executor()
                .timer(SERIALIZATION_THROTTLE_TIME)
                .await;
            let Some(serialization_key) = git_panel
                .update(cx, |git_panel, cx| {
                    git_panel
                        .workspace
                        .read_with(cx, |workspace, _| Self::serialization_key(workspace))
                        .ok()
                        .flatten()
                })
                .ok()
                .flatten()
            else {
                return;
            };
            cx.background_spawn(
                async move {
                    kvp.write_kvp(
                        serialization_key,
                        serde_json::to_string(&SerializedGitPanel {
                            signoff_enabled,
                            commit_messages,
                        })?,
                    )
                    .await?;
                    anyhow::Ok(())
                }
                .log_err(),
            )
            .await;
        });
    }
}
