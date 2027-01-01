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
                if let Some(message) = self.turn_files_deferred_turn.take() {
                    self.queue.push_front(message);
                }
                drop(self.reset_transcript());
            }
            Some(Loading::Restored | Loading::First | Loading::Fork) | None => {}
        }
        self.loading_id += 1;
        let was_working = self.turn.as_ref().is_some_and(|turn| !turn.is_stopping());
        let had_lost_prompt = self.lost_prompt.take().is_some();
        self.cut_off_at = if was_working {
            self.sent_messages.first().and_then(|sent| sent.entry)
        } else if had_lost_prompt || self.opening_prompt.is_some() {
            self.last_user_entry()
        } else {
            self.cut_off_at
        };
        // A turn still there when the thread closes gets its files whatever
        // stopped it, including a stop the agent ignored until this closing
        // ended it; the stamp guard in `finish_turn_files` keeps a turn that
        // already finished its files from having them worked out again.
        if self.turn.is_some() {
            self.finish_turn_files(self.gone_turn_files_prompt(), cx);
        }
        if let Some(turn) = self.turn.take() {
            turn.generation.finish();
        }
        self.show_held_kiro_text(cx);
        self.sent_messages.clear();
        self.effort_raise = None;
        self.pending_choices.clear();
        self.flush_streamed_text(cx);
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
        // A shown message deferred for a closing snapshot is kept with the
        // queue (at its front, as it was shown first), so closing the
        // agent does not lose it; it is sent by `run_waiting_work` or kept
        // paused for the user like the other queued messages.
        if let Some(message) = self.turn_files_deferred_turn.take() {
            self.queue.push_front(message);
        }
        // Leaving the session drops a closing snapshot still being taken:
        // its rows belong to the transcript that is leaving.
        self.turn_files_snapshot_pending = false;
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
        if previous.turn_files_deferred_turn.is_some() && self.turn_files_deferred_turn.is_none() {
            self.turn_files_deferred_turn = previous.turn_files_deferred_turn;
        }
        self.queue.put_back(previous.queue);
        self.opening_prompt = previous.opening_prompt;
        self.session_is_new = previous.session_is_new;
        self.cost = previous.cost;
        self.credits = previous.credits;
        cx.emit(ThreadEvent::TitleChanged);
    }
}
