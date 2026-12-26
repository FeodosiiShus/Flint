//! What the terminals of Claude Code and Codex do with a session beyond the
//! prompt: `/resume` and `/clear` as a list of the sessions the agent stored
//! for this folder with a fresh conversation on top, Shift+Tab through the
//! modes, and signing in.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1021 lines")
)]

use std::sync::Arc;

use chrono::{DateTime, Local, Utc};
use gpui::{
    AnyElement, App, ClipboardItem, Context, DismissEvent, SharedString, Task, WeakEntity, Window,
    actions,
};
use picker::{Picker, PickerDelegate};
use ui::{ListItem, ListItemSpacing, LoadingGate, PopoverMenu, Tooltip, prelude::*};

use super::{
    composer::{ComposerArea, ComposerEvent},
    named,
};
use crate::{
    composer_card,
    harness::Harness,
    open_in_editor,
    thread::{
        AgentThread,
        sessions::{FlintCommand, PastSession},
    },
};

const LOADING_SESSIONS_TEXT: &str = "Loading past conversations…";

pub(super) fn history_available(thread: &AgentThread) -> bool {
    matches!(
        thread.harness,
        Harness::ClaudeCode | Harness::Codex | Harness::KiroCli | Harness::Omp
    ) && thread.session_id().is_some()
}

pub(super) fn history_entry_label(thread: &AgentThread) -> Option<SharedString> {
    history_available(thread).then(|| {
        (if thread.can_resume() {
            "Past conversations"
        } else {
            "New conversation"
        })
        .into()
    })
}

actions!(
    agents_window,
    [
        /// Switches the agent to its next mode, as Shift+Tab does in the
        /// terminals of Claude Code and Codex.
        CycleMode,
    ]
);

