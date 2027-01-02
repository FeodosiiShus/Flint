mod dialogs;
mod force;

use self::dialogs::{CompletionSender, checkout_and_rebase_remote, checkout_remote};
pub(crate) use self::dialogs::{checkout_revision_at, create_branch_from};

use std::cell::RefCell;
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use futures::future;
use git::Oid;
use git::repository::{Branch, GitFailure, GitFailureKind, RebaseAction, RebaseOutcome};
use gpui::{App, AsyncWindowContext, Entity, PromptButton, PromptLevel, Window};
use project::git_store::{Repository, RepositoryEvent};
use util::ResultExt as _;
use util::paths::PathExt as _;

use crate::branch_operations::integrate::{
    self, resolve_unmerged_files, unmerged_files_error_notice, update_branch,
};
use crate::branch_operations::new_branch_dialog::{
    self, NewBranchDialogOptions, NewBranchRequest, initial_branch_name,
};
use crate::branch_operations::ongoing::{
    RebaseReport, conflicts_remain, forget_stash_of_previous_operation, keep_stash_for_operation,
    rebase_conflict_notice, report_halted_rebase, skip_empty_commits,
};
use crate::branch_operations::ref_diff::display_ref_name;
use crate::branch_operations::smart_operation::{
    RestoreLabels, SmartOperation, forget_operation_stash, local_changes_not_restored_notice,
    restore_local_changes, stash_local_changes,
};
use crate::branch_operations::{
    BranchContext, BranchNotice, checking_out_from_progress_title,
    checking_out_new_branch_progress_title, checking_out_progress_title,
    creating_branch_progress_title, rebasing_progress_title,
};
use crate::branch_operations::{branch_workspace, checkout_revision_dialog};
use crate::branch_refs::{RefKind, RefTarget, remote_names};
use crate::merge_tool::conflict_resolution::{
    ConflictParams, RebaseCustomizerSpec, RebaseUpstream, ResolveMode, ResolverBehavior,
};

const HEAD_REFERENCE: &str = "HEAD";
const SHORT_HASH_LENGTH: usize = 8;
const BRANCH_SWITCH_TIMEOUT: Duration = Duration::from_secs(5);
const NEW_BRANCH_TITLE: &str = "Create New Branch";
const CREATE_LABEL: &str = "Create";
pub(super) const CHECKOUT_LABEL: &str = "Checkout";
const EMPTY_REPOSITORY_MESSAGE: &str =
    "Cannot create new branch in empty repository. Make initial commit first";
const CHECKOUT_AND_REBASE_FAILED: &str = "Checkout and Rebase failed";
const REBASE_FAILED: &str = "Rebase failed";
const LOCAL_CHANGES_NOT_RESTORED_TITLE: &str = "Local changes were not restored";
const WORKTREE_CONFLICT_TITLE: &str = "Worktree Conflict";
const CHECKOUT_ANYWAY_LABEL: &str = "Checkout Anyway";
const OPEN_EXISTING_WORKTREE_LABEL: &str = "Open Existing Worktree";
const CANCEL_LABEL: &str = "Cancel";

pub fn checkout(context: BranchContext, target: RefTarget, window: &mut Window, cx: &mut App) {
    match target.kind {
        RefKind::Local => {
            if is_current_branch(&context, &target.name, cx) {
                return;
            }
            spawn_step(context, StepRun::switch_branch(&target.name), window, cx);
        }
        RefKind::Remote => checkout_remote(context, target, window, cx),
        RefKind::Tag => {
            let reference = target.full_ref_name();
            spawn_step(context, StepRun::detach(&reference), window, cx);
        }
    }
}

pub fn checkout_and_rebase_onto_current(
    context: BranchContext,
    target: RefTarget,
    window: &mut Window,
    cx: &mut App,
) {
    match target.kind {
        RefKind::Local => {
            if is_current_branch(&context, &target.name, cx) {
                return;
            }
            let base = current_base_label(&context, cx);
            let run = StepRun::rebase(
                &target.name,
                HEAD_REFERENCE,
                &base,
                CHECKOUT_AND_REBASE_FAILED,
            );
            let saving = context.save_documents(cx);
            let progress = context.start_progress(run.progress_title(), cx);
            window
                .spawn(cx, async move |cx| {
                    saving.await;
                    if rebase_may_start(&context, &target.name, cx).await {
                        run_step_async(context, run, cx).await;
                    }
                    drop(progress);
                })
                .detach();
        }
        RefKind::Remote => checkout_and_rebase_remote(context, target, window, cx),
        RefKind::Tag => {}
    }
}

pub fn checkout_and_update(
    context: BranchContext,
    target: RefTarget,
    window: &mut Window,
    cx: &mut App,
) {
    if target.kind != RefKind::Local {
        checkout(context, target, window, cx);
        return;
    }
    let name = target.name.to_string();
    let already_current = is_current_branch(&context, &name, cx);
    let saving = context.save_documents(cx);
    let progress =
        (!already_current).then(|| context.start_progress(checking_out_progress_title(&name), cx));
    window
        .spawn(cx, async move |cx| {
            saving.await;
            if !already_current {
                let switched =
                    run_step_async(context.clone(), StepRun::switch_branch(&name), cx).await;
                drop(progress);
                if !switched {
                    return;
                }
                wait_for_current_branch(&context, &name, cx).await;
            }
            cx.update(|window, cx| {
                update_branch(context.clone(), RefTarget::local(name.clone()), window, cx)
            })
            .log_err();
        })
        .detach();
}

