use chrono::Utc;
use std::{
    collections::HashSet,
    ops::Range,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::{
    PermissionOptionKind, PlanEntryStatus, ToolCallStatus, ToolKind,
};
use editor::{Editor, EditorElement, EditorEvent, EditorStyle, HighlightKey, MultiBufferOffset};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, Entity, FocusHandle, Focusable,
    FollowMode, HighlightStyle, ListAlignment, ListState, ScrollStrategy, SharedString, StyledText,
    Subscription, Task, TextStyle, UniformListScrollHandle, Window, list, pulsating_between, px,
    uniform_list,
};
use markdown::{MarkdownElement, MarkdownFont, MarkdownStyle};
use picker::Picker;
use settings::Settings as _;
use theme::ActiveTheme as _;
use ui::{
    ContextMenu, DropdownMenu, DropdownStyle, HighlightedLabel, ListItem, ListItemSpacing,
    PopoverMenu, Tooltip, prelude::*,
};
use zed_actions::editor::{MoveDown, MoveUp};

use workspace::AppState;

use crate::{
    SendMessage, StopTurn, ToggleReview,
    harness::Harness,
    inspector::{Inspector, InspectorEvent},
    thread::{
        AgentThread, ComputedDiff, DiffLine, OptionCategory, SlashCommand, Subagent,
        SubagentStatus, ThreadEntry, ThreadEvent, ThreadOption, ThreadStatus, ToolEntry, TurnStats,
        keywords::{self, KeywordLetter},
        kiro::{self, ConsentScope, KiroTab},
        mentions::{self, FileIndex},
    },
    usage::{self, UsageMonitor, UsageReport, UsageState},
};

mod child_session_view;
mod elicitation_card;
mod image_paste;
mod kiro_panel;
pub(crate) mod model_picker;
mod omp_panel;
mod omp_tools;
mod session_controls;

use model_picker::ModelPickerDelegate;
use session_controls::SessionPickerDelegate;

const TIMELINE_WIDTH: f32 = 760.;
/// Long tool output and diffs are cut here; the rest is in the file itself.
const MAX_SHOWN_LINES: usize = 400;
/// How far past the screen the timeline lays out rows, so scrolling a little
/// shows rows that are ready.
const TIMELINE_OVERDRAW: f32 = 1000.;
/// Typing faster than this searches once, for the last query.
pub(crate) const MENTION_SEARCH_DELAY: Duration = Duration::from_millis(40);
/// Files the agent adds show up once the index is this old.
const MENTION_INDEX_LIFETIME: Duration = Duration::from_secs(20);
const MAX_FILE_SUGGESTIONS: usize = 50;
const MAX_MODEL_SUGGESTIONS: usize = 50;
const SUGGESTION_ROW_HEIGHT: f32 = 28.;
const MAX_VISIBLE_SUGGESTIONS: usize = 8;

/// What the composer can complete at the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SuggestionKind {
    /// `/name` at the start, or Codex's `$skill`.
    Commands,
    /// `@path` anywhere.
    Files,
    /// omp's `^provider/id` model tags, which pick the model of subagents.
    Models,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Suggestion {
    Command(SlashCommand),
    File {
        path: SharedString,
        positions: Vec<usize>,
    },
    Model {
        value: SharedString,
        name: SharedString,
    },
}

pub(crate) struct Suggestions {
    pub(crate) kind: SuggestionKind,
    /// The composer's text these were found for; once it changes they are
    /// stale.
    text: String,
    /// What a chosen suggestion replaces.
    range: Range<usize>,
    query: String,
    pub(crate) items: Vec<Suggestion>,
    pub(crate) selected: usize,
    pub(crate) searching: bool,
}

/// The chat for one agent: what it did, what it asks, and the box to answer.
pub struct ThreadView {
    thread: Entity<AgentThread>,
    composer: Entity<Editor>,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    /// Subscription numbers of harnesses that report them outside the
    /// session; omp's come from the session itself.
    usage: Entity<UsageMonitor>,
    /// One row per thread entry, then a row for how the session started or
    /// ended and what it changed. Only the rows on screen are drawn.
    pub(crate) timeline: ListState,
    pub(crate) expanded_entries: HashSet<usize>,
    expanded_subagents: HashSet<(usize, SharedString)>,
    history_menu: ui::PopoverMenuHandle<Picker<SessionPickerDelegate>>,
    pasted_images: Vec<image_paste::PastedImage>,
    /// The tab of Kiro's panel that is open, if any.
    kiro_tab: Option<KiroTab>,
    omp_tab: Option<omp_panel::OmpTab>,
    /// How far an "always" answer to a Kiro permission reaches.
    kiro_consent_scope: ConsentScope,
    inspector: Option<Entity<Inspector>>,
    _inspector_events: Option<Subscription>,
    pub(crate) review_open: bool,
    focus_handle: FocusHandle,
    pub(crate) suggestions: Option<Suggestions>,
    suggestion_scroll: UniformListScrollHandle,
    /// The session folder's files for `@`, built when first needed.
    pub(crate) mention_index: Option<Arc<FileIndex>>,
    mention_index_built: Option<Instant>,
    mention_index_building: bool,
    mention_cancel: Arc<AtomicBool>,
    /// The keyword colours painted in the composer now.
    highlighted_stops: Vec<usize>,
    _mention_index_task: Task<()>,
    _mention_search: Task<()>,
    elicitation_cards: Vec<Entity<elicitation_card::ElicitationCard>>,
    _subscriptions: Vec<Subscription>,
}

