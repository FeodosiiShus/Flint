use chrono::Utc;
use std::{
    cell::Cell,
    collections::HashSet,
    ops::Range,
    path::Path,
    rc::Rc,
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
    Animation, AnimationExt as _, AnyElement, App, ClipboardItem, Context, ElementId, Entity,
    EntityId, FocusHandle, Focusable, FollowMode, FontWeight, HighlightStyle, Hsla, ListAlignment,
    ListState, Pixels, ScrollHandle, ScrollStrategy, SharedString, StyledText, Subscription, Task,
    TextStyle, UniformListScrollHandle, Window, canvas, linear_color_stop, linear_gradient, list,
    pulsating_between, px, uniform_list,
};
use markdown::{MarkdownElement, MarkdownFont, MarkdownStyle};
use picker::Picker;
use serde_json::Value;
use settings::Settings as _;
use theme::ActiveTheme as _;
use ui::{
    ContextMenu, DropdownMenu, DropdownStyle, GLASS_ISLAND_INSET, GLASS_LINE_HEIGHT,
    GLASS_RADIUS_LARGE, GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, GLASS_RADIUS_XSMALL,
    GLASS_TEXT_SIZE, HighlightedLabel, ListItem, ListItemSpacing, PopoverMenu, Tooltip,
    capsule_radius, prelude::*,
};
use zed_actions::editor::{MoveDown, MoveUp};

use workspace::AppState;

