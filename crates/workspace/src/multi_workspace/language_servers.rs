use std::time::Duration;

use gpui::{App, Entity};

use project::{lsp_store::PauseScope, project_settings::ProjectSettings};
use settings::Settings as _;

use super::MultiWorkspace;
use crate::Workspace;

pub(super) const BACKGROUND_LANGUAGE_SERVERS_CHECK_INTERVAL: Duration = Duration::from_secs(60);
/// How much longer the servers run that take long to load a project again: two hours by default.
pub(super) const SLOW_LANGUAGE_SERVER_TIMEOUT_FACTOR: u32 = 12;

pub(super) fn background_language_server_timeout(cx: &App) -> Option<Duration> {
    ProjectSettings::get_global(cx)
        .global_lsp_settings
        .background_timeout()
}

pub(super) fn resume_language_servers(workspace: &Entity<Workspace>, cx: &mut App) {
    let lsp_store = workspace.read(cx).project().read(cx).lsp_store();
    lsp_store.update(cx, |lsp_store, cx| lsp_store.resume_language_servers(cx));
}

pub(super) fn pause_language_servers(
    workspace: &Entity<Workspace>,
    scope: PauseScope,
    cx: &mut App,
) -> bool {
    let lsp_store = workspace.read(cx).project().read(cx).lsp_store();
    lsp_store.update(cx, |lsp_store, cx| {
        lsp_store.pause_language_servers(scope, cx)
    })
}

#[cfg(test)]
pub(crate) struct MemoryShortageForTest;

#[cfg(test)]
impl gpui::Global for MemoryShortageForTest {}

#[cfg(test)]
fn is_memory_short(cx: &App) -> bool {
    cx.has_global::<MemoryShortageForTest>()
}

/// Whether macOS itself reports that memory is short, as Activity Monitor shows in yellow or red.
#[cfg(all(target_os = "macos", not(test)))]
fn is_memory_short(_: &App) -> bool {
    const PRESSURE_WARNING: libc::c_int = 2;
    let mut level: libc::c_int = 0;
    let mut size = std::mem::size_of_val(&level);
    // SAFETY: the name is a C string, and `size` is the size of `level`, which the call fills.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    status == 0 && level >= PRESSURE_WARNING
}

#[cfg(all(not(target_os = "macos"), not(test)))]
fn is_memory_short(_: &App) -> bool {
    false
}

/// Stops the slow servers of background projects beyond the number that the settings allow, over
/// all windows. The projects that were shown last keep theirs, and nobody waits for a slow server
/// after a short look at other projects. While memory is short, the project that was left longest
/// ago loses its servers, one at a time until there is enough again.
pub(super) fn limit_slow_language_servers_in_background(cx: &mut App) {
    let Some(timeout) = background_language_server_timeout(cx) else {
        return;
    };
    let now = cx.background_executor().now();
    let limit = ProjectSettings::get_global(cx)
        .global_lsp_settings
        .max_slow_servers_in_background as usize;
    let mut hidden_projects = cx
        .windows()
        .into_iter()
        .filter_map(|window| window.downcast::<MultiWorkspace>())
        .filter_map(|window| window.read(cx).ok())
        .flat_map(|multi_workspace| &multi_workspace.held)
        .filter_map(|held| Some((held.hidden_since?, held.workspace.clone())))
        .collect::<Vec<_>>();
    hidden_projects.sort_by_key(|(hidden_since, _)| std::cmp::Reverse(*hidden_since));
    let slow_server_count = |workspace: &Entity<Workspace>, cx: &App| {
        let lsp_store = workspace.read(cx).project().read(cx).lsp_store();
        lsp_store.read(cx).slow_server_count()
    };
    let mut running = 0;
    for (hidden_since, workspace) in &hidden_projects {
        running += slow_server_count(workspace, cx);
        if running > limit && now.saturating_duration_since(*hidden_since) >= timeout {
            pause_language_servers(workspace, PauseScope::SlowServers, cx);
        }
    }

    if is_memory_short(cx) {
        for (hidden_since, workspace) in hidden_projects.iter().rev() {
            if now.saturating_duration_since(*hidden_since) >= timeout
                && slow_server_count(workspace, cx) > 0
                && pause_language_servers(workspace, PauseScope::SlowServers, cx)
            {
                break;
            }
        }
    }
}