impl ThreadView {
    pub fn new(
        thread: Entity<AgentThread>,
        branch: Option<SharedString>,
        is_linked_worktree: bool,
        usage: Entity<UsageMonitor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = match thread.read(cx).harness {
            Harness::Omp => "Send follow-up…  / for commands, @ for files, ^ for models",
            Harness::Codex => "Send follow-up…  / for commands, $ for skills, @ for files",
            Harness::ClaudeCode | Harness::KiroCli => {
                "Send follow-up…  / for commands, @ for files"
            }
        };
        let composer = cx.new(|cx| {
            let mut editor = Editor::auto_height(1, 10, window, cx);
            editor.set_placeholder_text(placeholder, window, cx);
            editor
        });
        let timeline = ListState::new(
            thread.read(cx).entries.len() + 1,
            ListAlignment::Top,
            px(TIMELINE_OVERDRAW),
        );
        timeline.set_follow_mode(FollowMode::Tail);
        let subscriptions = vec![
            cx.observe(&thread, |this, _, cx| {
                this.sync_timeline(cx);
                this.take_requested_kiro_tab(cx);
                // New commands from the agent show in an open list right away.
                if this
                    .suggestions
                    .as_ref()
                    .is_some_and(|suggestions| suggestions.kind == SuggestionKind::Commands)
                {
                    this.update_suggestions(cx);
                }
                cx.notify();
            }),
            cx.subscribe(&thread, |_, _, _: &ThreadEvent, cx| cx.notify()),
            cx.observe(&composer, |_, _, cx| cx.notify()),
            cx.subscribe(&composer, |this, _, event: &EditorEvent, cx| match event {
                EditorEvent::BufferEdited => {
                    this.paint_keywords(cx);
                    this.update_suggestions(cx);
                }
                EditorEvent::SelectionsChanged { .. } => this.update_suggestions(cx),
                _ => {}
            }),
            cx.observe(&usage, |_, _, cx| cx.notify()),
        ];
        Self {
            thread,
            composer,
            branch,
            is_linked_worktree,
            usage,
            timeline,
            expanded_entries: HashSet::default(),
            expanded_subagents: HashSet::default(),
            history_menu: ui::PopoverMenuHandle::default(),
            pasted_images: Vec::new(),
            kiro_tab: None,
            omp_tab: None,
            kiro_consent_scope: ConsentScope::Session,
            inspector: None,
            _inspector_events: None,
            review_open: false,
            focus_handle: cx.focus_handle(),
            suggestions: None,
            suggestion_scroll: UniformListScrollHandle::new(),
            mention_index: None,
            mention_index_built: None,
            mention_index_building: false,
            mention_cancel: Arc::new(AtomicBool::new(false)),
            highlighted_stops: Vec::new(),
            _mention_index_task: Task::ready(()),
            _mention_search: Task::ready(()),
            elicitation_cards: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    #[cfg(test)]
    pub fn composer(&self) -> &Entity<Editor> {
        &self.composer
    }

    /// Adds rows for new entries. Rows on screen are measured again on every
    /// frame, so an entry that grew needs nothing here.
    fn sync_timeline(&mut self, cx: &App) {
        let row_count = self.thread.read(cx).entries.len() + 1;
        let previous_row_count = self.timeline.item_count();
        if row_count < previous_row_count {
            // A cleared or resumed session: rows are other entries now.
            self.expanded_entries.clear();
            self.expanded_subagents.clear();
            self.timeline.reset(row_count);
        } else if row_count > previous_row_count {
            let end_row = previous_row_count.saturating_sub(1);
            self.timeline
                .splice(end_row..end_row, row_count - previous_row_count);
        }
    }

    pub fn send_message(&mut self, _: &SendMessage, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_open_suggestions(cx) {
            self.accept_selected_suggestion(window, cx);
            return;
        }
        self.send_composer_text(window, cx);
    }

    fn send_composer_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_send(cx) {
            return;
        }
        self.suggestions = None;
        let text = self.composer.read(cx).text(cx);
        if text.trim().is_empty() {
            return;
        }
        let images = self.take_pasted_images(&text);
        if !self.run_kiro_view_command(&text, window, cx)
            && !self.run_flint_command(&text, window, cx)
        {
            self.thread.update(cx, |thread, cx| {
                thread.attach_images(images);
                thread.send(text, cx)
            });
        }
        self.composer
            .update(cx, |editor, cx| editor.set_text("", window, cx));
        self.sync_timeline(cx);
        self.timeline.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    pub(crate) fn can_send(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        !thread.omp.in_terminal
            && !matches!(
                thread.status,
                ThreadStatus::Failed(_) | ThreadStatus::Closed(_)
            )
    }

    pub fn stop(&mut self, _: &StopTurn, _: &mut Window, cx: &mut Context<Self>) {
        if self.suggestions.take().is_some() {
            cx.notify();
            return;
        }
        if !self.thread.read(cx).status.is_running() {
            cx.propagate();
            return;
        }
        self.cancel_turn(cx);
    }

    fn cancel_turn(&mut self, cx: &mut Context<Self>) {
        if !self.thread.read(cx).status.is_running() {
            return;
        }
        self.suggestions = None;
        self.thread.update(cx, |thread, cx| thread.cancel(cx));
        cx.notify();
    }

    pub fn toggle_review(&mut self, _: &ToggleReview, window: &mut Window, cx: &mut Context<Self>) {
        if self.review_open {
            self.review_open = false;
            cx.notify();
        } else {
            self.show_panel(window, cx);
        }
    }

    /// The commands matching what is typed, while the composer holds only a
    /// command name.
    #[cfg(test)]
    pub fn matching_commands(&self, cx: &App) -> Vec<SlashCommand> {
        commands_matching(
            &self.composer.read(cx).text(cx),
            &self.thread.read(cx).commands,
        )
    }

    fn composer_text_and_cursor(&self, cx: &mut App) -> (String, usize) {
        self.composer.update(cx, |editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            let cursor = editor
                .selections
                .newest::<MultiBufferOffset>(&snapshot)
                .head()
                .0;
            (editor.text(cx), cursor)
        })
    }

    /// Finds what the composer can complete at the cursor: commands while it
    /// holds only a command name, files after `@`, and for omp models after
    /// `^`.
    pub(crate) fn update_suggestions(&mut self, cx: &mut Context<Self>) {
        let (text, cursor) = self.composer_text_and_cursor(cx);
        let previous = self.suggestions.take();
        let thread = self.thread.read(cx);
        let found = |kind, range: Range<usize>, query: String, items: Vec<Suggestion>| {
            let selected = previous
                .as_ref()
                .filter(|previous| previous.kind == kind && previous.query == query)
                .map(|previous| previous.selected.min(items.len().saturating_sub(1)))
                .unwrap_or(0);
            Suggestions {
                kind,
                text: text.clone(),
                range,
                query,
                items,
                selected,
                searching: false,
            }
        };
        // `None` stops a running search, as nothing to search is typed.
        let mut file_search: Option<Option<String>> = None;
        self.suggestions = if text.starts_with(['/', '$']) && !text.contains(char::is_whitespace) {
            let commands = commands_matching(&text, &thread.commands);
            (!commands.is_empty()).then(|| {
                found(
                    SuggestionKind::Commands,
                    0..text.len(),
                    text.clone(),
                    commands.into_iter().map(Suggestion::Command).collect(),
                )
            })
        } else if let Some((range, query)) = mentions::query_at(&text, cursor, '@') {
            match previous
                .as_ref()
                .filter(|previous| previous.kind == SuggestionKind::Files)
            {
                // The cursor moved within the same query: the results, or the
                // search still running for them, stay.
                Some(previous) if previous.query == query => {
                    file_search = Some(None);
                    Some(Suggestions {
                        kind: SuggestionKind::Files,
                        text: text.clone(),
                        range,
                        query,
                        items: previous.items.clone(),
                        selected: previous.selected,
                        searching: previous.searching,
                    })
                }
                // The last results stay until the new ones come, so the list
                // does not flicker while typing.
                previous => {
                    let items = previous
                        .map(|previous| previous.items.clone())
                        .unwrap_or_default();
                    file_search = Some(Some(query.clone()));
                    let mut suggestions = found(SuggestionKind::Files, range, query, items);
                    suggestions.searching = true;
                    Some(suggestions)
                }
            }
        } else if thread.harness == Harness::Omp
            && let Some((range, query)) = mentions::query_at(&text, cursor, '^')
        {
            let models = model_tags(thread.option(OptionCategory::Model), &query);
            (!models.is_empty()).then(|| found(SuggestionKind::Models, range, query, models))
        } else {
            None
        };
        match file_search {
            Some(Some(query)) => self.search_files(query, cx),
            Some(None) => {}
            None => {
                self.mention_cancel.store(true, Ordering::Relaxed);
                self._mention_search = Task::ready(());
            }
        }
        if let Some(suggestions) = &self.suggestions {
            self.suggestion_scroll
                .scroll_to_item(suggestions.selected, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Searches the folder's files off the main thread. A newer query
    /// cancels the one still running, and the search waits a moment so fast
    /// typing searches once.
    fn search_files(&mut self, query: String, cx: &mut Context<Self>) {
        self.mention_cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.mention_cancel = cancel.clone();
        self.ensure_mention_index(cx);
        let Some(index) = self.mention_index.clone() else {
            // The search runs once the index is built.
            self._mention_search = Task::ready(());
            return;
        };
        self._mention_search = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MENTION_SEARCH_DELAY).await;
            let executor = cx.background_executor().clone();
            let matches = cx
                .background_spawn({
                    let query = query.clone();
                    async move {
                        index
                            .search(&query, MAX_FILE_SUGGESTIONS, &cancel, executor)
                            .await
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(suggestions) = this.suggestions.as_mut().filter(|suggestions| {
                    suggestions.kind == SuggestionKind::Files && suggestions.query == query
                }) else {
                    return;
                };
                suggestions.items = matches
                    .into_iter()
                    .map(|found| Suggestion::File {
                        path: found.string.into(),
                        positions: found.positions,
                    })
                    .collect();
                suggestions.selected = 0;
                suggestions.searching = false;
                this.suggestion_scroll
                    .scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            })
            .ok();
        });
    }

    /// Lists the session folder's files in the background, again once the
    /// list is old enough to miss files the agent made.
    fn ensure_mention_index(&mut self, cx: &mut Context<Self>) {
        let fresh = self
            .mention_index_built
            .is_some_and(|built| built.elapsed() < MENTION_INDEX_LIFETIME);
        if fresh || self.mention_index_building {
            return;
        }
        let Some(fs) = AppState::try_global(cx).map(|app_state| app_state.fs.clone()) else {
            return;
        };
        self.mention_index_building = true;
        let root = self.thread.read(cx).directory.clone();
        self._mention_index_task = cx.spawn(async move |this, cx| {
            let index = cx
                .background_spawn(FileIndex::build(fs, root, mentions::MAX_INDEXED_FILES))
                .await;
            this.update(cx, |this, cx| {
                this.mention_index = Some(Arc::new(index));
                this.mention_index_built = Some(Instant::now());
                this.mention_index_building = false;
                if let Some(query) = this
                    .suggestions
                    .as_ref()
                    .filter(|suggestions| suggestions.kind == SuggestionKind::Files)
                    .map(|suggestions| suggestions.query.clone())
                {
                    this.search_files(query, cx);
                }
            })
            .ok();
        });
    }

    pub(crate) fn has_open_suggestions(&self, cx: &App) -> bool {
        self.suggestions.as_ref().is_some_and(|suggestions| {
            !suggestions.items.is_empty() && suggestions.text == self.composer.read(cx).text(cx)
        })
    }

    /// Moves the highlighted suggestion; false when no list is open, so the
    /// key moves the cursor instead.
    fn move_suggestion(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        if !self.has_open_suggestions(cx) {
            return false;
        }
        let Some(suggestions) = self.suggestions.as_mut() else {
            return false;
        };
        let count = suggestions.items.len() as isize;
        suggestions.selected = (suggestions.selected as isize + step).rem_euclid(count) as usize;
        self.suggestion_scroll
            .scroll_to_item(suggestions.selected, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    fn accept_selected_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selected) = self
            .suggestions
            .as_ref()
            .map(|suggestions| suggestions.selected)
        {
            self.accept_suggestion(selected, window, cx);
        }
    }

    pub(crate) fn accept_suggestion(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(suggestions) = self.suggestions.take() else {
            return;
        };
        let Some(item) = suggestions.items.get(index) else {
            self.suggestions = Some(suggestions);
            return;
        };
        let replacement = match item {
            Suggestion::Command(command) => format!("{} ", command.invocation()),
            Suggestion::File { path, .. } => mentions::mention_text(path),
            Suggestion::Model { value, .. } => format!("^{value} "),
        };
        let range = suggestions.range;
        let cursor = MultiBufferOffset(range.start + replacement.len());
        self.composer.update(cx, |editor, cx| {
            editor.edit(
                [(
                    MultiBufferOffset(range.start)..MultiBufferOffset(range.end),
                    replacement,
                )],
                cx,
            );
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([cursor..cursor])
            });
        });
        // The edit opened no new list, and the one just used stays closed.
        self.suggestions = None;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Paints the words the harness acts on, the way its terminal does.
    fn paint_keywords(&mut self, cx: &mut Context<Self>) {
        let harness = self.thread.read(cx).harness;
        if !keywords::has_keywords(harness) {
            return;
        }
        let previous_stops = std::mem::take(&mut self.highlighted_stops);
        self.highlighted_stops = paint_keywords(&self.composer, harness, previous_stops, cx);
    }

    fn toggle_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.expanded_entries.remove(&index) {
            self.expanded_entries.insert(index);
        }
        cx.notify();
    }

