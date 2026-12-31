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
    kept: Kept,
    at_turn_start: bool,
}

impl Mark {
    /// Whether placing this mark ends its turn, rather than sitting inside
    /// or before it.
    fn ends_turn(&self) -> bool {
        match &self.kept {
            Kept::TurnEnd(_) => true,
            Kept::Notice { text, .. } => {
                (text.as_ref() == STOPPED
                    || text.as_ref() == "The agent refused to continue."
                    || text.as_ref() == "The agent hit its token limit."
                    || text.as_ref() == "The agent hit its limit of requests for one turn.")
                    && !self.at_turn_start
            }
        }
    }
}

fn shares(tail: &[ThreadEntry], start: usize, index: usize) -> (usize, usize) {
    let mut answers = 0;
    let mut tools = 0;
    for entry in tail.iter().take(index).skip(start + 1) {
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

fn marks(tail: &[ThreadEntry]) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut turn = None;
    for (index, entry) in tail.iter().enumerate() {
        match entry {
            ThreadEntry::User { text } => turn = Some((index, text)),
            // An end entry without numbers shows nothing; there is nothing to keep.
            ThreadEntry::TurnEnd(stats) if stats.has_numbers() => {
                if let Some((start, prompt)) = turn {
                    marks.push(Mark {
                        prompt: prompt.clone(),
                        later_alike: later_alike(tail, start, prompt),
                        answers_before: 0,
                        tools_before: 0,
                        kept: Kept::TurnEnd(stats.clone()),
                        at_turn_start: false,
                    });
                }
            }
            ThreadEntry::TurnEnd(_) => {}
            ThreadEntry::Notice { text, kind }
                if *kind != NoticeKind::Compacting && text.as_ref() != COMPACTING_NOTICE =>
            {
                let known_mark = text == STOPPED || text.starts_with(QUESTION_PREFIX);
                if let Some((start, prompt)) = turn {
                    let (answers_before, tools_before) = shares(tail, start, index);
                    marks.push(Mark {
                        prompt: prompt.clone(),
                        later_alike: later_alike(tail, start, prompt),
                        answers_before,
                        tools_before,
                        kept: Kept::Notice {
                            text: text.clone(),
                            kind: *kind,
                        },
                        at_turn_start: false,
                    });
                } else if !known_mark && let Some((start, prompt)) = next_user(tail, index + 1) {
                    marks.push(Mark {
                        prompt: prompt.clone(),
                        later_alike: later_alike(tail, start, prompt),
                        answers_before: 0,
                        tools_before: 0,
                        kept: Kept::Notice {
                            text: text.clone(),
                            kind: *kind,
                        },
                        at_turn_start: true,
                    });
                }
            }
            ThreadEntry::Notice { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Subagent(_) => {}
        }
    }
    marks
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

/// Where a mark belongs in the replayed turn: to be inserted there, or
/// already there (the replay carries the turn's end itself).
enum Place {
    Insert(usize),
    AlreadyAt(usize),
    Nowhere,
}

impl Transcript {
    /// Puts the marks of `tail` into the turns they belong to.
    pub(in crate::thread) fn keep_marks(&mut self, tail: &[ThreadEntry]) {
        for mark in &marks(tail) {
            let already_there = match &mark.kept {
                Kept::Notice { text, kind } => {
                    let is_known = text == STOPPED || text.starts_with(QUESTION_PREFIX);
                    !is_known
                        && self.iter().any(|entry| {
                            matches!(entry, ThreadEntry::Notice { text: kept, kind: kept_kind }
                                if kept == text && kept_kind == kind)
                        })
                }
                Kept::TurnEnd(_) => false,
            };
            if already_there {
                continue;
            }
            match self.place_of(mark) {
                Place::Insert(index) => {
                    let entry = match &mark.kept {
                        Kept::Notice { text, kind } => ThreadEntry::Notice {
                            text: text.clone(),
                            kind: *kind,
                        },
                        Kept::TurnEnd(stats) => ThreadEntry::TurnEnd(stats.clone()),
                    };
                    self.insert(index, entry);
                    // The kept end says the turn was over: record its end, as
                    // `note_turn_ended` did when it ended live, or the replayed
                    // prompt reads as unanswered and is sent again on the next
                    // restart. Only a mark that ends a turn counts: a notice at
                    // the turn's start, or one inside it, ends nothing.
                    if mark.ends_turn() {
                        self.note_turn_ended(index);
                    }
                }
                // The replay already carries this turn's end (an agent's own
                // `Stopped.` notice, or a `TurnEnd`): nothing to insert, but
                // the end still has to be recorded, as above.
                Place::AlreadyAt(index) => {
                    if mark.ends_turn() {
                        self.note_turn_ended(index);
                    }
                }
                Place::Nowhere => {}
            }
        }
    }

    fn place_of(&self, mark: &Mark) -> Place {
        let Some(start) = self
            .iter()
            .enumerate()
            .rev()
            .filter(
                |(_, entry)| matches!(entry, ThreadEntry::User { text } if *text == mark.prompt),
            )
            .nth(mark.later_alike)
            .map(|(index, _)| index)
        else {
            return Place::Nowhere;
        };
        if mark.at_turn_start {
            return Place::Insert(start);
        }
        let turn = self
            .iter()
            .skip(start + 1)
            .take_while(|entry| !matches!(entry, ThreadEntry::User { .. }))
            .collect::<Vec<_>>();
        let end = start + 1 + turn.len();
        match &mark.kept {
            Kept::TurnEnd(_) => {
                let existing = turn
                    .iter()
                    .position(|entry| matches!(entry, ThreadEntry::TurnEnd(_)));
                match existing {
                    Some(offset) => Place::AlreadyAt(start + 1 + offset),
                    None => Place::Insert(end),
                }
            }
            Kept::Notice { text, .. } if text == STOPPED => {
                // Claude Code's replay says it itself.
                let existing = turn.iter().position(
                    |entry| matches!(entry, ThreadEntry::Notice { text, .. } if text == STOPPED),
                );
                match existing {
                    Some(offset) => Place::AlreadyAt(start + 1 + offset),
                    None => Place::Insert(end),
                }
            }
            Kept::Notice { .. } => {
                let before = place_offset(&turn, mark.answers_before, mark.tools_before);
                Place::Insert(before.map_or(end, |offset| start + 1 + offset))
            }
        }
    }

    fn insert(&mut self, index: usize, entry: ThreadEntry) {
        if index >= self.entries.len() {
            self.push(entry);
            return;
        }
        self.entries.insert(index, entry);
        self.index_all();
        self.user_images = with_room(std::mem::take(&mut self.user_images), index);
        self.user_image_numbers = with_room(std::mem::take(&mut self.user_image_numbers), index);
        self.answer_images = with_room(std::mem::take(&mut self.answer_images), index);
        self.answer_files = with_room(std::mem::take(&mut self.answer_files), index);
        self.turn_files = with_room(std::mem::take(&mut self.turn_files), index);
        self.answered_ends = with_room_set(std::mem::take(&mut self.answered_ends), index);
        self.unprompted_ends = with_room_set(std::mem::take(&mut self.unprompted_ends), index);
        for (end, prompt, _) in self.turn_files_ends.values_mut() {
            if *end >= index {
                *end += 1;
            }
            if *prompt >= index {
                *prompt += 1;
            }
        }
        self.tell_again();
    }
}

fn with_room_set(
    beside: std::collections::HashSet<usize>,
    added: usize,
) -> std::collections::HashSet<usize> {
    beside
        .into_iter()
        .map(|entry| if entry >= added { entry + 1 } else { entry })
        .collect()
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
        let Some(tail) = self.stored_tail.take() else {
            return;
        };
        if self.has_conversation() {
            self.keep_refusals_of(&tail);
            self.apply_kept_refusals();
            self.entries.keep_marks(&tail);
        } else {
            let replayed = self.entries.take();
            self.entries.extend(tail.iter().cloned().chain(replayed));
            self.tool_diffs_may_wait = true;
        }
        self.entries.tell_again();
    }

    /// Drops the kept end of the conversation for the one the agent goes on to tell.
    pub(in crate::thread) fn replace_stored_tail(&mut self) {
        if let Some(tail) = self.stored_tail.take() {
            // The rest of the replay may still come: a refused tool is found by
            // its id whenever it arrives, but which of two equal prompts a turn
            // answers is only certain once the load has ended.
            self.keep_refusals_of(&tail);
            self.kept_marks = tail.iter().cloned().collect();
            self.entries.tell_again();
        }
    }

    /// Puts what the kept end of an early handover says into the turns of the
    /// finished replay.
    pub(in crate::thread) fn place_kept_marks(&mut self) {
        let tail = std::mem::take(&mut self.kept_marks);
        self.entries.keep_marks(&tail);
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
    }

    /// Drops what the kept end knows when a new kept end is shown or the
    /// session changes, so it cannot reach a conversation it was not kept
    /// from.
    pub(in crate::thread) fn forget_kept_tail_for_new_session(&mut self) {
        self.forget_kept_tail();
        self.stored_tail = None;
    }
}
