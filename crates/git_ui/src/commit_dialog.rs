//! The commit dialog of another window, over a [`GitPanel`] of its own.
//!
//! The panel is never added to a dock: it works in the one repository it was made with,
//! so the editor's own panel keeps its repository while the dialog is open and after it.
//! It lives as long as the dialog, and as long as the commit or push the dialog started
//! still runs after the dialog closed.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui::{App, Entity, PromptLevel, Window};
use project::git_store::Repository;
use workspace::{ModalLayer, Workspace};

use crate::commit_modal::CommitModal;
use crate::git_panel::GitPanel;

/// Detached panels whose commit or push still runs. A panel leaves when its work does.
#[derive(Default)]
struct DetachedPanels {
    alive: Vec<Entity<GitPanel>>,
}

impl gpui::Global for DetachedPanels {}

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

fn forget_entity(panel: &Entity<GitPanel>, cx: &mut App) {
    if cx.try_global::<DetachedPanels>().is_none() {
        return;
    }
    cx.global_mut::<DetachedPanels>()
        .alive
        .retain(|held| held != panel);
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
    window
        .spawn(cx, async move |cx| {
            let result: Result<()> = async {
                barrier.await.map_err(|error| {
                    anyhow::anyhow!("the repository scan was cancelled: {error}")
                })?;
                // A fresh panel loads its commit message buffer in the background;
                // opening before it lands would make the first Commit a no-op.
                while panel_for_task.read_with(cx, |panel, _cx| panel.is_detached_buffer_loading())
                {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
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
                anyhow::Ok(())
            }
            .await;
            if let Err(error) = result {
                log::error!("could not open the commit dialog: {error:#}");
                // Forget the panel first, then tell the user over the window that asked.
                if let Err(error) = cx.update(|_window, cx| forget_when_idle(&panel_for_task, cx)) {
                    log::error!(
                        "could not forget a detached panel whose dialog did not open: {error:#}"
                    );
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
            }
            anyhow::Ok(())
        })
        .detach();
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