    fn render_timeline_row(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.clone();
        let thread = thread.read(cx);
        let row = match thread.entries.get(index) {
            Some(entry) => self.render_entry(index, entry, window, cx),
            None => v_flex()
                .pb_6()
                .children(self.render_start_state(cx))
                .children(self.render_changes_summary(cx))
                .into_any_element(),
        };
        div()
            .w_full()
            .debug_selector(|| format!("timeline-row-{index}"))
            .child(
                v_flex()
                    .mx_auto()
                    .w_full()
                    .max_w(px(TIMELINE_WIDTH))
                    .px_6()
                    .map(|this| if index == 0 { this.pt_2() } else { this.pt_1() })
                    .child(row),
            )
            .into_any_element()
    }

    fn render_entry(
        &self,
        index: usize,
        entry: &ThreadEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let expanded = self.expanded_entries.contains(&index);
        match entry {
            ThreadEntry::User { text } => {
                let letters = keywords::keyword_letters(self.thread.read(cx).harness, text);
                div()
                    .w_full()
                    .mt_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(colors.border_variant.opacity(0.7))
                    .bg(colors.element_background.opacity(0.6))
                    .map(|this| {
                        if letters.is_empty() {
                            this.child(Label::new(text.clone()))
                        } else {
                            this.text_color(colors.text).child(
                                StyledText::new(text.clone())
                                    .with_highlights(keyword_highlights(letters)),
                            )
                        }
                    })
                    .into_any_element()
            }
            ThreadEntry::Assistant { text, .. }
                if self.thread.read(cx).harness == Harness::Omp
                    && crate::thread::omp::is_command_report(
                        &self.thread.read(cx).entries,
                        index,
                    ) =>
            {
                div()
                    .w_full()
                    .py_1()
                    .child(render_output(text, cx))
                    .into_any_element()
            }
            ThreadEntry::Assistant { markdown, .. } => div()
                .w_full()
                .py_1()
                .child(MarkdownElement::new(
                    markdown.clone(),
                    MarkdownStyle::themed(MarkdownFont::Preview, window, cx),
                ))
                .into_any_element(),
            ThreadEntry::Thought {
                text,
                started,
                duration,
            } => {
                let label: SharedString = match duration {
                    Some(duration) => format!("Thought {}", format_duration(*duration)).into(),
                    None => format!("Thinking {}", format_duration(started.elapsed())).into(),
                };
                let body = expanded.then(|| {
                    div().pl_6().pb_1().child(
                        Label::new(text.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                });
                v_flex()
                    .w_full()
                    .child(activity_line(
                        ("thought", index),
                        IconName::ToolThink,
                        label,
                        None,
                        duration.is_none(),
                        Some(expanded),
                        cx.listener(move |this, _, _, cx| this.toggle_entry(index, cx)),
                    ))
                    .children(body)
                    .into_any_element()
            }
            ThreadEntry::Tool(tool) => self.render_tool(index, tool, expanded, cx),
            ThreadEntry::Subagent(session_id) => self.render_child_session(index, session_id, cx),
            ThreadEntry::TurnEnd(stats) => h_flex()
                .py_1()
                .gap_1()
                .child(
                    Icon::new(IconName::Clock)
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(turn_summary(stats))
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                )
                .into_any_element(),
            ThreadEntry::Notice { text, is_error } => h_flex()
                .gap_2()
                .py_1()
                .child(
                    Icon::new(if *is_error {
                        IconName::XCircle
                    } else {
                        IconName::Info
                    })
                    .size(IconSize::Small)
                    .color(if *is_error {
                        Color::Error
                    } else {
                        Color::Muted
                    }),
                )
                .child(
                    Label::new(text.clone())
                        .size(LabelSize::Small)
                        .color(if *is_error {
                            Color::Error
                        } else {
                            Color::Muted
                        }),
                )
                .into_any_element(),
        }
    }

    fn render_tool(
        &self,
        index: usize,
        tool: &ToolEntry,
        expanded: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let running = matches!(
            tool.status,
            ToolCallStatus::Pending | ToolCallStatus::InProgress
        );
        let failed = tool.status == ToolCallStatus::Failed;
        let (added, removed) = total_counts(&tool.diffs);
        let omp_view = (self.thread.read(cx).harness == Harness::Omp)
            .then(|| crate::thread::omp::tool_view(tool))
            .flatten();
        let omp_body = omp_view
            .as_ref()
            .and_then(|view| omp_tools::render_body(&view.body, cx));
        let counts = (!tool.diffs.is_empty())
            .then(|| line_counts(added, removed))
            .or_else(|| {
                let summary = omp_view.as_ref()?.summary.clone()?;
                Some(
                    Label::new(summary)
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .into_any_element(),
                )
            });
        let expandable = !tool.diffs.is_empty() || tool.output.is_some() || omp_body.is_some();
        let mut line = activity_line(
            ("tool", index),
            if failed {
                IconName::XCircle
            } else {
                tool_icon(tool.kind)
            },
            omp_view
                .as_ref()
                .map(|view| view.label.clone())
                .unwrap_or_else(|| tool_label(tool)),
            counts,
            running,
            expandable.then_some(expanded),
            cx.listener(move |this, _, _, cx| this.toggle_entry(index, cx)),
        );
        if failed {
            line = line.text_color(cx.theme().status().error);
        }
        let subagents = tool.subagents();
        let details = (expanded && expandable && subagents.is_empty()).then(|| match omp_body {
            Some(body) => v_flex().pl_6().pb_2().child(body),
            None => v_flex()
                .pl_6()
                .pb_2()
                .gap_2()
                .children(tool.diffs.iter().map(|diff| render_diff(&diff.lines, cx)))
                .children(tool.output.clone().map(|output| render_output(&output, cx))),
        });
        let subagent_cards = (!subagents.is_empty()).then(|| {
            v_flex().pl_6().pb_2().gap_1().children(
                subagents
                    .into_iter()
                    .map(|subagent| self.render_subagent(index, subagent, cx)),
            )
        });
        v_flex()
            .w_full()
            .child(line)
            .children(details)
            .children(subagent_cards)
            .into_any_element()
    }

    fn render_subagent(&self, index: usize, subagent: Subagent, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let key = (index, subagent.id.clone());
        let expanded = self.expanded_subagents.contains(&key);
        let running = matches!(
            subagent.status,
            SubagentStatus::Running | SubagentStatus::Pending
        );
        let (icon, icon_color) = match subagent.status {
            SubagentStatus::Pending => (IconName::Circle, Color::Muted),
            SubagentStatus::Running => (IconName::ArrowCircle, Color::Accent),
            SubagentStatus::Completed => (IconName::Check, Color::Success),
            SubagentStatus::Failed => (IconName::XCircle, Color::Error),
            SubagentStatus::Aborted => (IconName::Dash, Color::Muted),
        };
        let element_id = SharedString::from(format!("subagent-{index}-{}", subagent.id));
        let icon = Icon::new(icon).size(IconSize::XSmall).color(icon_color);
        let icon = if running {
            div()
                .child(icon)
                .with_animation(
                    element_id.clone(),
                    Animation::new(Duration::from_millis(1200))
                        .repeat()
                        .with_max_fps(30.)
                        .with_easing(pulsating_between(0.35, 1.)),
                    |icon, delta| icon.opacity(delta),
                )
                .into_any_element()
        } else {
            icon.into_any_element()
        };
        let stats = subagent_stats(&subagent);
        // The model id without its provider, as omp's badge shows it.
        let model_badge = subagent.model.as_ref().map(|model| {
            SharedString::from(
                model
                    .rsplit_once('/')
                    .map(|(_, id)| id)
                    .unwrap_or(model)
                    .to_string(),
            )
        });
        let headline = subagent
            .activity
            .clone()
            .filter(|_| running)
            .unwrap_or_else(|| subagent.task.clone());
        let body = expanded.then(|| {
            v_flex()
                .pl_5()
                .pt_1()
                .gap_1()
                .when(running || headline != subagent.task, |this| {
                    this.child(
                        Label::new(subagent.task.clone())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                })
                .when_some(subagent_model_line(&subagent), |this, model| {
                    this.child(Label::new(model).size(LabelSize::XSmall).color(
                        if subagent.model_is_fallback {
                            Color::Warning
                        } else {
                            Color::Placeholder
                        },
                    ))
                })
                .children(subagent.recent_tools.iter().map(|tool| {
                    h_flex()
                        .gap_1()
                        .child(
                            Icon::new(IconName::ToolHammer)
                                .size(IconSize::XSmall)
                                .color(Color::Placeholder),
                        )
                        .child(
                            Label::new(tool.clone())
                                .size(LabelSize::XSmall)
                                .color(Color::Muted)
                                .truncate(),
                        )
                }))
                .children(
                    subagent
                        .output
                        .as_deref()
                        .map(|output| render_output(output, cx)),
                )
        });
        v_flex()
            .w_full()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(colors.border_variant.opacity(0.5))
            .bg(colors.element_background.opacity(0.35))
            .child(
                h_flex()
                    .id(element_id)
                    .w_full()
                    .gap_2()
                    .cursor_pointer()
                    .child(icon)
                    .child(Label::new(subagent.agent.clone()).size(LabelSize::Small))
                    .when_some(model_badge, |this, badge| {
                        this.child(Label::new(badge).size(LabelSize::XSmall).color(
                            if subagent.model_is_fallback {
                                Color::Warning
                            } else {
                                Color::Accent
                            },
                        ))
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(headline)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    )
                    .child(
                        Label::new(stats)
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                    )
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_subagents.remove(&key) {
                            this.expanded_subagents.insert(key.clone());
                        }
                        cx.notify();
                    })),
            )
            .children(body)
            .into_any_element()
    }

    fn render_permissions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if thread.permissions.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let cards = thread
            .permissions
            .iter()
            .enumerate()
            .map(|(index, permission)| {
                let buttons =
                    permission
                        .options
                        .iter()
                        .enumerate()
                        .map(|(option_index, option)| {
                            let request_id = permission.request_id.clone();
                            let option_id = option.option_id.clone();
                            let scope = self.kiro_consent_scope;
                            let allows = matches!(
                                option.kind,
                                PermissionOptionKind::AllowOnce | PermissionOptionKind::AllowAlways
                            );
                            Button::new(
                                permission_option_id(index, option_index),
                                option.name.clone(),
                            )
                            .style(if allows {
                                ButtonStyle::Filled
                            } else {
                                ButtonStyle::Subtle
                            })
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let request_id = request_id.clone();
                                    let option_id = option_id.clone();
                                    this.thread.update(cx, |thread, cx| {
                                        thread.answer_permission_in_scope(
                                            &request_id,
                                            option_id,
                                            scope,
                                            cx,
                                        )
                                    });
                                },
                            ))
                        });
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().status().warning_border)
                    .bg(colors.element_background.opacity(0.7))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Warning)
                                    .size(IconSize::Small)
                                    .color(Color::Warning),
                            )
                            .child(Label::new(permission.title.clone())),
                    )
                    .children(self.render_permission_details(permission, cx))
                    .children(self.render_kiro_consent(index, permission, cx))
                    .child(h_flex().gap_1().flex_wrap().children(buttons))
            });
        Some(v_flex().gap_2().children(cards).into_any_element())
    }

    /// Keeps one card per form the agent waits on, so what the user has
    /// typed into one survives the others coming and going.
    fn sync_elicitation_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let elicitations = self.thread.read(cx).elicitations.clone();
        self.elicitation_cards.retain(|card| {
            let request_id = card.read(cx).request_id();
            elicitations
                .iter()
                .any(|elicitation| &elicitation.request_id == request_id)
        });
        for elicitation in elicitations {
            let shown = self
                .elicitation_cards
                .iter()
                .any(|card| card.read(cx).request_id() == &elicitation.request_id);
            if !shown {
                let thread = self.thread.downgrade();
                self.elicitation_cards.push(cx.new(|cx| {
                    elicitation_card::ElicitationCard::new(thread, elicitation, window, cx)
                }));
            }
        }
    }

    fn render_plan(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        // omp keeps its todo list across turns and clears it once every item
        // is done, so an unfinished list stays in view between turns.
        let unfinished = thread
            .plan
            .iter()
            .any(|item| item.status != PlanEntryStatus::Completed);
        if thread.plan.is_empty() || !(unfinished || thread.status.is_running()) {
            return None;
        }
        let colors = cx.theme().colors();
        let done = thread
            .plan
            .iter()
            .filter(|item| item.status == PlanEntryStatus::Completed)
            .count();
        Some(
            v_flex()
                .gap_1()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant.opacity(0.7))
                .bg(colors.element_background.opacity(0.5))
                .child(
                    Label::new(format!("Todos · {done} of {}", thread.plan.len()))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .children(thread.plan.iter().map(|item| {
                    let (icon, color) = match item.status {
                        PlanEntryStatus::Completed => (IconName::Check, Color::Success),
                        PlanEntryStatus::InProgress => (IconName::ArrowRight, Color::Accent),
                        _ => (IconName::Circle, Color::Muted),
                    };
                    h_flex()
                        .gap_2()
                        .child(Icon::new(icon).size(IconSize::XSmall).color(color))
                        .child(
                            Label::new(item.content.clone())
                                .size(LabelSize::Small)
                                .color(if item.status == PlanEntryStatus::Completed {
                                    Color::Muted
                                } else {
                                    Color::Default
                                }),
                        )
                }))
                .into_any_element(),
        )
    }

    fn render_changes_summary(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        if thread.status.is_running() {
            return None;
        }
        let changed = thread.changed_diffs();
        if changed.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let (added, removed) = total_counts(changed);
        Some(
            h_flex()
                .id("changes-summary")
                .mt_2()
                .px_3()
                .py_2()
                .gap_2()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant.opacity(0.7))
                .bg(colors.element_background.opacity(0.5))
                .cursor_pointer()
                .hover(|style| style.bg(colors.element_hover.opacity(0.7)))
                .child(
                    Icon::new(IconName::FileDiff)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(Label::new(files_changed_label(changed.len())))
                .child(line_counts(added, removed))
                .child(div().flex_1())
                .child(Label::new("Review").color(Color::Accent))
                .on_click(cx.listener(|this, _, window, cx| this.show_panel(window, cx)))
                .into_any_element(),
        )
    }

    /// The list of what the composer can complete, above it: commands with
    /// their arguments, files, or models.
    fn render_suggestions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let suggestions = self.suggestions.as_ref()?;
        if suggestions.items.is_empty() {
            return suggestions.searching.then(|| {
                div()
                    .id("composer-suggestions")
                    .popup_surface(cx)
                    .px_3()
                    .py_2()
                    .child(
                        Label::new("Searching files…")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element()
            });
        }
        let items = suggestions.items.clone();
        let selected = suggestions.selected;
        let count = items.len();
        let list = uniform_list(
            "composer-suggestion-list",
            count,
            cx.processor(move |_, range: Range<usize>, _, cx| {
                range
                    .filter_map(|index| {
                        let item = items.get(index)?;
                        Some(render_suggestion(index, item, index == selected, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.suggestion_scroll)
        .h(px(
            SUGGESTION_ROW_HEIGHT * count.min(MAX_VISIBLE_SUGGESTIONS) as f32
        ));
        Some(
            div()
                .id("composer-suggestions")
                .popup_surface(cx)
                .p_1()
                .child(list)
                .into_any_element(),
        )
    }

    fn render_options(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let is_kiro = thread.harness == Harness::KiroCli;
        let mut options = thread.options.clone();
        options.sort_by_key(|option| match option.category {
            OptionCategory::Model => 0,
            OptionCategory::Mode => 1,
            OptionCategory::Thinking => 2,
            OptionCategory::Other => 3,
        });
        options
            .into_iter()
            .filter(|option| option.choices.len() > 1)
            .filter(|option| !is_kiro || !kiro::is_session_setting(&option.id))
            .map(|option| {
                if option.category == OptionCategory::Model {
                    return self.render_model_picker(option);
                }
                let weak_thread = self.thread.downgrade();
                let option_id = option.id.clone();
                let current = option.current.clone();
                let choices = option.choices.clone();
                let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
                    let mut group = None;
                    for choice in choices {
                        if choice.group.is_some() && choice.group != group {
                            if group.is_some() {
                                menu = menu.separator();
                            }
                            group = choice.group.clone();
                            if let Some(group) = &group {
                                menu = menu.header(group.clone());
                            }
                        }
                        let weak_thread = weak_thread.clone();
                        let option_id = option_id.clone();
                        let value = choice.value.clone();
                        menu = menu.toggleable_entry(
                            choice.name.clone(),
                            choice.value == current,
                            ui::IconPosition::Start,
                            None,
                            move |_, cx| {
                                weak_thread
                                    .update(cx, |thread, cx| {
                                        thread.set_option(&option_id, value.clone(), cx)
                                    })
                                    .ok();
                            },
                        );
                    }
                    menu
                });
                DropdownMenu::new(
                    SharedString::from(format!("thread-option-{}", option.id)),
                    option.current_name(),
                    menu,
                )
                .style(DropdownStyle::Ghost)
                .trigger_size(ButtonSize::Compact)
                .trigger_tooltip(Tooltip::text(option.name))
                .into_any_element()
            })
            .collect()
    }

    /// Models go in a searchable list grouped by provider: omp offers
    /// hundreds.
    fn render_model_picker(&self, option: ThreadOption) -> AnyElement {
        let weak_thread = self.thread.downgrade();
        let label = option.current_name();
        let tooltip: SharedString = match option
            .choices
            .iter()
            .find(|choice| choice.value == option.current)
            .and_then(|choice| choice.group.clone())
        {
            Some(provider) => format!("{} · {provider}", option.name).into(),
            None => option.name.clone(),
        };
        div()
            .min_w_0()
            .debug_selector(|| "thread-model-picker".into())
            .child(
                PopoverMenu::new(SharedString::from(format!("thread-option-{}", option.id)))
                    .menu(move |window, cx| {
                        let delegate = ModelPickerDelegate::new(weak_thread.clone(), &option);
                        Some(cx.new(|cx| {
                            Picker::list(delegate, window, cx)
                                .popover()
                                .initial_width(rems(26.))
                                .max_height(rems(28.))
                        }))
                    })
                    .trigger_with_tooltip(
                        Button::new("model-picker-trigger", label)
                            .style(ButtonStyle::Transparent)
                            .size(ButtonSize::Compact)
                            .truncate(true)
                            .end_icon(
                                Icon::new(IconName::ChevronDown)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            ),
                        Tooltip::text(tooltip),
                    )
                    .anchor(gpui::Anchor::BottomLeft),
            )
            .into_any_element()
    }

    fn render_composer(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let options = self.render_options(window, cx);
        let kiro_button = self.render_kiro_button(cx);
        let omp_button = self.render_omp_button(cx);
        let colors = cx.theme().colors();
        let thread = self.thread.read(cx);
        let running = thread.status.is_running();
        let can_send = self.can_send(cx);
        let action_button = if running {
            IconButton::new("stop-turn", IconName::Stop)
                .style(ButtonStyle::Filled)
                .icon_color(Color::Error)
                .tooltip(Tooltip::for_action_title("Stop", &StopTurn))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_turn(cx)))
        } else {
            IconButton::new("send-message", IconName::ArrowUp)
                .style(ButtonStyle::Filled)
                .disabled(!can_send)
                .tooltip(Tooltip::for_action_title("Send", &SendMessage))
                .on_click(cx.listener(|this, _, window, cx| this.send_composer_text(window, cx)))
        };
        v_flex()
            .key_context("AgentComposer")
            .on_action(cx.listener(Self::send_message))
            .on_action(cx.listener(Self::cycle_mode))
            // Before the editor moves its cursor: the keys walk an open list.
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.move_suggestion(-1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.move_suggestion(1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
                if this.paste_images(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &editor::actions::Tab, window, cx| {
                if this.has_open_suggestions(cx) {
                    this.accept_selected_suggestion(window, cx);
                    cx.stop_propagation();
                }
            }))
            .w_full()
            .gap_1()
            .p_2()
            .rounded_xl()
            .border_1()
            .border_color(colors.border_variant.opacity(0.6))
            .bg(colors.editor_background.opacity(0.55))
            .shadow_md()
            .child(div().px_1().child(composer_editor(&self.composer, cx)))
            .child(
                h_flex()
                    .gap_1()
                    .children(self.render_history_button(cx))
                    .children(kiro_button)
                    .children(omp_button)
                    .child(h_flex().flex_1().min_w_0().gap_0p5().children(options))
                    .child(action_button),
            )
            .into_any_element()
    }

    /// The subscription numbers for the model the session runs: omp's own
    /// report for the model's provider, or the harness's sign-in otherwise.
    fn quota(&self, cx: &App) -> Option<UsageReport> {
        let thread = self.thread.read(cx);
        if thread.harness == Harness::Omp {
            let (provider, model_id) = thread.model_route()?;
            return usage::omp_quota(
                thread.quota_reports.as_ref()?,
                provider,
                model_id,
                Utc::now(),
            );
        }
        match self.usage.read(cx).state(thread.harness) {
            UsageState::Ready(report) => Some(report.clone()),
            _ => None,
        }
    }

    /// Reads like omp's status line: what runs and what is left of the
    /// subscription on the left, what the session holds and spent on the right.
    fn render_footer(&self, cx: &App) -> AnyElement {
        let thread = self.thread.read(cx);
        let status: SharedString = match &thread.status {
            ThreadStatus::Starting => format!("Starting {}…", thread.harness.name()).into(),
            ThreadStatus::Idle => "Ready".into(),
            ThreadStatus::Working { since } => {
                format!("Working {}", format_duration(since.elapsed())).into()
            }
            ThreadStatus::NeedsApproval => "Waiting for approval".into(),
            ThreadStatus::Failed(_) => "Failed".into(),
            ThreadStatus::Closed(_) => "Stopped".into(),
        };
        let now = Utc::now();
        let mut left: Vec<AnyElement> = vec![
            h_flex()
                .gap_1()
                .child(
                    Icon::new(thread.harness.icon())
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(thread.harness.name())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
                .into_any_element(),
        ];
        for category in [OptionCategory::Model, OptionCategory::Thinking] {
            if let Some(option) = thread.option(category) {
                left.push(footer_label(option.current_name(), Color::Default));
            }
        }
        if let Some(quota) = self.quota(cx) {
            if let Some(plan) = quota.plan.clone() {
                left.push(footer_label(plan, Color::Accent));
            }
            for window in &quota.windows {
                left.push(footer_label(
                    usage::quota_text(window, now).into(),
                    quota_color(window.used_percent),
                ));
            }
            if let Some(credits) = quota.credits {
                left.push(footer_label(credits, Color::Muted));
            }
        }
        if thread.harness == Harness::Omp
            && let Some((provider, _)) = thread.model_route()
        {
            left.push(footer_label(provider.to_string().into(), Color::Muted));
        }

        let branch_label: SharedString = self.branch.clone().unwrap_or_else(|| "Local".into());
        let mut right: Vec<AnyElement> = vec![
            h_flex()
                .gap_1()
                .child(
                    Icon::new(IconName::GitBranch)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(branch_label)
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
                .into_any_element(),
        ];
        if self.is_linked_worktree {
            right.push(footer_label("Worktree".into(), Color::Muted));
        }
        if let Some(context) = thread.context.clone() {
            right.push(
                div()
                    .id("context-usage")
                    .child(
                        Label::new(format!(
                            "{}/{}",
                            format_tokens(context.used),
                            format_tokens(context.size)
                        ))
                        .size(LabelSize::XSmall)
                        .color(if context.percent() >= 85 {
                            Color::Warning
                        } else {
                            Color::Muted
                        }),
                    )
                    .tooltip(Tooltip::text(format!(
                        "Context: {} of {} tokens ({}%)",
                        context.used,
                        context.size,
                        context.percent()
                    )))
                    .into_any_element(),
            );
        }
        if thread.context.is_none()
            && let Some(percent) = thread.context_percent
        {
            right.push(
                div()
                    .id("context-usage")
                    .child(
                        Label::new(format!("{percent:.0}% ctx"))
                            .size(LabelSize::XSmall)
                            .color(if percent >= 85. {
                                Color::Warning
                            } else {
                                Color::Muted
                            }),
                    )
                    .tooltip(Tooltip::text(format!("Context: {percent:.1}% used")))
                    .into_any_element(),
            );
        }
        if let Some(rate) = thread
            .last_turn
            .as_ref()
            .and_then(TurnStats::tokens_per_second)
        {
            right.push(footer_label(
                format!("{rate:.1} tok/s").into(),
                Color::Muted,
            ));
        }
        if let Some(cost) = &thread.cost {
            right.push(footer_label(
                if cost.currency.eq_ignore_ascii_case("USD") {
                    format_cost(cost.amount).into()
                } else {
                    format!("{:.2} {}", cost.amount, cost.currency).into()
                },
                Color::Muted,
            ));
        }
        if let Some(credits) = thread.credits {
            right.push(footer_label(format_credits(credits).into(), Color::Muted));
        }
        right.push(footer_label(status, Color::Muted));

        h_flex()
            .id("session-footer")
            .w_full()
            .px_2()
            .gap_3()
            .justify_between()
            .flex_wrap()
            .child(dotted_row(left))
            .child(dotted_row(right))
            .into_any_element()
    }

    fn render_start_state(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let (icon, color, text): (IconName, Color, SharedString) = match &thread.status {
            ThreadStatus::Starting if thread.entries.is_empty() => (
                IconName::LoadCircle,
                Color::Muted,
                format!("Starting {}…", thread.harness.name()).into(),
            ),
            ThreadStatus::Failed(reason) => (IconName::XCircle, Color::Error, reason.clone()),
            ThreadStatus::Closed(reason) => (IconName::Info, Color::Muted, reason.clone()),
            _ => return None,
        };
        Some(
            h_flex()
                .items_start()
                .gap_2()
                .py_2()
                .child(Icon::new(icon).size(IconSize::Small).color(color))
                .child(Label::new(text).size(LabelSize::Small).color(color))
                .into_any_element(),
        )
    }

    fn inspector(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Inspector>> {
        if let Some(inspector) = &self.inspector {
            return Some(inspector.clone());
        }
        let app_state = AppState::try_global(cx)?;
        let directory = self.thread.read(cx).directory.clone();
        let thread = self.thread.clone();
        let inspector = cx.new(|cx| {
            Inspector::new(
                directory,
                thread,
                app_state.fs.clone(),
                Some(app_state.languages.clone()),
                window,
                cx,
            )
        });
        self._inspector_events = Some(cx.subscribe(
            &inspector,
            move |_, _, event: &InspectorEvent, cx| match event {
                InspectorEvent::OpenInFlint(path) => {
                    workspace::open_paths(
                        std::slice::from_ref(path),
                        app_state.clone(),
                        workspace::OpenOptions::default(),
                        cx,
                    )
                    .detach_and_log_err(cx);
                }
            },
        ));
        self.inspector = Some(inspector.clone());
        Some(inspector)
    }

    /// Shows the side panel with the changes, or the file tree when nothing
    /// changed yet.
    pub fn show_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            inspector.update(cx, |inspector, cx| inspector.show_changes(cx));
        }
        self.review_open = true;
        cx.notify();
    }

    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inspector(window, cx).is_some() {
            self.review_open = true;
            cx.notify();
        }
    }

    pub fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            inspector.read(cx).open_terminal(cx);
        }
    }
}

