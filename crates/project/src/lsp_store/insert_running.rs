use std::sync::Arc;

use collections::BTreeSet;
use gpui::Context;
use language::{BinaryStatus, CachedLspAdapter, LanguageName};
use lsp::{LanguageServer, LanguageServerId, Uri};
use parking_lot::Mutex;

use super::*;

impl LspStore {
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub(super) fn insert_newly_running_language_server(
        &mut self,
        adapter: Arc<CachedLspAdapter>,
        language_server: Arc<LanguageServer>,
        server_id: LanguageServerId,
        key: LanguageServerSeed,
        language_name: LanguageName,
        workspace_folders: Arc<Mutex<BTreeSet<Uri>>>,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        // Store the server only if some worktree's seed still maps to this id.
        // Seeds are per worktree, and a starting server can be shared: closing
        // the worktree that started it removes its seed but keeps the server
        // for the worktrees that joined it, so a missing `key` alone does not
        // mean the server was removed. Only when no seed maps to `server_id`
        // was it removed while starting (stopped, paused, or every worktree
        // using it closed): resurrecting it would leave a ghost `Running`
        // entry after `LanguageServerRemoved` was emitted. Returning drops
        // our clone of the server, and whoever awaits the startup task
        // shuts the process down.
        if !local
            .language_server_ids
            .values()
            .any(|state| state.id == server_id)
        {
            return;
        }

        // Update language_servers collection with Running variant of LanguageServerState
        // indicating that the server is up and running and ready
        let workspace_folders = workspace_folders.lock().clone();
        language_server.set_workspace_folders(workspace_folders);
        let server_capabilities = language_server.capabilities();
        local
            .initial_server_capabilities
            .insert(server_id, server_capabilities.clone());

        let workspace_diagnostics_refresh_tasks = server_capabilities
            .diagnostic_provider
            .clone()
            .and_then(|provider| {
                let workspace_refresher =
                    lsp_workspace_diagnostics_refresh(None, provider, language_server.clone(), cx)?;

                Some((None, workspace_refresher))
            })
            .into_iter()
            .collect();
        local.language_servers.insert(
            server_id,
            LanguageServerState::Running {
                workspace_diagnostics_refresh_tasks,
                adapter: adapter.clone(),
                server: language_server.clone(),
                simulate_disk_based_diagnostics_completion: None,
            },
        );
        local.update_binary_status(adapter.name(), BinaryStatus::None);
        if let Some(file_ops_caps) = language_server
            .capabilities()
            .workspace
            .as_ref()
            .and_then(|ws| ws.file_operations.as_ref())
        {
            let did_rename_caps = file_ops_caps.did_rename.as_ref();
            let will_rename_caps = file_ops_caps.will_rename.as_ref();
            if did_rename_caps.or(will_rename_caps).is_some() {
                let watcher = RenamePathsWatchedForServer::default()
                    .with_did_rename_patterns(did_rename_caps)
                    .with_will_rename_patterns(will_rename_caps);
                local
                    .language_server_paths_watched_for_rename
                    .insert(server_id, watcher);
            }
        }
        let client_file_watchers = adapter.adapter.client_file_watchers();
        if !client_file_watchers.is_empty() {
            local.on_lsp_did_change_watched_files(
                server_id,
                CLIENT_FILE_WATCHERS_REGISTRATION_ID,
                DidChangeWatchedFilesRegistrationOptions {
                    watchers: client_file_watchers,
                },
                cx,
            );
        }

        local.watch_for_exit(server_id, language_server.clone(), cx);
        self.language_server_statuses.insert(
            server_id,
            LanguageServerStatus {
                name: language_server.name(),
                language_name: Some(language_name.clone()),
                server_version: language_server.version(),
                server_readable_version: language_server.readable_version(),
                pending_work: Default::default(),
                has_pending_diagnostic_updates: false,
                progress_tokens: Default::default(),
                worktree: Some(key.worktree_id),
                binary: Some(language_server.binary().clone()),
                configuration: Some(language_server.configuration().clone()),
                workspace_folders: language_server.workspace_folders(),
                process_id: language_server.process_id(),
            },
        );

        cx.emit(LspStoreEvent::LanguageServerAdded(
            server_id,
            language_server.name(),
            Some(key.worktree_id),
        ));

        if let Some((downstream_client, project_id)) = self.downstream_client.as_ref()
            && let Some(capabilities) = self
                .serialize_synced_server_capabilities(&language_server)
                .log_err()
        {
            downstream_client
                .send(proto::StartLanguageServer {
                    project_id: *project_id,
                    server: Some(proto::LanguageServer {
                        id: server_id.to_proto(),
                        name: language_server.name().to_string(),
                        worktree_id: Some(key.worktree_id.to_proto()),
                        language_name: Some(language_name.to_proto()),
                    }),
                    capabilities,
                })
                .log_err();
        }
        self.lsp_server_capabilities
            .insert(server_id, server_capabilities);

        // Tell the language server about every open buffer in the worktree that matches the language.
        // Also check for buffers in worktrees that reused this server
        let mut worktrees_using_server = vec![key.worktree_id];
        if let Some(local) = self.as_local() {
            // Find all worktrees that have this server in their language server tree
            for (worktree_id, servers) in &local.lsp_tree.instances {
                if *worktree_id != key.worktree_id {
                    for server_map in servers.roots.values() {
                        if server_map
                            .values()
                            .any(|(node, _)| node.id() == Some(server_id))
                        {
                            worktrees_using_server.push(*worktree_id);
                        }
                    }
                }
            }
        }

        let mut buffer_paths_registered = Vec::new();
        self.buffer_store.clone().update(cx, |buffer_store, cx| {
            let mut lsp_adapters = HashMap::default();
            for buffer_handle in buffer_store.buffers() {
                let buffer = buffer_handle.read(cx);
                let file = match File::from_dyn(buffer.file()) {
                    Some(file) => file,
                    None => continue,
                };
                let language = match buffer.language() {
                    Some(language) => language,
                    None => continue,
                };
                if LocalLspStore::language_server_line_length_limit_exceeded(buffer, cx).is_some()
                    || file
                        .worktree
                        .read(cx)
                        .is_path_in_excluded_directory(&file.path)
                {
                    continue;
                }

                if !worktrees_using_server.contains(&file.worktree.read(cx).id())
                    || !lsp_adapters
                        .entry(language.name())
                        .or_insert_with(|| self.languages.lsp_adapters(&language.name()))
                        .iter()
                        .any(|a| a.name == key.name)
                {
                    continue;
                }
                // didOpen
                let file = match file.as_local() {
                    Some(file) => file,
                    None => continue,
                };

                let local = &mut self.local;

                let buffer_id = buffer.remote_id();
                if local.registered_buffers.contains_key(&buffer_id) {
                    let abs_path = file.abs_path(cx);
                    let uri = match lsp::Uri::from_file_path(&abs_path) {
                        Ok(uri) => uri,
                        Err(()) => {
                            log::error!("failed to convert path to URI: {:?}", abs_path);
                            continue;
                        }
                    };

                    let versions = local
                    .buffer_snapshots
                    .entry(buffer_id)
                    .or_default()
                    .entry(server_id)
                    .and_modify(|_| {
                        assert!(
                        false,
                        "There should not be an existing snapshot for a newly inserted buffer"
                    )
                    })
                    .or_insert_with(|| {
                        let (_, snapshots) = snapshots_for_opened_buffer(
                            &mut local.paused_buffer_snapshots,
                            buffer_id,
                            server_id,
                            buffer.text_snapshot(),
                        );
                        snapshots
                    });

                    let Some(snapshot) = versions.last() else {
                        log::warn!(
                            "skipping buffer {buffer_id:?} for server {server_id:?}: no snapshot"
                        );
                        continue;
                    };
                    let version = snapshot.version;
                    let initial_snapshot = &snapshot.snapshot;
                    language_server.register_buffer(
                        uri,
                        adapter.language_id(&language.name()),
                        version,
                        initial_snapshot.text_with_line_endings(),
                    );
                    buffer_paths_registered.push((buffer_id, abs_path));
                    local
                        .buffers_opened_in_servers
                        .entry(buffer_id)
                        .or_default()
                        .insert(server_id);
                }
                buffer_handle.update(cx, |buffer, cx| {
                    buffer.set_completion_triggers(
                        server_id,
                        language_server
                            .capabilities()
                            .completion_provider
                            .as_ref()
                            .and_then(|provider| {
                                provider
                                    .trigger_characters
                                    .as_ref()
                                    .map(|characters| characters.iter().cloned().collect())
                            })
                            .unwrap_or_default(),
                        cx,
                    )
                });
            }
        });

        for (buffer_id, abs_path) in buffer_paths_registered {
            cx.emit(LspStoreEvent::LanguageServerUpdate {
                language_server_id: server_id,
                name: Some(adapter.name()),
                message: proto::update_language_server::Variant::RegisteredForBuffer(
                    proto::RegisteredForBuffer {
                        buffer_abs_path: abs_path.to_string_lossy().into_owned(),
                        buffer_id: buffer_id.to_proto(),
                    },
                ),
            });
        }

        cx.notify();
    }
}
