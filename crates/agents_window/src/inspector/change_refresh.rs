use super::*;

impl Inspector {
    /// Brings what is kept for each changed file in line with the files.
    pub(super) fn sync_changes(&mut self) {
        let tree_status = self
            .changes
            .iter()
            .rev()
            .map(|change| (change.diff.path.clone(), change.diff.old_text.is_none()))
            .collect::<HashMap<_, _>>();
        let tree_changed = self.tree_status != tree_status;
        self.tree_status = tree_status;
        if tree_changed {
            self.tree_rows = None;
        }
        let known = &self.tree_status;
        self.diff_scrolls.retain(|path, _| known.contains_key(path));
        self.prepared_diffs
            .retain(|path, _| known.contains_key(path));
        for path in known.keys() {
            self.diff_scrolls.entry(path.clone()).or_default();
        }
        self.sync_changes_list();
    }

    /// Leaves the files that stay as they were measured, so that the one being read stays in its
    /// place.
    fn sync_changes_list(&mut self) {
        let listed = self
            .changes
            .iter()
            .map(|change| (change.diff.path.clone(), change.lines.clone()))
            .collect::<Vec<_>>();
        let previous = std::mem::replace(&mut self.listed_changes, listed);
        let paths_of = |changes: &[(PathBuf, Arc<[DiffLine]>)]| {
            changes
                .iter()
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>()
        };
        let previous_paths = paths_of(&previous);
        let paths = paths_of(&self.listed_changes);
        splice_changed_items(&self.changes_list, &previous_paths, &paths);

        let previous_first = previous_paths.first();
        let previous_lines = previous.into_iter().collect::<HashMap<_, _>>();
        for (index, (path, lines)) in self.listed_changes.iter().enumerate() {
            let has_same_lines = previous_lines
                .get(path)
                .is_some_and(|previous| Arc::ptr_eq(previous, lines));
            // Only the first file has a gap above it.
            let has_same_gap = (index == 0) == (previous_first == Some(path));
            if !has_same_lines || !has_same_gap {
                self.changes_list.remeasure_items(index..index + 1);
            }
        }
    }

    /// A file whose lines are still the ones counted before keeps its counts.
    pub(super) fn read_changes(&mut self, cx: &App) -> Vec<ChangedFile> {
        #[cfg(test)]
        {
            self.changes_reads += 1;
        }
        let mut counts = HashMap::with_capacity(self.changes.len());
        for previous in &self.changes {
            counts
                .entry(Arc::as_ptr(&previous.lines))
                .or_insert((previous.added, previous.removed));
        }
        let thread = self.thread.read(cx);
        thread
            .changed_diffs()
            .iter()
            .zip(thread.changed_file_writes())
            .map(|(computed, writes)| {
                let diff = computed.file.clone();
                let (added, removed) = counts
                    .get(&Arc::as_ptr(&computed.lines))
                    .copied()
                    .unwrap_or((computed.added, computed.removed));
                ChangedFile {
                    diff,
                    renamed_from: computed.renamed_from.clone(),
                    lines: computed.lines.clone(),
                    place: computed.place,
                    added,
                    removed,
                    writes,
                    state: computed.state,
                }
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
        let mut previous_by_path: HashMap<&Path, &ChangedFile> =
            HashMap::with_capacity(self.changes.len());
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
                Some(previous) if previous.writes == change.writes => {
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
        self.check_deleted_files(cx);

        let written_parents = written_files
            .iter()
            .filter_map(|path| {
                path.ancestors()
                    .skip(1)
                    .find(|ancestor| self.listings.contains_key(*ancestor))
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
            self.rerun_filter(cx);
        }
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
