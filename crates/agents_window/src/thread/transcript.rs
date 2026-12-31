//! The entries of a thread, and what changed in them since the thread last
//! told its listeners.
//!
//! Entries change from many places, some of which cannot emit events, so every
//! change goes through [`Transcript`], which notes it, and
//! [`AgentThread::publish`] tells of all of them at once.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    ops::{Deref, Range},
    time::Duration,
};

use agent_client_protocol_schema::v1 as schema;
use gpui::SharedString;
use serde_json::Value;

use super::{
    AgentFile, AgentImage, ComputedDiff, NamedImage, PendingPermission, ThreadEntry, ThreadEvent,
    ToolEntry, ToolFailure,
};

mod marks;

pub(super) const MIN_GENERATING: Duration = Duration::from_millis(250);
pub(super) const MIN_ESTIMATED_TOKENS: f64 = 8.;

/// The pictures and the files of the answers, by entry.
pub(super) type AnswerAttachments = (
    HashMap<usize, Vec<AgentImage>>,
    HashMap<usize, Vec<AgentFile>>,
);

/// What the entry a pending card hangs on is, so delivery can tell it from
/// a neighbouring entry after indices moved.
#[derive(Clone, PartialEq)]
pub(in crate::thread) enum EndIdentity {
    User(SharedString),
    Assistant(String),
    Thought(String),
    Tool(SharedString),
    Notice(SharedString, super::NoticeKind),
    TurnEnd(super::TurnStats),
    Subagent(SharedString),
}

impl EndIdentity {
    pub(super) fn of(entry: &ThreadEntry) -> Self {
        match entry {
            ThreadEntry::User { text } => Self::User(text.clone()),
            ThreadEntry::Assistant { text, .. } => Self::Assistant(text.clone()),
            ThreadEntry::Thought { text, .. } => Self::Thought(text.clone()),
            ThreadEntry::Tool(tool) => Self::Tool(tool.id.clone()),
            ThreadEntry::Notice { text, kind } => Self::Notice(text.clone(), *kind),
            ThreadEntry::TurnEnd(stats) => Self::TurnEnd(stats.clone()),
            ThreadEntry::Subagent(id) => Self::Subagent(id.clone()),
        }
    }

    pub(super) fn matches(&self, entry: &ThreadEntry) -> bool {
        *self == Self::of(entry)
    }
}

#[derive(Default)]
struct SubagentRows {
    known: BTreeSet<usize>,
    unread: BTreeSet<usize>,
}

#[derive(Default)]
pub struct Transcript {
    entries: Vec<ThreadEntry>,
    tools: HashMap<SharedString, usize>,
    subagents: HashMap<SharedString, usize>,
    subagent_rows: RefCell<SubagentRows>,
    user_images: HashMap<usize, Vec<NamedImage>>,
    user_image_numbers: HashMap<usize, Vec<usize>>,
    answer_images: HashMap<usize, Vec<AgentImage>>,
    answer_files: HashMap<usize, Vec<AgentFile>>,
    /// The files a turn changed, under the entry the turn ends at. Worked out
    /// once when the turn ends; not kept when the session is stored.
    turn_files: HashMap<usize, Vec<ComputedDiff>>,
    /// The last entry of each turn that ended, by the entry it ends at. A turn
    /// that ended without numbers leaves no entry of its own, so this is what
    /// tells a later one from a turn the agent never answered.
    answered_ends: HashSet<usize>,
    /// Ends that are unprompted work, next to `turn_files`: their card
    /// rows key apart from the prompted turn they follow.
    unprompted_ends: HashSet<usize>,
    /// Which entry each not-yet-delivered card belongs to, by turn generation,
    /// with the prompt entry its turn began at. Beside the entries, so the
    /// one remapping in `remove`/`move_to_end`/`insert` moves them too.
    turn_files_ends: HashMap<u64, (usize, usize, EndIdentity)>,
    /// How many of the entries, from the first on, the listeners know.
    published: usize,
    updated: BTreeSet<usize>,
    removed: Vec<Range<usize>>,
    was_replaced: bool,
    notices_held: bool,
    notices_opened: bool,
}

