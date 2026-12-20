//! What the terminals of Claude Code and Codex do with a session beyond the
//! prompt: `/resume` and `/clear` as a list of the sessions the agent stored
//! for this folder with a fresh conversation on top, Shift+Tab through the
//! modes, and signing in.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use gpui::{
    AnyElement, App, ClipboardItem, Context, DismissEvent, SharedString, Task, WeakEntity, Window,
    actions,
};
use picker::{Picker, PickerDelegate};
use theme::ActiveTheme as _;
use ui::{ListItem, ListItemSpacing, PopoverMenu, Tooltip, prelude::*};

use super::ThreadView;
use crate::{
    harness::Harness,
    thread::{
        AgentThread,
        sessions::{FlintCommand, PastSession},
    },
};
use workspace::AppState;

actions!(
    agents_window,
    [
        /// Switches the agent to its next mode, as Shift+Tab does in the
        /// terminals of Claude Code and Codex.
        CycleMode,
    ]
);

impl ThreadView {
    pub(super) fn cycle_mode(&mut self, _: &CycleMode, _: &mut Window, cx: &mut Context<Self>) {
        self.thread.update(cx, |thread, cx| thread.cycle_mode(cx));
    }

    /// Runs a command Flint answers itself; returns whether `text` was one.
    pub(super) fn run_flint_command(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(command) = self.thread.read(cx).flint_command(text) else {
            return false;
        };
        match command {
            FlintCommand::Resume => self.history_menu.show(window, cx),
            FlintCommand::NewConversation => {
                self.thread
                    .update(cx, |thread, cx| thread.new_conversation(cx));
            }
            FlintCommand::ShowChanges => self.show_panel(window, cx),
            FlintCommand::OpenFile(file) => {
                let path = self.thread.read(cx).directory.join(file.path());
                match AppState::try_global(cx) {
                    Some(app_state) => workspace::open_paths(
                        &[path],
                        app_state,
                        workspace::OpenOptions::default(),
                        cx,
                    )
                    .detach_and_log_err(cx),
                    None => log::error!("no app state to open {}", path.display()),
                }
            }
        }
        true
    }

    /// The history button: past conversations and a fresh one, as the
    /// terminal's `/resume` and `/clear` offer them.
    pub(super) fn render_history_button(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if !matches!(
            thread.harness,
            Harness::ClaudeCode | Harness::Codex | Harness::KiroCli | Harness::Omp
        ) || thread.session_id().is_none()
        {
            return None;
        }
        let tooltip = if thread.can_resume() {
            "Past conversations"
        } else {
            "New conversation"
        };
        let weak_thread = self.thread.downgrade();
        Some(
            PopoverMenu::new("thread-history")
                .with_handle(self.history_menu.clone())
                .menu(move |window, cx| {
                    let delegate = SessionPickerDelegate::new(weak_thread.clone(), cx);
                    Some(cx.new(|cx| {
                        Picker::list(delegate, window, cx)
                            .popover()
                            .initial_width(rems(26.))
                            .max_height(rems(24.))
                    }))
                })
                .trigger_with_tooltip(
                    IconButton::new("thread-history-trigger", IconName::HistoryRerun)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .disabled(thread.status.is_running()),
                    Tooltip::text(tooltip),
                )
                .anchor(gpui::Anchor::BottomLeft)
                .into_any_element(),
        )
    }

