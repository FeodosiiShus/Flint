#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 5278 lines")
)]
use git_ui_core::askpass_modal::AskPassModal;
pub(crate) use git_ui_core::notifications::{open_output, show_error_toast};

use crate::branch_operations::integrate::protected_branch_patterns;
use crate::branch_operations::push_dialog::{PushRequest, push_and_report, push_target_branch};
use crate::branch_operations::push_result::{
    PushTarget, commit_failed_notice, push_not_started_notice, upstream_ahead_count,
};
use crate::branch_operations::{BranchContext, BranchNotice, pull_request_target};
use crate::commit_modal::{CommitModal, ForceMode};
use crate::git_panel_settings::GitPanelSettings;
use crate::git_tool_window::GitToolWindow;
use crate::merge_tool::{self, conflict_resolution::ConflictContext};
mod changes;
#[cfg(test)]
mod changes_tests;
mod commit_buffer;
pub(crate) mod commit_button;
pub(crate) mod commit_contents;
pub(crate) mod commit_editor;
pub(crate) mod commit_launcher;
pub(crate) mod commit_message;
pub(crate) mod commit_text;
mod commit_toggles;
pub(crate) mod panel_lifecycle;
mod pending_work;
pub(crate) mod remote_operations;
pub(crate) mod staging_actions;
pub(crate) mod stash_actions;
pub(crate) mod uncommit;

use crate::remote_output::{self, RemoteAction, SuccessMessage};
use crate::{picker_prompt, render_remote_button};
use anyhow::Context as _;
use askpass::AskPassDelegate;
use changes::ChangesList;
pub(crate) use changes::GitStatusEntry;
pub(crate) use changes::pending_stage_status;
pub(crate) use changes::{repository_can_stage_all, repository_can_unstage_all};
use collections::{BTreeMap, HashMap};
use commit_buffer::merge_draft;
pub(crate) use commit_button::CommitButton;
use commit_editor::configure_commit_message_editor;
pub(crate) use commit_launcher::CommitLauncher;
pub(crate) use commit_message::CommitMessage;
pub(crate) use commit_text::CommitTextSuggester;
pub(crate) use commit_toggles::CommitToggles;
use db::kvp::KeyValueStore;
use editor::{Editor, EditorMode, MultiBuffer, MultiBufferOffset, RewrapOptions};
use git::repository::{
    CommitDetails, CommitOptions, FetchOptions, GitCommitTemplate, PushOptions, Remote,
    RemoteCommandOutput, Upstream, UpstreamTracking,
};
use git::status::StageStatus;
use git::{
    ExpandCommitEditor, GitHostingProviderRegistry, Signoff, SkipHooks, StageAll, StashAll,
    StashApply, StashPop, StashStaged, StashTracked, UnstageAll, repository::RepoPath,
    status::FileStatus,
};
use gpui::{
    Action, AnyElement, AnyView, AsyncWindowContext, DismissEvent, Entity, EntityId, EventEmitter,
    FocusHandle, Focusable, MouseButton, Pixels, PromptButton, PromptLevel, Subscription, Task,
    TaskExt, WeakEntity, actions,
};
use itertools::Itertools;
use language::{Buffer, BufferEvent, File, Language};
use menu;
use multi_buffer::ExcerptBoundaryInfo;
use notifications::status_toast::StatusToast;
pub(crate) use pending_work::PendingWork;
use project::{
    Fs, Project, ProjectItem as _,
    git_store::{GitStoreEvent, Repository, RepositoryEvent, pending_op},
};
pub(crate) use remote_operations::RemoteOperations;
use serde::{Deserialize, Serialize};
use settings::{Settings, update_settings_file};
pub(crate) use staging_actions::StagingActions;
pub(crate) use stash_actions::StashActions;
use std::future::Future;
use std::path::Path;
use std::{sync::Arc, time::Duration};
use strum::{IntoEnumIterator, VariantNames};
use theme_settings::ThemeSettings;
use ui::{
    Checkbox, ContextMenu, DIALOG_METRICS, DialogWidth, Modal, ModalFooter, ModalHeader,
    PopoverMenuHandle, prelude::*,
};
use ui_input::InputField;
pub(crate) use uncommit::Uncommit;
use util::{ResultExt, TryFutureExt};
use workspace::SERIALIZATION_THROTTLE_TIME;
use workspace::{
    ModalView, Workspace,
    dock::{DockPosition, Panel, PanelEvent},
    notifications::NotificationId,
};
use zed_actions::{
    DecreaseBufferFontSize, IncreaseBufferFontSize, ResetBufferFontSize, git_panel::ToggleFocus,
};

const GIT_PANEL_KEY: &str = "GitPanel";
const UPDATE_DEBOUNCE: Duration = Duration::from_millis(50);

actions!(
    git_panel,
    [
        /// Closes the git panel.
        Close,
        /// Toggles the git panel.
        Toggle,
    ]
);

actions!(
    dev,
    [
        /// Shows the current git job queue debug state for the active repository.
        ShowGitJobQueue,
    ]
);

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn prompt<T>(
    msg: &str,
    detail: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> Task<anyhow::Result<T>>
where
    T: IntoEnumIterator + VariantNames + 'static,
{
    let rx = window.prompt(PromptLevel::Warning, msg, detail, T::VARIANTS, cx);
    cx.spawn(async move |_| Ok(T::iter().nth(rx.await?).unwrap()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StashKind {
    All,
    Tracked,
    Staged,
}

impl StashKind {
    fn title(self) -> &'static str {
        match self {
            StashKind::All => "Stash All",
            StashKind::Tracked => "Stash Tracked",
            StashKind::Staged => "Stash Staged",
        }
    }

    fn error_action(self) -> &'static str {
        match self {
            StashKind::All => "stash",
            StashKind::Tracked => "stash tracked",
            StashKind::Staged => "stash staged",
        }
    }
}

/// Prompts for an optional stash name. Confirming with an empty editor stashes
/// without `--message`, letting git generate its usual "WIP on ..." description.
struct StashMessageModal {
    input: Entity<InputField>,
    panel: WeakEntity<GitPanel>,
    kind: StashKind,
}

const STASH_MESSAGE_PLACEHOLDER: &str = "Optionally provide a stash message";

impl StashMessageModal {
    fn new(
        panel: WeakEntity<GitPanel>,
        kind: StashKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputField::new(window, cx, STASH_MESSAGE_PLACEHOLDER));
        Self { input, panel, kind }
    }

    fn cancel(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &menu::Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        let message = self.input.read(cx).text(cx).trim().to_owned();
        let message = (!message.is_empty()).then_some(message);
        let kind = self.kind;
        self.panel
            .update(cx, |panel, cx| {
                StashActions.perform_stash(panel, kind, message, cx)
            })
            .ok();
        cx.emit(DismissEvent);
    }
}

impl EventEmitter<DismissEvent> for StashMessageModal {}
impl ModalView for StashMessageModal {}
impl Focusable for StashMessageModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for StashMessageModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("StashMessageModal")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("stash-message-modal", None)
                    .header(
                        ModalHeader::new()
                            .headline(self.kind.title())
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .px(DIALOG_METRICS.padding_x)
                            .child(self.input.clone()),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                Button::new("stash-cancel", "Cancel")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Secondary)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel(&menu::Cancel, window, cx);
                                    })),
                            )
                            .end_button(
                                Button::new("stash-confirm", "Stash")
                                    .size(ButtonSize::Medium)
                                    .style(ButtonStyle::Primary)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm(&menu::Confirm, window, cx);
                                    })),
                            ),
                    ),
            )
    }
}

// We only allow a single remote operation at a time to avoid concurrent
// credential prompts and competing ref/working-tree updates.
#[derive(Clone, Copy)]
pub(crate) enum RemoteOperationKind {
    Fetch,
    Pull,
    Push,
}

/// Shows the Git tool window with a new log tab limited to `revisions`, the way
/// IntelliJ's "View Commits" opens the updated commits in the log.
pub(crate) fn show_log_for_revisions(
    workspace: &WeakEntity<Workspace>,
    revisions: Vec<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    workspace
        .update(cx, |workspace, cx| {
            let Some(panel) = workspace.focus_panel::<GitPanel>(window, cx) else {
                return;
            };
            let tool_window = panel.read(cx).tool_window.clone();
            tool_window.update(cx, |tool_window, cx| {
                tool_window.open_log_tab_with_revisions(revisions, window, cx)
            });
        })
        .log_err();
}

pub fn register(workspace: &mut Workspace) {
    workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
        workspace.toggle_panel_focus::<GitPanel>(window, cx);
    });
    workspace.register_action(|workspace, _: &Toggle, window, cx| {
        if !workspace.toggle_panel_focus::<GitPanel>(window, cx) {
            workspace.close_panel::<GitPanel>(window, cx);
        }
    });
    workspace.register_action(|workspace, _: &ExpandCommitEditor, window, cx| {
        CommitModal::toggle(workspace, None, window, cx)
    });
    workspace.register_action(|workspace, _: &git::Init, window, cx| {
        if let Some(panel) = workspace.panel::<GitPanel>(cx) {
            panel.update(cx, |panel, cx| RemoteOperations.git_init(panel, window, cx));
        }
    });
    workspace.register_action(|workspace, _: &ShowGitJobQueue, window, cx| {
        if let Some(panel) = workspace.panel::<GitPanel>(cx) {
            panel.update(cx, |panel, cx| {
                panel_lifecycle::show_git_job_queue(panel, window, cx);
            });
        }
    });
}

#[derive(Debug, Clone)]
pub enum Event {
    Focus,
}

#[derive(Default, Serialize, Deserialize)]
struct SerializedGitPanel {
    #[serde(default)]
    signoff_enabled: bool,
    #[serde(default)]
    commit_messages: BTreeMap<String, SerializedCommitMessage>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct SerializedCommitMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_message: Option<String>,
    #[serde(default)]
    amend_pending: bool,
}

pub struct GitPanel {
    pub(crate) active_repository: Option<Entity<Repository>>,
    pub(crate) commit_message: CommitMessage,
    pub(crate) commit_toggles: CommitToggles,
    pub(crate) changes: ChangesList,
    pub(crate) pending: PendingWork,
    focus_handle: FocusHandle,
    fs: Arc<dyn Fs>,
    pub(crate) project: Entity<Project>,
    pub(crate) workspace: WeakEntity<Workspace>,
    tool_window: Entity<GitToolWindow>,
}

const COMMIT_EDITOR_LINES: usize = 18;

