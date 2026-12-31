use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};

use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, Focusable as _, Render, Subscription, Task,
    Window,
};
use markdown::{
    Markdown,
    parser::{MarkdownEvent, MarkdownTag, MarkdownTagEnd},
};
use menu::Cancel;
use regex::Regex;
use ui::{
    CloseButton, CloseButtonSize, GLASS_RADIUS_SMALL, IconButton, IconName, Tooltip, prelude::*,
};
use ui_input::{ErasedEditorEvent, InputField};

use super::{
    named,
    timeline::{Timeline, TimelineEvent},
};

const REFRESH_DELAY: Duration = Duration::from_millis(300);
const FIND_BAR_WIDTH: Pixels = px(320.);
const FIND_BAR_HEIGHT: Pixels = px(40.);
const FIND_BAR_INSET: Pixels = px(5.);

/// The room at the top of the conversation while a match is active, so that a match in the first
/// message can scroll clear of the field that floats there: the bar, the inset it is placed
/// with, and a gap under it.
pub(super) const FIND_BAR_CLEARANCE: Pixels = px(56.);

#[derive(Clone)]
struct TextMatch {
    row: usize,
    markdown: Entity<Markdown>,
    range: Range<usize>,
}

struct Segment {
    rendered: Range<usize>,
    source: Range<usize>,
    equal: bool,
}

struct ShownText {
    text: String,
    segments: Vec<Segment>,
}

impl ShownText {
    fn from_parsed(parsed: &markdown::ParsedMarkdown) -> Self {
        let source = parsed.source();
        let mut text = String::new();
        let mut segments = Vec::new();
        let mut image_depth = 0usize;
        for (range, event) in parsed.events().iter() {
            match event {
                MarkdownEvent::Start(MarkdownTag::Image { .. }) => image_depth += 1,
                MarkdownEvent::End(MarkdownTagEnd::Image) => {
                    image_depth = image_depth.saturating_sub(1);
                }
                _ if image_depth > 0 => {}
                MarkdownEvent::Text | MarkdownEvent::Code | MarkdownEvent::Math { .. } => {
                    let chunk = source.get(range.clone()).unwrap_or_default();
                    push_segment(&mut text, &mut segments, chunk, range.clone());
                }
                MarkdownEvent::SubstitutedText(chunk) | MarkdownEvent::SubstitutedCode(chunk) => {
                    push_segment(&mut text, &mut segments, chunk.as_str(), range.clone());
                }
                MarkdownEvent::SoftBreak | MarkdownEvent::HardBreak => {
                    push_segment(&mut text, &mut segments, "\n", range.clone());
                }
                MarkdownEvent::RootEnd(_) => {
                    if !text.is_empty() && !text.ends_with('\n') {
                        push_segment(&mut text, &mut segments, "\n", range.end..range.end);
                    }
                }
                MarkdownEvent::Start(_)
                | MarkdownEvent::End(_)
                | MarkdownEvent::Html
                | MarkdownEvent::InlineHtml
                | MarkdownEvent::FootnoteReference(_)
                | MarkdownEvent::Rule
                | MarkdownEvent::TaskListMarker(_)
                | MarkdownEvent::RootStart => {}
            }
        }
        Self { text, segments }
    }

    fn source_range(&self, range: Range<usize>) -> Option<Range<usize>> {
        let mut source_start = None;
        let mut source_end = None;
        for segment in &self.segments {
            if segment.rendered.end <= range.start || segment.rendered.start >= range.end {
                continue;
            }
            let start_in = range.start.max(segment.rendered.start) - segment.rendered.start;
            let end_in = range.end.min(segment.rendered.end) - segment.rendered.start;
            let (start, end) = if segment.equal {
                (
                    segment.source.start + start_in,
                    segment.source.start + end_in,
                )
            } else {
                (segment.source.start, segment.source.end)
            };
            if source_start.is_none() {
                source_start = Some(start);
            }
            source_end = Some(end);
        }
        let start = source_start?;
        let end = source_end?;
        (start < end).then_some(start..end)
    }
}

fn push_segment(text: &mut String, segments: &mut Vec<Segment>, chunk: &str, source: Range<usize>) {
    if chunk.is_empty() {
        return;
    }
    let start = text.len();
    text.push_str(chunk);
    segments.push(Segment {
        rendered: start..text.len(),
        source: source.clone(),
        equal: chunk.len() == source.len(),
    });
}

fn query_regex(query: &str) -> Option<Regex> {
    if query.trim().is_empty() {
        return None;
    }
    let mut pattern = String::from("(?i)");
    let mut chars = query.chars().peekable();
    while let Some(character) = chars.next() {
        if character.is_whitespace() {
            while chars.peek().is_some_and(|next| next.is_whitespace()) {
                chars.next();
            }
            pattern.push_str(r"\s+");
        } else {
            match character {
                '\'' | '’' | '‘' => pattern.push_str("['’‘]"),
                '"' | '“' | '”' => pattern.push_str("[\"“”]"),
                _ => pattern.push_str(&regex::escape(&character.to_string())),
            }
        }
    }
    Regex::new(&pattern).ok()
}

