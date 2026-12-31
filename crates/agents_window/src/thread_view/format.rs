//! How the numbers, paths and tool calls of a session read.

use std::{path::Path, time::Duration};

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use ui::prelude::*;

use crate::thread::{
    ComputedDiff, DiffLine, DiffState, Subagent, ToolEntry, TurnStats,
    command_summary::{command_label, first_line, named_title, untitled_command},
};

const MAX_THOUGHT_PREVIEW_CHARS: usize = 200;

pub(crate) fn line_counts(added: usize, removed: usize) -> AnyElement {
    h_flex()
        .gap(px(6.))
        .when(added > 0, |this| {
            this.child(
                Label::new(format!("+{added}"))
                    .size(LabelSize::Small)
                    .color(Color::Created),
            )
        })
        .when(removed > 0, |this| {
            this.child(
                Label::new(format!("−{removed}"))
                    .size(LabelSize::Small)
                    .color(Color::Deleted),
            )
        })
        .into_any_element()
}

#[cfg(test)]
pub(crate) fn total_counts(diffs: &[ComputedDiff]) -> (usize, usize) {
    diffs.iter().fold((0, 0), |(added, removed), diff| {
        (added + diff.added, removed + diff.removed)
    })
}

/// What is known of how many lines a diff adds and removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KnownCounts {
    /// Those of the diff, or of the one it replaces until it has been compared.
    Lines(usize, usize),
    NotYet,
    TooLarge,
}

impl KnownCounts {
    pub(crate) fn new(
        state: DiffState,
        lines: &[DiffLine],
        (added, removed): (usize, usize),
    ) -> Self {
        match state {
            DiffState::Ready => Self::Lines(added, removed),
            // Without a diff to replace, there is only a note that says so.
            DiffState::Pending
                if matches!(lines, [DiffLine::Hunk(_)]) && (added, removed) == (0, 0) =>
            {
                Self::NotYet
            }
            DiffState::Pending => Self::Lines(added, removed),
            DiffState::TooLarge => Self::TooLarge,
        }
    }

    pub(crate) fn of(diff: &ComputedDiff) -> Self {
        Self::new(diff.state, &diff.lines, (diff.added, diff.removed))
    }

    pub(crate) fn lines(self) -> Option<(usize, usize)> {
        match self {
            Self::Lines(added, removed) => Some((added, removed)),
            Self::NotYet | Self::TooLarge => None,
        }
    }
}

/// The counts of several diffs. One that has not been compared yet adds nothing, so that the
/// numbers of the others stay in sight; without any others or with one that is too large to be
/// compared there is nothing to say, as it would read as `+0 -0`.
pub(crate) fn sum_of_counts(
    counts: impl IntoIterator<Item = KnownCounts>,
) -> Option<(usize, usize)> {
    let mut sum = None;
    for counts in counts {
        match counts {
            KnownCounts::Lines(added, removed) => {
                let (known_added, known_removed) = sum.unwrap_or_default();
                sum = Some((known_added + added, known_removed + removed));
            }
            KnownCounts::NotYet => {}
            KnownCounts::TooLarge => return None,
        }
    }
    sum
}

pub(crate) fn total_counts_if_known(diffs: &[ComputedDiff]) -> Option<(usize, usize)> {
    sum_of_counts(diffs.iter().map(KnownCounts::of))
}

pub(crate) fn files_changed_label(count: usize) -> String {
    changed_files_label(count, "file changed", "files changed")
}

/// The one singular/plural helper both the inspector ("1 file changed")
/// and the turn-files card ("1 changed file") word their headers with.
pub(crate) fn changed_files_label(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

/// [`relative_path`] of a changed file, after the path it was renamed from.
pub(crate) fn change_name(path: &Path, renamed_from: Option<&Path>, directory: &Path) -> String {
    let name = relative_path(path, directory);
    match renamed_from {
        Some(old_path) => format!("{} → {name}", relative_path(old_path, directory)),
        None => name,
    }
}

pub(crate) fn relative_path(path: &Path, directory: &Path) -> String {
    path.strip_prefix(directory)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn tool_icon(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Read => IconName::Eye,
        ToolKind::Edit | ToolKind::Move => IconName::ToolPencil,
        ToolKind::Delete => IconName::ToolDeleteFile,
        ToolKind::Search => IconName::ToolSearch,
        ToolKind::Execute => IconName::ToolTerminal,
        ToolKind::Think => IconName::ToolThink,
        ToolKind::Fetch => IconName::ToolWeb,
        _ => IconName::ToolHammer,
    }
}

pub(super) fn one_line(label: SharedString) -> SharedString {
    if label.contains('\n') {
        first_line(&label).to_string().into()
    } else {
        label
    }
}

pub(super) fn thought_preview(text: &str) -> Option<SharedString> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("```"))
        .find_map(|line| {
            let heading = line.trim_start_matches('#');
            let line = if heading.is_empty() || heading.starts_with(' ') {
                heading
            } else {
                line
            };
            let end = line
                .char_indices()
                .nth(MAX_THOUGHT_PREVIEW_CHARS)
                .map_or(line.len(), |(end, _)| end);
            let plain = line.split_at(end).0.replace("**", "").replace('`', "");
            let plain = plain.trim();
            (!plain.is_empty()).then(|| plain.to_string().into())
        })
}