pub(crate) fn commit_message_editor(
    commit_message_buffer: Entity<Buffer>,
    project: Entity<Project>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Editor {
    let buffer = cx.new(|cx| MultiBuffer::singleton(commit_message_buffer, cx));
    let mut commit_editor = Editor::new(
        EditorMode::AutoHeight {
            min_lines: COMMIT_EDITOR_LINES,
            max_lines: Some(COMMIT_EDITOR_LINES),
        },
        buffer,
        None,
        window,
        cx,
    );
    configure_commit_message_editor(&mut commit_editor, project, cx);
    commit_editor.set_placeholder_text("Enter commit message", window, cx);
    commit_editor
}

impl GitPanel {
    // Only the test-support constructors call this thin wrapper now; production
    // registration goes through `new_with_serialized_panel` directly. Gate it to
    // the same cfg as `new_test` so the non-test lib build doesn't see it as dead.
    #[cfg(any(test, feature = "test-support"))]
    fn new(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        Self::new_with_serialized_panel(workspace, None, window, cx)
    }

    fn new_with_serialized_panel(
        workspace: &mut Workspace,
        serialized_panel: Option<SerializedGitPanel>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let project = workspace.project().clone();
        let app_state = workspace.app_state().clone();
        let fs = app_state.fs.clone();
        let workspace_handle = workspace.weak_handle();
        let git_store = project.read(cx).git_store().clone();
        let active_repository = project.read(cx).active_repository(cx);
        let signoff_enabled = serialized_panel
            .as_ref()
            .is_some_and(|panel| panel.signoff_enabled);
        let active_work_directory_abs_path = active_repository.as_ref().map(|repository| {
            repository
                .read(cx)
                .work_directory_abs_path
                .to_string_lossy()
                .into_owned()
        });
        let active_draft = serialized_panel.as_ref().and_then(|panel| {
            let path = active_work_directory_abs_path.as_ref()?;
            panel.commit_messages.get(path)
        });
        // Seed the placeholder editor with the restored draft when the active
        // repository already matches the serialized one, so the message is
        // present immediately on restart instead of only after the commit
        // buffer finishes loading in `reopen_commit_buffer`. Sourced from the
        // serialized draft rather than a live buffer snapshot and scoped to the
        // matching repository, so it neither replays cleared text nor leaks a
        // draft across repositories. `reopen_commit_buffer` still performs the
        // one-shot restore into the loaded buffer; applying the same draft
        // there is idempotent.
        let amend_pending = active_draft.is_some_and(|draft| draft.amend_pending);
        let original_commit_message = active_draft.and_then(|draft| draft.original_message.clone());
        let initial_commit_message = active_draft
            .and_then(|draft| draft.message.clone())
            .unwrap_or_default();
        let pending_commit_message_restores = serialized_panel
            .map(|panel| panel.commit_messages)
            .unwrap_or_default();

        cx.new(|cx| {
            let focus_handle = cx.focus_handle();
            cx.on_focus(&focus_handle, window, Self::focus_in).detach();

            // just to let us render a placeholder editor.
            // Once the active git repo is set, this buffer will be replaced.
            let temporary_buffer = cx.new(|cx| Buffer::local(initial_commit_message, cx));
            let commit_editor = cx.new(|cx| {
                commit_message_editor(temporary_buffer.clone(), project.clone(), window, cx)
            });
            let tool_window = cx.new(|cx| {
                GitToolWindow::new(workspace_handle.clone(), project.clone(), window, cx)
            });

            cx.subscribe_in(
                &git_store,
                window,
                move |this, _git_store, event, window, cx| match event {
                    GitStoreEvent::RepositoryUpdated(
                        _,
                        RepositoryEvent::StatusesChanged | RepositoryEvent::HeadChanged,
                        true,
                    )
                    | GitStoreEvent::RepositoryAdded
                    | GitStoreEvent::RepositoryRemoved(_)
                    | GitStoreEvent::ActiveRepositoryChanged(_)
                    | GitStoreEvent::GlobalConfigurationUpdated => {
                        panel_lifecycle::schedule_update(this, window, cx);
                    }
                    GitStoreEvent::IndexWriteError(error) => {
                        this.workspace
                            .update(cx, |workspace, cx| {
                                workspace.show_error(format!("{error}"), cx);
                            })
                            .ok();
                    }
                    GitStoreEvent::RepositoryUpdated(
                        _,
                        RepositoryEvent::ScanError(Some(error)),
                        _,
                    ) => {
                        this.workspace
                            .update(cx, |workspace, cx| {
                                workspace.show_error(error.clone(), cx);
                            })
                            .ok();
                    }
                    GitStoreEvent::RepositoryUpdated(_, _, _) => {}
                    GitStoreEvent::JobsUpdated
                    | GitStoreEvent::ConflictsUpdated
                    | GitStoreEvent::DiffBaseChanged(_)
                    | GitStoreEvent::ConsoleUpdated => {}
                },
            )
            .detach();

            let mut this = Self {
                active_repository,
                commit_message: CommitMessage::new(
                    commit_editor,
                    temporary_buffer,
                    pending_commit_message_restores,
                ),
                commit_toggles: CommitToggles::new(
                    signoff_enabled,
                    amend_pending,
                    original_commit_message,
                ),
                changes: ChangesList::new(),
                pending: PendingWork::new(),
                focus_handle,
                fs,
                project,
                workspace: workspace_handle,
                tool_window,
            };

            panel_lifecycle::schedule_update(&mut this, window, cx);
            this
        })
    }

    fn close_panel(&mut self, _: &Close, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PanelEvent::Close);
    }

    fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.contains_focused(window, cx) {
            cx.emit(Event::Focus);
        }
    }

    fn conflict_context(&self, repository: Entity<Repository>, window: &Window) -> ConflictContext {
        ConflictContext {
            workspace: self.workspace.clone(),
            window: window.window_handle(),
            repository,
        }
    }

    /// Commits staged changes with the current commit message.
    /// When `amend_pending` is true, performs an amend commit instead.
    ///
    /// Returns `true` if the commit was executed, `false` otherwise.
    pub(crate) fn show_console(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(panel) = workspace.focus_panel::<Self>(window, cx) else {
            return;
        };
        let tool_window = panel.read(cx).tool_window.clone();
        tool_window.update(cx, |tool_window, cx| {
            tool_window.show_console_tab(window, cx)
        });
    }

    fn update_status_entries(&mut self, cx: &mut Context<Self>) {
        self.active_repository = self.project.read(cx).active_repository(cx);
        self.abandon_stale_amend(cx);
        self.changes.clear();
        if let Some(repo) = self.active_repository.clone() {
            self.changes.rebuild(repo.read(cx));
        }
        cx.notify();
    }

    fn show_error_toast(&self, action: impl Into<SharedString>, e: anyhow::Error, cx: &mut App) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        show_error_toast(workspace, action, e, cx)
    }

    pub fn amend_pending(&self) -> bool {
        self.commit_toggles.amend_pending()
    }

    /// Sets the pending amend state, ensuring that the original commit message
    /// is either saved, when `value` is `true` and there's no pending amend, or
    /// restored, when `value` is `false` and there's a pending amend.
    pub fn set_amend_pending(&mut self, value: bool, cx: &mut Context<Self>) {
        if value && !self.commit_toggles.amend_pending() {
            let current_message = self.commit_message.buffer().read(cx).text();
            let head = self.commit_toggles.head_sha(self, cx);
            self.commit_toggles.begin_amend(&current_message, head);
        } else if !value && self.commit_toggles.amend_pending() {
            let message = self.commit_toggles.end_amend();
            self.commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, message)], None, cx);
                });
        }

        CommitTextSuggester.refresh_commit_message_language(self, cx);
        panel_lifecycle::serialize(self, cx);
        cx.notify();
    }

    fn abandon_stale_amend(&mut self, cx: &mut Context<Self>) {
        if !self.commit_toggles.amend_pending() || self.pending.commit_running() {
            return;
        }
        let Some(head) = self.commit_toggles.head_sha(self, cx) else {
            return;
        };
        if self.commit_toggles.note_head(&head) {
            self.set_amend_pending(false, cx);
        }
    }

    pub fn signoff_enabled(&self) -> bool {
        self.commit_toggles.signoff_enabled()
    }

    pub fn skip_hooks_enabled(&self) -> bool {
        self.commit_toggles.skip_hooks_enabled()
    }

    fn set_skip_hooks_enabled(&mut self, value: bool, cx: &mut Context<Self>) {
        if self.commit_toggles.set_skip_hooks_enabled(value) {
            cx.notify();
        }
    }

    pub fn toggle_skip_hooks(
        &mut self,
        _: &SkipHooks,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_skip_hooks_enabled(!self.commit_toggles.skip_hooks_enabled(), cx);
    }

    pub fn set_signoff_enabled(&mut self, value: bool, cx: &mut Context<Self>) {
        self.commit_toggles.set_signoff_enabled(value);
        panel_lifecycle::serialize(self, cx);
        cx.notify();
    }

    pub fn toggle_signoff_enabled(
        &mut self,
        _: &Signoff,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_signoff_enabled(!self.commit_toggles.signoff_enabled(), cx);
    }

    pub async fn load(
        workspace: WeakEntity<Workspace>,
        mut cx: AsyncWindowContext,
    ) -> anyhow::Result<Entity<Self>> {
        let serialized_panel = match workspace
            .read_with(&cx, |workspace, cx| {
                panel_lifecycle::serialization_key(workspace)
                    .map(|key| (key, KeyValueStore::global(cx)))
            })
            .ok()
            .flatten()
        {
            Some((serialization_key, kvp)) => cx
                .background_spawn(async move { kvp.read_kvp(&serialization_key) })
                .await
                .context("loading git panel")
                .log_err()
                .flatten()
                .map(|panel| serde_json::from_str::<SerializedGitPanel>(&panel))
                .transpose()
                .log_err()
                .flatten(),
            None => None,
        };

        workspace.update_in(&mut cx, |workspace, window, cx| {
            GitPanel::new_with_serialized_panel(workspace, serialized_panel, window, cx)
        })
    }

    pub(crate) fn toggle_amend_pending(&mut self, cx: &mut Context<Self>) {
        self.set_amend_pending(!self.commit_toggles.amend_pending(), cx);
        if self.commit_toggles.amend_pending() {
            CommitTextSuggester.load_last_commit_message(self, cx);
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl GitPanel {
    pub fn take_status_update_for_test(&mut self) -> Task<()> {
        self.changes.take_update_task()
    }

    pub fn new_test(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        Self::new(workspace, window, cx)
    }

    pub fn active_repository(&self) -> Option<&Entity<Repository>> {
        self.active_repository.as_ref()
    }
}

impl Render for GitPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("GitPanel")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::close_panel))
            .size_full()
            .child(self.tool_window.clone())
    }
}

impl Focusable for GitPanel {
    fn focus_handle(&self, _cx: &App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<Event> for GitPanel {}

impl EventEmitter<PanelEvent> for GitPanel {}

pub(crate) struct GitPanelAddon {
    pub(crate) workspace: WeakEntity<Workspace>,
}

impl editor::Addon for GitPanelAddon {
    fn to_any(&self) -> &dyn std::any::Any {
        self
    }

    fn render_buffer_header_controls(
        &self,
        _excerpt_info: &ExcerptBoundaryInfo,
        buffer: &language::BufferSnapshot,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let file = buffer.file()?;
        let git_panel = self.workspace.upgrade()?.read(cx).panel::<GitPanel>(cx)?;

        StagingActions.render_buffer_header_controls(
            &git_panel.read(cx),
            &git_panel,
            file,
            window,
            cx,
        )
    }
}

impl Panel for GitPanel {
    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.tool_window.focus_handle(cx)
    }

    fn persistent_name() -> &'static str {
        "GitPanel"
    }

