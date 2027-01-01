//! The end of a conversation, small enough to be kept beside its session's row. It shows as soon
//! as the user opens the session again, while the agent still loads the whole of it.

use std::{path::PathBuf, sync::Arc, time::Duration};

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use anyhow::{Context as _, Result};
use gpui::{App, AppContext as _, SharedString};
use language::LanguageRegistry;
use markdown::Markdown;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    AgentThread, ComputedDiff, DiffLine, FileDiff, NoticeKind, ThreadEntry, ToolEntry, ToolFailure,
    ToolOutput, ToolReadings, TurnStats,
};

/// To be raised when a tail that is already stored no longer reads as what it was.
pub(crate) const TAIL_FORMAT: i64 = 3;

const MAX_ENTRIES: usize = 60;
const MAX_BYTES: usize = 128 * 1024;
/// How much of a tool's output is kept, and how large its raw data and each diff may be.
const MAX_TOOL_OUTPUT_BYTES: usize = 8 * 1024;
const MAX_RAW_DATA_BYTES: usize = 8 * 1024;
const MAX_DIFF_BYTES: usize = 32 * 1024;
/// What an entry takes besides its texts.
const ENTRY_OVERHEAD_BYTES: usize = 64;
const COMPRESSION_LEVEL: i32 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct TranscriptTail {
    entries: Vec<TailEntry>,
    /// The `User` entries that start a turn, by their place in `entries`.
    /// A message that joined a running turn is not one, so a turn is known
    /// by what was recorded when it was sent, not by how it ended.
    turn_prompts: Vec<usize>,
    /// Where the last turn stops, when the app went away while it ran, by
    /// its place in `entries`: the synthetic "Stopped." notice appended
    /// there. `None` when no turn stopped at the end of the entry list.
    stopped_at: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum TailEntry {
    User {
        text: SharedString,
    },
    Assistant {
        text: SharedString,
    },
    Thought {
        text: SharedString,
        duration: Duration,
    },
    Tool(Box<TailTool>),
    Notice {
        text: SharedString,
        kind: NoticeKind,
    },
    TurnEnd(TurnStats),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TailTool {
    id: SharedString,
    title: SharedString,
    kind: ToolKind,
    status: ToolCallStatus,
    paths: Vec<PathBuf>,
    diffs: Vec<TailDiff>,
    output: Option<SharedString>,
    raw_output: Option<Value>,
    raw_input: Option<Value>,
    tool_name: Option<SharedString>,
    failure: Option<ToolFailure>,
    line: Option<u32>,
}

/// A diff whose lines are worked out again where it is read, in the background.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredDiff", into = "StoredDiff")]
struct TailDiff(ComputedDiff);

#[derive(Serialize, Deserialize)]
struct StoredDiff {
    path: PathBuf,
    old_text: Option<String>,
    new_text: String,
    /// The headers of its hunks, which tell where in the file an excerpt is.
    hunks: Vec<String>,
}

impl From<TailDiff> for StoredDiff {
    fn from(TailDiff(diff): TailDiff) -> Self {
        let file = diff.file.as_ref();
        Self {
            path: file.path.clone(),
            old_text: file.old_text.clone(),
            new_text: file.new_text.clone(),
            hunks: diff
                .lines
                .iter()
                .filter_map(|line| match line {
                    DiffLine::Hunk(header) => Some(header.clone()),
                    DiffLine::Context(_) | DiffLine::Added(_) | DiffLine::Removed(_) => None,
                })
                .collect(),
        }
    }
}

impl From<StoredDiff> for TailDiff {
    fn from(stored: StoredDiff) -> Self {
        let mut diff = ComputedDiff::new(FileDiff {
            path: stored.path,
            old_text: stored.old_text,
            new_text: stored.new_text,
        });
        let mut lines = diff.lines.to_vec();
        let headers = lines
            .iter_mut()
            .filter_map(|line| match line {
                DiffLine::Hunk(header) => Some(header),
                DiffLine::Context(_) | DiffLine::Added(_) | DiffLine::Removed(_) => None,
            })
            .collect::<Vec<_>>();
        // A diff that was not worked out yet had other headers.
        if headers.len() == stored.hunks.len()
            && stored.hunks.iter().all(|header| header.starts_with("@@"))
        {
            for (header, stored) in headers.into_iter().zip(stored.hunks) {
                *header = stored;
            }
            diff.place = diff
                .place
                .and_then(|place| place.moved(&diff.lines, &lines));
            diff.lines = lines.into();
        }
        Self(diff)
    }
}

impl TranscriptTail {
    /// The kept end of a conversation whose last turn stops here: the prompt
    /// that started that turn (`prompt_at`, across any messages that joined
    /// it) and everything it showed are kept whole, even past the usual
    /// window, because the agent may replay none of it. `turn_prompts` are
    /// the `User` entries that started a turn, recorded when each was sent:
    /// a turn that ended without a `TurnEnd` (it failed, or the agent
    /// reported no usage) still ends at the next of these, and a message
    /// that joined a turn starts none.
    pub(crate) fn of_stopped(
        entries: &[ThreadEntry],
        prompt_at: Option<usize>,
        turn_prompts: &[usize],
    ) -> Self {
        let mut tail = Vec::new();
        let mut kept_at = Vec::new();
        let mut bytes_left = MAX_BYTES;
        for (index, entry) in entries.iter().enumerate().rev() {
            let Some(entry) = TailEntry::of(entry) else {
                continue;
            };
            let forced = prompt_at.is_some_and(|prompt| index >= prompt);
            if !forced {
                if tail.len() == MAX_ENTRIES {
                    break;
                }
                let size = entry.size();
                if size > bytes_left {
                    if let Some(cut) = entry.cut(bytes_left) {
                        kept_at.push(index);
                        tail.push(cut);
                    }
                    break;
                }
                bytes_left -= size;
            }
            kept_at.push(index);
            tail.push(entry);
        }
        tail.reverse();
        kept_at.reverse();
        let mut prompts: Vec<usize> = turn_prompts
            .iter()
            .filter_map(|at| {
                kept_at
                    .iter()
                    .position(|kept| kept == at)
                    .filter(|kept| matches!(tail.get(*kept), Some(TailEntry::User { .. })))
            })
            .collect();
        prompts.sort_unstable();
        prompts.dedup();
        let stopped_at = Self::mark_stopped(
            &mut tail,
            prompt_at.and_then(|prompt| kept_at.iter().position(|kept| kept == &prompt)),
        );
        Self {
            entries: tail,
            turn_prompts: prompts,
            stopped_at,
        }
    }

    /// The tail as `main` saved it, with no seam and no stopped mark, for
    /// tests that save a conversation the way an older build did.
    #[cfg(test)]
    pub(crate) fn of(entries: &[ThreadEntry]) -> Self {
        let mut tail = Vec::new();
        let mut bytes_left = MAX_BYTES;
        for entry in entries.iter().rev().filter_map(TailEntry::of) {
            if tail.len() == MAX_ENTRIES {
                break;
            }
            let size = entry.size();
            if size > bytes_left {
                tail.extend(entry.cut(bytes_left));
                break;
            }
            bytes_left -= size;
            tail.push(entry);
        }
        tail.reverse();
        Self {
            entries: tail,
            turn_prompts: Vec::new(),
            stopped_at: None,
        }
    }

    /// What a decoded tail says about its turns: where each turn starts.
    pub(crate) fn turn_prompts(&self) -> &[usize] {
        &self.turn_prompts
    }

    /// Where the synthetic "Stopped." of a turn that ran when the app went
    /// away stands, when there is one.
    pub(crate) fn stopped_at(&self) -> Option<usize> {
        self.stopped_at
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Marks the last turn as stopped: the app is going away while it ran, so
    /// no agent will report its end, and the answer it already showed may be
    /// one the agent leaves out when it replays the session. The scan stops
    /// at the turn's own prompt (`prompt`), so a "Stopped." of an earlier
    /// turn cannot stand in for this one's. Returns where the notice stands
    /// when the turn had one already or one was appended.
    fn mark_stopped(entries: &mut Vec<TailEntry>, prompt: Option<usize>) -> Option<usize> {
        let prompt = prompt?;
        let already =
            entries
                .iter()
                .enumerate()
                .skip(prompt)
                .find_map(|(index, entry)| match entry {
                    TailEntry::Notice { text, .. } if text.as_ref() == "Stopped." => Some(index),
                    _ => None,
                });
        if let Some(at) = already {
            return Some(at);
        }
        if entries.is_empty() {
            return None;
        }
        entries.push(TailEntry::Notice {
            text: "Stopped.".into(),
            kind: NoticeKind::Info,
        });
        Some(entries.len() - 1)
    }

    /// What the user and the agent said, the earliest first.
    pub(crate) fn messages(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter_map(|entry| match entry {
            TailEntry::User { text } | TailEntry::Assistant { text } => Some(text.as_ref()),
            TailEntry::Thought { .. }
            | TailEntry::Tool(_)
            | TailEntry::Notice { .. }
            | TailEntry::TurnEnd(_) => None,
        })
    }

    /// What the user wrote, the earliest first.
    pub(crate) fn prompts(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter_map(|entry| match entry {
            TailEntry::User { text } => Some(text.as_ref()),
            TailEntry::Assistant { .. }
            | TailEntry::Thought { .. }
            | TailEntry::Tool(_)
            | TailEntry::Notice { .. }
            | TailEntry::TurnEnd(_) => None,
        })
    }

    pub(crate) fn encode(&self) -> Result<Vec<u8>> {
        let json = serde_json::to_vec(self).context("writing the end of a conversation")?;
        zstd::encode_all(json.as_slice(), COMPRESSION_LEVEL)
            .context("compressing the end of a conversation")
    }

    pub(crate) fn decode(encoded: &[u8]) -> Result<Self> {
        let json = zstd::decode_all(encoded).context("expanding the end of a conversation")?;
        serde_json::from_slice(&json).context("reading the end of a conversation")
    }

    pub(super) fn into_entries(
        self,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut App,
    ) -> Vec<ThreadEntry> {
        let started = std::time::Instant::now();
        self.entries
            .into_iter()
            .map(|entry| match entry {
                TailEntry::User { text } => ThreadEntry::User { text },
                TailEntry::Assistant { text } => ThreadEntry::Assistant {
                    text: text.to_string(),
                    markdown: cx
                        .new(|cx| Markdown::new_answer(text, language_registry.clone(), cx)),
                },
                TailEntry::Thought { text, duration } => ThreadEntry::Thought {
                    text: text.to_string(),
                    started,
                    duration: Some(duration),
                },
                TailEntry::Tool(tool) => ThreadEntry::Tool(tool.into_entry()),
                TailEntry::Notice { text, kind } => ThreadEntry::Notice { text, kind },
                TailEntry::TurnEnd(stats) => ThreadEntry::TurnEnd(stats),
            })
            .collect()
    }
}

impl TailEntry {
    fn of(entry: &ThreadEntry) -> Option<Self> {
        Some(match entry {
            ThreadEntry::User { text } => Self::User { text: text.clone() },
            // It is only pictures, which are not stored.
            ThreadEntry::Assistant { text, .. } if text.is_empty() => return None,
            ThreadEntry::Assistant { text, .. } => Self::Assistant {
                text: end_of(text, MAX_BYTES).to_string().into(),
            },
            ThreadEntry::Thought { text, duration, .. } => Self::Thought {
                text: end_of(text, MAX_BYTES).to_string().into(),
                duration: duration.unwrap_or_default(),
            },
            ThreadEntry::Tool(tool) => Self::Tool(Box::new(TailTool::of(tool))),
            ThreadEntry::Notice { text, kind } => Self::Notice {
                text: text.clone(),
                kind: *kind,
            },
            ThreadEntry::TurnEnd(stats) => Self::TurnEnd(stats.clone()),
            // What it shows is in the session it runs as, which only the agent has.
            ThreadEntry::Subagent(_) => return None,
        })
    }

    fn size(&self) -> usize {
        let texts = match self {
            Self::User { text }
            | Self::Assistant { text }
            | Self::Thought { text, .. }
            | Self::Notice { text, .. } => text.len(),
            Self::Tool(tool) => tool.size(),
            Self::TurnEnd(_) => 0,
        };
        texts + ENTRY_OVERHEAD_BYTES
    }

    /// The end of an entry that does not fit as a whole.
    fn cut(self, bytes_left: usize) -> Option<Self> {
        let shorten = |text: SharedString| {
            let kept = end_of(&text, bytes_left.checked_sub(ENTRY_OVERHEAD_BYTES)?);
            (!kept.trim().is_empty()).then(|| SharedString::from(kept.to_string()))
        };
        Some(match self {
            Self::User { text } => Self::User {
                text: shorten(text)?,
            },
            Self::Assistant { text } => Self::Assistant {
                text: shorten(text)?,
            },
            Self::Thought { text, duration } => Self::Thought {
                text: shorten(text)?,
                duration,
            },
            Self::Notice { text, kind } => Self::Notice {
                text: shorten(text)?,
                kind,
            },
            Self::Tool(mut tool) => {
                tool.diffs.clear();
                (tool.size() + ENTRY_OVERHEAD_BYTES <= bytes_left).then_some(Self::Tool(tool))?
            }
            Self::TurnEnd(_) => return None,
        })
    }
}

impl TailTool {
    fn of(tool: &ToolEntry) -> Self {
        let small = |value: &Option<Value>| {
            value
                .as_ref()
                .filter(|value| json_size(value, MAX_RAW_DATA_BYTES).is_some())
                .cloned()
        };
        Self {
            id: tool.id.clone(),
            title: tool.title.clone(),
            kind: tool.kind,
            status: tool.status,
            paths: tool.paths.clone(),
            diffs: tool
                .diffs
                .iter()
                .filter(|diff| diff.file.size() <= MAX_DIFF_BYTES)
                .map(|diff| TailDiff(diff.clone()))
                .collect(),
            output: tool
                .output
                .as_ref()
                .and_then(ToolOutput::as_ref)
                .map(|output| match end_of(output, MAX_TOOL_OUTPUT_BYTES) {
                    end if end.len() == output.len() => output.clone(),
                    end => end.to_string().into(),
                }),
            raw_output: small(&tool.raw_output),
            raw_input: small(&tool.raw_input),
            tool_name: tool.tool_name.clone(),
            failure: tool.failure,
            line: tool.line,
        }
    }

    fn size(&self) -> usize {
        let raw_data = [&self.raw_output, &self.raw_input]
            .into_iter()
            .flatten()
            .filter_map(|value| json_size(value, MAX_RAW_DATA_BYTES))
            .sum::<usize>();
        self.title.len()
            + self.output.as_ref().map_or(0, |output| output.len())
            + self
                .diffs
                .iter()
                .map(|TailDiff(diff)| diff.file.size())
                .sum::<usize>()
            + raw_data
    }

    fn into_entry(self) -> ToolEntry {
        let mut tool = ToolEntry {
            id: self.id,
            title: self.title,
            kind: self.kind,
            status: self.status,
            paths: self.paths,
            diffs: self.diffs.into_iter().map(|TailDiff(diff)| diff).collect(),
            output: self.output.map(ToolOutput::from),
            raw_output: self.raw_output,
            raw_input: self.raw_input,
            tool_name: self.tool_name,
            failure: self.failure,
            background: false,
            line: self.line,
            images: Vec::new(),
            files: Vec::new(),
            readings: ToolReadings::default(),
        };
        // It ran when the app was quit, and nothing runs it anymore.
        tool.cancel_if_open();
        tool
    }
}

/// About how long `value` is as JSON, or `None` when that is more than `limit`. It stops there:
/// what an agent reports can be megabytes.
fn json_size(value: &Value, limit: usize) -> Option<usize> {
    let mut size = 0;
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        size += match value {
            Value::Null | Value::Bool(_) | Value::Number(_) => 8,
            Value::String(text) => text.len() + 2,
            Value::Array(values) => {
                pending.extend(values.iter().take(limit));
                2
            }
            Value::Object(fields) => {
                pending.extend(fields.values());
                fields.keys().map(|key| key.len() + 4).sum::<usize>() + 2
            }
        };
        if size > limit {
            return None;
        }
    }
    Some(size)
}

/// The last lines of `text` that fit into `limit` bytes.
fn end_of(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let end = &text[start..];
    match end.split_once('\n') {
        Some((_, lines)) if !lines.trim().is_empty() => lines,
        _ => end,
    }
}

impl AgentThread {
    /// The end of what is shown now, kept as it is when the thread is given a
    /// new agent: its turn starts are the ones this thread recorded, not
    /// what a scan of the entries would guess.
    pub(crate) fn shown_tail(&self) -> TranscriptTail {
        // `turn_prompt_entries` index the replay entries, while
        // `shown_entries` is the stored tail while it shows — a different
        // index space. Only use them when no stored tail shows; with one,
        // the stored seam (empty or not) is the only one in that space,
        // and an empty one falls back to the scan in `of_stopped`'s callers.
        let mut prompts = if self.stored_tail.is_some() {
            self.stored_turn_prompts.clone()
        } else {
            self.turn_prompt_entries.clone()
        };
        if self.stored_tail.is_none()
            && let Some(first) = self.sent_messages.first().and_then(|sent| sent.entry)
            && !prompts.contains(&first)
        {
            prompts.push(first);
        }
        TranscriptTail::of_stopped(self.shown_entries(), None, &prompts)
    }

    /// The end of the conversation to keep, unless it is not all there yet.
    pub(crate) fn tail_to_store(&self) -> Option<TranscriptTail> {
        // Showing a stored tail before the agent has replayed it: keep it
        // as it was decoded, even while this thread still loads. Rebuilding
        // it would apply the usual window again and truncate a stopped
        // turn that was kept whole past it.
        if self.stored_tail.is_some() && self.loading.is_some() {
            return self.stored_tail_as_kept.clone();
        }
        let is_whole = self.loading.is_none() && self.stored_tail.is_none();
        (is_whole && self.session_id.is_some() && self.has_conversation()).then(|| {
            // A turn still running when the app goes away, and not one Flint
            // runs for its own sake: no agent will report its end, so the
            // kept end says it was stopped and keeps what it showed. The
            // turn's own prompt is where its sent message landed, recorded
            // in `sent_messages` when it was handed over: messages that
            // joined it are later entries of the same list, whatever the
            // agent has since taken out of `joining_messages`, so answers
            // before them count too, and a steered message with the same
            // words cannot be picked for the prompt. A turn that showed
            // no answer yet has nothing to lose.
            let running = self
                .turn
                .as_ref()
                .filter(|turn| !turn.silent)
                .and_then(|_| self.sent_messages.first()?.entry);
            let prompt_at = running.filter(|prompt| {
                self.entries.iter().skip(*prompt).any(|entry| {
                    matches!(entry, ThreadEntry::Assistant { text, .. }
                        if !text.trim().is_empty())
                })
            });
            // Every turn in what is kept starts at the entry recorded
            // when it was sent.
            let mut turn_prompts = self.turn_prompt_entries.clone();
            if let Some(first) = self.sent_messages.first().and_then(|sent| sent.entry)
                && !turn_prompts.contains(&first)
            {
                turn_prompts.push(first);
            }
            // Only when no recorded start falls inside the kept window, as
            // for a transcript built by hand: then a `User` at the start, or
            // the first after a `TurnEnd`, starts a turn. A joining message
            // never does, because it follows its turn's prompt without a
            // `TurnEnd`.
            if turn_prompts.is_empty() || seam_incomplete(&self.entries, &turn_prompts) {
                let mut at_turn_start = true;
                for (index, entry) in self.entries.iter().enumerate() {
                    match entry {
                        ThreadEntry::User { .. } if at_turn_start => {
                            turn_prompts.push(index);
                            at_turn_start = false;
                        }
                        ThreadEntry::User { .. } => {}
                        ThreadEntry::TurnEnd(_) => at_turn_start = true,
                        _ => {}
                    }
                }
            }
            turn_prompts.sort_unstable();
            turn_prompts.dedup();
            TranscriptTail::of_stopped(&self.entries, prompt_at, &turn_prompts)
        })
    }
}

/// Whether the recorded starts miss a turn the entries themselves show:
/// a `User` after a `TurnEnd` that no recorded start covers. A transcript
/// built by hand records the first turn's start and leaves the rest to
/// this scan; a replayed or live transcript records every start, so the
/// scan adds nothing there.
fn seam_incomplete(entries: &[ThreadEntry], prompts: &[usize]) -> bool {
    let mut at_turn_start = true;
    for (index, entry) in entries.iter().enumerate() {
        match entry {
            ThreadEntry::User { .. } if at_turn_start => {
                if !prompts.contains(&index) {
                    return true;
                }
                at_turn_start = false;
            }
            ThreadEntry::User { .. } => {}
            ThreadEntry::TurnEnd(_) => at_turn_start = true,
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use serde_json::json;

    use super::*;

    fn tool(id: &str) -> ToolEntry {
        ToolEntry {
            id: id.to_string().into(),
            title: "cargo test".into(),
            kind: ToolKind::Execute,
            status: ToolCallStatus::Completed,
            paths: vec!["/code/app/main.rs".into()],
            diffs: Vec::new(),
            output: Some("ok".into()),
            raw_output: Some(json!({"exit": 0})),
            raw_input: Some(json!({"command": "cargo test"})),
            tool_name: Some("Bash".into()),
            failure: None,
            background: false,
            line: None,
            images: Vec::new(),
            files: Vec::new(),
            readings: ToolReadings::default(),
        }
    }

    fn user(text: impl Into<SharedString>) -> ThreadEntry {
        ThreadEntry::User { text: text.into() }
    }

    fn stored(entries: &[ThreadEntry]) -> TranscriptTail {
        let encoded = TranscriptTail::of(entries)
            .encode()
            .expect("it can be stored");
        TranscriptTail::decode(&encoded).expect("it can be read")
    }

    fn tool_of(entries: &[ThreadEntry], index: usize) -> &ToolEntry {
        match entries.get(index) {
            Some(ThreadEntry::Tool(tool)) => tool,
            _ => panic!("entry {index} is a tool"),
        }
    }

    #[gpui::test]
    fn a_conversation_reads_as_it_was(cx: &mut TestAppContext) {
        let excerpt = FileDiff {
            path: "/code/app/main.rs".into(),
            old_text: Some("one\n".into()),
            new_text: "two\n".into(),
        };
        let edit = ToolEntry {
            kind: ToolKind::Edit,
            diffs: vec![ComputedDiff::placed(Arc::new(excerpt), Some(40))],
            ..tool("edit")
        };
        let stats = TurnStats {
            duration: Duration::from_secs(5),
            output_tokens: Some(12),
            ..TurnStats::default()
        };
        let entries = cx.update(|cx| {
            vec![
                user("fix the build"),
                ThreadEntry::Thought {
                    text: "Hm.".into(),
                    started: std::time::Instant::now(),
                    duration: Some(Duration::from_secs(2)),
                },
                ThreadEntry::Tool(tool("run")),
                ThreadEntry::Tool(edit.clone()),
                ThreadEntry::Subagent("child".into()),
                ThreadEntry::Assistant {
                    text: "Done.".into(),
                    markdown: cx.new(|cx| Markdown::new("Done.".into(), None, None, cx)),
                },
                ThreadEntry::TurnEnd(stats.clone()),
                ThreadEntry::Notice {
                    text: "Stopped.".into(),
                    kind: NoticeKind::Info,
                },
            ]
        });
        let entries = cx.update(|cx| stored(&entries).into_entries(None, cx));
        assert_eq!(entries.len(), 7, "the subagent is the agent's to tell of");
        assert!(matches!(&entries[0], ThreadEntry::User { text } if text == "fix the build"));
        assert!(matches!(
            &entries[1],
            ThreadEntry::Thought { text, duration: Some(duration), .. }
                if text == "Hm." && *duration == Duration::from_secs(2)
        ));
        assert_eq!(tool_of(&entries, 2), &tool("run"));
        assert_eq!(
            tool_of(&entries, 3),
            &edit,
            "the diff keeps its place in the file"
        );
        assert!(matches!(&entries[4], ThreadEntry::Assistant { text, .. } if text == "Done."));
        assert!(matches!(&entries[5], ThreadEntry::TurnEnd(kept) if *kept == stats));
        assert!(matches!(
            &entries[6],
            ThreadEntry::Notice {
                kind: NoticeKind::Info,
                ..
            }
        ));
    }

    #[gpui::test]
    fn a_tool_that_ran_when_the_app_quit_is_stopped(cx: &mut TestAppContext) {
        let running = ToolEntry {
            status: ToolCallStatus::InProgress,
            ..tool("run")
        };
        let entries = cx.update(|cx| stored(&[ThreadEntry::Tool(running)]).into_entries(None, cx));
        let tool = tool_of(&entries, 0);
        assert_eq!(tool.status, ToolCallStatus::Failed);
        assert_eq!(tool.failure, Some(ToolFailure::Cancelled));
    }

    #[test]
    fn only_the_last_entries_are_kept() {
        let entries = (0..500)
            .map(|index| user(format!("message {index}")))
            .collect::<Vec<_>>();
        let TranscriptTail { entries: tail, .. } = TranscriptTail::of(&entries);
        assert_eq!(tail.len(), MAX_ENTRIES);
        assert_eq!(
            tail.last(),
            Some(&TailEntry::User {
                text: "message 499".into()
            })
        );
    }

    #[test]
    fn long_texts_keep_their_end() {
        let long = "żółw\n".repeat(MAX_BYTES);
        let entries = [user("first"), user(long), user("last")];
        let TranscriptTail { entries: tail, .. } = TranscriptTail::of(&entries);
        assert_eq!(tail.len(), 2, "nothing fits before the long one");
        assert!(tail.iter().map(TailEntry::size).sum::<usize>() <= MAX_BYTES);
        assert!(
            matches!(&tail[0], TailEntry::User { text } if text.starts_with("żółw\n") && text.len() > MAX_BYTES / 2)
        );
    }

    #[test]
    fn large_tool_data_is_left_out() {
        let large = "x".repeat(MAX_BYTES);
        let diff = |text: &str| {
            ComputedDiff::deferred(FileDiff {
                path: "/code/app/main.rs".into(),
                old_text: None,
                new_text: text.to_string(),
            })
        };
        let entry = ThreadEntry::Tool(ToolEntry {
            output: Some(large.clone().into()),
            raw_output: Some(json!({"content": [{"text": large}]})),
            diffs: vec![diff(&large), diff("small")],
            ..tool("read")
        });
        let TranscriptTail { entries: tail, .. } = TranscriptTail::of(&[entry]);
        let [TailEntry::Tool(tool)] = tail.as_slice() else {
            panic!("the tool is kept: {tail:?}");
        };
        assert_eq!(tool.raw_output, None);
        assert_eq!(tool.raw_input, Some(json!({"command": "cargo test"})));
        assert_eq!(
            tool.output.as_ref().map(|output| output.len()),
            Some(MAX_TOOL_OUTPUT_BYTES)
        );
        assert_eq!(tool.diffs.len(), 1);
    }

    #[test]
    fn a_cut_entry_before_a_prompt_keeps_the_seam_aligned() {
        // The newest entries fill the byte cap, so the oldest kept entry is
        // cut rather than whole. Its index must still be recorded, or every
        // later prompt points one entry early in the saved tail.
        let big = "żółw\n".repeat(9_000);
        let entries = vec![
            user("old prompt"),
            user(big.clone()),
            user("prompt after big"),
            user(big),
        ];
        let tail = TranscriptTail::of_stopped(&entries, None, &[0, 1, 2]);
        assert_eq!(tail.turn_prompts(), [0, 1]);
        assert!(matches!(
            tail.entries.get(1),
            Some(TailEntry::User { text }) if text.as_ref() == "prompt after big"
        ));
    }

    #[test]
    fn a_damaged_tail_is_an_error() {
        assert!(TranscriptTail::decode(b"not compressed").is_err());
        let other = zstd::encode_all(&b"[{\"Unknown\": 1}]"[..], COMPRESSION_LEVEL)
            .expect("it can be compressed");
        assert!(TranscriptTail::decode(&other).is_err());
    }

    #[gpui::test]
    fn a_limit_notice_keeps_its_kind(cx: &mut TestAppContext) {
        let entries = cx.update(|cx| {
            let entries = vec![ThreadEntry::Notice {
                text: "Limit reached".into(),
                kind: NoticeKind::LimitReached,
            }];
            stored(&entries).into_entries(None, cx)
        });
        assert!(matches!(
            &entries[0],
            ThreadEntry::Notice {
                kind: NoticeKind::LimitReached,
                ..
            }
        ));
    }
}
