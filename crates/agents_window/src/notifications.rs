//! System notifications about agents the user is not looking at. The behaviour follows
//! T3 Code's `ThreadNotificationCoordinator` and Orca's notification delivery service.

use gpui::{SystemNotification, SystemNotificationResponse};
use settings::Settings as _;
use workspace::WorkspaceSettings;

use super::*;
use crate::thread::{NoticeKind, ThreadEntry};

const MAX_DETAIL_CHARS: usize = 120;

#[derive(Default)]
pub(crate) struct SessionNotifications(HashMap<ThreadId, Tracked>);

#[derive(Default)]
struct Tracked {
    /// The agent owes the user an answer, so that its failure is news. Not so for one that
    /// only loads a stored session.
    is_busy: bool,
    /// A turn ran when the thread was last seen.
    is_working: bool,
    is_waiting: bool,
    is_posted: bool,
}

fn tag(id: ThreadId) -> SharedString {
    format!("agent-session:{id:?}").into()
}

fn short(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    util::truncate_and_trailoff(line, MAX_DETAIL_CHARS)
}

impl SessionNotifications {
    pub(crate) fn track(&mut self, id: ThreadId, thread: &AgentThread) {
        let tracked = self.0.entry(id).or_default();
        tracked.is_busy = thread.awaits_first_answer();
        tracked.is_working = false;
        tracked.is_waiting = false;
    }

    fn dismiss(&mut self, id: ThreadId, cx: &App) {
        if let Some(tracked) = self.0.get_mut(&id)
            && std::mem::take(&mut tracked.is_posted)
        {
            cx.dismiss_system_notification(&tag(id));
        }
    }

    pub(crate) fn forget(&mut self, id: ThreadId, cx: &App) {
        self.dismiss(id, cx);
        self.0.remove(&id);
    }

    pub(crate) fn dismiss_all(&self, cx: &App) {
        for (id, tracked) in &self.0 {
            if tracked.is_posted {
                cx.dismiss_system_notification(&tag(*id));
            }
        }
    }

    /// Follows the thread and returns what there is to tell about its new status.
    fn news(&mut self, id: ThreadId, thread: &AgentThread, cx: &App) -> Option<String> {
        let tracked = self.0.get_mut(&id)?;
        let was_busy = tracked.is_busy;
        let was_working = tracked.is_working;
        let was_waiting = tracked.is_waiting;
        tracked.is_working = matches!(
            thread.status,
            ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval
        );
        tracked.is_waiting = thread.status == ThreadStatus::NeedsApproval;
        match &thread.status {
            ThreadStatus::Starting => {}
            ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval => tracked.is_busy = true,
            ThreadStatus::Idle | ThreadStatus::Failed(_) | ThreadStatus::Closed(_) => {
                tracked.is_busy = false
            }
        }
        if was_waiting && !tracked.is_waiting {
            self.dismiss(id, cx);
        }
        match &thread.status {
            ThreadStatus::Starting | ThreadStatus::Working { .. } => None,
            ThreadStatus::NeedsApproval => (!was_waiting).then(|| {
                let question = thread.open_question().unwrap_or_default();
                format!("Needs an answer: {}", short(&question))
            }),
            ThreadStatus::Idle if thread.last_turn_stopped() => None,
            ThreadStatus::Idle if thread.last_turn_failed() => was_busy.then(|| {
                let reason = thread
                    .shown_entries()
                    .iter()
                    .rev()
                    .find_map(|entry| match entry {
                        ThreadEntry::Notice {
                            text,
                            kind: NoticeKind::Error | NoticeKind::LimitReached,
                        } => Some(short(text)),
                        _ => None,
                    });
                match reason {
                    Some(reason) => format!("Failed: {reason}"),
                    None => "Failed".to_string(),
                }
            }),
            // Not on `TurnFinished`: a session that starts again for its approvals is gone
            // before that arrives.
            ThreadStatus::Idle => was_working.then(|| "Finished".to_string()),
            ThreadStatus::Failed(reason) | ThreadStatus::Closed(reason) => {
                (was_busy && !thread.was_stopped()).then(|| format!("Failed: {}", short(reason)))
            }
        }
    }
}

impl AgentsWindow {
    fn is_looked_at(&self, id: ThreadId, window: &Window) -> bool {
        window.is_window_active() && window.is_visible() && self.active_session == Some(id)
    }

    pub(crate) fn notify_user(
        &mut self,
        id: ThreadId,
        event: &ThreadEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, ThreadEvent::StatusChanged) {
            return;
        }
        let Some(session) = self.sessions.iter().find(|session| session.id == id) else {
            return;
        };
        let Some(body) = self.notifications.news(id, session.thread.read(cx), cx) else {
            return;
        };
        if self.is_looked_at(id, window)
            || !WorkspaceSettings::get_global(cx).agents_window_notifications
        {
            return;
        }
        let title = session.title(cx);
        if let Some(tracked) = self.notifications.0.get_mut(&id) {
            tracked.is_posted = true;
        }
        cx.show_system_notification(SystemNotification {
            tag: tag(id),
            title,
            body: body.into(),
            actions: Vec::new(),
        });
    }

    pub(crate) fn dismiss_seen_notification(&mut self, window: &Window, cx: &App) {
        if let Some(id) = self.active_session
            && self.is_looked_at(id, window)
        {
            self.notifications.dismiss(id, cx);
        }
    }
}

pub(crate) fn init(cx: &mut App) {
    cx.on_system_notification_response(open_notified_session);
}

fn open_notified_session(response: SystemNotificationResponse, cx: &mut App) {
    // The platform calls this outside an app update, where nothing runs what is deferred.
    cx.spawn(async move |cx| {
        cx.update(|cx| {
            let Some(agents_window) = agents_window_handle(cx) else {
                return;
            };
            let Some((id, is_visible)) = agents_window
                .update(cx, |this, window, _| {
                    let session = this
                        .sessions
                        .iter()
                        .find(|session| tag(session.id) == response.tag)?;
                    Some((session.id, window.is_visible()))
                })
                .log_err()
                .flatten()
            else {
                return;
            };
            let code_window = (!is_visible)
                .then(|| {
                    active_code_window(cx)
                        .or_else(|| workspace::last_used_workspace_window(cx).map(Into::into))
                })
                .flatten();
            open_agents_window(Vec::new(), code_window, cx);
            agents_window
                .update(cx, |this, window, cx| {
                    this.activate_session(Some(id), window, cx)
                })
                .log_err();
        })
    })
    .detach();
}

#[cfg(test)]
#[path = "notifications_tests.rs"]
mod tests;
