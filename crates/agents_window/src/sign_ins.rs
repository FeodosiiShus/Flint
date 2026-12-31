//! When each harness was last signed in or out, and whether a model list
//! names a model.

use chrono::{DateTime, Utc};

use crate::{harness::Harness, thread::ThreadOption, usage::UsageEnvironment};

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
        // Their own sessions tell of another account: Claude Code keeps its sign-in in the
        // Keychain, and Kiro in a database that changes all the time.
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
