//! The commit dialog of another window, over a [`GitPanel`] of its own.
//!
//! The panel is never added to a dock: it works in the one repository it was made with,
//! so the editor's own panel keeps its repository while the dialog is open and after it.
//! It lives as long as the dialog, and as long as the commit or push the dialog started
//! still runs after the dialog closed.
//!
//! A detached panel's commit message draft is kept by [`GitPanel::forget_detached_draft`]
//! under its work directory in a process-wide holder; the next detached panel for the
//! same folder starts from it, and a successful commit clears it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui::{App, AsyncApp, Entity, PromptLevel, Task, Window};
use project::git_store::Repository;
use workspace::{ModalLayer, Workspace};

/// Forgets a detached panel when dropped while still armed, so a spawn that
/// ends before its dialog opened cannot leave the panel in the holder. The
/// forget goes through the windowless [`AsyncApp`]: the window that asked may
/// already be gone, which is exactly when the guard must still run.
struct ForgotOnDrop {
    panel: Entity<GitPanel>,
    async_cx: AsyncApp,
    armed: bool,
}

impl ForgotOnDrop {
    /// Runs the forget the drop would run, then disarms: used when the layer
    /// must be notified after the panel state is final, before this guard drops.
    fn forget_now(&mut self) {
        let panel = self.panel.clone();
        let async_cx = self.async_cx.clone();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            async_cx.update(|cx| forget_when_idle(&panel, cx))
        }));
        self.armed = false;
    }
}

impl Drop for ForgotOnDrop {
    fn drop(&mut self) {
        if self.armed {
            let panel = self.panel.clone();
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.async_cx.update(|cx| forget_when_idle(&panel, cx))
            })) {
                Ok(()) => {}
                Err(error) => {
                    log::error!(
                        "could not forget a detached panel when its opening was dropped: {error:?}"
                    );
                }
            }
        }
    }
}

use crate::commit_modal::CommitModal;
use crate::git_panel::GitPanel;

/// Detached panels whose commit or push still runs. A panel leaves when its work does.
#[derive(Default)]
struct DetachedPanels {
    alive: Vec<Entity<GitPanel>>,
}

impl gpui::Global for DetachedPanels {}

/// Drafts of detached panels, by work directory. A dialog cancelled or closed hands
/// its draft here, so reopening it for the same folder finds what was typed.
#[derive(Default)]
struct DetachedDrafts {
    by_work_directory: HashMap<std::sync::Arc<std::path::Path>, String>,
}

impl gpui::Global for DetachedDrafts {}

/// Keeps `panel` in the holder until its commit and push have finished.
pub(crate) fn remember(panel: &Entity<GitPanel>, cx: &mut App) {
    if cx.try_global::<DetachedPanels>().is_none() {
        cx.set_global(DetachedPanels::default());
    }
    let panels = cx.global_mut::<DetachedPanels>();
    if !panels.alive.iter().any(|held| held == panel) {
        panels.alive.push(panel.clone());
    }
}

/// Drops the panel from the holder if it is idle, for a caller that already
/// holds the panel mutably. Identity comes from the entity it was updated through.
pub(crate) fn forget_self_idle(panel: &GitPanel, entity: &Entity<GitPanel>, cx: &mut App) {
    if panel.is_detached_idle() {
        forget_entity(entity, cx);
    }
}

/// Drops the entity from the holder once it has no running commit or push.
pub(crate) fn forget_when_idle(panel: &Entity<GitPanel>, cx: &mut App) {
    if !panel.read(cx).is_detached_idle() {
        return;
    }
    forget_entity(panel, cx);
}

pub(crate) fn forget_entity(panel: &Entity<GitPanel>, cx: &mut App) {
    if cx.try_global::<DetachedPanels>().is_none() {
        return;
    }
    cx.global_mut::<DetachedPanels>()
        .alive
        .retain(|held| held != panel);
}

/// The draft a detached panel left for `work_directory`, if any.
pub(crate) fn detached_draft(
    work_directory: &std::sync::Arc<std::path::Path>,
    cx: &App,
) -> Option<String> {
    cx.try_global::<DetachedDrafts>()
        .and_then(|drafts| drafts.by_work_directory.get(work_directory))
        .cloned()
}

/// Remembers `text` as the draft of a detached panel for `work_directory`, or
/// forgets it when the field is blank.
pub(crate) fn remember_detached_draft(
    work_directory: std::sync::Arc<std::path::Path>,
    text: String,
    cx: &mut App,
) {
    if cx.try_global::<DetachedDrafts>().is_none() {
        cx.set_global(DetachedDrafts::default());
    }
    let drafts = cx.global_mut::<DetachedDrafts>();
    if text.trim().is_empty() {
        drafts.by_work_directory.remove(&work_directory);
    } else {
        drafts.by_work_directory.insert(work_directory, text);
    }
}

/// Clears the draft of `work_directory` after a successful commit.
pub(crate) fn forget_detached_draft(
    work_directory: &std::sync::Arc<std::path::Path>,
    cx: &mut App,
) {
    if cx.try_global::<DetachedDrafts>().is_none() {
        return;
    }
    cx.global_mut::<DetachedDrafts>()
        .by_work_directory
        .remove(work_directory);
}

/// Whether `panel` is still held, so its owner can keep mirroring its notes.
pub(crate) fn is_held(panel: &Entity<GitPanel>, cx: &App) -> bool {
    cx.try_global::<DetachedPanels>()
        .is_some_and(|panels| panels.alive.iter().any(|held| held == panel))
}

