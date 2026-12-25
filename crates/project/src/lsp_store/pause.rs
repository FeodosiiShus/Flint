use std::{sync::Arc, time::Duration};

use collections::{BTreeSet, HashMap, HashSet};
use gpui::{Context, Entity, Task};
use language::{BinaryStatus, Buffer, CachedLspAdapter, File as _};
use lsp::{LanguageServerId, LanguageServerName};
use settings::WorktreeId;
use util::ResultExt as _;
use worktree::{File, PathChange, UpdatedEntriesSet};

use super::{LanguageServerState, LspStore, LspStoreEvent, file_path_to_lsp_url};
use crate::ProjectPath;

/// How long a server of a project that is shown again has to be idle before the files that it did
/// not report lose the diagnostics that were kept for them.
const STALE_DIAGNOSTICS_TIMEOUT: Duration = Duration::from_secs(30);
/// How long such a server has to be idle before its diagnostics count as complete. Between two
/// steps of loading a project rust-analyzer is idle for up to half a second.
const COMPLETE_DIAGNOSTICS_DELAY: Duration = Duration::from_secs(3);
const IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// How long a server may load the project before the user is told that it takes unusually long.
const UNUSUAL_LOADING_TIME: Duration = Duration::from_secs(10 * 60);
const SERVER_START_POLL_INTERVAL: Duration = Duration::from_millis(100);
const SERVER_START_TIMEOUT: Duration = Duration::from_secs(15);

/// Files that an agent changes are followed by more changes, so the servers are stopped in a pause.
const FILE_CHANGES_PAUSE: Duration = Duration::from_secs(30);
/// Agents can work without a pause for hours, and background projects must not hold memory then.
const LONGEST_WAIT_FOR_FILE_CHANGES: Duration = Duration::from_secs(5 * 60);

/// Servers that need minutes to load a large project again.
const SLOW_SERVERS: &[&str] = &["rust-analyzer", "jdtls", "roslyn"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseScope {
    /// Leaves out the servers that take long to start again.
    FastServers,
    SlowServers,
    AllServers,
}

impl PauseScope {
    fn includes(self, name: &LanguageServerName) -> bool {
        match self {
            Self::FastServers => !SLOW_SERVERS.contains(&name.0.as_ref()),
            Self::SlowServers => SLOW_SERVERS.contains(&name.0.as_ref()),
            Self::AllServers => true,
        }
    }
}

/// What is known about the diagnostics that were kept while a project was in the background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaleDiagnostics {
    /// The servers check the files again.
    Checking,
    /// A server failed to start, exited or has not finished for a long time.
    Unanswered,
}

pub(super) struct HeldDiagnostics {
    adapter: Arc<CachedLspAdapter>,
    diagnostics: lsp::PublishDiagnosticsParams,
}

impl LspStore {
    /// How many servers run that take long to load a project and hold most of the memory.
    pub fn slow_server_count(&self) -> usize {
        self.local
            .language_server_ids
            .iter()
            .filter(|(seed, _)| PauseScope::SlowServers.includes(&seed.name))
            .map(|(_, state)| state.id)
            .collect::<HashSet<_>>()
            .len()
    }

    pub(super) fn note_file_changes(
        &mut self,
        worktree_id: WorktreeId,
        changes: &UpdatedEntriesSet,
        cx: &Context<Self>,
    ) {
        let Some(worktree) = self
            .worktree_store
            .read(cx)
            .worktree_for_id(worktree_id, cx)
        else {
            return;
        };
        let worktree = worktree.read(cx);
        let has_changes = changes.iter().any(|(path, _, change)| {
            *change != PathChange::Loaded
                && worktree
                    .entry_for_path(path)
                    .is_none_or(|entry| !entry.is_ignored)
        });
        if has_changes {
            self.files_changed_at = Some(cx.background_executor().now());
        }
    }

    fn waits_for_file_changes(&mut self, cx: &Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let is_changing = self.files_changed_at.is_some_and(|changed_at| {
            now.saturating_duration_since(changed_at) < FILE_CHANGES_PAUSE
        });
        if !is_changing {
            return false;
        }
        let postponed_at = *self.pause_postponed_at.get_or_insert(now);
        now.saturating_duration_since(postponed_at) < LONGEST_WAIT_FOR_FILE_CHANGES
    }

    pub fn language_servers_paused(&self) -> bool {
        self.local.language_servers_paused
    }

    /// Whether some of the diagnostics come from before the servers were paused and are not
    /// confirmed yet, `None` if all are up to date.
    pub fn stale_diagnostics(&self) -> Option<StaleDiagnostics> {
        if self.stale_diagnostic_paths.is_empty() {
            None
        } else if self
            .stale_diagnostic_paths
            .keys()
            .any(|server_id| self.unanswering_servers.contains(server_id))
        {
            Some(StaleDiagnostics::Unanswered)
        } else {
            Some(StaleDiagnostics::Checking)
        }
    }