impl Focusable for ThreadView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let permissions = self.render_permissions(cx);
        let sign_in = self.render_sign_in(cx);
        self.sync_elicitation_cards(window, cx);
        let elicitations = self.elicitation_cards.clone();
        let plan = self.render_plan(cx);
        let suggestions = self.render_suggestions(cx);
        let kiro_panel = self.render_kiro_panel(cx);
        let kiro_status = self.render_kiro_status(cx);
        let omp_panel = self.render_omp_panel(cx);
        let omp_status = self.render_omp_status(cx);
        let composer = self.render_composer(window, cx);
        let footer = self.render_footer(cx);
        let review = self.inspector.clone().filter(|_| self.review_open);

        h_flex()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::toggle_review))
            .size_full()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div().id("thread-timeline").flex_1().min_h_0().child(
                            list(
                                self.timeline.clone(),
                                cx.processor(|this, index, window, cx| {
                                    this.render_timeline_row(index, window, cx)
                                }),
                            )
                            .size_full(),
                        ),
                    )
                    .child(
                        v_flex()
                            .flex_none()
                            .mx_auto()
                            .w_full()
                            .max_w(px(TIMELINE_WIDTH))
                            .px_6()
                            .pb_3()
                            .gap_2()
                            .children(sign_in)
                            .children(permissions)
                            .children(elicitations)
                            .children(plan)
                            .children(kiro_status)
                            .children(kiro_panel)
                            .children(omp_status)
                            .children(omp_panel)
                            .children(suggestions)
                            .child(composer)
                            .child(footer),
                    ),
            )
            .children(review)
    }
}