fn compared_lines(text: &str) -> impl Iterator<Item = &str> {
    text.trim_end()
        .lines()
        .skip_while(|line| line.trim().is_empty())
}

pub(super) fn same_text(left: &str, right: &str) -> bool {
    compared_lines(left).eq(compared_lines(right))
}

fn is_punctuation(character: char) -> bool {
    !character.is_alphanumeric() && !character.is_whitespace()
}

pub(super) fn thought_body_repeats_preview(text: &str, preview: &str) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(line) = lines.next() else {
        return false;
    };
    if lines.next().is_some()
        || line.starts_with("```")
        || line.contains("](")
        || line.chars().count() > MAX_THOUGHT_PREVIEW_CHARS
    {
        return false;
    }
    let heading = line.trim_start_matches('#');
    let line = if heading.is_empty() || heading.starts_with(' ') {
        heading.trim_start()
    } else {
        line
    };
    let mut visible = line.chars().peekable();
    let mut expected = preview.chars();
    let mut previous = None;
    let mut bold = false;
    let mut code = false;
    loop {
        match visible.next() {
            None => return !bold && !code && expected.next().is_none(),
            Some('`') => {
                code = !code;
                previous = Some('`');
            }
            Some('*') if code => return false,
            Some('*') if visible.peek() == Some(&'*') => {
                visible.next();
                let next = visible.peek().copied();
                if bold {
                    let Some(before) = previous else {
                        return false;
                    };
                    if before.is_whitespace() {
                        return false;
                    }
                    if is_punctuation(before)
                        && next
                            .is_some_and(|after| !after.is_whitespace() && !is_punctuation(after))
                    {
                        return false;
                    }
                    bold = false;
                } else {
                    let Some(after) = next else {
                        return false;
                    };
                    if after.is_whitespace() {
                        return false;
                    }
                    if is_punctuation(after)
                        && previous.is_some_and(|before| {
                            !before.is_whitespace() && !is_punctuation(before)
                        })
                    {
                        return false;
                    }
                    bold = true;
                }
                previous = Some('*');
            }
            Some('*') => return false,
            Some(character) => {
                if expected.next() != Some(character) {
                    return false;
                }
                previous = Some(character);
            }
        }
    }
}

/// Reads like Grok Build's activity lines: a past-tense verb once the step is
/// done, a present-tense one while it runs on a file or a command that reads in
/// plain words, and the agent's own title otherwise.
pub(crate) fn tool_label(tool: &ToolEntry) -> SharedString {
    let done = tool.status == ToolCallStatus::Completed;
    let running = matches!(
        tool.status,
        ToolCallStatus::Pending | ToolCallStatus::InProgress
    );
    if let Some(command) = untitled_command(tool) {
        return command_label(&command, !running).into();
    }
    let files = tool
        .paths
        .iter()
        .chain(tool.diffs.iter().map(|diff| &diff.file.path))
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .fold(Vec::<String>::new(), |mut names, name| {
            if !names.contains(&name) {
                names.push(name);
            }
            names
        });
    let verb = match tool.kind {
        ToolKind::Read if done => Some("Read"),
        ToolKind::Read if running => Some("Reading"),
        ToolKind::Edit if done => Some("Edited"),
        ToolKind::Edit if running => Some("Editing"),
        ToolKind::Delete if done => Some("Deleted"),
        ToolKind::Delete if running => Some("Deleting"),
        ToolKind::Move if done => Some("Moved"),
        ToolKind::Move if running => Some("Moving"),
        _ => None,
    };
    let title: SharedString = if tool.kind == ToolKind::Execute {
        named_title(&tool.title).into()
    } else {
        tool.title.clone()
    };
    one_line(match verb {
        Some(verb) if !files.is_empty() => format!("{verb} {}", files.join(", ")).into(),
        _ if done && tool.kind == ToolKind::Execute => format!("Ran {title}").into(),
        _ => title,
    })
}

pub(crate) fn format_rate(rate: f64) -> String {
    if !rate.is_finite() || rate <= 0. {
        return "0 tok/s".to_string();
    }
    if rate >= 999.5 {
        format!("{} tok/s", format_tokens(rate.round() as u64))
    } else if rate >= 100. {
        format!("{rate:.0} tok/s")
    } else {
        format!("{rate:.1} tok/s")
    }
}

