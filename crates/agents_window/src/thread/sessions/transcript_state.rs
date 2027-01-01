use crate::thread::{AgentThread, TranscriptState};

impl AgentThread {
    /// Empties what the transcript shows for a session, returning its
    /// entries.
    pub(in crate::thread) fn reset_transcript(&mut self) -> TranscriptState {
        self.changes.revision += 1;
        // Work started for the transcript that is leaving must not land in
        // the one that takes its place.
        self.turn_files_generation += 1;
        self.turn_files_tasks.clear();
        self.turn_files_pending_task = None;
        self.turn_files_snapshot_pending = false;
        // A prompt deferred for a closing snapshot belongs to this
        // transcript; it must not be sent into the next session.
        self.turn_files_deferred_turn = None;
        // A deferred switch dropped with this transcript loses its
        // follow-up with it. A switch that starts here (through
        // `leave_session`) has no deferred switch left to drop, and keeps
        // its follow-up for `finish_kiro_switch`.
        if self.turn_files_deferred_switch.take().is_some() {
            self.switch_follow_up = None;
        }
        let kiro = self.kiro.as_ref().map(|kiro| kiro.session_snapshot());
        self.reset_kiro_session();
        self.joining_messages.clear();
        let turn_prompt_entries = std::mem::take(&mut self.turn_prompt_entries);
        let replay_turn_open = self.replay_turn_open;
        TranscriptState {
            user_images: self.entries.take_user_images(),
            user_image_numbers: self.entries.take_user_image_numbers(),
            attachments: self.entries.take_attachments(),
            turn_files: self.entries.take_turn_files(),
            entries: self.entries.take(),
            plan: std::mem::take(&mut self.plan),
            permissions: std::mem::take(&mut self.permissions),
            elicitations: std::mem::take(&mut self.elicitations),
            children: std::mem::take(&mut self.children),
            context: self.context.take(),
            context_percent: self.context_percent.take(),
            last_turn: self.last_turn.take(),
            last_turn_failed: std::mem::replace(&mut self.last_turn_failed, false),
            thoughts_may_be_open: std::mem::replace(&mut self.thoughts_may_be_open, false),
            streaming_text: self.streaming_text.take(),
            assistant_message_id: self.assistant_message_id.take(),
            reported_message: self.reported_message.take(),
            turn_credits: self.turn_credits.take(),
            kiro,
            // What the kept end knows goes with its session: a switch that
            // fails brings it back with the entries, and one that succeeds
            // leaves nothing of it behind for the next session. The kept end
            // itself stays where it is shown until the next session takes
            // its place or the switch fails and this session is shown again.
            kept_refusals: std::mem::take(&mut self.kept_refusals),
            kept_marks: std::mem::take(&mut self.kept_marks),
            kept_turn_prompts: std::mem::take(&mut self.kept_turn_prompts),
            kept_stopped_at: self.kept_stopped_at.take(),
            stored_tail: self.stored_tail.clone(),
            stored_tail_as_kept: self.stored_tail_as_kept.clone(),
            stored_turn_prompts: std::mem::take(&mut self.stored_turn_prompts),
            stored_stopped_at: self.stored_stopped_at.take(),
            turn_prompt_entries,
            replay_turn_open,
        }
    }

    pub(in crate::thread) fn restore_transcript(&mut self, state: TranscriptState) {
        self.changes.revision += 1;
        self.turn_files_generation += 1;
        self.entries.replace(state.entries);
        self.entries.replace_user_images(state.user_images);
        self.entries
            .replace_user_image_numbers(state.user_image_numbers);
        self.entries.replace_attachments(state.attachments);
        self.entries.replace_turn_files(state.turn_files);
        self.plan = state.plan;
        self.permissions = state.permissions;
        self.elicitations = state.elicitations;
        self.children = state.children;
        self.context = state.context;
        self.context_percent = state.context_percent;
        self.last_turn = state.last_turn;
        self.last_turn_failed = state.last_turn_failed;
        self.thoughts_may_be_open = state.thoughts_may_be_open;
        self.streaming_text = state.streaming_text;
        self.assistant_message_id = state.assistant_message_id;
        self.reported_message = state.reported_message;
        self.turn_credits = state.turn_credits;
        self.kept_refusals = state.kept_refusals;
        self.kept_marks = state.kept_marks;
        self.kept_turn_prompts = state.kept_turn_prompts;
        self.kept_stopped_at = state.kept_stopped_at;
        self.stored_tail = state.stored_tail;
        self.stored_tail_as_kept = state.stored_tail_as_kept;
        self.stored_turn_prompts = state.stored_turn_prompts;
        self.stored_stopped_at = state.stored_stopped_at;
        self.turn_prompt_entries = state.turn_prompt_entries;
        self.replay_turn_open = state.replay_turn_open;
        if let (Some(kiro), Some(snapshot)) = (self.kiro.as_mut(), state.kiro) {
            kiro.restore_session(snapshot);
        }
    }
}