    fn panel_key() -> &'static str {
        GIT_PANEL_KEY
    }

    fn position(&self, _: &Window, cx: &App) -> DockPosition {
        GitPanelSettings::get_global(cx).dock
    }

    fn position_is_valid(&self, _: DockPosition) -> bool {
        true
    }

    fn set_position(&mut self, position: DockPosition, _: &mut Window, cx: &mut Context<Self>) {
        settings::update_settings_file(self.fs.clone(), cx, move |settings, _| {
            settings.git_panel.get_or_insert_default().dock = Some(position.into())
        });
    }

    fn default_size(&self, window: &Window, cx: &App) -> Pixels {
        let settings = GitPanelSettings::get_global(cx);
        match self.position(window, cx) {
            DockPosition::Left | DockPosition::Right => settings.default_width,
            DockPosition::Bottom => settings.default_height,
        }
    }

    fn icon(&self, _: &Window, cx: &App) -> Option<ui::IconName> {
        GitPanelSettings::get_global(cx)
            .button
            .then_some(ui::IconName::GitBranch)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Git")
    }

    fn icon_label(&self, _: &Window, cx: &App) -> Option<String> {
        if !GitPanelSettings::get_global(cx).show_count_badge {
            return None;
        }
        let total = self.changes.changes_count();
        (total > 0).then(|| total.to_string())
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn starts_open(&self, _: &Window, cx: &App) -> bool {
        GitPanelSettings::get_global(cx).starts_open
    }

    fn activation_priority(&self) -> u32 {
        2
    }

    fn hide_button_setting(&self, _: &App) -> Option<workspace::HideButtonSetting> {
        Some(workspace::HideButtonSetting::new(|settings| {
            settings.git_panel.get_or_insert_default().button = Some(false);
        }))
    }

    fn header_content(&self, _window: &Window, cx: &App) -> Option<AnyView> {
        let tool_window = self.tool_window.read(cx);
        tool_window
            .has_several_tabs()
            .then(|| tool_window.header_tabs())
    }

    fn extend_row_menu(&self, menu: ContextMenu, _: &Window, cx: &App) -> ContextMenu {
        crate::git_tool_window::add_row_menu_entries(menu, &self.tool_window, cx)
    }
}

fn remote_picker_prompt(is_push: bool) -> &'static str {
    if is_push {
        "Pick which remote to push to"
    } else {
        "Pick which remote to pull from"
    }
}

fn suggested_action(entry: &GitStatusEntry) -> Option<&'static str> {
    if entry.status.is_deleted() {
        Some("Delete")
    } else if entry.status.is_created() {
        Some("Create")
    } else if entry.status.is_modified() {
        Some("Update")
    } else {
        None
    }
}

async fn undo_confirmed_commit(
    repo: &Entity<Repository>,
    cx: &mut AsyncWindowContext,
    confirmation: impl Future<Output = anyhow::Result<bool>>,
    prior_head: Task<anyhow::Result<CommitDetails>>,
) -> anyhow::Result<Option<CommitDetails>> {
    if !matches!(confirmation.await, Ok(true)) {
        return Ok(None);
    }
    let prior_head = prior_head.await?;
    let parent = repo
        .update(cx, |repo, cx| {
            repo.show_commit(format!("{}^", prior_head.sha), cx)
        })
        .await
        .with_context(|| format!("Could not find the parent of commit {}", prior_head.sha))?;
    repo.update(cx, |repo, _| {
        repo.undo_commit(prior_head.sha.to_string(), parent.sha.to_string())
    })
    .await??;
    Ok(Some(prior_head))
}

pub(crate) struct SaveRequest<'a> {
    pub repository: &'a Entity<Repository>,
    pub include_tracked_changes: bool,
    pub amend: bool,
}

struct CommitLaunch {
    repository: Entity<Repository>,
    message: String,
    options: CommitOptions,
    saved_tracked_paths: Vec<RepoPath>,
    askpass: AskPassDelegate,
    save_task: Task<anyhow::Result<()>>,
    notice_repository: Entity<Repository>,
    staged_only: bool,
}

struct PreparedCommit {
    message: String,
    options: CommitOptions,
    include_tracked_changes: bool,
    askpass: AskPassDelegate,
}

struct CommitCompletion<'a> {
    result: &'a anyhow::Result<()>,
    message_buffer: &'a Entity<Buffer>,
    notice_repository: &'a Entity<Repository>,
    amend: bool,
    staged_only: bool,
}

fn commit_error_prompt(title: &str, detail: Option<&str>, window: &mut Window, cx: &mut App) {
    let prompt = window.prompt(
        PromptLevel::Warning,
        title,
        detail,
        &[PromptButton::ok("OK")],
        cx,
    );
    cx.spawn(async move |_| {
        prompt.await.ok();
    })
    .detach();
}

struct ReopenFailure<'a> {
    active_repo: &'a Entity<Repository>,
    active_repository_abs_path: &'a str,
    error: anyhow::Error,
}

fn report_reopen_failure(
    git_panel: &WeakEntity<GitPanel>,
    failure: ReopenFailure<'_>,
    cx: &mut AsyncWindowContext,
) {
    let ReopenFailure {
        active_repo,
        active_repository_abs_path,
        error,
    } = failure;
    log::error!("failed to reopen the commit buffer: {error:#}");
    git_panel
        .update(cx, |git_panel, cx| {
            git_panel.commit_message.keep_loading_commit_buffer(
                &mut git_panel.commit_toggles,
                active_repo,
                active_repository_abs_path,
                cx,
            );
            CommitTextSuggester.refresh_commit_message_language(git_panel, cx);
            if git_panel.pending.take_pending_commit_modal().is_some() {
                git_panel.show_error_toast("commit", error, cx);
            }
        })
        .log_err();
}

pub(crate) fn commit_title_exceeds_limit(title: &str, max_length: usize) -> bool {
    max_length > 0 && title.chars().count() > max_length
}

#[cfg(test)]
mod workflow_tests;
#[cfg(test)]
mod tests {
    use git::{repository::repo_path, status::StatusCode};
    use gpui::{Modifiers, TestAppContext, UpdateGlobal, VisualTestContext, px};
    use project::FakeFs;
    use serde_json::json;
    use settings::SettingsStore;
    use theme::LoadThemes;
    use util::path;
    use workspace::MultiWorkspace;

    use super::*;

