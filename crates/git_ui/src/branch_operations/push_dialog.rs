use std::time::Duration;

use db::kvp::KeyValueStore;
use editor::{Editor, EditorEvent};
use git::repository::{CommitSummary, PushOptions, Remote, RemoteCommandOutput, Upstream};
use gpui::{
    AnyElement, App, AsyncWindowContext, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, IntoElement, PromptLevel, Render, SharedString, Subscription, Window,
};
use menu::{Cancel, Confirm};
use ui::{
    Checkbox, DialogButton, DialogWidth, GatedSurface as _, Modal, ModalFooter, ModalHeader,
    ReadyGate, Section, Tooltip, prelude::*,
};
use util::ResultExt as _;
use workspace::ModalView;

use super::delete_dialogs::render_commit_list;
use super::integrate::{self, UpdateMethod, is_protected_branch_name, protected_branch_patterns};
use super::manage::{notify_failure, settle};
use super::push_result::{
    PushTarget, push_failed_notice, push_succeeded_notice, rejection_needs_update,
    upstream_ahead_count,
};
use super::{BranchContext, OperationProgress, PUSH_PROGRESS_TITLE};
use crate::branch_refs::RefTarget;

const REFRESH_DEBOUNCE: Duration = Duration::from_millis(150);
const PUSH_COMMIT_LIMIT: usize = 100;
const FORCE_PUSH_TITLE: &str = "Force Push";
const DONT_WARN_LABEL: &str = "Don't warn about this target";
const SILENT_FORCE_PUSH_KEY_PREFIX: &str = "git_silent_force_push";
const PUSH_REJECTED_TITLE: &str = "Push Rejected";
const PUSH_REJECTED_MERGE: &str = "Merge";
const PUSH_REJECTED_REBASE: &str = "Rebase";
const PUSH_REJECTED_CANCEL: &str = "Cancel";

pub fn force_push_prohibited_message(target: &str) -> String {
    format!("Force push to {target} is prohibited")
}

pub fn force_push_confirmation_message(target: &str) -> String {
    format!(
        "You're going to force push to '{target}'. It may overwrite commits at the remote. Are you sure you want to proceed?"
    )
}

fn silent_force_push_key(repository: &std::path::Path, target: &str) -> String {
    format!(
        "{SILENT_FORCE_PUSH_KEY_PREFIX}:{}:{target}",
        repository.display()
    )
}

fn is_silent_force_push_allowed(repository: &std::path::Path, target: &str, cx: &App) -> bool {
    KeyValueStore::global(cx)
        .read_kvp(&silent_force_push_key(repository, target))
        .log_err()
        .flatten()
        .is_some()
}

fn save_silent_force_push_target(repository: &std::path::Path, target: &str, cx: &App) {
    let key = silent_force_push_key(repository, target);
    let store = KeyValueStore::global(cx);
    db::write_and_log(cx, move || async move {
        store.write_kvp(key, "true".to_string()).await
    });
}

pub fn needs_upstream(upstream: Option<&Upstream>) -> bool {
    match upstream {
        None => true,
        Some(upstream) => upstream.tracking.is_gone(),
    }
}

pub fn push_options(upstream: Option<&Upstream>, force: bool) -> Option<PushOptions> {
    if force {
        return Some(PushOptions::Force);
    }
    needs_upstream(upstream).then_some(PushOptions::SetUpstream)
}

pub(crate) fn push_target_branch(
    branch: &str,
    upstream: Option<&Upstream>,
    protected_branches: &[String],
) -> String {
    upstream
        .and_then(|upstream| upstream.branch_name())
        .filter(|upstream_branch| {
            *upstream_branch == branch
                || !is_protected_branch_name(upstream_branch, protected_branches)
        })
        .unwrap_or(branch)
        .to_string()
}

pub fn choose_default_remote(preferred: &[String], all: &[String]) -> Option<String> {
    if let [only] = preferred {
        return Some(only.clone());
    }
    all.iter()
        .find(|remote| remote.as_str() == "origin")
        .or_else(|| all.first())
        .cloned()
}

pub fn direct_outgoing_base(
    remote: &str,
    remote_branch: &str,
    remote_branches: &[String],
) -> Option<String> {
    let candidate = format!("{remote}/{remote_branch}");
    remote_branches.contains(&candidate).then_some(candidate)
}

pub fn default_outgoing_base(
    remote: &str,
    default_branch: Option<&str>,
    remote_branches: &[String],
) -> Option<String> {
    let default_branch = default_branch?;
    let belongs_to_remote = default_branch
        .strip_prefix(remote)
        .is_some_and(|rest| rest.starts_with('/'));
    (belongs_to_remote
        && remote_branches
            .iter()
            .any(|branch| branch == default_branch))
    .then(|| default_branch.to_string())
}

pub fn commits_to_push_label(count: usize, truncated: bool) -> String {
    let plus = if truncated { "+" } else { "" };
    match count {
        1 => "1 commit to push".to_string(),
        _ => format!("{count}{plus} commits to push"),
    }
}

/// `remote/branch`, the target a force push names, once both are known.
fn force_push_target_for(remote: Option<&str>, remote_branch: &str) -> Option<String> {
    let remote = remote?;
    (!remote_branch.is_empty()).then(|| format!("{remote}/{remote_branch}"))
}