pub fn new_branch_from(
    context: BranchContext,
    start: RefTarget,
    window: &mut Window,
    cx: &mut App,
) {
    let remotes = remote_names(&context.repository.read(cx).branch_list);
    let options = NewBranchDialogOptions {
        title: format!("Create Branch from {}", start.name).into(),
        confirm_label: CREATE_LABEL.into(),
        initial_name: initial_branch_name(&start, &remotes),
        show_checkout_option: true,
    };
    let start_point = start.full_ref_name();
    let submit_context = context.clone();
    new_branch_dialog::open(
        &context,
        options,
        move |request, window, cx, completion| {
            let request = CreateBranchRequest::from_dialog(request, start_point.clone(), true);
            create_branch_from(
                submit_context.clone(),
                request,
                window,
                cx,
                Some(completion),
            );
        },
        window,
        cx,
    );
}

pub fn new_branch(context: BranchContext, window: &mut Window, cx: &mut App) {
    if is_fresh_repository(context.repository.read(cx)) {
        context.notify(BranchNotice::warning(EMPTY_REPOSITORY_MESSAGE), cx);
        return;
    }
    let options = NewBranchDialogOptions {
        title: NEW_BRANCH_TITLE.into(),
        confirm_label: CREATE_LABEL.into(),
        initial_name: context
            .current_branch_name(cx)
            .map(|name| name.to_string())
            .unwrap_or_default(),
        show_checkout_option: true,
    };
    let submit_context = context.clone();
    new_branch_dialog::open(
        &context,
        options,
        move |request, window, cx, completion| {
            let request =
                CreateBranchRequest::from_dialog(request, HEAD_REFERENCE.to_string(), true);
            create_branch_from(
                submit_context.clone(),
                request,
                window,
                cx,
                Some(completion),
            );
        },
        window,
        cx,
    );
}

