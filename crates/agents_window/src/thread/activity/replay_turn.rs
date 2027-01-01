//! While the agent replays a session, which replayed prompts start a turn:
//! a prompt starts one unless a turn that already showed work is still
//! open in the replay, into which it was steered, or the agent marks the
//! message itself as steering. Work arriving marks the turn open; a
//! turn-end the agent sends during the replay (usage with a result,
//! Kiro's turn completion) closes it again. Codex and omp send no turn-end
//! in a replay, so when no stored seam survives to say which prompts
//! started turns, a replayed prompt is recorded unless it is positively
//! marked as steering — recording a join costs a seam entry that later
//! turns supersede, while missing a genuine prompt loses the seam.

use agent_client_protocol_schema::v1::SessionUpdate;
use gpui::SharedString;

use super::super::{ThreadEntry, message_queue::UserMessage};
use crate::thread::AgentThread;

impl AgentThread {
    /// Notes `index` as a turn start, when `entries` holds a `User` there.
    /// Whether a replayed prompt starts a turn is decided in
    /// [`Self::note_replayed_prompt`]: a message steered into a running
    /// turn starts none.
    pub(in crate::thread) fn note_turn_prompt(&mut self, index: usize) {
        if matches!(self.entries.get(index), Some(ThreadEntry::User { .. }))
            && !self.turn_prompt_entries.contains(&index)
        {
            self.turn_prompt_entries.push(index);
        }
    }
    /// Notes a replayed prompt at `index`. It starts a turn unless a turn
    /// that already showed work is still open in the replay, into which
    /// the message was steered. [`Self::note_replay_work`] records work as
    /// it arrives; [`Self::note_replay_turn_end`] closes the turn at a
    /// turn-end the agent sends during the replay. When no stored seam
    /// survives and no kept seam is waiting, nothing separates a join
    /// from a new prompt for agents that send no turn-end in a replay, so
    /// the prompt is recorded — the seam it adds is only wrong if the
    /// message truly joined, and the marks it splits are re-joined by
    /// their stored joins when a kept end says so.
    pub(in crate::thread) fn note_replayed_prompt(&mut self, index: usize) {
        let no_stored_seam =
            self.stored_turn_prompts.is_empty() && self.kept_turn_prompts.is_empty();
        if self.loading.is_none() || !self.replay_turn_open || no_stored_seam {
            self.note_turn_prompt(index);
        }
    }

    /// Marks that the replay showed work — an answer, a thought, a tool
    /// call or a notice: the turn it belongs to is open, so a user message
    /// that follows joins it. Anything else changes nothing yet.
    pub(in crate::thread) fn note_replay_work(&mut self) {
        if self.loading.is_some() {
            self.replay_turn_open = true;
        }
    }

    /// Closes a replayed turn that showed work: the next replayed prompt
    /// starts a turn of its own instead of joining this one.
    pub(in crate::thread) fn note_replay_turn_end(&mut self) {
        if self.loading.is_some() {
            self.replay_turn_open = false;
        }
    }

    /// Whether `update` ends a turn in a replay: a usage update carrying a
    /// result, or Kiro's session info saying a turn completed or ended.
    /// Kiro also says when a turn starts, which closes the previous one.
    pub(in crate::thread) fn note_replay_boundary(&mut self, update: &SessionUpdate) {
        if self.loading.is_none() {
            return;
        }
        let ends = match update {
            SessionUpdate::UsageUpdate(update) => update
                .meta
                .as_ref()
                .is_some_and(|meta| meta.contains_key("_claude/origin")),
            SessionUpdate::SessionInfoUpdate(update) => {
                let kind = update
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.get("kiro"))
                    .and_then(|kiro| kiro.get("kind"))
                    .and_then(serde_json::Value::as_str);
                matches!(kind, Some("turn_completion" | "turn_end" | "turn_start"))
            }
            _ => false,
        };
        if ends {
            self.note_replay_turn_end();
        }
    }

    /// Whether a replayed user chunk is marked as steering into a running
    /// turn, as Kiro marks it — such a message starts no turn even when no
    /// work of the turn it joined was replayed.
    pub(in crate::thread) fn is_steered_user_chunk(
        meta: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> bool {
        let Some(kiro) = meta.and_then(|meta| meta.get("kiro")) else {
            return false;
        };
        let source = kiro.get("source").and_then(serde_json::Value::as_str);
        let id = kiro.get("messageId").and_then(serde_json::Value::as_str);
        source == Some("steer") || id.is_some_and(|id| id.starts_with("steer-"))
    }

    /// Routes a replay update: work shown while loading opens a turn in
    /// the replay, so a user message after it joined that turn; a turn-end
    /// the agent sends in the replay closes it again.
    pub(in crate::thread) fn note_replay_update(&mut self, update: &SessionUpdate) {
        if matches!(
            update,
            SessionUpdate::AgentMessageChunk(_)
                | SessionUpdate::AgentThoughtChunk(_)
                | SessionUpdate::ToolCall(_)
                | SessionUpdate::ToolCallUpdate(_)
                | SessionUpdate::Plan(_)
                | SessionUpdate::SessionMessage(_)
        ) {
            self.note_replay_work();
        } else {
            self.note_replay_boundary(update);
        }
    }

    pub(in crate::thread) fn push_user_entry(&mut self, text: impl Into<SharedString>) {
        self.entries.push(ThreadEntry::User { text: text.into() });
    }

    pub(in crate::thread) fn push_user_message(&mut self, message: &UserMessage) {
        self.forget_kept_tail();
        self.push_user_entry(message.text.clone());
        let index = self.entries.len().saturating_sub(1);
        self.entries
            .set_user_pictures(index, message.images.clone());
    }
}
