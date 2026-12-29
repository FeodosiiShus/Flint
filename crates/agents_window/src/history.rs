use std::collections::HashMap;

use chrono::{DateTime, Datelike as _, Local, NaiveDate, TimeDelta, Utc};
use editor::{Editor, EditorEvent};
use gpui::{
    Action, App, Context, Empty, Entity, EventEmitter, FocusHandle, Focusable, KeyContext,
    ListAlignment, ListState, MouseButton, Render, SharedString, Subscription, Task, Window, list,
};
use menu::{Cancel, Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious};
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, ScrollAxes, Scrollbars, Tooltip,
    WithScrollbar as _, prelude::*, right_click_menu,
};
use zed_actions::editor::{MoveDown, MoveUp};

use crate::{
    ArchiveSelectedSession, DeleteSelectedSession, RenameSelectedSession, RestoreSelectedSession,
    folder_name,
    sidebar::{
        AgentsSidebarEvent, SIDE_INSET, SessionSummary, format_timestamp, fuzzy_match_positions,
        row_fills, search_field, session_item, splice_changed_items, turning_ring,
    },
    text_style::{AgentText, text_field},
    thread_store::{ThreadId, ThreadStore},
};
use text_search::{Excerpt, LoadedTexts};

mod text_search;

const LIST_OVERDRAW: Pixels = px(400.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum TimeBucket {
    Today,
    Yesterday,
    ThisWeek,
    PastWeek,
    Older,
}

impl TimeBucket {
    fn of(date: NaiveDate, today: NaiveDate) -> Self {
        if date >= today {
            return Self::Today;
        }
        if date == today - TimeDelta::days(1) {
            return Self::Yesterday;
        }
        let week = date.iso_week();
        if week == today.iso_week() {
            Self::ThisWeek
        } else if week == (today - TimeDelta::days(7)).iso_week() {
            Self::PastWeek
        } else {
            Self::Older
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::ThisWeek => "This Week",
            Self::PastWeek => "Past Week",
            Self::Older => "Older",
        }
    }
}

struct HistoryRow {
    summary: SessionSummary,
    is_archived: bool,
    project_name: SharedString,
    timestamp: SharedString,
    highlight_positions: Vec<usize>,
    /// Set when only the conversation matches.
    excerpt: Option<Excerpt>,
}

struct Renaming {
    id: ThreadId,
    editor: Entity<Editor>,
    previous_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

enum HistoryItem {
    Bucket(TimeBucket),
    InConversations,
    ReadingConversations,
    Session(Box<HistoryRow>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ItemId {
    Bucket(TimeBucket),
    InConversations,
    ReadingConversations,
    /// The flag tells whether an excerpt makes the row taller.
    Session(ThreadId, bool),
}

impl HistoryItem {
    fn id(&self) -> ItemId {
        match self {
            Self::Bucket(bucket) => ItemId::Bucket(*bucket),
            Self::InConversations => ItemId::InConversations,
            Self::ReadingConversations => ItemId::ReadingConversations,
            Self::Session(row) => ItemId::Session(row.summary.id, row.excerpt.is_some()),
        }
    }

    fn session(&self) -> Option<&HistoryRow> {
        match self {
            Self::Bucket(_) | Self::InConversations | Self::ReadingConversations => None,
            Self::Session(row) => Some(row),
        }
    }
}

/// What the user asked for. The window owns the sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HistoryEvent {
    Open(ThreadId),
    Archive(ThreadId),
    Restore(ThreadId),
    Delete(ThreadId),
    Rename { id: ThreadId, title: SharedString },
    Closed,
}

impl From<&HistoryEvent> for AgentsSidebarEvent {
    fn from(event: &HistoryEvent) -> Self {
        match event {
            HistoryEvent::Open(id) => Self::Activate(*id),
            HistoryEvent::Archive(id) => Self::Archive(*id),
            HistoryEvent::Restore(id) => Self::Restore(*id),
            HistoryEvent::Delete(id) => Self::Delete(*id),
            HistoryEvent::Rename { id, title } => Self::Rename {
                id: *id,
                title: title.clone(),
            },
            HistoryEvent::Closed => Self::ToggleHistory,
        }
    }
}

/// Every session the user has written in, the archived ones included, latest first.
pub(crate) struct HistoryView {
    focus_handle: FocusHandle,
    filter_editor: Entity<Editor>,
    store: Entity<ThreadStore>,
    list_state: ListState,
    items: Vec<HistoryItem>,
    active_session: Option<ThreadId>,
    selection: Option<ThreadId>,
    hovered_session: Option<ThreadId>,
    renaming: Option<Renaming>,
    problem: Option<SharedString>,
    /// The saved conversations, read once, when something is first searched for.
    texts: Option<LoadedTexts>,
    /// What the latest finished search found. It stays until the next one finishes, so that the
    /// list does not flicker.
    text_matches: HashMap<ThreadId, Excerpt>,
    text_search: Option<Task<()>>,
    says_nothing_found: bool,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<HistoryEvent> for HistoryView {}

impl Focusable for HistoryView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl HistoryView {
    pub(crate) fn new(
        store: &Entity<ThreadStore>,
        active_session: Option<ThreadId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Search sessions", window, cx);
            editor
        });
        let subscriptions = [
            cx.subscribe_in(
                &filter_editor,
                window,
                |this, _, event: &EditorEvent, window, cx| {
                    if matches!(event, EditorEvent::BufferEdited) {
                        this.selection = None;
                        this.search_texts(window, cx);
                        this.update_items(cx);
                        if this.has_filter_query(cx) {
                            // What was found in conversations may be about the previous query.
                            this.selection = this
                                .items
                                .iter()
                                .filter_map(HistoryItem::session)
                                .find(|row| row.excerpt.is_none())
                                .map(|row| row.summary.id);
                        }
                    }
                },
            ),
            cx.observe(store, |this, _, cx| this.update_items(cx)),
        ];
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            filter_editor,
            store: store.clone(),
            list_state: ListState::new(0, ListAlignment::Top, LIST_OVERDRAW),
            items: Vec::new(),
            active_session,
            selection: None,
            hovered_session: None,
            renaming: None,
            problem: None,
            texts: None,
            text_matches: HashMap::new(),
            text_search: None,
            says_nothing_found: false,
            _subscriptions: subscriptions,
        };
        this.update_items(cx);
        this
    }

    pub(crate) fn set_active_session(
        &mut self,
        active_session: Option<ThreadId>,
        cx: &mut Context<Self>,
    ) {
        if self.active_session != active_session {
            self.active_session = active_session;
            cx.notify();
        }
    }

    fn update_items(&mut self, cx: &mut Context<Self>) {
        let previous_ids = self.items.iter().map(HistoryItem::id).collect::<Vec<_>>();
        let previous_position = self.selected_position();
        let query = self.filter_editor.read(cx).text(cx);
        let query = query.trim();
        let now = Utc::now();
        let today = Local::now().date_naive();

        let text_matches = &self.text_matches;
        let (mut rows, mut found_in_text): (Vec<_>, Vec<_>) = self
            .store
            .read(cx)
            .entries()
            .filter_map(|thread| {
                let project_name = folder_name(&thread.project);
                let title_match = fuzzy_match_positions(query, &thread.display_title());
                let branch_matches = thread
                    .branch
                    .as_ref()
                    .is_some_and(|branch| fuzzy_match_positions(query, branch).is_some());
                let name_matches = title_match.is_some()
                    || branch_matches
                    || fuzzy_match_positions(query, &project_name).is_some();
                let excerpt = if name_matches {
                    None
                } else {
                    Some(text_matches.get(&thread.id)?.clone())
                };
                Some(Box::new(HistoryRow {
                    summary: SessionSummary::stored(thread),
                    is_archived: thread.archived,
                    project_name,
                    timestamp: format_timestamp(thread.interacted_at, now).into(),
                    highlight_positions: title_match.unwrap_or_default(),
                    excerpt,
                }))
            })
            .partition(|row| row.excerpt.is_none());
        rows.sort_by_key(|row| std::cmp::Reverse(row.summary.last_interaction));
        found_in_text.sort_by_key(|row| std::cmp::Reverse(row.summary.last_interaction));

        let mut items = Vec::with_capacity(rows.len());
        let mut current_bucket = None;
        for row in rows {
            let date = row
                .summary
                .last_interaction
                .with_timezone(&Local)
                .date_naive();
            let bucket = TimeBucket::of(date, today);
            if current_bucket != Some(bucket) {
                current_bucket = Some(bucket);
                items.push(HistoryItem::Bucket(bucket));
            }
            items.push(HistoryItem::Session(row));
        }
        if !found_in_text.is_empty() {
            items.push(HistoryItem::InConversations);
            items.extend(found_in_text.into_iter().map(HistoryItem::Session));
        }
        if self.text_search.is_some() {
            items.push(HistoryItem::ReadingConversations);
        }
        self.items = items;
        let ids = self.items.iter().map(HistoryItem::id).collect::<Vec<_>>();
        splice_changed_items(&self.list_state, &previous_ids, &ids);

        if self.selection.is_some() && self.selected_position().is_none() {
            // The selected row is gone, so the row that took its place is selected.
            self.selection = previous_position
                .and_then(|position| {
                    self.sessions()
                        .nth(position)
                        .or_else(|| self.sessions().last())
                })
                .map(|(_, id)| id);
        }
        // While a search runs, what was said about the previous one stays.
        if self.has_rows() {
            self.says_nothing_found = false;
        } else if self.text_search.is_none() {
            self.says_nothing_found = true;
        }
        cx.notify();
    }

    fn has_rows(&self) -> bool {
        self.items
            .iter()
            .any(|item| !matches!(item, HistoryItem::ReadingConversations))
    }

    pub(crate) fn refresh_timestamps(&mut self, now: DateTime<Utc>, cx: &mut Context<Self>) {
        let mut changed = false;
        for item in &mut self.items {
            if let HistoryItem::Session(row) = item {
                let timestamp = format_timestamp(row.summary.last_interaction, now);
                if row.timestamp != timestamp {
                    row.timestamp = timestamp.into();
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn report_problem(&mut self, problem: SharedString, cx: &mut Context<Self>) {
        self.problem = Some(problem);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn reported_problem(&self) -> Option<SharedString> {
        self.problem.clone()
    }

    /// The sessions in the list with their index in it.
    fn sessions(&self) -> impl Iterator<Item = (usize, ThreadId)> {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| Some((index, item.session()?.summary.id)))
    }

    /// Where the selected row is among the sessions.
    fn selected_position(&self) -> Option<usize> {
        let selection = self.selection?;
        self.sessions().position(|(_, id)| id == selection)
    }

    fn selected_row(&self) -> Option<&HistoryRow> {
        let selection = self.selection?;
        self.items
            .iter()
            .filter_map(HistoryItem::session)
            .find(|row| row.summary.id == selection)
    }

    fn select_position(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, id)) = self.sessions().nth(position) else {
            return;
        };
        self.selection = Some(id);
        self.list_state.scroll_to_reveal_item(index);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn has_filter_query(&self, cx: &App) -> bool {
        !self.filter_editor.read(cx).text(cx).trim().is_empty()
    }

    fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_editor
            .update(cx, |editor, cx| editor.set_text("", window, cx));
        self.focus_filter(window, cx);
    }

    pub(crate) fn filter_is_focused(&self, window: &Window, cx: &App) -> bool {
        self.filter_editor.focus_handle(cx).is_focused(window)
    }

    pub(crate) fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = None;
        window.focus(&self.filter_editor.focus_handle(cx), cx);
        cx.notify();
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_filter_query(cx) {
            self.clear_filter(window, cx);
        } else {
            cx.emit(HistoryEvent::Closed);
        }
    }

    fn editor_move_down(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        self.select_next(&SelectNext, window, cx);
    }

    fn editor_move_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        self.select_previous(&SelectPrevious, window, cx);
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.selected_position().map_or(0, |position| position + 1);
        let next = if next < self.sessions().count() {
            next
        } else {
            0
        };
        self.select_position(next, window, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected_position() {
            Some(0) => self.focus_filter(window, cx),
            Some(position) => self.select_position(position - 1, window, cx),
            None => self.select_last(&SelectLast, window, cx),
        }
    }

    fn select_first(&mut self, _: &SelectFirst, window: &mut Window, cx: &mut Context<Self>) {
        self.select_position(0, window, cx);
    }

    fn select_last(&mut self, _: &SelectLast, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(last) = self.sessions().count().checked_sub(1) {
            self.select_position(last, window, cx);
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        match self.selection {
            Some(id) => cx.emit(HistoryEvent::Open(id)),
            None => self.select_next(&SelectNext, window, cx),
        }
    }

    /// Asks for something to be done with a session, and forgets what went wrong before.
    fn request(&mut self, event: HistoryEvent, cx: &mut Context<Self>) {
        self.problem = None;
        cx.emit(event);
        cx.notify();
    }

    fn start_renaming(&mut self, id: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .renaming
            .as_ref()
            .is_some_and(|renaming| renaming.id == id)
        {
            return;
        }
        self.finish_renaming(true, window, cx);
        let Some(title) = self
            .items
            .iter()
            .filter_map(HistoryItem::session)
            .find(|row| row.summary.id == id)
            .map(|row| row.summary.title.clone())
        else {
            return;
        };
        let previous_focus = window.focused(cx);
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_text(title, window, cx);
            editor.select_all(&editor::actions::SelectAll, window, cx);
            editor
        });
        window.focus(&editor.focus_handle(cx), cx);
        let subscription = cx.subscribe_in(
            &editor,
            window,
            |this, _, event: &EditorEvent, window, cx| {
                if matches!(event, EditorEvent::Blurred) {
                    this.finish_renaming(true, window, cx);
                }
            },
        );
        self.renaming = Some(Renaming {
            id,
            editor,
            previous_focus,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn finish_renaming(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else {
            return;
        };
        let title = renaming.editor.read(cx).text(cx).trim().to_string();
        let current = self
            .items
            .iter()
            .filter_map(HistoryItem::session)
            .find(|row| row.summary.id == renaming.id)
            .map(|row| row.summary.title.to_string());
        if accept && !title.is_empty() && current.as_deref() != Some(title.as_str()) {
            self.request(
                HistoryEvent::Rename {
                    id: renaming.id,
                    title: title.into(),
                },
                cx,
            );
        }
        if renaming.editor.focus_handle(cx).is_focused(window) {
            window.focus(
                &renaming
                    .previous_focus
                    .unwrap_or_else(|| self.focus_handle.clone()),
                cx,
            );
        }
        cx.notify();
    }

    fn archive_selected(
        &mut self,
        _: &ArchiveSelectedSession,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(row) = self.selected_row().filter(|row| !row.is_archived) {
            let id = row.summary.id;
            self.request(HistoryEvent::Archive(id), cx);
        }
    }

    fn restore_selected(
        &mut self,
        _: &RestoreSelectedSession,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(row) = self.selected_row().filter(|row| row.is_archived) {
            let id = row.summary.id;
            self.request(HistoryEvent::Restore(id), cx);
        }
    }

    fn delete_selected(
        &mut self,
        _: &DeleteSelectedSession,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(row) = self.selected_row() {
            let id = row.summary.id;
            self.request(HistoryEvent::Delete(id), cx);
        }
    }

    fn rename_selected(
        &mut self,
        _: &RenameSelectedSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.selection {
            self.start_renaming(id, window, cx);
        }
    }

    fn dispatch_context(&self, window: &Window, cx: &App) -> KeyContext {
        let mut context = KeyContext::new_with_defaults();
        context.add("AgentsHistory");
        context.add("menu");
        context.add(if self.renaming.is_some() {
            "renaming"
        } else if self.filter_editor.focus_handle(cx).is_focused(window) {
            "searching"
        } else {
            "not_searching"
        });
        context
    }

    fn render_item(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.items.get(index) {
            Some(HistoryItem::Bucket(bucket)) => heading(bucket.label()),
            Some(HistoryItem::InConversations) => heading("In Conversations"),
            Some(HistoryItem::ReadingConversations) => reading_conversations(),
            Some(HistoryItem::Session(row)) => self.render_session(row, window, cx),
            None => Empty.into_any_element(),
        }
    }

    fn row_menu(
        &self,
        id: ThreadId,
        is_archived: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ContextMenu> {
        let history = cx.weak_entity();
        ContextMenu::build(window, cx, move |menu, _, _| {
            let rename = history.clone();
            let open = history.clone();
            let move_session = history.clone();
            let delete = history.clone();
            let (move_label, move_action): (&str, Box<dyn Action>) = if is_archived {
                ("Restore", Box::new(RestoreSelectedSession))
            } else {
                ("Archive", Box::new(ArchiveSelectedSession))
            };
            menu.entry(
                "Rename",
                Some(Box::new(RenameSelectedSession)),
                move |window, cx| {
                    rename
                        .update(cx, |this, cx| this.start_renaming(id, window, cx))
                        .ok();
                },
            )
            .entry("Open", Some(Box::new(Confirm)), move |_, cx| {
                open.update(cx, |this, cx| this.request(HistoryEvent::Open(id), cx))
                    .ok();
            })
            .entry(move_label, Some(move_action), move |_, cx| {
                move_session
                    .update(cx, |this, cx| {
                        let event = if is_archived {
                            HistoryEvent::Restore(id)
                        } else {
                            HistoryEvent::Archive(id)
                        };
                        this.request(event, cx);
                    })
                    .ok();
            })
            .separator()
            .item(
                ContextMenuEntry::new("Delete")
                    .action(Box::new(DeleteSelectedSession))
                    .handler(move |_, cx| {
                        delete
                            .update(cx, |this, cx| this.request(HistoryEvent::Delete(id), cx))
                            .ok();
                    })
                    .danger(),
            )
        })
    }

    fn render_title_editor(
        &self,
        editor: &Entity<Editor>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .debug_selector(|| "agent-session-title-editor".into())
            .flex_1()
            .min_w_0()
            .h(AgentText::Body.row_height(cx))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.finish_renaming(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Cancel, window, cx| this.finish_renaming(false, window, cx)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(text_field(editor, AgentText::Body, cx))
    }

    fn render_session(
        &self,
        row: &HistoryRow,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.summary.id;
        let is_hovered = self.hovered_session == Some(id);
        let renaming = self.renaming.as_ref().filter(|renaming| renaming.id == id);
        let has_keyboard_cursor =
            self.selection == Some(id) && self.focus_handle.contains_focused(window, cx);
        let is_active = self.active_session == Some(id);
        let item = session_item(id.element("agents-history-item"), &row.summary, Vec::new())
            .fills(row_fills(cx))
            .project_name(row.project_name.clone())
            .timestamp(row.timestamp.clone())
            .highlight_positions(row.highlight_positions.clone())
            .when_some(row.excerpt.clone(), |this, excerpt| {
                this.excerpt(excerpt.text, excerpt.highlight_positions)
            })
            .when(row.is_archived, |this| {
                this.archived(true).title_label_color(Color::Muted)
            })
            .selected(is_active)
            .when(is_active, |this| {
                this.title_label_color(Color::Custom(ui::strong_text(cx)))
            })
            .focused(has_keyboard_cursor)
            .hovered(is_hovered)
            .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                if *is_hovered {
                    this.hovered_session = Some(id);
                } else if this.hovered_session == Some(id) {
                    this.hovered_session = None;
                }
                cx.notify();
            }))
            .when(is_hovered && renaming.is_none(), |this| {
                this.action_slot(self.render_actions(id, row.is_archived, cx))
            })
            .when_some(renaming, |this, renaming| {
                this.title_slot(self.render_title_editor(&renaming.editor, cx))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.request(HistoryEvent::Open(id), cx)));
        let history = cx.weak_entity();
        let is_archived = row.is_archived;
        div()
            .px(SIDE_INSET)
            .pb(px(2.))
            .child(
                right_click_menu(SharedString::from(format!("agents-history-row-menu-{id}")))
                    .trigger(move |menu_open, _, _| {
                        div()
                            .debug_selector(move || format!("agents-history-row-{id}"))
                            .child(item.menu_open(menu_open))
                    })
                    .maybe_menu(move |window, cx| {
                        history
                            .update(cx, |this, cx| this.row_menu(id, is_archived, window, cx))
                            .ok()
                    }),
            )
            .into_any_element()
    }

    fn render_actions(
        &self,
        id: ThreadId,
        is_archived: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let move_button = if is_archived {
            div()
                .debug_selector(move || format!("agents-history-restore-{id}"))
                .child(
                    IconButton::new(id.element("restore-agent-session"), IconName::Undo)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::for_action_title_in(
                            "Restore Session",
                            &RestoreSelectedSession,
                            &self.focus_handle,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request(HistoryEvent::Restore(id), cx)
                        })),
                )
        } else {
            div()
                .debug_selector(move || format!("agents-history-archive-{id}"))
                .child(
                    IconButton::new(
                        id.element("archive-agent-session-in-history"),
                        IconName::Archive,
                    )
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::for_action_title_in(
                        "Archive Session",
                        &ArchiveSelectedSession,
                        &self.focus_handle,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.request(HistoryEvent::Archive(id), cx)
                    })),
                )
        };
        h_flex().gap(px(2.)).child(move_button).child(
            div()
                .debug_selector(move || format!("agents-history-delete-{id}"))
                .child(
                    IconButton::new(id.element("delete-agent-session"), IconName::Trash)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::for_action_title_in(
                            "Delete Session",
                            &DeleteSelectedSession,
                            &self.focus_handle,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request(HistoryEvent::Delete(id), cx)
                        })),
                ),
        )
    }

    fn render_problem(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let problem = self.problem.clone()?;
        Some(
            h_flex()
                .debug_selector(|| "agents-history-problem".into())
                .w_full()
                .flex_none()
                .items_start()
                .px(px(12.))
                .py(px(8.))
                .gap(px(8.))
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Medium)
                        .color(ui::waiting_color(cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(problem).size(LabelSize::Small)),
                )
                .child(
                    CloseButton::new("dismiss-history-problem", CloseButtonSize::Inline)
                        .aria_label("Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.problem = None;
                            cx.notify();
                        })),
                ),
        )
    }
}

