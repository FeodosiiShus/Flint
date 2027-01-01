use std::{sync::Arc, time::Duration};

use gpui::Context;
use language::BinaryStatus;
use lsp::{LanguageServer, LanguageServerId};
use util::ResultExt as _;

use super::*;

/// How often a server may exit by itself within one window before Flint leaves it
/// stopped instead of starting it again.
const MAX_UNEXPECTED_EXITS: usize = 3;
const EXIT_WINDOW: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RestartDecision {
    /// Start the server again after this wait.
    RestartAfter(Duration),
    /// The tries are spent: leave it stopped and say why.
    StayStopped,
}

/// When the unexpected exits of one server happened, and the waits between its restarts.
#[derive(Debug, Default)]
pub(super) struct UnexpectedExits {
    at: Vec<std::time::Instant>,
}

impl UnexpectedExits {
    fn record(&mut self, now: std::time::Instant) -> RestartDecision {
        self.at.retain(|at| now.duration_since(*at) < EXIT_WINDOW);
        self.at.push(now);
        if self.at.len() > MAX_UNEXPECTED_EXITS {
            return RestartDecision::StayStopped;
        }
        let shift = (self.at.len() - 1).min(3) as u32;
        RestartDecision::RestartAfter(Duration::from_secs(1_u64 << shift))
    }
}

impl LocalLspStore {
    /// Watch a running server's process. When it exits by itself, forget it — so no
    /// request goes to a dead server — and either start it again or, once its tries
    /// are spent, leave it stopped with the reason where its state is shown.
    /// A server Flint stopped itself never reaches here: it is already forgotten.
    pub(super) fn watch_for_exit(
        &mut self,
        server_id: LanguageServerId,
        server: Arc<LanguageServer>,
        cx: &mut Context<LspStore>,
    ) {
        let on_exit = server.on_exit();
        let this = self.weak.clone();
        cx.spawn(async move |_, cx| {
            // The channel closing without a reason means the server is gone for
            // good (its own drop closed every sender); nothing is lost then.
            let Some(reason) = on_exit.recv().await.ok() else {
                return;
            };
            let mut cx = cx.clone();
            // A vanished store (window closed) has nobody left to restart for;
            // log it instead of swallowing it silently.
            this.update(&mut cx, |lsp_store, cx| {
                lsp_store.handle_unexpected_exit(server_id, reason, cx);
            })
            .log_err();
        })
        .detach();
    }
}

impl LspStore {
    fn handle_unexpected_exit(
        &mut self,
        server_id: LanguageServerId,
        reason: String,
        cx: &mut Context<LspStore>,
    ) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        // Stale watcher: this id was already replaced, stopped by the user, or quit.
        if !local.language_servers.contains_key(&server_id) {
            return;
        }
        let name = local
            .language_server_ids
            .iter()
            .find(|(_, state)| state.id == server_id)
            .map(|(seed, _)| seed.name.clone());
        // The buffers this server was serving, recorded now: the stop below
        // forgets the server but leaves these ids, and a stop for one of
        // them during the backoff must cancel only this restart.
        let served_buffer_ids: HashSet<text::BufferId> = local
            .buffers_opened_in_servers
            .iter()
            .filter_map(|(buffer_id, server_ids)| {
                server_ids.contains(&server_id).then_some(*buffer_id)
            })
            .collect();
        // Keyed by name: a restart gets a new server id, so an id would never
        // accumulate the exits that spend the restart tries.
        let decision = match &name {
            Some(name) => Some(
                local
                    .unexpected_exits
                    .entry(name.clone())
                    .or_default()
                    .record(cx.background_executor().now()),
            ),
            None => None,
        };
        // Forget the dead server first, so nothing writes to it while it restarts.
        // The stop task reports `Stopped` when it finishes, so the status below is
        // set in the task that follows it, not here.
        let mut ids = BTreeSet::default();
        ids.insert(server_id);
        local.lsp_tree.remove_nodes(&ids);
        let stop_task = self.stop_local_language_server(server_id, cx);

