use std::path::PathBuf;

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use anyhow::Result;
use gpui::SharedString;
use serde::Deserialize;
use serde_json::{Value, json};

use super::session_file::SessionFile;
use crate::thread::{AgentThread, ToolEntry, ToolReadings, child_sessions::ChildEntry};

pub(crate) struct TranscriptFile(SessionFile);

pub(crate) struct TranscriptRead {
    restarted: bool,
    events: Vec<TranscriptEvent>,
}

enum TranscriptEvent {
    Asked(String),
    Said(String),
    Thought(String),
    Called {
        id: String,
        name: String,
        arguments: Value,
    },
    Returned {
        id: String,
        name: String,
        content: Value,
        details: Value,
        is_error: bool,
    },
}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    message: Option<Value>,
}

#[derive(Default)]
pub(crate) struct SubagentTranscript {
    pub(crate) prompt: Option<SharedString>,
    pub(crate) entries: Vec<ChildEntry>,
}

impl AgentThread {
    pub(crate) fn omp_transcript_file(&self, subagent: &str) -> Option<TranscriptFile> {
        let is_file_name =
            !subagent.is_empty() && !subagent.starts_with('.') && !subagent.contains(['/', '\\']);
        if !is_file_name {
            return None;
        }
        self.omp_session_file(format!("{subagent}.jsonl"))
            .map(TranscriptFile)
    }
}

impl TranscriptFile {
    pub(crate) async fn read_appended(&mut self) -> Result<Option<TranscriptRead>> {
        Ok(self
            .0
            .read_appended()
            .await?
            .map(|appended| TranscriptRead {
                restarted: appended.restarted,
                events: appended
                    .parsed::<Line>()
                    .filter(|line| line.kind == "message")
                    .filter_map(|line| line.message)
                    .flat_map(events_of)
                    .collect(),
            }))
    }
}

fn events_of(mut message: Value) -> Vec<TranscriptEvent> {
    let role = string_of(&message, "role");
    let content = message
        .get_mut("content")
        .map(Value::take)
        .unwrap_or_default();
    match role.as_str() {
        "user" => vec![TranscriptEvent::Asked(text_of_content(&content))],
        "assistant" => content
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(assistant_event)
            .collect(),
        "toolResult" => vec![TranscriptEvent::Returned {
            id: string_of(&message, "toolCallId"),
            name: string_of(&message, "toolName"),
            is_error: message.get("isError").and_then(Value::as_bool) == Some(true),
            details: message
                .get_mut("details")
                .map(Value::take)
                .unwrap_or_default(),
            content,
        }],
        _ => Vec::new(),
    }
}

fn assistant_event(block: &Value) -> Option<TranscriptEvent> {
    let written = |key: &str| Some(string_of(block, key)).filter(|text| !text.trim().is_empty());
    match block.get("type").and_then(Value::as_str)? {
        "text" => written("text").map(TranscriptEvent::Said),
        "thinking" => written("thinking").map(TranscriptEvent::Thought),
        "toolCall" => Some(TranscriptEvent::Called {
            id: string_of(block, "id"),
            name: string_of(block, "name"),
            arguments: block.get("arguments").cloned().unwrap_or_default(),
        }),
        _ => None,
    }
}

fn string_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn text_of_content(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => String::new(),
    }
}

impl SubagentTranscript {
    pub(crate) fn apply(&mut self, read: TranscriptRead) {
        if read.restarted {
            *self = Self::default();
        }
        for event in read.events {
            match event {
                TranscriptEvent::Asked(text) => {
                    if self.prompt.is_none() && self.entries.is_empty() {
                        self.prompt = Some(text.into());
                    } else {
                        self.entries.push(ChildEntry::Received(text));
                    }
                }
                TranscriptEvent::Said(text) => self.entries.push(ChildEntry::Message(text)),
                TranscriptEvent::Thought(text) => self.entries.push(ChildEntry::Thought(text)),
                TranscriptEvent::Called {
                    id,
                    name,
                    arguments,
                } => self
                    .entries
                    .push(ChildEntry::Tool(called_tool(id, &name, Some(arguments)))),
                TranscriptEvent::Returned {
                    id,
                    name,
                    content,
                    details,
                    is_error,
                } => self.finish_tool(id, &name, content, details, is_error),
            }
        }
    }

    fn finish_tool(
        &mut self,
        id: String,
        name: &str,
        content: Value,
        details: Value,
        is_error: bool,
    ) {
        let position = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, ChildEntry::Tool(tool) if tool.id == id.as_str()));
        let position = position.unwrap_or_else(|| {
            self.entries
                .push(ChildEntry::Tool(called_tool(id, name, None)));
            self.entries.len() - 1
        });
        let Some(ChildEntry::Tool(tool)) = self.entries.get_mut(position) else {
            return;
        };
        tool.forget_readings();
        tool.status = if is_error {
            ToolCallStatus::Failed
        } else {
            ToolCallStatus::Completed
        };
        tool.replace_streamed_output(&text_of_content(&content));
        tool.raw_output = Some(json!({"content": content, "details": details}));
    }
}

fn called_tool(id: String, name: &str, arguments: Option<Value>) -> ToolEntry {
    let argument = |key: &str| {
        arguments
            .as_ref()
            .and_then(|arguments| arguments.get(key))
            .and_then(Value::as_str)
    };
    let kind = match name {
        "read" => ToolKind::Read,
        "edit" | "write" | "ast_edit" => ToolKind::Edit,
        "bash" | "eval" => ToolKind::Execute,
        "grep" | "glob" | "find" | "ast_grep" => ToolKind::Search,
        "web_search" | "fetch" | "web_fetch" => ToolKind::Fetch,
        _ => ToolKind::Other,
    };
    let title = argument("i")
        .or_else(|| argument("title"))
        .unwrap_or(name)
        .to_string();
    let paths = argument("path").map(PathBuf::from).into_iter().collect();
    ToolEntry {
        id: id.into(),
        title: title.into(),
        kind,
        status: ToolCallStatus::InProgress,
        paths,
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: arguments,
        tool_name: Some(name.to_string().into()),
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: ToolReadings::default(),
    }
}
