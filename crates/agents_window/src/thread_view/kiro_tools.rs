//! Kiro's tool calls: what they did, read from the arguments and results it sends.

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use serde_json::Value;
use ui::prelude::*;

use super::format::tool_label;
use crate::thread::{ToolEntry, command_summary::command_label};

pub(super) fn kiro_fallback_label(tool: &ToolEntry) -> SharedString {
    let label = tool_label(tool);
    let lower = label.to_lowercase();
    let done = tool.status == ToolCallStatus::Completed;
    let ran = done || tool.status == ToolCallStatus::Failed && tool.failure.is_none();
    match lower.as_str() {
        "ran run command" | "run command" => {
            if ran {
                "Ran command".into()
            } else {
                "Running command".into()
            }
        }
        "read file" => {
            if done {
                "Read file".into()
            } else {
                "Reading file".into()
            }
        }
        "write file" => {
            if done {
                "Wrote file".into()
            } else {
                "Writing file".into()
            }
        }
        "edit file" => {
            if done {
                "Edited file".into()
            } else {
                "Editing file".into()
            }
        }
        _ => label,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KiroToolKind {
    Command,
    Read,
    Write,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KiroToolView {
    pub(crate) kind: KiroToolKind,
    pub(crate) label: SharedString,
    pub(crate) summary: Option<SharedString>,
    pub(crate) command: Option<String>,
    pub(crate) output: Option<String>,
    pub(crate) lines: Vec<String>,
    pub(crate) line_start: usize,
    pub(crate) text: Option<String>,
}

fn kiro_parsed(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                serde_json::from_str::<Value>(trimmed)
                    .ok()
                    .or_else(|| Some(value.clone()))
            } else {
                Some(value.clone())
            }
        }
        Value::Null => None,
        other => Some(other.clone()),
    }
}

fn kiro_value_text(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(field) = value.get(*key) else {
            continue;
        };
        match field {
            Value::String(text) if !text.trim().is_empty() => return Some(text.clone()),
            Value::Null | Value::String(_) => {}
            Value::Object(map) => {
                let nested = ["text", "output", "content"]
                    .into_iter()
                    .filter_map(|key| map.get(key).and_then(Value::as_str))
                    .find(|text| !text.trim().is_empty());
                if let Some(nested) = nested {
                    return Some(nested.to_string());
                }
                return Some(field.to_string());
            }
            other => return Some(other.to_string()),
        }
    }
    None
}

fn kiro_number(value: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        let Some(field) = value.get(*key) else {
            continue;
        };
        if let Some(number) = field.as_u64() {
            return Some(number);
        }
        if let Some(number) = field.as_i64() {
            if let Ok(number) = u64::try_from(number) {
                return Some(number);
            }
            continue;
        }
        if let Some(number) = field.as_f64().filter(|number| *number >= 0.) {
            return Some(number.round() as u64);
        }
    }
    None
}

pub(super) fn clean_kiro_command_output(output: &str) -> String {
    let lines = output
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.eq_ignore_ascii_case("output:")
                && !trimmed.eq_ignore_ascii_case("output")
                && !trimmed.starts_with("Exit Code:")
                && !trimmed.starts_with("Exit code:")
        })
        .collect::<Vec<_>>();
    let mut cleaned = lines
        .into_iter()
        .skip_while(|line| line.trim().is_empty())
        .collect::<Vec<_>>();
    while cleaned.last().is_some_and(|line| line.trim().is_empty()) {
        cleaned.pop();
    }
    cleaned.join("\n")
}

fn kiro_command_output(tool: &ToolEntry) -> Option<String> {
    if let Some(parsed) = kiro_parsed(tool.raw_output.as_ref()) {
        match &parsed {
            Value::Object(_) => {
                if let Some(text) = kiro_value_text(&parsed, &["output"]) {
                    let cleaned = clean_kiro_command_output(&text);
                    if !cleaned.trim().is_empty() {
                        return Some(cleaned);
                    }
                }
            }
            Value::String(text) => {
                let cleaned = clean_kiro_command_output(text);
                if !cleaned.trim().is_empty() {
                    return Some(cleaned);
                }
            }
            _ => {}
        }
    }
    tool.output
        .as_deref()
        .map(clean_kiro_command_output)
        .filter(|output| !output.trim().is_empty())
}

fn kiro_exit_code(tool: &ToolEntry) -> Option<u64> {
    let parsed = kiro_parsed(tool.raw_output.as_ref())?;
    // A loaded session has it only in the text.
    if let Value::String(text) = &parsed {
        let code = text
            .lines()
            .rev()
            .find_map(|line| line.trim().strip_prefix("Exit Code:"))?;
        return code.trim().parse().ok();
    }
    let object = parsed.as_object()?;
    let value = object.get("exitCode").or_else(|| object.get("exit_code"))?;
    if let Some(code) = value.as_i64() {
        return u64::try_from(code).ok();
    }
    value.as_u64()
}

fn extract_kiro_file_content(text: &str) -> Option<String> {
    let open = "<content>";
    let close = "</content>";
    let start = text.find(open)? + open.len();
    let rest = text.get(start..)?;
    let end = rest.find(close).unwrap_or(rest.len());
    let inner = rest.get(..end)?;
    Some(
        inner
            .trim_matches(|character| character == '\n' || character == '\r')
            .to_string(),
    )
}

