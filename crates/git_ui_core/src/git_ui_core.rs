#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::unwrap_used
)]
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyView, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Global,
    IntoElement, ManagedView, PromptButton, PromptLevel, Render, Subscription, WeakEntity, Window,
};
use project::{ProjectPath, git_store::Repository};
use util::ResultExt as _;
use workspace::{ModalLayer, Workspace};

pub mod askpass_modal;
pub mod file_diff_view;
pub mod no_text_change;
pub mod notifications;
pub mod worktree_dialog;
pub mod worktree_names;
pub mod worktree_picker;
pub mod worktree_service;

/// A type-erased picker view, e.g. for the title bar's branch popover.
///
/// The concrete picker lives in a higher-level crate, which installs a
/// builder via [`set_branch_picker_builder`]; keeping only this wrapper here
/// lets consumers avoid depending on that crate.
pub struct GitPickerPopover {
    view: AnyView,
    focus_handle: FocusHandle,
    _dismiss_subscription: Subscription,
}

impl GitPickerPopover {
    pub fn new<V: ManagedView>(view: Entity<V>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: view.focus_handle(cx),
            _dismiss_subscription: cx
                .subscribe(&view, |_, _, _: &DismissEvent, cx| cx.emit(DismissEvent)),
            view: view.into(),
        }
    }
}

impl EventEmitter<DismissEvent> for GitPickerPopover {}

impl Focusable for GitPickerPopover {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for GitPickerPopover {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.view.clone()
    }
}

type BranchPickerBuilder = dyn Fn(
    WeakEntity<Workspace>,
    Option<Entity<Repository>>,
    &mut Window,
    &mut App,
) -> Entity<GitPickerPopover>;

struct BranchPickerBuilderGlobal(Rc<BranchPickerBuilder>);

impl Global for BranchPickerBuilderGlobal {}

pub fn set_branch_picker_builder(
    builder: impl Fn(
        WeakEntity<Workspace>,
        Option<Entity<Repository>>,
        &mut Window,
        &mut App,
    ) -> Entity<GitPickerPopover>
    + 'static,
    cx: &mut App,
) {
    cx.set_global(BranchPickerBuilderGlobal(Rc::new(builder)));
}

