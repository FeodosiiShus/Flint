use std::time::{Duration, Instant};

use collections::{HashMap, HashSet};
use gpui::{
    App, AsyncWindowContext, Context, Entity, EntityId, Global, SharedString, Task, WeakEntity,
    Window,
};
use settings::Settings as _;
use util::ResultExt as _;

use crate::{
    Workspace,
    item::{ItemHandle, SaveOptions},
    pane::Pane,
    workspace_error::{ErrorAction, ErrorSeverity, WorkspaceError},
    workspace_settings::{AutosaveSetting, WorkspaceSettings},
};

/// What prompts saving every modified file of the workspace without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutosaveTrigger {
    /// The user switches to another application or to the built-in terminal, where a build or
    /// another tool may read the files from disk. Saves unless `autosave` is `off`. With
    /// `after_delay` it saves what the delay hasn't saved yet.
    SwitchAway,
    /// Nothing has been typed or clicked for `autosave_when_idle.seconds`.
    Idle,
}

impl AutosaveTrigger {
    fn is_enabled(self, settings: &WorkspaceSettings) -> bool {
        match self {
            Self::SwitchAway => match settings.autosave {
                AutosaveSetting::OnWindowChange
                | AutosaveSetting::OnFocusChange
                | AutosaveSetting::AfterDelay { .. } => true,
                AutosaveSetting::Off => false,
            },
            Self::Idle => settings.autosave_when_idle.is_some(),
        }
    }
}

pub(crate) struct IdleAutosave {
    last_activity: Instant,
    timer: Option<Task<()>>,
}

impl IdleAutosave {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            last_activity: now,
            timer: None,
        }
    }
}

pub(crate) struct AutosaveError {
    failures: Vec<(SharedString, anyhow::Error)>,
}

impl WorkspaceError for AutosaveError {
    fn primary_message(&self) -> SharedString {
        match self.failures.as_slice() {
            [(file_name, _)] => format!("Could not save {file_name}").into(),
            failures => format!("Could not save {} files", failures.len()).into(),
        }
    }

    fn secondary_message(&self) -> Option<SharedString> {
        let details = self
            .failures
            .iter()
            .map(|(file_name, error)| format!("{file_name}: {error:#}"))
            .collect::<Vec<_>>();
        Some(details.join("\n").into())
    }

    fn primary_action(&self) -> ErrorAction {
        ErrorAction::dismiss()
    }

    fn severity(&self) -> ErrorSeverity {
        ErrorSeverity::Error
    }
}

/// How long an autosave may take, beyond its delay, before the file is shown as unsaved.
const LONGEST_HIDDEN_AUTOSAVE: Duration = Duration::from_secs(2);

/// The items that will be saved after the autosave delay, or are being saved by it.
#[derive(Default)]
struct ScheduledAutosaves {
    items: HashMap<EntityId, (usize, Task<()>)>,
    last: usize,
}

impl Global for ScheduledAutosaves {}

/// Whether the item is shown as unsaved. With the timed autosave the mark would come and go with
/// every pause in typing, so an item that is about to be saved doesn't get it. This is only about
/// what is shown: anything that protects unsaved edits has to use [`ItemHandle::is_dirty`].
pub fn shows_as_unsaved(item: &dyn ItemHandle, cx: &App) -> bool {
    let is_scheduled = cx
        .try_global::<ScheduledAutosaves>()
        .is_some_and(|scheduled| scheduled.items.contains_key(&item.item_id()));
    let saves_itself =
        is_scheduled && !item.has_deleted_file(cx) && (item.can_autosave(cx) || item.is_saving(cx));
    item.is_dirty(cx) && !saves_itself
}