/// Opens the commit dialog for `repository` in `modal_layer` of the window that asked,
/// naming `folder` and, when `agent_working`, saying the agent may still change files.
/// Returns the editor workspace whose notes the dialog's failures stand on, so the
/// caller can mirror them over its own window, and the panel itself, so the caller can
/// keep mirroring until its commit or push finishes. A repository that is not scanned
/// yet is waited for before the dialog opens, so it never names another repository.
pub(crate) fn open_dialog(
    folder: PathBuf,
    agent_working: bool,
    repository: Entity<Repository>,
    modal_layer: Entity<ModalLayer>,
    still_valid: git_ui_core::CommitDialogStillValid,
    window: &mut Window,
    cx: &mut App,
) -> Result<(Entity<Workspace>, Entity<GitPanel>)> {
    let editor_window = workspace::last_used_workspace_window(cx)
        .context("no editor window is open to commit from")?;
    let repository_for_panel = repository.clone();
    let (workspace, panel) = editor_window
        .update(cx, |multi_workspace, editor_window, cx| {
            let workspace = multi_workspace.workspace().clone();
            let panel = workspace.update(cx, |workspace, cx| {
                GitPanel::new_detached(workspace, repository_for_panel, editor_window, cx)
            });
            (workspace, panel)
        })
        .map_err(|error| {
            error.context("the editor window went away while its detached panel was made")
        })?;
    remember(&panel, cx);
    let barrier = repository.update(cx, |repository, _cx| repository.barrier());
    let window_handle = window.window_handle();
    let panel_for_task = panel.clone();
    // Forgets the panel when the spawn ends without the dialog opening, so a
    // window closed mid-load cannot leave it in the holder forever. The guard
    // moves into the spawn; it is disarmed once the dialog opened.
    let async_cx = cx.to_async();
    let modal_layer_for_notify = modal_layer.clone();
    let panel_for_drop = panel.clone();
    let forget_on_drop = ForgotOnDrop {
        panel: panel_for_drop,
        async_cx,
        armed: true,
    };
    let task: Task<anyhow::Result<()>> = window.spawn(cx, async move |cx| {
        let mut forget_guard = forget_on_drop;
        let result: Result<()> = async {
            barrier
                .await
                .map_err(|error| anyhow::anyhow!("the repository scan was cancelled: {error}"))?;
            // A fresh panel loads its commit message buffer in the background;
            // opening before it lands would make the first Commit a no-op. The
            // load itself is bounded: a superseded or cancelled load must not
            // keep the panel in the holder forever.
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            while panel_for_task.read_with(cx, |panel, _cx| panel.is_loading_commit_message()) {
                if std::time::Instant::now() >= deadline {
                    panel_for_task.update(cx, |panel, cx| panel.finish_loading_for_detached(cx));
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
            // Asked again after every wait, immediately before the modal is shown:
            // the user may have switched sessions while the scan or the buffer
            // load ran, and the dialog must not take the keyboard from there.
            let still_valid_now = cx.update(|_window, cx| still_valid(cx)).unwrap_or(false);
            if !still_valid_now {
                // Forget first, and only disarm when the panel is actually gone:
                // forget_when_idle is a no-op while the panel is not idle.
                let forgotten = cx
                    .update(|_window, cx| {
                        forget_when_idle(&panel_for_task, cx);
                        !is_held(&panel_for_task, cx)
                    })
                    .unwrap_or(false);
                if forgotten {
                    forget_guard.armed = false;
                } else {
                    log::error!("could not forget a detached panel whose opening was aborted");
                }
                if forget_guard.armed {
                    forget_guard.forget_now();
                }
                modal_layer_for_notify.update(cx, |_layer, cx| cx.notify());
                return anyhow::Ok(());
            }
            cx.update(|window, cx| {
                CommitModal::open_in_layer(
                    panel_for_task.clone(),
                    folder.clone(),
                    agent_working,
                    &modal_layer,
                    window,
                    cx,
                );
            })?;
            forget_guard.armed = false;
            anyhow::Ok(())
        }
        .await;
        if let Err(error) = result {
            log::error!("could not open the commit dialog: {error:#}");
            // Forget the panel first, then tell the user over the window that asked.
            let forgotten = cx
                .update(|_window, cx| {
                    forget_when_idle(&panel_for_task, cx);
                    !is_held(&panel_for_task, cx)
                })
                .unwrap_or(false);
            if forgotten {
                forget_guard.armed = false;
            } else {
                log::error!("could not forget a detached panel whose dialog did not open");
            }
            if let Ok(prompt) = window_handle.update(cx, |_, window, cx| {
                window.prompt(
                    PromptLevel::Critical,
                    "Could not open the commit dialog",
                    Some(&format!("{error:#}")),
                    &["OK"],
                    cx,
                )
            }) {
                prompt.await.ok();
            }
            if forget_guard.armed {
                forget_guard.forget_now();
            }
            modal_layer_for_notify.update(cx, |_layer, cx| cx.notify());
        }
        anyhow::Ok(())
    });
    task.detach();
    Ok((workspace, panel))
}

/// Prompt shown over the caller's window when no dialog can be opened.
pub(crate) fn prompt_no_editor(window: &mut Window, cx: &mut App, error: &anyhow::Error) {
    let answer = window.prompt(
        PromptLevel::Critical,
        "Could not open the commit dialog",
        Some(&format!("{error:#}")),
        &["OK"],
        cx,
    );
    cx.spawn(async move |_| {
        answer.await.ok();
    })
    .detach();
}