/// The outgoing commits read with one more than the limit, so a longer list is known to be cut.
fn loaded_outgoing_commits(
    mut commits: Vec<CommitSummary>,
    relative_to_target: bool,
) -> OutgoingCommits {
    let truncated = commits.len() > PUSH_COMMIT_LIMIT;
    commits.truncate(PUSH_COMMIT_LIMIT);
    OutgoingCommits::Loaded {
        commits,
        truncated,
        relative_to_target,
    }
}

pub(crate) struct PushRequest {
    pub(crate) target: PushTarget,
    pub(crate) options: Option<PushOptions>,
    pub(crate) pushed_commits: Option<usize>,
    pub(crate) upstream_to_set: Option<String>,
}

/// What became of a push the remote rejected because the target has commits the pushed branch
/// lacks.
pub(super) enum RejectedPushOutcome {
    /// The update finished, so the push can be repeated.
    PushAgain,
    /// The update finished after its conflicts were resolved, so the user has to check the result
    /// before pushing it.
    ConflictsResolved,
    /// The update ran and reported its own result, or stopped at something left to resolve.
    Updated,
    /// Nothing was updated: the dialog was cancelled, or it does not apply to this push.
    NotUpdated,
}

/// Runs `git push --progress` with the push indicator and reports the result in IntelliJ's push
/// balloon.
pub(crate) async fn push_and_report(
    context: BranchContext,
    mut request: PushRequest,
    cx: &mut AsyncWindowContext,
) {
    let mut offer_update = true;
    loop {
        let Some(result) = run_push(&context, &request, cx).await else {
            return;
        };
        let error = match result {
            Ok(output) => {
                let upstream_error = match request.upstream_to_set.take() {
                    Some(upstream) => {
                        let set_upstream = context.repository.update(cx, |repository, _| {
                            repository
                                .set_upstream(request.target.branch.to_string(), Some(upstream))
                        });
                        settle(set_upstream).await.err()
                    }
                    None => None,
                };
                let notice =
                    push_succeeded_notice(&request.target, request.pushed_commits, &output);
                cx.update(|_, cx| {
                    context.notify(notice, cx);
                    if let Some(error) = upstream_error {
                        notify_failure(&context, "Could not set upstream", error, cx);
                    }
                })
                .log_err();
                return;
            }
            Err(error) => error,
        };
        if !after_failed_push(&context, &mut request, error, offer_update, cx).await {
            return;
        }
        offer_update = false;
    }
}

/// Reports a failed push and returns whether to push again. A push of the current branch to its
/// tracked branch that the remote rejects for commits it lacks gets IntelliJ's "Push Rejected"
/// dialog first, which merges or rebases them in so the push can be repeated.
pub(crate) async fn after_failed_push(
    context: &BranchContext,
    request: &mut PushRequest,
    error: anyhow::Error,
    offer_update: bool,
    cx: &mut AsyncWindowContext,
) -> bool {
    if offer_update && rejection_needs_update(&error) {
        match update_after_rejection(context, &request.target, cx).await {
            RejectedPushOutcome::PushAgain => {
                request.pushed_commits = cx
                    .update(|_, cx| {
                        context
                            .current_branch(cx)
                            .and_then(|branch| upstream_ahead_count(&branch, &request.target))
                    })
                    .log_err()
                    .flatten();
                return true;
            }
            RejectedPushOutcome::Updated => return false,
            RejectedPushOutcome::ConflictsResolved | RejectedPushOutcome::NotUpdated => {}
        }
    }
    cx.update(|_, cx| {
        if let Some(notice) = push_failed_notice(&request.target, &error, context.workspace.clone())
        {
            context.notify(notice, cx);
        }
    })
    .log_err();
    false
}

async fn run_push(
    context: &BranchContext,
    request: &PushRequest,
    cx: &mut AsyncWindowContext,
) -> Option<anyhow::Result<RemoteCommandOutput>> {
    let target = &request.target;
    let (askpass, progress, progress_sender) = cx
        .update(|window, cx| {
            let askpass =
                context.askpass_delegate(format!("git push {}", target.remote), window, cx);
            let (progress, progress_sender) =
                OperationProgress::start_reporting(&context.workspace, PUSH_PROGRESS_TITLE, cx);
            (askpass, progress, progress_sender)
        })
        .log_err()?;
    let receiver = context.repository.update(cx, |repository, cx| {
        repository.push(
            target.branch.clone(),
            target.remote_branch.clone(),
            target.remote.clone(),
            request.options,
            askpass,
            Some(progress_sender),
            cx,
        )
    });
    let result = settle(receiver).await;
    drop(progress);
    Some(result)
}