pub fn build_branch_picker(
    workspace: WeakEntity<Workspace>,
    repository: Option<Entity<Repository>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<GitPickerPopover>> {
    let builder = cx.try_global::<BranchPickerBuilderGlobal>()?.0.clone();
    Some(builder(workspace, repository, window, cx))
}

type FileHistoryOpener = dyn Fn(&mut Workspace, &ProjectPath, &mut Window, &mut Context<Workspace>);

struct FileHistoryOpenerGlobal(Rc<FileHistoryOpener>);

impl Global for FileHistoryOpenerGlobal {}

pub fn set_file_history_opener(
    opener: impl Fn(&mut Workspace, &ProjectPath, &mut Window, &mut Context<Workspace>) + 'static,
    cx: &mut App,
) {
    cx.set_global(FileHistoryOpenerGlobal(Rc::new(opener)));
}

/// Opens the file history view for `path`, if an opener was installed via
/// [`set_file_history_opener`].
pub fn open_file_history(
    workspace: &mut Workspace,
    path: &ProjectPath,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(opener) = cx
        .try_global::<FileHistoryOpenerGlobal>()
        .map(|opener| opener.0.clone())
    else {
        return;
    };
    opener(workspace, path, window, cx);
}

type IdlePanelForgetter = dyn Fn(&Entity<ModalLayer>, &mut App) + Send + Sync;

struct IdlePanelForgetterGlobal(std::rc::Rc<IdlePanelForgetter>);

impl Global for IdlePanelForgetterGlobal {}

/// Installs what forgets the idle detached panels hosted in a layer, so a window
/// that hosts one can drop it without depending on the crate that owns it.
pub fn set_idle_panel_forgetter(
    forgetter: impl Fn(&Entity<ModalLayer>, &mut App) + Send + Sync + 'static,
    cx: &mut App,
) {
    cx.set_global(IdlePanelForgetterGlobal(Rc::new(forgetter)));
}

/// Forgets the idle detached panels hosted in `layer`; a no-op until installed.
pub fn forget_idle_panels_in(layer: &Entity<ModalLayer>, cx: &mut App) {
    if let Some(forgetter) = cx
        .try_global::<IdlePanelForgetterGlobal>()
        .map(|g| g.0.clone())
    {
        forgetter(layer, cx);
    }
}

/// Opens the commit dialog for `repository`, over the window that asked, naming `folder`
/// as the folder it commits in. Installed by the crate that owns the dialog; until then
/// [`open_commit_dialog_with_panel`] is a no-op. The caller decides which repository a
/// session's changes go to, and passes the layer of its own window to show the dialog in.
/// `agent_working` adds the line that the agent may still change files.
pub type DetachedPanelBusy = Arc<dyn Fn(&App) -> bool + Send + Sync>;

/// What the detached panel behind such a dialog is doing, for the window that hosts it.
pub struct DetachedPanelState {
    /// Whether the panel's commit or push still runs. The host keeps mirroring the
    /// editor's notes while this holds, also after the dialog itself closed.
    pub busy: DetachedPanelBusy,
}

type CommitDialogOpener = dyn Fn(
    PathBuf,
    bool,
    Entity<Repository>,
    Entity<ModalLayer>,
    &mut Window,
    &mut App,
) -> Option<(Entity<Workspace>, DetachedPanelState)>;

struct CommitDialogOpenerGlobal(Rc<CommitDialogOpener>);

impl Global for CommitDialogOpenerGlobal {}

pub fn set_commit_dialog_opener(
    opener: impl Fn(
        PathBuf,
        bool,
        Entity<Repository>,
        Entity<ModalLayer>,
        &mut Window,
        &mut App,
    ) -> Option<(Entity<Workspace>, DetachedPanelState)>
    + 'static,
    cx: &mut App,
) {
    cx.set_global(CommitDialogOpenerGlobal(Rc::new(opener)));
}

/// Whether a commit dialog opener was installed, so a caller can keep its button
/// disabled instead of offering a dialog that would never open.
pub fn has_commit_dialog_opener(cx: &App) -> bool {
    cx.try_global::<CommitDialogOpenerGlobal>().is_some()
}

/// Opens the commit dialog for `repository` in `modal_layer`, if an opener was installed
/// via [`set_commit_dialog_opener`]. Returns the editor workspace the dialog works for,
/// whose notes the caller shows in its own window, and what its detached panel is doing;
/// `None` when no opener was installed.
pub fn open_commit_dialog_with_panel(
    folder: PathBuf,
    agent_working: bool,
    repository: Entity<Repository>,
    modal_layer: Entity<ModalLayer>,
    window: &mut Window,
    cx: &mut App,
) -> Option<(Entity<Workspace>, DetachedPanelState)> {
    let opener = cx
        .try_global::<CommitDialogOpenerGlobal>()
        .map(|opener| opener.0.clone())?;
    opener(folder, agent_working, repository, modal_layer, window, cx)
}

/// Shows why the commit dialog could not be opened, over the window that asked, and
/// logs it if even that prompt cannot be shown.
pub fn prompt_could_not_open_commit_dialog(window: &mut Window, cx: &mut App, detail: &str) {
    let detail = detail.to_owned();
    let answer = window.prompt(
        PromptLevel::Critical,
        "Could not open the commit dialog",
        Some(&detail),
        &[PromptButton::ok("OK")],
        cx,
    );
    cx.spawn(async move |_| {
        answer.await.log_err();
    })
    .detach();
}

/// IntelliJ leaves branch names up to this many characters over the limit untouched.
const BRANCH_NAME_LENGTH_DELTA: usize = 4;
/// IntelliJ keeps this many trailing characters of a shortened branch name.
const BRANCH_NAME_SUFFIX_LENGTH: usize = 5;

/// `GitBranchPresentation.truncateBranchName`: a name longer than `max_length` (with a few
/// characters of slack) is shortened to `max_length` characters with an ellipsis in the middle,
/// keeping its last characters. Flint has no issue navigation patterns, so no issue id is
/// protected from the cut.
pub fn truncate_branch_name(name: &str, max_length: usize) -> String {
    let length = name.chars().count();
    if length <= max_length.saturating_add(BRANCH_NAME_LENGTH_DELTA) {
        return name.to_string();
    }
    let shortened_length = max_length.saturating_sub(1);
    let Some(prefix_length) = shortened_length.checked_sub(BRANCH_NAME_SUFFIX_LENGTH + 1) else {
        return name.to_string();
    };
    let prefix: String = name.chars().take(prefix_length).collect();
    let suffix: String = name
        .chars()
        .skip(length - BRANCH_NAME_SUFFIX_LENGTH)
        .collect();
    format!("{prefix}\u{2026}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_branch_names_and_names_within_the_slack_are_kept() {
        assert_eq!(truncate_branch_name("main", 80), "main");
        let within_slack = "a".repeat(84);
        assert_eq!(truncate_branch_name(&within_slack, 80), within_slack);
    }

    #[test]
    fn long_branch_names_get_a_middle_ellipsis_keeping_the_last_five_characters() {
        let name = format!("feature/{}-12345", "x".repeat(90));
        let truncated = truncate_branch_name(&name, 80);
        assert_eq!(truncated.chars().count(), 79);
        assert!(truncated.starts_with("feature/xxx"));
        assert!(truncated.ends_with("\u{2026}12345"));
    }

    #[test]
    fn truncation_counts_characters_not_bytes() {
        let name = "\u{e9}".repeat(100);
        let truncated = truncate_branch_name(&name, 80);
        assert_eq!(truncated.chars().count(), 79);
        assert!(truncated.ends_with(&format!("\u{2026}{}", "\u{e9}".repeat(5))));
    }

    #[test]
    fn a_limit_too_small_for_the_suffix_keeps_the_name() {
        let name = "a".repeat(20);
        assert_eq!(truncate_branch_name(&name, 3), name);
    }

    #[test]
    fn the_slack_boundary_is_inclusive() {
        let at_slack = "a".repeat(80 + BRANCH_NAME_LENGTH_DELTA);
        assert_eq!(truncate_branch_name(&at_slack, 80), at_slack);
        let past_slack = "a".repeat(80 + BRANCH_NAME_LENGTH_DELTA + 1);
        assert_eq!(truncate_branch_name(&past_slack, 80).chars().count(), 79);
    }

    #[test]
    fn the_smallest_limit_that_fits_the_suffix_keeps_only_the_suffix() {
        let name = format!("{}tail5", "x".repeat(30));
        assert_eq!(truncate_branch_name(&name, 7), "\u{2026}tail5");
        assert_eq!(truncate_branch_name(&name, 8), "x\u{2026}tail5");
        assert_eq!(truncate_branch_name(&name, 6), name);
        assert_eq!(truncate_branch_name(&name, 0), name);
    }

    #[test]
    fn empty_and_unicode_names_are_truncated_by_character() {
        assert_eq!(truncate_branch_name("", 0), "");
        assert_eq!(truncate_branch_name("", 80), "");
        let rockets = "🚀".repeat(30);
        let truncated = truncate_branch_name(&rockets, 10);
        assert_eq!(
            truncated,
            format!("{}\u{2026}{}", "🚀".repeat(3), "🚀".repeat(5))
        );
        let nested = "команда/задача-номер-сорок-два/исправление";
        let truncated = truncate_branch_name(nested, 20);
        assert_eq!(truncated.chars().count(), 19);
        assert!(truncated.starts_with("команда/задач"));
        assert!(truncated.ends_with("\u{2026}ление"));
    }

    #[test]
    fn huge_limits_keep_every_name() {
        let name = "x".repeat(10_000);
        assert_eq!(
            truncate_branch_name(&name, usize::MAX - BRANCH_NAME_LENGTH_DELTA),
            name
        );
        assert_eq!(
            truncate_branch_name(&name, usize::MAX),
            name,
            "the slack does not overflow"
        );
    }

    mod properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig {
                cases: 512,
                failure_persistence: None,
                ..ProptestConfig::default()
            })]

            #[test]
            fn a_truncated_name_keeps_its_ends_and_fits(name in "[a-zé🚀/-]{0,120}", max_length in 0usize..100) {
                let truncated = truncate_branch_name(&name, max_length);
                if truncated == name {
                    return Ok(());
                }
                let length = name.chars().count();
                prop_assert!(length > max_length + BRANCH_NAME_LENGTH_DELTA);
                prop_assert_eq!(truncated.chars().count(), max_length - 1);
                let (prefix, suffix) = truncated
                    .split_once('\u{2026}')
                    .expect("a truncated name holds the ellipsis");
                prop_assert!(name.starts_with(prefix));
                prop_assert!(name.ends_with(suffix));
                prop_assert_eq!(suffix.chars().count(), BRANCH_NAME_SUFFIX_LENGTH);
            }
        }
    }
}