    /// Stops the language servers of a project nobody looks at and keeps their diagnostics.
    /// Nothing starts a server until [`Self::resume_language_servers`]. Returns `false` and does
    /// nothing while one of the servers works or a file has unsaved changes.
    pub fn pause_language_servers(&mut self, scope: PauseScope, cx: &mut Context<Self>) -> bool {
        let paused_server_ids = self
            .local
            .language_server_ids
            .iter()
            .filter(|(seed, _)| scope.includes(&seed.name))
            .map(|(seed, state)| (seed.clone(), state.id))
            .collect::<HashMap<_, _>>();
        if self.local.language_servers_paused && paused_server_ids.is_empty() {
            return true;
        }
        let server_ids = paused_server_ids.values().copied().collect::<BTreeSet<_>>();
        if !server_ids.is_empty()
            && (self.waits_for_file_changes(cx) || self.is_busy(&server_ids, cx))
        {
            return false;
        }
        self.pause_postponed_at = None;
        self.local.language_servers_paused = true;
        self._confirm_stale_diagnostics = Task::ready(());
        self.deferred_diagnostics_pulls.clear();
        self.held_diagnostics
            .retain(|server_id, _| !server_ids.contains(server_id));
        self.unanswering_servers.clear();
        self.loading_servers.clear();
        self.local
            .language_server_ids
            .retain(|_, state| !server_ids.contains(&state.id));
        self.local.paused_server_ids.extend(paused_server_ids);
        self.local.lsp_tree.remove_nodes(&server_ids);

        self.buffer_store.update(cx, |buffer_store, cx| {
            for buffer in buffer_store.buffers() {
                buffer.update(cx, |buffer, cx| {
                    for server_id in &server_ids {
                        buffer.set_completion_triggers(*server_id, Default::default(), cx);
                    }
                });
            }
        });
        for (buffer_id, snapshots) in &mut self.local.buffer_snapshots {
            for server_id in &server_ids {
                if let Some(snapshots) = snapshots.remove(server_id) {
                    self.local
                        .paused_buffer_snapshots
                        .entry(*buffer_id)
                        .or_default()
                        .insert(*server_id, snapshots);
                }
            }
        }

        for (worktree_id, summaries) in &self.diagnostic_summaries {
            for (path, summaries_by_server_id) in summaries {
                for server_id in summaries_by_server_id.keys() {
                    if server_ids.contains(server_id) {
                        self.stale_diagnostic_paths
                            .entry(*server_id)
                            .or_default()
                            .insert(ProjectPath {
                                worktree_id: *worktree_id,
                                path: path.clone(),
                            });
                    }
                }
            }
        }

        for server_id in server_ids {
            let (server_state, name) = self.take_local_language_server(server_id);
            // The ID is used again, so the removal is reported now and not when the process is
            // gone, which can be after the next server has started.
            cx.emit(LspStoreEvent::LanguageServerRemoved(server_id));
            if let Some(name) = name {
                log::info!("stopping language server {name} of a project in the background");
                self.local
                    .update_binary_status(name.clone(), BinaryStatus::Stopped);
                cx.spawn(async move |_, cx| {
                    Self::shutdown_language_server(server_state, name, cx).await;
                })
                .detach();
            }
        }
        cx.notify();
        true
    }

    /// Starts the servers of the open files again. The kept diagnostics stay until the servers
    /// report the files anew.
    pub fn resume_language_servers(&mut self, cx: &mut Context<Self>) {
        if !self.local.language_servers_paused {
            return;
        }
        self.local.language_servers_paused = false;
        self.pause_postponed_at = None;
        let buffers = self.buffer_store.read(cx).buffers().collect::<Vec<_>>();
        for buffer in buffers {
            let buffer_id = buffer.read(cx).remote_id();
            if self.local.registered_buffers.contains_key(&buffer_id) {
                self.local.partially_registered_buffers.remove(&buffer_id);
                self.local
                    .register_buffer_with_language_servers(&buffer, HashSet::default(), cx);
            }
        }
        self.loading_servers = self.stale_diagnostic_paths.keys().copied().collect();
        self.confirm_stale_diagnostics_when_idle(cx);
        cx.notify();
    }