impl Deref for Transcript {
    type Target = [ThreadEntry];

    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl<'a> IntoIterator for &'a Transcript {
    type Item = &'a ThreadEntry;
    type IntoIter = std::slice::Iter<'a, ThreadEntry>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

impl Extend<ThreadEntry> for Transcript {
    fn extend<Entries: IntoIterator<Item = ThreadEntry>>(&mut self, entries: Entries) {
        for entry in entries {
            self.push(entry);
        }
    }
}

impl Transcript {
    pub fn push(&mut self, entry: ThreadEntry) {
        self.index(self.entries.len(), &entry);
        self.entries.push(entry);
    }

    #[cfg(test)]
    pub fn set_user_images(&mut self, index: usize, images: Vec<std::sync::Arc<gpui::Image>>) {
        self.set_user_pictures(index, images.into_iter().map(NamedImage::new).collect());
    }

    pub fn set_user_pictures(&mut self, index: usize, images: Vec<NamedImage>) {
        let Some(ThreadEntry::User { text }) = self.entries.get(index) else {
            return;
        };
        if images.is_empty() {
            return;
        }
        let numbers = text
            .split("[Image #")
            .skip(1)
            .filter_map(|rest| rest.split_once(']')?.0.parse::<usize>().ok())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(images.len())
            .collect::<Vec<_>>();
        self.user_image_numbers.insert(index, numbers);
        self.user_images.insert(index, images);
        self.note_update(index);
    }

    pub fn user_images(&self, index: usize) -> Option<&[NamedImage]> {
        self.user_images.get(&index).map(Vec::as_slice)
    }

    pub fn user_image_numbers(&self, index: usize) -> Option<&[usize]> {
        self.user_image_numbers.get(&index).map(Vec::as_slice)
    }

    pub fn take_user_images(&mut self) -> HashMap<usize, Vec<NamedImage>> {
        std::mem::take(&mut self.user_images)
    }

    pub fn take_user_image_numbers(&mut self) -> HashMap<usize, Vec<usize>> {
        std::mem::take(&mut self.user_image_numbers)
    }

    pub fn replace_user_images(&mut self, images: HashMap<usize, Vec<NamedImage>>) {
        self.user_images = images;
    }

    pub fn replace_user_image_numbers(&mut self, numbers: HashMap<usize, Vec<usize>>) {
        self.user_image_numbers = numbers;
    }

    /// Adds a picture to the answer that is the last entry.
    pub fn add_answer_image(&mut self, image: AgentImage) {
        let Some(index) = self.entries.len().checked_sub(1) else {
            return;
        };
        self.answer_images.entry(index).or_default().push(image);
        self.note_update(index);
    }

    pub fn answer_images(&self, index: usize) -> &[AgentImage] {
        self.answer_images
            .get(&index)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Adds a file to the answer that is the last entry.
    pub fn add_answer_file(&mut self, file: AgentFile) {
        let Some(index) = self.entries.len().checked_sub(1) else {
            return;
        };
        self.answer_files.entry(index).or_default().push(file);
        self.note_update(index);
    }

    pub fn answer_files(&self, index: usize) -> &[AgentFile] {
        self.answer_files
            .get(&index)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Whether the last entry is an answer that ends in a picture or a file.
    pub fn ends_with_attachment(&self) -> bool {
        self.entries.len().checked_sub(1).is_some_and(|last| {
            self.answer_images.contains_key(&last) || self.answer_files.contains_key(&last)
        })
    }

    /// The files of the turn that ends at `end`, once worked out.
    pub fn turn_files(&self, end: usize) -> &[ComputedDiff] {
        self.turn_files
            .get(&end)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Stores the files one turn changed, under the entry it ends at, and
    /// counts that row as updated so it is measured again.
    pub fn set_turn_files(&mut self, end: usize, files: Vec<ComputedDiff>) {
        if files.is_empty() {
            if self.turn_files.remove(&end).is_some() {
                self.note_update(end);
            }
            return;
        }
        self.turn_files.insert(end, files);
        self.note_update(end);
    }

    /// Drops the files stored under `end`, as a turn that ends there again
    /// will store its own. Counts the row as updated if there were any.
    pub fn remove_turn_files(&mut self, end: usize) {
        if self.turn_files.remove(&end).is_some() {
            self.note_update(end);
        }
    }

    /// Notes that the turn ending at `end` is over, answered or not.
    pub fn note_turn_ended(&mut self, end: usize) {
        self.answered_ends.insert(end);
    }

    pub fn note_unprompted_end(&mut self, end: usize) {
        self.unprompted_ends.insert(end);
    }

    pub fn is_unprompted_end(&self, end: usize) -> bool {
        self.unprompted_ends.contains(&end)
    }

    /// The entries of turns that ended, for [`Self::unanswered_messages`]
    /// in the thread: the last such entry, if any.
    pub fn last_answered_end(&self) -> Option<usize> {
        self.answered_ends.iter().copied().max()
    }

    pub fn take_answered_ends(&mut self) -> HashSet<usize> {
        std::mem::take(&mut self.answered_ends)
    }

    pub fn replace_answered_ends(&mut self, ends: HashSet<usize>) {
        self.answered_ends = ends;
    }

    pub fn take_unprompted_ends(&mut self) -> HashSet<usize> {
        std::mem::take(&mut self.unprompted_ends)
    }

    pub fn replace_unprompted_ends(&mut self, ends: HashSet<usize>) {
        self.unprompted_ends = ends;
    }

    /// How many unprompted ends there are from just after `prompt` up to
    /// and including `end`: which burst after that prompt `end` is, so
    /// two bursts after one prompt key apart.
    pub fn unprompted_ordinal(&self, prompt: usize, end: usize) -> usize {
        self.unprompted_ends
            .iter()
            .filter(|entry| **entry > prompt && **entry <= end)
            .count()
    }

    pub fn take_turn_files(&mut self) -> HashMap<usize, Vec<ComputedDiff>> {
        std::mem::take(&mut self.turn_files)
    }

    pub fn replace_turn_files(&mut self, files: HashMap<usize, Vec<ComputedDiff>>) {
        self.turn_files = files;
    }

    /// Remembers which entry the card of `generation` belongs to.
    pub(in crate::thread) fn note_turn_files_end(
        &mut self,
        generation: u64,
        end: usize,
        prompt: usize,
        identity: EndIdentity,
    ) {
        self.turn_files_ends
            .insert(generation, (end, prompt, identity));
    }

    pub(in crate::thread) fn take_turn_files_end(
        &mut self,
        generation: u64,
    ) -> Option<(usize, usize, EndIdentity)> {
        self.turn_files_ends.remove(&generation)
    }

    pub fn has_turn_files_end(&self, generation: u64) -> bool {
        self.turn_files_ends.contains_key(&generation)
    }

    pub fn forget_turn_files_end(&mut self, generation: u64) {
        self.turn_files_ends.remove(&generation);
    }

    pub(in crate::thread) fn take_turn_files_ends(
        &mut self,
    ) -> HashMap<u64, (usize, usize, EndIdentity)> {
        std::mem::take(&mut self.turn_files_ends)
    }

    pub(in crate::thread) fn merge_turn_files_ends(
        &mut self,
        ends: HashMap<u64, (usize, usize, EndIdentity)>,
    ) {
        for (generation, end) in ends {
            self.turn_files_ends.entry(generation).or_insert(end);
        }
    }

    pub fn take_attachments(&mut self) -> AnswerAttachments {
        let images = std::mem::take(&mut self.answer_images);
        (images, std::mem::take(&mut self.answer_files))
    }

    pub fn replace_attachments(&mut self, (images, files): AnswerAttachments) {
        self.answer_images = images;
        self.answer_files = files;
    }

    pub fn rows_with_subagents(&self) -> Vec<usize> {
        let mut rows = self.subagent_rows.borrow_mut();
        let SubagentRows { known, unread } = &mut *rows;
        for row in std::mem::take(unread) {
            if self
                .entries
                .get(row)
                .is_some_and(ThreadEntry::holds_subagents)
            {
                known.insert(row);
            } else {
                known.remove(&row);
            }
        }
        known.iter().copied().collect()
    }

    fn index(&mut self, index: usize, entry: &ThreadEntry) {
        let (indices, id) = match entry {
            ThreadEntry::Tool(tool) => (&mut self.tools, &tool.id),
            ThreadEntry::Subagent(id) => (&mut self.subagents, id),
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_) => return,
        };
        indices.entry(id.clone()).or_insert(index);
        self.subagent_rows.get_mut().unread.insert(index);
    }

    fn index_all(&mut self) {
        self.tools.clear();
        self.subagents.clear();
        self.subagent_rows.take();
        let entries = std::mem::take(&mut self.entries);
        for (index, entry) in entries.iter().enumerate() {
            self.index(index, entry);
        }
        self.entries = entries;
    }

    /// The last entry to change, which counts as updated.
    pub fn last_mut(&mut self) -> Option<&mut ThreadEntry> {
        self.entry_mut(self.entries.len().checked_sub(1)?)
    }

    pub fn entry_mut(&mut self, index: usize) -> Option<&mut ThreadEntry> {
        self.note_update(index);
        let entry = self.entries.get_mut(index)?;
        if let ThreadEntry::Tool(tool) = entry {
            tool.forget_readings();
        }
        Some(entry)
    }

    pub fn tool(&self, id: &str) -> Option<&ToolEntry> {
        match self.entries.get(*self.tools.get(id)?) {
            Some(ThreadEntry::Tool(tool)) => Some(tool),
            _ => None,
        }
    }

    /// A tool to change, which counts as updated.
    pub fn tool_mut(&mut self, id: &str) -> Option<&mut ToolEntry> {
        let index = *self.tools.get(id)?;
        self.note_update(index);
        match self.entries.get_mut(index) {
            Some(ThreadEntry::Tool(tool)) => {
                tool.forget_readings();
                Some(tool)
            }
            _ => None,
        }
    }

    /// Whether the subagent `id` has an entry of its own.
    pub fn has_subagent(&self, id: &str) -> bool {
        self.subagents.contains_key(id)
    }

    /// Notes a change of what the entry of a tool shows besides the tool.
    pub fn note_tool_update(&mut self, id: &str) {
        if let Some(index) = self.tools.get(id) {
            self.note_update(*index);
        }
    }

    pub fn note_subagent_update(&mut self, id: &str) {
        if let Some(index) = self.subagents.get(id) {
            self.note_update(*index);
        }
    }

    fn note_update(&mut self, index: usize) {
        if matches!(self.entries.get(index), Some(ThreadEntry::Tool(_))) {
            self.subagent_rows.get_mut().unread.insert(index);
        }
        // The listeners still have to read an entry they do not know yet.
        if index < self.published {
            self.updated.insert(index);
        }
    }

    /// Lets `update` change each entry, and say whether it did.
    pub fn update_each(&mut self, mut update: impl FnMut(&mut ThreadEntry) -> bool) {
        for index in 0..self.entries.len() {
            if let Some(entry) = self.entries.get_mut(index)
                && update(entry)
            {
                if let ThreadEntry::Tool(tool) = entry {
                    tool.forget_readings();
                }
                self.note_update(index);
            }
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.entries.len() {
            return;
        }
        self.entries.remove(index);
        self.index_all();
        self.user_images = without_entry(std::mem::take(&mut self.user_images), index);
        self.user_image_numbers =
            without_entry(std::mem::take(&mut self.user_image_numbers), index);
        self.answer_images = without_entry(std::mem::take(&mut self.answer_images), index);
        self.answer_files = without_entry(std::mem::take(&mut self.answer_files), index);
        self.turn_files = without_entry(std::mem::take(&mut self.turn_files), index);
        self.answered_ends = without_entry_set(std::mem::take(&mut self.answered_ends), index);
        self.unprompted_ends = without_entry_set(std::mem::take(&mut self.unprompted_ends), index);
        self.turn_files_ends.retain(|_, (end, prompt, _)| {
            if *end == index || *prompt == index {
                return false;
            }
            if *end > index {
                *end -= 1;
            }
            if *prompt > index {
                *prompt -= 1;
            }
            true
        });
        if index < self.published {
            self.published -= 1;
            self.removed.push(index..index + 1);
            self.updated = std::mem::take(&mut self.updated)
                .into_iter()
                .filter(|updated| *updated != index)
                .map(|updated| {
                    if updated > index {
                        updated - 1
                    } else {
                        updated
                    }
                })
                .collect();
        }
    }

    /// Takes an entry and the pictures of its message behind all others.
    pub fn move_to_end(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        let images = self.user_images.remove(&index);
        self.remove(index);
        self.push(entry);
        if let Some(images) = images {
            self.set_user_pictures(self.entries.len() - 1, images);
        }
    }

    /// Empties the transcript, returning what it held.
    pub fn take(&mut self) -> Vec<ThreadEntry> {
        self.replace(Vec::new())
    }

    pub fn replace(&mut self, entries: Vec<ThreadEntry>) -> Vec<ThreadEntry> {
        let previous = std::mem::replace(&mut self.entries, entries);
        self.index_all();
        self.notices_held = false;
        self.notices_opened = false;
        self.user_images.clear();
        self.user_image_numbers.clear();
        self.answer_images.clear();
        self.answer_files.clear();
        self.turn_files.clear();
        self.answered_ends.clear();
        self.unprompted_ends.clear();
        self.turn_files_ends.clear();
        self.was_replaced |= self.published > 0;
        self.published = 0;
        self.updated.clear();
        self.removed.clear();
        previous
    }

    pub fn hold_notices(&mut self) {
        self.notices_held = true;
    }

    pub fn open_notices(&mut self) {
        self.notices_held = false;
        self.notices_opened = true;
    }

    pub fn notices_are_held(&self) -> bool {
        self.notices_held
    }

    pub fn notices_were_opened(&self) -> bool {
        self.notices_opened
    }

    /// Has the listeners read every entry anew, as if none had been told of.
    pub fn tell_again(&mut self) {
        self.was_replaced = true;
        self.published = 0;
        self.updated.clear();
        self.removed.clear();
    }

    /// The events that tell of what changed since the last call, in the order
    /// that lets a listener follow them one by one.
    pub fn take_events(&mut self) -> Vec<ThreadEvent> {
        let known = std::mem::replace(&mut self.published, self.entries.len());
        if std::mem::take(&mut self.was_replaced) {
            return vec![ThreadEvent::EntriesReset];
        }
        let removed = self.removed.drain(..).map(ThreadEvent::EntriesRemoved);
        let updated = std::mem::take(&mut self.updated)
            .into_iter()
            .map(ThreadEvent::EntryUpdated);
        let added = (known..self.entries.len()).map(ThreadEvent::NewEntry);
        removed.chain(updated).chain(added).collect()
    }
}

fn without_entry_set(beside: HashSet<usize>, removed: usize) -> HashSet<usize> {
    beside
        .into_iter()
        .filter(|entry| *entry != removed)
        .map(|entry| if entry > removed { entry - 1 } else { entry })
        .collect()
}

fn without_entry<Value>(beside: HashMap<usize, Value>, removed: usize) -> HashMap<usize, Value> {
    beside
        .into_iter()
        .filter(|(entry, _)| *entry != removed)
        .map(|(entry, value)| (if entry > removed { entry - 1 } else { entry }, value))
        .collect()
}

impl super::AgentThread {
    /// Keeps why the tool fails until the agent reports that it did.
    pub(super) fn note_tool_failure(&mut self, id: &str, failure: ToolFailure) {
        if let Some(tool) = self.entries.tool_mut(id) {
            tool.failure = Some(failure);
            return;
        }
        let children = self.children.update_tools(|tool| {
            let found = tool.id == id;
            if found {
                tool.failure = Some(failure);
            }
            found
        });
        self.note_child_updates(children);
    }

    pub(super) fn note_turned_down_permission(&mut self, permission: PendingPermission) {
        self.note_tool_failure(&permission.tool_call_id, ToolFailure::StoppedBeforeAllowed);
        self.note_permission_update(&permission);
        self.cancel_permission(permission.request_id);
    }

    pub(super) fn turn_down_permission_request(
        &mut self,
        request: &schema::RequestPermissionRequest,
        request_id: Value,
    ) {
        self.note_tool_failure(
            &request.tool_call.tool_call_id.0,
            ToolFailure::StoppedBeforeAllowed,
        );
        self.cancel_permission(request_id);
    }
}

#[cfg(test)]
mod reopen_tests;

#[cfg(test)]
mod tests {
    use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
    use serde_json::json;

    use super::*;

    fn notice(text: &str) -> ThreadEntry {
        ThreadEntry::Notice {
            text: text.to_string().into(),
            kind: crate::thread::NoticeKind::Info,
        }
    }

    fn tool(id: &'static str) -> ThreadEntry {
        ThreadEntry::Tool(ToolEntry {
            id: id.into(),
            title: "Task".into(),
            kind: ToolKind::Other,
            status: ToolCallStatus::InProgress,
            paths: Vec::new(),
            diffs: Vec::new(),
            output: None,
            raw_output: None,
            raw_input: None,
            tool_name: Some("task".into()),
            failure: None,
            background: false,
            line: None,
            images: Vec::new(),
            files: Vec::new(),
            readings: Default::default(),
        })
    }

    #[test]
    fn the_rows_with_subagents_follow_every_change() {
        let mut transcript = Transcript::default();
        transcript.extend([
            notice("a"),
            tool("task"),
            ThreadEntry::Subagent("child".into()),
            tool("other"),
        ]);
        assert_eq!(transcript.rows_with_subagents(), [2]);

        transcript.tool_mut("task").unwrap().raw_output = Some(json!({"details": {
            "progress": [{"id": "Scout", "index": 0, "agent": "task", "status": "running"}]}}));
        assert_eq!(transcript.rows_with_subagents(), [1, 2]);

        transcript.remove(0);
        assert_eq!(transcript.rows_with_subagents(), [0, 1]);

        transcript.tool_mut("task").unwrap().raw_output = None;
        assert_eq!(transcript.rows_with_subagents(), [1]);

        transcript.take();
        assert!(transcript.rows_with_subagents().is_empty());
    }

    fn described(transcript: &mut Transcript) -> Vec<String> {
        transcript
            .take_events()
            .into_iter()
            .map(|event| format!("{event:?}"))
            .collect()
    }

    #[test]
    fn a_change_is_told_once() {
        let mut transcript = Transcript::default();
        assert!(transcript.take_events().is_empty());
        transcript.extend([notice("a"), notice("b")]);
        transcript.last_mut().unwrap();
        assert_eq!(described(&mut transcript), ["NewEntry(0)", "NewEntry(1)"]);
        transcript.last_mut().unwrap();
        transcript.last_mut().unwrap();
        assert_eq!(described(&mut transcript), ["EntryUpdated(1)"]);
        assert!(described(&mut transcript).is_empty());
    }

    #[test]
    fn a_removal_moves_the_updates_behind_it() {
        let mut transcript = Transcript::default();
        transcript.extend([notice("a"), notice("b"), notice("c")]);
        transcript.take_events();
        transcript.last_mut().unwrap();
        transcript.remove(1);
        transcript.push(notice("d"));
        assert_eq!(
            described(&mut transcript),
            ["EntriesRemoved(1..2)", "EntryUpdated(1)", "NewEntry(2)"]
        );
    }

    #[test]
    fn an_entry_removed_before_it_was_told_of_leaves_no_trace() {
        let mut transcript = Transcript::default();
        transcript.push(notice("a"));
        transcript.take_events();
        transcript.push(notice("b"));
        transcript.remove(1);
        transcript.remove(7);
        assert!(described(&mut transcript).is_empty());
    }

    #[test]
    fn a_replaced_transcript_is_told_of_as_a_whole() {
        let mut transcript = Transcript::default();
        transcript.push(notice("a"));
        assert_eq!(transcript.take().len(), 1);
        assert!(
            described(&mut transcript).is_empty(),
            "nobody knew the entry"
        );
        transcript.push(notice("b"));
        transcript.take_events();
        transcript.take();
        transcript.push(notice("c"));
        assert_eq!(described(&mut transcript), ["EntriesReset"]);
        transcript.push(notice("d"));
        assert_eq!(described(&mut transcript), ["NewEntry(1)"]);
    }
}