fn activity_line(
    id: impl Into<ElementId>,
    icon: IconName,
    label: SharedString,
    trailing: Option<AnyElement>,
    running: bool,
    expanded: Option<bool>,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let id = id.into();
    let icon = Icon::new(icon).size(IconSize::Small).color(Color::Muted);
    // A repeating animation redraws the window every frame, so it only runs
    // while the step is in progress.
    let icon = if running {
        div()
            .child(icon)
            .with_animation(
                id.clone(),
                Animation::new(Duration::from_millis(1200))
                    .repeat()
                    .with_max_fps(30.)
                    .with_easing(pulsating_between(0.35, 1.)),
                |icon, delta| icon.opacity(delta),
            )
            .into_any_element()
    } else {
        icon.into_any_element()
    };
    h_flex()
        .id(id)
        .w_full()
        .py_0p5()
        .gap_2()
        .rounded_md()
        .when(expanded.is_some(), |this| {
            this.cursor_pointer().on_click(on_click)
        })
        .child(icon)
        .child(
            Label::new(label)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .truncate(),
        )
        .children(trailing)
        .children(expanded.map(|expanded| {
            Icon::new(if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(IconSize::XSmall)
            .color(Color::Placeholder)
        }))
}

fn composer_editor(editor: &Entity<Editor>, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    let settings = theme_settings::ThemeSettings::get_global(cx);
    let text_style = TextStyle {
        color: colors.text,
        font_family: settings.ui_font.family.clone(),
        font_features: settings.ui_font.features.clone(),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_size: rems(0.9375).into(),
        font_weight: settings.ui_font.weight,
        line_height: relative(1.45),
        ..Default::default()
    };
    EditorElement::new(
        editor,
        EditorStyle {
            background: gpui::transparent_black(),
            local_player: cx.theme().players().local(),
            text: text_style,
            ..Default::default()
        },
    )
}

pub(crate) fn render_diff(lines: &[DiffLine], cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let font = theme_settings::ThemeSettings::get_global(cx)
        .buffer_font
        .family
        .clone();
    let hidden = lines.len().saturating_sub(MAX_SHOWN_LINES);
    v_flex()
        .w_full()
        .overflow_hidden()
        .rounded_b_md()
        .font_family(font)
        .text_xs()
        .children(lines.iter().take(MAX_SHOWN_LINES).map(|line| {
            let (prefix, text, background, color) = match line {
                DiffLine::Hunk(text) => ("", text, None, colors.text_muted),
                DiffLine::Context(text) => (" ", text, None, colors.text),
                DiffLine::Added(text) => (
                    "+",
                    text,
                    Some(status.created_background.opacity(0.6)),
                    colors.text,
                ),
                DiffLine::Removed(text) => (
                    "−",
                    text,
                    Some(status.deleted_background.opacity(0.6)),
                    colors.text,
                ),
            };
            div()
                .w_full()
                .px_2()
                .text_color(color)
                .when_some(background, |this, background| this.bg(background))
                .whitespace_nowrap()
                .child(format!("{prefix} {text}"))
        }))
        .when(hidden > 0, |this| {
            this.child(
                div()
                    .px_2()
                    .py_0p5()
                    .text_color(colors.text_muted)
                    .child(format!("… {hidden} more lines")),
            )
        })
        .into_any_element()
}

fn render_output(output: &str, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let font = theme_settings::ThemeSettings::get_global(cx)
        .buffer_font
        .family
        .clone();
    let lines = output.lines().collect::<Vec<_>>();
    // The end of a command's output usually says how it went.
    let skipped = lines.len().saturating_sub(MAX_SHOWN_LINES);
    let shown = lines.get(skipped..).unwrap_or_default().join("\n");
    v_flex()
        .w_full()
        .max_h(px(320.))
        .p_2()
        .rounded_md()
        .bg(colors.editor_background.opacity(0.7))
        .font_family(font)
        .text_xs()
        .text_color(colors.text_muted)
        .when(skipped > 0, |this| {
            this.child(format!("… {skipped} earlier lines"))
        })
        .child(shown)
        .into_any_element()
}

fn footer_label(text: SharedString, color: Color) -> AnyElement {
    Label::new(text)
        .size(LabelSize::XSmall)
        .color(color)
        .into_any_element()
}

/// omp's colours for a subscription window: calm, then a warning past half,
/// then an error close to the limit.
fn quota_color(used_percent: f32) -> Color {
    if used_percent >= 80. {
        Color::Error
    } else if used_percent >= 50. {
        Color::Warning
    } else {
        Color::Muted
    }
}

fn dotted_row(items: Vec<AnyElement>) -> impl IntoElement {
    let count = items.len();
    h_flex()
        .gap_1()
        .flex_wrap()
        .children(
            items
                .into_iter()
                .enumerate()
                .flat_map(move |(index, item)| {
                    let separator = (index + 1 < count).then(|| {
                        Label::new("·")
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder)
                            .into_any_element()
                    });
                    std::iter::once(item).chain(separator)
                }),
        )
}