    /// The agent's ways to sign in, when the session failed for want of a
    /// login.
    pub(super) fn render_sign_in(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if !thread.needs_sign_in() {
            return None;
        }
        let colors = cx.theme().colors();
        let terminal_sign_in = thread
            .features
            .auth_methods
            .iter()
            .find(|method| method.terminal_command.is_some())
            .map(|method| method.id.clone());
        let buttons = thread
            .features
            .auth_methods
            .iter()
            .enumerate()
            .map(|(index, method)| {
                let tooltip = method
                    .description
                    .clone()
                    .unwrap_or_else(|| method.name.clone());
                match method.terminal_command.clone() {
                    // A terminal sign-in runs the agent's own login, which
                    // asks in the terminal; Flint opens one with the command
                    // to paste, then starts the session again.
                    Some(command) => Button::new(("sign-in-method", index), method.name.clone())
                        .style(ButtonStyle::Filled)
                        .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                        .tooltip(Tooltip::text(format!(
                            "Opens a terminal and copies the sign-in command: {command}"
                        )))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(command.to_string()));
                            this.open_terminal(window, cx);
                        })),
                    None => {
                        let weak_thread = self.thread.downgrade();
                        let method_id = method.id.clone();
                        Button::new(("sign-in-method", index), method.name.clone())
                            .style(ButtonStyle::Filled)
                            .tooltip(Tooltip::text(tooltip))
                            .on_click(move |_, _, cx| {
                                weak_thread
                                    .update(cx, |thread, cx| thread.sign_in(method_id.clone(), cx))
                                    .ok();
                            })
                    }
                }
            });
        Some(
            v_flex()
                .gap_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant.opacity(0.7))
                .bg(colors.element_background.opacity(0.7))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Icon::new(IconName::Lock)
                                .size(IconSize::Small)
                                .color(Color::Accent),
                        )
                        .child(Label::new(format!("Sign in to {}", thread.harness.name()))),
                )
                .child(h_flex().gap_1().flex_wrap().children(buttons).when_some(
                    terminal_sign_in,
                    |this, method_id| {
                        let weak_thread = self.thread.downgrade();
                        this.child(
                            Button::new("sign-in-done", "I've signed in")
                                .style(ButtonStyle::Subtle)
                                .tooltip(Tooltip::text("Start the session again"))
                                .on_click(move |_, _, cx| {
                                    weak_thread
                                        .update(cx, |thread, cx| {
                                            thread.sign_in(method_id.clone(), cx)
                                        })
                                        .ok();
                                }),
                        )
                    },
                ))
                .into_any_element(),
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SessionRow {
    NewConversation,
    Past(usize),
}

pub(crate) struct SessionPickerDelegate {
    thread: WeakEntity<AgentThread>,
    can_resume: bool,
    /// `None` until the agent answers `session/list`.
    sessions: Option<Result<Vec<PastSession>, SharedString>>,
    pub(crate) rows: Vec<SessionRow>,
    query: String,
    selected_index: usize,
    _load: Task<()>,
}

impl SessionPickerDelegate {
    pub(crate) fn new(thread: WeakEntity<AgentThread>, cx: &App) -> Self {
        let can_resume = thread
            .read_with(cx, |thread, _| thread.can_resume())
            .unwrap_or(false);
        Self {
            thread,
            can_resume,
            sessions: (!can_resume).then(|| Ok(Vec::new())),
            rows: vec![SessionRow::NewConversation],
            query: String::new(),
            selected_index: 0,
            _load: Task::ready(()),
        }
    }

    fn filter(&mut self) {
        let query = self.query.trim().to_lowercase();
        let mut rows = Vec::new();
        if query.is_empty() || "new conversation clear".contains(&query) {
            rows.push(SessionRow::NewConversation);
        }
        if let Some(Ok(sessions)) = &self.sessions {
            rows.extend(
                sessions
                    .iter()
                    .enumerate()
                    .filter(|(_, session)| {
                        query.is_empty()
                            || session_title(session).to_lowercase().contains(&query)
                            || session.id.to_lowercase().contains(&query)
                    })
                    .map(|(index, _)| SessionRow::Past(index)),
            );
        }
        self.rows = rows;
        // The newest stored session is what `/resume` is opened for.
        self.selected_index = self
            .rows
            .iter()
            .position(|row| matches!(row, SessionRow::Past(_)))
            .filter(|_| query.is_empty())
            .unwrap_or(0);
    }
}

/// A session's title, or the start of its id when the agent gave none.
pub(crate) fn session_title(session: &PastSession) -> SharedString {
    session.title.clone().unwrap_or_else(|| {
        let short = session.id.get(..8).unwrap_or(&session.id);
        format!("Session {short}").into()
    })
}

/// `just now`, `5m ago`, `3h ago`, `2d ago`, or the date for older ones.
pub(crate) fn relative_time(updated_at: &str, now: DateTime<Utc>) -> Option<String> {
    let updated_at = DateTime::parse_from_rfc3339(updated_at).ok()?;
    let elapsed = now.signed_duration_since(updated_at.with_timezone(&Utc));
    let minutes = elapsed.num_minutes();
    Some(if minutes < 1 {
        "just now".to_string()
    } else if minutes < 60 {
        format!("{minutes}m ago")
    } else if elapsed.num_hours() < 24 {
        format!("{}h ago", elapsed.num_hours())
    } else if elapsed.num_days() < 30 {
        format!("{}d ago", elapsed.num_days())
    } else {
        updated_at.format("%b %-d, %Y").to_string()
    })
}

