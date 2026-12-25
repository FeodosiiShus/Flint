//! The entries of a thread, and what changed in them since the thread last
//! told its listeners.
//!
//! Entries change from many places, some of which cannot emit events, so every
//! change goes through [`Transcript`], which notes it, and
//! [`AgentThread::publish`] tells of all of them at once.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    ops::{Deref, Range},
    sync::Arc,
    time::Duration,
};

use gpui::{Image, SharedString};

use super::{AgentImage, ThreadEntry, ThreadEvent, ToolEntry};

pub(super) const MIN_GENERATING: Duration = Duration::from_millis(250);
pub(super) const MIN_ESTIMATED_TOKENS: f64 = 8.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MessageSpeed {
    pub tokens: f64,
    pub generating: Duration,
    pub is_exact: bool,
}

impl MessageSpeed {
    pub fn rate(&self) -> Option<f64> {
        (self.generating >= MIN_GENERATING && self.tokens >= MIN_ESTIMATED_TOKENS)
            .then(|| self.tokens / self.generating.as_secs_f64())
    }
}

pub struct MeasuredMessage {
    response: u64,
    speed: Option<MessageSpeed>,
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
    user_images: HashMap<usize, Vec<Arc<Image>>>,
    user_image_numbers: HashMap<usize, Vec<usize>>,
    answer_images: HashMap<usize, Vec<AgentImage>>,
    message_speeds: HashMap<usize, MeasuredMessage>,
    responses: u64,
    /// How many of the entries, from the first on, the listeners know.
    published: usize,
    updated: BTreeSet<usize>,
    removed: Vec<Range<usize>>,
    was_replaced: bool,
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
        if matches!(
            entry,
            ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Tool(_)
                | ThreadEntry::Subagent(_)
                | ThreadEntry::TurnEnd(_)
        ) {
            self.user_images.clear();
        }
        self.index(self.entries.len(), &entry);
        self.entries.push(entry);
    }

    pub fn set_user_images(&mut self, index: usize, images: Vec<Arc<Image>>) {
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
    }

    pub fn user_images(&self, index: usize) -> Option<&[Arc<Image>]> {
        self.user_images.get(&index).map(Vec::as_slice)
    }

    pub fn user_image_numbers(&self, index: usize) -> Option<&[usize]> {
        self.user_image_numbers.get(&index).map(Vec::as_slice)
    }

    pub fn take_user_images(&mut self) -> HashMap<usize, Vec<Arc<Image>>> {
        std::mem::take(&mut self.user_images)
    }

    pub fn take_user_image_numbers(&mut self) -> HashMap<usize, Vec<usize>> {
        std::mem::take(&mut self.user_image_numbers)
    }

    pub fn replace_user_images(&mut self, images: HashMap<usize, Vec<Arc<Image>>>) {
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

    pub fn ends_with_image(&self) -> bool {
        self.entries
            .len()
            .checked_sub(1)
            .is_some_and(|last| self.answer_images.contains_key(&last))
    }

    pub fn take_answer_images(&mut self) -> HashMap<usize, Vec<AgentImage>> {
        std::mem::take(&mut self.answer_images)
    }

    pub fn replace_answer_images(&mut self, images: HashMap<usize, Vec<AgentImage>>) {
        self.answer_images = images;
    }

    pub fn next_response_id(&mut self) -> u64 {
        self.responses += 1;
        self.responses
    }

    pub fn measure_message(&mut self, index: usize, response: u64) {
        if !matches!(self.entries.get(index), Some(ThreadEntry::Assistant { .. })) {
            return;
        }
        self.message_speeds
            .entry(index)
            .and_modify(|measured| measured.response = response)
            .or_insert(MeasuredMessage {
                response,
                speed: None,
            });
    }

    pub fn message_speed(&self, index: usize) -> Option<MessageSpeed> {
        self.message_speeds.get(&index)?.speed
    }

    pub fn set_response_speed(&mut self, response: u64, speed: MessageSpeed) {
        let changed = self
            .message_speeds
            .iter_mut()
            .filter(|(_, measured)| measured.response == response && measured.speed != Some(speed))
            .map(|(index, measured)| {
                measured.speed = Some(speed);
                *index
            })
            .collect::<Vec<_>>();
        for index in changed {
            self.note_update(index);
        }
    }

    pub fn make_speeds_exact(&mut self, first_response: u64, factor: f64) {
        let changed = self
            .message_speeds
            .iter_mut()
            .filter(|(_, measured)| measured.response >= first_response)
            .filter_map(|(index, measured)| {
                let speed = measured.speed.as_mut()?;
                speed.tokens *= factor;
                speed.is_exact = true;
                Some(*index)
            })
            .collect::<Vec<_>>();
        for index in changed {
            self.note_update(index);
        }
    }

    pub fn take_message_speeds(&mut self) -> HashMap<usize, MeasuredMessage> {
        std::mem::take(&mut self.message_speeds)
    }

    pub fn replace_message_speeds(&mut self, speeds: HashMap<usize, MeasuredMessage>) {
        self.message_speeds = speeds;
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
        self.message_speeds = without_entry(std::mem::take(&mut self.message_speeds), index);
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

    /// Empties the transcript, returning what it held.
    pub fn take(&mut self) -> Vec<ThreadEntry> {
        self.replace(Vec::new())
    }

    pub fn replace(&mut self, entries: Vec<ThreadEntry>) -> Vec<ThreadEntry> {
        let previous = std::mem::replace(&mut self.entries, entries);
        self.index_all();
        self.user_images.clear();
        self.user_image_numbers.clear();
        self.answer_images.clear();
        self.message_speeds.clear();
        self.was_replaced |= self.published > 0;
        self.published = 0;
        self.updated.clear();
        self.removed.clear();
        previous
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
        let added = (known..self.entries.len()).map(|_| ThreadEvent::NewEntry);
        removed.chain(updated).chain(added).collect()
    }
}

fn without_entry<Value>(beside: HashMap<usize, Value>, removed: usize) -> HashMap<usize, Value> {
    beside
        .into_iter()
        .filter(|(entry, _)| *entry != removed)
        .map(|(entry, value)| (if entry > removed { entry - 1 } else { entry }, value))
        .collect()
}

#[cfg(test)]
mod tests {
    use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
    use serde_json::json;

    use super::*;

    fn notice(text: &str) -> ThreadEntry {
        ThreadEntry::Notice {
            text: text.to_string().into(),
            is_error: false,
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
            line: None,
            images: Vec::new(),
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
        assert_eq!(described(&mut transcript), ["NewEntry", "NewEntry"]);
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
            ["EntriesRemoved(1..2)", "EntryUpdated(1)", "NewEntry"]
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
        assert_eq!(described(&mut transcript), ["NewEntry"]);
    }
}