pub(super) fn live_rate_label(rate: f64) -> String {
    format!("~{}", format_rate(rate))
}

pub(super) fn turn_rate_label(stats: &TurnStats) -> Option<String> {
    stats
        .tokens_per_second()
        .map(format_rate)
        .or_else(|| stats.estimated_tokens_per_second().map(live_rate_label))
}

/// Token counts the way omp prints them: `70`, `3.1K`, `18K`, `1.2M`.
pub(crate) fn format_tokens(tokens: u64) -> String {
    let scaled = |value: f64, suffix: &str| {
        if value < 10. {
            let text = format!("{value:.1}");
            format!("{}{suffix}", text.strip_suffix(".0").unwrap_or(&text))
        } else {
            format!("{value:.0}{suffix}")
        }
    };
    match tokens {
        0..1_000 => tokens.to_string(),
        // From 999,500 on, thousands would round up to "1000K".
        1_000..999_500 => scaled(tokens as f64 / 1_000., "K"),
        _ => scaled(tokens as f64 / 1_000_000., "M"),
    }
}

pub(crate) fn format_cost(amount: f64) -> String {
    if amount > 0. && amount < 0.001 {
        "<$0.001".to_string()
    } else if amount < 0.01 {
        format!("${amount:.3}")
    } else {
        format!("${amount:.2}")
    }
}

/// What a subagent spent: `12 tools · 18K tok · 41% ctx · $0.03 · 45s`.
pub(crate) fn subagent_stats(subagent: &Subagent) -> String {
    let mut parts = Vec::new();
    if subagent.tool_count > 0 {
        parts.push(match subagent.tool_count {
            1 => "1 tool".to_string(),
            count => format!("{count} tools"),
        });
    }
    if subagent.tokens > 0 {
        parts.push(format!("{} tok", format_tokens(subagent.tokens)));
    }
    if let Some((output_tokens, duration)) = subagent.output_tokens.zip(subagent.duration) {
        let seconds = duration.as_secs_f64();
        if output_tokens > 0 && seconds > 0. {
            parts.push(format_rate(output_tokens as f64 / seconds));
        }
    }
    if let Some(context) = &subagent.context {
        parts.push(format!("{}% ctx", context.percent()));
    }
    if let Some(cost) = subagent.cost.filter(|cost| *cost > 0.) {
        parts.push(format_cost(cost));
    }
    if let Some(duration) = subagent.duration {
        parts.push(format_duration(duration));
    }
    parts.join(" · ")
}

/// One turn, like omp's line under it: `18.8s · ↓18K ↑70 · 18K cached ·
/// 21.4 tok/s · $0.21`.
pub(crate) fn turn_summary(stats: &TurnStats) -> String {
    let mut parts = vec![exact_duration(stats.duration)];
    if let (Some(input), Some(output)) = (stats.input_tokens, stats.output_tokens) {
        parts.push(format!(
            "↓{} ↑{}",
            format_tokens(input),
            format_tokens(output)
        ));
    }
    if let Some(cached) = stats.cached_read_tokens.filter(|tokens| *tokens > 0) {
        parts.push(format!("{} cached", format_tokens(cached)));
    }
    if let Some(rate) = turn_rate_label(stats) {
        parts.push(rate);
    }
    if let Some(cost) = stats.cost.filter(|cost| *cost > 0.) {
        parts.push(format!("{} this turn", format_cost(cost)));
    }
    if let Some(credits) = stats.credits {
        parts.push(format!("{} this turn", format_credits(credits)));
    }
    parts.join(" · ")
}

pub(crate) fn format_credits(credits: f64) -> String {
    if (credits - 1.).abs() < 0.005 {
        "1 credit".to_string()
    } else {
        format!("{credits:.2} credits")
    }
}

/// The model a subagent ran on, its thinking level and why it was chosen,
/// the way omp's task rows show them.
pub(crate) fn subagent_model_line(subagent: &Subagent) -> Option<String> {
    let model = subagent.model.as_ref()?;
    let mut parts = vec![model.to_string()];
    if let Some(thinking) = &subagent.thinking {
        parts.push(format!("thinking {thinking}"));
    }
    if let Some(role) = &subagent.role {
        parts.push(format!("role {role}"));
    }
    if subagent.model_is_fallback {
        parts.push("fallback".to_string());
    }
    Some(parts.join(" · "))
}

/// [`format_duration`] with tenths of a second while they say something.
fn exact_duration(duration: Duration) -> String {
    if duration < Duration::from_secs(60) {
        format!("{:.1}s", duration.as_secs_f64())
    } else {
        format_duration(duration)
    }
}

pub(super) fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {}s", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests;