/// IntelliJ's `GitRejectedPushUpdateDialog`, offered only when the pushed branch is the current
/// branch and the target is its tracked branch, as the update merges that branch in.
async fn update_after_rejection(
    context: &BranchContext,
    target: &PushTarget,
    cx: &mut AsyncWindowContext,
) -> RejectedPushOutcome {
    let pushes_tracked_branch = cx
        .update(|_, cx| {
            context.current_branch(cx).is_some_and(|branch| {
                *branch.name() == *target.branch
                    && branch.upstream.as_ref().is_some_and(|upstream| {
                        upstream.remote_name() == Some(&*target.remote)
                            && upstream.branch_name() == Some(&*target.remote_branch)
                    })
            })
        })
        .unwrap_or(false);
    if !pushes_tracked_branch {
        return RejectedPushOutcome::NotUpdated;
    }
    let saved_method = cx
        .update(|_, cx| integrate::saved_update_method(cx))
        .unwrap_or_default();
    let answers = push_rejected_answers(saved_method);
    let message = push_rejected_message(&target.branch);
    let answer = cx.prompt(
        PromptLevel::Warning,
        PUSH_REJECTED_TITLE,
        Some(&message),
        &answers,
    );
    let rebase = match answer.await.ok().and_then(|index| answers.get(index)) {
        Some(&PUSH_REJECTED_REBASE) => true,
        Some(&PUSH_REJECTED_MERGE) => false,
        _ => return RejectedPushOutcome::NotUpdated,
    };
    match integrate::update_after_rejected_push(context, rebase, cx).await {
        Ok(outcome) => outcome,
        Err(error) => {
            cx.update(|_, cx| notify_failure(context, "Update failed", error, cx))
                .log_err();
            RejectedPushOutcome::Updated
        }
    }
}

/// IntelliJ makes the update method saved in the Update dialog the default button.
fn push_rejected_answers(saved_method: UpdateMethod) -> [&'static str; 3] {
    match saved_method {
        UpdateMethod::Rebase => [
            PUSH_REJECTED_REBASE,
            PUSH_REJECTED_MERGE,
            PUSH_REJECTED_CANCEL,
        ],
        UpdateMethod::Merge | UpdateMethod::BranchDefault => [
            PUSH_REJECTED_MERGE,
            PUSH_REJECTED_REBASE,
            PUSH_REJECTED_CANCEL,
        ],
    }
}

/// IntelliJ's `push.rejected.only.one.git.repo` followed by `push.rejected.merge.needed`.
fn push_rejected_message(branch: &str) -> String {
    format!(
        "Push of the current branch \"{branch}\" was rejected. Remote changes need to be merged before pushing."
    )
}

enum OutgoingCommits {
    Loading,
    NoRemote,
    UnknownBase,
    Loaded {
        commits: Vec<CommitSummary>,
        truncated: bool,
        relative_to_target: bool,
    },
    Failed(SharedString),
}

impl OutgoingCommits {
    fn pushed_commit_count(&self) -> Option<usize> {
        match self {
            OutgoingCommits::Loaded {
                commits,
                truncated: false,
                relative_to_target: true,
            } => Some(commits.len()),
            _ => None,
        }
    }
}

pub struct PushDialog {
    context: BranchContext,
    branch: SharedString,
    upstream: Option<Upstream>,
    remotes: Vec<SharedString>,
    remote: Option<SharedString>,
    remote_branch_editor: Entity<Editor>,
    outgoing: OutgoingCommits,
    refresh_generation: usize,
    force_confirmation: Option<ForcePushConfirmation>,
    confirmation_focus_handle: FocusHandle,
    /// The outgoing commits load after the dialog opens and change its height.
    gate: ReadyGate,
    _editor_subscription: Subscription,
}

struct ForcePushConfirmation {
    target: SharedString,
    dont_warn: bool,
}

