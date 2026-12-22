//! The transcript of a session: one row per entry, of which only those on screen are drawn. It is
//! a view of its own, drawn again only when the transcript or how it is shown changed.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, ClipboardItem, Context, ElementId, Entity, EntityId, FollowMode, FontWeight,
    HighlightStyle, ListAlignment, ListOffset, ListState, Pixels, Rems, SharedString, StyledText,
    Subscription, Window, list, px, rems,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use theme::ActiveTheme as _;
use ui::{
    GLASS_RADIUS_LARGE, GLASS_RADIUS_SMALL, GLASS_RADIUS_XSMALL, VisibleOnHover as _,
    WithScrollbar as _, prelude::*, right_click_menu,
};

use super::{
    TIMELINE_WIDTH,
    code_blocks::{MAX_SHOWN_LINES, PreparedOutput, copy_button, copyable, render_output},
    format::{format_duration, subagent_model_line, subagent_stats},
    links, named,
    permission_prompts::PermissionPrompts,
    pulse::Pulses,
    tool_body::{PreparedSubagent, ToolCache},
    turn::prompt_before,
};
use crate::{
    RetrySession,
    harness::Harness,
    text_style::{AgentText, StyledAgentText as _, markdown_style},
    thread::{
        AgentThread, SubagentStatus, ThreadEntry, ThreadStatus,
        keywords::{self, KeywordLetter},
    },
};

/// How far past the screen the timeline lays out rows, so scrolling a little
/// shows rows that are ready.
const TIMELINE_OVERDRAW: f32 = 1000.;
/// Room for the scrollbar's track, over the margin beside the rows.
const SCROLLBAR_WIDTH: Pixels = px(14.);
/// How much of a thought shows while it is being written.
const THOUGHT_PREVIEW_HEIGHT: Rems = rems(12.);
/// How much of the visible height a page key scrolls by.
const SCROLLED_PAGE_FRACTION: f32 = 0.9;

/// What can be opened in the transcript, named so that it stays open when the entries around it
/// change.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum EntryKey {
    Tool(SharedString),
    Thought {
        started: Instant,
        /// Thoughts of a replayed session can start at the same instant.
        ordinal: usize,
    },
    /// A subagent reported by one of the session's tool calls.
    Subagent {
        tool: SharedString,
        subagent: SharedString,
    },
    /// A subagent that runs as a session of its own.
    ChildSession(SharedString),
}

pub(crate) struct Timeline {
    pub(super) thread: Entity<AgentThread>,
    /// One row per thread entry, then a row for how the session started or ended and what it
    /// changed.
    pub(crate) list: ListState,
    /// Whether the user left an entry open or closed, for those that were clicked. The others are
    /// open only while they matter.
    disclosed: HashMap<EntryKey, bool>,
    /// The finished thoughts that are or were open, as Markdown.
    pub(super) thoughts: HashMap<EntryKey, Entity<Markdown>>,
    pub(super) permission_prompts: Entity<PermissionPrompts>,
    pub(super) tools: ToolCache,
    pub(super) pulses: Pulses,
    /// The height at the end of the timeline that other views float over; its last row scrolls
    /// clear of it.
    bottom_inset: Rc<Cell<Pixels>>,
    /// The style of the answers, worked out once per drawing of the timeline.
    markdown_style: MarkdownStyle,
    thought_style: MarkdownStyle,
    /// Answers draw again once their text was parsed in the background.
    markdown_subscriptions: HashMap<EntityId, Subscription>,
    #[cfg(test)]
    pub(crate) renders: usize,
    _subscriptions: Vec<Subscription>,
}

