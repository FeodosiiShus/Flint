//! Quiet and finished unprompted work: a turn the agent began by itself.

use super::*;

impl AgentThread {
    pub(super) fn end_quiet_work(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let turn = self.turn.as_ref()?;
        let work = turn.unprompted.as_ref()?;
        let quiet = cx
            .background_executor()
            .now()
            .saturating_duration_since(work.last_heard);
        if let Some(left) = UNPROMPTED_QUIET
            .checked_sub(quiet)
            .filter(|left| !left.is_zero())
        {
            return Some(left);
        }
        let runs_tool = work.tools.iter().any(|id| {
            self.tool(&id.0).is_some_and(|tool| {
                matches!(
                    tool.status,
                    ToolCallStatus::Pending | ToolCallStatus::InProgress
                )
            })
        });
        let asks = self
            .open_requests()
            .any(|request_id| !turn.asked_before.contains(request_id));
        if runs_tool || asks {
            return Some(UNPROMPTED_QUIET);
        }
        self.finish_unprompted_work(cx);
        self.publish(cx);
        None
    }

    pub(in crate::thread) fn finish_unprompted_work(&mut self, cx: &mut Context<Self>) {
        let Some(mut turn) = self.turn.take_if(|turn| turn.unprompted.is_some()) else {
            return;
        };
        // An answered unprompted turn is not the cut-off one, as in finish_turn.
        self.cut_off_at = None;
        self.flush_streamed_text(cx);
        self.end_thoughts();
        std::mem::take(&mut turn.generation).finish();
        self.last_turn_stopped = turn.is_stopping();
        if turn.is_stopping() {
            self.cancel_children_of_turn(cx.background_executor().now());
            self.push_notice(STOPPED_NOTICE, false);
        }
        let prompt = turn.unprompted.as_ref().and_then(|work| work.prompt);
        self.note_turn_ended(prompt);
        self.finish_turn_files(prompt, cx);
        if let Some(end) = self.entries.len().checked_sub(1) {
            self.entries.note_unprompted_end(end);
        }
        self.settle_status(cx);
        cx.emit(ThreadEvent::TurnFinished);
        self.run_waiting_work(cx);
    }
}