    fn confirm_stale_diagnostics_when_idle(&mut self, cx: &mut Context<Self>) {
        self._confirm_stale_diagnostics = cx.spawn(async move |lsp_store, cx| {
            let mut idle_times = HashMap::<LanguageServerId, Duration>::default();
            let mut waited = Duration::ZERO;
            loop {
                cx.background_executor().timer(IDLE_CHECK_INTERVAL).await;
                waited += IDLE_CHECK_INTERVAL;
                let Ok(all_confirmed) = lsp_store.update(cx, |lsp_store, cx| {
                    lsp_store.confirm_diagnostics_of_idle_servers(&mut idle_times, waited, cx)
                }) else {
                    return;
                };
                if all_confirmed {
                    return;
                }
            }
        });
    }

    /// Resumes paused servers for work that needs them although the project stays in the
    /// background, such as formatting on an automatic save, and waits until they run.
    pub(super) fn wake_language_servers(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if !self.local.language_servers_paused {
            return Task::ready(());
        }
        self.resume_language_servers(cx);
        cx.spawn(async move |lsp_store, cx| {
            let mut waited = Duration::ZERO;
            while waited < SERVER_START_TIMEOUT {
                let starting = lsp_store
                    .read_with(cx, |lsp_store, _| lsp_store.are_servers_starting())
                    .unwrap_or(false);
                if !starting {
                    return;
                }
                cx.background_executor()
                    .timer(SERVER_START_POLL_INTERVAL)
                    .await;
                waited += SERVER_START_POLL_INTERVAL;
            }
            log::warn!("language servers did not start within {SERVER_START_TIMEOUT:?}");
        })
    }

    pub(super) fn confirm_diagnostics(
        &mut self,
        server_id: LanguageServerId,
        path: &ProjectPath,
        cx: &mut Context<Self>,
    ) {
        if let Some(paths) = self.stale_diagnostic_paths.get_mut(&server_id)
            && paths.remove(path)
            && paths.is_empty()
        {
            self.stale_diagnostic_paths.remove(&server_id);
            self.unanswering_servers.remove(&server_id);
            cx.notify();
        }
    }

    /// Applies what a server published, unless it replaces diagnostics that were kept for the
    /// file while the server still loads the project: the first lists are incomplete then, and
    /// problems would vanish and come back. Text that the user types is always checked at once.
    pub(super) fn receive_published_diagnostics(
        &mut self,
        server_id: LanguageServerId,
        adapter: Arc<CachedLspAdapter>,
        diagnostics: lsp::PublishDiagnosticsParams,
        cx: &mut Context<Self>,
    ) {
        let uri = diagnostics.uri.clone();
        if self.replaces_stale_diagnostics(server_id, &uri, cx) {
            self.held_diagnostics.entry(server_id).or_default().insert(
                uri,
                HeldDiagnostics {
                    adapter,
                    diagnostics,
                },
            );
            return;
        }
        if let Some(held) = self.held_diagnostics.get_mut(&server_id) {
            held.remove(&uri);
        }
        self.apply_published_diagnostics(server_id, &adapter, diagnostics, cx);
    }

    /// Whether the answer to a diagnostics request is ignored, because it would replace what was
    /// kept for the file and the server is known to answer before it has loaded the project. It is
    /// asked again once it has.
    pub(super) fn answers_too_early(
        &self,
        server_id: LanguageServerId,
        buffer: &Entity<Buffer>,
        cx: &Context<Self>,
    ) -> bool {
        self.loading_servers.contains(&server_id)
            && self
                .language_server_statuses
                .get(&server_id)
                .is_some_and(|status| PauseScope::SlowServers.includes(&status.name))
            && File::from_dyn(buffer.read(cx).file())
                .and_then(|file| file_path_to_lsp_url(&file.as_local()?.abs_path(cx)).log_err())
                .is_some_and(|uri| self.replaces_stale_diagnostics(server_id, &uri, cx))
    }

    fn replaces_stale_diagnostics(
        &self,
        server_id: LanguageServerId,
        uri: &lsp::Uri,
        cx: &Context<Self>,
    ) -> bool {
        let Some(paths) = self.stale_diagnostic_paths.get(&server_id) else {
            return false;
        };
        let Some((worktree, path)) = uri
            .to_file_path()
            .ok()
            .and_then(|abs_path| self.worktree_store.read(cx).find_worktree(&abs_path, cx))
        else {
            return false;
        };
        let path = ProjectPath {
            worktree_id: worktree.read(cx).id(),
            path,
        };
        let is_edited = self
            .buffer_store
            .read(cx)
            .get_by_path(&path)
            .is_some_and(|buffer| buffer.read(cx).is_dirty());
        paths.contains(&path) && !is_edited
    }

    fn are_servers_starting(&self) -> bool {
        self.local.server_activation.is_probing()
            || self
                .local
                .language_servers
                .values()
                .any(|state| matches!(state, LanguageServerState::Starting { .. }))
    }