fn kiro_read_lines(tool: &ToolEntry) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(parsed) = kiro_parsed(tool.raw_output.as_ref()) {
        match &parsed {
            Value::Object(_) => {
                for key in ["message", "output", "content"] {
                    if let Some(text) = kiro_value_text(&parsed, &[key]) {
                        candidates.push(text);
                    }
                }
            }
            Value::String(text) => candidates.push(text.clone()),
            _ => {}
        }
    }
    if let Some(output) = tool.output.as_ref() {
        candidates.push(output.to_string());
    }
    for candidate in &candidates {
        if let Some(content) = extract_kiro_file_content(candidate) {
            return content.lines().map(str::to_string).collect();
        }
    }
    for candidate in candidates {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('{') {
            return trimmed.lines().map(str::to_string).collect();
        }
    }
    Vec::new()
}

fn kiro_file_name(path: &str) -> String {
    let path = path.strip_prefix("file://").unwrap_or(path);
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(trimmed)
        .to_string()
}

fn kiro_range_summary(input: &Value) -> Option<SharedString> {
    let offset = kiro_number(input, &["offset"]).map(|offset| offset.max(1));
    let limit = kiro_number(input, &["limit"]);
    match (offset, limit) {
        (Some(offset), Some(limit)) if limit > 0 => Some(
            format!(
                "lines {offset}-{}",
                offset.saturating_add(limit).saturating_sub(1)
            )
            .into(),
        ),
        (Some(offset), _) => Some(format!("from line {offset}").into()),
        (None, Some(limit)) => Some(
            if limit == 1 {
                "1 line".to_string()
            } else {
                format!("{limit} lines")
            }
            .into(),
        ),
        _ => None,
    }
}

fn kiro_line_count_summary(count: usize) -> SharedString {
    if count == 1 {
        "1 line".into()
    } else {
        format!("{count} lines").into()
    }
}

pub(crate) fn kiro_tool_view(tool: &ToolEntry) -> Option<KiroToolView> {
    let input = kiro_parsed(tool.raw_input.as_ref())?;
    let object = input.as_object()?;
    let done = tool.status == ToolCallStatus::Completed;
    if let Some(command) = object
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|command| !command.is_empty())
    {
        let is_done = !matches!(
            tool.status,
            ToolCallStatus::Pending | ToolCallStatus::InProgress
        );
        let label = command_label(command, is_done).into();
        let summary = kiro_exit_code(tool)
            .filter(|code| *code != 0)
            .map(|code| format!("exit {code}").into());
        let output = kiro_command_output(tool);
        return Some(KiroToolView {
            kind: KiroToolKind::Command,
            label,
            summary,
            command: Some(command.to_string()),
            output,
            lines: Vec::new(),
            line_start: 1,
            text: None,
        });
    }
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())?;
    let tool_name = tool.tool_name.as_deref().unwrap_or_default().to_lowercase();
    let title = tool.title.to_lowercase();
    let is_read =
        tool.kind == ToolKind::Read || tool_name.contains("read") || title.contains("read");
    let is_write = tool_name.contains("write")
        || title.contains("write")
        || tool_name.contains("create")
        || title.contains("create");
    let is_edit =
        tool.kind == ToolKind::Edit || tool_name.contains("edit") || title.contains("edit");
    let file_name = kiro_file_name(path);
    if is_read && !is_write && !is_edit {
        let verb = if done { "Read" } else { "Reading" };
        let lines = kiro_read_lines(tool);
        let line_start = kiro_number(&input, &["offset"])
            .map(|offset| usize::try_from(offset).unwrap_or(1).max(1))
            .unwrap_or(1);
        return Some(KiroToolView {
            kind: KiroToolKind::Read,
            label: format!("{verb} {file_name}").into(),
            summary: kiro_range_summary(&input),
            command: None,
            output: None,
            lines,
            line_start,
            text: None,
        });
    }
    if is_write || is_edit || object.contains_key("text") || !tool.diffs.is_empty() {
        let write = is_write
            || (!is_edit
                && tool
                    .diffs
                    .first()
                    .is_some_and(|diff| diff.file.old_text.is_none()));
        let kind = if write {
            KiroToolKind::Write
        } else {
            KiroToolKind::Edit
        };
        let verb = match (kind, done) {
            (KiroToolKind::Write, true) => "Wrote",
            (KiroToolKind::Write, false) => "Writing",
            (KiroToolKind::Edit, true) => "Edited",
            _ => "Editing",
        };
        let text = object
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                object
                    .get("content")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        let summary = text
            .as_ref()
            .map(|text| kiro_line_count_summary(text.lines().count()));
        return Some(KiroToolView {
            kind,
            label: format!("{verb} {file_name}").into(),
            summary,
            command: None,
            output: None,
            lines: Vec::new(),
            line_start: 1,
            text,
        });
    }
    None
}

mod panel;

pub(super) fn kiro_tool_has_details(view: &KiroToolView, tool: &ToolEntry) -> bool {
    match view.kind {
        KiroToolKind::Command => view.command.is_some() || view.output.is_some(),
        KiroToolKind::Read => !view.lines.is_empty(),
        KiroToolKind::Write | KiroToolKind::Edit => {
            !tool.diffs.is_empty()
                || view.text.is_some()
                || tool
                    .output
                    .as_ref()
                    .is_some_and(|output| output.as_ref().is_some())
        }
    }
}

#[cfg(test)]
mod tests;