impl Workspace {
    /// Saves every modified file of the workspace, in the center and in the docks, like
    /// IntelliJ's `saveAllDocuments(isExplicit = false)`. Files without a path, with a conflict,
    /// deleted on disk or read only stay unsaved, and a failed save is shown to the user. Also
    /// formats the files that `after_delay` saved without formatting.
    pub fn autosave_dirty_items(
        &mut self,
        trigger: AutosaveTrigger,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let items = self.items_to_autosave(trigger, |item, cx| item.can_autosave(cx), cx);
        let saves = items
            .into_iter()
            .map(|item| {
                let file_name = item.tab_content_text(0, cx);
                // With `after_delay` the text goes to disk first, so that a slow formatter doesn't
                // keep it from the tool the user switches to. Formatting follows below.
                let format = !matches!(
                    item.workspace_settings(cx).autosave,
                    AutosaveSetting::AfterDelay { .. }
                );
                let save = item.save(
                    SaveOptions {
                        format,
                        force_format: false,
                        autosave: true,
                    },
                    self.project.clone(),
                    window,
                    cx,
                );
                (file_name, save)
            })
            .collect::<Vec<_>>();
        if saves.is_empty() {
            return self.format_autosaved_items(trigger, window, cx);
        }

        let saves = Self::report_failed_autosaves(saves, window, cx);
        cx.spawn_in(window, async move |workspace, cx| {
            saves.await;
            if let Some(format) = workspace
                .update_in(cx, |workspace, window, cx| {
                    workspace.format_autosaved_items(trigger, window, cx)
                })
                .log_err()
            {
                format.await;
            }
        })
    }

    /// Formats the files that `after_delay` saves wrote as they were typed.
    fn format_autosaved_items(
        &mut self,
        trigger: AutosaveTrigger,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let saves = self
            .items_to_autosave(trigger, |item, cx| item.can_format_after_autosave(cx), cx)
            .into_iter()
            .map(|item| {
                let file_name = item.tab_content_text(0, cx);
                let save = item.save(
                    SaveOptions {
                        format: true,
                        force_format: false,
                        autosave: true,
                    },
                    self.project.clone(),
                    window,
                    cx,
                );
                (file_name, save)
            })
            .collect::<Vec<_>>();
        if saves.is_empty() {
            return Task::ready(());
        }
        Self::report_failed_autosaves(saves, window, cx)
    }

