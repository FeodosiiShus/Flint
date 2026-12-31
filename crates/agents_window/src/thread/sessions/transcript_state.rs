use crate::thread::{AgentThread, TranscriptState};

impl AgentThread {
    /// Empties what the transcript shows for a session, returning its
    /// entries.
    pub(in crate::thread) fn reset_transcript(&mut self) -> TranscriptState {
        self.changes.revision += 1;
        // Tasks of this session's turns go on: each reaches its own entry,
        // in the kept state if this session is no longer shown.

        let kiro = self.kiro.as_ref().map(|kiro| kiro.session_snapshot());
        self.reset_kiro_session();
        self.joining_messages.clear();
        TranscriptState {
            user_images: self.entries.take_user_images(),
            user_image_numbers: self.entries.take_user_image_numbers(),
            attachments: self.entries.take_attachments(),
            turn_files: self.entries.take_turn_files(),
            turn_files_waiting: std::mem::take(&mut self.turn_files_waiting),
            turn_files_ends: self.entries.take_turn_files_ends(),
            answered_ends: self.entries.take_answered_ends(),
            unprompted_ends: self.entries.take_unprompted_ends(),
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
            stored_tail: self.stored_tail.clone(),
        }
    }

    pub(in crate::thread) fn restore_transcript(&mut self, state: TranscriptState) {
        self.changes.revision += 1;
        self.entries.replace(state.entries);
        self.entries.replace_user_images(state.user_images);
        self.entries
            .replace_user_image_numbers(state.user_image_numbers);
        self.entries.replace_attachments(state.attachments);
        self.entries.replace_turn_files(state.turn_files);
        self.entries.replace_answered_ends(state.answered_ends);
        self.entries.replace_unprompted_ends(state.unprompted_ends);
        // Cards of other sessions that arrived meanwhile stay waiting; this
        // session's saved waiting joins them without replacing any.
        for (generation, card) in state.turn_files_waiting {
            self.turn_files_waiting.entry(generation).or_insert(card);
        }
        self.entries.merge_turn_files_ends(state.turn_files_ends);
        // Cards worked out while this session was away now reach it.
        self.take_waiting_turn_files();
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
        self.stored_tail = state.stored_tail;
        if let (Some(kiro), Some(snapshot)) = (self.kiro.as_mut(), state.kiro) {
            kiro.restore_session(snapshot);
        }
    }
}