fn matches_in(markdown: &Entity<Markdown>, row: usize, regex: &Regex, cx: &App) -> Vec<TextMatch> {
    let parsed = markdown.read(cx).parsed_markdown();
    let shown = ShownText::from_parsed(parsed);
    regex
        .find_iter(&shown.text)
        .filter_map(|found| {
            let range = shown.source_range(found.start()..found.end())?;
            Some(TextMatch {
                row,
                markdown: markdown.clone(),
                range,
            })
        })
        .collect()
}

pub(crate) struct FindBar {
    timeline: Entity<Timeline>,
    query: Entity<InputField>,
    matches: Vec<TextMatch>,
    active: Option<usize>,
    count: Rc<RefCell<Option<(SharedString, bool)>>>,
    highlighted: Vec<Entity<Markdown>>,
    _refresh: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for FindBar {}

impl FindBar {
    pub(super) fn new(
        timeline: Entity<Timeline>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let count = Rc::new(RefCell::new(None::<(SharedString, bool)>));
        let count_slot = count.clone();
        let query = cx.new(|cx| {
            InputField::new(window, cx, "Find in conversation")
                .search()
                .radius(GLASS_RADIUS_SMALL)
                .clearable(false)
                .end_slot(move |_, cx| {
                    let count = count_slot.borrow().clone();
                    match count {
                        Some((label, is_error)) => div()
                            .debug_selector({
                                let label = label.clone();
                                move || format!("thread-find-count-{label}")
                            })
                            .child(Label::new(label).size(LabelSize::Small).color(if is_error {
                                Color::Custom(ui::danger_color(cx))
                            } else {
                                Color::Placeholder
                            }))
                            .into_any_element(),
                        None => div().into_any_element(),
                    }
                })
        });
        let query_events = {
            let editor = query.read(cx).editor().clone();
            let weak = cx.weak_entity();
            editor.subscribe(
                Box::new(move |event, _window, cx| {
                    if matches!(event, ErasedEditorEvent::BufferEdited) {
                        weak.update(cx, |this, cx| this.refresh_matches(true, cx))
                            .ok();
                    }
                }),
                window,
                cx,
            )
        };
        let subscriptions = vec![
            query_events,
            cx.subscribe(&timeline, |this, _, event: &TimelineEvent, cx| {
                if matches!(
                    event,
                    TimelineEvent::TextsChanged | TimelineEvent::OpenedSubagent(_)
                ) {
                    this.schedule_refresh(cx);
                }
            }),
        ];
        let this = Self {
            timeline,
            query,
            matches: Vec::new(),
            active: None,
            count,
            highlighted: Vec::new(),
            _refresh: None,
            _subscriptions: subscriptions,
        };
        let focus = this.query.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        this
    }