impl ComposerArea {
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
            FlintCommand::ShowChanges => cx.emit(ComposerEvent::ShowChanges(None)),
            FlintCommand::OpenFile(file) => {
                let path = self.thread.read(cx).directory.join(file.path());
                open_in_editor::show_in_editor(path, window, cx);
            }
        }
        true
    }

    pub(super) fn render_history_menu(&self, cx: &App) -> Option<AnyElement> {
        if !history_available(self.thread.read(cx)) {
            return None;
        }
        let weak_thread = self.thread.downgrade();
        let menu = PopoverMenu::new("thread-history")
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
            .trigger(
                IconButton::new("thread-history-trigger", IconName::HistoryRerun)
                    .style(ButtonStyle::Transparent)
                    .icon_size(IconSize::Custom(rems(0.)))
                    .box_size(px(0.)),
            )
            .anchor(gpui::Anchor::BottomLeft);
        Some(named("thread-history", menu).into_any_element())
    }

    /// The agent's ways to sign in, when the session failed for want of a
    /// login.
    pub(super) fn render_sign_in(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if !thread.needs_sign_in() {
            return None;
        }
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
                    Some(command) => named(
                        format!("sign-in-method-{index}"),
                        Button::new(("sign-in-method", index), method.name.clone())
                            .style(ButtonStyle::Filled)
                            .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                            .tooltip(Tooltip::text(format!(
                                "Opens a terminal and copies the sign-in command: {command}"
                            )))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    command.to_string(),
                                ));
                                cx.emit(ComposerEvent::OpenTerminal);
                            })),
                    ),
                    None => {
                        let weak_thread = self.thread.downgrade();
                        let method_id = method.id.clone();
                        named(
                            format!("sign-in-method-{index}"),
                            Button::new(("sign-in-method", index), method.name.clone())
                                .style(ButtonStyle::Filled)
                                .tooltip(Tooltip::text(tooltip))
                                .on_click(move |_, _, cx| {
                                    weak_thread
                                        .update(cx, |thread, cx| {
                                            thread.sign_in(method_id.clone(), cx)
                                        })
                                        .ok();
                                }),
                        )
                    }
                }
            });
        Some(
            composer_card(cx)
                .gap_2()
                .p_3()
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
                        this.child(named(
                            "sign-in-done",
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
                        ))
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
    loading: LoadingGate,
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
            loading: LoadingGate::new(),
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

/// A session's title, or else its time, or the start of its id when the agent
/// gave neither.
pub(crate) fn session_title(session: &PastSession) -> SharedString {
    session.title.clone().unwrap_or_else(|| {
        let updated_at = session
            .updated_at
            .as_deref()
            .and_then(|updated_at| DateTime::parse_from_rfc3339(updated_at).ok());
        match updated_at {
            Some(updated_at) => format!(
                "Session of {}",
                updated_at.with_timezone(&Local).format("%b %-d, %H:%M")
            )
            .into(),
            None => {
                let short = session.id.get(..8).unwrap_or(&session.id);
                format!("Session {short}").into()
            }
        }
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
            None if self.loading.placeholder_visible() => LOADING_SESSIONS_TEXT.into(),
            None => return None,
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
            self.loading.set_loading(true, cx);
            // Stored on the delegate, so typing doesn't cancel the listing.
            self._load = cx.spawn_in(window, async move |picker, cx| {
                let sessions = list.await.map_err(|error| {
                    SharedString::from(format!("Could not list past conversations: {error:#}"))
                });
                picker
                    .update_in(cx, |picker, window, cx| {
                        picker.delegate.sessions = Some(sessions);
                        picker.delegate.loading.set_loading(false, cx);
                        picker.refresh(window, cx);
                    })
                    .ok();
            });
        }
        self.filter();
        cx.notify();
        Task::ready(())
    }

    fn render_footer(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        if self.rows.is_empty() {
            return None;
        }
        let (selector, text): (_, SharedString) = match &self.sessions {
            None if self.loading.placeholder_visible() => {
                ("session-list-loading", LOADING_SESSIONS_TEXT.into())
            }
            Some(Err(error)) => ("session-list-error", error.clone()),
            None | Some(Ok(_)) => return None,
        };
        Some(
            named(selector, Label::new(text).color(Color::Muted))
                .px_3()
                .pb_2()
                .into_any_element(),
        )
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
        let item = ListItem::new(index)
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
            );
        Some(named(format!("session-row-{index}"), item).into_any_element())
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

    fn past(id: &str, title: Option<&str>) -> PastSession {
        PastSession {
            id: id.to_string().into(),
            cwd: "/repo".into(),
            title: title.map(|title| title.to_string().into()),
            updated_at: None,
        }
    }

    fn picker(
        sessions: Option<Result<Vec<PastSession>, SharedString>>,
        query: &str,
    ) -> SessionPickerDelegate {
        let mut delegate = SessionPickerDelegate {
            thread: WeakEntity::new_invalid(),
            can_resume: true,
            sessions,
            rows: Vec::new(),
            query: query.to_string(),
            selected_index: 0,
            loading: LoadingGate::new(),
            _load: Task::ready(()),
        };
        delegate.filter();
        delegate
    }

    fn three_sessions() -> Option<Result<Vec<PastSession>, SharedString>> {
        Some(Ok(vec![
            past("aaaa1111", Some("Fix the build")),
            past("bbbb2222", Some("Write tests")),
            past("cccc3333", None),
        ]))
    }

    #[test]
    fn without_a_query_every_session_follows_the_new_conversation_row() {
        let picker = picker(three_sessions(), "");
        assert_eq!(
            picker.rows,
            [
                SessionRow::NewConversation,
                SessionRow::Past(0),
                SessionRow::Past(1),
                SessionRow::Past(2)
            ]
        );
    }

    #[test]
    fn the_newest_session_is_selected_for_resume() {
        assert_eq!(picker(three_sessions(), "").selected_index, 1);
        assert_eq!(
            picker(three_sessions(), "   ").selected_index,
            1,
            "a blank query"
        );
    }

    #[test]
    fn without_sessions_the_new_conversation_row_is_selected() {
        let empty = picker(Some(Ok(Vec::new())), "");
        assert_eq!(empty.rows, [SessionRow::NewConversation]);
        assert_eq!(empty.selected_index, 0);
    }

    #[test]
    fn sessions_still_loading_or_failed_show_only_the_new_conversation_row() {
        assert_eq!(picker(None, "").rows, [SessionRow::NewConversation]);
        assert_eq!(
            picker(Some(Err("boom".into())), "").rows,
            [SessionRow::NewConversation]
        );
    }

    #[test]
    fn a_query_filters_by_title_without_regard_to_case() {
        let picker = picker(three_sessions(), "BUILD");
        assert_eq!(picker.rows, [SessionRow::Past(0)]);
        assert_eq!(picker.selected_index, 0, "a search selects its first row");
    }

    #[test]
    fn a_query_finds_sessions_by_id() {
        assert_eq!(picker(three_sessions(), "bbbb").rows, [SessionRow::Past(1)]);
    }

    #[test]
    fn an_untitled_session_is_found_by_its_shown_name() {
        assert_eq!(
            picker(three_sessions(), "session cccc").rows,
            [SessionRow::Past(2)]
        );
    }

    #[test]
    fn the_new_conversation_row_matches_its_words() {
        for query in ["new", "conversation", "clear", "CLEAR", " new con "] {
            assert!(
                picker(three_sessions(), query)
                    .rows
                    .contains(&SessionRow::NewConversation),
                "{query}"
            );
        }
        assert!(
            !picker(three_sessions(), "tests")
                .rows
                .contains(&SessionRow::NewConversation)
        );
    }

    #[test]
    fn a_query_that_matches_nothing_leaves_no_rows() {
        let picker = picker(three_sessions(), "zzz");
        assert!(picker.rows.is_empty());
        assert_eq!(picker.selected_index, 0);
    }

    #[test]
    fn unicode_titles_are_searched() {
        let sessions = Some(Ok(vec![past("1", Some("Починить СБОРКУ"))]));
        assert_eq!(picker(sessions, "сборку").rows, [SessionRow::Past(0)]);
    }

    #[test]
    fn short_and_unicode_ids_name_untitled_sessions_whole() {
        assert_eq!(session_title(&past("abc", None)).as_ref(), "Session abc");
        assert_eq!(session_title(&past("", None)).as_ref(), "Session ");
        assert_eq!(
            session_title(&past("12345678", None)).as_ref(),
            "Session 12345678"
        );
        assert_eq!(
            session_title(&past("сессия-01", None)).as_ref(),
            "Session сесс",
            "eight bytes are four Cyrillic letters"
        );
        assert_eq!(
            session_title(&past("ab🎉cdefgh", None)).as_ref(),
            "Session ab🎉cd"
        );
    }

    #[test]
    fn an_empty_title_is_still_the_title() {
        assert_eq!(session_title(&past("abc", Some(""))).as_ref(), "");
    }

    fn noon() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-05-10T12:00:00Z")
            .map(|time| time.with_timezone(&Utc))
            .unwrap()
    }

    #[test]
    fn times_at_the_unit_boundaries() {
        let read = |time: &str| relative_time(time, noon());
        assert_eq!(read("2026-05-10T11:59:00Z").as_deref(), Some("1m ago"));
        assert_eq!(read("2026-05-10T11:00:01Z").as_deref(), Some("59m ago"));
        assert_eq!(read("2026-05-10T11:00:00Z").as_deref(), Some("1h ago"));
        assert_eq!(read("2026-05-09T12:00:01Z").as_deref(), Some("23h ago"));
        assert_eq!(read("2026-05-09T12:00:00Z").as_deref(), Some("1d ago"));
        assert_eq!(read("2026-04-10T12:00:01Z").as_deref(), Some("29d ago"));
        assert_eq!(
            read("2026-04-10T12:00:00Z").as_deref(),
            Some("Apr 10, 2026")
        );
    }

    #[test]
    fn future_times_read_as_just_now() {
        assert_eq!(
            relative_time("2026-05-11T12:00:00Z", noon()).as_deref(),
            Some("just now")
        );
    }

    #[test]
    fn times_in_other_zones_are_compared_in_utc() {
        assert_eq!(
            relative_time("2026-05-10T13:30:00+02:00", noon()).as_deref(),
            Some("30m ago")
        );
        assert_eq!(
            relative_time("2025-12-31T23:00:00-05:00", noon()).as_deref(),
            Some("Dec 31, 2025"),
            "old dates read in the zone they were written in"
        );
    }

    #[test]
    fn times_that_are_not_rfc_3339_are_not_shown() {
        for time in [
            "",
            "2026-05-10",
            "2026-05-10 12:00:00",
            "12:00",
            "1715342400",
        ] {
            assert_eq!(relative_time(time, noon()), None, "{time}");
        }
    }

    #[test]
    fn filter_trims_surrounding_whitespace_in_query() {
        let picker = picker(three_sessions(), "  build  ");
        assert_eq!(picker.rows, [SessionRow::Past(0)]);
    }

    #[test]
    fn filter_matches_title_with_mixed_case_query() {
        let picker = picker(three_sessions(), "Fix The Build");
        assert_eq!(picker.rows, [SessionRow::Past(0)]);
    }

    #[test]
    fn filter_matches_partial_id() {
        let picker = picker(three_sessions(), "2222");
        assert_eq!(picker.rows, [SessionRow::Past(1)]);
    }

    #[test]
    fn filter_matches_id_without_case() {
        let picker = picker(three_sessions(), "BBBB");
        assert_eq!(picker.rows, [SessionRow::Past(1)]);
    }

    #[test]
    fn filter_matches_session_word_in_untitled_name() {
        let picker = picker(three_sessions(), "SESSION");
        assert_eq!(picker.rows, [SessionRow::Past(2)]);
    }

    #[test]
    fn filter_matches_conve_fragment_of_new_conversation() {
        let rows = picker(three_sessions(), "conve").rows;
        assert_eq!(rows, [SessionRow::NewConversation]);
    }

    #[test]
    fn filter_matches_new_word_in_new_conversation() {
        let rows = picker(three_sessions(), "NEW").rows;
        assert!(rows.contains(&SessionRow::NewConversation));
    }

    #[test]
    fn filter_excludes_new_conversation_for_other_queries() {
        let rows = picker(three_sessions(), "build").rows;
        assert_eq!(rows, [SessionRow::Past(0)]);
    }

    #[test]
    fn filter_keeps_new_conversation_when_session_title_also_matches() {
        let sessions = Some(Ok(vec![past("1", Some("New thing"))]));
        let rows = picker(sessions, "new").rows;
        assert_eq!(rows, [SessionRow::NewConversation, SessionRow::Past(0)]);
    }

    #[test]
    fn filter_selects_first_past_row_when_query_is_blank() {
        assert_eq!(picker(three_sessions(), "\t\n").selected_index, 1);
    }

    #[test]
    fn filter_selects_zero_when_query_matches_only_past_rows() {
        let delegate = picker(three_sessions(), "tests");
        assert_eq!(delegate.rows, [SessionRow::Past(1)]);
        assert_eq!(delegate.selected_index, 0);
    }

    #[test]
    fn filter_selects_new_row_when_query_matches_both_new_and_past() {
        let sessions = Some(Ok(vec![past("1", Some("New thing"))]));
        let delegate = picker(sessions, "new");
        assert_eq!(delegate.rows.first(), Some(&SessionRow::NewConversation));
        assert_eq!(delegate.selected_index, 0);
    }

    #[test]
    fn filter_loading_sessions_keeps_new_row_for_matching_query() {
        let delegate = picker(None, "new");
        assert_eq!(delegate.rows, [SessionRow::NewConversation]);
        assert_eq!(delegate.selected_index, 0);
    }

    #[test]
    fn filter_loading_sessions_has_no_rows_for_unmatched_query() {
        let delegate = picker(None, "build");
        assert!(delegate.rows.is_empty());
        assert_eq!(delegate.selected_index, 0);
    }

    #[test]
    fn filter_failed_sessions_keep_new_row_for_matching_query() {
        let delegate = picker(Some(Err("network".into())), "new");
        assert_eq!(delegate.rows, [SessionRow::NewConversation]);
    }

    #[test]
    fn filter_failed_sessions_have_no_rows_for_other_query() {
        let delegate = picker(Some(Err("network".into())), "build");
        assert!(delegate.rows.is_empty());
    }

    #[test]
    fn filter_empty_sessions_matches_new_row_but_no_past_rows() {
        let delegate = picker(Some(Ok(Vec::new())), "new");
        assert_eq!(delegate.rows, [SessionRow::NewConversation]);
        let delegate = picker(Some(Ok(Vec::new())), "build");
        assert!(delegate.rows.is_empty());
    }

    #[test]
    fn filter_duplicate_titles_keep_both_rows_in_order() {
        let sessions = Some(Ok(vec![past("1", Some("Same")), past("2", Some("Same"))]));
        let delegate = picker(sessions, "same");
        assert_eq!(delegate.rows, [SessionRow::Past(0), SessionRow::Past(1)]);
        assert_eq!(delegate.selected_index, 0);
    }

    #[test]
    fn filter_matches_cyrillic_id_part() {
        let sessions = Some(Ok(vec![past("сессия-01", None)]));
        assert_eq!(picker(sessions.clone(), "СЕСС").rows, [SessionRow::Past(0)]);
        assert_eq!(picker(sessions, "сессия").rows, [SessionRow::Past(0)]);
    }

    #[test]
    fn filter_blank_query_keeps_all_past_rows_in_order() {
        assert_eq!(
            picker(three_sessions(), "   ").rows,
            [
                SessionRow::NewConversation,
                SessionRow::Past(0),
                SessionRow::Past(1),
                SessionRow::Past(2),
            ]
        );
    }

    #[test]
    fn filter_query_matching_untitled_id_keeps_new_row_absent() {
        assert_eq!(picker(three_sessions(), "cccc").rows, [SessionRow::Past(2)]);
    }

    #[test]
    fn filter_query_with_only_punctuation_matches_nothing() {
        assert!(picker(three_sessions(), "!!").rows.is_empty());
    }

    #[test]
    fn relative_time_59_seconds_is_just_now() {
        assert_eq!(
            relative_time("2026-05-10T11:59:01Z", noon()).as_deref(),
            Some("just now")
        );
    }

    #[test]
    fn relative_time_exactly_60_seconds_is_one_minute() {
        assert_eq!(
            relative_time("2026-05-10T11:59:00Z", noon()).as_deref(),
            Some("1m ago")
        );
    }

    #[test]
    fn relative_time_59_minutes_59_seconds_is_59m() {
        assert_eq!(
            relative_time("2026-05-10T11:00:01Z", noon()).as_deref(),
            Some("59m ago")
        );
    }

    #[test]
    fn relative_time_23_hours_59_minutes_is_hours() {
        assert_eq!(
            relative_time("2026-05-09T12:00:01Z", noon()).as_deref(),
            Some("23h ago")
        );
    }

    #[test]
    fn relative_time_29_days_is_days() {
        assert_eq!(
            relative_time("2026-04-11T12:00:00Z", noon()).as_deref(),
            Some("29d ago")
        );
    }

    #[test]
    fn relative_time_30_days_uses_date() {
        assert_eq!(
            relative_time("2026-04-10T12:00:00Z", noon()).as_deref(),
            Some("Apr 10, 2026")
        );
    }

    #[test]
    fn relative_time_single_digit_day_has_no_padding() {
        assert_eq!(
            relative_time("2026-01-02T12:00:00Z", noon()).as_deref(),
            Some("Jan 2, 2026")
        );
    }

    #[test]
    fn relative_time_previous_year_uses_full_date() {
        assert_eq!(
            relative_time("2025-12-31T23:00:00Z", noon()).as_deref(),
            Some("Dec 31, 2025")
        );
    }

    #[test]
    fn relative_time_leap_day_uses_full_date() {
        assert_eq!(
            relative_time("2024-02-29T00:00:00Z", noon()).as_deref(),
            Some("Feb 29, 2024")
        );
    }

    #[test]
    fn relative_time_offset_zone_boundary() {
        assert_eq!(
            relative_time("2026-05-10T14:00:00+03:00", noon()).as_deref(),
            Some("1h ago")
        );
    }

    #[test]
    fn relative_time_negative_offset_zone() {
        assert_eq!(
            relative_time("2026-05-10T07:00:00-05:00", noon()).as_deref(),
            Some("just now")
        );
    }

    #[test]
    fn relative_time_rejects_missing_timezone() {
        assert_eq!(relative_time("2026-05-10T12:00:00", noon()), None);
    }

    #[test]
    fn session_title_uses_first_eight_chars_of_id() {
        assert_eq!(
            session_title(&past("abcdefghij", None)).as_ref(),
            "Session abcdefgh"
        );
    }

    #[test]
    fn an_untitled_session_is_named_by_its_time() {
        let mut session = past("abcdefghij", None);
        session.updated_at = Some("2026-05-10T12:00:00Z".into());
        let time = chrono::DateTime::parse_from_rfc3339("2026-05-10T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%b %-d, %H:%M");
        assert_eq!(
            session_title(&session).as_ref(),
            format!("Session of {time}")
        );
    }

    #[test]
    fn session_title_preserves_some_title_whitespace() {
        assert_eq!(
            session_title(&past("abcdefgh", Some("  spaced  "))).as_ref(),
            "  spaced  "
        );
    }

    #[test]
    fn session_title_unicode_title_is_preserved() {
        assert_eq!(
            session_title(&past("1", Some("Починить сборку"))).as_ref(),
            "Починить сборку"
        );
    }

    #[test]
    fn session_title_emoji_title_is_preserved() {
        assert_eq!(
            session_title(&past("1", Some("🚀 Launch"))).as_ref(),
            "🚀 Launch"
        );
    }

    #[test]
    fn session_title_id_with_spaces_is_not_trimmed_for_short_ids() {
        assert_eq!(session_title(&past(" ab ", None)).as_ref(), "Session  ab ");
    }
}