    /// Remembers that `item` is saved without the user's help after `delay`, so that it isn't shown
    /// as unsaved meanwhile. Returns what [`Self::autosave_finished`] needs.
    pub(crate) fn autosave_scheduled(
        &mut self,
        item: &dyn ItemHandle,
        delay: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let scheduled_autosaves = cx.default_global::<ScheduledAutosaves>();
        scheduled_autosaves.last += 1;
        let scheduled = scheduled_autosaves.last;
        let weak_item = item.downgrade_item();
        let deadline = cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor()
                .timer(delay + LONGEST_HIDDEN_AUTOSAVE)
                .await;
            workspace
                .update_in(cx, |workspace, window, cx| {
                    if let Some(item) = weak_item.upgrade() {
                        workspace.autosave_finished(item.as_ref(), scheduled, window, cx);
                    }
                })
                .ok();
        });
        cx.default_global::<ScheduledAutosaves>()
            .items
            .insert(item.item_id(), (scheduled, deadline));
        self.update_item_dirty_state(item, window, cx);
        scheduled
    }

    /// Shows the real state of `item` again, unless it was edited since and is saved later.
    pub(crate) fn autosave_finished(
        &mut self,
        item: &dyn ItemHandle,
        scheduled: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = &mut cx.default_global::<ScheduledAutosaves>().items;
        if items
            .get(&item.item_id())
            .is_none_or(|(current, _)| *current != scheduled)
        {
            return;
        }
        let finished = items.remove(&item.item_id());
        self.update_item_dirty_state(item, window, cx);
        if let Some(pane) = self
            .panes_by_item
            .get(&item.item_id())
            .and_then(|pane| pane.upgrade())
        {
            pane.update(cx, |_, cx| cx.notify());
        }
        // This can run in the deadline's own task, which must not be dropped before its end.
        cx.defer(move |_| drop(finished));
    }

    pub(crate) fn autosave_item_reporting_failure(
        &mut self,
        item: &dyn ItemHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let file_name = item.tab_content_text(0, cx);
        let save = Pane::autosave_item(item, self.project.clone(), window, cx);
        Self::report_failed_autosaves(vec![(file_name, save)], window, cx)
    }

    fn report_failed_autosaves(
        saves: Vec<(SharedString, Task<anyhow::Result<()>>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |workspace, cx| {
            let mut failures = Vec::new();
            for (file_name, save) in saves {
                if let Err(error) = save.await {
                    log::error!("Failed to autosave {file_name}: {error:#}");
                    failures.push((file_name, error));
                }
            }
            if !failures.is_empty() {
                workspace
                    .update(cx, |workspace, cx| {
                        workspace.show_error(AutosaveError { failures }, cx)
                    })
                    .log_err();
            }
        })
    }

    /// Restarts the countdown to the idle autosave. Key presses, mouse clicks, focus changes,
    /// window activation and edits count as activity, like in IntelliJ's idle tracker; moving or
    /// scrolling the mouse doesn't.
    pub(crate) fn reset_idle_autosave_timer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if WorkspaceSettings::get_global(cx)
            .autosave_when_idle
            .is_none()
        {
            self.idle_autosave.timer = None;
            return;
        }
        self.idle_autosave.last_activity = cx.background_executor().now();
        // A running countdown sleeps again for the rest of the delay when it wakes up, which
        // spares starting a timer on every key press.
        if self.idle_autosave.timer.is_none() {
            self.idle_autosave.timer = Some(cx.spawn_in(window, async move |workspace, cx| {
                Self::run_idle_autosave_countdown(workspace, cx).await;
            }));
        }
    }

    async fn run_idle_autosave_countdown(workspace: WeakEntity<Self>, cx: &mut AsyncWindowContext) {
        loop {
            let Ok(remaining) = workspace.update(cx, |workspace, cx| {
                let delay = WorkspaceSettings::get_global(cx).autosave_when_idle?;
                let idle_for = cx
                    .background_executor()
                    .now()
                    .saturating_duration_since(workspace.idle_autosave.last_activity);
                Some(delay.saturating_sub(idle_for))
            }) else {
                return;
            };
            match remaining {
                Some(remaining) if remaining.is_zero() => break,
                Some(remaining) => cx.background_executor().timer(remaining).await,
                None => {
                    workspace
                        .update(cx, |workspace, _| workspace.idle_autosave.timer = None)
                        .log_err();
                    return;
                }
            }
        }

        workspace
            .update_in(cx, |workspace, window, cx| {
                workspace.idle_autosave.timer = None;
                // Like IntelliJ, which saves on idle only outside modal dialogs, wait for the next
                // idle period while one is open.
                if !workspace.has_active_modal(window, cx) {
                    workspace
                        .autosave_dirty_items(AutosaveTrigger::Idle, window, cx)
                        .detach();
                }
            })
            .log_err();
    }

    fn items_to_autosave(
        &self,
        trigger: AutosaveTrigger,
        needs_save: impl Fn(&dyn ItemHandle, &App) -> bool,
        cx: &App,
    ) -> Vec<Box<dyn ItemHandle>> {
        let mut items = Vec::new();
        let mut vetoed_buffers = HashSet::default();
        for pane in self.panes_including_docks(cx) {
            for item in pane.read(cx).items() {
                if !trigger.is_enabled(item.workspace_settings(cx))
                    || !needs_save(item.as_ref(), cx)
                {
                    continue;
                }
                // Switching away saves an item anyway: the tool the user switches to reads the
                // file from disk, and an editor closes its completion menu when it loses focus.
                if trigger == AutosaveTrigger::Idle && item.vetoes_implicit_save(cx) {
                    vetoed_buffers.extend(item.project_item_model_ids(cx));
                } else {
                    items.push(item.boxed_clone());
                }
            }
        }

        let mut saved_buffers = HashSet::default();
        items.retain(|item| {
            let buffers = item.project_item_model_ids(cx);
            if buffers.iter().any(|buffer| vetoed_buffers.contains(buffer)) {
                return false;
            }
            // Several editors can show one buffer, and saving one of them writes it.
            let mut saves_another_buffer = buffers.is_empty();
            for buffer in buffers {
                saves_another_buffer |= saved_buffers.insert(buffer);
            }
            saves_another_buffer
        });
        items
    }

    fn panes_including_docks(&self, cx: &App) -> Vec<Entity<Pane>> {
        let mut panes = self.panes.clone();
        let dock_panes = self
            .panes_by_item
            .values()
            .filter_map(|pane| pane.upgrade())
            .chain(
                self.all_docks()
                    .into_iter()
                    .filter_map(|dock| dock.read(cx).active_panel()?.pane(cx)),
            )
            .collect::<Vec<_>>();
        for pane in dock_panes {
            if !panes.contains(&pane) {
                panes.push(pane);
            }
        }
        panes
    }
}
