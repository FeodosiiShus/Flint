//! While the agent replays a session, which replayed prompts start a turn:
//! a prompt starts one unless a turn that already showed work is still
//! open in the replay, into which it was steered. A turn that failed or
//! reported no usage leaves no `TurnEnd` in the replay, so its end cannot
//! be read from the entries — work arriving marks the turn open instead.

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
    /// the message was steered. A turn that failed or reported no usage
    /// leaves no `TurnEnd` in the replay, so its end cannot be read from
    /// the entries: [`Self::note_replay_work`] records it as work arrives.
    pub(in crate::thread) fn note_replayed_prompt(&mut self, index: usize) {
        if self.loading.is_none() || !self.replay_turn_open {
            self.note_turn_prompt(index);
        }
    }

    /// Marks that the replay showed work — an answer, a thought, a tool
    /// call or a notice: the turn it belongs to is open, so a user message
    /// that follows joins it. Anything else closes nothing yet.
    pub(in crate::thread) fn note_replay_work(&mut self) {
        if self.loading.is_some() {
            self.replay_turn_open = true;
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