impl PickerDelegate for SessionPickerDelegate {
    type ListItem = AnyElement;

    fn name() -> &'static str {
        "agent session history"
    }

    fn match_count(&self) -> usize {
        self.rows.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = index.min(self.rows.len().saturating_sub(1));
        cx.notify();
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Search past conversations…".into()
    }

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        Some(match &self.sessions {
            None => "Loading past conversations…".into(),
            Some(Err(error)) => error.clone(),
            Some(Ok(_)) => "No matches".into(),
        })
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        self.query = query;
        if self.sessions.is_none() && self.can_resume {
            let Ok(list) = self
                .thread
                .update(cx, |thread, cx| thread.list_sessions(cx))
            else {
                return Task::ready(());
            };
            // Stored on the delegate, so typing doesn't cancel the listing.
            self._load = cx.spawn_in(window, async move |picker, cx| {
                let sessions = list.await.map_err(|error| {
                    SharedString::from(format!("Could not list past conversations: {error:#}"))
                });
                picker
                    .update(cx, |picker, cx| {
                        picker.delegate.sessions = Some(sessions);
                        picker.delegate.filter();
                        cx.notify();
                    })
                    .ok();
            });
        }
        self.filter();
        cx.notify();
        Task::ready(())
    }

    fn confirm(&mut self, _secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(row) = self.rows.get(self.selected_index).cloned() else {
            return;
        };
        match row {
            SessionRow::NewConversation => {
                self.thread
                    .update(cx, |thread, cx| thread.new_conversation(cx))
                    .ok();
            }
            SessionRow::Past(index) => {
                let Some(session) = self
                    .sessions
                    .as_ref()
                    .and_then(|sessions| sessions.as_ref().ok())
                    .and_then(|sessions| sessions.get(index))
                    .cloned()
                else {
                    return;
                };
                self.thread
                    .update(cx, |thread, cx| thread.resume_session(session, cx))
                    .ok();
            }
        }
        self.dismissed(window, cx);
    }

    fn dismissed(&mut self, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        cx.emit(DismissEvent);
    }

    fn render_match(
        &self,
        index: usize,
        selected: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let (icon, title, detail): (IconName, SharedString, Option<String>) =
            match self.rows.get(index)? {
                SessionRow::NewConversation => (IconName::Plus, "New conversation".into(), None),
                SessionRow::Past(session_index) => {
                    let session = self.sessions.as_ref()?.as_ref().ok()?.get(*session_index)?;
                    (
                        IconName::HistoryRerun,
                        session_title(session),
                        session
                            .updated_at
                            .as_deref()
                            .and_then(|updated_at| relative_time(updated_at, Utc::now())),
                    )
                }
            };
        Some(
            ListItem::new(index)
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(selected)
                .start_slot(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(Label::new(title).truncate()))
                        .children(detail.map(|detail| {
                            Label::new(detail)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                        })),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_a_history_list() {
        let now = DateTime::parse_from_rfc3339("2026-05-10T12:00:00Z")
            .map(|time| time.with_timezone(&Utc))
            .unwrap();
        let read = |time: &str| relative_time(time, now);
        assert_eq!(read("2026-05-10T11:59:40Z").as_deref(), Some("just now"));
        assert_eq!(read("2026-05-10T11:55:00Z").as_deref(), Some("5m ago"));
        assert_eq!(read("2026-05-10T09:00:00+00:00").as_deref(), Some("3h ago"));
        assert_eq!(read("2026-05-08T12:00:00Z").as_deref(), Some("2d ago"));
        assert_eq!(read("2026-01-02T12:00:00Z").as_deref(), Some("Jan 2, 2026"));
        assert_eq!(read("yesterday"), None);
    }

    #[test]
    fn untitled_sessions_are_named_by_their_id() {
        let session = PastSession {
            id: "0193f5c2-aaaa".into(),
            cwd: "/repo".into(),
            title: None,
            updated_at: None,
        };
        assert_eq!(session_title(&session).as_ref(), "Session 0193f5c2");
        let session = PastSession {
            title: Some("Fix the build".into()),
            ..session
        };
        assert_eq!(session_title(&session).as_ref(), "Fix the build");
    }
}
