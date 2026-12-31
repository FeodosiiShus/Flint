use super::super::{ThreadEntry, ToolFailure};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandReport {
    Markdown,
    Plain,
}

pub(crate) const REPORT_COMMANDS: &[&str] = &[
    "context",
    "usage",
    "session",
    "jobs",
    "tools",
    "model",
    "models",
    "switch",
    "todo",
    "mcp",
    "memory",
    "advisor",
    "dirs",
    "modelpreset",
    "effort",
    "sampling",
    "changelog",
    "stats",
    "perf",
    "plugins",
    "marketplace",
    "fast",
    "ultrafast",
    "slow",
    "skillful",
    "extended-context",
    "computer",
    "browser",
    "ssh",
    "reload",
    "shake",
    "fresh",
    "pin",
    "unpin",
    "forget-approvals",
    "add-dir",
    "remove-dir",
    "security",
    "prewalk",
    "trace",
    "export",
    "share",
    "dump",
];

const MARKDOWN_REPORT_COMMANDS: &[&str] = &["changelog", "todo"];

pub(crate) fn command_report(entries: &[ThreadEntry], index: usize) -> Option<CommandReport> {
    let previous = index
        .checked_sub(1)
        .and_then(|previous| entries.get(previous))?;
    let ThreadEntry::User { text } = previous else {
        return None;
    };
    let name = text
        .strip_prefix('/')
        .and_then(|rest| rest.split_whitespace().next())?;
    if MARKDOWN_REPORT_COMMANDS.contains(&name) {
        Some(CommandReport::Markdown)
    } else if REPORT_COMMANDS.contains(&name) {
        Some(CommandReport::Plain)
    } else {
        None
    }
}

pub(crate) fn refusal(text: &str) -> Option<ToolFailure> {
    let rest = text
        .trim_start()
        .strip_prefix("Tool call rejected by user")?;
    (rest.is_empty() || rest.starts_with(" (")).then_some(ToolFailure::Denied)
}

#[cfg(test)]
pub(crate) fn is_command_report(entries: &[ThreadEntry], index: usize) -> bool {
    command_report(entries, index).is_some()
}
