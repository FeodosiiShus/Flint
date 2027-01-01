use super::*;

/// The commit message being written: its editor and the buffer behind it, the
/// template it started from, the buffers standing in while a repository's own
/// loads, and the drafts restored after a restart.
pub(crate) struct CommitMessage {
    editor: Entity<Editor>,
    buffer: Entity<Buffer>,
    template: Option<GitCommitTemplate>,
    git_commit_message_language: Option<Arc<Language>>,
    loading_buffers: LoadingBuffers,
    pending_restores: BTreeMap<String, SerializedCommitMessage>,
    buffer_subscription: Option<Subscription>,
    reopen_task: Task<()>,
}

pub(crate) struct CollectOtherRequest<'a> {
    pub repository: &'a Entity<Repository>,
    pub active_work_directory_abs_path: Option<&'a str>,
    pub commit_messages: &'a mut BTreeMap<String, SerializedCommitMessage>,
}

impl CommitMessage {
    pub(crate) fn loading_buffers(&mut self) -> &mut LoadingBuffers {
        &mut self.loading_buffers
    }

    pub(super) fn new(
        editor: Entity<Editor>,
        buffer: Entity<Buffer>,
        pending_restores: BTreeMap<String, SerializedCommitMessage>,
    ) -> Self {
        Self {
            editor,
            buffer,
            template: None,
            git_commit_message_language: None,
            loading_buffers: LoadingBuffers::default(),
            pending_restores,
            buffer_subscription: None,
            reopen_task: Task::ready(()),
        }
    }

    pub(crate) fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    pub(crate) fn replace_editor(&mut self, editor: Entity<Editor>, buffer: Entity<Buffer>) {
        self.editor = editor;
        self.buffer = buffer;
    }

    pub(crate) fn buffer(&self) -> &Entity<Buffer> {
        &self.buffer
    }

    pub(crate) fn template(&self) -> Option<&GitCommitTemplate> {
        self.template.as_ref()
    }

    pub(crate) fn set_template(&mut self, template: Option<GitCommitTemplate>) {
        self.template = template;
    }

    pub(crate) fn git_commit_message_language(
        &mut self,
        project: &Entity<Project>,
        cx: &App,
    ) -> Option<Arc<Language>> {
        if self.git_commit_message_language.is_none() {
            let languages = project.read(cx).languages().clone();
            self.git_commit_message_language = futures::FutureExt::now_or_never(
                languages.language_for_name("Git Commit Message"),
            )?
            .ok();
        }
        self.git_commit_message_language.clone()
    }

    /// Whether the editor doesn't show the active repository's commit message yet.
    pub(crate) fn is_loading(&self, has_active_repository: bool) -> bool {
        has_active_repository && self.buffer_subscription.is_none()
    }

    pub(crate) fn set_buffer_subscription(&mut self, subscription: Option<Subscription>) {
        self.buffer_subscription = subscription;
    }

    pub(super) fn pending_restores(&self) -> BTreeMap<String, SerializedCommitMessage> {
        self.pending_restores.clone()
    }

    pub(super) fn take_restore(
        &mut self,
        work_directory_abs_path: &str,
    ) -> Option<SerializedCommitMessage> {
        self.pending_restores.remove(work_directory_abs_path)
    }

    pub(crate) fn set_reopen_task(&mut self, task: Task<()>) {
        self.reopen_task = task;
    }