impl Timeline {
    pub(super) fn new(
        thread: Entity<AgentThread>,
        bottom_inset: Rc<Cell<Pixels>>,
        pulses: Pulses,
        permission_prompts: Entity<PermissionPrompts>,
        cx: &mut Context<Self>,
    ) -> Self {
        let list = ListState::new(
            thread.read(cx).entries.len() + 1,
            ListAlignment::Top,
            px(TIMELINE_OVERDRAW),
        );
        list.set_follow_mode(FollowMode::Tail);
        let subscriptions = vec![
            cx.observe(&thread, |this, _, cx| {
                this.sync_rows(cx);
                cx.notify();
            }),
            cx.observe(&permission_prompts, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            thread,
            list,
            disclosed: HashMap::default(),
            thoughts: HashMap::default(),
            permission_prompts,
            tools: ToolCache::default(),
            pulses,
            bottom_inset,
            markdown_style: MarkdownStyle::default(),
            thought_style: MarkdownStyle::default(),
            markdown_subscriptions: HashMap::default(),
            #[cfg(test)]
            renders: 0,
            _subscriptions: subscriptions,
        };
        this.observe_answers(0, cx);
        this.sync_thoughts(0, cx);
        this
    }

    /// Adds rows for new entries. Rows on screen are measured again on every
    /// frame, so an entry that grew needs nothing here.
    fn sync_rows(&mut self, cx: &mut Context<Self>) {
        self.tools.thread_changed();
        let row_count = self.thread.read(cx).entries.len() + 1;
        let previous_row_count = self.list.item_count();
        if row_count < previous_row_count {
            // A cleared or resumed session: the rows are other entries now.
            self.list.reset(row_count);
            self.forget_missing_entries(cx);
            self.markdown_subscriptions.clear();
            self.observe_answers(0, cx);
            self.sync_thoughts(0, cx);
        } else {
            let end_row = previous_row_count.saturating_sub(1);
            if row_count > previous_row_count {
                self.list
                    .splice(end_row..end_row, row_count - previous_row_count);
            }
            let first_changed = end_row.saturating_sub(1);
            self.observe_answers(first_changed, cx);
            self.sync_thoughts(first_changed, cx);
        }
    }

    fn forget_missing_entries(&mut self, cx: &App) {
        let thread = self.thread.read(cx);
        let tools = thread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                ThreadEntry::Tool(tool) => Some(&tool.id),
                _ => None,
            })
            .collect::<HashSet<_>>();
        self.tools.retain(&tools);
        let is_present = |key: &EntryKey| {
            match key {
            EntryKey::Tool(tool) | EntryKey::Subagent { tool, .. } => tools.contains(tool),
            EntryKey::Thought { started, .. } => thread.entries.iter().any(|entry| {
                matches!(entry, ThreadEntry::Thought { started: other, .. } if other == started)
            }),
            EntryKey::ChildSession(id) => thread.children.get(id).is_some(),
        }
        };
        self.disclosed.retain(|key, _| is_present(key));
        self.thoughts.retain(|key, _| is_present(key));
    }

    fn observe_answers(&mut self, first_entry: usize, cx: &mut Context<Self>) {
        let answers = self
            .thread
            .read(cx)
            .entries
            .iter()
            .skip(first_entry)
            .filter_map(|entry| match entry {
                ThreadEntry::Assistant { markdown, .. } => Some(markdown.clone()),
                _ => None,
            })
            .filter(|markdown| {
                !self
                    .markdown_subscriptions
                    .contains_key(&markdown.entity_id())
            })
            .collect::<Vec<Entity<Markdown>>>();
        for markdown in answers {
            self.observe_markdown(&markdown, cx);
        }
    }

    fn observe_markdown(&mut self, markdown: &Entity<Markdown>, cx: &mut Context<Self>) {
        let subscription = cx.observe(markdown, |this, markdown, cx| {
            this.remeasure_answer(&markdown, cx);
            cx.notify();
        });
        self.markdown_subscriptions
            .insert(markdown.entity_id(), subscription);
    }

    /// Text is parsed in the background, so a row laid out before that is not as high as it gets.
    /// Those above the screen are not laid out again by themselves, and would make the
    /// transcript jump once they scroll in.
    fn remeasure_answer(&self, parsed: &Entity<Markdown>, cx: &App) {
        let first_shown = self.list.logical_scroll_top().item_ix;
        let row = self
            .thread
            .read(cx)
            .entries
            .iter()
            .take(first_shown)
            .rposition(|entry| {
                matches!(entry, ThreadEntry::Assistant { markdown, .. } if markdown == parsed)
            });
        if let Some(row) = row {
            self.list.remeasure_items(row..row + 1);
        }
    }

    /// Prepares the Markdown of the thoughts from `first_entry` on that are open and finished.
    /// A running thought shows as plain text: parsing it again for every chunk would draw every
    /// view of every window along with it.
    fn sync_thoughts(&mut self, first_entry: usize, cx: &mut Context<Self>) {
        let opened = self
            .thread
            .read(cx)
            .entries
            .iter()
            .enumerate()
            .skip(first_entry)
            .filter_map(|(index, entry)| match entry {
                ThreadEntry::Thought {
                    text,
                    duration: Some(_),
                    ..
                } => {
                    let key = self.entry_key(index, cx)?;
                    (self.is_expanded(&key, false) && !self.thoughts.contains_key(&key))
                        .then(|| (key, text.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        for (key, text) in opened {
            let markdown = cx.new(|cx| Markdown::new(text.into(), None, None, cx));
            self.observe_markdown(&markdown, cx);
            self.thoughts.insert(key, markdown);
        }
    }

    /// Goes to the end of the transcript and stays there as it grows.
    pub(super) fn follow_end(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// Whether the end of the transcript is out of sight because the user scrolled back. Rows
    /// below the screen may not have been measured yet, which also says that they are below it.
    pub(super) fn is_scrolled_back(&self) -> bool {
        if self.list.is_following_tail() {
            return false;
        }
        let viewport = self.list.viewport_bounds();
        let last_row = self.list.item_count().saturating_sub(1);
        if viewport.size.height <= px(0.) || self.list.logical_scroll_top().item_ix > last_row {
            return false;
        }
        let visible_bottom = viewport.bottom() - self.bottom_inset.get();
        self.list
            .bounds_for_item(last_row)
            .is_none_or(|bounds| bounds.bottom() > visible_bottom + px(1.))
    }

    /// Puts the top of `row` at the top of the screen.
    pub(super) fn scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    pub(super) fn scroll_to_tool(&mut self, id: &str, cx: &mut Context<Self>) {
        let row = self
            .thread
            .read(cx)
            .entries
            .iter()
            .position(|entry| matches!(entry, ThreadEntry::Tool(tool) if tool.id == id));
        if let Some(row) = row {
            self.scroll_to_row(row, cx);
        }
    }

    pub(super) fn scroll_lines(&mut self, lines: f32, window: &Window, cx: &mut Context<Self>) {
        self.scroll_by(window.line_height() * lines, cx);
    }

    /// Scrolls by most of what is in sight, so that the last lines read stay as a hold.
    pub(super) fn scroll_pages(&mut self, pages: f32, cx: &mut Context<Self>) {
        let height = self.list.viewport_bounds().size.height - self.bottom_inset.get();
        self.scroll_by(height * SCROLLED_PAGE_FRACTION * pages, cx);
    }

    fn scroll_by(&mut self, distance: Pixels, cx: &mut Context<Self>) {
        let offset = -self.list.scroll_px_offset_for_scrollbar().y;
        let end = self.list.max_offset_for_scrollbar().y;
        if distance > px(0.) && offset + distance >= end && self.all_rows_are_measured() {
            self.follow_end(cx);
        } else {
            self.list.scroll_by(distance);
            cx.notify();
        }
    }

    /// Whether the end of the transcript is known; rows far below the screen are not laid out.
    fn all_rows_are_measured(&self) -> bool {
        self.list
            .bounds_for_item(self.list.item_count().saturating_sub(1))
            .is_some()
    }

    /// Goes to the message before the screen's first line, or to the start of the one in sight.
    pub(super) fn scroll_to_previous_prompt(&mut self, cx: &mut Context<Self>) {
        let top = self.list.logical_scroll_top();
        let end = if top.offset_in_item > px(0.) {
            top.item_ix + 1
        } else {
            top.item_ix
        };
        let row = prompt_before(&self.thread.read(cx).entries, end).unwrap_or(0);
        self.scroll_to_row(row, cx);
    }

    /// Goes to the next message, or to the end after the last one.
    pub(super) fn scroll_to_next_prompt(&mut self, cx: &mut Context<Self>) {
        let first = self.list.logical_scroll_top().item_ix + 1;
        let row = self
            .thread
            .read(cx)
            .entries
            .iter()
            .skip(first)
            .position(|entry| matches!(entry, ThreadEntry::User { .. }));
        match row {
            Some(row) => self.scroll_to_row(first + row, cx),
            None => self.follow_end(cx),
        }
    }

    /// Draws the clocks of running thoughts and subagents again.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let has_clock = thread.children.any_running()
            || thread
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Thought { duration: None, .. }));
        if has_clock {
            cx.notify();
        }
    }

    /// Whether an entry is open: as the user left it, or else as `open_at_first` says.
    pub(super) fn is_expanded(&self, key: &EntryKey, open_at_first: bool) -> bool {
        self.disclosed.get(key).copied().unwrap_or(open_at_first)
    }

    pub(super) fn toggle(&mut self, key: &EntryKey, is_open: bool, cx: &mut Context<Self>) {
        self.disclosed.insert(key.clone(), !is_open);
        if matches!(key, EntryKey::Thought { .. }) {
            self.sync_thoughts(0, cx);
        }
        cx.notify();
    }

    #[cfg(test)]
    fn is_thought_running(&self, index: usize, cx: &App) -> bool {
        matches!(
            self.thread.read(cx).entries.get(index),
            Some(ThreadEntry::Thought { duration: None, .. })
        )
    }

    /// The key of the entry at `index`, when it can be opened.
    pub(crate) fn entry_key(&self, index: usize, cx: &App) -> Option<EntryKey> {
        let entries = &self.thread.read(cx).entries;
        match entries.get(index)? {
            ThreadEntry::Tool(tool) => Some(EntryKey::Tool(tool.id.clone())),
            ThreadEntry::Thought { started, .. } => {
                let ordinal = entries
                    .iter()
                    .take(index)
                    .filter(|entry| {
                        matches!(entry, ThreadEntry::Thought { started: other, .. } if other == started)
                    })
                    .count();
                Some(EntryKey::Thought {
                    started: *started,
                    ordinal,
                })
            }
            ThreadEntry::Subagent(id) => Some(EntryKey::ChildSession(id.clone())),
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_) => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn toggle_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(key) = self.entry_key(index, cx) {
            let is_open = self.is_entry_expanded(index, cx);
            self.toggle(&key, is_open, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_entry_expanded(&self, index: usize, cx: &App) -> bool {
        self.entry_key(index, cx)
            .is_some_and(|key| self.is_expanded(&key, self.is_thought_running(index, cx)))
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
                .children(self.render_generating(cx))
                .children(self.render_last_turn_footer(cx))
                .into_any_element(),
        };
        let content = v_flex()
            .mx_auto()
            .w_full()
            .min_w_0()
            .max_w(px(TIMELINE_WIDTH))
            .px_6()
            .debug_selector(|| format!("timeline-row-content-{index}"))
            .map(|this| if index == 0 { this.pt_2() } else { this.pt_1() })
            .child(row);
        let timeline = cx.weak_entity();
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .debug_selector(|| format!("timeline-row-{index}"))
            .child(
                right_click_menu(("timeline-row-menu", index))
                    .trigger(move |_, _, _| content)
                    .maybe_menu(move |window, cx| {
                        timeline
                            .update(cx, |this, cx| this.row_menu(index, window, cx))
                            .ok()
                    }),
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
                    .agent_text(AgentText::Body, cx)
                    .text_color(colors.text)
                    .child(
                        StyledText::new(text.clone()).with_highlights(keyword_highlights(letters)),
                    )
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
                    .child(render_output(
                        format!("report-{index}"),
                        &PreparedOutput::new(text.clone().into(), MAX_SHOWN_LINES),
                        cx,
                    ))
                    .into_any_element()
            }
            ThreadEntry::Assistant { markdown, .. } => {
                let directory = self.thread.read(cx).directory.clone();
                let answer = MarkdownElement::new(markdown.clone(), self.markdown_style.clone())
                    .on_url_click(move |url, window, cx| links::open(&url, &directory, window, cx));
                let copied = markdown.downgrade();
                copyable(
                    format!("answer-{}", markdown.entity_id()),
                    div()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .py_1()
                        .child(answer),
                    move |cx| {
                        copied
                            .read_with(cx, |markdown, _| markdown.source().to_string())
                            .unwrap_or_default()
                    },
                    cx,
                )
                .into_any_element()
            }
            ThreadEntry::Thought {
                text,
                started,
                duration,
            } => self.render_thought(index, text, *started, *duration, cx),
            ThreadEntry::Tool(tool) => self.render_tool(index, tool, window, cx),
            ThreadEntry::Subagent(session_id) => {
                self.render_child_session(index, session_id, window, cx)
            }
            ThreadEntry::TurnEnd(stats) => self
                .render_turn_footer(index, Some(stats), cx)
                .unwrap_or_else(|| gpui::Empty.into_any_element()),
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
                        named(
                            format!("copy-notice-{index}"),
                            copy_button(("copy-notice", index), text.clone()),
                        )
                        .visible_on_hover(SharedString::from(format!("notice-{index}"))),
                    )
                })
                .into_any_element(),
        }
    }

    /// A thought: a line that opens it, and while it is being written its last lines.
    fn render_thought(
        &self,
        index: usize,
        text: &str,
        started: Instant,
        duration: Option<Duration>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let running = duration.is_none();
        let key = self.entry_key(index, cx);
        let opened_by_user = key
            .as_ref()
            .and_then(|key| self.disclosed.get(key).copied());
        let expanded = opened_by_user.unwrap_or(running);
        let is_preview = running && opened_by_user.is_none();
        let label: SharedString = match duration {
            Some(duration) => format!("Thought for {}", format_duration(duration)).into(),
            None => format!("Thinking… {}", format_duration(started.elapsed())).into(),
        };
        let icon = if running {
            self.pulses
                .icon(IconName::ToolThink, IconSize::Small, Color::Muted, cx)
                .into_any_element()
        } else {
            Icon::new(IconName::ToolThink)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element()
        };
        let body = expanded.then(|| {
            let parsed = key
                .as_ref()
                .and_then(|key| self.thoughts.get(key))
                .filter(|markdown| !markdown.read(cx).is_parsing());
            let thought = match parsed {
                Some(markdown) => {
                    MarkdownElement::new(markdown.clone(), self.thought_style.clone())
                        .into_any_element()
                }
                None => div()
                    .agent_text(AgentText::Secondary, cx)
                    .text_color(colors.text_muted)
                    .child(text.trim().to_string())
                    .into_any_element(),
            };
            div()
                .debug_selector(move || format!("thread-thought-body-{index}"))
                .relative()
                .w_full()
                .min_w_0()
                .ml(rems(0.4))
                .my_1()
                .pl_3p5()
                .border_l_1()
                .border_color(colors.border_variant)
                .when(is_preview, |this| {
                    // The end of the text stays in view, and what no longer fits leaves at
                    // the top.
                    this.flex()
                        .flex_col()
                        .justify_end()
                        .max_h(THOUGHT_PREVIEW_HEIGHT)
                        .overflow_hidden()
                })
                .child(div().flex_none().w_full().min_w_0().child(thought))
        });
        v_flex()
            .w_full()
            .min_w_0()
            .child(
                h_flex()
                    .id(SharedString::from(format!("thread-thought-{index}")))
                    .debug_selector(move || format!("thread-thought-{index}"))
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .py_1()
                    .rounded(GLASS_RADIUS_SMALL)
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .child(icon)
                    .child(
                        Label::new(label)
                            .size(LabelSize::Default)
                            .color(Color::Muted),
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
                        if let Some(key) = &key {
                            this.toggle(key, expanded, cx);
                        }
                    })),
            )
            .children(body)
            .into_any_element()
    }

    pub(super) fn render_subagent(
        &self,
        index: usize,
        tool: &SharedString,
        prepared: &PreparedSubagent,
        cx: &Context<Self>,
    ) -> AnyElement {
        let PreparedSubagent { subagent, output } = prepared;
        let colors = cx.theme().colors();
        let key = EntryKey::Subagent {
            tool: tool.clone(),
            subagent: subagent.id.clone(),
        };
        let expanded = self.is_expanded(&key, false);
        let output_id = format!("subagent-output-{tool}-{}", subagent.id);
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
        let element_id = SharedString::from(format!("subagent-{tool}-{}", subagent.id));
        let icon = if running {
            self.pulses
                .icon(icon, IconSize::Small, icon_color, cx)
                .into_any_element()
        } else {
            div()
                .flex_none()
                .child(Icon::new(icon).size(IconSize::Small).color(icon_color))
                .into_any_element()
        };
        let stats = subagent_stats(subagent);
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
                .when_some(subagent_model_line(subagent), |this, model| {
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
                .when_some(output.as_ref(), |this, output| {
                    this.child(
                        div()
                            .min_w_0()
                            .debug_selector(move || output_selector)
                            .child(render_output(output_id.clone(), output, cx)),
                    )
                })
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
        let collapsed_output = output
            .as_ref()
            .filter(|_| !expanded && subagent.status == SubagentStatus::Failed)
            .map(|output| render_output(output_id.clone(), output, cx));
        let name_selector = format!("thread-subagent-name-{index}-{}", subagent.id);
        let role_selector = format!("thread-subagent-role-{index}-{}", subagent.id);
        let model_selector = format!("thread-subagent-model-{index}-{}", subagent.id);
        let stats_selector = format!("thread-subagent-stats-{index}-{}", subagent.id);
        let header_selector = format!("thread-subagent-header-{index}-{}", subagent.id);
        let card_selector = format!("thread-subagent-{index}-{}", subagent.id);
        let has_task = !task.trim().is_empty();
        let has_stats = !stats.is_empty();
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
                v_flex()
                    .id(element_id)
                    .debug_selector(move || header_selector)
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .child(icon)
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .flex_wrap()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .debug_selector(move || name_selector)
                                            .child(
                                                Label::new(primary_name)
                                                    .size(LabelSize::Default)
                                                    .weight(FontWeight::SEMIBOLD)
                                                    .truncate(),
                                            ),
                                    )
                                    .when_some(role_badge, |this, role| {
                                        this.child(
                                            div()
                                                .min_w_0()
                                                .debug_selector(move || role_selector)
                                                .child(
                                                    Label::new(role)
                                                        .size(LabelSize::Small)
                                                        .color(Color::Accent)
                                                        .truncate(),
                                                ),
                                        )
                                    })
                                    .when_some(model_badge, |this, badge| {
                                        this.child(
                                            div()
                                                .min_w_0()
                                                .debug_selector(move || model_selector)
                                                .child(
                                                    Label::new(badge)
                                                        .size(LabelSize::Small)
                                                        .color(if subagent.model_is_fallback {
                                                            Color::Warning
                                                        } else {
                                                            Color::Accent
                                                        })
                                                        .truncate(),
                                                ),
                                        )
                                    }),
                            )
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(IconSize::Small)
                                .color(Color::Placeholder),
                            ),
                    )
                    .when(has_task || has_stats, |this| {
                        this.child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .flex_wrap()
                                .justify_between()
                                .gap_1()
                                .items_center()
                                .when(has_task, |this| {
                                    this.child(
                                        div().min_w_0().child(
                                            Label::new(task.clone())
                                                .size(LabelSize::Small)
                                                .color(Color::Muted)
                                                .truncate(),
                                        ),
                                    )
                                })
                                .when(has_stats, |this| {
                                    this.child(
                                        div()
                                            .min_w_0()
                                            .debug_selector(move || stats_selector)
                                            .child(
                                                Label::new(stats)
                                                    .size(LabelSize::Small)
                                                    .color(Color::Placeholder)
                                                    .truncate(),
                                            ),
                                    )
                                }),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, expanded, cx))),
            )
            .children(body)
            .children(collapsed_recent)
            .children(collapsed_output)
            .into_any_element()
    }

    fn render_start_state(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        match &thread.status {
            ThreadStatus::Starting => Some(self.render_starting(thread.harness, cx)),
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
                        div().flex_1().min_w_0().child(
                            Label::new(reason.clone())
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                    .child(retry_button())
                    .into_any_element(),
            ),
            ThreadStatus::Idle if thread.entries.is_empty() => Some(render_empty(thread.harness)),
            _ => None,
        }
    }

    /// The placeholder while the agent starts: a few lines where its first answer will be, breathing
    /// unless the user asked macOS to reduce motion.
    fn render_starting(&self, harness: Harness, cx: &App) -> AnyElement {
        let fill = cx.theme().colors().element_background;
        let lines = [0.92, 0.78, 0.55].into_iter().map(|width| {
            self.pulses
                .bar(fill, GLASS_RADIUS_XSMALL)
                .h(px(10.))
                .w(relative(width))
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
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        self.pulses.clear();
        self.permission_prompts.read(cx).forget_places();
        self.markdown_style = markdown_style(AgentText::Body, window, cx);
        self.thought_style = thought_style(window, cx);
        div()
            .id("thread-timeline")
            .debug_selector(|| "thread-timeline".into())
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this, index, window, cx| {
                        this.render_timeline_row(index, window, cx)
                    }),
                )
                .size_full()
                .min_w_0()
                .min_h_0()
                .pb(self.bottom_inset.get()),
            )
            .child(
                // Ends above the composer, which floats over the transcript.
                div()
                    .id("thread-scrollbar")
                    .debug_selector(|| "thread-scrollbar".into())
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom(self.bottom_inset.get())
                    .w(SCROLLBAR_WIDTH)
                    .vertical_scrollbar_for(&self.list, window, cx),
            )
    }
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
                .child(named(
                    "copy-failure",
                    Button::new("copy-failure", "Copy")
                        .label_size(LabelSize::Small)
                        .start_icon(Icon::new(IconName::Copy).size(IconSize::Small))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(reason.to_string()))
                        }),
                ))
                .child(retry_button()),
        )
        .into_any_element()
}

fn retry_button() -> impl IntoElement {
    named(
        "retry-session",
        Button::new("retry-session", "Retry")
            .style(ButtonStyle::Filled)
            .label_size(LabelSize::Small)
            .start_icon(Icon::new(IconName::RotateCw).size(IconSize::Small))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(RetrySession), cx)),
    )
}

/// The short note at the end of a tool call's line, such as how long a command took.
pub(super) fn tool_detail(detail: SharedString) -> AnyElement {
    Label::new(detail)
        .size(LabelSize::Small)
        .color(Color::Muted)
        .into_any_element()
}

pub(super) fn activity_line(
    id: impl Into<ElementId>,
    icon: AnyElement,
    label: SharedString,
    trailing: Option<AnyElement>,
    expanded: Option<bool>,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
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

/// Thoughts read as an aside: smaller and paler than an answer.
fn thought_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = markdown_style(AgentText::Secondary, window, cx);
    style.base_text_style.color = cx.theme().colors().text_muted;
    // Agents think in lines, not in paragraphs.
    style.soft_break_as_hard_break = true;
    style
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
