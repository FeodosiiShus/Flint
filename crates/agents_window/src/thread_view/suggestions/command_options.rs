use std::ops::Range;

use gpui::SharedString;

use super::Suggestion;
use crate::{
    harness::Harness,
    thread::{SlashCommand, omp},
};

fn effective_command_hint(harness: Harness, command: &SlashCommand) -> Option<SharedString> {
    if harness == Harness::Omp {
        omp::command_hint(command.name.as_ref()).or_else(|| command.hint.clone())
    } else {
        command.hint.clone()
    }
}

pub(super) fn command_suggestion(harness: Harness, mut command: SlashCommand) -> Suggestion {
    command.hint = effective_command_hint(harness, &command);
    Suggestion::Command(command)
}

fn fixed_command_options(hint: &str) -> Option<Vec<String>> {
    let hint = hint.trim();
    let inner = hint
        .strip_prefix('[')
        .and_then(|hint| hint.strip_suffix(']'))
        .or_else(|| {
            hint.strip_prefix('<')
                .and_then(|hint| hint.strip_suffix('>'))
        })?;
    if !inner.contains('|') {
        return None;
    }
    let options = inner
        .split('|')
        .map(str::trim)
        .map(|option| {
            if !option.is_empty()
                && option
                    .chars()
                    .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_'))
            {
                Some(option.to_string())
            } else {
                None
            }
        })
        .collect::<Option<Vec<_>>>()?;
    (options.len() > 1).then_some(options)
}

pub(super) fn command_argument_suggestions(
    text: &str,
    cursor: usize,
    commands: &[SlashCommand],
    harness: Harness,
) -> Option<(Range<usize>, String, Vec<Suggestion>)> {
    let rest = text.strip_prefix('/')?;
    let whitespace = rest.find(char::is_whitespace)?;
    let name = &rest[..whitespace];
    let command = commands
        .iter()
        .find(|command| command.name == name && !command.name.starts_with('$'))?;
    let space = rest[whitespace..].chars().next()?;
    let args_start = 1 + whitespace + space.len_utf8();
    if cursor < args_start {
        return None;
    }
    let hint = effective_command_hint(harness, command)?;
    let args = text.get(args_start..cursor)?;
    let query = args.trim().to_lowercase();
    let mut items = Vec::new();
    if let Some(options) = fixed_command_options(&hint) {
        items.extend(
            options
                .into_iter()
                .filter(|option| option.to_lowercase().contains(&query))
                .map(|option| Suggestion::CommandOption(option.into())),
        );
    }
    if items.is_empty() {
        let mut command = command.clone();
        command.hint = Some(hint);
        items.push(Suggestion::CommandHint(command));
    }
    Some((args_start..cursor, query, items))
}