    fn init_test(cx: &mut gpui::TestAppContext) {
        zlog::init_test();

        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
        });
    }

    fn register_git_commit_language(project: &Entity<Project>, cx: &mut VisualTestContext) {
        project.read_with(cx, |project, _| {
            for name in ["Git Commit", "Git Commit Message"] {
                project.languages().add(Arc::new(language::Language::new(
                    language::LanguageConfig {
                        name: name.into(),
                        ..Default::default()
                    },
                    None,
                )));
            }
        });
    }

    async fn await_git_panel_entries(panel: &Entity<GitPanel>, cx: &mut VisualTestContext) {
        let handle = cx.update_window_entity(panel, |panel, _, _| panel.changes.take_update_task());
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        handle.await;
    }

    async fn setup_git_panel_with_changes(
        cx: &mut TestAppContext,
        tree: serde_json::Value,
        status_entries: &[(&str, git::status::StatusCode)],
    ) -> (
        Arc<FakeFs>,
        Entity<Project>,
        Entity<Workspace>,
        Entity<GitPanel>,
        VisualTestContext,
    ) {
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(path!("/project"), tree).await;

        if !status_entries.is_empty() {
            fs.set_status_for_repo(
                path!("/project/.git").as_ref(),
                &status_entries
                    .iter()
                    .map(|(path, status)| (*path, status.worktree()))
                    .collect::<Vec<_>>(),
            );
        }

        let project = Project::test(fs.clone(), [Path::new(path!("/project"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);

        cx.read(|cx| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .as_local()
                .unwrap()
                .scan_complete()
        })
        .await;

        cx.executor().run_until_parked();

        let panel = workspace.update_in(&mut cx, GitPanel::new);
        await_git_panel_entries(&panel, &mut cx).await;

        (fs, project, workspace, panel, cx)
    }

    #[gpui::test]
    async fn test_commit_modal_shows_the_intellij_commit_buttons(cx: &mut TestAppContext) {
        init_test(cx);
        let (_, _, workspace, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;

        workspace.update_in(&mut cx, |workspace, window, cx| {
            workspace.add_panel(panel.clone(), window, cx);
            CommitModal::toggle(
                workspace,
                Some(crate::commit_modal::ForceMode::Commit),
                window,
                cx,
            );
        });
        cx.run_until_parked();

        assert!(
            cx.debug_bounds("commit-modal-commit-button").is_some(),
            "the footer shows the filled Commit button"
        );
        assert!(
            cx.debug_bounds("commit-modal-commit-and-push-button")
                .is_some(),
            "the footer shows the outlined Commit and Push… button"
        );
        assert!(
            cx.debug_bounds("commit-modal-options").is_some(),
            "the footer shows the commit options button"
        );
    }

    #[gpui::test]
    async fn test_commit_modal_hides_commit_and_push_in_batch_mode(cx: &mut TestAppContext) {
        init_test(cx);
        let (_, project, workspace, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;

        workspace.update_in(&mut cx, |workspace, window, cx| {
            workspace.add_panel(panel.clone(), window, cx);
            CommitModal::toggle(
                workspace,
                Some(crate::commit_modal::ForceMode::Commit),
                window,
                cx,
            );
        });
        cx.run_until_parked();

        let modal = workspace
            .read_with(&cx, |workspace, cx| {
                workspace.active_modal::<CommitModal>(cx)
            })
            .expect("the commit modal is open");
        let repository = project
            .read_with(&cx, |project, cx| project.active_repository(cx))
            .expect("the project has an active repository");
        let (sender, _receiver) = futures::channel::oneshot::channel();
        modal.update(&mut cx, |modal, cx| {
            modal.set_completion(repository, sender);
            cx.notify();
        });
        cx.run_until_parked();

        assert!(cx.debug_bounds("commit-modal-commit-button").is_some());
        assert_eq!(
            cx.debug_bounds("commit-modal-commit-and-push-button"),
            None,
            "a batch commit has no push action to chain"
        );
    }

    #[gpui::test]
    async fn test_commit_and_push_without_a_commit_message_does_nothing(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, _, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
                "other": "modified\n",
            }),
            &[
                ("file", StatusCode::Modified),
                ("other", StatusCode::Modified),
            ],
        )
        .await;

        panel.update_in(&mut cx, |panel, window, cx| {
            CommitLauncher.commit_and_push(panel, window, cx);
        });
        cx.run_until_parked();

        let commit_count = fs
            .with_git_state(path!("/project/.git").as_ref(), false, |state| {
                state.commit_history.len()
            })
            .expect("fake repository should exist");
        assert_eq!(
            commit_count, 0,
            "an empty commit message must not start a commit, and no push may follow it"
        );
    }

    #[gpui::test]
    async fn test_skip_hooks_toggle(cx: &mut TestAppContext) {
        init_test(cx);
        let (_, _, _, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;

        panel.update_in(&mut cx, |panel, window, cx| {
            assert!(!panel.skip_hooks_enabled());
            panel.toggle_skip_hooks(&SkipHooks, window, cx);
            assert!(panel.skip_hooks_enabled());
            assert!(panel.commit_toggles.commit_options().no_verify);

            panel.toggle_skip_hooks(&SkipHooks, window, cx);
            assert!(!panel.skip_hooks_enabled());
            assert!(!panel.commit_toggles.commit_options().no_verify);
        });
    }

    #[gpui::test]
    async fn test_git_panel_changes_count_skips_reverted_entries(cx: &mut TestAppContext) {
        init_test(cx);
        let (_, _, _, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
                "other": "modified\n",
            }),
            &[
                ("file", StatusCode::Modified),
                ("other", StatusCode::Modified),
            ],
        )
        .await;
        panel.read_with(&cx, |panel, _| {
            assert_eq!(panel.changes.entries().len(), 2);
            assert_eq!(panel.changes.changes_count(), 2);
        });

        let repository = panel.read_with(&cx, |panel, _| {
            panel
                .active_repository
                .clone()
                .expect("the panel has an active repository")
        });
        repository
            .update(&mut cx, |repository, cx| {
                repository.checkout_files("HEAD", vec![repo_path("file")], cx)
            })
            .await
            .expect("reverting the file succeeds");
        cx.run_until_parked();

        panel.update(&mut cx, |panel, cx| panel.update_status_entries(cx));
        panel.read_with(&cx, |panel, _| {
            assert_eq!(panel.changes.entries().len(), 1);
            assert_eq!(panel.changes.changes_count(), panel.changes.entries().len());
        });
    }

    #[gpui::test]
    async fn test_commit_saves_edited_files_first_and_commits_them_like_intellij(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "changed.txt": "changed on disk\n",
                "edited.txt": "committed\n",
            }),
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_head_and_index_for_repo(
            dot_git,
            &[
                ("changed.txt", "committed\n".into()),
                ("edited.txt", "committed\n".into()),
            ],
        );
        let project = Project::test(fs.clone(), [Path::new(path!("/project"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        project
            .update(&mut cx, |project, cx| project.git_scans_complete(cx))
            .await;
        cx.executor().run_until_parked();
        let panel = workspace.update_in(&mut cx, GitPanel::new);
        await_git_panel_entries(&panel, &mut cx).await;

        let edited_buffer = project
            .update(&mut cx, |project, cx| {
                project.open_local_buffer(path!("/project/edited.txt"), cx)
            })
            .await
            .unwrap();
        edited_buffer.update(&mut cx, |buffer, cx| {
            buffer.edit([(0..0, "edited in the editor\n")], None, cx)
        });

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Commit everything", cx));
            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            assert!(CommitLauncher.commit(panel, &focus_handle, window, cx));
        });
        cx.run_until_parked();

        assert!(
            !edited_buffer.read_with(&cx, |buffer, _| buffer.is_dirty()),
            "the edited file is saved before the commit"
        );
        let head_contents = fs
            .with_git_state(dot_git, false, |state| state.head_contents.clone())
            .expect("fake repository should exist");
        assert_eq!(
            head_contents
                .get(&repo_path("edited.txt"))
                .map(|contents| String::from_utf8_lossy(contents).into_owned())
                .as_deref(),
            Some("edited in the editor\ncommitted\n"),
            "the commit contains what the editor showed"
        );
        assert_eq!(
            head_contents
                .get(&repo_path("changed.txt"))
                .map(|contents| String::from_utf8_lossy(contents).into_owned())
                .as_deref(),
            Some("changed on disk\n")
        );
        let repository = project.read_with(&cx, |project, cx| {
            project
                .active_repository(cx)
                .expect("the project has a repository")
        });
        repository.read_with(&cx, |repository, _| {
            assert_eq!(
                repository.cached_status().count(),
                0,
                "nothing looks uncommitted after the commit"
            );
        });
    }

    #[gpui::test]
    async fn test_commit_never_saves_over_a_file_changed_on_disk_or_outside_the_repository(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "changed.txt": "committed\n",
            }),
        )
        .await;
        fs.insert_tree(path!("/notes"), json!({ "todo.txt": "buy milk\n" }))
            .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_head_and_index_for_repo(dot_git, &[("changed.txt", "committed\n".into())]);
        let project = Project::test(
            fs.clone(),
            [Path::new(path!("/project")), Path::new(path!("/notes"))],
            cx,
        )
        .await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        project
            .update(&mut cx, |project, cx| project.git_scans_complete(cx))
            .await;
        let panel = workspace.update_in(&mut cx, GitPanel::new);

        let changed_buffer = project
            .update(&mut cx, |project, cx| {
                project.open_local_buffer(path!("/project/changed.txt"), cx)
            })
            .await
            .unwrap();
        let notes_buffer = project
            .update(&mut cx, |project, cx| {
                project.open_local_buffer(path!("/notes/todo.txt"), cx)
            })
            .await
            .unwrap();
        for buffer in [&changed_buffer, &notes_buffer] {
            buffer.update(&mut cx, |buffer, cx| {
                buffer.edit([(0..0, "edited in the editor\n")], None, cx)
            });
        }
        fs.insert_file(path!("/project/changed.txt"), b"changed outside\n".to_vec())
            .await;
        cx.run_until_parked();
        assert!(changed_buffer.read_with(&cx, |buffer, _| buffer.has_conflict()));
        await_git_panel_entries(&panel, &mut cx).await;

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Commit", cx));
            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            assert!(CommitLauncher.commit(panel, &focus_handle, window, cx));
        });
        cx.run_until_parked();

        assert_eq!(
            fs.load(Path::new(path!("/project/changed.txt")))
                .await
                .unwrap(),
            "changed outside\n",
            "a file that changed on disk is never overwritten by the commit's save"
        );
        assert!(changed_buffer.read_with(&cx, |buffer, _| buffer.is_dirty()));
        let head_contents = fs
            .with_git_state(dot_git, false, |state| state.head_contents.clone())
            .expect("fake repository should exist");
        assert_eq!(
            head_contents
                .get(&repo_path("changed.txt"))
                .map(|contents| String::from_utf8_lossy(contents).into_owned())
                .as_deref(),
            Some("changed outside\n"),
            "the commit takes what is on disk"
        );
        assert!(
            notes_buffer.read_with(&cx, |buffer, _| buffer.is_dirty()),
            "files outside the repository are not the commit's business"
        );
        assert_eq!(
            fs.load(Path::new(path!("/notes/todo.txt"))).await.unwrap(),
            "buy milk\n"
        );
    }

    #[gpui::test]
    async fn test_skip_hooks_clears_after_successful_commit(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, _, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Test commit", cx));
            panel.toggle_skip_hooks(&SkipHooks, window, cx);
            assert!(panel.commit_toggles.commit_options().no_verify);

            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            assert!(CommitLauncher.commit(panel, &focus_handle, window, cx));
        });
        cx.run_until_parked();

        panel.read_with(&cx, |panel, _| {
            assert!(!panel.skip_hooks_enabled());
        });
        let commit_count = fs
            .with_git_state(path!("/project/.git").as_ref(), false, |state| {
                state.commit_history.len()
            })
            .expect("fake repository should exist");
        assert_eq!(commit_count, 1);
    }

    fn branch_notices(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) -> Vec<(Option<String>, String)> {
        workspace.read_with(cx, |workspace, cx| {
            workspace
                .notification_views()
                .into_iter()
                .filter_map(|view| {
                    view.downcast::<crate::branch_operations::branch_notification::BranchNotification>()
                        .ok()
                })
                .map(|notification| {
                    let notice = notification.read(cx).notice();
                    (
                        notice.title.as_ref().map(|title| title.to_string()),
                        notice.message.to_string(),
                    )
                })
                .collect()
        })
    }

    #[gpui::test]
    async fn test_a_pull_request_is_opened_in_the_repository_the_branch_was_pushed_to(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        cx.update(|cx| {
            GitHostingProviderRegistry::set_global(Arc::new(GitHostingProviderRegistry::new()), cx);
            git_hosting_providers::init(cx);
        });
        let (fs, _, workspace, panel, mut cx) =
            setup_git_panel_with_changes(cx, json!({ ".git": {}, "file": "content\n" }), &[]).await;
        workspace.update_in(&mut cx, |workspace, window, cx| {
            workspace.add_panel(panel.clone(), window, cx)
        });
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_remote_for_repo(dot_git, "origin", "https://github.com/parent/repo.git");
        fs.set_remote_for_repo(dot_git, "fork", "https://github.com/me/repo.git");
        fs.set_branch_name(dot_git, Some("topic"));
        fs.with_git_state(dot_git, true, |state| {
            state.refs.insert(
                "refs/remotes/fork/topic".to_string(),
                "1111111111111111111111111111111111111111".to_string(),
            );
            state.upstreams.insert(
                "topic".to_string(),
                Upstream {
                    slashed_remote: None,
                    ref_name: "refs/remotes/fork/topic".into(),
                    tracking: UpstreamTracking::Tracked(git::repository::UpstreamTrackingStatus {
                        ahead: 0,
                        behind: 0,
                    }),
                },
            );
        })
        .expect("fake repository should exist");
        await_git_panel_entries(&panel, &mut cx).await;
        cx.run_until_parked();

        cx.dispatch_action(zed_actions::git::CreatePullRequest::default());
        cx.run_until_parked();

        let url = cx.opened_url().expect("the pull request page is opened");
        assert!(
            url.starts_with("https://github.com/me/repo/"),
            "opened {url}"
        );
    }

    #[gpui::test]
    async fn test_uncommit_is_ignored_while_a_commit_is_running(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, _, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        let gate = fs::FakeBlobReadGate::default();
        fs.with_git_state(dot_git, false, |state| {
            state.commit_gate = Some(gate.clone());
        })
        .expect("fake repository should exist");

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Second commit", cx));
            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            assert!(CommitLauncher.commit(panel, &focus_handle, window, cx));
        });
        cx.run_until_parked();
        assert_eq!(gate.waiting(), 1, "the commit waits at the gate");

        panel.update_in(&mut cx, |panel, window, cx| {
            Uncommit.uncommit(panel, window, cx)
        });
        cx.run_until_parked();
        gate.open();
        cx.run_until_parked();

        let commit_count = fs
            .with_git_state(dot_git, false, |state| state.commit_history.len())
            .expect("fake repository should exist");
        assert_eq!(commit_count, 1, "the running commit must not be undone");
        panel.read_with(&cx, |panel, cx| {
            assert!(!panel.pending.commit_running());
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                "",
                "the commit finished normally and cleared its message"
            );
        });
    }

    #[gpui::test]
    async fn test_commit_and_push_pushes_the_new_commit_and_sets_the_upstream(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let (fs, _, workspace, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_branch_name(dot_git, Some("main"));
        fs.set_remote_for_repo(dot_git, "origin", "https://example.com/origin.git");
        cx.run_until_parked();

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Publish", cx));
            CommitLauncher.commit_and_push(panel, window, cx);
        });
        cx.run_until_parked();

        let (commit_count, pushes) = fs
            .with_git_state(dot_git, false, |state| {
                (state.commit_history.len(), state.pushes.clone())
            })
            .expect("fake repository should exist");
        assert_eq!(commit_count, 1);
        assert_eq!(
            pushes,
            vec![fs::FakePush {
                branch: "main".to_string(),
                remote_branch: "main".to_string(),
                remote: "origin".to_string(),
                options: Some(PushOptions::SetUpstream),
            }],
            "a branch without an upstream is published with --set-upstream"
        );
        assert_eq!(
            branch_notices(&workspace, &mut cx),
            vec![(
                Some("Pushed main to origin/main".to_string()),
                String::new()
            )]
        );
        panel.read_with(&cx, |panel, _| {
            assert!(
                panel.pending.remote_operation().is_none(),
                "the push released the remote operation slot"
            );
        });
    }

    #[gpui::test]
    async fn test_commit_and_push_stays_with_the_committed_repository(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/root"),
            json!({
                "project-a": { ".git": {}, "file": "modified\n" },
                "project-b": { ".git": {}, "file": "modified\n" },
            }),
        )
        .await;
        let dot_git_a = Path::new(path!("/root/project-a/.git"));
        let dot_git_b = Path::new(path!("/root/project-b/.git"));
        for dot_git in [dot_git_a, dot_git_b] {
            fs.set_status_for_repo(dot_git, &[("file", StatusCode::Modified.worktree())]);
            fs.set_branch_name(dot_git, Some("main"));
            fs.set_remote_for_repo(dot_git, "origin", "https://example.com/origin.git");
        }
        let gate = fs::FakeBlobReadGate::default();
        fs.with_git_state(dot_git_a, false, |state| {
            state.commit_gate = Some(gate.clone());
        })
        .expect("fake repository should exist");

        let project = Project::test(
            fs.clone(),
            [
                Path::new(path!("/root/project-a")),
                Path::new(path!("/root/project-b")),
            ],
            cx,
        )
        .await;
        let (repository_a, repository_b) = project.read_with(cx, |project, cx| {
            let repository_at = |path: &str| {
                project
                    .git_store()
                    .read(cx)
                    .repositories()
                    .values()
                    .find(|repository| {
                        repository.read(cx).work_directory_abs_path.as_ref() == Path::new(path)
                    })
                    .cloned()
                    .expect("the repository exists")
            };
            (
                repository_at(path!("/root/project-a")),
                repository_at(path!("/root/project-b")),
            )
        });
        repository_a.update(cx, |repository, cx| repository.set_as_active_repository(cx));

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        register_git_commit_language(&project, cx);
        let panel = workspace.update_in(cx, GitPanel::new);
        cx.run_until_parked();
        await_git_panel_entries(&panel, cx).await;

        panel.update_in(cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Commit in A", cx));
            CommitLauncher.commit_and_push(panel, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(gate.waiting(), 1, "the commit waits at the gate");

        repository_b.update(cx, |repository, cx| repository.set_as_active_repository(cx));
        cx.run_until_parked();
        panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Draft for B", cx));
        });
        gate.open();
        cx.run_until_parked();

        let pushed_remote_branches = |dot_git: &Path| {
            fs.with_git_state(dot_git, false, |state| {
                state
                    .pushes
                    .iter()
                    .map(|push| push.remote_branch.clone())
                    .collect::<Vec<_>>()
            })
            .expect("fake repository should exist")
        };
        assert_eq!(pushed_remote_branches(dot_git_a), vec!["main".to_string()]);
        assert_eq!(pushed_remote_branches(dot_git_b), Vec::<String>::new());
        panel.read_with(cx, |panel, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                "Draft for B"
            );
        });
        repository_a.read_with(cx, |repository, cx| {
            let buffer = repository
                .commit_message_buffer()
                .expect("repository commit message buffer should be open");
            assert_eq!(buffer.read(cx).text(), "");
        });
    }

    #[gpui::test]
    async fn test_push_to_another_remote_keeps_the_local_branch_name(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, _, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_branch_name(dot_git, Some("my-fix"));
        fs.set_remote_for_repo(dot_git, "origin", "https://example.com/fork.git");
        fs.set_upstream_for_repo(
            dot_git,
            "my-fix",
            "upstream/dev",
            UpstreamTracking::Tracked(git::repository::UpstreamTrackingStatus {
                ahead: 1,
                behind: 0,
            }),
        );
        cx.run_until_parked();

        panel.update_in(&mut cx, |panel, window, cx| {
            RemoteOperations.push(panel, false, true, window, cx)
        });
        cx.run_until_parked();

        let pushes = fs
            .with_git_state(dot_git, false, |state| state.pushes.clone())
            .expect("fake repository should exist");
        assert_eq!(
            pushes,
            vec![fs::FakePush {
                branch: "my-fix".to_string(),
                remote_branch: "my-fix".to_string(),
                remote: "origin".to_string(),
                options: None,
            }]
        );
    }

    #[gpui::test]
    async fn test_merge_resolved_without_changes_can_be_committed(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, _, panel, mut cx) =
            setup_git_panel_with_changes(cx, json!({ ".git": {} }), &[]).await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_merge_message_for_repo(dot_git, Some("Merge branch 'side'"));
        cx.run_until_parked();
        await_git_panel_entries(&panel, &mut cx).await;

        panel.update_in(&mut cx, |panel, window, cx| {
            assert_eq!(
                CommitButton.configure_commit_button(panel, cx),
                (true, "Commit Tracked")
            );
            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            assert!(CommitLauncher.commit(panel, &focus_handle, window, cx));
        });
        cx.run_until_parked();

        let commit_requested = fs
            .with_git_state(dot_git, false, |state| {
                state
                    .sequencer_requests
                    .iter()
                    .any(|(operation, _)| *operation == fs::FakeGitOperation::Commit)
            })
            .expect("fake repository should exist");
        assert!(commit_requested, "git commit concludes the merge");
    }

    #[gpui::test]
    async fn test_commit_and_push_on_a_detached_head_says_nothing_was_pushed(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let (fs, _, workspace, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_branch_name(dot_git, None::<String>);
        fs.set_remote_for_repo(dot_git, "origin", "https://example.com/origin.git");
        cx.run_until_parked();

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Detached", cx));
            CommitLauncher.commit_and_push(panel, window, cx);
        });
        cx.run_until_parked();

        let (commit_count, pushes) = fs
            .with_git_state(dot_git, false, |state| {
                (state.commit_history.len(), state.pushes.clone())
            })
            .expect("fake repository should exist");
        assert_eq!(commit_count, 1);
        assert_eq!(pushes, Vec::new());
        assert_eq!(
            branch_notices(&workspace, &mut cx),
            vec![(
                Some("Cannot Push".to_string()),
                "There is no checked-out branch to push.".to_string()
            )]
        );
    }

    #[gpui::test]
    async fn test_failed_commit_shows_the_hook_output(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, workspace, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;
        fs.set_simulated_git_failure_for_repo(
            Path::new(path!("/project/.git")),
            fs::FakeGitOperation::Commit,
            Some((
                git::repository::GitFailureKind::Other,
                "lint-staged failed:\nsrc/main.rs: unused variable `x`\n",
            )),
        );

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Fix the build", cx));
            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            assert!(CommitLauncher.commit(panel, &focus_handle, window, cx));
        });
        cx.run_until_parked();

        assert_eq!(
            branch_notices(&workspace, &mut cx),
            vec![(
                Some("Commit failed with error".to_string()),
                "lint-staged failed:\nsrc/main.rs: unused variable `x`".to_string()
            )]
        );
        panel.read_with(&cx, |panel, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                "Fix the build",
                "a failed commit keeps its message"
            );
        });
    }

    #[gpui::test]
    async fn test_pull_asks_which_remote_to_pull_from(cx: &mut TestAppContext) {
        use picker::PickerDelegate as _;

        init_test(cx);
        let (fs, _, workspace, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.set_branch_name(dot_git, Some("main"));
        fs.set_remote_for_repo(dot_git, "origin", "https://example.com/origin.git");
        fs.set_remote_for_repo(dot_git, "fork", "https://example.com/fork.git");
        cx.run_until_parked();

        panel.update_in(&mut cx, |panel, window, cx| {
            RemoteOperations.pull(panel, false, window, cx)
        });
        cx.run_until_parked();

        let prompt = workspace.update_in(&mut cx, |workspace, window, cx| {
            let prompt = workspace
                .active_modal::<picker_prompt::PickerPrompt>(cx)
                .expect("pulling with two remotes asks which one to use");
            prompt.update(cx, |prompt, cx| {
                prompt.picker.update(cx, |picker, cx| {
                    picker.delegate.placeholder_text(window, cx)
                })
            })
        });
        assert_eq!(&*prompt, "Pick which remote to pull from");
    }

    #[gpui::test]
    async fn test_stash_pop_reports_git_failure_as_unstash_failed(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, workspace, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;
        let dot_git = Path::new(path!("/project/.git"));
        fs.with_git_state(dot_git, true, |state| {
            state.stash_entries = git::stash::GitStash {
                entries: vec![git::stash::StashEntry {
                    index: 0,
                    oid: git::Oid::from_bytes(&[7; 20]).expect("a valid oid"),
                    message: "WIP on main: first".to_string(),
                    branch: Some("main".to_string()),
                    timestamp: 0,
                }]
                .into(),
            };
        })
        .expect("fake repository should exist");
        cx.run_until_parked();

        panel.update_in(&mut cx, |panel, window, cx| {
            StashActions.stash_pop(panel, &StashPop, window, cx)
        });
        cx.run_until_parked();
        let remaining = fs
            .with_git_state(dot_git, false, |state| state.stash_entries.entries.len())
            .expect("fake repository should exist");
        assert_eq!(remaining, 0, "git: stash pop pops stash@{{0}}");
        assert!(branch_notices(&workspace, &mut cx).is_empty());

        panel.update_in(&mut cx, |panel, window, cx| {
            StashActions.stash_pop(panel, &StashPop, window, cx)
        });
        cx.run_until_parked();
        assert_eq!(
            branch_notices(&workspace, &mut cx),
            vec![(
                Some("Unstash failed".to_string()),
                "error: stash@{0} is not a valid reference".to_string()
            )]
        );
    }

    #[gpui::test]
    async fn test_skip_hooks_remains_enabled_after_failed_commit(cx: &mut TestAppContext) {
        init_test(cx);
        let (fs, _, _, panel, mut cx) = setup_git_panel_with_changes(
            cx,
            json!({
                ".git": {},
                "file": "modified\n",
            }),
            &[("file", StatusCode::Modified)],
        )
        .await;

        fs.set_status_for_repo(
            path!("/project/.git").as_ref(),
            &[("file", StatusCode::Modified.index())],
        );
        cx.run_until_parked();
        await_git_panel_entries(&panel, &mut cx).await;
        fs.with_git_state(path!("/project/.git").as_ref(), false, |state| {
            state.index_contents = state.head_contents.clone();
        })
        .expect("fake repository should exist");

        panel.update_in(&mut cx, |panel, window, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text("Test commit", cx));
            panel.toggle_skip_hooks(&SkipHooks, window, cx);
            assert!(panel.commit_toggles.commit_options().no_verify);

            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            assert!(CommitLauncher.commit(panel, &focus_handle, window, cx));
        });
        cx.run_until_parked();

        panel.read_with(&cx, |panel, _| {
            assert!(panel.skip_hooks_enabled());
        });
        let commit_count = fs
            .with_git_state(path!("/project/.git").as_ref(), false, |state| {
                state.commit_history.len()
            })
            .expect("fake repository should exist");
        assert_eq!(commit_count, 0);
    }

    #[gpui::test]
    async fn test_git_init_ignores_single_file_worktrees(cx: &mut TestAppContext) {
        init_test(cx);

        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(path!("/demo"), json!({ "plain.txt": "hello" }))
            .await;

        let project = Project::test(fs.clone(), [Path::new(path!("/demo/plain.txt"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        cx.run_until_parked();

        let panel = workspace.update_in(cx, GitPanel::new);
        panel.update_in(cx, |panel, window, cx| {
            RemoteOperations.git_init(panel, window, cx)
        });
        cx.run_until_parked();

        assert!(
            cx.has_pending_prompt(),
            "git init should ask for a directory instead of running in a single-file worktree"
        );
        assert!(
            !fs.is_dir(Path::new(path!("/demo/plain.txt/.git"))).await,
            "git init should not run inside a single-file worktree"
        );
    }

    #[gpui::test]
    async fn test_entry_worktree_paths(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "zed": {
                    ".git": {},
                    "crates": {
                        "gpui": {
                            "gpui.rs": "fn main() {}"
                        },
                        "util": {
                            "util.rs": "fn do_it() {}"
                        }
                    }
                },
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/zed/.git")),
            &[
                ("crates/gpui/gpui.rs", StatusCode::Modified.worktree()),
                ("crates/util/util.rs", StatusCode::Modified.worktree()),
            ],
        );
        let project =
            Project::test(fs.clone(), [path!("/root/zed/crates/gpui").as_ref()], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);

        cx.read(|cx| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .as_local()
                .unwrap()
                .scan_complete()
        })
        .await;

        cx.executor().run_until_parked();

        let panel = workspace.update_in(cx, GitPanel::new);
        await_git_panel_entries(&panel, cx).await;

        let status_entries = panel.read_with(cx, |panel, _| panel.changes.entries().to_vec());
        pretty_assertions::assert_eq!(
            status_entries,
            [
                GitStatusEntry {
                    repo_path: repo_path("crates/gpui/gpui.rs"),
                    status: StatusCode::Modified.worktree(),
                    staging: StageStatus::Unstaged,
                },
                GitStatusEntry {
                    repo_path: repo_path("crates/util/util.rs"),
                    status: StatusCode::Modified.worktree(),
                    staging: StageStatus::Unstaged,
                },
            ],
        );
    }

    #[gpui::test]
    async fn test_amend_commit_message_handling(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "project": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}"
                    }
                }
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/project/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );

        let project = Project::test(fs.clone(), [Path::new(path!("/root/project"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);

        let panel = workspace.update_in(cx, GitPanel::new);

        // Test: User has commit message, enables amend (saves message), then disables (restores message)
        panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, "Initial commit message")], None, cx);
                });

            panel.set_amend_pending(true, cx);
            assert!(panel.commit_toggles.original_message().is_some());

            panel.set_amend_pending(false, cx);
            let current_message = panel.commit_message.buffer().clone().read(cx).text();
            assert_eq!(current_message, "Initial commit message");
            assert!(panel.commit_toggles.original_message().is_none());
        });

        // Test: User has empty commit message, enables amend, then disables (clears message)
        panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, "")], None, cx);
                });

            panel.set_amend_pending(true, cx);
            assert!(panel.commit_toggles.original_message().is_none());

            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, "Previous commit message")], None, cx);
                });

            panel.set_amend_pending(false, cx);
            let current_message = panel.commit_message.buffer().clone().read(cx).text();
            assert_eq!(current_message, "");
        });
    }

    async fn amend_test_panel(
        cx: &mut TestAppContext,
    ) -> (Arc<FakeFs>, Entity<GitPanel>, VisualTestContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({"project": {".git": {}, "src": {"main.rs": "fn main() {}"}}}),
        )
        .await;
        fs.set_head_for_repo(
            Path::new(path!("/root/project/.git")),
            &[("src/main.rs", "fn main() {}".to_string())],
            "1111111111111111111111111111111111111111",
        );
        let project = Project::test(fs.clone(), [Path::new(path!("/root/project"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        let panel = workspace.update_in(&mut cx, GitPanel::new);
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        cx.run_until_parked();
        (fs, panel, cx)
    }

    fn set_draft(panel: &Entity<GitPanel>, text: &str, cx: &mut VisualTestContext) {
        panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| buffer.set_text(text, cx));
        });
    }

    fn draft(panel: &Entity<GitPanel>, cx: &mut VisualTestContext) -> String {
        panel.update(cx, |panel, cx| {
            panel.commit_message.buffer().clone().read(cx).text()
        })
    }

    #[gpui::test]
    async fn test_amend_is_abandoned_once_head_moves(cx: &mut TestAppContext) {
        let (fs, panel, mut cx) = amend_test_panel(cx).await;
        let cx = &mut cx;
        set_draft(&panel, "my draft", cx);
        panel.update(cx, |panel, cx| panel.toggle_amend_pending(cx));
        cx.run_until_parked();

        fs.set_head_for_repo(
            Path::new(path!("/root/project/.git")),
            &[("src/main.rs", "fn main() {}".to_string())],
            "2222222222222222222222222222222222222222",
        );
        cx.run_until_parked();
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        cx.run_until_parked();

        assert!(!panel.read_with(cx, |panel, _| panel.amend_pending()));
        assert_eq!(draft(&panel, cx), "my draft");
    }

    #[gpui::test]
    async fn test_amend_message_that_loads_late_keeps_the_restored_draft(cx: &mut TestAppContext) {
        let (_fs, panel, mut cx) = amend_test_panel(cx).await;
        let cx = &mut cx;
        set_draft(&panel, "my draft", cx);

        panel.update(cx, |panel, cx| {
            panel.toggle_amend_pending(cx);
            panel.toggle_amend_pending(cx);
        });
        cx.run_until_parked();

        assert_eq!(draft(&panel, cx), "my draft");
    }

    #[gpui::test]
    async fn test_commit_message_restored_after_reconnect(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "project-a": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}"
                    }
                },
                "project-b": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}"
                    }
                }
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/project-a/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );
        fs.set_status_for_repo(
            Path::new(path!("/root/project-b/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );

        let project = Project::test(
            fs.clone(),
            [
                Path::new(path!("/root/project-a")),
                Path::new(path!("/root/project-b")),
            ],
            cx,
        )
        .await;
        let (repository_a, repository_b) = project.read_with(cx, |project, cx| {
            let git_store = project.git_store().clone();
            let mut repository_a = None;
            let mut repository_b = None;
            for repository in git_store.read(cx).repositories().values() {
                let work_directory_abs_path = &repository.read(cx).work_directory_abs_path;
                if work_directory_abs_path.as_ref() == Path::new(path!("/root/project-a")) {
                    repository_a = Some(repository.clone());
                } else if work_directory_abs_path.as_ref() == Path::new(path!("/root/project-b")) {
                    repository_b = Some(repository.clone());
                }
            }
            (
                repository_a.expect("should have repository for project-a"),
                repository_b.expect("should have repository for project-b"),
            )
        });
        repository_a.update(cx, |repository, cx| repository.set_as_active_repository(cx));

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);

        register_git_commit_language(&project, cx);
        let panel = workspace.update_in(cx, GitPanel::new);
        cx.run_until_parked();

        let message_a = "Restore repository A message";
        panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, message_a)], None, cx);
                });
        });

        repository_b.update(cx, |repository, cx| repository.set_as_active_repository(cx));
        cx.run_until_parked();

        let message_b = "Restore repository B message";
        let serialized_panel = panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, message_b)], None, cx);
                });

            SerializedGitPanel {
                signoff_enabled: false,
                commit_messages: panel.commit_message.serialized_commit_messages(panel, cx),
            }
        });

        for repository in [&repository_a, &repository_b] {
            let buffer = repository.read_with(cx, |repository, _| {
                repository
                    .commit_message_buffer()
                    .expect("repository commit message buffer should be open")
                    .clone()
            });
            buffer.update(cx, |buffer, cx| {
                let start = buffer.anchor_before(0);
                let end = buffer.anchor_after(buffer.len());
                buffer.edit([(start..end, "")], None, cx);
            });
        }

        let restored_panel = workspace.update_in(cx, |workspace, window, cx| {
            GitPanel::new_with_serialized_panel(workspace, Some(serialized_panel), window, cx)
        });
        cx.run_until_parked();

        restored_panel.read_with(cx, |panel, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                message_b
            );
        });

        repository_a.update(cx, |repository, cx| repository.set_as_active_repository(cx));
        cx.run_until_parked();

        restored_panel.read_with(cx, |panel, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                message_a
            );
        });

        restored_panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, "")], None, cx);
                });
        });

        assert_mismatched_draft_not_restored(&workspace, message_a, cx);
    }

    fn assert_mismatched_draft_not_restored(
        workspace: &Entity<Workspace>,
        message_a: &str,
        cx: &mut VisualTestContext,
    ) {
        let mismatched_serialized_panel = SerializedGitPanel {
            signoff_enabled: false,
            commit_messages: BTreeMap::from_iter([(
                path!("/root/other-project").to_string(),
                SerializedCommitMessage {
                    message: Some(message_a.to_string()),
                    original_message: None,
                    ..Default::default()
                },
            )]),
        };
        let mismatched_panel = workspace.update_in(cx, |workspace, window, cx| {
            GitPanel::new_with_serialized_panel(
                workspace,
                Some(mismatched_serialized_panel),
                window,
                cx,
            )
        });
        cx.run_until_parked();

        mismatched_panel.read_with(cx, |panel, cx| {
            // The draft is not restored because the serialized work directory
            // does not match the active repository, so it cannot leak across
            // repositories.
            assert_eq!(panel.commit_message.buffer().clone().read(cx).text(), "");
        });
    }

    #[gpui::test]
    async fn test_commit_template_applied_fresh_after_template_file_change(
        cx: &mut TestAppContext,
    ) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "project": {
                    ".git": {},
                    "src": { "main.rs": "fn main() {}" }
                }
            }),
        )
        .await;
        fs.set_status_for_repo(
            Path::new(path!("/root/project/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );
        fs.with_git_state(Path::new(path!("/root/project/.git")), false, |state| {
            state.commit_template = Some(GitCommitTemplate {
                template: "Template1\n".to_string(),
            })
        })
        .unwrap();

        let project = Project::test(fs.clone(), [Path::new(path!("/root/project"))], cx).await;
        let repository = project.read_with(cx, |project, cx| {
            project
                .git_store()
                .read(cx)
                .repositories()
                .values()
                .next()
                .unwrap()
                .clone()
        });
        repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        register_git_commit_language(&project, cx);

        let panel = workspace.update_in(cx, GitPanel::new);
        cx.run_until_parked();

        panel.read_with(cx, |panel, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                "Template1\n",
                "template should be applied initially"
            );
        });

        // Update the commit template returned by the fake git repository and
        // simulate restart: empty the active commit buffer and reload the panel
        // from the same serialized state the previous session would have written.
        fs.with_git_state(Path::new(path!("/root/project/.git")), false, |state| {
            state.commit_template = Some(GitCommitTemplate {
                template: "Template2\n".to_string(),
            })
        })
        .unwrap();
        let serialized_panel = panel.update(cx, |panel, cx| SerializedGitPanel {
            signoff_enabled: false,
            commit_messages: panel.commit_message.serialized_commit_messages(panel, cx),
        });
        let buffer = repository.read_with(cx, |repository, _| {
            repository.commit_message_buffer().unwrap().clone()
        });
        buffer.update(cx, |buffer, cx| {
            let start = buffer.anchor_before(0);
            let end = buffer.anchor_after(buffer.len());
            buffer.edit([(start..end, "")], None, cx);
        });

        let restored_panel = workspace.update_in(cx, |workspace, window, cx| {
            GitPanel::new_with_serialized_panel(workspace, Some(serialized_panel), window, cx)
        });
        cx.run_until_parked();

        restored_panel.read_with(cx, |panel, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                "Template2\n",
                "updated commit template should be re-applied across restarts"
            );
        });
    }

    #[gpui::test]
    async fn test_user_draft_preserved_when_template_changes(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "project": {
                    ".git": {},
                    "src": { "main.rs": "fn main() {}" }
                }
            }),
        )
        .await;
        fs.set_status_for_repo(
            Path::new(path!("/root/project/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );
        fs.with_git_state(Path::new(path!("/root/project/.git")), false, |state| {
            state.commit_template = Some(GitCommitTemplate {
                template: "Template1\n".to_string(),
            })
        })
        .unwrap();

        let project = Project::test(fs.clone(), [Path::new(path!("/root/project"))], cx).await;
        let repository = project.read_with(cx, |project, cx| {
            project
                .git_store()
                .read(cx)
                .repositories()
                .values()
                .next()
                .unwrap()
                .clone()
        });
        repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        register_git_commit_language(&project, cx);

        let panel = workspace.update_in(cx, GitPanel::new);
        cx.run_until_parked();

        // User edits the buffer after the template was applied.
        let user_message = "fix: my actual commit\n";
        panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, user_message)], None, cx);
                });
        });

        // The commit template returned by the fake git repository changes
        // after the user has already started typing. We must not clobber the
        // user's draft.
        fs.with_git_state(Path::new(path!("/root/project/.git")), false, |state| {
            state.commit_template = Some(GitCommitTemplate {
                template: "Template2\n".to_string(),
            })
        })
        .unwrap();
        let serialized_panel = panel.update(cx, |panel, cx| SerializedGitPanel {
            signoff_enabled: false,
            commit_messages: panel.commit_message.serialized_commit_messages(panel, cx),
        });

        // Simulate a restart and restore from the serialized state.
        let buffer = repository.read_with(cx, |repository, _| {
            repository.commit_message_buffer().unwrap().clone()
        });
        buffer.update(cx, |buffer, cx| {
            let start = buffer.anchor_before(0);
            let end = buffer.anchor_after(buffer.len());
            buffer.edit([(start..end, "")], None, cx);
        });

        let restored_panel = workspace.update_in(cx, |workspace, window, cx| {
            GitPanel::new_with_serialized_panel(workspace, Some(serialized_panel), window, cx)
        });
        cx.run_until_parked();

        restored_panel.read_with(cx, |panel, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                user_message,
                "user-typed draft must be restored verbatim, never overwritten by a later template"
            );
        });
    }

    #[gpui::test]
    async fn test_pending_commit_state_is_per_repository(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "project-a": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}"
                    }
                },
                "project-b": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}"
                    }
                }
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/project-a/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );
        fs.set_status_for_repo(
            Path::new(path!("/root/project-b/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );

        let project = Project::test(
            fs.clone(),
            [
                Path::new(path!("/root/project-a")),
                Path::new(path!("/root/project-b")),
            ],
            cx,
        )
        .await;
        let (repository_a, repository_b) = project.read_with(cx, |project, cx| {
            let git_store = project.git_store().clone();
            let mut repository_a = None;
            let mut repository_b = None;
            for repository in git_store.read(cx).repositories().values() {
                let work_directory_abs_path = &repository.read(cx).work_directory_abs_path;
                if work_directory_abs_path.as_ref() == Path::new(path!("/root/project-a")) {
                    repository_a = Some(repository.clone());
                } else if work_directory_abs_path.as_ref() == Path::new(path!("/root/project-b")) {
                    repository_b = Some(repository.clone());
                }
            }
            (
                repository_a.expect("should have repository for project-a"),
                repository_b.expect("should have repository for project-b"),
            )
        });
        repository_a.update(cx, |repository, cx| repository.set_as_active_repository(cx));

        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);

        register_git_commit_language(&project, cx);
        let panel = workspace.update_in(cx, GitPanel::new);
        cx.run_until_parked();

        // Enter an amend on repository A, then simulate the amend flow loading
        // the last commit message into the editor.
        panel.update(cx, |panel, cx| {
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, "Draft for A")], None, cx);
                });
            panel.set_amend_pending(true, cx);
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    let start = buffer.anchor_before(0);
                    let end = buffer.anchor_after(buffer.len());
                    buffer.edit([(start..end, "Amended message")], None, cx);
                });
            assert!(panel.amend_pending());
            panel.set_skip_hooks_enabled(true, cx);
            assert!(panel.skip_hooks_enabled());
        });

        // Switching the active repository away exits the amend state instead of
        // carrying it over to repository B.
        repository_b.update(cx, |repository, cx| repository.set_as_active_repository(cx));
        cx.run_until_parked();

        panel.update(cx, |panel, cx| {
            assert!(!panel.amend_pending());
            assert!(!panel.skip_hooks_enabled());
            // Only the active repository may serialize a pending amend, and we
            // just left repository A's amend, so nothing is left pending.
            let serialized = panel.commit_message.serialized_commit_messages(panel, cx);
            assert!(serialized.values().all(|message| !message.amend_pending));
        });

        // Repository A's pre-amend draft is restored, discarding the amend edit.
        let buffer_a = repository_a.read_with(cx, |repository, _| {
            repository
                .commit_message_buffer()
                .expect("repository commit message buffer should be open")
                .clone()
        });
        buffer_a.read_with(cx, |buffer, _| {
            assert_eq!(buffer.text(), "Draft for A");
        });
    }

    #[gpui::test]
    async fn test_amend(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "project": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}"
                    }
                }
            }),
        )
        .await;

        fs.set_status_for_repo(
            Path::new(path!("/root/project/.git")),
            &[("src/main.rs", StatusCode::Modified.worktree())],
        );

        let project = Project::test(fs.clone(), [Path::new(path!("/root/project"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);

        // Wait for the project scanning to finish so that `head_commit(cx)` is
        // actually set, otherwise no head commit would be available from which
        // to fetch the latest commit message from.
        cx.executor().run_until_parked();

        let panel = workspace.update_in(cx, GitPanel::new);
        // Amend is unavailable while the repository's commit message loads.
        cx.run_until_parked();
        panel.read_with(cx, |panel, cx| {
            assert!(panel.active_repository.is_some());
            assert!(CommitTextSuggester.head_commit(panel, cx).is_some());
        });

        panel.update_in(cx, |panel, window, cx| {
            // Update the commit editor's message to ensure that its contents
            // are later restored, after amending is finished.
            panel
                .commit_message
                .buffer()
                .clone()
                .update(cx, |buffer, cx| {
                    buffer.set_text("refactor: update main.rs", cx);
                });

            // Start amending the previous commit.
            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            CommitLauncher.amend(panel, &focus_handle, window, cx);
        });

        // Since `GitPanel.amend` attempts to fetch the latest commit message in
        // a background task, we need to wait for it to complete before being
        // able to assert that the commit message editor's state has been
        // updated.
        cx.run_until_parked();

        panel.update_in(cx, |panel, window, cx| {
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                "initial commit"
            );
            assert_eq!(
                panel.commit_toggles.original_message().cloned(),
                Some("refactor: update main.rs".to_string())
            );

            // Finish amending the previous commit.
            let focus_handle = panel.commit_message.editor().clone().focus_handle(cx);
            focus_handle.focus(window, cx);
            CommitLauncher.amend(panel, &focus_handle, window, cx);
        });

        // Since the actual commit logic is run in a background task, we need to
        // await its completion to actually ensure that the commit message
        // editor's contents are set to the original message and haven't been
        // cleared.
        cx.run_until_parked();

        panel.update_in(cx, |panel, _window, cx| {
            // After amending, the commit editor's message should be restored to
            // the original message.
            assert_eq!(
                panel.commit_message.buffer().clone().read(cx).text(),
                "refactor: update main.rs"
            );
            assert!(panel.commit_toggles.original_message().is_none());
        });
    }

    #[gpui::test]
    async fn test_remote_operation_serialization(cx: &mut TestAppContext) {
        init_test(cx);

        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
            }),
        )
        .await;

        let project = Project::test(fs.clone(), [Path::new(path!("/project"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        let panel = workspace.update_in(cx, GitPanel::new);

        panel.update(cx, |panel, cx| {
            // The first remote operation starts and records its kind, which the
            // button uses to render an "in progress" tooltip.
            assert!(
                panel
                    .pending
                    .start_remote_operation(RemoteOperationKind::Fetch)
            );
            assert!(matches!(
                panel.pending.remote_operation(),
                Some(RemoteOperationKind::Fetch)
            ));

            // A second remote operation is refused while one is pending, even a
            // different kind: we serialize all remote ops.
            assert!(
                !panel
                    .pending
                    .start_remote_operation(RemoteOperationKind::Push)
            );

            // Clearing the pending operation re-opens the gate.
            panel.pending.clear_remote_operation();
            assert!(panel.pending.remote_operation().is_none());
            assert!(
                panel
                    .pending
                    .start_remote_operation(RemoteOperationKind::Pull)
            );
        });
    }

    #[gpui::test]
    async fn test_suggest_commit_message(cx: &mut TestAppContext) {
        init_test(cx);

        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            path!("/project"),
            json!({
                ".git": {},
                "tracked": "tracked\n",
                "untracked": "\n",
            }),
        )
        .await;

        fs.set_head_and_index_for_repo(
            path!("/project/.git").as_ref(),
            &[("tracked", "old tracked\n".into())],
        );

        let project = Project::test(fs.clone(), [Path::new(path!("/project"))], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        let panel = workspace.update_in(cx, GitPanel::new);

        let handle =
            cx.update_window_entity(&panel, |panel, _, _| panel.changes.take_update_task());
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        handle.await;

        let entries = panel.read_with(cx, |panel, _| panel.changes.entries().to_vec());

        // GitPanel
        // - Tracked:
        // - [] tracked
        // - Untracked
        // - [] untracked
        //
        // The commit message should now read:
        // "Update tracked"
        let message = panel.update(cx, |panel, cx| {
            CommitTextSuggester.suggest_commit_message(panel, cx)
        });
        assert_eq!(message, Some("Update tracked".to_string()));

        let first_status_entry = entries[0].clone();
        panel.update(cx, |panel, cx| {
            StagingActions.toggle_staged_for_entry(
                panel,
                panel.active_repository.clone().unwrap(),
                &first_status_entry,
                cx,
            );
        });

        cx.read(|cx| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .as_local()
                .unwrap()
                .scan_complete()
        })
        .await;

        cx.executor().run_until_parked();

        let handle =
            cx.update_window_entity(&panel, |panel, _, _| panel.changes.take_update_task());
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        handle.await;

        // GitPanel
        // - Tracked:
        // - [x] tracked
        // - Untracked
        // - [] untracked
        //
        // The commit message should still read:
        // "Update tracked"
        let message = panel.update(cx, |panel, cx| {
            CommitTextSuggester.suggest_commit_message(panel, cx)
        });
        assert_eq!(message, Some("Update tracked".to_string()));

        let second_status_entry = entries[1].clone();
        panel.update(cx, |panel, cx| {
            StagingActions.toggle_staged_for_entry(
                panel,
                panel.active_repository.clone().unwrap(),
                &second_status_entry,
                cx,
            );
        });

        cx.read(|cx| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .as_local()
                .unwrap()
                .scan_complete()
        })
        .await;

        cx.executor().run_until_parked();

        let handle =
            cx.update_window_entity(&panel, |panel, _, _| panel.changes.take_update_task());
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        handle.await;

        // GitPanel
        // - Tracked:
        // - [x] tracked
        // - Untracked
        // - [x] untracked
        //
        // The commit message should now read:
        // "Enter commit message"
        // (which means we should see None returned).
        let message = panel.update(cx, |panel, cx| {
            CommitTextSuggester.suggest_commit_message(panel, cx)
        });
        assert!(message.is_none());

        panel.update(cx, |panel, cx| {
            StagingActions.toggle_staged_for_entry(
                panel,
                panel.active_repository.clone().unwrap(),
                &first_status_entry,
                cx,
            );
        });

        cx.read(|cx| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .as_local()
                .unwrap()
                .scan_complete()
        })
        .await;

        cx.executor().run_until_parked();

        let handle =
            cx.update_window_entity(&panel, |panel, _, _| panel.changes.take_update_task());
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        handle.await;

        // GitPanel
        // - Tracked:
        // - [] tracked
        // - Untracked
        // - [x] untracked
        //
        // The commit message should now read:
        // "Update untracked"
        let message = panel.update(cx, |panel, cx| {
            CommitTextSuggester.suggest_commit_message(panel, cx)
        });
        assert_eq!(message, Some("Create untracked".to_string()));

        panel.update(cx, |panel, cx| {
            StagingActions.toggle_staged_for_entry(
                panel,
                panel.active_repository.clone().unwrap(),
                &second_status_entry,
                cx,
            );
        });

        cx.read(|cx| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .as_local()
                .unwrap()
                .scan_complete()
        })
        .await;

        cx.executor().run_until_parked();

        let handle =
            cx.update_window_entity(&panel, |panel, _, _| panel.changes.take_update_task());
        cx.executor().advance_clock(2 * UPDATE_DEBOUNCE);
        handle.await;

        // GitPanel
        // - Tracked:
        // - [] tracked
        // - Untracked
        // - [] untracked
        //
        // The commit message should now read:
        // "Update tracked"
        let message = panel.update(cx, |panel, cx| {
            CommitTextSuggester.suggest_commit_message(panel, cx)
        });
        assert_eq!(message, Some("Update tracked".to_string()));
    }

    #[test]
    fn test_git_output_handler_strips_ansi_codes() {
        let cases = [
            ("plain\ndone\r\nnext", "plain\ndone\nnext"),
            ("\x1b[31mhello\x1b[0m", "hello"),
            ("\x1b[1;32mfoo\x1b[0m bar", "foo bar"),
            ("progress 10%\rprogress 100%\n", "progress 100%\n"),
        ];

        for (input, expected) in cases {
            assert_eq!(terminal::strip_ansi_text(input.as_bytes()), expected);
        }
    }

    #[test]
    fn test_commit_title_exceeds_limit() {
        // ASCII only
        let within_ascii = "abcde";
        let exceeds_ascii = "abcdef";
        assert!(!commit_title_exceeds_limit(within_ascii, 5));
        assert!(commit_title_exceeds_limit(exceeds_ascii, 5));

        // Multi-byte characters are counted as grapheme clusters
        let within_japanese = "あいうえお"; // 5 chars, 15 bytes
        let exceeds_japanese = "あいうえおか"; // 6 chars, 18 bytes
        assert!(!commit_title_exceeds_limit(within_japanese, 5));
        assert!(commit_title_exceeds_limit(exceeds_japanese, 5));

        // Mixed ASCII + multi-byte
        let within_mixed = "abcあ";
        let exceeds_mixed = "abcああ";
        assert!(!commit_title_exceeds_limit(within_mixed, 4));
        assert!(commit_title_exceeds_limit(exceeds_mixed, 4));

        // Emoji counts as one character each
        let within_emoji = "🚀";
        let exceeds_emoji = "🚀🚀";
        assert!(!commit_title_exceeds_limit(within_emoji, 1));
        assert!(commit_title_exceeds_limit(exceeds_emoji, 1));

        // A max_length of 0 disables the limit check
        assert!(!commit_title_exceeds_limit(
            "anything goes when disabled",
            0
        ));
        assert!(!commit_title_exceeds_limit("", 0));

        // Empty title never exceeds a positive limit
        assert!(!commit_title_exceeds_limit("", 72));
    }

    #[gpui::test]
    async fn test_commit_editor_context_menu_clipboard_actions(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        let project = Project::test(fs, [], cx).await;

        let window_handle = cx.add_window(|window, cx| {
            let buffer = cx.new(|cx| Buffer::local("commit message", cx));
            commit_message_editor(buffer, project.clone(), window, cx)
        });
        let editor = window_handle.root(cx).expect("commit editor should exist");
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        editor.update_in(cx, |editor, window, cx| {
            editor.focus_handle(cx).focus(window, cx);
            editor.select_all(&Default::default(), window, cx);
        });
        cx.run_until_parked();

        let position = editor.read_with(cx, |editor, _| {
            editor
                .last_bounds()
                .expect("editor should be rendered")
                .origin
                + gpui::point(px(10.), px(10.))
        });
        let open_menu = |cx: &mut VisualTestContext| {
            cx.simulate_mouse_down(position, gpui::MouseButton::Right, Modifiers::none());
            // MouseContextMenu waits two frames before focusing its deferred element.
            for _ in 0..2 {
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                });
            }
            editor.update_in(cx, |editor, window, cx| {
                assert!(editor.has_mouse_context_menu());
                assert!(editor.mouse_menu_is_focused(window, cx));
            });
        };
        open_menu(cx);
        editor.update_in(cx, |editor, window, cx| {
            assert!(
                editor.mouse_menu_is_focused(window, cx),
                "menu should have focus"
            );
            assert!(
                editor.has_non_empty_selection(&editor.display_snapshot(cx)),
                "selection should remain"
            );
        });
        cx.dispatch_action(menu::SelectFirst);
        cx.dispatch_action(menu::SelectNext);
        cx.dispatch_action(menu::Confirm);
        assert!(
            editor.read_with(cx, |editor, _| !editor.has_mouse_context_menu()),
            "menu should close after Copy"
        );
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("commit message".to_string())
        );

        cx.write_to_clipboard(gpui::ClipboardItem::new_string("replacement".to_string()));
        open_menu(cx);
        cx.dispatch_action(menu::SelectLast);
        cx.dispatch_action(menu::Confirm);
        assert_eq!(
            editor.read_with(cx, |editor, cx| editor.text(cx)),
            "replacement"
        );

        cx.write_to_clipboard(gpui::ClipboardItem::new_string(" suffix".to_string()));
        open_menu(cx);
        cx.dispatch_action(menu::SelectFirst);
        cx.dispatch_action(menu::Confirm);
        assert_eq!(
            editor.read_with(cx, |editor, cx| editor.text(cx)),
            "replacement suffix",
            "with no selection, menu navigation should skip disabled Cut and Copy and select Paste"
        );
        editor.update_in(cx, |editor, window, cx| {
            editor.select_all(&Default::default(), window, cx);
        });
        open_menu(cx);
        cx.dispatch_action(menu::SelectFirst);
        cx.dispatch_action(menu::Confirm);
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("replacement suffix".to_string())
        );
        assert_eq!(editor.read_with(cx, |editor, cx| editor.text(cx)), "");
        assert!(editor.read_with(cx, |editor, _| !editor.has_mouse_context_menu()));
        editor.update_in(cx, |editor, window, _| {
            assert!(editor.is_focused(window));
        });
    }

    #[gpui::test]
    async fn test_default_size_follows_dock_axis(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = FakeFs::new(cx.background_executor.clone());
        let project = Project::test(fs, [], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window_handle.into(), cx);
        let panel = workspace.update_in(cx, GitPanel::new);

        for (position, expected_size) in [
            (DockPosition::Bottom, px(304.)),
            (DockPosition::Left, px(360.)),
            (DockPosition::Right, px(360.)),
        ] {
            cx.update(|_window, cx| {
                SettingsStore::update_global(cx, |store, cx| {
                    store.update_user_settings(cx, |settings| {
                        settings.git_panel.get_or_insert_default().dock = Some(position.into());
                    });
                });
            });
            panel.update_in(cx, |panel, window, cx| {
                assert!(panel.position_is_valid(position));
                assert_eq!(panel.position(window, cx), position);
                assert_eq!(panel.default_size(window, cx), expected_size);
            });
        }
    }
}
