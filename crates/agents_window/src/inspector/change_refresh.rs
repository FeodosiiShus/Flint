use super::file_tree::ChangeStats;
use super::*;

impl Inspector {
    pub(super) fn sync_changes(&mut self) {
        let change_stats = ChangeStats::build(&self.changes);
        if self.file_tree.change_stats != change_stats {
            self.file_tree.change_stats = change_stats;
            self.file_tree.tree_rows = None;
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

    /// Refreshes the cached commit state from the thread itself, off render:
    /// reading the Agents window root during its own update panics.
    pub(crate) fn refresh_commit_state(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let state = thread.working_changes();
        // Whether an editor window exists decides a disabled reason too, and
        // it changes while this window is away, unseen by the state above.
        let has_editor = workspace::last_used_workspace(cx).is_some();
        if state != self.commit_state.0 || has_editor != self.commit_state.1 {
            self.commit_state = (state, has_editor);
            cx.notify();
        }
    }

    pub(super) fn refresh_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_commit_state(window, cx);
        let revision = self.thread.read(cx).changes_revision();
        if revision == self.changes_revision {
            return;
        }
        let changes = self.read_changes(cx);
        self.changes_revision = revision;
        let mut previous_by_path: HashMap<&Path, &ChangedFile> = HashMap::default();
        for previous in &self.changes {
            previous_by_path
                .entry(previous.diff.path.as_path())
                .or_insert(previous);
        }
        let mut written_files = Vec::new();
        let mut edited_files = Vec::new();
        for change in &changes {
            let previous = previous_by_path.get(change.diff.path.as_path()).copied();
            match previous {
                Some(previous) if previous.version == change.version => {
                    if !Arc::ptr_eq(&previous.diff, &change.diff)
                        && previous.diff.new_text != change.diff.new_text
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
        let has_other_files = !written_files.is_empty() || changes.len() < self.changes.len();
        self.changes = changes;
        self.sync_changes();
        let changes = self.changes.clone();
        let deleted_files = self.file_tree.deleted_files.clone();
        let changes_view = self.changes_view.clone();
        changes_view.update(cx, |view, cx| {
            view.set_changes(&changes, &deleted_files, window, cx);
        });
        self.check_deleted_files(window, cx);

        let written_parents = written_files
            .iter()
            .filter_map(|path| {
                path.ancestors()
                    .skip(1)
                    .find(|ancestor| self.file_tree.listings.contains_key(*ancestor))
            })
            .map(Path::to_path_buf)
            .collect::<HashSet<_>>();
        for parent in written_parents {
            self.load_directory(parent, cx);
        }
        for path in edited_files {
            self.read_file_again(&path, window, cx);
        }
        if has_other_files {
            self.invalidate_filter_index(cx);
            self.refresh_ignored(cx);
            self.rerun_filter(cx);
        }
        self.sync_file_diffs(window, cx);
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
