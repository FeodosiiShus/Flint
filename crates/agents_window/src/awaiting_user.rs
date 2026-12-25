//! The sessions that need the user: what they are notified about, and where the shortcut to the
//! next such session goes.

use std::time::Duration;

use gpui::{SystemNotification, SystemNotificationResponse};
use settings::{RegisterSetting, Settings, SettingsContent};

use super::*;

const NOBODY_AWAITS_DURATION: Duration = Duration::from_secs(2);
const NOTIFICATION_TAG_PREFIX: &str = "agent-session-";

#[derive(Clone, Copy, Debug, RegisterSetting)]
pub(crate) struct AgentsWindowSettings {
    notifications: bool,
}

impl Settings for AgentsWindowSettings {
    fn from_settings(content: &SettingsContent) -> Self {
        Self {
            notifications: content
                .agents_window
                .as_ref()
                .and_then(|settings| settings.notifications)
                .unwrap_or(true),
        }
    }
}

/// Why a session needs the user, the most urgent reason first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    Question,
    Failure,
    Finished,
}

impl Reason {
    fn text(self) -> &'static str {
        match self {
            Reason::Question => "Waits for your answer",
            Reason::Failure => "Stopped because of an error",
            Reason::Finished => "Finished",
        }
    }
}

struct AwaitingSession {
    reason: Reason,
    is_notified: bool,
}

#[derive(Default)]
pub(crate) struct SessionsAwaitingUser {
    sessions: HashMap<ThreadId, AwaitingSession>,
    /// Says that no session needs the user, for as long as the task runs.
    nobody_awaits: Option<Task<()>>,
}

enum Change {
    None,
    Awaits(Reason),
    GoesOn,
}

fn change_after(event: &ThreadEvent, thread: &AgentThread) -> Change {
    match event {
        ThreadEvent::StatusChanged => match thread.status {
            ThreadStatus::Starting | ThreadStatus::Working { .. } => Change::GoesOn,
            ThreadStatus::NeedsApproval => Change::Awaits(Reason::Question),
            ThreadStatus::Failed(_) | ThreadStatus::Closed(_) if !thread.stopped_by_user() => {
                Change::Awaits(Reason::Failure)
            }
            ThreadStatus::Idle if thread.last_turn_failed() && !thread.stopped_by_user() => {
                Change::Awaits(Reason::Failure)
            }
            ThreadStatus::Failed(_) | ThreadStatus::Closed(_) | ThreadStatus::Idle => {
                Change::GoesOn
            }
        },
        // A message that waited for the end of the turn starts the next one right away.
        ThreadEvent::TurnFinished
            if thread.status == ThreadStatus::Idle && !thread.stopped_by_user() =>
        {
            Change::Awaits(Reason::Finished)
        }
        ThreadEvent::TurnFinished
        | ThreadEvent::NewEntry
        | ThreadEvent::EntryUpdated(_)
        | ThreadEvent::EntriesRemoved(_)
        | ThreadEvent::EntriesReset
        | ThreadEvent::QueueChanged
        | ThreadEvent::OptionsChanged
        | ThreadEvent::MessageSent
        | ThreadEvent::SessionChanged { .. }
        | ThreadEvent::TitleChanged
        | ThreadEvent::SpawnSession { .. } => Change::None,
    }
}

fn notification_tag(id: ThreadId) -> SharedString {
    format!("{NOTIFICATION_TAG_PREFIX}{id}").into()
}

/// Opens the session of a notification the user clicks.
pub(crate) fn follow_notifications(cx: &App) {
    cx.on_system_notification_response(|response: SystemNotificationResponse, cx| {
        if !response.tag.starts_with(NOTIFICATION_TAG_PREFIX) {
            return;
        }
        let Some(agents_window) = agents_window_handle(cx) else {
            return;
        };
        let displaced_by = agents_window
            .update(cx, |_, window, _| window.displaced_by())
            .log_err()
            .flatten();
        // Hidden behind a code window, it takes that one's place again.
        let code_window = active_code_window(cx).or(displaced_by);
        open_agents_window(Vec::new(), code_window, cx);
        agents_window
            .update(cx, |this, window, cx| {
                let session = this
                    .sessions
                    .iter()
                    .map(|session| session.id)
                    .find(|id| notification_tag(*id) == response.tag);
                if session.is_some() {
                    this.activate_session(session, window, cx);
                }
            })
            .log_err();
    });
}

