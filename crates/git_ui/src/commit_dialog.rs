//! The commit dialog of another window, over a [`GitPanel`] of its own.
//!
//! The panel is never added to a dock: it works in the one repository it was made with,
//! so the editor's own panel keeps its repository while the dialog is open and after it.
//! It lives as long as the dialog, and as long as the commit or push the dialog started
//! still runs after the dialog closed.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui::{App, Entity, Window};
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

/// Drops every held panel. Called when a detached panel is released, so a
/// window closed under its dialog cannot leak the holder.
pub(crate) fn forget_all_detached(cx: &mut App) {
    if cx.try_global::<DetachedPanels>().is_none() {
        return;
    }
    cx.global_mut::<DetachedPanels>().alive.clear();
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
/// keep mirroring until its commit or push finishes. The dialog shows at once; while
/// the panel's commit buffer is still loading its buttons stay disabled, and
/// [`CommitModal::follow_git_panel`] swaps in the loaded buffer with what was typed.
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
    let (workspace, panel) = editor_window
        .update(cx, |multi_workspace, editor_window, cx| {
            let workspace = multi_workspace.workspace().clone();
            let panel = workspace.update(cx, |workspace, cx| {
                GitPanel::new_detached(workspace, repository, editor_window, cx)
            });
            (workspace, panel)
        })
        .map_err(|error| {
            error.context("the editor window went away while its detached panel was made")
        })?;
    remember(&panel, cx);
    if modal_layer.read(cx).has_active_modal() {
        return Ok((workspace, panel));
    }
    CommitModal::open_in_layer(
        panel.clone(),
        folder,
        agent_working,
        &modal_layer,
        window,
        cx,
    );
    Ok((workspace, panel))
}