    pub(crate) fn serialized_commit_messages(
        &self,
        panel: &GitPanel,
        cx: &App,
    ) -> BTreeMap<String, SerializedCommitMessage> {
        // A buffer that stands in while loading says nothing about the repository's draft.
        let active_work_directory_abs_path = panel
            .active_repository
            .as_ref()
            .filter(|_| !self.is_loading(panel.active_repository.is_some()))
            .map(|repository| {
                repository
                    .read(cx)
                    .work_directory_abs_path
                    .to_string_lossy()
                    .into_owned()
            });
        let git_store = panel.project.read(cx).git_store().clone();
        let mut commit_messages = self.pending_restores();
        for repository in git_store.read(cx).repositories().values() {
            self.collect_other_repository_message(
                CollectOtherRequest {
                    repository,
                    active_work_directory_abs_path: active_work_directory_abs_path.as_deref(),
                    commit_messages: &mut commit_messages,
                },
                cx,
            );
        }
        if let Some(work_directory_abs_path) = active_work_directory_abs_path {
            let text = self.buffer().clone().read(cx).text();
            let trimmed_text = text.trim();
            let use_buffer_text = !trimmed_text.is_empty()
                && self
                    .template()
                    .is_none_or(|commit_template| commit_template.template.trim() != trimmed_text);
            let message = use_buffer_text.then_some(text);
            let original_message = panel.commit_toggles.original_message().cloned();
            let amend_pending = panel.commit_toggles.amend_pending();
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

    fn collect_other_repository_message(&self, request: CollectOtherRequest<'_>, cx: &App) {
        let CollectOtherRequest {
            repository,
            active_work_directory_abs_path,
            commit_messages,
        } = request;
        let repository_id = repository.entity_id();
        let repository = repository.read(cx);
        let work_directory_abs_path = repository
            .work_directory_abs_path
            .to_string_lossy()
            .into_owned();
        if active_work_directory_abs_path == Some(work_directory_abs_path.as_str()) {
            return;
        }
        let stand_in = || {
            // Only once its draft has moved into the stand-in does that speak for it.
            self.loading_buffers
                .buffers()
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

    /// Until a repository's commit buffer loads, the editor shows a buffer of that repository's
    /// own, and nothing can be committed.
    pub(crate) fn show_loading_commit_buffer(
        &mut self,
        project: &Entity<Project>,
        repository: &Entity<Repository>,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        let current = self.buffer().clone();
        let loaded = repository.read(cx).commit_message_buffer().cloned();
        if loaded.as_ref() == Some(&current) {
            return;
        }
        let repository_id = repository.entity_id();
        if self.loading_buffers.for_id(repository_id) == Some(&current) {
            return;
        }
        let buffer = self.loading_buffers.stand_in(
            repository_id,
            &current,
            cx,
            self.buffer_subscription.is_none(),
        );
        if buffer != current {
            let project = project.clone();
            self.replace_editor(
                cx.new(|cx| commit_message_editor(buffer.clone(), project, window, cx)),
                buffer,
            );
        }
        self.set_buffer_subscription(None);
        cx.notify();
    }

    /// When a repository's commit buffer fails to load, the stand-in takes its place, so that
    /// the repository can still be committed to.
    pub(crate) fn keep_loading_commit_buffer(
        &mut self,
        toggles: &mut CommitToggles,
        repository: &Entity<Repository>,
        work_directory_abs_path: &str,
        cx: &mut Context<GitPanel>,
    ) {
        let Some(buffer) = self.loading_buffers.for_id(repository.entity_id()).cloned() else {
            return;
        };
        if buffer != self.buffer().clone() {
            return;
        }
        if let Some(restored) = self.take_restore(work_directory_abs_path) {
            toggles.restore_amend(restored.amend_pending, restored.original_message);
            if let Some(draft) = restored.message {
                buffer.update(cx, |buffer, cx| {
                    let started_with = buffer.base_text().to_string();
                    let message = merge_draft(buffer.text(), draft, &started_with);
                    buffer.set_text(message, cx);
                });
            }
        }
        self.set_buffer_subscription(Some(panel_lifecycle::serialize_on_edit(&buffer, cx)));
        cx.notify();
    }

    pub(crate) fn message_has_template_or_merge_comment_lines(
        &self,
        active_repository: &Option<Entity<Repository>>,
        message: &str,
        cx: &App,
    ) -> bool {
        let template = self
            .template()
            .map(|commit_template| commit_template.template.as_str());
        let merge_message = active_repository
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
}

/// The stand-in buffers shown while a repository's own commit buffer loads,
/// keyed by that repository.
#[derive(Default)]
pub(crate) struct LoadingBuffers {
    buffers: HashMap<EntityId, Entity<Buffer>>,
}

impl LoadingBuffers {
    pub(crate) fn buffers(&self) -> &HashMap<EntityId, Entity<Buffer>> {
        &self.buffers
    }

    pub(crate) fn for_id(&self, repository_id: EntityId) -> Option<&Entity<Buffer>> {
        self.buffers.get(&repository_id)
    }

    pub(crate) fn take(&mut self, repository_id: EntityId) -> Option<Entity<Buffer>> {
        self.buffers.remove(&repository_id)
    }

    /// The buffer shown for a repository whose own is still loading. The buffer
    /// the panel starts with belongs to the first repository it sees, so it is
    /// claimed for that one instead of a fresh stand-in being made.
    pub(crate) fn stand_in(
        &mut self,
        repository_id: EntityId,
        current: &Entity<Buffer>,
        cx: &mut Context<GitPanel>,
        unsubscribed: bool,
    ) -> Entity<Buffer> {
        let unclaimed = unsubscribed && !self.buffers.values().any(|buffer| buffer == current);
        self.buffers
            .entry(repository_id)
            .or_insert_with(|| {
                if unclaimed {
                    current.clone()
                } else {
                    cx.new(|cx| Buffer::local("", cx))
                }
            })
            .clone()
    }
}
