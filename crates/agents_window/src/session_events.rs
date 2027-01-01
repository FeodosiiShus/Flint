use gpui::{Context, Entity, Window};
use std::time::Duration;

use gpui::BorrowAppContext as _;
use workspace::{AgentActivity, AgentActivityId};

use super::{AgentsWindow, CHECKOUT_MAX_AGE, ThreadId, Unanswered, is_alive};
use crate::{
    harness::Harness,
    thread::{AgentThread, ThreadEntry, ThreadEvent, ThreadStatus},
};

#[derive(Clone, Copy)]
pub(super) struct SessionEventContext {
    pub(super) harness: Harness,
    pub(super) activity_id: AgentActivityId,
    pub(super) id: Option<ThreadId>,
}

struct FinishTailParts<'a> {
    thread: &'a Entity<AgentThread>,
    event: &'a ThreadEvent,
    status: &'a Option<ThreadStatus>,
    id: ThreadId,
}

impl AgentsWindow {
    pub(super) fn on_thread_event(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        ctx_parts: SessionEventContext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.session_of(thread) else {
            return;
        };
        self.note_session_worked(id, cx);
        self.notify_user(id, event, window, cx);
        if thread.read(cx).status == ThreadStatus::Idle {
            self.schedule_hibernation(cx);
        }
        if self.handle_early_event(thread, event, id, window, cx) {
            return;
        }
        if matches!(event, ThreadEvent::OptionsChanged) {
            self.note_session_model(id, cx);
            self.save_choices(id, cx);
        }
        let mut ctx_parts = ctx_parts;
        ctx_parts.id = Some(id);
        self.finish_thread_event(thread, event, ctx_parts, window, cx);
        cx.notify();
    }

    fn report_activity(
        &mut self,
        thread: &Entity<AgentThread>,
        status: &ThreadStatus,
        activity_id: AgentActivityId,
        cx: &mut Context<Self>,
    ) {
        let turn_failed = thread.read(cx).last_turn_failed();
        cx.update_default_global::<AgentActivity, _>(|activity, _| match status {
            ThreadStatus::Starting => activity.session_starting(activity_id),
            ThreadStatus::Working { .. } => activity.session_working(activity_id),
            ThreadStatus::Idle if turn_failed => activity.session_turn_failed(activity_id),
            ThreadStatus::Idle => activity.session_idle(activity_id),
            ThreadStatus::NeedsApproval => activity.session_needs_approval(activity_id),
            ThreadStatus::Failed(_) => activity.session_failed(activity_id),
            ThreadStatus::Closed(_) => activity.session_closed(activity_id),
        });
    }