fn heading(label: &'static str) -> AnyElement {
    div()
        .w_full()
        .h(px(34.))
        .px(px(12.))
        .pt(px(10.))
        .flex()
        .items_center()
        .child(
            Label::new(label)
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .into_any_element()
}

fn reading_conversations() -> AnyElement {
    h_flex()
        .debug_selector(|| "agents-history-reading".into())
        .w_full()
        .h(px(34.))
        .px(px(12.))
        .pt(px(10.))
        .items_center()
        .gap(px(8.))
        .child(
            Label::new("In Conversations")
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .child(turning_ring())
        .into_any_element()
}

impl Render for HistoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clear = CloseButton::new("clear-history-filter", CloseButtonSize::Inline)
            .aria_label("Clear search")
            .tooltip(Tooltip::text("Clear Search"))
            .on_click(cx.listener(|this, _, window, cx| this.clear_filter(window, cx)));
        let shows_message =
            !self.has_rows() && (!self.has_filter_query(cx) || self.says_nothing_found);
        let message = shows_message.then(|| {
            if self.has_filter_query(cx) {
                "No sessions match your search."
            } else {
                "Sessions you have written in appear here."
            }
        });
        v_flex()
            .debug_selector(|| "agents-history".into())
            .key_context(self.dispatch_context(window, cx))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .on_action(cx.listener(Self::editor_move_down))
            .on_action(cx.listener(Self::editor_move_up))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::archive_selected))
            .on_action(cx.listener(Self::restore_selected))
            .on_action(cx.listener(Self::delete_selected))
            .on_action(cx.listener(Self::rename_selected))
            .w_full()
            .flex_1()
            .min_h_0()
            .child(
                search_field(&self.filter_editor, Some(clear), window, cx)
                    .mx(SIDE_INSET)
                    .debug_selector(|| "agents-history-filter".into()),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        list(self.list_state.clone(), cx.processor(Self::render_item))
                            .size_full()
                            .pb(px(8.)),
                    )
                    .children(message.map(|message| {
                        div()
                            .debug_selector(|| "agents-history-empty".into())
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .px(px(12.))
                            .pt(px(16.))
                            .child(
                                Label::new(message)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            )
                    }))
                    .custom_scrollbars(
                        Scrollbars::new(ScrollAxes::Vertical)
                            .tracked_scroll_handle(&self.list_state),
                        window,
                        cx,
                    ),
            )
            .children(self.render_problem(cx))
    }
}

#[cfg(test)]
impl HistoryView {
    /// The sessions listed, in order, each with what is shown of its conversation.
    fn listed(&self) -> Vec<(ThreadId, Option<SharedString>)> {
        self.items
            .iter()
            .filter_map(HistoryItem::session)
            .map(|row| {
                let excerpt = row.excerpt.as_ref().map(|excerpt| excerpt.text.clone());
                (row.summary.id, excerpt)
            })
            .collect()
    }

    fn says_nothing_found(&self) -> bool {
        !self.has_rows() && self.says_nothing_found
    }
}

#[cfg(test)]
fn excerpt_for_test(message: &str, query: &str) -> Option<(SharedString, Vec<usize>)> {
    let excerpt = text_search::excerpt(message, query)?;
    Some((excerpt.text, excerpt.highlight_positions))
}

#[cfg(test)]
mod tests;
