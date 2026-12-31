use gpui::Context;
use lsp::{LanguageServer, LanguageServerId};

use crate::lsp_store::{
    LanguageServerState, LspStore, RenamePathsWatchedForServer,
    completion_trigger_characters_for_buffer,
};

impl LspStore {
    pub(super) fn update_paths_watched_for_rename(&mut self, server: &LanguageServer) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let watcher = server
            .capabilities()
            .workspace
            .and_then(|workspace| workspace.file_operations)
            .and_then(|file_operations| {
                let did_rename_caps = file_operations.did_rename.as_ref();
                let will_rename_caps = file_operations.will_rename.as_ref();
                did_rename_caps.or(will_rename_caps)?;
                Some(
                    RenamePathsWatchedForServer::default()
                        .with_did_rename_patterns(did_rename_caps)
                        .with_will_rename_patterns(will_rename_caps),
                )
            });
        match watcher {
            Some(watcher) => {
                local
                    .language_server_paths_watched_for_rename
                    .insert(server.server_id(), watcher);
            }
            None => {
                local
                    .language_server_paths_watched_for_rename
                    .remove(&server.server_id());
            }
        }
    }

    pub(super) fn apply_completion_triggers(
        &self,
        server_id: LanguageServerId,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.as_local() else {
            return;
        };
        let Some(LanguageServerState::Running { adapter, .. }) =
            local.language_servers.get(&server_id)
        else {
            return;
        };
        let mut buffers_with_language_server = Vec::new();
        for handle in self.buffer_store.read(cx).buffers() {
            let buffer_id = handle.read(cx).remote_id();
            if local
                .buffers_opened_in_servers
                .get(&buffer_id)
                .filter(|servers| servers.contains(&server_id))
                .is_some()
            {
                buffers_with_language_server.push(handle);
            }
        }
        for handle in buffers_with_language_server {
            handle.update(cx, |buffer, cx| {
                let triggers =
                    completion_trigger_characters_for_buffer(local, server_id, adapter, buffer);
                buffer.set_completion_triggers(server_id, triggers, cx);
            });
        }
    }
}