impl PushDialog {
    pub fn new(
        context: BranchContext,
        branch: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let upstream = context
            .find_branch(&RefTarget::local(branch.clone()), cx)
            .and_then(|found| found.upstream);
        let initial_remote = upstream
            .as_ref()
            .and_then(|upstream| upstream.remote_name())
            .map(|remote| SharedString::from(remote.to_string()));
        let initial_remote_branch =
            push_target_branch(&branch, upstream.as_ref(), &protected_branch_patterns(cx));

        let remote_branch_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_text(initial_remote_branch, window, cx);
            editor
        });
        let editor_subscription = cx.subscribe_in(
            &remote_branch_editor,
            window,
            |this, _editor, event: &EditorEvent, _window, cx| {
                if matches!(event, EditorEvent::BufferEdited) {
                    this.refresh_outgoing(REFRESH_DEBOUNCE, cx);
                }
            },
        );

        let repository = context.repository.clone();
        let branch_name = branch.to_string();
        cx.spawn(async move |this, cx| {
            let all =
                settle(repository.update(cx, |repository, _| repository.get_remotes(None, false)))
                    .await
                    .log_err()
                    .unwrap_or_default();
            let preferred = settle(repository.update(cx, |repository, _| {
                repository.get_remotes(Some(branch_name), true)
            }))
            .await
            .log_err()
            .unwrap_or_default();
            this.update(cx, |this, cx| this.set_remotes(all, preferred, cx))
                .log_err();
        })
        .detach();

        Self {
            context,
            branch,
            upstream,
            remotes: Vec::new(),
            remote: initial_remote,
            remote_branch_editor,
            outgoing: OutgoingCommits::Loading,
            refresh_generation: 0,
            force_confirmation: None,
            confirmation_focus_handle: cx.focus_handle(),
            gate: ReadyGate::new(cx),
            _editor_subscription: editor_subscription,
        }
    }

    fn set_remotes(&mut self, all: Vec<Remote>, preferred: Vec<Remote>, cx: &mut Context<Self>) {
        let all_names: Vec<String> = all.iter().map(|remote| remote.name.to_string()).collect();
        let preferred_names: Vec<String> = preferred
            .iter()
            .map(|remote| remote.name.to_string())
            .collect();
        self.remotes = all.into_iter().map(|remote| remote.name).collect();
        if self.remote.is_none() {
            self.remote =
                choose_default_remote(&preferred_names, &all_names).map(SharedString::from);
        }
        self.refresh_outgoing(Duration::ZERO, cx);
    }

    fn remote_branch(&self, cx: &App) -> String {
        self.remote_branch_editor
            .read(cx)
            .text(cx)
            .trim()
            .to_string()
    }

    fn select_remote(&mut self, remote: SharedString, cx: &mut Context<Self>) {
        self.remote = Some(remote);
        self.refresh_outgoing(Duration::ZERO, cx);
    }

    /// Reloads the outgoing commits after `debounce`, which a dialog that has just opened has no
    /// use for: its commits are what it is waiting to show.
    fn refresh_outgoing(&mut self, debounce: Duration, cx: &mut Context<Self>) {
        self.refresh_generation += 1;
        let generation = self.refresh_generation;
        let Some(remote) = self.remote.clone() else {
            self.outgoing = OutgoingCommits::NoRemote;
            cx.notify();
            return;
        };
        self.outgoing = OutgoingCommits::Loading;
        cx.notify();

        let remote = remote.to_string();
        let remote_branch = self.remote_branch(cx);
        let branch = RefTarget::local(self.branch.clone()).full_ref_name();
        let repository = self.context.repository.clone();
        let remote_branches: Vec<String> = self
            .context
            .snapshot(cx)
            .branch_list
            .iter()
            .filter(|candidate| candidate.is_remote())
            .map(|candidate| candidate.name().to_string())
            .collect();

        cx.spawn(async move |this, cx| {
            if !debounce.is_zero() {
                cx.background_executor().timer(debounce).await;
            }
            let is_current = this
                .update(cx, |this, _| this.refresh_generation == generation)
                .unwrap_or(false);
            if !is_current {
                return;
            }

            let direct_base = direct_outgoing_base(&remote, &remote_branch, &remote_branches);
            let relative_to_target = direct_base.is_some();
            let base = match direct_base {
                Some(base) => Some(base),
                None => {
                    let default_branch = settle(
                        repository.update(cx, |repository, _| repository.default_branch(true)),
                    )
                    .await
                    .log_err()
                    .flatten();
                    default_outgoing_base(&remote, default_branch.as_deref(), &remote_branches)
                }
            };

            let outgoing = match base {
                None => OutgoingCommits::UnknownBase,
                Some(base) => {
                    let commits = repository.update(cx, |repository, _| {
                        repository.commits_between(base, branch, PUSH_COMMIT_LIMIT + 1)
                    });
                    match settle(commits).await {
                        Ok(commits) => loaded_outgoing_commits(commits, relative_to_target),
                        Err(error) => OutgoingCommits::Failed(format!("{error:#}").into()),
                    }
                }
            };

            this.update(cx, |this, cx| {
                if this.refresh_generation == generation {
                    this.outgoing = outgoing;
                    cx.notify();
                }
            })
            .log_err();
        })
        .detach();
    }

    fn can_push(&self, cx: &App) -> bool {
        self.remote.is_some() && !self.remote_branch(cx).is_empty()
    }

    fn force_push_target(&self, cx: &App) -> Option<String> {
        force_push_target_for(self.remote.as_deref(), &self.remote_branch(cx))
    }

    /// IntelliJ's `ForcePushAction` refuses targets on protected branches.
    fn force_push_prohibited(&self, cx: &App) -> bool {
        is_protected_branch_name(&self.remote_branch(cx), &protected_branch_patterns(cx))
    }

    pub(crate) fn request_force_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_push(cx) || self.force_push_prohibited(cx) {
            return;
        }
        let Some(target) = self.force_push_target(cx) else {
            return;
        };
        let repository_path = self
            .context
            .repository
            .read(cx)
            .work_directory_abs_path
            .clone();
        if is_silent_force_push_allowed(&repository_path, &target, cx) {
            self.push(true, window, cx);
            return;
        }
        self.force_confirmation = Some(ForcePushConfirmation {
            target: target.into(),
            dont_warn: false,
        });
        // The confirmation replaces the branch editor, which held the focus, so Enter and
        // Escape need a focused element inside the confirmation to reach this dialog.
        window.focus(&self.confirmation_focus_handle, cx);
        cx.notify();
    }

    fn confirm_force_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirmation) = self.force_confirmation.take() else {
            return;
        };
        if confirmation.dont_warn {
            let repository_path = self
                .context
                .repository
                .read(cx)
                .work_directory_abs_path
                .clone();
            save_silent_force_push_target(&repository_path, &confirmation.target, cx);
        }
        self.push(true, window, cx);
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.force_confirmation.take().is_some() {
            window.focus(&self.remote_branch_editor.focus_handle(cx), cx);
            cx.notify();
            return;
        }
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.force_confirmation.is_some() {
            self.confirm_force_push(window, cx);
        } else {
            self.push(false, window, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn click_force_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_force_push(window, cx);
    }

    #[cfg(test)]
    pub(crate) fn force_push_confirmation(&self) -> Option<(SharedString, bool)> {
        self.force_confirmation
            .as_ref()
            .map(|confirmation| (confirmation.target.clone(), confirmation.dont_warn))
    }

    #[cfg(test)]
    pub(crate) fn set_dont_warn(&mut self, dont_warn: bool) {
        if let Some(confirmation) = self.force_confirmation.as_mut() {
            confirmation.dont_warn = dont_warn;
        }
    }

    #[cfg(test)]
    pub(crate) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(&Confirm, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn outgoing_subjects(&self) -> Option<Vec<String>> {
        match &self.outgoing {
            OutgoingCommits::Loaded { commits, .. } => Some(
                commits
                    .iter()
                    .map(|commit| commit.subject.to_string())
                    .collect(),
            ),
            OutgoingCommits::Loading
            | OutgoingCommits::NoRemote
            | OutgoingCommits::UnknownBase
            | OutgoingCommits::Failed(_) => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn is_force_push_prohibited(&self, cx: &App) -> bool {
        self.force_push_prohibited(cx)
    }

    fn push(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_push(cx) {
            return;
        }
        let Some(remote) = self.remote.clone() else {
            return;
        };
        let target = PushTarget {
            branch: self.branch.clone(),
            remote,
            remote_branch: SharedString::from(self.remote_branch(cx)),
        };
        let upstream_to_set = (force && needs_upstream(self.upstream.as_ref()))
            .then(|| format!("{}/{}", target.remote, target.remote_branch));
        let request = PushRequest {
            options: push_options(self.upstream.as_ref(), force),
            pushed_commits: self.outgoing.pushed_commit_count(),
            upstream_to_set,
            target,
        };
        let context = self.context.clone();

        window
            .spawn(cx, async move |cx| {
                push_and_report(context, request, cx).await
            })
            .detach();
        cx.emit(DismissEvent);
    }

    fn render_remote_selector(&self, cx: &Context<Self>) -> AnyElement {
        if self.remotes.is_empty() {
            let label = self
                .remote
                .clone()
                .unwrap_or_else(|| SharedString::from("no remote"));
            return Label::new(label).color(Color::Muted).into_any_element();
        }
        h_flex()
            .gap_1()
            .children(self.remotes.iter().enumerate().map(|(index, remote)| {
                let selected = self.remote.as_ref() == Some(remote);
                let remote = remote.clone();
                Button::new(("push-remote", index), remote.clone())
                    .style(ButtonStyle::Subtle)
                    .toggle_state(selected)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.select_remote(remote.clone(), cx);
                    }))
            }))
            .into_any_element()
    }

    fn render_outgoing(&self) -> AnyElement {
        match &self.outgoing {
            OutgoingCommits::Loading => Label::new("Loading commits\u{2026}")
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
            OutgoingCommits::NoRemote => {
                Label::new("No remote is configured for this repository. Add a remote to push.")
                    .size(LabelSize::Small)
                    .color(Color::Warning)
                    .into_any_element()
            }
            OutgoingCommits::UnknownBase => Label::new(format!(
                "There is no matching remote branch yet. All commits of {} will be pushed.",
                self.branch
            ))
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element(),
            OutgoingCommits::Failed(message) => Label::new(message.clone())
                .size(LabelSize::Small)
                .color(Color::Error)
                .into_any_element(),
            OutgoingCommits::Loaded {
                commits, truncated, ..
            } => v_flex()
                .gap_1()
                .child(
                    Label::new(commits_to_push_label(commits.len(), *truncated))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(render_commit_list(
                    "push-commits",
                    commits,
                    "There are no commits to push",
                ))
                .into_any_element(),
        }
    }
}

impl EventEmitter<DismissEvent> for PushDialog {}

impl ModalView for PushDialog {
    fn surface_ready(&self) -> bool {
        self.gate.is_revealed()
    }
}

impl Focusable for PushDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.force_confirmation.is_some() {
            return self.confirmation_focus_handle.clone();
        }
        self.remote_branch_editor.focus_handle(cx)
    }
}

