//! The commit dialog of another window, over a [`GitPanel`] of its own.
//!
//! The panel is never added to a dock: it works in the one repository it was made with,
//! so the editor's own panel keeps its repository while the dialog is open and after it.
//! It lives as long as the dialog, and as long as the commit or push the dialog started
//! still runs after the dialog closed.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui::{App, Entity, Window};
use project::git_store::Repository;
use workspace::{ModalLayer, Workspace};

use crate::commit_modal::CommitModal;
use crate::git_panel::GitPanel;

/// Detached panels whose commit or push still runs, and the message typed in a
/// cancelled dialog before its buffer loaded, keyed by work directory: the panel
/// is dropped with its dialog, so neither may live only in the panel.
/// A panel leaves when its work does; a draft leaves when a commit clears it.
#[derive(Default)]
struct DetachedPanels {
    alive: Vec<Entity<GitPanel>>,
    drafts: HashMap<String, String>,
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

/// Stashes a loading panel's typed draft by folder and forgets it if idle,
/// for a caller dismissing the dialog or dropping its window. Returns nothing;
/// the draft is consumed at the next load/merge decision or cleared on commit.
pub(crate) fn stash_draft_and_forget_idle(
    panel: &GitPanel,
    entity: &Entity<GitPanel>,
    cx: &mut App,
) {
    if panel.detached_repository.is_some() && panel.is_loading_commit_message() {
        let draft = panel.commit_message_buffer(cx).read(cx).text();
        let folder = panel.detached_repository.as_ref().map(|repository| {
            repository
                .read(cx)
                .work_directory_abs_path
                .to_string_lossy()
                .into_owned()
        });
        if let (Some(folder), false) = (folder, draft.trim().is_empty()) {
            keep_draft(folder, draft, cx);
        }
    }
    forget_self_idle(panel, entity, cx);
}

/// Forgets idle detached panels hosted in `layer` and stashes their loading
/// drafts, retaining panels whose commit or push still runs. Called when the
/// owning window or modal layer is dropped, which never dismisses the modal.
pub(crate) fn forget_idle_hosted_in(layer: &Entity<ModalLayer>, cx: &mut App) {
    if cx.try_global::<DetachedPanels>().is_none() {
        return;
    }
    let panels: Vec<Entity<GitPanel>> = cx.global_mut::<DetachedPanels>().alive.clone();
    for panel in panels {
        let hosted = panel.read_with(cx, |panel, _| {
            panel
                .remote_host
                .as_ref()
                .is_some_and(|(host, _)| host == layer)
        });
        if !hosted {
            continue;
        }
        panel.update(cx, |panel, cx| {
            stash_draft_and_forget_idle(panel, &cx.entity(), cx);
        });
    }
}

/// Clears any stashed draft for `work_directory` (on commit and on failed load).
pub(crate) fn clear_draft(work_directory: &str, cx: &mut App) {
    if cx.try_global::<DetachedPanels>().is_some() {
        cx.global_mut::<DetachedPanels>()
            .drafts
            .remove(work_directory);
    }
}

/// Drops the panel from the holder if it is idle, for a caller that already
/// holds the panel mutably. Identity comes from the entity it was updated through.
pub(crate) fn forget_self_idle(panel: &GitPanel, entity: &Entity<GitPanel>, cx: &mut App) {
    if panel.is_detached_idle() {
        forget_entity(entity, cx);
    }
}

/// Keeps a cancelled dialog's typed message for its folder, outside the panel
/// that the dialog took with it when it closed.
pub(crate) fn keep_draft(work_directory: String, text: String, cx: &mut App) {
    if cx.try_global::<DetachedPanels>().is_none() {
        cx.set_global(DetachedPanels::default());
    }
    cx.global_mut::<DetachedPanels>()
        .drafts
        .insert(work_directory, text);
}

/// The message kept for `work_directory`, a dialog cancelled before it loaded.
pub(crate) fn take_draft(work_directory: &str, cx: &mut App) -> Option<String> {
    if cx.try_global::<DetachedPanels>().is_none() {
        return None;
    }
    cx.global_mut::<DetachedPanels>()
        .drafts
        .remove(work_directory)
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
    panel.update(cx, |panel, _| {
        panel.remote_host = Some((modal_layer.clone(), window.window_handle()));
    });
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