        match decision {
            None => return,
            Some(RestartDecision::RestartAfter(delay)) => {
                let Some(name) = &name else { return };
                log::warn!(
                    "language server {name} (id {server_id}) {reason}; restarting it in {delay:?}"
                );
                let name = name.clone();
                if let Some(local) = self.as_local_mut() {
                    local
                        .pending_restarts
                        .insert(server_id, (name.clone(), served_buffer_ids));
                }
                cx.spawn(async move |lsp_store, cx| {
                    stop_task.await;
                    // Announce the wait only if this restart is still the
                    // pending one and no server for the name was started in
                    // the meantime (a manual restart): a late `Starting`
                    // would otherwise cover the running server's own status.
                    lsp_store
                        .update(cx, |lsp_store, _cx| {
                            if let Some(local) = lsp_store.as_local_mut()
                                && local.pending_restarts.contains_key(&server_id)
                                && !local.has_server_named(&name)
                            {
                                local.update_binary_status(name.clone(), BinaryStatus::Starting);
                            }
                        })
                        .log_err();
                    cx.background_executor().timer(delay).await;
                    // Re-collect now: buffers opened during the wait also need the
                    // server, and already-open buffers have refcount >= 1, so only
                    // `ignore_refcounts: true` (as a manual restart passes) runs the
                    // walk that starts the new server for them.
                    lsp_store
                        .update(cx, |lsp_store, cx| {
                            // Taking the pending record is also the cleanup:
                            // a user stop during the wait already removed it.
                            let took_pending = lsp_store.as_local_mut().is_some_and(|local| {
                                local.pending_restarts.remove(&server_id).is_some()
                            });
                            // The wait is over without a restart taking over
                            // for this name: whatever stopped or skipped it
                            // (a user stop, all servers stopped, paused, or
                            // no buffers left) must not leave the announced
                            // `Starting` standing with no row behind it.
                            if let Some(local) = lsp_store.as_local_mut()
                                && !local.has_server_named(&name)
                            {
                                local.update_binary_status(name.clone(), BinaryStatus::Stopped);
                            }
                            if took_pending
                                && let Some(local) = lsp_store.as_local_mut()
                                && !local.has_server_named(&name)
                                && !local.all_language_servers_stopped
                                && !local.language_servers_paused
                                && !local.stopped_language_servers.contains(&name)
                            {
                                let buffers: Vec<_> =
                                    lsp_store.buffer_store.read(cx).buffers().collect();
                                for buffer in buffers {
                                    lsp_store.register_buffer_with_language_servers(
                                        &buffer,
                                        HashSet::default(),
                                        true,
                                        cx,
                                    );
                                }
                            }
                        })
                        .log_err();
                })
                .detach();
            }
            Some(RestartDecision::StayStopped) => {
                let Some(name) = &name else { return };
                log::error!(
                    "language server {name} (id {server_id}) {reason}; \
                     not restarting it automatically after {MAX_UNEXPECTED_EXITS} exits"
                );
                let name = name.clone();
                cx.spawn(async move |lsp_store, cx| {
                    stop_task.await;
                    lsp_store
                        .update(cx, |lsp_store, cx| {
                            // A manual restart in the meantime cleared this
                            // exit's record and started a new server; writing
                            // `Failed` and re-suppressing the name now would
                            // strand that running server. Apply only while
                            // this exit is still the recorded one.
                            if let Some(local) = lsp_store.as_local_mut()
                                && local.unexpected_exits.contains_key(&name)
                                && !local.has_server_named(&name)
                            {
                                local.stopped_language_servers.insert(name.clone());
                                local.update_binary_status(
                                    name.clone(),
                                    BinaryStatus::Failed {
                                        error: format!("{name} {reason}"),
                                    },
                                );
                            }
                            cx.notify();
                        })
                        .log_err();
                })
                .detach();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{MAX_UNEXPECTED_EXITS, RestartDecision, UnexpectedExits};

    #[test]
    fn restarts_with_growing_waits_then_stays_stopped() {
        let mut exits = UnexpectedExits::default();
        let now = Instant::now();
        assert_eq!(
            exits.record(now),
            RestartDecision::RestartAfter(std::time::Duration::from_secs(1))
        );
        assert_eq!(
            exits.record(now),
            RestartDecision::RestartAfter(std::time::Duration::from_secs(2))
        );
        assert_eq!(
            exits.record(now),
            RestartDecision::RestartAfter(std::time::Duration::from_secs(4))
        );
        assert_eq!(exits.record(now), RestartDecision::StayStopped);
        assert_eq!(exits.at.len(), MAX_UNEXPECTED_EXITS + 1);
    }

    #[test]
    fn exits_older_than_the_window_no_longer_count() {
        let mut exits = UnexpectedExits::default();
        let start = Instant::now();
        for _ in 0..=MAX_UNEXPECTED_EXITS {
            exits.record(start);
        }
        let later = start + std::time::Duration::from_secs(5 * 60 + 1);
        assert_eq!(
            exits.record(later),
            RestartDecision::RestartAfter(std::time::Duration::from_secs(1))
        );
    }
}
