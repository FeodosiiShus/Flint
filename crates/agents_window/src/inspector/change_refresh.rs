use super::disk_sync::SyncDiffsArgs;
use super::file_tree::ChangeStats;
use super::*;

impl Inspector {
    pub(super) fn sync_changes(&mut self) {
        let change_stats = ChangeStats::build(&self.changes);
        if self.file_tree.change_stats != change_stats {
            self.file_tree.change_stats = change_stats;
            self.file_tree.display.invalidate_rows();
        }
    }

    pub(super) fn read_changes(&mut self, cx: &App) -> Vec<ChangedFile> {
        #[cfg(test)]
        {
            self.changes_reads += 1;
        }
        let thread = self.thread.read(cx);
        thread
            .changed_diffs()
            .iter()
            .zip(thread.changed_file_versions())
            .map(|(computed, version)| ChangedFile {
                diff: computed.file.clone(),
                lines: computed.lines.clone(),
                added: computed.added,
                removed: computed.removed,
                version: *version,
                state: computed.state,
                renamed_from: computed.renamed_from.clone(),
            })
            .collect()
    }

    pub(super) fn refresh_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let revision = self.thread.read(cx).changes_revision();
        if revision == self.changes_revision {
            return;
        }
        let changes = self.read_changes(cx);
        self.changes_revision = revision;
        let (written_files, edited_files) = changed_file_sets(&self.changes, &changes);
        let has_other_files = !written_files.is_empty() || changes.len() < self.changes.len();
        self.changes = changes;
        self.sync_changes();
        let changes = self.changes.clone();
        let deleted_files = self.file_tree.deleted.snapshot();
        let changes_view = self.changes_view.clone();
        changes_view.update(cx, |view, cx| {
            view.set_changes(&changes, &deleted_files, window, cx);
        });
        self.file_tree.check_deleted_files(
            &self.changes.clone(),
            self.disk_sync.fs.clone(),
            self.changes_view.clone(),
            window,
            cx,
        );

        let written_parents = written_files
            .iter()
            .filter_map(|path| {
                path.ancestors()
                    .skip(1)
                    .find(|ancestor| self.file_tree.listings.has_folder(ancestor))
            })
            .map(Path::to_path_buf)
            .collect::<HashSet<_>>();
        for parent in written_parents {
            self.file_tree
                .listings
                .load(self.disk_sync.fs.clone(), parent, cx);
        }
        for path in edited_files {
            self.disk_sync
                .read_file_again(&mut self.tabs, &path, window, cx);
        }
        if has_other_files {
            self.file_tree.invalidate_filter_index(cx);
            self.file_tree
                .ignored
                .refresh(self.disk_sync.fs.clone(), self.directory.clone(), cx);
            self.file_tree.rerun_filter(
                self.file_tree
                    .search_context_for(self.disk_sync.fs.clone(), self.directory.clone()),
                cx,
            );
        }
        let active = self.active_file.clone();
        self.disk_sync.sync_file_diffs(
            SyncDiffsArgs {
                tabs: &mut self.tabs,
                changes: &self.changes,
                active_file: &active,
                shown_before: &mut self.shown_before,
            },
            window,
            cx,
        );
        cx.notify();
    }
}

#[cfg(test)]
use super::tests::ROOT;
#[cfg(test)]
use crate::acp::tests::{FakeAgentHandle, FakeLauncher, method};
#[cfg(test)]
use serde_json::{Value, json};

/// An agent that edits `src/main.rs` and creates `notes.md` on every prompt.
#[cfg(test)]
pub(super) fn editing_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(
        |message: &Value, agent: &FakeAgentHandle| {
            let id = &message["id"];
            match method(message) {
                Some("initialize") => agent.respond(id, json!({"protocolVersion": 1})),
                Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
                Some("session/prompt") => {
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call", "toolCallId": "edit-1",
                            "title": "Edit main.rs", "kind": "edit", "status": "in_progress"}),
                    );
                    agent.update(
                        "session-1",
                        json!({"sessionUpdate": "tool_call_update", "toolCallId": "edit-1",
                        "status": "completed", "content": [
                            {"type": "diff", "path": format!("{ROOT}/src/main.rs"),
                                "oldText": "fn main() {}\n",
                                "newText": "fn main() {\n    run();\n}\n"},
                            {"type": "diff", "path": format!("{ROOT}/notes.md"),
                                "oldText": null, "newText": "# Notes\n"},
                        ]}),
                    );
                    agent.respond(id, json!({"stopReason": "end_turn"}));
                }
                _ => {}
            }
        },
    ))
}

fn changed_file_sets(
    previous: &[ChangedFile],
    changes: &[ChangedFile],
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut previous_by_path: HashMap<&Path, &ChangedFile> = HashMap::default();
    for previous_change in previous {
        previous_by_path
            .entry(previous_change.diff.path.as_path())
            .or_insert(previous_change);
    }
    let mut written_files = Vec::new();
    let mut edited_files = Vec::new();
    for change in changes {
        let old = previous_by_path.get(change.diff.path.as_path()).copied();
        match old {
            Some(old) if old.version == change.version => {
                if !Arc::ptr_eq(&old.diff, &change.diff)
                    && old.diff.new_text != change.diff.new_text
                {
                    edited_files.push(change.diff.path.clone());
                }
            }
            Some(_) | None => {
                written_files.push(change.diff.path.clone());
                edited_files.push(change.diff.path.clone());
            }
        }
    }
    (written_files, edited_files)
}