impl AgentsWindow {
    pub(crate) fn note_who_awaits_user(
        &mut self,
        id: ThreadId,
        event: &ThreadEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session(id) else {
            return;
        };
        let title = session.title(cx);
        let reason = match change_after(event, session.thread.read(cx)) {
            Change::None => return,
            Change::GoesOn => {
                self.forget_awaiting(id, cx);
                return;
            }
            Change::Awaits(reason) => reason,
        };
        let is_watched =
            self.active_session == Some(id) && window.is_window_active() && window.is_visible();
        if is_watched && reason != Reason::Question {
            self.forget_awaiting(id, cx);
            return;
        }
        let is_notified = !is_watched && AgentsWindowSettings::get_global(cx).notifications;
        if is_notified {
            cx.show_system_notification(SystemNotification {
                tag: notification_tag(id),
                title,
                body: reason.text().into(),
                actions: Vec::new(),
            });
        }
        self.awaiting_user.sessions.insert(
            id,
            AwaitingSession {
                reason,
                is_notified,
            },
        );
    }

    /// The user looks at the session now. Its question stays until it is answered.
    pub(crate) fn see_session(&mut self, id: ThreadId, cx: &App) {
        match self.awaiting_user.sessions.get_mut(&id) {
            Some(session) if session.reason == Reason::Question => {
                if std::mem::take(&mut session.is_notified) {
                    cx.dismiss_system_notification(&notification_tag(id));
                }
            }
            Some(_) => self.forget_awaiting(id, cx),
            None => {}
        }
    }

    pub(crate) fn forget_awaiting(&mut self, id: ThreadId, cx: &App) {
        if let Some(session) = self.awaiting_user.sessions.remove(&id)
            && session.is_notified
        {
            cx.dismiss_system_notification(&notification_tag(id));
        }
    }

    /// Opening the project in the editor also counts as having seen what finished there.
    pub(crate) fn forget_seen_elsewhere(&mut self, cx: &App) {
        let seen = self
            .awaiting_user
            .sessions
            .iter()
            .filter(|(id, awaiting)| {
                let activity = self.session(**id).and_then(|session| {
                    cx.try_global::<AgentActivity>()?
                        .session_activity(session.activity_id)
                });
                awaiting.reason == Reason::Finished && activity.is_none()
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in seen {
            self.forget_awaiting(id, cx);
        }
    }

    pub(crate) fn dismiss_notifications(&mut self, cx: &App) {
        for (id, session) in self.awaiting_user.sessions.drain() {
            if session.is_notified {
                cx.dismiss_system_notification(&notification_tag(id));
            }
        }
    }

    pub(crate) fn go_to_next_awaiting(
        &mut self,
        _: &NextSessionAwaitingYou,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let order = self.sessions_in_sidebar_order(cx);
        let after_active = self
            .active_session
            .and_then(|active| order.iter().position(|session| session.id == active))
            .map_or(0, |position| position + 1);
        let next = (0..order.len())
            .filter_map(|distance| order.get((after_active + distance) % order.len()))
            .map(|session| session.id)
            .filter(|id| self.active_session != Some(*id))
            .filter_map(|id| Some((self.awaiting_user.sessions.get(&id)?.reason, id)))
            // The first one of equals, which is the nearest.
            .min_by_key(|(reason, _)| *reason)
            .map(|(_, id)| id);
        if next.is_some() {
            self.awaiting_user.nobody_awaits = None;
            self.activate_session(next, window, cx);
            return;
        }
        self.awaiting_user.nobody_awaits = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOBODY_AWAITS_DURATION).await;
            this.update(cx, |this, cx| {
                this.awaiting_user.nobody_awaits = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(crate) fn render_nobody_awaits(&self, cx: &App) -> Option<AnyElement> {
        self.awaiting_user.nobody_awaits.as_ref()?;
        Some(
            h_flex()
                .absolute()
                .top_12()
                .left_0()
                .right_0()
                .justify_center()
                .child(
                    floating_card(cx)
                        .debug_selector(|| "nobody-awaits-you".into())
                        .w_auto()
                        .px_3()
                        .py_1p5()
                        .child(Label::new("No other session needs you").size(LabelSize::Small)),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests;
