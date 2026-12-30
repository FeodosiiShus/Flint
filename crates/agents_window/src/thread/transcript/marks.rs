//! What Flint says in a transcript that an agent's replay of the session leaves out: that a turn
//! was stopped, and what the user answered to a question.

use gpui::{Context, SharedString};
use serde_json::{Map, Value};
use util::ResultExt as _;

use super::Transcript;
use crate::{
    harness::Harness,
    thread::{
        AgentThread, NoticeKind, ThreadEntry, ToolCallStatus, ToolFailure,
        elicitation::{Elicitation, ElicitationKind, ElicitationResponse, FieldInput},
        notice::COMPACTING_NOTICE,
    },
};

const STOPPED: &str = "Stopped.";
const QUESTION_PREFIX: &str = "Question: ";

struct Mark {
    /// What the user wrote to start the turn the mark is in.
    prompt: SharedString,
    /// How many later turns start with the same words, since only the end of a conversation is
    /// kept, which is counted from its end.
    later_alike: usize,
    answers_before: usize,
    text: SharedString,
    kind: NoticeKind,
    at_turn_start: bool,
}

fn marks(tail: &[ThreadEntry]) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut turn = None;
    for (index, entry) in tail.iter().enumerate() {
        match entry {
            ThreadEntry::User { text } => turn = Some((index, text)),
            ThreadEntry::Notice { text, kind }
                if *kind != NoticeKind::Compacting && text.as_ref() != COMPACTING_NOTICE =>
            {
                let known_mark = text == STOPPED || text.starts_with(QUESTION_PREFIX);
                if let Some((start, prompt)) = turn {
                    marks.push(Mark {
                        prompt: prompt.clone(),
                        later_alike: later_alike(tail, start, prompt),
                        answers_before: answers_before(tail, start, index),
                        text: text.clone(),
                        kind: *kind,
                        at_turn_start: false,
                    });
                } else if !known_mark && let Some((start, prompt)) = next_user(tail, index + 1) {
                    marks.push(Mark {
                        prompt: prompt.clone(),
                        later_alike: later_alike(tail, start, prompt),
                        answers_before: 0,
                        text: text.clone(),
                        kind: *kind,
                        at_turn_start: true,
                    });
                }
            }
            ThreadEntry::Notice { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::TurnEnd(_)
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

fn answers_before(tail: &[ThreadEntry], start: usize, index: usize) -> usize {
    tail.iter()
        .take(index)
        .skip(start)
        .filter(|entry| matches!(entry, ThreadEntry::Assistant { .. }))
        .count()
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
    /// Puts the marks of `tail` into the turns they belong to.
    fn keep_marks(&mut self, tail: &[ThreadEntry]) {
        for mark in marks(tail) {
            let is_mark = mark.text == STOPPED || mark.text.starts_with(QUESTION_PREFIX);
            if !is_mark
                && self.iter().any(|entry| match entry {
                    ThreadEntry::Notice { text, kind } => *text == mark.text && *kind == mark.kind,
                    ThreadEntry::User { .. }
                    | ThreadEntry::Assistant { .. }
                    | ThreadEntry::Thought { .. }
                    | ThreadEntry::Tool(_)
                    | ThreadEntry::TurnEnd(_)
                    | ThreadEntry::Subagent(_) => false,
                })
            {
                continue;
            }
            if let Some(index) = self.place_of(&mark) {
                self.insert(
                    index,
                    ThreadEntry::Notice {
                        text: mark.text,
                        kind: mark.kind,
                    },
                );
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
            .nth(mark.later_alike)?
            .0;
        if mark.at_turn_start {
            return Some(start);
        }
        let turn = self
            .iter()
            .skip(start + 1)
            .take_while(|entry| !matches!(entry, ThreadEntry::User { .. }))
            .collect::<Vec<_>>();
        let end = start + 1 + turn.len();
        if mark.text != STOPPED {
            let next_answer = turn
                .iter()
                .enumerate()
                .filter(|(_, entry)| matches!(entry, ThreadEntry::Assistant { .. }))
                .nth(mark.answers_before);
            return Some(next_answer.map_or(end, |(offset, _)| start + 1 + offset));
        }
        // Claude Code's replay says it itself.
        let is_said = turn
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::Notice { text, .. } if *text == mark.text));
        (!is_said).then_some(end)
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
        self.tell_again();
    }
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
            for entry in tail.iter() {
                let ThreadEntry::Tool(kept) = entry else {
                    continue;
                };
                if kept.failure == Some(ToolFailure::StoppedBeforeAllowed)
                    && let Some(tool) = self.entries.tool_mut(&kept.id)
                    && tool.status == ToolCallStatus::Failed
                    && tool.failure == Some(ToolFailure::Cancelled)
                {
                    tool.failure = Some(ToolFailure::StoppedBeforeAllowed);
                }
            }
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
            self.entries.keep_marks(&tail);
            self.entries.tell_again();
        }
    }
}