    #[cfg(test)]
    pub(super) fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).text(cx)
    }

    pub(super) fn focus_and_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.query.read(cx).editor().clone();
        let focus = self.query.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        editor.select_all(window, cx);
    }

    pub(super) fn next_match(&mut self, cx: &mut Context<Self>) {
        self.step(1, cx);
    }

    pub(super) fn previous_match(&mut self, cx: &mut Context<Self>) {
        self.step(-1, cx);
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.matches.len();
        if count == 0 {
            return;
        }
        let next = match self.active {
            Some(active) => ((active as isize + delta).rem_euclid(count as isize)) as usize,
            None if delta >= 0 => 0,
            None => count - 1,
        };
        self.active = Some(next);
        self.apply_highlights(cx);
        self.refresh_count(cx);
        self.reveal(next, cx);
        cx.notify();
    }

    fn refresh_count(&self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).text(cx);
        let count = if query.trim().is_empty() {
            None
        } else {
            let total = self.matches.len();
            let active = self.active.map_or(0, |active| active + 1);
            Some((format!("{active}/{total}").into(), total == 0))
        };
        *self.count.borrow_mut() = count;
        self.query.update(cx, |_, cx| cx.notify());
    }

    fn reveal(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(text_match) = self.matches.get(index).cloned() else {
            return;
        };
        self.timeline.update(cx, |timeline, cx| {
            timeline.reveal_text(
                text_match.row,
                &text_match.markdown,
                text_match.range.start,
                cx,
            )
        });
    }

    /// Searches again soon, also while an answer grows without a pause.
    fn schedule_refresh(&mut self, cx: &mut Context<Self>) {
        if self._refresh.is_some() {
            return;
        }
        self._refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH_DELAY).await;
            this.update(cx, |this, cx| {
                this._refresh = None;
                this.refresh_matches(false, cx)
            })
            .ok();
        }));
    }

    fn refresh_matches(&mut self, reset: bool, cx: &mut Context<Self>) {
        let query = self.query.read(cx).text(cx);
        let Some(regex) = query_regex(&query) else {
            self.matches.clear();
            self.active = None;
            self.apply_highlights(cx);
            self.refresh_count(cx);
            cx.notify();
            return;
        };
        let previous_active = if reset {
            None
        } else {
            self.active
                .and_then(|active| self.matches.get(active))
                .map(|text_match| {
                    (
                        text_match.row,
                        text_match.markdown.clone(),
                        text_match.range.start,
                    )
                })
        };
        let texts = self.timeline.read(cx).searchable_texts(cx);
        let mut matches = Vec::new();
        for (row, markdown) in texts {
            markdown.update(cx, |markdown, cx| markdown.parse_before_first_draw(cx));
            matches.extend(matches_in(&markdown, row, &regex, cx));
        }
        self.matches = matches;
        self.active = if let Some((row, markdown, start)) = previous_active {
            self.matches
                .iter()
                .position(|text_match| {
                    text_match.row == row
                        && text_match.markdown == markdown
                        && text_match.range.start == start
                })
                .or_else(|| self.first_in_sight(cx))
        } else {
            self.first_in_sight(cx)
        };
        self.apply_highlights(cx);
        self.refresh_count(cx);
        if reset && let Some(active) = self.active {
            self.reveal(active, cx);
        }
        cx.notify();
    }

    fn first_in_sight(&self, cx: &App) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        let timeline = self.timeline.read(cx);
        self.matches
            .iter()
            .position(|text_match| timeline.row_in_sight(text_match.row))
            .or(Some(0))
    }

    fn apply_highlights(&mut self, cx: &mut Context<Self>) {
        let active = self
            .active
            .and_then(|active| self.matches.get(active).cloned());
        let mut by_markdown: Vec<(Entity<Markdown>, Vec<Range<usize>>)> = Vec::new();
        for text_match in &self.matches {
            if let Some((_, ranges)) = by_markdown
                .iter_mut()
                .find(|(markdown, _)| *markdown == text_match.markdown)
            {
                ranges.push(text_match.range.clone());
            } else {
                by_markdown.push((text_match.markdown.clone(), vec![text_match.range.clone()]));
            }
        }
        for (_, ranges) in &mut by_markdown {
            ranges
                .sort_by(|left, right| left.start.cmp(&right.start).then(left.end.cmp(&right.end)));
            ranges.dedup();
        }
        for old in &self.highlighted {
            if !by_markdown.iter().any(|(markdown, _)| markdown == old) {
                old.update(cx, |markdown, cx| markdown.clear_search_highlights(cx));
            }
        }
        for (markdown, ranges) in &by_markdown {
            let active_local = active
                .as_ref()
                .filter(|active| active.markdown == *markdown)
                .and_then(|active| ranges.iter().position(|range| *range == active.range));
            markdown.update(cx, |markdown, cx| {
                markdown.set_search_highlights(ranges.clone(), active_local, cx)
            });
        }
        self.highlighted = by_markdown
            .into_iter()
            .map(|(markdown, _)| markdown)
            .collect();
    }

    /// Whether a match is active and must be kept clear of the field.
    pub(super) fn has_active_match(&self) -> bool {
        self.active.is_some()
    }

    fn dismiss(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        for markdown in self.highlighted.drain(..) {
            markdown.update(cx, |markdown, cx| markdown.clear_search_highlights(cx));
        }
        self.matches.clear();
        self.active = None;
        self._refresh = None;
        *self.count.borrow_mut() = None;
        cx.emit(DismissEvent);
    }
}

impl Render for FindBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_matches = !self.matches.is_empty();
        h_flex()
            .w(FIND_BAR_WIDTH)
            .h(FIND_BAR_HEIGHT)
            .flex_none()
            .px(FIND_BAR_INSET)
            .py(FIND_BAR_INSET)
            .gap(px(2.))
            .popup_surface(cx)
            .debug_selector(|| "thread-find".into())
            .occlude()
            .key_context("AgentFind")
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.dismiss(window, cx)))
            .child(div().flex_1().min_w_0().child(self.query.clone()))
            .child(named(
                "thread-find-previous",
                IconButton::new("thread-find-previous", IconName::ChevronUp)
                    .disabled(!has_matches)
                    .icon_color(Color::Muted)
                    .aria_label("Previous Match")
                    .tooltip(Tooltip::text("Previous Match"))
                    .on_click(cx.listener(|this, _, _, cx| this.previous_match(cx))),
            ))
            .child(named(
                "thread-find-next",
                IconButton::new("thread-find-next", IconName::ChevronDown)
                    .disabled(!has_matches)
                    .icon_color(Color::Muted)
                    .aria_label("Next Match")
                    .tooltip(Tooltip::text("Next Match"))
                    .on_click(cx.listener(|this, _, _, cx| this.next_match(cx))),
            ))
            .child(named(
                "thread-find-close",
                h_flex()
                    .size(px(22.))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(
                        CloseButton::new("thread-find-close", CloseButtonSize::Header)
                            .aria_label("Close Find")
                            .tooltip(Tooltip::text("Close"))
                            .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
                    ),
            ))
    }
}
