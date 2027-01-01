//! What Flint says in a transcript that an agent's replay of the session leaves out: that a turn
//! was stopped, and what the user answered to a question.

use gpui::{Context, SharedString};
use serde_json::{Map, Value};
use util::ResultExt as _;

use super::Transcript;
use crate::{
    harness::Harness,
    thread::{
        AgentThread, NoticeKind, ThreadEntry, ToolCallStatus, ToolFailure, TurnStats,
        elicitation::{Elicitation, ElicitationKind, ElicitationResponse, FieldInput},
        notice::COMPACTING_NOTICE,
    },
};

const STOPPED: &str = "Stopped.";
const QUESTION_PREFIX: &str = "Question: ";

enum Kept {
    Notice {
        text: SharedString,
        kind: NoticeKind,
    },
    TurnEnd(TurnStats),
    /// An answer of a turn that stopped before the agent kept it: what it
    /// showed is lost unless Flint keeps it. Every answer of such a turn is
    /// carried, restored in the order it was shown.
    PartialAnswer(ThreadEntry),
}

struct Mark {
    /// What the user wrote to start the turn the mark is in.
    prompt: SharedString,
    /// How many later turns start with the same words, since only the end of a conversation is
    /// kept, which is counted from its end.
    later_alike: usize,
    /// Answers and tool calls before the mark in its kept turn, counted apart: a replay may
    /// order them differently, so the mark goes after both counts in the replayed turn.
    answers_before: usize,
    tools_before: usize,
    /// The `User` entries inside this turn that a message joined it at, by
    /// their place in the kept end. A partial answer before one belongs to
    /// the part of the turn before it, a later one after.
    joins: Vec<usize>,
    /// How many of `joins` are before the mark in its kept turn.
    joins_before: usize,
    kept: Kept,
    at_turn_start: bool,
    /// Where the mark stands in the kept end.
    position: usize,
}

fn turn_starts(tail: &[ThreadEntry], turn_prompts: &[usize]) -> Vec<usize> {
    let mut starts: Vec<usize> = turn_prompts
        .iter()
        .copied()
        .filter(|at| matches!(tail.get(*at), Some(ThreadEntry::User { .. })))
        .collect();
    if starts.is_empty() {
        let mut at_start = true;
        for (index, entry) in tail.iter().enumerate() {
            match entry {
                ThreadEntry::User { .. } if at_start => {
                    starts.push(index);
                    at_start = false;
                }
                ThreadEntry::User { .. } => {}
                ThreadEntry::TurnEnd(_) => at_start = true,
                _ => {}
            }
        }
    }
    starts.sort_unstable();
    starts.dedup();
    starts
}

fn segment_end(tail: &[ThreadEntry], starts: &[usize], start: usize) -> usize {
    starts
        .iter()
        .copied()
        .filter(|at| *at > start)
        .min()
        .unwrap_or(tail.len())
}

fn joins_of(tail: &[ThreadEntry], starts: &[usize], start: usize, end: usize) -> Vec<usize> {
    let is_start: std::collections::HashSet<usize> = starts.iter().copied().collect();
    tail.iter()
        .enumerate()
        .skip(start + 1)
        .take(end.saturating_sub(start + 1))
        .filter(|(index, entry)| {
            matches!(entry, ThreadEntry::User { .. }) && !is_start.contains(index)
        })
        .map(|(index, _)| index)
        .collect()
}