pub(crate) fn line_counts(added: usize, removed: usize) -> AnyElement {
    h_flex()
        .gap_1()
        .child(
            Label::new(format!("+{added}"))
                .size(LabelSize::Small)
                .color(Color::Created),
        )
        .child(
            Label::new(format!("−{removed}"))
                .size(LabelSize::Small)
                .color(Color::Deleted),
        )
        .into_any_element()
}

pub(crate) fn total_counts(diffs: &[ComputedDiff]) -> (usize, usize) {
    diffs.iter().fold((0, 0), |(added, removed), diff| {
        (added + diff.added, removed + diff.removed)
    })
}

pub(crate) fn files_changed_label(count: usize) -> String {
    if count == 1 {
        "1 File Changed".to_string()
    } else {
        format!("{count} Files Changed")
    }
}

pub(crate) fn relative_path(path: &Path, directory: &Path) -> String {
    path.strip_prefix(directory)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn tool_icon(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Read => IconName::Eye,
        ToolKind::Edit | ToolKind::Move => IconName::ToolPencil,
        ToolKind::Delete => IconName::ToolDeleteFile,
        ToolKind::Search => IconName::ToolSearch,
        ToolKind::Execute => IconName::ToolTerminal,
        ToolKind::Think => IconName::ToolThink,
        ToolKind::Fetch => IconName::ToolWeb,
        _ => IconName::ToolHammer,
    }
}