pub fn checkout_tag_or_revision(context: BranchContext, window: &mut Window, cx: &mut App) {
    let submit_context = context.clone();
    checkout_revision_dialog::open(
        &context,
        move |revision, window, cx, completion| {
            spawn_step(
                submit_context.clone(),
                StepRun::detach(&revision).with_completion(Some(completion)),
                window,
                cx,
            );
        },
        window,
        cx,
    );
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CreateBranchRequest {
    pub(crate) name: String,
    pub(crate) start: String,
    pub(crate) checkout: bool,
    pub(crate) overwrite: bool,
    pub(crate) peel_start: bool,
}

impl CreateBranchRequest {
    pub(super) fn from_dialog(request: NewBranchRequest, start: String, peel_start: bool) -> Self {
        Self {
            name: request.name,
            start,
            checkout: request.checkout,
            overwrite: request.overwrite,
            peel_start,
        }
    }

    pub(crate) fn start_label(&self) -> &str {
        let name = display_ref_name(&self.start);
        let is_full_hash = name.len() >= 40 && name.bytes().all(|byte| byte.is_ascii_hexdigit());
        match name.get(..SHORT_HASH_LENGTH) {
            Some(short) if is_full_hash => short,
            _ => name,
        }
    }

    fn progress_title(&self) -> String {
        if !self.checkout {
            creating_branch_progress_title(&self.name)
        } else if self.start == HEAD_REFERENCE {
            checking_out_new_branch_progress_title(&self.name)
        } else {
            checking_out_from_progress_title(&self.name, self.start_label())
        }
    }

    /// IntelliJ checks out a remote branch through a checkout of the remote
    /// reference, so a failure is titled after the remote branch.
    fn checks_out_remote_branch(&self) -> bool {
        self.checkout && !self.peel_start && self.start != HEAD_REFERENCE
    }

    fn git_start_point(&self) -> String {
        if self.peel_start {
            format!("{}^0", self.start)
        } else {
            self.start.clone()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CheckoutStep {
    SwitchBranch {
        name: String,
        ignore_other_worktrees: bool,
    },
    Detach {
        revision: String,
    },
    CreateBranch {
        name: String,
        start_point: String,
        checkout: bool,
        overwrite: bool,
        ignore_other_worktrees: bool,
    },
    RebaseOnto {
        upstream: String,
        branch: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Completion {
    CheckedOut { label: String },
    CheckedOutNewBranch { name: String, start: String },
    BranchCreated { name: String },
    RebasedOnto { branch: String, base: String },
    Silent,
}

impl Completion {
    fn notice(&self) -> Option<BranchNotice> {
        match self {
            Completion::CheckedOut { label } => {
                Some(BranchNotice::success(format!("Checked out {label}")))
            }
            Completion::CheckedOutNewBranch { name, start } => Some(BranchNotice::success(
                format!("Checked out new branch {name} from {start}"),
            )),
            Completion::BranchCreated { name } => {
                Some(BranchNotice::success(format!("Branch {name} was created")))
            }
            Completion::RebasedOnto { branch, base } => Some(
                BranchNotice::success(format!("Checked out {branch} and rebased it on {base}"))
                    .title("Rebase successful"),
            ),
            Completion::Silent => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum StepOutcome {
    Completed,
    RebaseStopped,
    RebaseHalted { output: String },
}

#[derive(Clone)]
pub(super) struct StepRun {
    step: CheckoutStep,
    completion: Completion,
    failure_title: String,
    operation: SmartOperation,
    ref_name: String,
    result_completion: Option<Rc<RefCell<Option<CompletionSender>>>>,
}

impl StepRun {
    fn progress_title(&self) -> String {
        match &self.step {
            CheckoutStep::SwitchBranch { name, .. } => checking_out_progress_title(name),
            CheckoutStep::Detach { revision } => checking_out_progress_title(revision),
            CheckoutStep::CreateBranch { name, .. } => creating_branch_progress_title(name),
            CheckoutStep::RebaseOnto { branch, .. } => rebasing_progress_title(branch),
        }
    }

    fn switch_branch(name: &str) -> Self {
        Self {
            step: CheckoutStep::SwitchBranch {
                name: name.to_string(),
                ignore_other_worktrees: false,
            },
            completion: Completion::CheckedOut {
                label: name.to_string(),
            },
            failure_title: format!("Could not checkout {name}"),
            operation: SmartOperation::Checkout,
            ref_name: name.to_string(),
            result_completion: None,
        }
    }

    fn detach(revision: &str) -> Self {
        Self::detach_labelled(revision, revision)
    }

    fn detach_labelled(revision: &str, label: &str) -> Self {
        Self {
            step: CheckoutStep::Detach {
                revision: revision.to_string(),
            },
            completion: Completion::CheckedOut {
                label: label.to_string(),
            },
            failure_title: format!("Could not checkout {label}"),
            operation: SmartOperation::Checkout,
            ref_name: revision.to_string(),
            result_completion: None,
        }
    }

    fn create_branch(request: &CreateBranchRequest) -> Self {
        let completion = if request.checkout {
            Completion::CheckedOutNewBranch {
                name: request.name.clone(),
                start: request.start_label().to_string(),
            }
        } else {
            Completion::BranchCreated {
                name: request.name.clone(),
            }
        };
        Self {
            step: CheckoutStep::CreateBranch {
                name: request.name.clone(),
                start_point: request.git_start_point(),
                checkout: request.checkout,
                overwrite: request.overwrite,
                ignore_other_worktrees: false,
            },
            completion,
            failure_title: if request.checks_out_remote_branch() {
                format!("Could not checkout {}", request.start_label())
            } else {
                format!("Could not create new branch {}", request.name)
            },
            operation: SmartOperation::Checkout,
            ref_name: request.name.clone(),
            result_completion: None,
        }
    }

    fn ignoring_other_worktrees(&self) -> Self {
        let mut run = self.clone();
        if let CheckoutStep::SwitchBranch {
            ignore_other_worktrees,
            ..
        }
        | CheckoutStep::CreateBranch {
            ignore_other_worktrees,
            ..
        } = &mut run.step
        {
            *ignore_other_worktrees = true;
        }
        run
    }

    /// The name IntelliJ reports to `BranchChangeListener` once the step has
    /// moved HEAD, or `None` for steps that leave HEAD where it was.
    fn checked_out_reference(&self) -> Option<&str> {
        match &self.step {
            CheckoutStep::SwitchBranch { name, .. } => Some(name),
            CheckoutStep::Detach { revision } => Some(revision),
            CheckoutStep::CreateBranch {
                name,
                checkout: true,
                ..
            } => Some(name),
            // A rebase onto another branch checks that branch out.
            CheckoutStep::RebaseOnto { branch, .. } => Some(branch),
            CheckoutStep::CreateBranch { .. } => None,
        }
    }

    fn create_branch_before_rebase(name: &str, start: &str, overwrite: bool) -> Self {
        Self {
            step: CheckoutStep::CreateBranch {
                name: name.to_string(),
                start_point: start.to_string(),
                checkout: false,
                overwrite,
                ignore_other_worktrees: false,
            },
            completion: Completion::Silent,
            failure_title: CHECKOUT_AND_REBASE_FAILED.to_string(),
            operation: SmartOperation::Rebase,
            ref_name: name.to_string(),
            result_completion: None,
        }
    }

    fn rebase(branch: &str, upstream: &str, base_label: &str, failure_title: &str) -> Self {
        Self {
            step: CheckoutStep::RebaseOnto {
                upstream: upstream.to_string(),
                branch: branch.to_string(),
            },
            completion: Completion::RebasedOnto {
                branch: branch.to_string(),
                base: base_label.to_string(),
            },
            failure_title: failure_title.to_string(),
            operation: SmartOperation::Rebase,
            ref_name: branch.to_string(),
            result_completion: None,
        }
    }

    fn with_completion(mut self, completion: Option<CompletionSender>) -> Self {
        self.result_completion = completion.map(|sender| Rc::new(RefCell::new(Some(sender))));
        self
    }

    /// Answers the dialog that started the step, if one waits for it.
    fn report_result(&self, outcome: Option<&StepOutcome>) {
        match outcome {
            Some(StepOutcome::RebaseStopped | StepOutcome::RebaseHalted { .. }) => {
                self.complete_err(format!("The rebase of {} stopped", self.ref_name));
            }
            // The step before a rebase leaves the answer to the rebase.
            Some(StepOutcome::Completed) if self.completion == Completion::Silent => {}
            Some(StepOutcome::Completed) | None => self.complete_ok(),
        }
    }

    fn sharing_completion(mut self, earlier: &StepRun) -> Self {
        self.result_completion = earlier.result_completion.clone();
        self
    }

    fn complete_ok(&self) {
        if let Some(slot) = &self.result_completion
            && let Some(sender) = slot.borrow_mut().take()
        {
            sender.send(Ok(())).ok();
        }
    }

    fn complete_err(&self, message: impl Into<String>) {
        if let Some(slot) = &self.result_completion
            && let Some(sender) = slot.borrow_mut().take()
        {
            let message: String = message.into();
            sender.send(Err(anyhow::anyhow!(message))).ok();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LocalCommitsAnswer {
    Rebase,
    Drop,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LocalCommitsPrompt {
    title: String,
    detail: String,
    answers: Vec<(&'static str, LocalCommitsAnswer)>,
}

impl LocalCommitsPrompt {
    fn rebase_or_drop(local: &str, start: &str) -> Self {
        Self {
            title: format!("Checkout {start}"),
            detail: format!(
                "Local branch '{local}' has commits that do not exist in '{start}'. Rebase \
                 '{local}' onto '{start}', or drop local commits?"
            ),
            answers: vec![
                ("Cancel", LocalCommitsAnswer::Cancel),
                ("Rebase onto Remote", LocalCommitsAnswer::Rebase),
                ("Drop Local Commits", LocalCommitsAnswer::Drop),
            ],
        }
    }

    fn drop_only(title: String, local: &str, start: &str) -> Self {
        Self {
            title,
            detail: format!(
                "Local branch '{local}' has commits that do not exist in '{start}'. Do you want \
                 to drop local commits?"
            ),
            answers: vec![
                ("Cancel", LocalCommitsAnswer::Cancel),
                ("Drop Local Commits", LocalCommitsAnswer::Drop),
            ],
        }
    }

    fn for_new_branch(request: &CreateBranchRequest) -> Self {
        let start = request.start_label();
        if request.checkout {
            Self::rebase_or_drop(&request.name, start)
        } else {
            Self::drop_only(format!("Create Branch from {start}"), &request.name, start)
        }
    }
}

pub(super) fn spawn_step(context: BranchContext, run: StepRun, window: &mut Window, cx: &mut App) {
    let saving = context.save_documents(cx);
    let progress = context.start_progress(run.progress_title(), cx);
    window
        .spawn(cx, async move |cx| {
            saving.await;
            run_step_async(context, run, cx).await;
            drop(progress);
        })
        .detach();
}

async fn rebase_may_start(
    context: &BranchContext,
    branch: &str,
    cx: &mut AsyncWindowContext,
) -> bool {
    match integrate::rebase_may_start(context, HEAD_REFERENCE, branch, cx).await {
        Ok(allowed) => allowed,
        Err(error) => {
            integrate::notify_failure(context, CHECKOUT_AND_REBASE_FAILED, &error, cx);
            false
        }
    }
}

async fn local_commits_missing_from(
    context: &BranchContext,
    local: &str,
    start: &str,
    cx: &mut AsyncWindowContext,
) -> Result<bool> {
    let local_ref = RefTarget::local(local.to_string()).full_ref_name();
    let receiver = context.repository.update(cx, |repository, _| {
        repository.commits_between(start.to_string(), local_ref, 1)
    });
    Ok(!receive(receiver).await?.is_empty())
}

async fn ask_local_commits(
    prompt: &LocalCommitsPrompt,
    cx: &mut AsyncWindowContext,
) -> LocalCommitsAnswer {
    let buttons: Vec<PromptButton> = prompt
        .answers
        .iter()
        .map(|(label, answer)| {
            if *answer == LocalCommitsAnswer::Cancel {
                PromptButton::cancel(*label)
            } else {
                PromptButton::new(*label)
            }
        })
        .collect();
    let receiver = cx.prompt(
        PromptLevel::Warning,
        &prompt.title,
        Some(prompt.detail.as_str()),
        buttons.as_slice(),
    );
    match receiver.await {
        Ok(index) => prompt
            .answers
            .get(index)
            .map_or(LocalCommitsAnswer::Cancel, |(_, answer)| *answer),
        Err(_) => LocalCommitsAnswer::Cancel,
    }
}

async fn run_step_async(context: BranchContext, run: StepRun, cx: &mut AsyncWindowContext) -> bool {
    let head_before = cx
        .update(|_, cx| current_head_name(&context.repository.read(cx)))
        .log_err()
        .flatten();
    // A step that keeps the branch leaves no other branch's files to save or restore.
    let checked_out = run
        .checked_out_reference()
        .filter(|reference| head_before.as_deref() != Some(*reference))
        .map(str::to_string);
    let pending_switch = match &checked_out {
        Some(_) => cx
            .update(|_, cx| branch_workspace::branch_will_change(&context, cx))
            .log_err()
            .flatten(),
        None => None,
    };
    let outcome = run_step(context.clone(), run.clone(), cx).await;
    run.report_result(outcome.as_ref());
    // A stopped rebase has checked its branch out already.
    let moved = outcome.is_some();
    if moved
        && run.checked_out_reference().is_some()
        && let Some(head_before) = head_before.as_deref()
    {
        cx.update(|_, cx| remember_previous_branch(&context, head_before.to_string(), cx))
            .log_err();
    }
    if moved && let Some(reference) = checked_out {
        branch_workspace::branch_has_changed(&context, pending_switch, &reference, cx)
            .await
            .log_err();
        // A detached checkout of the commit that was checked out already changes no head.
        if matches!(run.step, CheckoutStep::Detach { .. }) {
            forget_switch_if_head_stayed(&context, head_before, cx).await;
        }
    } else if pending_switch.is_some() {
        forget_switch(&context, cx);
    }
    outcome == Some(StepOutcome::Completed)
}

fn forget_switch(context: &BranchContext, cx: &mut AsyncWindowContext) {
    cx.update(|_, cx| branch_workspace::clear_pending_switch(&context.repository_path(cx), cx))
        .log_err();
}

/// The head is only known once the queued scans have run.
async fn forget_switch_if_head_stayed(
    context: &BranchContext,
    head_before: Option<String>,
    cx: &mut AsyncWindowContext,
) {
    let scanned = cx
        .update(|_, cx| {
            context
                .repository
                .update(cx, |repository, _| repository.barrier())
        })
        .log_err();
    let scanned = match scanned {
        Some(scanned) => scanned.await.log_err().is_some(),
        None => false,
    };
    let head_after = cx
        .update(|_, cx| current_head_name(&context.repository.read(cx)))
        .log_err()
        .flatten();
    if !scanned || head_after == head_before {
        forget_switch(context, cx);
    }
}

/// HEAD before a checkout, as IntelliJ's `GitBranchOperation` records it: the branch, or the
/// revision of a detached HEAD.
fn current_head_name(repository: &Repository) -> Option<String> {
    repository
        .branch
        .as_ref()
        .map(|branch| branch.name().to_string())
        .or_else(|| {
            repository
                .head_commit
                .as_ref()
                .map(|commit| commit.sha.to_string())
        })
}

/// `GitBranchOperation.updateRecentBranch`: the branches popup preselects the previous branch.
fn remember_previous_branch(context: &BranchContext, head_before: String, cx: &mut App) {
    let key = crate::branches_popup::state::previous_branch_key(
        &context.repository.read(cx).work_directory_abs_path,
    );
    crate::branches_popup::state::record_previous_branch(key, head_before, cx).detach();
}

/// How far a step got: `None` if it failed, so HEAD is where it was.
async fn run_step(
    context: BranchContext,
    run: StepRun,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    if stashes_local_changes_first(&run.step) {
        return stash_and_retry(&context, &run, cx).await;
    }
    match execute_step(&context.repository, &run.step, cx).await {
        Ok(outcome) => Some(
            run.announce(&context, outcome, StoppedRebase::default(), cx)
                .await,
        ),
        Err(error) => recover(context, run, error, cx).await,
    }
}

fn stashes_local_changes_first(step: &CheckoutStep) -> bool {
    matches!(step, CheckoutStep::RebaseOnto { .. })
}

async fn execute_step(
    repository: &Entity<Repository>,
    step: &CheckoutStep,
    cx: &mut AsyncWindowContext,
) -> Result<StepOutcome> {
    match step {
        CheckoutStep::SwitchBranch {
            name,
            ignore_other_worktrees,
        } => {
            let receiver = if *ignore_other_worktrees {
                repository.update(cx, |repository, _| {
                    repository.checkout_ignoring_other_worktrees(name.clone(), false)
                })
            } else {
                repository.update(cx, |repository, _| repository.change_branch(name.clone()))
            };
            receive(receiver).await?;
            Ok(StepOutcome::Completed)
        }
        CheckoutStep::Detach { revision } => {
            let receiver = repository.update(cx, |repository, _| {
                repository.checkout_detached(revision.clone())
            });
            receive(receiver).await?;
            Ok(StepOutcome::Completed)
        }
        CheckoutStep::CreateBranch {
            name,
            start_point,
            checkout,
            overwrite,
            ignore_other_worktrees,
        } => {
            let receiver = repository.update(cx, |repository, _| {
                if *ignore_other_worktrees {
                    repository.reset_and_checkout_ignoring_other_worktrees(
                        name.clone(),
                        start_point.clone(),
                        false,
                    )
                } else {
                    repository.create_branch_at(
                        name.clone(),
                        start_point.clone(),
                        *checkout,
                        *overwrite,
                    )
                }
            });
            receive(receiver).await?;
            Ok(StepOutcome::Completed)
        }
        CheckoutStep::RebaseOnto { upstream, branch } => {
            let receiver = repository.update(cx, |repository, _| {
                repository.rebase(RebaseAction::Start {
                    upstream: upstream.clone(),
                    branch: Some(branch.clone()),
                })
            });
            let outcome = receive(receiver).await?;
            match skip_empty_commits(repository, outcome, cx).await? {
                RebaseOutcome::Completed { .. } => Ok(StepOutcome::Completed),
                RebaseOutcome::Conflicted { .. } => Ok(StepOutcome::RebaseStopped),
                RebaseOutcome::Stopped { output } => Ok(StepOutcome::RebaseHalted { output }),
                RebaseOutcome::Aborted => Err(anyhow!("The rebase was aborted")),
            }
        }
    }
}

async fn receive<T>(receiver: oneshot::Receiver<Result<T>>) -> Result<T> {
    receiver
        .await
        .map_err(|_| anyhow!("The git operation was canceled"))?
}

#[derive(Default)]
struct StoppedRebase {
    initial_branch: Option<String>,
    stash: Option<Oid>,
}

fn notify_completion(context: &BranchContext, run: &StepRun, cx: &mut AsyncWindowContext) {
    if let Some(notice) = run.completion.notice() {
        cx.update(|_, app| context.notify(notice, app)).log_err();
    }
}

impl StepRun {
    async fn announce(
        &self,
        context: &BranchContext,
        outcome: StepOutcome,
        stopped: StoppedRebase,
        cx: &mut AsyncWindowContext,
    ) -> StepOutcome {
        match outcome {
            StepOutcome::Completed => {
                notify_completion(context, self, cx);
                StepOutcome::Completed
            }
            StepOutcome::RebaseStopped => self.resolve_stopped_rebase(context, stopped, cx).await,
            StepOutcome::RebaseHalted { output } => {
                if let CheckoutStep::RebaseOnto { upstream, branch } = &self.step {
                    let report = RebaseReport {
                        branch: Some(branch.clone()),
                        onto: Some(upstream.clone()),
                        stash: stopped.stash,
                        ..RebaseReport::default()
                    };
                    report_halted_rebase(context, &report, &output, cx);
                }
                StepOutcome::RebaseStopped
            }
        }
    }

    async fn resolve_stopped_rebase(
        &self,
        context: &BranchContext,
        stopped: StoppedRebase,
        cx: &mut AsyncWindowContext,
    ) -> StepOutcome {
        let StoppedRebase {
            initial_branch,
            stash,
        } = stopped;
        let CheckoutStep::RebaseOnto { upstream, branch } = &self.step else {
            return StepOutcome::RebaseStopped;
        };
        let params = ConflictParams::for_rebase_process(RebaseCustomizerSpec {
            upstream: Some(RebaseUpstream::from_ref_string(upstream)),
            branch: Some(branch.clone()),
            initial_branch,
        });
        let resolution = cx.update(|window, app| {
            context.resolve_conflicts(
                params,
                ResolverBehavior::ContinueRebase,
                ResolveMode::Initial,
                window,
                app,
            )
        });
        let (proceeded, all_resolved) = match resolution {
            Ok(task) => {
                let outcome = task.await;
                (outcome.proceed, outcome.all_resolved)
            }
            Err(error) => {
                log::error!("could not start the conflict resolution: {error:#}");
                (false, false)
            }
        };
        if proceeded {
            return StepOutcome::Completed;
        }
        let conflicts = conflicts_remain(context, cx).await;
        if conflicts {
            let report = RebaseReport {
                branch: Some(branch.clone()),
                onto: Some(upstream.clone()),
                stash,
                ..RebaseReport::default()
            };
            cx.update(|_, app| context.notify(rebase_conflict_notice(context, &report), app))
                .log_err();
        } else if all_resolved {
            let notice = crate::branch_operations::ongoing::rebase_stopped_notice();
            cx.update(|_, app| context.notify(notice, app)).log_err();
        }
        if !conflicts && stash.is_some() {
            integrate::notify(
                context,
                local_changes_not_restored_notice(self.operation.verb()),
                cx,
            );
        }
        StepOutcome::RebaseStopped
    }
}

async fn recover(
    context: BranchContext,
    run: StepRun,
    error: anyhow::Error,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let overwritten_files = match git_failure(&error).map(|failure| &failure.kind) {
        Some(GitFailureKind::LocalChangesWouldBeOverwritten { files }) => files.clone(),
        Some(GitFailureKind::BranchCheckedOutInWorktree { path })
            if matches!(
                run.step,
                CheckoutStep::SwitchBranch {
                    ignore_other_worktrees: false,
                    ..
                } | CheckoutStep::CreateBranch {
                    checkout: true,
                    overwrite: true,
                    ignore_other_worktrees: false,
                    ..
                }
            ) =>
        {
            let path = path.clone();
            return resolve_worktree_conflict(context, run, path, cx).await;
        }
        _ => {
            report_failure(&context, &run, &error, cx);
            return None;
        }
    };
    force::ask(context, run, overwritten_files, cx).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorktreeConflictAnswer {
    CheckoutAnyway,
    OpenExistingWorktree,
    Cancel,
}

fn worktree_conflict_message(branch: &str, path: &str) -> String {
    format!("Branch '{branch}' is already checked out in a worktree at:\n{path}")
}

fn worktree_conflict_answer(index: Option<usize>) -> WorktreeConflictAnswer {
    match index {
        Some(1) => WorktreeConflictAnswer::OpenExistingWorktree,
        Some(2) => WorktreeConflictAnswer::CheckoutAnyway,
        _ => WorktreeConflictAnswer::Cancel,
    }
}

/// IntelliJ's `GitCheckoutInOtherWorktreeDialogs` with Checkout Anyway, Open
/// Existing Worktree and Cancel.
async fn resolve_worktree_conflict(
    context: BranchContext,
    run: StepRun,
    path: String,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let presentable_path = std::path::Path::new(&path)
        .compact()
        .to_string_lossy()
        .into_owned();
    let message = worktree_conflict_message(&run.ref_name, &presentable_path);
    let answer = cx.prompt(
        PromptLevel::Warning,
        WORKTREE_CONFLICT_TITLE,
        Some(message.as_str()),
        &[
            PromptButton::cancel(CANCEL_LABEL),
            PromptButton::ok(OPEN_EXISTING_WORKTREE_LABEL),
            PromptButton::new(CHECKOUT_ANYWAY_LABEL),
        ],
    );
    match worktree_conflict_answer(answer.await.ok()) {
        WorktreeConflictAnswer::CheckoutAnyway => {
            Box::pin(run_step(context, run.ignoring_other_worktrees(), cx)).await
        }
        WorktreeConflictAnswer::OpenExistingWorktree => {
            cx.update(|window, cx| {
                context.open_worktree(std::path::PathBuf::from(path), window, cx)
            })
            .log_err();
            None
        }
        WorktreeConflictAnswer::Cancel => None,
    }
}

async fn save_changes_for_retry(
    context: &BranchContext,
    run: &StepRun,
    cx: &mut AsyncWindowContext,
) -> Option<Option<Oid>> {
    let message = run.operation.stash_message();
    let Ok(stashing) = cx.update(|_, cx| stash_local_changes(context, message, cx)) else {
        return None;
    };
    match stashing.await {
        Ok(stash) => Some(stash),
        Err(error) => {
            run.complete_err(failure_message(&error));
            integrate::notify_failure(context, stash_failure_title(run.operation), &error, cx);
            None
        }
    }
}

async fn forget_stale_stash(
    context: &BranchContext,
    run: &StepRun,
    stash: Option<Oid>,
    cx: &mut AsyncWindowContext,
) {
    if stash.is_none() && matches!(run.step, CheckoutStep::RebaseOnto { .. }) {
        forget_stash_of_previous_operation(context, cx).await;
    }
}

async fn execute_after_stash(
    context: &BranchContext,
    run: &StepRun,
    stopped_rebase: StoppedRebase,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    match execute_step(&context.repository, &run.step, cx).await {
        Ok(StepOutcome::Completed) => Some(StepOutcome::Completed),
        Ok(stopped @ (StepOutcome::RebaseStopped | StepOutcome::RebaseHalted { .. })) => {
            keep_stash_for_operation(context, stopped_rebase.stash, cx).await;
            Some(run.announce(context, stopped, stopped_rebase, cx).await)
        }
        Err(error) => {
            report_failure(context, run, &error, cx);
            None
        }
    }
}

async fn stash_and_retry(
    context: &BranchContext,
    run: &StepRun,
    cx: &mut AsyncWindowContext,
) -> Option<StepOutcome> {
    let Some(stash) = save_changes_for_retry(context, run, cx).await else {
        return None;
    };
    let initial_branch = cx
        .update(|_, app| context.current_branch_name(app))
        .log_err()
        .flatten()
        .map(|name| name.to_string());
    forget_stale_stash(context, run, stash, cx).await;
    let stopped_rebase = StoppedRebase {
        initial_branch,
        stash,
    };
    let outcome = execute_after_stash(context, run, stopped_rebase, cx).await;
    if outcome == Some(StepOutcome::RebaseStopped) {
        return outcome;
    }
    let completed = outcome == Some(StepOutcome::Completed);
    let labels = RestoreLabels::new(run.operation.verb(), run.ref_name.clone());
    restore_stashed_changes(context, stash, labels, cx).await;
    if completed {
        notify_completion(context, run, cx);
    }
    outcome
}

fn stash_failure_title(operation: SmartOperation) -> String {
    format!(
        "Could not save uncommitted changes on {}",
        operation.title_case()
    )
}

async fn restore_stashed_changes(
    context: &BranchContext,
    stash: Option<Oid>,
    labels: RestoreLabels,
    cx: &mut AsyncWindowContext,
) {
    let Ok(restoring) =
        cx.update(|window, cx| restore_local_changes(context, stash, labels, window, cx))
    else {
        return;
    };
    if let Err(error) = restoring.await {
        integrate::notify_failure(context, LOCAL_CHANGES_NOT_RESTORED_TITLE, &error, cx);
    }
    if stash.is_some() {
        cx.update(|_, cx| forget_operation_stash(&context.repository, cx))
            .log_err();
    }
}

fn report_failure(
    context: &BranchContext,
    run: &StepRun,
    error: &anyhow::Error,
    cx: &mut AsyncWindowContext,
) {
    run.complete_err(failure_message(error));
    cx.update(|_, cx| {
        let notice = failure_notice(
            run,
            error,
            resolve_unmerged_files(context.clone(), run.operation.verb()),
        );
        context.notify(notice, cx);
    })
    .log_err();
}

fn git_failure(error: &anyhow::Error) -> Option<&GitFailure> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<GitFailure>())
}

fn failure_message(error: &anyhow::Error) -> String {
    match git_failure(error) {
        Some(failure) => failure.message.trim().to_string(),
        None => format!("{error:#}").trim().to_string(),
    }
}

fn failure_notice(
    run: &StepRun,
    error: &anyhow::Error,
    resolve_conflicts: impl Fn(&mut Window, &mut App) + 'static,
) -> BranchNotice {
    let verb = run.operation.verb();
    match git_failure(error).map(|failure| &failure.kind) {
        Some(GitFailureKind::UnmergedFiles) => unmerged_files_error_notice(verb, resolve_conflicts),
        Some(GitFailureKind::UntrackedFilesWouldBeOverwritten { files }) => {
            BranchNotice::error(format!(
                "Move or commit them before {verb}\n{}",
                integrate::listed_files(&files)
            ))
            .title(format!(
                "Untracked Files Prevent {}",
                run.operation.title_case()
            ))
        }
        Some(GitFailureKind::BranchCheckedOutInWorktree { path }) => BranchNotice::error(format!(
            "Branch '{}' is already checked out in a worktree at:\n{path}",
            run.ref_name
        ))
        .title("Worktree Conflict"),
        Some(GitFailureKind::RevisionNotFound) => {
            BranchNotice::error("Revision not found").title(run.failure_title.clone())
        }
        _ => BranchNotice::error(failure_message(error)).title(run.failure_title.clone()),
    }
}

async fn wait_for_current_branch(
    context: &BranchContext,
    expected: &str,
    cx: &mut AsyncWindowContext,
) {
    let (sender, receiver) = async_channel::unbounded::<()>();
    let expected_name = expected.to_string();
    let subscribed = cx.update(|_, cx| {
        let notify_sender = sender.clone();
        let subscription = cx.subscribe(
            &context.repository,
            move |repository, _: &RepositoryEvent, cx| {
                if is_on_branch(repository.read(cx), &expected_name) {
                    notify_sender.try_send(()).log_err();
                }
            },
        );
        if is_on_branch(context.repository.read(cx), expected) {
            sender.try_send(()).log_err();
        }
        subscription
    });
    let Ok(subscription) = subscribed else {
        return;
    };
    let received = pin!(receiver.recv());
    let timeout = pin!(cx.background_executor().timer(BRANCH_SWITCH_TIMEOUT));
    future::select(received, timeout).await;
    drop(subscription);
}

fn is_on_branch(repository: &Repository, name: &str) -> bool {
    repository
        .branch
        .as_ref()
        .is_some_and(|branch| branch.name() == name)
}

fn is_current_branch(context: &BranchContext, name: &str, cx: &App) -> bool {
    context
        .current_branch_name(cx)
        .is_some_and(|current| &*current == name)
}

fn current_base_label(context: &BranchContext, cx: &App) -> String {
    context
        .current_branch_name(cx)
        .map(|name| name.to_string())
        .unwrap_or_else(|| HEAD_REFERENCE.to_string())
}

fn local_branch(context: &BranchContext, name: &str, cx: &App) -> Option<Branch> {
    context.find_branch(&RefTarget::local(name.to_string()), cx)
}

pub(super) fn upstream_ref_name(branch: &Branch) -> Option<&str> {
    branch
        .upstream
        .as_ref()
        .and_then(|upstream| upstream.stripped_ref_name())
}

pub(super) fn tracks_different_remote(upstream: Option<&str>, remote: &str) -> bool {
    upstream.is_some_and(|upstream| upstream != remote)
}

fn is_fresh_repository(repository: &Repository) -> bool {
    repository.head_commit.is_none()
        && repository
            .branch
            .as_ref()
            .is_none_or(|branch| branch.most_recent_commit.is_none())
}

#[cfg(test)]
mod force_tests;
#[cfg(test)]
mod tests;