    fn is_server_working(&self, server_id: LanguageServerId) -> bool {
        matches!(
            self.local.language_servers.get(&server_id),
            Some(LanguageServerState::Starting { .. })
        ) || self
            .language_server_statuses
            .get(&server_id)
            .is_some_and(|status| !status.pending_work.is_empty())
    }

    fn is_busy(&self, server_ids: &BTreeSet<LanguageServerId>, cx: &Context<Self>) -> bool {
        self.local.server_activation.is_probing()
            || !self.local.buffers_being_formatted.is_empty()
            || server_ids.iter().any(|server_id| {
                self.is_server_working(*server_id)
                    || self
                        .local
                        .running_language_server_for_id(*server_id)
                        .is_some_and(|server| server.has_unanswered_requests())
            })
            || self
                .buffer_store
                .read(cx)
                .buffers()
                .any(|buffer| buffer.read(cx).is_dirty())
    }

    /// Shows the diagnostics that were held back for servers that are idle now, and drops the kept
    /// ones that such servers have not reported again. Returns whether nothing is left to do.
    fn confirm_diagnostics_of_idle_servers(
        &mut self,
        idle_times: &mut HashMap<LanguageServerId, Duration>,
        waited: Duration,
        cx: &mut Context<Self>,
    ) -> bool {
        let server_ids = self
            .stale_diagnostic_paths
            .keys()
            .chain(self.held_diagnostics.keys())
            .copied()
            .collect::<BTreeSet<_>>();
        for server_id in server_ids {
            let idle_time = idle_times.entry(server_id).or_default();
            if self.is_server_working(server_id) {
                *idle_time = Duration::ZERO;
                if waited >= UNUSUAL_LOADING_TIME && self.unanswering_servers.insert(server_id) {
                    cx.notify();
                }
                continue;
            }
            *idle_time += IDLE_CHECK_INTERVAL;
            let idle_time = *idle_time;
            if idle_time >= COMPLETE_DIAGNOSTICS_DELAY {
                if self.loading_servers.remove(&server_id) {
                    drop(self.pull_document_diagnostics_for_server(server_id, None, cx));
                }
                for held in self
                    .held_diagnostics
                    .remove(&server_id)
                    .unwrap_or_default()
                    .into_values()
                {
                    self.apply_published_diagnostics(
                        server_id,
                        &held.adapter,
                        held.diagnostics,
                        cx,
                    );
                }
            }
            if idle_time >= STALE_DIAGNOSTICS_TIMEOUT {
                if self.has_failed(server_id) {
                    if self.unanswering_servers.insert(server_id) {
                        cx.notify();
                    }
                } else {
                    self.drop_stale_diagnostics(server_id, cx);
                }
            }
        }
        // Nothing more comes from a server that failed; restarting it drops what was kept.
        let all_confirmed = self.held_diagnostics.is_empty()
            && self.stale_diagnostic_paths.keys().all(|server_id| {
                self.has_failed(*server_id) && self.unanswering_servers.contains(server_id)
            });
        if all_confirmed {
            self.local.paused_server_ids.clear();
        }
        all_confirmed
    }

    /// Whether the server was started for the project and is gone. A server that no open file
    /// needs any more was not started and did not fail.
    fn has_failed(&self, server_id: LanguageServerId) -> bool {
        match self.local.language_servers.get(&server_id) {
            Some(LanguageServerState::Running { server, .. }) => !server.is_connected(),
            Some(LanguageServerState::Starting { .. }) => false,
            None => !self
                .local
                .paused_server_ids
                .values()
                .any(|paused_server_id| *paused_server_id == server_id),
        }
    }

    /// Restarted servers get new IDs, so nothing would ever replace what was kept for those that
    /// failed.
    pub(super) fn drop_diagnostics_of_failed_servers(&mut self, cx: &mut Context<Self>) {
        let failed = self
            .stale_diagnostic_paths
            .keys()
            .copied()
            .filter(|server_id| self.has_failed(*server_id))
            .collect::<Vec<_>>();
        for server_id in failed {
            self.drop_stale_diagnostics(server_id, cx);
        }
    }

    fn drop_stale_diagnostics(&mut self, server_id: LanguageServerId, cx: &mut Context<Self>) {
        self.unanswering_servers.remove(&server_id);
        for path in self
            .stale_diagnostic_paths
            .remove(&server_id)
            .unwrap_or_default()
        {
            let abs_path = self
                .worktree_store
                .read(cx)
                .worktree_for_id(path.worktree_id, cx)
                .map(|worktree| worktree.read(cx).absolutize(&path.path));
            if let Some(abs_path) = abs_path {
                self.clear_path_diagnostics_for_servers(
                    abs_path,
                    vec![server_id],
                    |_, _, _| false,
                    cx,
                );
            }
        }
        cx.notify();
    }
}