/// Reads like Grok Build's activity lines: a past-tense verb once the step is
/// done, and the agent's own title otherwise.
pub(crate) fn tool_label(tool: &ToolEntry) -> SharedString {
    let done = tool.status == ToolCallStatus::Completed;
    let files = tool
        .paths
        .iter()
        .chain(tool.diffs.iter().map(|diff| &diff.file.path))
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .fold(Vec::<String>::new(), |mut names, name| {
            if !names.contains(&name) {
                names.push(name);
            }
            names
        });
    let verb = match tool.kind {
        ToolKind::Read => Some("Read"),
        ToolKind::Edit => Some("Edited"),
        ToolKind::Delete => Some("Deleted"),
        ToolKind::Move => Some("Moved"),
        _ => None,
    };
    match verb {
        Some(verb) if done && !files.is_empty() => format!("{verb} {}", files.join(", ")).into(),
        _ if done && tool.kind == ToolKind::Execute => format!("Ran {}", tool.title).into(),
        _ => tool.title.clone(),
    }
}

/// Token counts the way omp prints them: `70`, `3.1K`, `18K`, `1.2M`.
pub(crate) fn format_tokens(tokens: u64) -> String {
    let scaled = |value: f64, suffix: &str| {
        if value < 10. {
            let text = format!("{value:.1}");
            format!("{}{suffix}", text.strip_suffix(".0").unwrap_or(&text))
        } else {
            format!("{value:.0}{suffix}")
        }
    };
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..1_000_000 => scaled(tokens as f64 / 1_000., "K"),
        _ => scaled(tokens as f64 / 1_000_000., "M"),
    }
}

pub(crate) fn format_cost(amount: f64) -> String {
    if amount < 0.01 {
        format!("${amount:.3}")
    } else {
        format!("${amount:.2}")
    }
}

/// One turn, like omp's line under it: `18.8s · ↓18K ↑70 · 18K cached ·
/// 21.4 tok/s · $0.21`.
/// What a subagent spent: `12 tools · 18K tok · 41% ctx · $0.03 · 45s`.
pub(crate) fn subagent_stats(subagent: &Subagent) -> String {
    let mut parts = Vec::new();
    if subagent.tool_count > 0 {
        parts.push(match subagent.tool_count {
            1 => "1 tool".to_string(),
            count => format!("{count} tools"),
        });
    }
    if subagent.tokens > 0 {
        parts.push(format!("{} tok", format_tokens(subagent.tokens)));
    }
    if let Some(context) = &subagent.context {
        parts.push(format!("{}% ctx", context.percent()));
    }
    if let Some(cost) = subagent.cost.filter(|cost| *cost > 0.) {
        parts.push(format_cost(cost));
    }
    if let Some(duration) = subagent.duration {
        parts.push(format_duration(duration));
    }
    parts.join(" · ")
}

pub(crate) fn turn_summary(stats: &TurnStats) -> String {
    let mut parts = vec![format!("{:.1}s", stats.duration.as_secs_f64())];
    if let (Some(input), Some(output)) = (stats.input_tokens, stats.output_tokens) {
        parts.push(format!(
            "↓{} ↑{}",
            format_tokens(input),
            format_tokens(output)
        ));
    }
    if let Some(cached) = stats.cached_read_tokens.filter(|tokens| *tokens > 0) {
        parts.push(format!("{} cached", format_tokens(cached)));
    }
    if let Some(rate) = stats.tokens_per_second() {
        parts.push(format!("{rate:.1} tok/s"));
    }
    if let Some(cost) = stats.cost {
        parts.push(format!("{} this turn", format_cost(cost)));
    }
    if let Some(credits) = stats.credits {
        parts.push(format!("{} this turn", format_credits(credits)));
    }
    parts.join(" · ")
}

pub(crate) fn format_credits(credits: f64) -> String {
    if (credits - 1.).abs() < 0.005 {
        "1 credit".to_string()
    } else {
        format!("{credits:.2} credits")
    }
}

/// The model a subagent ran on, its thinking level and why it was chosen,
/// the way omp's task rows show them.
pub(crate) fn subagent_model_line(subagent: &Subagent) -> Option<String> {
    let model = subagent.model.as_ref()?;
    let mut parts = vec![model.to_string()];
    if let Some(thinking) = &subagent.thinking {
        parts.push(format!("thinking {thinking}"));
    }
    if let Some(role) = &subagent.role {
        parts.push(format!("role {role}"));
    }
    if subagent.model_is_fallback {
        parts.push("fallback".to_string());
    }
    Some(parts.join(" · "))
}

/// The commands for a composer holding only a command name: `/name`, or
/// `$name` for Codex's skills. Names starting with what is typed come first,
/// then names containing it.
pub(crate) fn commands_matching(text: &str, commands: &[SlashCommand]) -> Vec<SlashCommand> {
    if text.contains(char::is_whitespace) {
        return Vec::new();
    }
    let (skills, query) = match text.strip_prefix('/') {
        Some(query) => (false, query),
        None if text.starts_with('$') => (true, text),
        None => return Vec::new(),
    };
    let query = query.to_lowercase();
    let (mut starting, containing): (Vec<_>, Vec<_>) = commands
        .iter()
        .filter(|command| command.name.starts_with('$') == skills)
        .filter(|command| command.name.to_lowercase().contains(&query))
        .cloned()
        .partition(|command| command.name.to_lowercase().starts_with(&query));
    starting.extend(containing);
    starting
}

/// omp's `^provider/id` tags for the models the session offers.
fn model_tags(option: Option<&ThreadOption>, query: &str) -> Vec<Suggestion> {
    let Some(option) = option else {
        return Vec::new();
    };
    let query = query.to_lowercase();
    option
        .choices
        .iter()
        .filter(|choice| choice.value.contains('/'))
        .filter(|choice| {
            choice.value.to_lowercase().contains(&query)
                || choice.name.to_lowercase().contains(&query)
        })
        .take(MAX_MODEL_SUGGESTIONS)
        .map(|choice| Suggestion::Model {
            value: choice.value.clone(),
            name: choice.name.clone(),
        })
        .collect()
}

/// Paints the words `harness` acts on in `editor`, the way its terminal does, and returns the
/// colour layers now in use so the next call can clear the ones a change left unused.
pub(crate) fn paint_keywords(
    editor: &Entity<Editor>,
    harness: Harness,
    previous_stops: Vec<usize>,
    cx: &mut App,
) -> Vec<usize> {
    let mut painted_stops = Vec::new();
    editor.update(cx, |editor, cx| {
        let text = editor.text(cx);
        let letters = keywords::keyword_letters(harness, &text);
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let mut by_stop: Vec<(usize, gpui::Hsla, Vec<Range<editor::Anchor>>)> = Vec::new();
        for letter in letters {
            let range = snapshot.anchor_after(MultiBufferOffset(letter.range.start))
                ..snapshot.anchor_before(MultiBufferOffset(letter.range.end));
            match by_stop.iter_mut().find(|(stop, _, _)| *stop == letter.stop) {
                Some((_, _, ranges)) => ranges.push(range),
                None => by_stop.push((letter.stop, letter.color, vec![range])),
            }
        }
        for (stop, color, ranges) in by_stop {
            editor.highlight_text(
                keyword_highlight_key(stop),
                ranges,
                HighlightStyle {
                    color: Some(color),
                    ..HighlightStyle::default()
                },
                cx,
            );
            painted_stops.push(stop);
        }
        for stop in previous_stops {
            if !painted_stops.contains(&stop) {
                editor.clear_highlights(keyword_highlight_key(stop), cx);
            }
        }
    });
    painted_stops
}

