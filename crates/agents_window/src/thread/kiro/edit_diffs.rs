//! The diffs of Kiro's edits, which it sends empty or only in a tool's input.

use agent_client_protocol_schema::v1 as schema;
use serde_json::Value;

use crate::thread::{ComputedDiff, ToolEntry};

const WRITE_FILE_TITLE: &str = "Write File";

fn kiro_edit_diff(title: Option<&str>, raw_input: Option<&Value>) -> Option<schema::Diff> {
    let input = raw_input?;
    let path = input
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())?;
    if let Some(new_text) = input.get("newStr").and_then(Value::as_str) {
        // Without an old text this would be a whole file, but it is put into one.
        let old_text = input
            .get("oldStr")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Some(
            schema::Diff::new(path.to_string(), new_text.to_string())
                .old_text(old_text.to_string()),
        );
    }
    let written = input
        .get("text")
        .and_then(Value::as_str)
        .filter(|_| title == Some(WRITE_FILE_TITLE))?;
    Some(schema::Diff::new(path.to_string(), written.to_string()))
}

fn is_placeholder_diff(content: &schema::ToolCallContent) -> bool {
    matches!(
        content,
        schema::ToolCallContent::Diff(diff)
            if diff.path.as_os_str().is_empty()
                || diff.new_text.is_empty()
                    && diff.old_text.as_ref().is_none_or(|old| old.is_empty())
    )
}

pub(super) fn sent_diff(diff: &ComputedDiff) -> schema::Diff {
    schema::Diff::new(diff.file.path.clone(), diff.file.new_text.clone())
        .old_text(diff.file.old_text.clone())
}

fn kiro_edit_content(
    content: Option<&[schema::ToolCallContent]>,
    title: Option<&str>,
    raw_input: Option<&Value>,
    previous: Option<&ToolEntry>,
) -> Option<Vec<schema::ToolCallContent>> {
    let given = content.unwrap_or_default();
    let has_placeholder = given.iter().any(is_placeholder_diff);
    let has_diff = given.iter().any(|content| {
        matches!(content, schema::ToolCallContent::Diff(_)) && !is_placeholder_diff(content)
    });
    let title = title.or_else(|| previous.map(|tool| tool.title.as_ref()));
    let restored = if has_diff {
        Vec::new()
    } else if let Some(diff) = kiro_edit_diff(title, raw_input) {
        vec![diff]
    } else {
        match previous.filter(|_| content.is_some()) {
            Some(tool) if !tool.diffs.is_empty() => tool.diffs.iter().map(sent_diff).collect(),
            Some(tool) => kiro_edit_diff(title, tool.raw_input.as_ref())
                .into_iter()
                .collect(),
            None => Vec::new(),
        }
    };
    // Kiro says that a file it creates was empty before, which Review would list as modified.
    let writes_from_nothing =
        title == Some(WRITE_FILE_TITLE) && given.iter().any(starts_from_empty_text);
    if restored.is_empty() && !has_placeholder && !writes_from_nothing {
        return None;
    }
    Some(
        given
            .iter()
            .filter(|content| !is_placeholder_diff(content))
            .cloned()
            .chain(restored.into_iter().map(schema::ToolCallContent::Diff))
            .map(|mut content| {
                if writes_from_nothing
                    && starts_from_empty_text(&content)
                    && let schema::ToolCallContent::Diff(diff) = &mut content
                {
                    diff.old_text = None;
                }
                content
            })
            .collect(),
    )
}

fn starts_from_empty_text(content: &schema::ToolCallContent) -> bool {
    matches!(
        content,
        schema::ToolCallContent::Diff(diff)
            if diff.old_text.as_deref() == Some("") && !diff.new_text.is_empty()
    )
}

pub(super) fn kiro_call_content(
    tool_call: &schema::ToolCall,
    previous: Option<&ToolEntry>,
) -> Option<Vec<schema::ToolCallContent>> {
    kiro_edit_content(
        Some(&tool_call.content),
        Some(&tool_call.title),
        tool_call.raw_input.as_ref(),
        previous,
    )
}

pub(super) fn kiro_edit_tool_update(
    update: &schema::ToolCallUpdate,
    previous: Option<&ToolEntry>,
) -> Option<schema::ToolCallUpdate> {
    let content = kiro_edit_content(
        update.fields.content.as_deref(),
        update.fields.title.as_deref(),
        update.fields.raw_input.as_ref(),
        previous,
    )?;
    let mut update = update.clone();
    update.fields.content = Some(content);
    Some(update)
}

#[cfg(test)]
mod tests;