impl PushDialog {
    fn render_force_confirmation(
        &self,
        confirmation: &ForcePushConfirmation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .key_context("PushDialog")
            .track_focus(&self.confirmation_focus_handle)
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("force-push-confirmation", None)
                    .header(
                        ModalHeader::new()
                            .icon(
                                Icon::new(IconName::Warning)
                                    .size(IconSize::Small)
                                    .color(Color::Warning),
                            )
                            .headline(FORCE_PUSH_TITLE)
                            .show_dismiss_button(true),
                    )
                    .section(
                        Section::new().child(Label::new(force_push_confirmation_message(
                            &confirmation.target,
                        ))),
                    )
                    .footer(
                        ModalFooter::new()
                            .start_slot(
                                Checkbox::new(
                                    "force-push-dont-warn",
                                    confirmation.dont_warn.into(),
                                )
                                .label(DONT_WARN_LABEL)
                                .on_click(cx.listener(
                                    |this, state: &ToggleState, _, cx| {
                                        if let Some(confirmation) = this.force_confirmation.as_mut()
                                        {
                                            confirmation.dont_warn = state.selected();
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .end_button(
                                DialogButton::new("force-push-cancel", "Cancel")
                                    .default_button(false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel(&Cancel, window, cx);
                                    })),
                            )
                            .end_button(
                                DialogButton::new("force-push-confirm", FORCE_PUSH_TITLE)
                                    .default_button(true)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm_force_push(window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for PushDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(confirmation) = self.force_confirmation.as_ref() {
            return self.render_force_confirmation(confirmation, window, cx);
        }
        self.gate
            .reveal_when(!matches!(self.outgoing, OutgoingCommits::Loading));
        let can_push = self.can_push(cx);
        let force_prohibited = can_push && self.force_push_prohibited(cx);
        let force_target = self.force_push_target(cx).unwrap_or_default();
        let remote_selector = self.render_remote_selector(cx);
        let outgoing = self.render_outgoing();
        let colors = cx.theme().colors();

        v_flex()
            .key_context("PushDialog")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Large, window, cx)
            .hidden_until(self.gate.is_revealed())
            .child(
                Modal::new("push-dialog", None)
                    .header(
                        ModalHeader::new()
                            .icon(
                                Icon::new(IconName::ArrowUp)
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .headline(format!("Push {}", self.branch))
                            .show_dismiss_button(true),
                    )
                    .section(
                        Section::new()
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Icon::new(IconName::GitBranch)
                                            .size(IconSize::Small)
                                            .color(Color::Muted),
                                    )
                                    .child(Label::new(self.branch.clone()))
                                    .child(
                                        Icon::new(IconName::ArrowRight)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                    .child(remote_selector)
                                    .child(Label::new("/").color(Color::Muted))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .px_2()
                                            .py_1()
                                            .rounded(ui::component_corner_radii(cx).input)
                                            .border_1()
                                            .border_color(colors.border)
                                            .bg(colors.editor_background)
                                            .child(self.remote_branch_editor.clone()),
                                    ),
                            )
                            .child(outgoing),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                DialogButton::new("push-cancel", "Cancel")
                                    .default_button(false)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(DismissEvent);
                                    })),
                            )
                            .end_button(
                                DialogButton::new("push-force", FORCE_PUSH_TITLE)
                                    .default_button(false)
                                    .disabled(!can_push || force_prohibited)
                                    .when(force_prohibited, |button| {
                                        button.tooltip(Tooltip::text(
                                            force_push_prohibited_message(&force_target),
                                        ))
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.request_force_push(window, cx);
                                    })),
                            )
                            .end_button(
                                DialogButton::new("push-confirm", "Push")
                                    .default_button(true)
                                    .disabled(!can_push)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.push(false, window, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git::repository::{UpstreamTracking, UpstreamTrackingStatus};

    fn upstream(tracking: UpstreamTracking) -> Upstream {
        Upstream {
            slashed_remote: None,
            ref_name: SharedString::from("refs/remotes/origin/main"),
            tracking,
        }
    }

    #[test]
    fn the_push_rejected_dialog_offers_the_saved_update_method_first() {
        assert_eq!(
            push_rejected_answers(UpdateMethod::Merge),
            ["Merge", "Rebase", "Cancel"]
        );
        assert_eq!(
            push_rejected_answers(UpdateMethod::Rebase),
            ["Rebase", "Merge", "Cancel"]
        );
        assert_eq!(
            push_rejected_answers(UpdateMethod::BranchDefault),
            ["Merge", "Rebase", "Cancel"]
        );
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn commits(count: usize) -> Vec<CommitSummary> {
        (0..count)
            .map(|index| CommitSummary {
                sha: SharedString::from(format!("{index:040}")),
                subject: SharedString::from("subject"),
                commit_timestamp: 0,
                author_name: SharedString::from("author"),
                has_parent: true,
            })
            .collect()
    }

    #[test]
    fn force_push_texts_follow_the_intellij_push_dialog() {
        assert_eq!(
            force_push_prohibited_message("origin/main"),
            "Force push to origin/main is prohibited"
        );
        assert_eq!(
            force_push_confirmation_message("origin/feature"),
            "You're going to force push to 'origin/feature'. It may overwrite commits at the remote. Are you sure you want to proceed?"
        );
    }

    #[test]
    fn force_always_wins_over_set_upstream() {
        assert_eq!(push_options(None, true), Some(PushOptions::Force));
    }

    #[test]
    fn branch_without_upstream_sets_one() {
        assert_eq!(push_options(None, false), Some(PushOptions::SetUpstream));
    }

    #[test]
    fn gone_upstream_is_replaced() {
        let gone = upstream(UpstreamTracking::Gone);
        assert_eq!(
            push_options(Some(&gone), false),
            Some(PushOptions::SetUpstream)
        );
    }

    #[test]
    fn tracked_upstream_is_kept() {
        let tracked = upstream(UpstreamTracking::Tracked(UpstreamTrackingStatus {
            ahead: 1,
            behind: 0,
        }));
        assert_eq!(push_options(Some(&tracked), false), None);
    }

    #[test]
    fn upstream_is_needed_when_missing_or_gone_only() {
        let tracked = upstream(UpstreamTracking::Tracked(UpstreamTrackingStatus {
            ahead: 0,
            behind: 0,
        }));
        assert!(needs_upstream(None));
        assert!(needs_upstream(Some(&upstream(UpstreamTracking::Gone))));
        assert!(!needs_upstream(Some(&tracked)));
    }

    #[test]
    fn single_preferred_remote_wins() {
        assert_eq!(
            choose_default_remote(&strings(&["fork"]), &strings(&["origin", "fork"])),
            Some("fork".to_string())
        );
    }

    #[test]
    fn origin_is_preferred_among_several_remotes() {
        assert_eq!(
            choose_default_remote(&strings(&["fork", "origin"]), &strings(&["fork", "origin"])),
            Some("origin".to_string())
        );
    }

    #[test]
    fn first_remote_is_used_when_there_is_no_origin() {
        assert_eq!(
            choose_default_remote(&strings(&["b", "a"]), &strings(&["b", "a"])),
            Some("b".to_string())
        );
    }

    #[test]
    fn no_remotes_means_no_default_remote() {
        assert_eq!(choose_default_remote(&[], &[]), None);
    }

    #[test]
    fn outgoing_base_prefers_the_same_named_remote_branch() {
        let branches = strings(&["origin/feature", "origin/main"]);
        assert_eq!(
            direct_outgoing_base("origin", "feature", &branches),
            Some("origin/feature".to_string())
        );
        assert_eq!(direct_outgoing_base("origin", "other", &branches), None);
        assert_eq!(direct_outgoing_base("fork", "feature", &branches), None);
    }

    #[test]
    fn default_outgoing_base_requires_a_branch_of_the_selected_remote() {
        let branches = strings(&["origin/main", "fork/main"]);
        assert_eq!(
            default_outgoing_base("origin", Some("origin/main"), &branches),
            Some("origin/main".to_string())
        );
        assert_eq!(
            default_outgoing_base("fork", Some("origin/main"), &branches),
            None
        );
        assert_eq!(default_outgoing_base("origin", None, &branches), None);
        assert_eq!(
            default_outgoing_base("origin", Some("origin/gone"), &branches),
            None
        );
    }

    #[test]
    fn default_outgoing_base_does_not_match_remotes_sharing_a_prefix() {
        let branches = strings(&["origin2/main"]);
        assert_eq!(
            default_outgoing_base("origin", Some("origin2/main"), &branches),
            None
        );
    }

    #[test]
    fn commit_label_pluralizes_and_marks_truncation() {
        assert_eq!(commits_to_push_label(1, false), "1 commit to push");
        assert_eq!(commits_to_push_label(0, false), "0 commits to push");
        assert_eq!(commits_to_push_label(3, false), "3 commits to push");
        assert_eq!(commits_to_push_label(100, true), "100+ commits to push");
    }

    #[test]
    fn pushed_commit_count_is_known_only_for_a_complete_list_against_the_target_branch() {
        let against_target = OutgoingCommits::Loaded {
            commits: commits(3),
            truncated: false,
            relative_to_target: true,
        };
        assert_eq!(against_target.pushed_commit_count(), Some(3));

        let truncated = OutgoingCommits::Loaded {
            commits: commits(PUSH_COMMIT_LIMIT),
            truncated: true,
            relative_to_target: true,
        };
        assert_eq!(truncated.pushed_commit_count(), None);

        let against_default_branch = OutgoingCommits::Loaded {
            commits: commits(2),
            truncated: false,
            relative_to_target: false,
        };
        assert_eq!(against_default_branch.pushed_commit_count(), None);

        for unknown in [
            OutgoingCommits::Loading,
            OutgoingCommits::NoRemote,
            OutgoingCommits::UnknownBase,
            OutgoingCommits::Failed(SharedString::from("fatal: bad revision")),
        ] {
            assert_eq!(unknown.pushed_commit_count(), None);
        }
    }

    #[test]
    fn force_push_texts_keep_unusual_targets_verbatim() {
        for target in ["origin/feature/ünï", "fork/ветка", "a/b/c/d", "origin/x'y"] {
            assert_eq!(
                force_push_prohibited_message(target),
                format!("Force push to {target} is prohibited")
            );
            assert!(force_push_confirmation_message(target).contains(&format!("'{target}'")));
        }
    }

    #[test]
    fn silent_force_push_is_remembered_per_repository_and_target() {
        let key = silent_force_push_key(std::path::Path::new("/work/app"), "origin/main");
        assert_eq!(key, "git_silent_force_push:/work/app:origin/main");
        assert_ne!(
            key,
            silent_force_push_key(std::path::Path::new("/work/app"), "origin/feature")
        );
        assert_ne!(
            key,
            silent_force_push_key(std::path::Path::new("/work/other"), "origin/main")
        );
        assert_eq!(
            silent_force_push_key(std::path::Path::new("/work/мой репо"), "origin/ветка"),
            "git_silent_force_push:/work/мой репо:origin/ветка"
        );
    }

    #[test]
    fn a_force_push_needs_a_remote_and_a_branch_name() {
        assert_eq!(
            force_push_target_for(Some("origin"), "main").as_deref(),
            Some("origin/main")
        );
        assert_eq!(
            force_push_target_for(Some("fork"), "feature/ünï").as_deref(),
            Some("fork/feature/ünï")
        );
        assert_eq!(force_push_target_for(Some("origin"), ""), None);
        assert_eq!(force_push_target_for(None, "main"), None);
        assert_eq!(force_push_target_for(None, ""), None);
    }

    #[test]
    fn several_preferred_remotes_fall_back_to_origin_then_the_first() {
        let all = strings(&["fork", "origin", "upstream"]);
        assert_eq!(
            choose_default_remote(&strings(&["fork", "upstream"]), &all),
            Some("origin".to_string())
        );
        assert_eq!(
            choose_default_remote(&[], &strings(&["origin2", "fork"])),
            Some("origin2".to_string()),
            "only a remote named exactly origin is preferred"
        );
        assert_eq!(
            choose_default_remote(&strings(&["gone"]), &all),
            Some("gone".to_string()),
            "a single preferred remote wins even when the list does not have it"
        );
        assert_eq!(
            choose_default_remote(&strings(&["оригин"]), &[]),
            Some("оригин".to_string())
        );
        assert_eq!(choose_default_remote(&strings(&["a", "b"]), &[]), None);
    }

    #[test]
    fn the_outgoing_base_matches_nested_and_unicode_branch_names_exactly() {
        let branches = strings(&["origin/feature/ünï", "origin/ветка", "origin/main"]);
        assert_eq!(
            direct_outgoing_base("origin", "feature/ünï", &branches).as_deref(),
            Some("origin/feature/ünï")
        );
        assert_eq!(
            direct_outgoing_base("origin", "ветка", &branches).as_deref(),
            Some("origin/ветка")
        );
        assert_eq!(direct_outgoing_base("origin", "feature", &branches), None);
        assert_eq!(direct_outgoing_base("origin", "Main", &branches), None);
        assert_eq!(direct_outgoing_base("origin", "", &branches), None);
        assert_eq!(direct_outgoing_base("origin", "main", &[]), None);
    }

    #[test]
    fn a_default_branch_outside_any_remote_is_no_outgoing_base() {
        let branches = strings(&["origin/main", "origin/release/2024"]);
        assert_eq!(
            default_outgoing_base("origin", Some("origin"), &branches),
            None
        );
        assert_eq!(
            default_outgoing_base("origin", Some("main"), &branches),
            None
        );
        assert_eq!(
            default_outgoing_base("", Some("origin/main"), &branches),
            None
        );
        assert_eq!(
            default_outgoing_base("origin", Some("origin/release/2024"), &branches).as_deref(),
            Some("origin/release/2024")
        );
        assert_eq!(
            default_outgoing_base("origin", Some("origin/gone"), &branches),
            None,
            "a default branch git no longer lists is no base"
        );
    }

    #[test]
    fn the_commit_label_counts_up_to_the_limit() {
        assert_eq!(
            commits_to_push_label(PUSH_COMMIT_LIMIT, true),
            "100+ commits to push"
        );
        assert_eq!(commits_to_push_label(2, false), "2 commits to push");
        assert_eq!(
            commits_to_push_label(usize::MAX, false),
            format!("{} commits to push", usize::MAX)
        );
    }

    #[test]
    fn outgoing_commits_past_the_limit_are_cut_and_marked() {
        for (count, kept, truncated) in [
            (0, 0, false),
            (1, 1, false),
            (PUSH_COMMIT_LIMIT, PUSH_COMMIT_LIMIT, false),
            (PUSH_COMMIT_LIMIT + 1, PUSH_COMMIT_LIMIT, true),
        ] {
            let OutgoingCommits::Loaded {
                commits: loaded,
                truncated: was_truncated,
                relative_to_target,
            } = loaded_outgoing_commits(commits(count), true)
            else {
                panic!("the commits are loaded");
            };
            assert_eq!(loaded.len(), kept, "{count}");
            assert_eq!(was_truncated, truncated, "{count}");
            assert!(relative_to_target);
        }
        assert_eq!(
            loaded_outgoing_commits(commits(3), true).pushed_commit_count(),
            Some(3)
        );
        assert_eq!(
            loaded_outgoing_commits(commits(3), false).pushed_commit_count(),
            None
        );
        assert_eq!(
            loaded_outgoing_commits(commits(PUSH_COMMIT_LIMIT + 1), true).pushed_commit_count(),
            None
        );
    }

    #[test]
    fn the_push_rejected_message_quotes_the_branch() {
        assert_eq!(
            push_rejected_message("feature/ünï"),
            "Push of the current branch \"feature/ünï\" was rejected. Remote changes need to be merged before pushing."
        );
        assert_eq!(
            push_rejected_answers(UpdateMethod::BranchDefault),
            ["Merge", "Rebase", "Cancel"]
        );
    }

    #[test]
    fn a_tracked_upstream_with_any_counts_is_kept() {
        for (ahead, behind) in [(0, 0), (5, 0), (0, 5), (u32::MAX, u32::MAX)] {
            let tracked = upstream(UpstreamTracking::Tracked(UpstreamTrackingStatus {
                ahead,
                behind,
            }));
            assert!(!needs_upstream(Some(&tracked)));
            assert_eq!(push_options(Some(&tracked), false), None);
            assert_eq!(push_options(Some(&tracked), true), Some(PushOptions::Force));
        }
        assert_eq!(
            push_options(Some(&upstream(UpstreamTracking::Gone)), true),
            Some(PushOptions::Force)
        );
    }
}