/// The composer never shows a console, so the console's numbered highlight
/// layers give each keyword colour a layer of its own.
fn keyword_highlight_key(stop: usize) -> HighlightKey {
    HighlightKey::ConsoleAnsiHighlight(stop)
}

fn keyword_highlights(letters: Vec<KeywordLetter>) -> Vec<(Range<usize>, HighlightStyle)> {
    letters
        .into_iter()
        .map(|letter| {
            (
                letter.range,
                HighlightStyle {
                    color: Some(letter.color),
                    ..HighlightStyle::default()
                },
            )
        })
        .collect()
}

fn render_suggestion(
    index: usize,
    item: &Suggestion,
    selected: bool,
    cx: &mut Context<ThreadView>,
) -> AnyElement {
    let (icon, label, detail, hint): (
        IconName,
        AnyElement,
        Option<SharedString>,
        Option<SharedString>,
    ) = match item {
        Suggestion::Command(command) => (
            IconName::Terminal,
            Label::new(command.invocation()).into_any_element(),
            Some(command.description.clone()).filter(|description| !description.is_empty()),
            command.hint.clone(),
        ),
        Suggestion::File { path, positions } => (
            IconName::File,
            HighlightedLabel::new(path.clone(), positions.clone()).into_any_element(),
            None,
            None,
        ),
        Suggestion::Model { value, name } => (
            IconName::Sparkle,
            Label::new(format!("^{value}")).into_any_element(),
            Some(name.clone()),
            None,
        ),
    };
    ListItem::new(("composer-suggestion", index))
        .inset(true)
        .spacing(ListItemSpacing::Sparse)
        .toggle_state(selected)
        .start_slot(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
        .child(
            h_flex()
                .h(px(SUGGESTION_ROW_HEIGHT - 4.))
                .w_full()
                .min_w_0()
                .gap_2()
                .child(label)
                .when_some(hint, |this, hint| {
                    this.child(
                        Label::new(hint)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                })
                .when_some(detail, |this, detail| {
                    this.child(
                        div().flex_1().min_w_0().child(
                            Label::new(detail)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    )
                }),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.accept_suggestion(index, window, cx)))
        .into_any_element()
}

fn permission_option_id(card_index: usize, option_index: usize) -> SharedString {
    SharedString::from(format!("permission-option-{card_index}-{option_index}"))
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {}s", seconds / 60, seconds % 60)
    }
}

/// Whether a running animation or clock in this thread needs a new frame.
pub(crate) fn needs_ticks(thread: &AgentThread) -> bool {
    matches!(thread.status, ThreadStatus::Working { .. })
        || thread.children.any_running()
        || thread
            .entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::Thought { duration: None, .. }))
}

#[cfg(test)]
mod composer_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_counts_read_like_omp() {
        assert_eq!(format_tokens(70), "70");
        assert_eq!(format_tokens(3_100), "3.1K");
        assert_eq!(format_tokens(3_000), "3K");
        assert_eq!(format_tokens(21_400), "21K");
        assert_eq!(format_tokens(272_000), "272K");
        assert_eq!(format_tokens(1_250_000), "1.2M");
        assert_eq!(format_cost(0.215), "$0.21");
        assert_eq!(format_cost(0.004), "$0.004");
    }

    #[test]
    fn a_turn_line_shows_time_tokens_rate_and_cost() {
        let stats = TurnStats {
            duration: Duration::from_millis(18_800),
            input_tokens: Some(18_000),
            output_tokens: Some(376),
            cached_read_tokens: Some(18_000),
            cached_write_tokens: None,
            total_tokens: Some(18_376),
            cost: Some(0.21),
            credits: None,
        };
        assert_eq!(
            turn_summary(&stats),
            "18.8s · ↓18K ↑376 · 18K cached · 20.0 tok/s · $0.21 this turn"
        );
        assert_eq!(
            turn_summary(&TurnStats {
                duration: Duration::from_secs(2),
                cost: Some(0.05),
                ..TurnStats::default()
            }),
            "2.0s · $0.05 this turn"
        );
    }

    #[test]
    fn subagent_stats_say_what_it_spent() {
        let subagent = Subagent {
            id: "0-Scout".into(),
            agent: "scout".into(),
            task: "Map".into(),
            status: SubagentStatus::Running,
            activity: None,
            recent_tools: Vec::new(),
            tool_count: 12,
            tokens: 18_000,
            context: Some(crate::thread::ContextUsage {
                used: 82_000,
                size: 200_000,
            }),
            cost: Some(0.03),
            duration: Some(Duration::from_secs(45)),
            model: None,
            thinking: None,
            role: None,
            model_is_fallback: false,
            output: None,
        };
        assert_eq!(
            subagent_stats(&subagent),
            "12 tools · 18K tok · 41% ctx · $0.03 · 45s"
        );
        assert_eq!(subagent_model_line(&subagent), None, "no model, no line");

        let subagent = Subagent {
            model: Some("anthropic/claude-sonnet-4-5".into()),
            thinking: Some("high".into()),
            role: Some("smol".into()),
            model_is_fallback: true,
            ..subagent
        };
        assert_eq!(
            subagent_model_line(&subagent).as_deref(),
            Some("anthropic/claude-sonnet-4-5 · thinking high · role smol · fallback")
        );
        let subagent = Subagent {
            thinking: None,
            role: None,
            model_is_fallback: false,
            ..subagent
        };
        assert_eq!(
            subagent_model_line(&subagent).as_deref(),
            Some("anthropic/claude-sonnet-4-5")
        );
    }

    #[test]
    fn kiro_credits_read_as_credits() {
        assert_eq!(format_credits(1.), "1 credit");
        assert_eq!(format_credits(0.034), "0.03 credits");
        assert_eq!(format_credits(12.5), "12.50 credits");
        assert_eq!(
            turn_summary(&TurnStats {
                duration: Duration::from_secs(3),
                credits: Some(0.25),
                ..TurnStats::default()
            }),
            "3.0s · 0.25 credits this turn"
        );
    }

    fn command(name: &str) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            description: SharedString::default(),
            hint: None,
        }
    }

    fn names(commands: Vec<SlashCommand>) -> Vec<String> {
        commands
            .into_iter()
            .map(|command| command.name.to_string())
            .collect()
    }

    #[test]
    fn commands_match_by_prefix_before_substring() {
        let commands = [
            command("model"),
            command("review"),
            command("compact"),
            command("$deploy"),
            command("$review-pr"),
        ];
        assert_eq!(
            names(commands_matching("/", &commands)),
            ["model", "review", "compact"],
            "a bare slash lists every command but no skills"
        );
        assert_eq!(
            names(commands_matching("/RE", &commands)),
            ["review"],
            "matching ignores case"
        );
        assert_eq!(
            names(commands_matching("/o", &commands)),
            ["model", "compact"],
            "names containing the query follow names starting with it"
        );
        assert_eq!(
            names(commands_matching("$", &commands)),
            ["$deploy", "$review-pr"],
            "a dollar lists only skills"
        );
        assert_eq!(names(commands_matching("$rev", &commands)), ["$review-pr"]);
        assert!(commands_matching("/review now", &commands).is_empty());
        assert!(commands_matching("review", &commands).is_empty());
        assert!(commands_matching("/zzz", &commands).is_empty());
        assert!(commands_matching("/", &[]).is_empty());
    }

    #[test]
    fn caret_tags_offer_only_routed_models() {
        assert!(model_tags(None, "").is_empty());
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "anthropic/claude-opus-4-5".into(),
            choices: vec![
                crate::thread::OptionChoice {
                    value: "anthropic/claude-opus-4-5".into(),
                    name: "Claude Opus 4.5".into(),
                    description: None,
                    group: None,
                },
                crate::thread::OptionChoice {
                    value: "default".into(),
                    name: "Default".into(),
                    description: None,
                    group: None,
                },
                crate::thread::OptionChoice {
                    value: "openai/gpt-5".into(),
                    name: "GPT-5".into(),
                    description: None,
                    group: None,
                },
            ],
            source: crate::thread::OptionSource::ConfigOption,
        };
        let values = |query: &str| {
            model_tags(Some(&option), query)
                .into_iter()
                .filter_map(|suggestion| match suggestion {
                    Suggestion::Model { value, .. } => Some(value.to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(values(""), ["anthropic/claude-opus-4-5", "openai/gpt-5"]);
        assert_eq!(values("GPT"), ["openai/gpt-5"], "names match too");
        assert_eq!(values("openai/"), ["openai/gpt-5"]);
        assert!(values("gemini").is_empty());
    }

    #[test]
    fn permission_option_ids_stay_unique_past_sixteen_options() {
        let mut ids = HashSet::new();
        for card_index in 0..3 {
            for option_index in 0..24 {
                assert!(
                    ids.insert(permission_option_id(card_index, option_index)),
                    "every permission option has its own id"
                );
            }
        }
    }
}
