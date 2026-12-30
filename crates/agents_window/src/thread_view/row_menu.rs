//! The menu a right click opens on the transcript.

use std::fmt::Write as _;

use agent_client_protocol_schema::v1::ToolKind;
use gpui::{App, ClipboardItem, Context, Entity, Window};
use serde_json::Value;
use ui::{ContextMenu, prelude::*};

use super::{
    file_cards::file_menu,
    links::link_entries,
    timeline::Timeline,
    tool_body::{ToolLook, ToolSection, tool_sections},
};
use crate::thread::{AgentThread, ThreadEntry, ToolEntry};

fn append_part(text: &mut String, part: &str) {
    if part.trim().is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(part);
}

fn raw_output_text(raw: &Value) -> Option<String> {
    match raw {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

pub(super) fn tool_text(tool: &ToolEntry, look: ToolLook) -> Option<String> {
    let sections = tool_sections(look, tool);
    if sections.is_empty() {
        return None;
    }
    let mut text = String::new();
    for section in &sections {
        match section {
            ToolSection::Diff { diff, .. } => {
                let part = diff.text();
                append_part(&mut text, &part);
            }
            ToolSection::Output(output) => append_part(&mut text, &output.full),
            ToolSection::Command {
                command, output, ..
            } => match output {
                Some(output) => append_part(&mut text, &output.full),
                None => append_part(&mut text, command),
            },
            ToolSection::Lines { lines, .. } => {
                let part = lines.text();
                append_part(&mut text, &part);
            }
            ToolSection::Todo(_)
            | ToolSection::Answers(_)
            | ToolSection::Sources(_)
            | ToolSection::Pictures(_)
            | ToolSection::Subagents(_) => {}
        }
    }
    let has_raw_output = sections.iter().any(|section| {
        matches!(
            section,
            ToolSection::Todo(_) | ToolSection::Answers(_) | ToolSection::Sources(_)
        )
    });
    if has_raw_output && let Some(raw) = tool.raw_output.as_ref().and_then(raw_output_text) {
        append_part(&mut text, &raw);
    }
    (!text.trim().is_empty()).then_some(text)
}

/// What copying one row of the transcript copies.
fn row_text(entry: &ThreadEntry, look: ToolLook) -> Option<String> {
    let text = match entry {
        ThreadEntry::User { text } | ThreadEntry::Notice { text, .. } => text.to_string(),
        ThreadEntry::Assistant { text, .. } | ThreadEntry::Thought { text, .. } => text.clone(),
        ThreadEntry::Tool(tool) if tool.kind == ToolKind::SwitchMode => {
            return tool
                .plan_text()
                .map(|plan| plan.to_string())
                .or_else(|| tool_text(tool, look));
        }
        ThreadEntry::Tool(tool) => return tool_text(tool, look),
        ThreadEntry::TurnEnd(_) | ThreadEntry::Subagent(_) => return None,
    };
    (!text.trim().is_empty()).then_some(text)
}

/// The messages of both sides as Markdown.
fn conversation_text(thread: &AgentThread) -> String {
    let mut conversation = String::new();
    let mut speaker = None;
    for entry in thread.shown_entries() {
        let (name, text) = match entry {
            ThreadEntry::User { text } => ("You", text.trim()),
            ThreadEntry::Assistant { text, .. } => (thread.harness.name(), text.trim()),
            ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => continue,
        };
        if text.is_empty() {
            continue;
        }
        if speaker != Some(name) {
            write!(conversation, "## {name}\n\n").ok();
            speaker = Some(name);
        }
        write!(conversation, "{text}\n\n").ok();
    }
    conversation.truncate(conversation.trim_end().len());
    conversation
}

pub(super) fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

impl Timeline {
    pub(super) fn row_menu(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ContextMenu> {
        if let Some((file, is_missing)) = self.pressed_file.take() {
            let project = self.thread.read(cx).working_directory().to_path_buf();
            return file_menu(&file, is_missing, Some(project), window, cx);
        }
        let thread = self.thread.read(cx);
        let entry = thread.shown_entries().get(row);
        let markdown = match entry {
            Some(ThreadEntry::Assistant { markdown, .. }) => Some(markdown.clone()),
            Some(ThreadEntry::User { .. }) => self
                .messages
                .get(row)
                .and_then(Option::as_ref)
                .map(|message| message.markdown.clone()),
            Some(ThreadEntry::Thought { .. }) => self
                .row_key(row)
                .and_then(|key| self.thoughts.get(&key).cloned()),
            Some(
                ThreadEntry::Tool(_)
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_),
            )
            | None => None,
        };
        let selection = markdown
            .as_ref()
            .and_then(|markdown| markdown.read(cx).context_menu_selected_text().cloned());
        let link = markdown
            .as_ref()
            .and_then(|markdown| markdown.read(cx).context_menu_link().cloned());
        let look = ToolLook::of(thread.harness);
        // A closed group is one line, so it copies what all of its steps printed.
        let group = self
            .folded_run_at(row)
            .filter(|(run, key)| {
                run.rows.start == row && run.rows.len() > 1 && !self.is_expanded(key, false)
            })
            .and_then(|(run, _)| thread.shown_entries().get(run.rows.clone()))
            .map(|entries| {
                let mut text = String::new();
                for entry in entries {
                    if let ThreadEntry::Tool(tool) = entry
                        && let Some(part) = tool_text(&tool, look)
                    {
                        append_part(&mut text, &part);
                    }
                }
                text
            })
            .filter(|text| !text.is_empty());
        let (copy_label, text) = match entry {
            Some(entry) => (
                match entry {
                    ThreadEntry::Tool(_) => "Copy Output",
                    ThreadEntry::User { .. }
                    | ThreadEntry::Assistant { .. }
                    | ThreadEntry::Thought { .. }
                    | ThreadEntry::Notice { .. }
                    | ThreadEntry::TurnEnd(_)
                    | ThreadEntry::Subagent(_) => "Copy Message",
                },
                row_text(entry, look),
            ),
            None => ("Copy Message", None),
        };
        let (copy_label, text) = match group {
            Some(group) => ("Copy Output", Some(group)),
            None => (copy_label, text),
        };
        let timeline = cx.weak_entity();
        ContextMenu::build(window, cx, move |menu, _, _| {
            let to_top = timeline.clone();
            let to_end = timeline.clone();
            menu.when_some(selection, |menu, selection| {
                menu.entry("Copy Selection", None, move |_, cx| {
                    copy(selection.to_string(), cx)
                })
            })
            .when_some(link, link_entries)
            .when_some(text, |menu, text| {
                menu.entry(copy_label, None, move |_, cx| copy(text.clone(), cx))
            })
            .entry("Copy Conversation as Markdown", None, move |_, cx| {
                timeline
                    .update(cx, |this, cx| {
                        let conversation = conversation_text(this.thread.read(cx));
                        copy(conversation, cx)
                    })
                    .ok();
            })
            .separator()
            .entry("Scroll to Top", None, move |_, cx| {
                to_top.update(cx, |this, cx| this.scroll_to_row(0, cx)).ok();
            })
            .entry("Scroll to Bottom", None, move |_, cx| {
                to_end.update(cx, |this, cx| this.follow_end(cx)).ok();
            })
        })
    }
}
