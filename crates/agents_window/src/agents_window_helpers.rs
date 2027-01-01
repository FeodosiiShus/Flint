//! Small helpers of the Agents window that nothing stateful lives in.

use super::*;
use chrono::DateTime;
use std::path::Path;

pub(crate) fn session_worktree(directory: &Path, branch: Option<&SharedString>) -> SessionWorktree {
    let name = folder_name(directory);
    SessionWorktree {
        branch: branch.filter(|branch| **branch != name).cloned(),
        full_path: directory.to_string_lossy().into_owned().into(),
        name,
    }
}

pub(crate) fn missing_harness_message(harness: Harness) -> SharedString {
    format!(
        "{} was not found on PATH. Install it with: {}",
        harness.name(),
        harness.install_hint()
    )
    .into()
}

pub(crate) fn composer_card(cx: &App) -> Div {
    ui::raised_card(design::CARD_RADIUS, cx)
        .border_color(design::composer_border(cx))
        .v_flex()
        .w_full()
}

#[cfg(test)]
pub(crate) fn unanswered_texts(entries: &[thread::ThreadEntry]) -> Vec<&SharedString> {
    use thread::ThreadEntry;
    let answered = entries.iter().any(|entry| {
        matches!(
            entry,
            ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Tool(_)
                | ThreadEntry::Subagent(_)
                | ThreadEntry::TurnEnd(_)
        )
    });
    if answered {
        return Vec::new();
    }
    entries
        .iter()
        .filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(text),
            _ => None,
        })
        .collect()
}

/// The message a failed session starts again with: its only one, as long as the agent never
/// answered it, since a session that got further has a history a new agent would not know.
#[cfg(test)]
pub(crate) fn unanswered_prompt(entries: &[thread::ThreadEntry]) -> Option<String> {
    let texts = unanswered_texts(entries);
    let [text] = texts.as_slice() else {
        return None;
    };
    Some(text.to_string())
}

/// When the user last signed in to `harness` or out of it, if a file tells that.
pub(crate) fn sign_in_changed_at(
    harness: Harness,
    environment: &UsageEnvironment,
) -> Option<DateTime<Utc>> {
    let files = match harness {
        Harness::Codex => {
            let home = environment.codex_home.clone();
            vec![
                home.unwrap_or_else(|| environment.home.join(".codex"))
                    .join("auth.json"),
            ]
        }
        Harness::Omp => {
            let agent = environment.home.join(".omp/agent");
            vec![agent.join("agent.db"), agent.join("agent.db-wal")]
        }
        Harness::ClaudeCode | Harness::KiroCli => Vec::new(),
    };
    files
        .iter()
        .filter_map(|file| file.metadata().ok()?.modified().ok())
        .max()
        .map(DateTime::<Utc>::from)
}

pub(crate) fn lists_model(models: &ThreadOption, model: &str) -> bool {
    models
        .choices
        .iter()
        .any(|choice| choice.value == model || choice.name == model)
}