    fn report_status(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        ctx_parts: &SessionEventContext,
        cx: &mut Context<Self>,
    ) -> Option<ThreadStatus> {
        let activity_id = ctx_parts.activity_id;
        let id = ctx_parts.id.unwrap_or_else(|| ThreadId::new());
        let status =
            matches!(event, ThreadEvent::StatusChanged).then(|| thread.read(cx).status.clone());
        if self.active_session == Some(id)
            && status
                .as_ref()
                .is_some_and(|status| *status != ThreadStatus::Starting)
        {
            self.log_agent_ready(matches!(status, Some(ThreadStatus::Failed(_))));
        }
        if let Some(status) = &status {
            self.report_activity(thread, status, activity_id, cx);
        }
        if matches!(event, ThreadEvent::TurnFinished) {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.session_turn_finished(activity_id)
            });
            self.read_checkout(id, Duration::ZERO, cx);
        }
        status
    }

    fn finish_thread_event(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        ctx_parts: SessionEventContext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let harness = ctx_parts.harness;
        let id = ctx_parts.id.unwrap_or_else(|| ThreadId::new());
        let status = self.report_status(thread, event, &ctx_parts, cx);
        self.follow_turn(id, cx);
        if self.active_session == Some(id) {
            self.visit_watched_session(window, cx);
        }
        let stopped = matches!(&status, Some(status) if !is_alive(status));
        // A turn or a stopped agent spends subscription usage, so the
        // numbers are fetched again.
        if matches!(event, ThreadEvent::TurnFinished) || stopped {
            self.usage.update(cx, |usage, cx| usage.retry(harness, cx));
        }
        if stopped {
            self.watch_usage_of_live_sessions(cx);
        }
        if matches!(status, Some(ThreadStatus::Working { .. })) {
            self.touch_session(id, false, cx);
        }
        self.finish_tail(
            FinishTailParts {
                thread,
                event,
                status: &status,
                id,
            },
            window,
            cx,
        );
    }

    fn finish_tail(&mut self, parts: FinishTailParts, window: &mut Window, cx: &mut Context<Self>) {
        let thread = parts.thread;
        let event = parts.event;
        let status = parts.status;
        let id = parts.id;
        let thread = thread.read(cx);
        // While another session loads, the title may already be that one's.
        if thread.status != ThreadStatus::Starting {
            let title = thread.title.clone();
            self.store
                .update(cx, |store, cx| store.set_title(id, title, cx));
            self.store_changed_lines(id, cx);
        }
        let is_quiet = status.as_ref().is_some_and(|status| !status.is_running());
        if is_quiet || matches!(event, ThreadEvent::TurnFinished) {
            self.save_transcript(id, cx);
        }
        self.sync_changed_session(id, cx);
        let restarts = self
            .session(id)
            .is_some_and(|session| session.thread.read(cx).should_restart_for_approvals());
        if restarts {
            self.restart_session(id, Unanswered::Leave, window, cx);
        }
    }

    fn handle_early_event(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        id: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.handle_entry_event(thread, event, id, cx) {
            return true;
        }
        if self.handle_session_event(thread, event, id, window, cx) {
            return true;
        }
        matches!(
            event,
            ThreadEvent::SpawnSession { .. }
                | ThreadEvent::NewEntry(_)
                | ThreadEvent::EntryUpdated(_)
                | ThreadEvent::EntriesRemoved(_)
                | ThreadEvent::EntriesReset
                | ThreadEvent::WorkingFolderMoved
                | ThreadEvent::CommitWindowClosed
                | ThreadEvent::SubagentRanCommand
                | ThreadEvent::QueueChanged
                | ThreadEvent::MessageSent
                | ThreadEvent::SessionChanged { .. }
        )
    }

    fn handle_entry_event(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        id: ThreadId,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            ThreadEvent::NewEntry(row) | ThreadEvent::EntryUpdated(row) => {
                if let Some(file) = thread.update(cx, |thread, _| {
                    thread.shell_folder_of_finished_command(*row)
                }) {
                    self.read_shell_folder(id, file, cx);
                }
                let entries = thread.read(cx).shown_entries();
                if entries
                    .get(*row)
                    .is_some_and(ThreadEntry::may_have_changed_files)
                {
                    self.read_checkout(id, CHECKOUT_MAX_AGE, cx);
                }
                true
            }
            ThreadEvent::EntriesRemoved(_) | ThreadEvent::EntriesReset => true,
            ThreadEvent::WorkingFolderMoved => {
                self.locate_working_folder(id, cx);
                true
            }
            ThreadEvent::CommitWindowClosed => {
                self.read_checkout(id, Duration::ZERO, cx);
                true
            }
            ThreadEvent::SubagentRanCommand => {
                self.read_checkout(id, CHECKOUT_MAX_AGE, cx);
                true
            }
            _ => false,
        }
    }

    fn handle_session_event(
        &mut self,
        thread: &Entity<AgentThread>,
        event: &ThreadEvent,
        id: ThreadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            ThreadEvent::SpawnSession { prompt, title } => {
                self.spawn_session(id, prompt.clone(), title.clone(), window, cx);
                true
            }
            ThreadEvent::QueueChanged => {
                self.schedule_state_save(cx);
                true
            }
            ThreadEvent::MessageSent => {
                self.touch_session(id, true, cx);
                self.name_session(id, cx);
                self.schedule_state_save(cx);
                true
            }
            ThreadEvent::SessionChanged { session_id, change } => {
                let model = thread.read(cx).chosen_model();
                if let Some(session) = self.session_mut(id) {
                    session.opened_session = Some(session_id.clone());
                    session.model = model;
                }
                self.follow_session_change(id, session_id, *change, window, cx);
                true
            }
            _ => false,
        }
    }
}
