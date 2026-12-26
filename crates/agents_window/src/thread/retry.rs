//! Why Claude Code or Codex sends a request to its model again, which their
//! terminals show while they wait: the connection dropped or the server is
//! overloaded. omp says it itself, with `_omp/retry/start`.

use agent_client_protocol_schema::v1::{self as schema, SessionUpdate};
use gpui::{Context, SharedString};
use serde_json::{Value, json};

use super::{
    AgentThread,
    claude::{self, WorkSign},
};
use crate::harness::Harness;

/// claude-agent-acp tells only JetBrains' client about retries, but sends any
/// client the messages of the Claude Code SDK it asks for, as
/// `_claude/sdkMessage`.
pub(super) fn ask_for_retries(harness: Harness, mut params: Value) -> Value {
    if harness == Harness::ClaudeCode {
        params["_meta"]["claudeCode"]["emitRawSDKMessages"] =
            json!([{"type": "system", "subtype": "api_retry"}]);
    }
    params
}

fn claude_line(message: &Value) -> Option<String> {
    if message["type"] != "system" || message["subtype"] != "api_retry" {
        return None;
    }
    let mut line = "Retrying".to_string();
    if let (Some(attempt), Some(attempts)) =
        (message["attempt"].as_u64(), message["max_retries"].as_u64())
    {
        line.push_str(&format!(" ({attempt}/{attempts})"));
    }
    if let Some(delay) = message["retry_delay_ms"].as_u64() {
        line.push_str(&format!(" in {}s", delay.div_ceil(1000)));
    }
    // No status means that no response came at all.
    let reason = match message["error_status"].as_u64() {
        None => "the connection was lost".to_string(),
        Some(status) => match message["error"].as_str() {
            Some(error) if error != "unknown" => {
                format!("{} ({status})", error.replace('_', " "))
            }
            _ => format!("HTTP {status}"),
        },
    };
    line.push_str(&format!(" after: {reason}"));
    Some(line)
}

fn codex_line(error: &Value) -> Option<String> {
    if error["willRetry"] != true {
        return None;
    }
    let one_line = |key: &str| {
        let words = error[key].as_str()?.split_whitespace().collect::<Vec<_>>();
        (!words.is_empty()).then(|| words.join(" "))
    };
    let mut line = "Retrying".to_string();
    if let Some(message) = one_line("message") {
        line.push_str(&format!(": {message}"));
    }
    if let Some(details) = one_line("additionalDetails") {
        line.push_str(&format!(" ({details})"));
    }
    Some(line)
}

impl AgentThread {
    /// What the line that says the agent works shows while it retries.
    pub(crate) fn retry_line(&self) -> Option<SharedString> {
        self.turn
            .as_ref()
            .filter(|turn| !turn.is_stopping())?
            .retry
            .clone()
    }

    pub(super) fn note_codex_retry(&mut self, meta: Option<&schema::Meta>, cx: &mut Context<Self>) {
        if self.harness != Harness::Codex {
            return;
        }
        let line = meta
            .and_then(|meta| meta.get("codex"))
            .and_then(|codex| codex_line(&codex["error"]));
        if let Some(line) = line {
            self.note_retry(line);
            cx.notify();
        }
    }

    pub(super) fn note_claude_retry(&mut self, params: &Value) {
        if self.harness == Harness::ClaudeCode
            && let Some(line) = claude_line(&params["message"])
        {
            self.note_retry(line);
        }
    }

    fn note_retry(&mut self, line: String) {
        if let Some(turn) = &mut self.turn {
            turn.retry = Some(line.into());
        }
    }

    /// Without a turn there is no such line, so the transcript says it.
    pub(super) fn note_omp_retry(&mut self, line: String) {
        if self.turn.is_some() {
            self.note_retry(line);
        } else {
            self.push_notice(line, false);
        }
    }

    pub(super) fn end_omp_retry(&mut self) {
        if let Some(turn) = &mut self.turn {
            turn.retry = None;
        }
    }

    /// The agent goes on once it says or starts something. Updates of tools it
    /// started before can come from work in the background meanwhile.
    pub(super) fn end_retry(&mut self, update: &SessionUpdate) {
        if matches!(
            claude::work_sign(update),
            Some(WorkSign::Says | WorkSign::Plans | WorkSign::RunsTool(_))
        ) && let Some(turn) = &mut self.turn
        {
            turn.retry = None;
        }
    }
}