fn shares(tail: &[ThreadEntry], seg_start: usize, index: usize) -> (usize, usize) {
    let mut answers = 0;
    let mut tools = 0;
    for entry in tail.iter().take(index).skip(seg_start + 1) {
        match entry {
            ThreadEntry::Assistant { .. } => answers += 1,
            ThreadEntry::Tool(_) => tools += 1,
            ThreadEntry::User { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => {}
        }
    }
    (answers, tools)
}

fn marks(tail: &[ThreadEntry], turn_prompts: &[usize], stopped_at: Option<usize>) -> Vec<Mark> {
    let starts = turn_starts(tail, turn_prompts);
    let mut marks = Vec::new();
    notice_marks(tail, &starts, stopped_at, &mut marks);
    partial_marks(tail, &starts, stopped_at, &mut marks);
    marks
}

fn prompt_at(tail: &[ThreadEntry], at: usize) -> Option<&SharedString> {
    match tail.get(at) {
        Some(ThreadEntry::User { text }) => Some(text),
        _ => None,
    }
}

fn turn_of(starts: &[usize], index: usize) -> Option<usize> {
    starts.iter().copied().filter(|at| *at <= index).max()
}

fn seg_start_of(tail: &[ThreadEntry], starts: &[usize], turn_start: usize, index: usize) -> usize {
    joins_of(
        tail,
        starts,
        turn_start,
        segment_end(tail, starts, turn_start),
    )
    .iter()
    .copied()
    .filter(|join| *join < index)
    .max()
    .unwrap_or(turn_start)
}

fn notice_marks(
    tail: &[ThreadEntry],
    starts: &[usize],
    _stopped_at: Option<usize>,
    marks: &mut Vec<Mark>,
) {
    for (index, entry) in tail.iter().enumerate() {
        match entry {
            ThreadEntry::TurnEnd(stats) => {
                if let Some(start) = turn_of(starts, index)
                    && let Some(prompt) = prompt_at(tail, start)
                {
                    let joins = joins_of(tail, starts, start, segment_end(tail, starts, start));
                    marks.push(Mark {
                        prompt: prompt.clone(),
                        later_alike: later_alike(tail, start, prompt),
                        answers_before: 0,
                        tools_before: 0,
                        joins_before: joins.len(),
                        joins,
                        kept: Kept::TurnEnd(stats.clone()),
                        at_turn_start: false,
                        position: index,
                    });
                }
            }
            ThreadEntry::Notice { text, kind }
                if *kind != NoticeKind::Compacting && text.as_ref() != COMPACTING_NOTICE =>
            {
                let known_mark = text == STOPPED || text.starts_with(QUESTION_PREFIX);
                if let Some(start) = turn_of(starts, index)
                    && let Some(prompt) = prompt_at(tail, start)
                {
                    let joins = joins_of(tail, starts, start, segment_end(tail, starts, start));
                    if text.as_ref() == STOPPED {
                        marks.push(Mark {
                            prompt: prompt.clone(),
                            later_alike: later_alike(tail, start, prompt),
                            answers_before: 0,
                            tools_before: 0,
                            joins_before: joins.len(),
                            joins,
                            kept: Kept::Notice {
                                text: text.clone(),
                                kind: *kind,
                            },
                            at_turn_start: false,
                            position: index,
                        });
                    } else {
                        let seg = seg_start_of(tail, starts, start, index);
                        let (answers_before, tools_before) = shares(tail, seg, index);
                        let joins_before = joins.iter().filter(|join| **join < index).count();
                        marks.push(Mark {
                            prompt: prompt.clone(),
                            later_alike: later_alike(tail, start, prompt),
                            answers_before,
                            tools_before,
                            joins_before,
                            joins,
                            kept: Kept::Notice {
                                text: text.clone(),
                                kind: *kind,
                            },
                            at_turn_start: false,
                            position: index,
                        });
                    }
                } else if !known_mark && let Some((start, prompt)) = next_user(tail, index + 1) {
                    let joins = joins_of(tail, starts, start, segment_end(tail, starts, start));
                    marks.push(Mark {
                        prompt: prompt.clone(),
                        later_alike: later_alike(tail, start, prompt),
                        answers_before: 0,
                        tools_before: 0,
                        joins_before: 0,
                        joins,
                        kept: Kept::Notice {
                            text: text.clone(),
                            kind: *kind,
                        },
                        at_turn_start: true,
                        position: index,
                    });
                }
            }
            _ => {}
        }
    }
}

fn stopped_turn_starts(
    tail: &[ThreadEntry],
    starts: &[usize],
    stopped_at: Option<usize>,
) -> Vec<usize> {
    if stopped_at.is_some() {
        // Every turn whose notice is the synthetic stop, plus — for a tail
        // kept mid-run after an earlier user stop — the turn that stop
        // belongs to is already covered by the legacy scan below when the
        // synthetic one is the only recorded seam; take all stopped turns.
        let mut found = Vec::new();
        for (index, entry) in tail.iter().enumerate() {
            if matches!(entry, ThreadEntry::Notice { text, .. } if text.as_ref() == STOPPED)
                && let Some(start) = turn_of(starts, index)
            {
                found.push(start);
            }
        }
        found.sort_unstable();
        found.dedup();
        return found;
    }
    // A tail kept before seams were recorded: a stopped turn is one whose
    // notice comes with no TurnEnd after it before the next prompt.
    let mut found = Vec::new();
    for (index, entry) in tail.iter().enumerate() {
        if matches!(entry, ThreadEntry::Notice { text, .. } if text.as_ref() == STOPPED)
            && let Some(start) = turn_of(starts, index)
        {
            let end = segment_end(tail, starts, start);
            let has_turn_end = tail
                .iter()
                .skip(index + 1)
                .take(end.saturating_sub(index + 1))
                .any(|entry| matches!(entry, ThreadEntry::TurnEnd(_)));
            if !has_turn_end {
                found.push(start);
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

/// Answers of a stopped turn: each belongs to the segment it streamed in —
/// before a joining message, or after it.
fn partial_marks(
    tail: &[ThreadEntry],
    starts: &[usize],
    stopped_at: Option<usize>,
    marks: &mut Vec<Mark>,
) {
    for start in stopped_turn_starts(tail, starts, stopped_at) {
        let Some(prompt) = prompt_at(tail, start).cloned() else {
            continue;
        };
        let end = segment_end(tail, starts, start);
        let joins = joins_of(tail, starts, start, end);
        for (answer_at, answer) in tail
            .iter()
            .enumerate()
            .skip(start + 1)
            .take(end.saturating_sub(start + 1))
        {
            let ThreadEntry::Assistant { .. } = answer else {
                continue;
            };
            let seg = joins
                .iter()
                .copied()
                .filter(|join| *join < answer_at)
                .max()
                .unwrap_or(start);
            let (answers_before, tools_before) = shares(tail, seg, answer_at);
            let joins_before = joins.iter().filter(|join| **join < answer_at).count();
            marks.push(Mark {
                prompt: prompt.clone(),
                later_alike: later_alike(tail, start, &prompt),
                answers_before,
                tools_before,
                joins_before,
                joins: joins.clone(),
                kept: Kept::PartialAnswer(answer.clone()),
                at_turn_start: false,
                position: answer_at,
            });
        }
    }
}

fn later_alike(tail: &[ThreadEntry], start: usize, prompt: &SharedString) -> usize {
    tail.iter()
        .skip(start + 1)
        .filter(|entry| matches!(entry, ThreadEntry::User { text } if text == prompt))
        .count()
}

/// Where a notice stands in its turn: after the answers and tool calls that came before it
/// in the kept turn, before the next of either in the replayed turn.
fn place_offset(
    turn: &[&ThreadEntry],
    answers_before: usize,
    tools_before: usize,
) -> Option<usize> {
    let (mut answers_seen, mut tools_seen) = (0usize, 0usize);
    for (offset, entry) in turn.iter().enumerate() {
        match entry {
            ThreadEntry::Assistant { .. } => {
                if answers_seen == answers_before && tools_seen >= tools_before {
                    return Some(offset);
                }
                answers_seen += 1;
            }
            ThreadEntry::Tool(_) => {
                if answers_seen == answers_before && tools_seen == tools_before {
                    return Some(offset);
                }
                tools_seen += 1;
            }
            ThreadEntry::User { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => {}
        }
    }
    None
}

fn next_user(tail: &[ThreadEntry], from: usize) -> Option<(usize, &SharedString)> {
    tail.iter()
        .enumerate()
        .skip(from)
        .find_map(|(index, entry)| match entry {
            ThreadEntry::User { text } => Some((index, text)),
            ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => None,
        })
}

impl Transcript {
    /// Puts the marks of `tail` into the turns they belong to. A partial
    /// answer goes in before the notice that stopped its turn, so it comes
    /// first even though the notice's mark is the later one.
    fn keep_marks(
        &mut self,
        tail: &[ThreadEntry],
        turn_prompts: &[usize],
        stopped_at: Option<usize>,
        starts: &mut [usize],
    ) {
        // Stable, so answers come back in the order they were shown and
        // always before the notice that stopped their turn.
        let mut all = marks(tail, turn_prompts, stopped_at);
        all.sort_by_key(|mark| mark.position);
        for mark in &all {
            let already_there = match &mark.kept {
                Kept::Notice { text, kind } => {
                    let is_known = text == STOPPED || text.starts_with(QUESTION_PREFIX);
                    !is_known
                        && self.iter().any(|entry| {
                            matches!(entry, ThreadEntry::Notice { text: kept, kind: kept_kind }
                                if kept == text && kept_kind == kind)
                        })
                }
                Kept::TurnEnd(_) | Kept::PartialAnswer(_) => false,
            };
            if already_there {
                continue;
            }
            if let Some(index) = self.place_of(mark) {
                let entry = match &mark.kept {
                    Kept::Notice { text, kind } => ThreadEntry::Notice {
                        text: text.clone(),
                        kind: *kind,
                    },
                    Kept::TurnEnd(stats) => ThreadEntry::TurnEnd(stats.clone()),
                    Kept::PartialAnswer(entry) => entry.clone(),
                };
                // A kept answer that extends a replayed chunk takes its
                // place; the chunk is not shown as well.
                if matches!(entry, ThreadEntry::Assistant { .. })
                    && matches!(self.entries.get(index), Some(ThreadEntry::Assistant { .. }))
                {
                    self.remove(index);
                    for start in starts.iter_mut() {
                        if *start > index {
                            *start -= 1;
                        } else if *start == index {
                            *start = usize::MAX;
                        }
                    }
                }
                self.insert(index, entry);
                for start in starts.iter_mut() {
                    if *start >= index && *start != usize::MAX {
                        *start += 1;
                    }
                }
            }
        }
    }

    fn place_of(&self, mark: &Mark) -> Option<usize> {
        let start = self
            .iter()
            .enumerate()
            .rev()
            .filter(
                |(_, entry)| matches!(entry, ThreadEntry::User { text } if *text == mark.prompt),
            )
            .nth(mark.later_alike)
            .map(|(index, _)| index)?;
        if mark.at_turn_start {
            return Some(start);
        }
        // The replayed turn: every entry after the prompt, joining
        // messages included, up to the next turn's prompt. Which `User`s
        // start a turn in the replay is unknown, so the segment a mark
        // belongs to is found by counting joins: the first `joins_before`
        // `User`s after the prompt are joins, the next starts a new turn.
        let entry_count = self.entries.len();
        let mut join_positions: Vec<usize> = Vec::new();
        let mut seen_users = 0usize;
        for index in (start + 1)..entry_count {
            if matches!(self.entries.get(index), Some(ThreadEntry::User { .. })) {
                seen_users += 1;
                if seen_users <= mark.joins.len() {
                    join_positions.push(index);
                    continue;
                }
                break;
            }
        }
        let turn_end = join_positions
            .last()
            .copied()
            .and_then(|last_join| {
                let mut at = last_join + 1;
                while at < entry_count {
                    if matches!(self.entries.get(at), Some(ThreadEntry::User { .. })) {
                        return Some(at);
                    }
                    at += 1;
                }
                None
            })
            .unwrap_or(entry_count);
        // With no recorded joins, the replayed turn ends at the next User;
        // with them, it runs to the User after the last join.
        let turn_end = if mark.joins.is_empty() {
            (start + 1..entry_count)
                .find(|index| matches!(self.entries.get(*index), Some(ThreadEntry::User { .. })))
                .unwrap_or(entry_count)
        } else {
            turn_end
        };
        let seg_start = if mark.joins_before == 0 {
            start
        } else {
            join_positions
                .get(mark.joins_before - 1)
                .copied()
                .unwrap_or(start)
        };
        let seg_end = join_positions
            .get(mark.joins_before)
            .copied()
            .unwrap_or(turn_end);
        let segment: Vec<&ThreadEntry> = self
            .iter()
            .skip(seg_start + 1)
            .take(seg_end.saturating_sub(seg_start + 1))
            .collect();
        let turn: Vec<&ThreadEntry> = self
            .iter()
            .skip(start + 1)
            .take(turn_end.saturating_sub(start + 1))
            .collect();
        let at = |offset: usize| seg_start + 1 + offset;
        match &mark.kept {
            Kept::TurnEnd(_) => {
                let has_one = turn
                    .iter()
                    .any(|entry| matches!(entry, ThreadEntry::TurnEnd(_)));
                (!has_one).then_some(turn_end)
            }
            Kept::Notice { text, .. } if text == STOPPED => {
                // Claude Code's replay says it itself.
                let is_said = turn.iter().any(
                    |entry| matches!(entry, ThreadEntry::Notice { text, .. } if text == STOPPED),
                );
                (!is_said).then_some(turn_end)
            }
            Kept::Notice { .. } => {
                let before = place_offset(&segment, mark.answers_before, mark.tools_before);
                Some(before.map_or(seg_end, at))
            }
            Kept::PartialAnswer(ThreadEntry::Assistant {
                text: kept_text, ..
            }) if !kept_text.is_empty() => {
                // Checked against this answer's segment alone: the agent
                // replaying it after a joining message must not be
                // duplicated by a kept copy put before that message, and
                // an answer after a join must not hide a pre-join one.
                let is_replayed = segment.iter().any(|entry| {
                    matches!(
                        entry,
                        ThreadEntry::Assistant { text, .. }
                            if !text.is_empty()
                                && (text.as_str() == kept_text.as_str()
                                    || text.starts_with(kept_text.as_str()))
                    )
                });
                if is_replayed {
                    None
                } else {
                    // Replace a replayed chunk the kept answer extends.
                    let replaced = segment.iter().position(|entry| {
                        matches!(
                            entry,
                            ThreadEntry::Assistant { text, .. }
                                if !text.is_empty()
                                    && text.as_str() != kept_text.as_str()
                                    && kept_text.starts_with(text.as_str())
                        )
                    });
                    Some(replaced.map_or(seg_end, at))
                }
            }
            Kept::PartialAnswer(_) => None,
        }
    }

    fn insert(&mut self, index: usize, entry: ThreadEntry) {
        if index >= self.entries.len() {
            self.push(entry);
            return;
        }
        self.entries.insert(index, entry);
        self.next_stamp += 1;
        let stamp = self.next_stamp;
        self.stamps.insert(index, stamp);
        self.index_all();
        self.user_images = with_room(std::mem::take(&mut self.user_images), index);
        self.user_image_numbers = with_room(std::mem::take(&mut self.user_image_numbers), index);
        self.answer_images = with_room(std::mem::take(&mut self.answer_images), index);
        self.answer_files = with_room(std::mem::take(&mut self.answer_files), index);
        self.turn_files = with_room(std::mem::take(&mut self.turn_files), index);
        self.tell_again();
    }
}

/// Keeps only the starts that still point at a `User` entry after the
/// insertions and removals of [`Transcript::keep_marks`], in order.
fn valid_starts(entries: &[ThreadEntry], starts: &mut Vec<usize>) {
    starts.retain(|at| matches!(entries.get(*at), Some(ThreadEntry::User { .. })));
    starts.sort_unstable();
    starts.dedup();
}

fn with_room<Value>(
    beside: std::collections::HashMap<usize, Value>,
    added: usize,
) -> std::collections::HashMap<usize, Value> {
    beside
        .into_iter()
        .map(|(entry, value)| (if entry >= added { entry + 1 } else { entry }, value))
        .collect()
}

/// What the transcript keeps of a question the user answered, whose card goes away.
fn answered(elicitation: &Elicitation, content: &Map<String, Value>) -> Option<String> {
    let ElicitationKind::Form(fields) = &elicitation.kind else {
        return None;
    };
    let answers = fields
        .iter()
        .filter_map(|field| {
            let options = match &field.input {
                FieldInput::Choice { options, .. } | FieldInput::MultiChoice { options, .. } => {
                    options.as_slice()
                }
                FieldInput::Boolean { .. }
                | FieldInput::Text { .. }
                | FieldInput::Number { .. } => &[],
            };
            let shown = |value: &Value| match value {
                Value::String(value) => options
                    .iter()
                    .find(|option| option.value == *value)
                    .map_or_else(|| value.clone(), |option| option.title.to_string()),
                Value::Bool(true) => "Yes".to_string(),
                Value::Bool(false) => "No".to_string(),
                other => other.to_string(),
            };
            let values = [Some(&field.key), field.other_key.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(|key| content.get(key))
                .flat_map(|value| match value {
                    Value::Array(values) => values.iter().map(shown).collect(),
                    value => vec![shown(value)],
                })
                .collect::<Vec<_>>();
            if values.is_empty() {
                return None;
            }
            let title = if elicitation.needs_title(field) {
                field.title.as_ref()
            } else {
                "Answer"
            };
            Some(format!("{title}: {}", values.join(", ")))
        })
        .collect::<Vec<_>>();
    (!answers.is_empty()).then(|| {
        format!(
            "{QUESTION_PREFIX}{}\n{}",
            elicitation.question(),
            answers.join("\n")
        )
    })
}

impl AgentThread {
    pub fn answer_elicitation(
        &mut self,
        request_id: &Value,
        response: ElicitationResponse,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .elicitations
            .iter()
            .position(|elicitation| &elicitation.request_id == request_id)
        else {
            return;
        };
        let elicitation = self.elicitations.remove(index);
        self.note_elicitation_update(&elicitation);
        self.record_answer(&elicitation, &response, cx);
        if let Some(connection) = &self.connection {
            connection
                .respond(elicitation.request_id, response.to_json())
                .log_err();
        }
        self.settle_status(cx);
    }

    /// Claude Code and omp ask through a tool call, which stays in the transcript. Codex does not.
    fn record_answer(
        &mut self,
        elicitation: &Elicitation,
        response: &ElicitationResponse,
        cx: &mut Context<Self>,
    ) {
        let is_own = elicitation.session_id.as_ref().is_none_or(|session| {
            self.session_id
                .as_ref()
                .is_some_and(|own| own.0.as_ref() == session.as_ref())
        });
        if self.harness != Harness::Codex || !is_own || elicitation.tool_approval().is_some() {
            return;
        }
        let ElicitationResponse::Accept(content) = response else {
            return;
        };
        if let Some(record) = answered(elicitation, content) {
            self.flush_streamed_text(cx);
            self.end_thoughts();
            self.push_notice(record, false);
        }
    }

    /// Shows the conversation as the agent replayed it from now on. Some agents go on in a session
    /// without replaying it, and then what was kept of it is all there is to show.
    pub(in crate::thread) fn leave_stored_tail(&mut self) {
        self.stored_tail_as_kept = None;
        let Some(tail) = self.stored_tail.take() else {
            return;
        };
        if self.has_conversation() {
            self.keep_refusals_of(&tail);
            self.apply_kept_refusals();
            let prompts = self.stored_turn_prompts.clone();
            let stopped = self.stored_stopped_at;
            self.entries
                .keep_marks(&tail, &prompts, stopped, &mut self.turn_prompt_entries);
            // `keep_marks` inserted and removed entries at replay-time
            // places, so the starts recorded while loading no longer point
            // at their prompts; remapping them through every change (in
            // `keep_marks`) and keeping only those still at a `User` leaves
            // the replay-recorded starts usable when the stored seam is
            // empty or cleared, where rebuilt_starts finds nothing.
            let rebuilt = rebuilt_starts(&self.entries, &tail, &prompts);
            valid_starts(&self.entries, &mut self.turn_prompt_entries);
            if !rebuilt.is_empty() {
                self.turn_prompt_entries = rebuilt;
            }
        } else {
            let replayed = self.entries.take();
            let offset = tail.len();
            self.entries.extend(tail.iter().cloned().chain(replayed));
            self.tool_diffs_may_wait = true;
            // The kept end is now the entries at its places; a replayed
            // prompt after it stands `offset` later. When the stored seam
            // is empty or cleared, the replay-recorded starts are the
            // only ones left, so keep them instead of discarding them.
            if self.stored_turn_prompts.is_empty() {
                for start in &mut self.turn_prompt_entries {
                    *start += offset;
                }
            } else {
                self.turn_prompt_entries = self.stored_turn_prompts.clone();
            }
        }
        self.entries.tell_again();
    }

    /// Drops the kept end of the conversation for the one the agent goes on to tell.
    pub(in crate::thread) fn replace_stored_tail(&mut self) {
        self.stored_tail_as_kept = None;
        if let Some(tail) = self.stored_tail.take() {
            // The rest of the replay may still come: a refused tool is found by
            // its id whenever it arrives, but which of two equal prompts a turn
            // answers is only certain once the load has ended.
            self.keep_refusals_of(&tail);
            self.kept_marks = tail.iter().cloned().collect();
            self.kept_turn_prompts = std::mem::take(&mut self.stored_turn_prompts);
            self.kept_stopped_at = self.stored_stopped_at.take();
            self.entries.tell_again();
        }
    }

    /// Puts what the kept end of an early handover says into the turns of the
    /// finished replay, and rebuilds the turn starts it shifted, as
    /// `leave_stored_tail` does.
    pub(in crate::thread) fn place_kept_marks(&mut self) {
        let tail = std::mem::take(&mut self.kept_marks);
        let prompts = std::mem::take(&mut self.kept_turn_prompts);
        let stopped = self.kept_stopped_at.take();
        if tail.is_empty() {
            return;
        }
        self.entries
            .keep_marks(&tail, &prompts, stopped, &mut self.turn_prompt_entries);
        let rebuilt = rebuilt_starts(&self.entries, &tail, &prompts);
        valid_starts(&self.entries, &mut self.turn_prompt_entries);
        if !rebuilt.is_empty() {
            self.turn_prompt_entries = rebuilt;
        }
    }

    fn keep_refusals_of(&mut self, tail: &[ThreadEntry]) {
        self.kept_refusals = tail
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Tool(tool) => match tool.failure {
                    Some(ToolFailure::Denied | ToolFailure::StoppedBeforeAllowed) => {
                        tool.failure.map(|failure| (tool.id.clone(), failure))
                    }
                    Some(ToolFailure::Cancelled) | None => None,
                },
                ThreadEntry::User { .. }
                | ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_) => None,
            })
            .collect();
    }

    /// Puts the refusals the kept end knows onto tools that have arrived since,
    /// and says so in the steps of the agent. A tool the agent reports as
    /// cancelled stays cancelled.
    pub(in crate::thread) fn apply_kept_refusals(&mut self) {
        let mut matched = Vec::new();
        for (id, failure) in &self.kept_refusals {
            let Some(tool) = self.entries.tool_mut(id) else {
                continue;
            };
            if tool.status != ToolCallStatus::Failed {
                continue;
            }
            matched.push(id.clone());
            match failure {
                ToolFailure::Denied if tool.failure != Some(ToolFailure::Cancelled) => {
                    tool.failure = Some(ToolFailure::Denied);
                    tool.output = None;
                }
                ToolFailure::StoppedBeforeAllowed
                    if tool.failure == Some(ToolFailure::Cancelled) =>
                {
                    tool.failure = Some(ToolFailure::StoppedBeforeAllowed);
                }
                ToolFailure::Denied
                | ToolFailure::StoppedBeforeAllowed
                | ToolFailure::Cancelled => {}
            }
        }
        self.kept_refusals.retain(|(id, _)| !matched.contains(id));
    }

    /// Drops what the kept end knows when a new prompt of the user starts, so
    /// it cannot reach a later turn of the same words.
    pub(in crate::thread) fn forget_kept_tail(&mut self) {
        self.kept_refusals.clear();
        self.kept_marks.clear();
        self.kept_turn_prompts.clear();
        self.kept_stopped_at = None;
        self.stored_turn_prompts.clear();
        self.stored_stopped_at = None;
    }

    /// Drops what the kept end knows when a new kept end is shown or the
    /// session changes, so it cannot reach a conversation it was not kept
    /// from.
    pub(in crate::thread) fn forget_kept_tail_for_new_session(&mut self) {
        self.forget_kept_tail();
        self.stored_tail = None;
        self.stored_tail_as_kept = None;
    }
}

/// Where each turn start the kept end knows now stands in `entries`.
/// A prompt with [`later_alike`] alike prompts after it in the kept end is
/// the nth-from-last alike user entry in the replayed entries, so an
/// earlier turn with the same words is not picked for it.
fn rebuilt_starts(entries: &[ThreadEntry], tail: &[ThreadEntry], prompts: &[usize]) -> Vec<usize> {
    let mut rebuilt = Vec::new();
    for at in prompts {
        let Some(ThreadEntry::User { text }) = tail.get(*at) else {
            continue;
        };
        let alike = tail
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, entry)| matches!(entry, ThreadEntry::User { text: kept } if kept == text))
            .position(|(index, _)| index == *at);
        let Some(alike) = alike else {
            continue;
        };
        if let Some((index, _)) = entries
            .iter()
            .enumerate()
            .rev()
            .filter(
                |(_, entry)| matches!(entry, ThreadEntry::User { text: shown } if shown == text),
            )
            .nth(alike)
        {
            rebuilt.push(index);
        }
    }
    rebuilt.sort_unstable();
    rebuilt.dedup();
    rebuilt
}