use crate::{
    RetrySession, SESSION_HEADER_HEIGHT, SendMessage, StopTurn, ToggleReview, composer_card,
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

const TIMELINE_WIDTH: f32 = 1240.;
/// Wide enough for a five-digit line number in the diffs' small text.
const DIFF_GUTTER_WIDTH: f32 = 44.;
const JUMP_TO_LATEST_HEIGHT: f32 = 30.;
/// How far a clickable timeline row's hover fill reaches past its icon and text.
const ACTIVITY_HOVER_INSET: Pixels = px(4.);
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
    /// The height of the composer and the cards above it as last drawn: they float over the
    /// timeline's end, so the last row scrolls clear of them.
    composer_height: Rc<Cell<Pixels>>,
    pub(crate) expanded_entries: HashSet<usize>,
    collapsed_thoughts: HashSet<usize>,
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
    pub fn is_linked_worktree(&self) -> bool {
        self.is_linked_worktree
    }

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
            composer_height: Rc::new(Cell::new(px(0.))),
            expanded_entries: HashSet::default(),
            collapsed_thoughts: HashSet::default(),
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
            self.collapsed_thoughts.clear();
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
        let fresh =
            mention_index_is_fresh(self.mention_index_built, cx.background_executor().now());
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
                this.mention_index_built = Some(cx.background_executor().now());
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
        suggestions.selected =
            stepped_selection(suggestions.selected, step, suggestions.items.len());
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
        let replacement = suggestion_text(item);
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
            .min_w_0()
            .overflow_hidden()
            .debug_selector(|| format!("timeline-row-{index}"))
            .child(
                v_flex()
                    .mx_auto()
                    .w_full()
                    .min_w_0()
                    .max_w(px(TIMELINE_WIDTH))
                    .px_6()
                    .debug_selector(|| format!("timeline-row-content-{index}"))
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
                    .min_w_0()
                    .overflow_hidden()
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
            ThreadEntry::Assistant { markdown, .. } => {
                let mut style = MarkdownStyle::themed(MarkdownFont::Preview, window, cx);
                style.base_text_style.font_size = GLASS_TEXT_SIZE.into();
                style.base_text_style.line_height = relative(GLASS_LINE_HEIGHT);
                div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .py_1()
                    .child(MarkdownElement::new(markdown.clone(), style))
                    .into_any_element()
            }
            ThreadEntry::Thought {
                text,
                started,
                duration,
            } => {
                let expanded = !self.collapsed_thoughts.contains(&index);
                let running = duration.is_none();
                let label: SharedString = match duration {
                    Some(duration) => format!("Thought · {}", format_duration(*duration)).into(),
                    None => format!("Thinking… · {}", format_duration(started.elapsed())).into(),
                };
                let icon = Icon::new(IconName::ToolThink)
                    .size(IconSize::Small)
                    .color(Color::Muted);
                let icon = if running {
                    div()
                        .flex_none()
                        .child(icon)
                        .with_animation(
                            SharedString::from(format!("thought-icon-{index}")),
                            Animation::new(Duration::from_millis(1200))
                                .repeat()
                                .with_max_fps(30.)
                                .with_easing(pulsating_between(0.35, 1.)),
                            |icon, delta| icon.opacity(delta),
                        )
                        .into_any_element()
                } else {
                    div().flex_none().child(icon).into_any_element()
                };
                let header = h_flex()
                    .id(SharedString::from(format!("thread-thought-{index}")))
                    .debug_selector(move || format!("thread-thought-{index}"))
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .child(icon)
                    .child(
                        Label::new(label)
                            .size(LabelSize::Default)
                            .weight(FontWeight::SEMIBOLD)
                            .color(Color::Default),
                    )
                    .child(div().flex_1())
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.collapsed_thoughts.remove(&index) {
                            this.collapsed_thoughts.insert(index);
                        }
                        cx.notify();
                    }));
                v_flex()
                    .w_full()
                    .min_w_0()
                    .my_1()
                    .rounded_md()
                    .border_1()
                    .border_color(colors.border_variant.opacity(0.35))
                    .bg(colors.element_background.opacity(0.25))
                    .overflow_hidden()
                    .child(header)
                    .when(expanded, |this| {
                        this.child(
                            div()
                                .debug_selector(move || format!("thread-thought-body-{index}"))
                                .w_full()
                                .min_w_0()
                                .pl(px(24.))
                                .pr_3()
                                .pb_2()
                                .pt_0p5()
                                .text_size(px(14.))
                                .line_height(relative(1.5))
                                .text_color(colors.text_muted)
                                .whitespace_normal()
                                .child(text.clone()),
                        )
                    })
                    .into_any_element()
            }
            ThreadEntry::Tool(tool) => self.render_tool(index, tool, expanded, cx),
            ThreadEntry::Subagent(session_id) => self.render_child_session(index, session_id, cx),
            ThreadEntry::TurnEnd(stats) => h_flex()
                .py_1()
                .gap_2()
                .child(
                    Icon::new(IconName::Clock)
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(turn_summary(stats))
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
                .into_any_element(),
            ThreadEntry::Notice { text, is_error } => h_flex()
                .group(SharedString::from(format!("notice-{index}")))
                .w_full()
                .min_w_0()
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
                        .flex_1()
                        .size(LabelSize::Small)
                        .color(if *is_error {
                            Color::Error
                        } else {
                            Color::Muted
                        }),
                )
                .when(*is_error, |this| {
                    this.child(
                        copy_button(("copy-notice", index), text.clone())
                            .visible_on_hover(SharedString::from(format!("notice-{index}"))),
                    )
                })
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
        let harness = self.thread.read(cx).harness;
        let (added, removed) = total_counts(&tool.diffs);
        let omp_view = (harness == Harness::Omp)
            .then(|| crate::thread::omp::tool_view(tool))
            .flatten();
        let omp_body = omp_view
            .as_ref()
            .and_then(|view| omp_tools::render_body(&view.body, cx));
        let kiro_view = (harness == Harness::KiroCli)
            .then(|| kiro_tool_view(tool))
            .flatten();
        let kiro_details = kiro_view
            .as_ref()
            .is_some_and(|view| kiro_tool_has_details(view, tool));
        let counts = (!tool.diffs.is_empty())
            .then(|| line_counts(added, removed))
            .or_else(|| {
                let summary = omp_view
                    .as_ref()
                    .and_then(|view| view.summary.clone())
                    .or_else(|| kiro_view.as_ref().and_then(|view| view.summary.clone()))?;
                Some(
                    Label::new(summary)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                )
            });
        let expandable =
            !tool.diffs.is_empty() || tool.output.is_some() || omp_body.is_some() || kiro_details;
        let label = omp_view
            .as_ref()
            .map(|view| view.label.clone())
            .or_else(|| kiro_view.as_ref().map(|view| view.label.clone()))
            .unwrap_or_else(|| {
                if harness == Harness::KiroCli {
                    kiro_fallback_label(tool)
                } else {
                    tool_label(tool)
                }
            });
        let mut line = activity_line(
            ("tool", index),
            if failed {
                IconName::XCircle
            } else {
                tool_icon(tool.kind)
            },
            label,
            counts,
            running,
            expandable.then_some(expanded),
            cx.listener(move |this, _, _, cx| this.toggle_entry(index, cx)),
        );
        if failed {
            line = line.text_color(cx.theme().status().error);
        }
        if expandable {
            line = hoverable(line, cx);
        }
        let subagents = tool.subagents();
        let details = (expanded && expandable && subagents.is_empty()).then(|| {
            let body = if let Some(body) = omp_body {
                v_flex().pl_6().pb_2().min_w_0().child(body)
            } else if let Some(kiro) = &kiro_view {
                let prefix = SharedString::from(format!("tool-{index}-{}", tool.id));
                v_flex()
                    .pl_6()
                    .pb_2()
                    .gap_2()
                    .min_w_0()
                    .children(render_kiro_tool_details(kiro, tool, prefix, cx))
            } else {
                v_flex()
                    .pl_6()
                    .pb_2()
                    .gap_2()
                    .min_w_0()
                    .children(tool.diffs.iter().enumerate().map(|(diff_index, diff)| {
                        render_diff_card(("tool-diff", index * 1000 + diff_index), &diff.lines, cx)
                    }))
                    .children(tool.output.clone().map(|output| render_output(&output, cx)))
            };
            div()
                .debug_selector(move || format!("thread-tool-body-{index}"))
                .w_full()
                .min_w_0()
                .child(body)
        });
        let subagent_cards = (!subagents.is_empty()).then(|| {
            v_flex().pl_6().pb_2().gap_1().min_w_0().children(
                subagents
                    .into_iter()
                    .map(|subagent| self.render_subagent(index, subagent, cx)),
            )
        });
        v_flex()
            .w_full()
            .min_w_0()
            .debug_selector(move || format!("thread-tool-{index}"))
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
        let icon = Icon::new(icon).size(IconSize::Small).color(icon_color);
        let icon = if running {
            div()
                .flex_none()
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
            div().flex_none().child(icon).into_any_element()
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
        let primary_name = if subagent.id.trim().is_empty() {
            subagent.agent.clone()
        } else {
            subagent.id.clone()
        };
        let role_badge = (!subagent.agent.trim().is_empty()
            && !primary_name.eq_ignore_ascii_case(&subagent.agent))
        .then(|| subagent.agent.clone());
        let task = subagent.task.clone();
        let task_selector = format!("thread-subagent-task-{index}-{}", subagent.id);
        let output_selector = format!("thread-subagent-output-{index}-{}", subagent.id);
        let activity = subagent.activity.clone();
        let body = expanded.then(|| {
            v_flex()
                .pl(px(24.))
                .pb_1()
                .gap_2()
                .w_full()
                .min_w_0()
                .when(!task.trim().is_empty(), |this| {
                    this.child(
                        v_flex()
                            .gap_0p5()
                            .min_w_0()
                            .debug_selector(move || task_selector)
                            .child(
                                Label::new("Task")
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                Label::new(subagent.task.clone())
                                    .size(LabelSize::Default)
                                    .color(Color::Muted),
                            ),
                    )
                })
                .when_some(
                    activity
                        .clone()
                        .filter(|activity| !activity.trim().is_empty()),
                    |this, activity| {
                        this.child(
                            Label::new(activity)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                    },
                )
                .when_some(subagent_model_line(&subagent), |this, model| {
                    this.child(Label::new(model).size(LabelSize::Small).color(
                        if subagent.model_is_fallback {
                            Color::Warning
                        } else {
                            Color::Placeholder
                        },
                    ))
                })
                .when(!subagent.recent_tools.is_empty(), |this| {
                    this.child(v_flex().gap_0p5().w_full().min_w_0().children(
                        render_subagent_tool_rows(index, &subagent.id, &subagent.recent_tools),
                    ))
                })
                .when_some(
                    subagent
                        .output
                        .as_deref()
                        .filter(|output| !output.trim().is_empty()),
                    |this, output| {
                        this.child(
                            div()
                                .min_w_0()
                                .debug_selector(move || output_selector)
                                .child(render_output(output, cx)),
                        )
                    },
                )
        });
        let collapsed_recent =
            (!expanded && running && !subagent.recent_tools.is_empty()).then(|| {
                v_flex()
                    .pl(px(24.))
                    .pb_1()
                    .gap_0p5()
                    .w_full()
                    .min_w_0()
                    .children(render_subagent_tool_rows(
                        index,
                        &subagent.id,
                        &subagent.recent_tools,
                    ))
            });
        let collapsed_output = (!expanded
            && !running
            && subagent.status == SubagentStatus::Failed
            && subagent
                .output
                .as_deref()
                .is_some_and(|output| !output.trim().is_empty()))
        .then(|| {
            subagent
                .output
                .as_deref()
                .map(|output| render_output(output, cx))
        })
        .flatten();
        let name_selector = format!("thread-subagent-name-{index}-{}", subagent.id);
        let role_selector = format!("thread-subagent-role-{index}-{}", subagent.id);
        let model_selector = format!("thread-subagent-model-{index}-{}", subagent.id);
        let stats_selector = format!("thread-subagent-stats-{index}-{}", subagent.id);
        let header_selector = format!("thread-subagent-header-{index}-{}", subagent.id);
        let card_selector = format!("thread-subagent-{index}-{}", subagent.id);
        v_flex()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .debug_selector(move || card_selector)
            .px_2()
            .py_1p5()
            .rounded_md()
            .border_1()
            .border_color(colors.border_variant.opacity(0.5))
            .bg(colors.element_background.opacity(0.35))
            .child(
                h_flex()
                    .id(element_id)
                    .debug_selector(move || header_selector)
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .cursor_pointer()
                    .child(icon)
                    .child(
                        div()
                            .flex_none()
                            .debug_selector(move || name_selector)
                            .child(
                                Label::new(primary_name)
                                    .size(LabelSize::Default)
                                    .weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .when_some(role_badge, |this, role| {
                        this.child(
                            div()
                                .flex_none()
                                .debug_selector(move || role_selector)
                                .child(
                                    Label::new(role).size(LabelSize::Small).color(Color::Accent),
                                ),
                        )
                    })
                    .when_some(model_badge, |this, badge| {
                        this.child(
                            div()
                                .flex_none()
                                .debug_selector(move || model_selector)
                                .child(Label::new(badge).size(LabelSize::Small).color(
                                    if subagent.model_is_fallback {
                                        Color::Warning
                                    } else {
                                        Color::Accent
                                    },
                                )),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(!task.trim().is_empty(), |this| {
                                this.child(
                                    Label::new(task.clone())
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                            }),
                    )
                    .when(!stats.is_empty(), |this| {
                        this.child(
                            div()
                                .flex_none()
                                .debug_selector(move || stats_selector)
                                .child(
                                    Label::new(stats)
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                ),
                        )
                    })
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Small)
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
            .children(collapsed_recent)
            .children(collapsed_output)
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
        let success = cx.theme().status().success;
        let done = thread
            .plan
            .iter()
            .filter(|item| item.status == PlanEntryStatus::Completed)
            .count();
        let total = thread.plan.len();
        let progress = if total == 0 {
            0.
        } else {
            done as f32 / total as f32
        };
        Some(
            v_flex()
                .debug_selector(|| "thread-plan".into())
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(colors.border_variant.opacity(0.7))
                .bg(colors.element_background.opacity(0.5))
                .child(
                    h_flex()
                        .debug_selector(|| "thread-plan-header".into())
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(
                            Icon::new(IconName::ListTodo)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            Label::new("Plan")
                                .size(LabelSize::Default)
                                .weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            Label::new(format!("{done} of {total} done"))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                        .child(div().flex_1())
                        .child(
                            Label::new(format!("{done}/{total}"))
                                .size(LabelSize::Small)
                                .color(if done == total {
                                    Color::Success
                                } else {
                                    Color::Accent
                                }),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(colors.element_background)
                        .child(div().w(relative(progress)).h_full().rounded_full().bg(
                            if done == total {
                                success
                            } else {
                                colors.text_accent
                            },
                        )),
                )
                .children(thread.plan.iter().enumerate().map(|(index, item)| {
                    let (icon, color) = match item.status {
                        PlanEntryStatus::Completed => (IconName::Check, Color::Success),
                        PlanEntryStatus::InProgress => (IconName::ArrowRight, Color::Accent),
                        _ => (IconName::Circle, Color::Muted),
                    };
                    h_flex()
                        .debug_selector(move || format!("thread-plan-item-{index}"))
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .gap_2()
                        .items_start()
                        .child(Icon::new(icon).size(IconSize::Small).color(color))
                        .child(
                            Label::new(item.content.clone())
                                .flex_1()
                                .size(LabelSize::Default)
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
        composer_card(cx)
            .debug_selector(|| "thread-composer".into())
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
            .gap_1()
            .p_2()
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
                        .size(LabelSize::Small)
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
        if thread.harness == Harness::Omp {
            if let Some((provider, _)) = thread.model_route() {
                left.push(footer_label(provider.to_string().into(), Color::Muted));
            }
            if let Some(status) = thread.omp.scheduling.loop_status() {
                left.push(footer_label(status.into(), Color::Accent));
            }
            if let Some(status) = thread.omp.scheduling.schedule_status(now) {
                left.push(footer_label(status.into(), Color::Accent));
            }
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
                        .size(LabelSize::Small)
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
                        .size(LabelSize::Small)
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
                            .size(LabelSize::Small)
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
        if matches!(thread.status, ThreadStatus::Working { .. }) {
            if let Some(rate) = thread.live_tokens_per_second() {
                right.push(
                    div()
                        .debug_selector(|| "footer-live-rate".into())
                        .child(footer_label(
                            format!("~{rate:.1} tok/s").into(),
                            Color::Muted,
                        ))
                        .into_any_element(),
                );
            }
        } else if let Some(rate) = thread
            .last_turn
            .as_ref()
            .and_then(TurnStats::tokens_per_second)
        {
            right.push(
                div()
                    .debug_selector(|| "footer-turn-rate".into())
                    .child(footer_label(
                        format!("{rate:.1} tok/s").into(),
                        Color::Muted,
                    ))
                    .into_any_element(),
            );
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
        match &thread.status {
            ThreadStatus::Starting => Some(render_starting(thread.harness, cx)),
            ThreadStatus::Failed(reason) => Some(render_failure(reason.clone(), cx)),
            ThreadStatus::Closed(reason) => Some(
                h_flex()
                    .items_start()
                    .gap_2()
                    .py_2()
                    .child(
                        Icon::new(IconName::Info)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new(reason.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            ),
            ThreadStatus::Idle if thread.entries.is_empty() => Some(render_empty(thread.harness)),
            _ => None,
        }
    }

    fn render_jump_to_latest(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let scrolled_back =
            !self.timeline.is_following_tail() && self.timeline.is_scrolled_to_end() == Some(false);
        if !scrolled_back {
            return None;
        }
        Some(
            h_flex()
                .w_full()
                .justify_center()
                .child(
                    composer_card(cx)
                        .w_auto()
                        .rounded(capsule_radius(px(JUMP_TO_LATEST_HEIGHT)))
                        .h(px(JUMP_TO_LATEST_HEIGHT))
                        .justify_center()
                        .px_1()
                        .child(
                            Button::new("jump-to-latest", "Jump to latest")
                                .label_size(LabelSize::Small)
                                .start_icon(Icon::new(IconName::ArrowDown).size(IconSize::Small))
                                .on_click(cx.listener(|this, _, _, cx| this.jump_to_latest(cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        self.timeline.set_follow_mode(FollowMode::Tail);
        cx.notify();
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
        let jump_to_latest = self.render_jump_to_latest(cx);
        let review = self.inspector.clone().filter(|_| self.review_open);
        let content_background = cx.theme().colors().editor_background;

        h_flex()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::toggle_review))
            .size_full()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .h_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("thread-timeline")
                            .debug_selector(|| "thread-timeline".into())
                            .size_full()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(
                                list(
                                    self.timeline.clone(),
                                    cx.processor(|this, index, window, cx| {
                                        this.render_timeline_row(index, window, cx)
                                    }),
                                )
                                .size_full()
                                .min_w_0()
                                .min_h_0()
                                .pt(px(SESSION_HEADER_HEIGHT))
                                .pb(self.composer_height.get()),
                            ),
                    )
                    .child(
                        v_flex()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .min_w_0()
                            .items_stretch()
                            .block_mouse_except_scroll()
                            .bg(scroll_edge(content_background))
                            .child(height_probe(self.composer_height.clone(), cx.entity_id()))
                            .child(
                                v_flex()
                                    .mx_auto()
                                    .w_full()
                                    .min_w_0()
                                    .max_w(px(TIMELINE_WIDTH))
                                    .px_6()
                                    .pt_2()
                                    .pb_3()
                                    .gap_2()
                                    .debug_selector(|| "thread-composer-column".into())
                                    .children(jump_to_latest)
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
                    ),
            )
            .children(review.map(|inspector| {
                div()
                    .min_h_0()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .pt(px(SESSION_HEADER_HEIGHT))
                    .pr(GLASS_ISLAND_INSET)
                    .pb(GLASS_ISLAND_INSET)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_hidden()
                            .child(inspector),
                    )
            }))
    }
}

/// The fade behind the composer: the timeline's last lines dissolve into the content's colour
/// as they scroll under it, so the footer below the composer stays readable, as macOS 26 fades
/// content under a bottom bar.
fn scroll_edge(content_background: Hsla) -> gpui::Background {
    linear_gradient(
        180.,
        linear_color_stop(
            Hsla {
                a: 0.,
                ..content_background
            },
            0.,
        ),
        linear_color_stop(content_background, 1.),
    )
}

/// An empty element covering its parent that records the parent's height whenever it is laid
/// out, and redraws `view` when it changed, for content that has to keep clear of the parent.
fn height_probe(height: Rc<Cell<Pixels>>, view: EntityId) -> impl IntoElement {
    canvas(
        move |bounds, _, cx| {
            if height.get() != bounds.size.height {
                height.set(bounds.size.height);
                cx.notify(view);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A timeline row the user can click to open: it lights up under the pointer.
fn hoverable(line: gpui::Stateful<gpui::Div>, cx: &App) -> gpui::Stateful<gpui::Div> {
    let hover = cx.theme().colors().ghost_element_hover;
    line.ml(-ACTIVITY_HOVER_INSET)
        .px(ACTIVITY_HOVER_INSET)
        .rounded(GLASS_RADIUS_SMALL)
        .hover(move |style| style.bg(hover))
}

fn copy_button(id: impl Into<ElementId>, text: SharedString) -> IconButton {
    IconButton::new(id, IconName::Copy)
        .icon_size(IconSize::XSmall)
        .tooltip(Tooltip::text("Copy"))
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()))
        })
}

fn render_empty(harness: Harness) -> AnyElement {
    v_flex()
        .debug_selector(|| "thread-empty".into())
        .w_full()
        .items_center()
        .gap_1()
        .py_8()
        .child(
            Icon::new(harness.icon())
                .size(IconSize::Medium)
                .color(Color::Muted),
        )
        .child(Label::new(format!("Ask {} anything", harness.name())))
        .child(
            Label::new("Type below; / lists commands, @ adds files.")
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}

/// The placeholder while the agent starts: a few lines where its first answer will be, breathing
/// unless the user asked macOS to reduce motion.
fn render_starting(harness: Harness, cx: &App) -> AnyElement {
    let fill = cx.theme().colors().element_background;
    let lines = [0.92, 0.78, 0.55]
        .into_iter()
        .enumerate()
        .map(|(index, width)| {
            div()
                .h(px(10.))
                .w(relative(width))
                .rounded(GLASS_RADIUS_XSMALL)
                .bg(fill)
                .map(|line| {
                    if cx.reduce_motion() {
                        line.into_any_element()
                    } else {
                        line.with_animation(
                            ("thread-starting-line", index),
                            Animation::new(Duration::from_millis(1200))
                                .repeat()
                                .with_max_fps(30.)
                                .with_easing(pulsating_between(0.45, 1.)),
                            |line, delta| line.opacity(delta),
                        )
                        .into_any_element()
                    }
                })
        });
    v_flex()
        .debug_selector(|| "thread-starting".into())
        .w_full()
        .gap_2()
        .py_2()
        .child(
            Label::new(format!("Starting {}…", harness.name()))
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .children(lines)
        .into_any_element()
}

/// Why the agent failed, with a way to start it again and to copy the message for a bug report.
fn render_failure(reason: SharedString, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    v_flex()
        .debug_selector(|| "thread-failure".into())
        .w_full()
        .my_2()
        .p_3()
        .gap_2()
        .rounded(GLASS_RADIUS_LARGE)
        .border_1()
        .border_color(status.error_border)
        .bg(colors.editor_background)
        .child(
            h_flex()
                .items_start()
                .gap_2()
                .child(
                    Icon::new(IconName::XCircle)
                        .size(IconSize::Small)
                        .color(Color::Error),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(reason.clone()).size(LabelSize::Small)),
                ),
        )
        .child(
            h_flex()
                .gap_1()
                .justify_end()
                .child(
                    Button::new("copy-failure", "Copy")
                        .label_size(LabelSize::Small)
                        .start_icon(Icon::new(IconName::Copy).size(IconSize::Small))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(reason.to_string()))
                        }),
                )
                .child(
                    Button::new("retry-session", "Retry")
                        .style(ButtonStyle::Filled)
                        .label_size(LabelSize::Small)
                        .start_icon(Icon::new(IconName::RotateCw).size(IconSize::Small))
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(RetrySession), cx)
                        }),
                ),
        )
        .into_any_element()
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
        .min_w_0()
        .py_1()
        .gap_2()
        .rounded_md()
        .when(expanded.is_some(), |this| {
            this.cursor_pointer().on_click(on_click)
        })
        .child(icon)
        .child(
            Label::new(label)
                .size(LabelSize::Default)
                .color(Color::Default)
                .flex_1()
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

pub(crate) fn composer_editor(editor: &Entity<Editor>, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    let settings = theme_settings::ThemeSettings::get_global(cx);
    let text_style = TextStyle {
        color: colors.text,
        font_family: settings.ui_font.family.clone(),
        font_features: settings.ui_font.features.clone(),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_size: GLASS_TEXT_SIZE.into(),
        font_weight: settings.ui_font.weight,
        line_height: relative(GLASS_LINE_HEIGHT),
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

/// A diff in the timeline: a card of its own, since it sits between lines of text.
pub(crate) fn render_diff_card(
    id: impl Into<ElementId>,
    lines: &[DiffLine],
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .debug_selector(|| "diff-card".into())
        .rounded(GLASS_RADIUS_MEDIUM)
        .border_1()
        .border_color(colors.border_variant)
        .bg(colors.editor_background)
        .child(render_diff(id, lines, cx))
        .into_any_element()
}

/// The line number each diff line has in the file: the new file's for context and added lines,
/// the old file's for removed ones, none for hunk headers.
pub(crate) fn diff_line_numbers(lines: &[DiffLine]) -> Vec<Option<usize>> {
    let mut old_line = 0;
    let mut new_line = 0;
    lines
        .iter()
        .map(|line| match line {
            DiffLine::Hunk(header) => {
                let (old_start, new_start) = hunk_starts(header).unwrap_or((old_line, new_line));
                old_line = old_start;
                new_line = new_start;
                None
            }
            DiffLine::Context(_) => {
                let number = new_line;
                old_line += 1;
                new_line += 1;
                Some(number)
            }
            DiffLine::Added(_) => {
                let number = new_line;
                new_line += 1;
                Some(number)
            }
            DiffLine::Removed(_) => {
                let number = old_line;
                old_line += 1;
                Some(number)
            }
        })
        .collect()
}

/// The first old and new line of a `@@ -1,3 +1,4 @@` hunk header.
fn hunk_starts(header: &str) -> Option<(usize, usize)> {
    let mut ranges = header.strip_prefix("@@ ")?.split(' ');
    let start = |range: &str, sign: char| -> Option<usize> {
        range.strip_prefix(sign)?.split(',').next()?.parse().ok()
    };
    let old_start = start(ranges.next()?, '-')?;
    let new_start = start(ranges.next()?, '+')?;
    Some((old_start, new_start))
}

pub(crate) fn render_diff(id: impl Into<ElementId>, lines: &[DiffLine], cx: &App) -> AnyElement {
    render_diff_element(id.into(), lines, None, None, cx)
}

pub(crate) fn render_diff_tracked(
    id: impl Into<ElementId>,
    lines: &[DiffLine],
    scroll_handle: &ScrollHandle,
    parent_vertical_scroll: Option<&ScrollHandle>,
    cx: &App,
) -> AnyElement {
    render_diff_element(
        id.into(),
        lines,
        Some(scroll_handle),
        parent_vertical_scroll,
        cx,
    )
}

fn render_diff_element(
    id: ElementId,
    lines: &[DiffLine],
    scroll_handle: Option<&ScrollHandle>,
    parent_vertical_scroll: Option<&ScrollHandle>,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let font = theme_settings::ThemeSettings::get_global(cx)
        .buffer_font
        .family
        .clone();
    let hidden = lines.len().saturating_sub(MAX_SHOWN_LINES);
    let line_numbers = diff_line_numbers(lines);
    let longest_line = lines
        .iter()
        .take(MAX_SHOWN_LINES)
        .map(|line| match line {
            DiffLine::Hunk(text) => text.chars().count(),
            DiffLine::Context(text) | DiffLine::Added(text) | DiffLine::Removed(text) => {
                text.chars().count() + 2
            }
        })
        .max()
        .unwrap_or(0);
    let content_width = DIFF_GUTTER_WIDTH + longest_line as f32 * 9.5 + 56.;
    let rows = lines
        .iter()
        .zip(line_numbers)
        .take(MAX_SHOWN_LINES)
        .map(|(line, number)| {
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
            h_flex()
                .w_full()
                .min_w_0()
                .text_color(color)
                .when_some(background, |this, background| this.bg(background))
                .whitespace_nowrap()
                .child(
                    div()
                        .w(px(DIFF_GUTTER_WIDTH))
                        .flex_none()
                        .pr_2()
                        .text_right()
                        .text_color(colors.editor_line_number)
                        .children(number.map(|number| number.to_string())),
                )
                .child(
                    div()
                        .flex_none()
                        .pl_1()
                        .pr_2()
                        .child(format!("{prefix} {text}")),
                )
        });
    let mut scroll = div()
        .id(id)
        .debug_selector(|| "diff-scroll".into())
        .w_full()
        .min_w_0()
        .overflow_x_scroll()
        .restrict_scroll_to_axis();
    if let Some(scroll_handle) = scroll_handle {
        scroll = scroll.track_scroll(scroll_handle);
    }
    if let Some(parent_scroll) = parent_vertical_scroll {
        let parent_scroll = parent_scroll.clone();
        scroll = scroll.on_scroll_wheel(move |event, _, cx| {
            let delta = event.delta.pixel_delta(px(20.));
            if delta.y != px(0.) && delta.y.abs() >= delta.x.abs() {
                let mut offset = parent_scroll.offset();
                let next = offset.y + delta.y;
                let max_y = parent_scroll.max_offset().y;
                offset.y = if max_y > px(0.) {
                    next.clamp(-max_y, px(0.))
                } else {
                    next.min(px(0.))
                };
                parent_scroll.set_offset(offset);
                cx.refresh_windows();
            }
            cx.stop_propagation();
        });
    }
    v_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .rounded_b_md()
        .font_family(font)
        .text_size(px(13.))
        .line_height(relative(1.45))
        .child(scroll.child(v_flex().min_w(px(content_width)).children(rows)))
        .when(hidden > 0, |this| {
            this.child(
                div()
                    .px_3()
                    .py_1()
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
        .debug_selector(|| "thread-output".into())
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .max_h(px(360.))
        .p_3()
        .rounded_md()
        .bg(colors.editor_background.opacity(0.7))
        .font_family(font)
        .text_size(px(13.))
        .line_height(relative(1.45))
        .text_color(colors.text_muted)
        .whitespace_normal()
        .when(skipped > 0, |this| {
            this.child(format!("… {skipped} earlier lines"))
        })
        .child(shown)
        .into_any_element()
}

fn footer_label(text: SharedString, color: Color) -> AnyElement {
    Label::new(text)
        .size(LabelSize::Small)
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

fn kiro_fallback_label(tool: &ToolEntry) -> SharedString {
    let label = tool_label(tool);
    let lower = label.to_lowercase();
    let done = !matches!(
        tool.status,
        ToolCallStatus::Pending | ToolCallStatus::InProgress
    );
    match lower.as_str() {
        "ran run command" | "run command" => {
            if done {
                "Ran command".into()
            } else {
                "Running command".into()
            }
        }
        "read file" => {
            if done {
                "Read file".into()
            } else {
                "Reading file".into()
            }
        }
        "write file" => {
            if done {
                "Wrote file".into()
            } else {
                "Writing file".into()
            }
        }
        "edit file" => {
            if done {
                "Edited file".into()
            } else {
                "Editing file".into()
            }
        }
        _ => label,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KiroToolKind {
    Command,
    Read,
    Write,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KiroToolView {
    pub(crate) kind: KiroToolKind,
    pub(crate) label: SharedString,
    pub(crate) summary: Option<SharedString>,
    pub(crate) command: Option<String>,
    pub(crate) output: Option<String>,
    pub(crate) lines: Vec<String>,
    pub(crate) line_start: usize,
    pub(crate) text: Option<String>,
}

fn kiro_parsed(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                serde_json::from_str::<Value>(trimmed)
                    .ok()
                    .or_else(|| Some(value.clone()))
            } else {
                Some(value.clone())
            }
        }
        Value::Null => None,
        other => Some(other.clone()),
    }
}

fn kiro_value_text(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(field) = value.get(*key) else {
            continue;
        };
        match field {
            Value::String(text) if !text.trim().is_empty() => return Some(text.clone()),
            Value::Null | Value::String(_) => {}
            Value::Object(map) => {
                let nested = ["text", "output", "content"]
                    .into_iter()
                    .filter_map(|key| map.get(key).and_then(Value::as_str))
                    .find(|text| !text.trim().is_empty());
                if let Some(nested) = nested {
                    return Some(nested.to_string());
                }
                return Some(field.to_string());
            }
            other => return Some(other.to_string()),
        }
    }
    None
}

fn kiro_number(value: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        let Some(field) = value.get(*key) else {
            continue;
        };
        if let Some(number) = field.as_u64() {
            return Some(number);
        }
        if let Some(number) = field.as_i64() {
            return u64::try_from(number).ok();
        }
        if let Some(number) = field.as_f64().filter(|number| *number >= 0.) {
            return Some(number.round() as u64);
        }
    }
    None
}

fn clean_kiro_command_output(output: &str) -> String {
    let lines = output
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.eq_ignore_ascii_case("output:")
                && !trimmed.eq_ignore_ascii_case("output")
                && !trimmed.starts_with("Exit Code:")
                && !trimmed.starts_with("Exit code:")
        })
        .collect::<Vec<_>>();
    let mut cleaned = lines
        .into_iter()
        .skip_while(|line| line.trim().is_empty())
        .collect::<Vec<_>>();
    while cleaned.last().is_some_and(|line| line.trim().is_empty()) {
        cleaned.pop();
    }
    cleaned.join("\n")
}

fn kiro_command_output(tool: &ToolEntry) -> Option<String> {
    if let Some(parsed) = kiro_parsed(tool.raw_output.as_ref()) {
        match &parsed {
            Value::Object(_) => {
                if let Some(text) = kiro_value_text(&parsed, &["output"]) {
                    let cleaned = clean_kiro_command_output(&text);
                    if !cleaned.trim().is_empty() {
                        return Some(cleaned);
                    }
                }
            }
            Value::String(text) => {
                let cleaned = clean_kiro_command_output(text);
                if !cleaned.trim().is_empty() {
                    return Some(cleaned);
                }
            }
            _ => {}
        }
    }
    tool.output
        .as_deref()
        .map(clean_kiro_command_output)
        .filter(|output| !output.trim().is_empty())
}

fn kiro_exit_code(tool: &ToolEntry) -> Option<u64> {
    let parsed = kiro_parsed(tool.raw_output.as_ref())?;
    let object = parsed.as_object()?;
    let value = object.get("exitCode").or_else(|| object.get("exit_code"))?;
    if let Some(code) = value.as_i64() {
        return u64::try_from(code).ok();
    }
    value.as_u64()
}

fn extract_kiro_file_content(text: &str) -> Option<String> {
    let open = "<content>";
    let close = "</content>";
    let start = text.find(open)? + open.len();
    let rest = text.get(start..)?;
    let end = rest.find(close).unwrap_or(rest.len());
    let inner = rest.get(..end)?;
    Some(
        inner
            .trim_matches(|character| character == '\n' || character == '\r')
            .to_string(),
    )
}

fn kiro_read_lines(tool: &ToolEntry) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(parsed) = kiro_parsed(tool.raw_output.as_ref()) {
        match &parsed {
            Value::Object(_) => {
                for key in ["message", "output", "content"] {
                    if let Some(text) = kiro_value_text(&parsed, &[key]) {
                        candidates.push(text);
                    }
                }
            }
            Value::String(text) => candidates.push(text.clone()),
            _ => {}
        }
    }
    if let Some(output) = tool.output.as_ref() {
        candidates.push(output.to_string());
    }
    for candidate in &candidates {
        if let Some(content) = extract_kiro_file_content(candidate) {
            return content.lines().map(str::to_string).collect();
        }
    }
    for candidate in candidates {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('{') {
            return trimmed.lines().map(str::to_string).collect();
        }
    }
    Vec::new()
}

fn kiro_file_name(path: &str) -> String {
    let path = path.strip_prefix("file://").unwrap_or(path);
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(trimmed)
        .to_string()
}

fn kiro_truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut truncated = text
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect::<String>();
    truncated.push('…');
    truncated
}

fn kiro_range_summary(input: &Value) -> Option<SharedString> {
    let offset = kiro_number(input, &["offset"]);
    let limit = kiro_number(input, &["limit"]);
    match (offset, limit) {
        (Some(offset), Some(limit)) if limit > 0 => Some(
            format!(
                "lines {offset}-{}",
                offset.saturating_add(limit).saturating_sub(1)
            )
            .into(),
        ),
        (Some(offset), _) => Some(format!("from line {offset}").into()),
        (None, Some(limit)) => Some(
            if limit == 1 {
                "1 line".to_string()
            } else {
                format!("{limit} lines")
            }
            .into(),
        ),
        _ => None,
    }
}

fn kiro_line_count_summary(count: usize) -> SharedString {
    if count == 1 {
        "1 line".into()
    } else {
        format!("{count} lines").into()
    }
}

pub(crate) fn kiro_tool_view(tool: &ToolEntry) -> Option<KiroToolView> {
    let input = kiro_parsed(tool.raw_input.as_ref())?;
    let object = input.as_object()?;
    let done = !matches!(
        tool.status,
        ToolCallStatus::Pending | ToolCallStatus::InProgress
    );
    if let Some(command) = object
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|command| !command.is_empty())
    {
        let first_line = command.lines().next().unwrap_or(command);
        let label = format!("$ {}", kiro_truncate(first_line, 96)).into();
        let summary = kiro_exit_code(tool)
            .filter(|code| *code != 0)
            .map(|code| format!("exit {code}").into());
        let output = kiro_command_output(tool);
        return Some(KiroToolView {
            kind: KiroToolKind::Command,
            label,
            summary,
            command: Some(command.to_string()),
            output,
            lines: Vec::new(),
            line_start: 1,
            text: None,
        });
    }
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())?;
    let tool_name = tool.tool_name.as_deref().unwrap_or_default().to_lowercase();
    let title = tool.title.to_lowercase();
    let is_read =
        tool.kind == ToolKind::Read || tool_name.contains("read") || title.contains("read");
    let is_write = tool_name.contains("write")
        || title.contains("write")
        || tool_name.contains("create")
        || title.contains("create");
    let is_edit =
        tool.kind == ToolKind::Edit || tool_name.contains("edit") || title.contains("edit");
    let file_name = kiro_file_name(path);
    if is_read && !is_write && !is_edit {
        let verb = if done { "Read" } else { "Reading" };
        let lines = kiro_read_lines(tool);
        let line_start = kiro_number(&input, &["offset"])
            .map(|offset| usize::try_from(offset).unwrap_or(1).max(1))
            .unwrap_or(1);
        return Some(KiroToolView {
            kind: KiroToolKind::Read,
            label: format!("{verb} {file_name}").into(),
            summary: kiro_range_summary(&input),
            command: None,
            output: None,
            lines,
            line_start,
            text: None,
        });
    }
    if is_write || is_edit || object.contains_key("text") || !tool.diffs.is_empty() {
        let write = is_write
            || (!is_edit
                && tool
                    .diffs
                    .first()
                    .is_some_and(|diff| diff.file.old_text.is_none()));
        let kind = if write {
            KiroToolKind::Write
        } else {
            KiroToolKind::Edit
        };
        let verb = match (kind, done) {
            (KiroToolKind::Write, true) => "Wrote",
            (KiroToolKind::Write, false) => "Writing",
            (KiroToolKind::Edit, true) => "Edited",
            _ => "Editing",
        };
        let text = object
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                object
                    .get("content")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        let summary = text
            .as_ref()
            .map(|text| kiro_line_count_summary(text.lines().count()));
        return Some(KiroToolView {
            kind,
            label: format!("{verb} {file_name}").into(),
            summary,
            command: None,
            output: None,
            lines: Vec::new(),
            line_start: 1,
            text,
        });
    }
    None
}

fn kiro_tool_has_details(view: &KiroToolView, tool: &ToolEntry) -> bool {
    match view.kind {
        KiroToolKind::Command => view.command.is_some() || view.output.is_some(),
        KiroToolKind::Read => !view.lines.is_empty(),
        KiroToolKind::Write | KiroToolKind::Edit => {
            !tool.diffs.is_empty() || view.text.is_some() || tool.output.is_some()
        }
    }
}

fn code_panel(cx: &App) -> Div {
    let colors = cx.theme().colors();
    v_flex()
        .w_full()
        .min_w_0()
        .max_h(px(360.))
        .p_3()
        .gap_1()
        .rounded_md()
        .bg(colors.editor_background.opacity(0.7))
        .font_buffer(cx)
        .text_size(px(13.))
        .line_height(relative(1.45))
        .overflow_hidden()
}

fn render_numbered_code(lines: &[String], start_line: usize, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let hidden = lines.len().saturating_sub(MAX_SHOWN_LINES);
    let shown_count = lines.len().saturating_sub(hidden);
    let last_number = start_line.saturating_add(shown_count.saturating_sub(1));
    let gutter = last_number.to_string().len();
    code_panel(cx)
        .children(
            lines
                .iter()
                .take(MAX_SHOWN_LINES)
                .enumerate()
                .map(|(offset, line)| {
                    let number = start_line.saturating_add(offset);
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .flex_none()
                                .text_color(colors.text_placeholder)
                                .child(format!("{number:>gutter$}")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .text_color(colors.text_muted)
                                .child(line.clone()),
                        )
                }),
        )
        .when(hidden > 0, |this| {
            this.child(
                div()
                    .text_color(colors.text_placeholder)
                    .child(format!("… {hidden} more lines")),
            )
        })
        .into_any_element()
}

fn render_kiro_tool_body(view: &KiroToolView, cx: &App) -> Option<AnyElement> {
    let colors = cx.theme().colors();
    match view.kind {
        KiroToolKind::Command => {
            let command = view.command.clone()?;
            let mut panel = code_panel(cx)
                .debug_selector(|| "kiro-command-body".into())
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_start()
                        .gap_1()
                        .child(div().flex_none().text_color(colors.text_accent).child("$"))
                        .child(div().flex_1().min_w_0().child(command)),
                );
            if let Some(output) = view.output.clone() {
                panel = panel.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(colors.text_muted)
                        .child(output),
                );
            }
            Some(panel.into_any_element())
        }
        KiroToolKind::Read => {
            if view.lines.is_empty() {
                return None;
            }
            Some(
                div()
                    .debug_selector(|| "kiro-read-body".into())
                    .w_full()
                    .min_w_0()
                    .child(render_numbered_code(&view.lines, view.line_start, cx))
                    .into_any_element(),
            )
        }
        KiroToolKind::Write | KiroToolKind::Edit => None,
    }
}

pub(crate) fn render_kiro_tool_details(
    view: &KiroToolView,
    tool: &ToolEntry,
    prefix: SharedString,
    cx: &App,
) -> Vec<AnyElement> {
    let mut elements = Vec::new();
    if let Some(body) = render_kiro_tool_body(view, cx) {
        elements.push(body);
    }
    for (diff_index, diff) in tool.diffs.iter().enumerate() {
        elements.push(render_diff_card(
            format!("{prefix}-diff-{diff_index}"),
            &diff.lines,
            cx,
        ));
    }
    if matches!(view.kind, KiroToolKind::Write | KiroToolKind::Edit) {
        if tool.diffs.is_empty()
            && let Some(text) = view.text.as_deref()
        {
            let lines = text.lines().map(str::to_string).collect::<Vec<_>>();
            elements.push(
                div()
                    .debug_selector(|| "kiro-write-body".into())
                    .w_full()
                    .min_w_0()
                    .child(render_numbered_code(&lines, 1, cx))
                    .into_any_element(),
            );
        }
        if let Some(output) = tool
            .output
            .as_deref()
            .filter(|output| !output.trim().is_empty())
        {
            elements.push(render_output(output, cx));
        }
    }
    elements
}

fn render_subagent_tool_rows(
    index: usize,
    id: &SharedString,
    tools: &[SharedString],
) -> Vec<AnyElement> {
    tools
        .iter()
        .enumerate()
        .map(|(tool_index, tool)| {
            let selector = format!("thread-subagent-tool-{index}-{id}-{tool_index}");
            h_flex()
                .debug_selector(move || selector)
                .w_full()
                .min_w_0()
                .gap_2()
                .child(
                    Icon::new(IconName::ToolHammer)
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(tool.clone())
                        .flex_1()
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .into_any_element()
        })
        .collect()
}

pub(crate) fn format_rate(rate: f64) -> String {
    if !rate.is_finite() || rate <= 0. {
        return "0 tok/s".to_string();
    }
    if rate >= 999.5 {
        format!("{} tok/s", format_tokens(rate.round() as u64))
    } else if rate >= 100. {
        format!("{rate:.0} tok/s")
    } else {
        format!("{rate:.1} tok/s")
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
        // From 999,500 on, thousands would round up to "1000K".
        1_000..999_500 => scaled(tokens as f64 / 1_000., "K"),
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
        if let Some(duration) = subagent.duration {
            let seconds = duration.as_secs_f64();
            if seconds > 0. {
                parts.push(format_rate(subagent.tokens as f64 / seconds));
            }
        }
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

/// The selection `step` rows away in a list of `count`, wrapping around at
/// either end.
pub(crate) fn mention_index_is_fresh(built: Option<Instant>, now: Instant) -> bool {
    built.is_some_and(|built| now.saturating_duration_since(built) < MENTION_INDEX_LIFETIME)
}

pub(crate) fn stepped_selection(selected: usize, step: isize, count: usize) -> usize {
    let Ok(count) = isize::try_from(count) else {
        return 0;
    };
    if count == 0 {
        return 0;
    }
    let selected = isize::try_from(selected).unwrap_or(0);
    usize::try_from(selected.saturating_add(step).rem_euclid(count)).unwrap_or(0)
}

/// What accepting `item` puts in the composer in place of what was typed.
pub(crate) fn suggestion_text(item: &Suggestion) -> String {
    match item {
        Suggestion::Command(command) => format!("{} ", command.invocation()),
        Suggestion::File { path, .. } => mentions::mention_text(path),
        Suggestion::Model { value, .. } => format!("^{value} "),
    }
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
    fn small_token_counts_are_exact() {
        assert_eq!(format_tokens(0), "0");
        assert_eq!(format_tokens(1), "1");
        assert_eq!(format_tokens(999), "999");
    }

    #[test]
    fn thousands_keep_one_decimal_below_ten() {
        assert_eq!(format_tokens(1_000), "1K");
        assert_eq!(format_tokens(1_049), "1K");
        assert_eq!(format_tokens(1_050), "1.1K");
        assert_eq!(format_tokens(9_940), "9.9K");
        assert_eq!(format_tokens(9_960), "10K");
        assert_eq!(format_tokens(10_000), "10K");
        assert_eq!(format_tokens(999_499), "999K");
    }

    #[test]
    fn token_counts_never_read_a_thousand_thousands() {
        assert_eq!(format_tokens(999_500), "1M");
        assert_eq!(format_tokens(999_999), "1M");
        assert_eq!(format_tokens(1_000_000), "1M");
    }

    #[test]
    fn millions_keep_one_decimal_below_ten() {
        assert_eq!(format_tokens(1_500_000), "1.5M");
        assert_eq!(format_tokens(12_000_000), "12M");
        assert_eq!(format_tokens(u64::MAX), "18446744073710M");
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
            "12 tools · 18K tok · 400 tok/s · 41% ctx · $0.03 · 45s"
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

    use std::path::PathBuf;

    #[test]
    fn the_mention_index_is_fresh_for_twenty_seconds() {
        let built = Instant::now();
        assert!(!mention_index_is_fresh(None, built));
        assert!(mention_index_is_fresh(Some(built), built));
        assert!(mention_index_is_fresh(
            Some(built),
            built + MENTION_INDEX_LIFETIME - Duration::from_millis(1)
        ));
        assert!(!mention_index_is_fresh(
            Some(built),
            built + MENTION_INDEX_LIFETIME
        ));
        assert!(
            mention_index_is_fresh(Some(built + Duration::from_secs(5)), built),
            "a clock that goes back keeps the index"
        );
    }

    #[test]
    fn costs_keep_cents_or_tenths_of_cents() {
        assert_eq!(format_cost(0.), "$0.000");
        assert_eq!(format_cost(0.0099), "$0.010");
        assert_eq!(format_cost(0.01), "$0.01");
        assert_eq!(format_cost(1.5), "$1.50");
        assert_eq!(format_cost(1234.567), "$1234.57");
    }

    #[test]
    fn credits_are_plural_except_for_one() {
        assert_eq!(format_credits(0.), "0.00 credits");
        assert_eq!(format_credits(0.996), "1 credit");
        assert_eq!(format_credits(1.004), "1 credit");
        assert_eq!(format_credits(1.006), "1.01 credits");
        assert_eq!(format_credits(2.), "2.00 credits");
    }

    #[test]
    fn durations_read_in_seconds_then_minutes() {
        assert_eq!(format_duration(Duration::ZERO), "0s");
        assert_eq!(format_duration(Duration::from_millis(999)), "0s");
        assert_eq!(format_duration(Duration::from_secs(59)), "59s");
        assert_eq!(format_duration(Duration::from_secs(60)), "1m 0s");
        assert_eq!(format_duration(Duration::from_secs(61)), "1m 1s");
        assert_eq!(format_duration(Duration::from_secs(3_661)), "61m 1s");
    }

    #[test]
    fn a_turn_without_usage_shows_only_its_time() {
        let stats = TurnStats {
            duration: Duration::from_millis(1_240),
            ..TurnStats::default()
        };
        assert_eq!(turn_summary(&stats), "1.2s");
    }

    #[test]
    fn a_turn_shows_tokens_only_with_both_directions() {
        let stats = TurnStats {
            duration: Duration::from_secs(2),
            input_tokens: Some(1_000),
            ..TurnStats::default()
        };
        assert_eq!(turn_summary(&stats), "2.0s");
    }

    #[test]
    fn a_turn_leaves_out_zero_cache_reads() {
        let stats = TurnStats {
            duration: Duration::from_secs(1),
            input_tokens: Some(10),
            output_tokens: Some(0),
            cached_read_tokens: Some(0),
            ..TurnStats::default()
        };
        assert_eq!(turn_summary(&stats), "1.0s · ↓10 ↑0");
    }

    #[test]
    fn a_kiro_turn_shows_its_credits() {
        let stats = TurnStats {
            duration: Duration::from_secs(3),
            credits: Some(0.5),
            ..TurnStats::default()
        };
        assert_eq!(turn_summary(&stats), "3.0s · 0.50 credits this turn");
    }

    fn quiet_subagent() -> Subagent {
        Subagent {
            id: "0".into(),
            agent: "scout".into(),
            task: "".into(),
            status: crate::thread::SubagentStatus::Running,
            activity: None,
            recent_tools: Vec::new(),
            tool_count: 0,
            tokens: 0,
            context: None,
            cost: None,
            duration: None,
            model: None,
            thinking: None,
            role: None,
            model_is_fallback: false,
            output: None,
        }
    }

    #[test]
    fn a_subagent_that_did_nothing_has_no_stats() {
        assert_eq!(subagent_stats(&quiet_subagent()), "");
    }

    #[test]
    fn a_subagent_with_one_tool_says_so() {
        let subagent = Subagent {
            tool_count: 1,
            cost: Some(0.),
            ..quiet_subagent()
        };
        assert_eq!(subagent_stats(&subagent), "1 tool");
    }

    #[test]
    fn a_subagents_model_line_lists_what_it_knows() {
        let subagent = Subagent {
            model: Some("a/b".into()),
            model_is_fallback: true,
            ..quiet_subagent()
        };
        assert_eq!(
            subagent_model_line(&subagent).as_deref(),
            Some("a/b · fallback")
        );
        let plain = Subagent {
            model: Some("a/b".into()),
            ..quiet_subagent()
        };
        assert_eq!(subagent_model_line(&plain).as_deref(), Some("a/b"));
    }

    #[test]
    fn one_changed_file_is_singular() {
        assert_eq!(files_changed_label(0), "0 Files Changed");
        assert_eq!(files_changed_label(1), "1 File Changed");
        assert_eq!(files_changed_label(2), "2 Files Changed");
    }

    #[test]
    fn paths_are_shown_relative_to_the_session_folder() {
        assert_eq!(
            relative_path(Path::new("/code/app/src/a.rs"), Path::new("/code/app")),
            "src/a.rs"
        );
        assert_eq!(
            relative_path(Path::new("/other/b.rs"), Path::new("/code/app")),
            "/other/b.rs"
        );
        assert_eq!(
            relative_path(Path::new("/code/app"), Path::new("/code/app")),
            ""
        );
        assert_eq!(
            relative_path(Path::new("/code/application/x"), Path::new("/code/app")),
            "/code/application/x"
        );
        assert_eq!(
            relative_path(Path::new("/код/файл.rs"), Path::new("/код")),
            "файл.rs"
        );
    }

    #[test]
    fn total_counts_add_every_diff() {
        assert_eq!(total_counts(&[]), (0, 0));
        let diff = |old_text: &str, new_text: &str| {
            ComputedDiff::new(crate::thread::FileDiff {
                path: PathBuf::from("/a"),
                old_text: Some(old_text.into()),
                new_text: new_text.into(),
            })
        };
        assert_eq!(
            total_counts(&[diff("a\n", "b\nc\n"), diff("", "x\n")]),
            (3, 1)
        );
    }

    #[test]
    fn quota_colours_warn_past_half_and_alarm_near_the_limit() {
        assert_eq!(quota_color(0.), Color::Muted);
        assert_eq!(quota_color(49.9), Color::Muted);
        assert_eq!(quota_color(50.), Color::Warning);
        assert_eq!(quota_color(79.9), Color::Warning);
        assert_eq!(quota_color(80.), Color::Error);
        assert_eq!(quota_color(150.), Color::Error);
        assert_eq!(quota_color(f32::NAN), Color::Muted);
    }

    #[test]
    fn each_tool_kind_has_its_icon() {
        assert_eq!(tool_icon(ToolKind::Read), IconName::Eye);
        assert_eq!(tool_icon(ToolKind::Edit), IconName::ToolPencil);
        assert_eq!(tool_icon(ToolKind::Move), IconName::ToolPencil);
        assert_eq!(tool_icon(ToolKind::Delete), IconName::ToolDeleteFile);
        assert_eq!(tool_icon(ToolKind::Search), IconName::ToolSearch);
        assert_eq!(tool_icon(ToolKind::Execute), IconName::ToolTerminal);
        assert_eq!(tool_icon(ToolKind::Think), IconName::ToolThink);
        assert_eq!(tool_icon(ToolKind::Fetch), IconName::ToolWeb);
        assert_eq!(tool_icon(ToolKind::Other), IconName::ToolHammer);
    }

    fn labelled_tool(kind: ToolKind, status: ToolCallStatus, paths: &[&str]) -> ToolEntry {
        ToolEntry {
            id: "t".into(),
            title: "Agent title".into(),
            kind,
            status,
            paths: paths.iter().map(PathBuf::from).collect(),
            diffs: Vec::new(),
            output: None,
            raw_output: None,
            raw_input: None,
            tool_name: None,
        }
    }

    #[test]
    fn a_finished_file_tool_names_its_files() {
        let tool = labelled_tool(
            ToolKind::Read,
            ToolCallStatus::Completed,
            &["/a/x.rs", "/b/y.rs"],
        );
        assert_eq!(tool_label(&tool).as_ref(), "Read x.rs, y.rs");
        let edit = labelled_tool(ToolKind::Edit, ToolCallStatus::Completed, &["/a/x.rs"]);
        assert_eq!(tool_label(&edit).as_ref(), "Edited x.rs");
        let delete = labelled_tool(ToolKind::Delete, ToolCallStatus::Completed, &["/a/x.rs"]);
        assert_eq!(tool_label(&delete).as_ref(), "Deleted x.rs");
        let moved = labelled_tool(ToolKind::Move, ToolCallStatus::Completed, &["/a/x.rs"]);
        assert_eq!(tool_label(&moved).as_ref(), "Moved x.rs");
    }

    #[test]
    fn a_file_named_twice_is_listed_once() {
        let tool = labelled_tool(
            ToolKind::Read,
            ToolCallStatus::Completed,
            &["/a/x.rs", "/b/x.rs"],
        );
        assert_eq!(tool_label(&tool).as_ref(), "Read x.rs");
    }

    #[test]
    fn a_diff_names_its_file_too() {
        let mut tool = labelled_tool(ToolKind::Edit, ToolCallStatus::Completed, &[]);
        tool.diffs.push(ComputedDiff::new(crate::thread::FileDiff {
            path: PathBuf::from("/a/z.rs"),
            old_text: None,
            new_text: "x\n".into(),
        }));
        assert_eq!(tool_label(&tool).as_ref(), "Edited z.rs");
    }

    #[test]
    fn unfinished_or_fileless_tools_keep_the_agents_title() {
        for status in [
            ToolCallStatus::Pending,
            ToolCallStatus::InProgress,
            ToolCallStatus::Failed,
        ] {
            let tool = labelled_tool(ToolKind::Read, status, &["/a/x.rs"]);
            assert_eq!(tool_label(&tool).as_ref(), "Agent title", "{status:?}");
        }
        let fileless = labelled_tool(ToolKind::Read, ToolCallStatus::Completed, &[]);
        assert_eq!(tool_label(&fileless).as_ref(), "Agent title");
        let search = labelled_tool(ToolKind::Search, ToolCallStatus::Completed, &["/a/x.rs"]);
        assert_eq!(tool_label(&search).as_ref(), "Agent title");
    }

    #[test]
    fn a_finished_command_says_it_ran() {
        let tool = labelled_tool(ToolKind::Execute, ToolCallStatus::Completed, &[]);
        assert_eq!(tool_label(&tool).as_ref(), "Ran Agent title");
        let running = labelled_tool(ToolKind::Execute, ToolCallStatus::InProgress, &[]);
        assert_eq!(tool_label(&running).as_ref(), "Agent title");
    }

    #[test]
    fn commands_match_without_regard_to_case() {
        let commands = vec![command("Compact"), command("model")];
        assert_eq!(names(commands_matching("/COMP", &commands)), ["Compact"]);
        assert_eq!(
            names(commands_matching("/", &commands)),
            ["Compact", "model"]
        );
    }

    #[test]
    fn skills_and_commands_are_offered_apart() {
        let commands = vec![command("review"), command("$review")];
        assert_eq!(names(commands_matching("/rev", &commands)), ["review"]);
        assert_eq!(names(commands_matching("$", &commands)), ["$review"]);
    }

    #[test]
    fn any_whitespace_closes_the_command_list() {
        let commands = vec![command("model")];
        for text in ["/model ", "/mo\tdel", "/model\n", " /model"] {
            assert!(commands_matching(text, &commands).is_empty(), "{text:?}");
        }
        assert!(commands_matching("", &commands).is_empty());
    }

    #[test]
    fn commands_keep_the_agents_order_within_each_rank() {
        let commands = vec![
            command("zeta-model"),
            command("model-b"),
            command("model-a"),
            command("amodel"),
        ];
        assert_eq!(
            names(commands_matching("/model", &commands)),
            ["model-b", "model-a", "zeta-model", "amodel"]
        );
    }

    #[test]
    fn unicode_command_names_match() {
        let commands = vec![command("ревью")];
        assert_eq!(names(commands_matching("/РЕВ", &commands)), ["ревью"]);
    }

    #[test]
    fn model_tags_are_capped() {
        let option = ThreadOption {
            id: "model".into(),
            name: "Model".into(),
            category: crate::thread::OptionCategory::Model,
            current: "".into(),
            choices: (0..200)
                .map(|index| crate::thread::OptionChoice {
                    value: format!("p/m{index}").into(),
                    name: format!("M{index}").into(),
                    description: None,
                    group: None,
                })
                .collect(),
            source: crate::thread::OptionSource::ConfigOption,
        };
        assert_eq!(model_tags(Some(&option), "").len(), MAX_MODEL_SUGGESTIONS);
    }

    #[test]
    fn keyword_highlights_paint_each_letter_its_colour() {
        let letters = keywords::keyword_letters(Harness::ClaudeCode, "ultrathink");
        let highlights = keyword_highlights(letters.clone());
        assert_eq!(highlights.len(), letters.len());
        for ((range, style), letter) in highlights.iter().zip(&letters) {
            assert_eq!(*range, letter.range);
            assert_eq!(style.color, Some(letter.color));
        }
        assert!(keyword_highlights(Vec::new()).is_empty());
    }

    #[test]
    fn each_keyword_colour_gets_its_own_highlight_layer() {
        assert_ne!(keyword_highlight_key(0), keyword_highlight_key(1));
        assert_eq!(keyword_highlight_key(3), keyword_highlight_key(3));
    }

    #[test]
    fn the_selection_wraps_around_the_list() {
        assert_eq!(stepped_selection(0, 1, 3), 1);
        assert_eq!(stepped_selection(2, 1, 3), 0);
        assert_eq!(stepped_selection(0, -1, 3), 2);
        assert_eq!(stepped_selection(1, -1, 3), 0);
        assert_eq!(stepped_selection(0, 7, 3), 1);
        assert_eq!(stepped_selection(0, -7, 3), 2);
    }

    #[test]
    fn an_empty_list_has_nothing_to_select() {
        assert_eq!(stepped_selection(0, 1, 0), 0);
        assert_eq!(stepped_selection(5, -1, 0), 0);
    }

    #[test]
    fn a_one_row_list_stays_on_its_row() {
        assert_eq!(stepped_selection(0, 1, 1), 0);
        assert_eq!(stepped_selection(0, -1, 1), 0);
    }

    #[test]
    fn a_stale_selection_past_the_end_wraps_into_the_list() {
        assert_eq!(stepped_selection(10, 1, 3), 2);
        assert_eq!(stepped_selection(usize::MAX, 1, 3), 1);
    }

    #[test]
    fn huge_steps_do_not_overflow() {
        assert!(stepped_selection(2, isize::MAX, 3) < 3);
        assert!(stepped_selection(0, isize::MIN, 3) < 3);
    }

    #[test]
    fn accepted_commands_are_followed_by_a_space() {
        assert_eq!(
            suggestion_text(&Suggestion::Command(command("compact"))),
            "/compact "
        );
        assert_eq!(
            suggestion_text(&Suggestion::Command(command("$review"))),
            "$review "
        );
    }

    #[test]
    fn accepted_files_are_mentions() {
        let file = |path: &str| Suggestion::File {
            path: path.to_string().into(),
            positions: vec![0],
        };
        assert_eq!(suggestion_text(&file("src/a.rs")), "@src/a.rs ");
        assert_eq!(suggestion_text(&file("my notes.md")), "@\"my notes.md\" ");
    }

    #[test]
    fn accepted_models_are_caret_tags() {
        let model = Suggestion::Model {
            value: "anthropic/claude".into(),
            name: "Claude".into(),
        };
        assert_eq!(suggestion_text(&model), "^anthropic/claude ");
    }
}
