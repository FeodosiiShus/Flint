use gpui::Context;

use super::{Loading, PreviousSession};
use crate::thread::{AgentThread, ThreadEvent, ThreadStatus, ToolFailure};

impl AgentThread {
    /// Ends everything that waited on the agent.
    pub(in crate::thread) fn close(&mut self, status: ThreadStatus, cx: &mut Context<Self>) {
        let was_reattaching = std::mem::take(&mut self.reattaching);
        self.hibernated = false;
        match self.loading.take() {
            Some(Loading::Switch(previous) | Loading::Reload(previous)) => {
                self.return_to(*previous, cx);
            }
            Some(Loading::Restored) if !was_reattaching => {
                self.session_id = None;
                drop(self.reset_transcript());
            }
            Some(Loading::Restored | Loading::First | Loading::Fork) | None => {}
        }
        self.loading_id += 1;
        let was_working = self.turn.as_ref().is_some_and(|turn| !turn.is_stopping());
        let had_lost_prompt = self.lost_prompt.take().is_some();
        // The prompt of a turn the agent died over, captured before anything
        // clears the sent messages: its card shows what changed until then.
        let prompt_entry = self
            .sent_messages
            .first()
            .and_then(|sent| sent.entry)
            .or_else(|| {
                self.turn
                    .as_ref()
                    .and_then(|turn| turn.unprompted.as_ref())
                    .and_then(|work| work.prompt)
            });
        self.cut_off_at = if was_working {
            prompt_entry
        } else if had_lost_prompt || self.opening_prompt.is_some() {
            self.last_user_entry()
        } else {
            self.cut_off_at
        };
        let had_turn = self.turn.is_some();
        if let Some(turn) = self.turn.take() {
            turn.generation.finish();
        }
        self.show_held_kiro_text(cx);
        self.flush_streamed_text(cx);
        if had_turn {
            // A turn that ends because its agent is gone still gets its card
            // and its end noted, as `finish_turn` does for one that answered.
            self.note_turn_ended(prompt_entry);
            self.finish_turn_files(prompt_entry, cx);
        }
        self.sent_messages.clear();
        self.effort_raise = None;
        self.pending_choices.clear();
        self.end_thoughts();
        self.cancel_open_tools();
        let children = self.children.stop_all();
        self.note_child_updates(children);
        for permission in std::mem::take(&mut self.permissions) {
            self.note_tool_failure(&permission.tool_call_id, ToolFailure::StoppedBeforeAllowed);
            self.note_permission_update(&permission);
        }
        for elicitation in std::mem::take(&mut self.elicitations) {
            self.note_elicitation_update(&elicitation);
        }
        self.opening_prompt = None;
        self.queue.pause_for_agent();
        self.pending_images.clear();
        self.end_compacting_notices();
        self.omp.extension.deferred.clear();
        self.omp.extension.tree_loading = false;
        self.status = status;
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
    }

    pub(super) fn return_to(&mut self, previous: PreviousSession, cx: &mut Context<Self>) {
        self.session_id = previous.id;
        self.title = previous.title;
        self.title_source = previous.title_source;
        self.options = previous.options;
        self.picked_model = previous.picked_model;
        self.cut_off_at = previous.cut_off_at;
        self.options_have_changed = true;
        self.pending_choices.clear();
        self.restore_transcript(previous.transcript);
        self.flush_streamed_text(cx);
        self.queue.put_back(previous.queue);
        self.opening_prompt = previous.opening_prompt;
        self.session_is_new = previous.session_is_new;
        self.cost = previous.cost;
        self.credits = previous.credits;
        cx.emit(ThreadEvent::TitleChanged);
    }
}
