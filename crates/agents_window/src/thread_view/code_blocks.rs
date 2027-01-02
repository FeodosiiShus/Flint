//! Diffs, output and code as the conversation, the permission cards and the inspector show them.
//! What is drawn is prepared once, and of a diff only the lines on screen become elements.

use std::{cell::OnceCell, collections::HashSet, ops::Range, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, ClipboardItem, ElementId, Entity, Hsla, IntoElement, Pixels, RenderOnce,
    ScrollHandle, SharedString, Window,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use theme::ActiveTheme as _;
use ui::{CopyButton, GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, VisibleOnHover as _, prelude::*};

use crate::{
    text_style::{AgentText, StyledAgentText as _},
    thread::{DiffLine, FileDiff, UNPLACED_HUNK, diff_place::SourcePlace},
};

mod diff;
mod output;
mod prepare;
pub(super) use diff::render_diff_card;
use output::OutputScrollArea;
use prepare::{expand_tabs, fill_word_ranges, line_width};

/// Long tool output and diffs are cut here in the conversation; the rest is in the file itself
/// and in the review.
pub(crate) const MAX_SHOWN_LINES: usize = 400;
const TAB_WIDTH: usize = 4;
const OUTPUT_VISIBLE_LINES: usize = 12;
const OUTPUT_PANEL_PADDING_X: Pixels = px(12.);
const OUTPUT_PANEL_PADDING_Y: Pixels = px(8.);
const DIFF_GUTTER_WIDTH: Pixels = px(76.);
const DIFF_NUMBER_WIDTH: Pixels = px(40.);
const DIFF_SIGN_WIDTH: Pixels = px(36.);
const DIFF_SIGN_INSET: Pixels = px(14.);
const DIFF_GAP_HEIGHT: Pixels = px(28.);

pub(super) fn copy_button(id: impl Into<ElementId>, text: SharedString) -> CopyButton {
    copy_button_with(id, move |_| text.to_string())
}

fn copy_button_with(
    id: impl Into<ElementId>,
    text: impl Fn(&App) -> String + 'static,
) -> CopyButton {
    CopyButton::new(id, "").custom_on_click(move |_, cx| {
        cx.stop_propagation();
        cx.write_to_clipboard(ClipboardItem::new_string(text(cx)));
    })
}

/// `content` with a button in its corner, shown under the pointer, that copies `text`.
pub(crate) fn copyable(
    id: impl Into<SharedString>,
    content: impl IntoElement,
    text: impl Fn(&App) -> String + 'static,
    cx: &App,
) -> Div {
    let id: SharedString = id.into();
    let selector = id.clone();
    div()
        .relative()
        .w_full()
        .min_w_0()
        .group(id.clone())
        .child(content)
        .child(
            div()
                .debug_selector(move || format!("copy-{selector}"))
                .absolute()
                .top(px(4.))
                .right(px(4.))
                .rounded(GLASS_RADIUS_SMALL)
                .bg(cx.theme().colors().elevated_surface_background)
                .visible_on_hover(id.clone())
                .child(copy_button_with(
                    SharedString::from(format!("copy-{id}")),
                    text,
                )),
        )
}

/// A diff with everything its rows need worked out, so drawing it again costs only the rows on
/// screen.
#[derive(Debug)]
pub(crate) struct PreparedDiff {
    lines: Arc<[DiffLine]>,
    rows: Arc<[DiffRow]>,
    /// The lines cut off at the end.
    hidden: usize,
    /// The width of the longest shown line, in characters.
    longest_line: usize,
    file: Option<Arc<FileDiff>>,
    /// How many rows before each row are gaps, for finding rows without walking them.
    prefix_gaps: Arc<[u32]>,
}

/// One row of a drawn diff: a line with its number in the file, or the gap between two hunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DiffRow {
    line: Option<usize>,
    number: Option<usize>,
    skipped: usize,
    gap_index: usize,
    file_start: usize,
    local_start: Option<usize>,
    word_range: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffSide {
    New,
    Old,
}

impl DiffSide {
    fn of(file: &FileDiff) -> Option<Self> {
        if !file.new_text.is_empty() {
            Some(Self::New)
        } else if file
            .old_text
            .as_deref()
            .is_some_and(|text| !text.is_empty())
        {
            Some(Self::Old)
        } else {
            None
        }
    }

    fn source(self, file: &FileDiff) -> Option<&str> {
        match self {
            Self::New => (!file.new_text.is_empty()).then_some(file.new_text.as_str()),
            Self::Old => file.old_text.as_deref().filter(|text| !text.is_empty()),
        }
    }

    fn hunk_start(self, header: &str) -> Option<usize> {
        hunk_range(header, self).map(|(start, _)| start)
    }
}

fn first_row_where(count: usize, reached: impl Fn(usize) -> bool) -> usize {
    let mut first = 0;
    let mut end = count;
    while first < end {
        let middle = first + (end - first) / 2;
        if reached(middle) {
            end = middle;
        } else {
            first = middle + 1;
        }
    }
    first
}

fn hunk_range(header: &str, side: DiffSide) -> Option<(usize, usize)> {
    let range = header.strip_prefix("@@ ")?.split(' ').nth(match side {
        DiffSide::New => 1,
        DiffSide::Old => 0,
    })?;
    let sign = match side {
        DiffSide::New => '+',
        DiffSide::Old => '-',
    };
    let mut parts = range.strip_prefix(sign)?.split(',');
    let start = parts.next()?.parse().ok()?;
    let count = parts.next().map_or(Some(1), |count| count.parse().ok())?;
    Some((start, count))
}

/// The rows of a diff in the conversation: no hunk headers, and every removed line right before
/// the line that replaced it.
fn paired_rows(lines: &[DiffLine], numbers: &[Option<usize>], side: DiffSide) -> Vec<DiffRow> {
    let row = |index: usize| DiffRow {
        line: Some(index),
        number: numbers.get(index).copied().flatten(),
        skipped: 0,
        gap_index: 0,
        file_start: 0,
        local_start: None,
        word_range: None,
    };
    let mut rows: Vec<DiffRow> = Vec::with_capacity(numbers.len());
    let mut index = 0;
    let mut previous_end: Option<usize> = None;
    while index < numbers.len() {
        match lines.get(index) {
            Some(DiffLine::Hunk(header)) => {
                let range = hunk_range(header, side);
                if !rows.is_empty() {
                    let (skipped, file_start) = match (previous_end, range) {
                        (Some(end), Some((start, _))) if start > end => (start - end, end - 1),
                        _ => (0, 0),
                    };
                    rows.push(DiffRow {
                        line: None,
                        number: None,
                        skipped,
                        gap_index: 0,
                        file_start,
                        local_start: None,
                        word_range: None,
                    });
                }
                if let Some((start, count)) = range {
                    previous_end = Some(start + count);
                }
                index += 1;
            }
            Some(DiffLine::Removed(_) | DiffLine::Added(_)) => {
                let run = |from: usize, removed: bool| {
                    (from..numbers.len())
                        .take_while(|at| match lines.get(*at) {
                            Some(DiffLine::Removed(_)) => removed,
                            Some(DiffLine::Added(_)) => !removed,
                            _ => false,
                        })
                        .count()
                };
                let removed = run(index, true);
                let added = run(index + removed, false);
                for pair in 0..removed.max(added) {
                    if pair < removed {
                        rows.push(row(index + pair));
                    }
                    if pair < added {
                        rows.push(row(index + removed + pair));
                    }
                }
                index += removed + added;
            }
            _ => {
                rows.push(row(index));
                index += 1;
            }
        }
    }
    for (index, row) in rows.iter_mut().enumerate() {
        row.gap_index = index;
    }
    rows
}

impl PreparedDiff {
    #[cfg(test)]
    pub(crate) fn new(lines: Arc<[DiffLine]>) -> Rc<Self> {
        Self::conversation(lines, None, None)
    }

    pub(crate) fn with_file(
        lines: Arc<[DiffLine]>,
        file: Arc<FileDiff>,
        place: Option<SourcePlace>,
    ) -> Rc<Self> {
        Self::conversation(lines, Some(file), place)
    }

    fn conversation(
        lines: Arc<[DiffLine]>,
        file: Option<Arc<FileDiff>>,
        place: Option<SourcePlace>,
    ) -> Rc<Self> {
        let side = file
            .as_deref()
            .and_then(DiffSide::of)
            .unwrap_or(DiffSide::New);
        let mut numbers = diff_line_numbers(&lines);
        numbers.truncate(MAX_SHOWN_LINES);
        let rows = paired_rows(&lines, &numbers, side);
        Self::of(lines, rows, MAX_SHOWN_LINES, file, place)
    }

    /// Shows every line, for the review.
    #[cfg(test)]
    pub(crate) fn whole(lines: Arc<[DiffLine]>) -> Rc<Self> {
        let numbers = diff_line_numbers(&lines);
        let rows = paired_rows(&lines, &numbers, DiffSide::New);
        Self::of(lines, rows, usize::MAX, None, None)
    }

    fn of(
        lines: Arc<[DiffLine]>,
        rows: Vec<DiffRow>,
        max_lines: usize,
        file: Option<Arc<FileDiff>>,
        place: Option<SourcePlace>,
    ) -> Rc<Self> {
        let mut rows = rows;
        if let Some(place) = place {
            prepare_gap_sources(&lines, &mut rows, file.as_deref(), place);
        }
        let hidden = lines.len().saturating_sub(max_lines);
        Rc::new(Self::assemble(lines, rows, hidden, file))
    }

    fn assemble(
        lines: Arc<[DiffLine]>,
        mut rows: Vec<DiffRow>,
        hidden: usize,
        file: Option<Arc<FileDiff>>,
    ) -> Self {
        let mut prefix_gaps = Vec::with_capacity(rows.len() + 1);
        let mut gaps = 0u32;
        prefix_gaps.push(0);
        let mut longest_line = 0usize;
        for row in rows.iter_mut() {
            if row.skipped > 0 {
                gaps += 1;
            }
            prefix_gaps.push(gaps);
            let width = row
                .line
                .and_then(|line| lines.get(line))
                .map(|line| match line {
                    DiffLine::Hunk(text) => line_width(text),
                    DiffLine::Context(text) | DiffLine::Added(text) | DiffLine::Removed(text) => {
                        line_width(text) + 2
                    }
                })
                .unwrap_or(0);
            longest_line = longest_line.max(width);
        }
        fill_word_ranges(&lines, &mut rows);
        Self {
            lines,
            rows: rows.into(),
            hidden,
            longest_line,
            file,
            prefix_gaps: prefix_gaps.into(),
        }
    }

    fn unchanged(&self) -> Rc<Self> {
        Rc::new(Self {
            lines: self.lines.clone(),
            rows: self.rows.clone(),
            hidden: self.hidden,
            longest_line: self.longest_line,
            file: self.file.clone(),
            prefix_gaps: self.prefix_gaps.clone(),
        })
    }

    fn expanded(&self, expanded: &HashSet<usize>) -> Rc<Self> {
        let Some(file) = self.file.as_deref() else {
            return self.unchanged();
        };
        let Some(side) = DiffSide::of(file) else {
            return self.unchanged();
        };
        let Some(source) = side.source(file) else {
            return self.unchanged();
        };
        let mut lines = self.lines.iter().cloned().collect::<Vec<_>>();
        let mut rows = Vec::with_capacity(self.rows.len());
        for row in self.rows.iter() {
            let local_start = row
                .local_start
                .filter(|_| row.skipped > 0 && expanded.contains(&row.gap_index));
            let Some(local_start) = local_start else {
                rows.push(*row);
                continue;
            };
            let unchanged = source
                .lines()
                .skip(local_start)
                .take(row.skipped)
                .collect::<Vec<_>>();
            if unchanged.len() != row.skipped {
                rows.push(*row);
                continue;
            }
            for (offset, text) in unchanged.into_iter().enumerate() {
                lines.push(DiffLine::Context(text.to_string()));
                rows.push(DiffRow {
                    line: Some(lines.len() - 1),
                    number: Some(row.file_start + offset + 1),
                    skipped: 0,
                    gap_index: 0,
                    file_start: 0,
                    local_start: None,
                    word_range: None,
                });
            }
        }
        Rc::new(Self::assemble(lines.into(), rows, self.hidden, None))
    }

    pub(super) fn row_top(&self, index: usize, row_height: Pixels) -> Pixels {
        let index = index.min(self.rows.len());
        let gaps = self.prefix_gaps.get(index).copied().unwrap_or_default() as f32;
        row_height * (index as f32 - gaps) + DIFF_GAP_HEIGHT * gaps
    }

    pub(super) fn total_height(&self, row_height: Pixels) -> Pixels {
        self.row_top(self.rows.len(), row_height)
    }

    pub(super) fn visible_rows(
        &self,
        row_height: Pixels,
        top: Pixels,
        mask: Range<Pixels>,
    ) -> Range<usize> {
        let count = self.rows.len();
        let visible_top = mask.start - top;
        let visible_bottom = mask.end - top;
        let first = first_row_where(count, |index| {
            self.row_top(index + 1, row_height) > visible_top
        });
        let end = first_row_where(count, |index| {
            self.row_top(index, row_height) >= visible_bottom
        });
        if first >= end {
            return first..first;
        }
        first..end
    }

    pub(crate) fn has_source(&self, lines: &Arc<[DiffLine]>, file: &Option<Arc<FileDiff>>) -> bool {
        Arc::ptr_eq(&self.lines, lines)
            && match (&self.file, file) {
                (Some(stored), Some(file)) => Arc::ptr_eq(stored, file),
                (None, None) => true,
                _ => false,
            }
    }

    /// The whole diff as `diff -u` prints it.
    pub(crate) fn text(&self) -> String {
        let mut text = String::new();
        for line in self.lines.iter() {
            let (prefix, line) = match line {
                DiffLine::Hunk(line) => ("", line),
                DiffLine::Context(line) => (" ", line),
                DiffLine::Added(line) => ("+", line),
                DiffLine::Removed(line) => ("-", line),
            };
            text.push_str(prefix);
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

/// The line number each diff line has in the file: the new file's for context and added lines,
/// the old file's for removed ones, none for hunk headers.
pub(crate) fn diff_line_numbers(lines: &[DiffLine]) -> Vec<Option<usize>> {
    let mut old_line = 0;
    let mut new_line = 0;
    let mut is_placed = true;
    lines
        .iter()
        .map(|line| match line {
            DiffLine::Hunk(header) => {
                is_placed = header != UNPLACED_HUNK;
                let (old_start, new_start) = hunk_starts(header).unwrap_or((old_line, new_line));
                old_line = old_start;
                new_line = new_start;
                None
            }
            DiffLine::Context(_) => {
                let number = new_line;
                old_line += 1;
                new_line += 1;
                is_placed.then_some(number)
            }
            DiffLine::Added(_) => {
                let number = new_line;
                new_line += 1;
                is_placed.then_some(number)
            }
            DiffLine::Removed(_) => {
                let number = old_line;
                old_line += 1;
                is_placed.then_some(number)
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

/// The end of a tool's output, which usually says how it went, and the whole of it to copy.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreparedOutput {
    pub(super) full: SharedString,
    pub(super) shown: SharedString,
    skipped: usize,
}

impl PreparedOutput {
    pub(super) fn new(output: SharedString, max_lines: usize) -> Self {
        let output = printed_text::printed(&output).map_or(output, SharedString::from);
        let text = output.as_ref();
        let body_end = text.strip_suffix('\n').map_or(text.len(), str::len);
        let (start, skipped) = hidden_before(text, max_lines, body_end);
        let shown = shown_text(&output, start, skipped);
        Self {
            full: output,
            shown,
            skipped,
        }
    }
}

fn hidden_before(text: &str, max_lines: usize, body_end: usize) -> (usize, usize) {
    if max_lines == 0 {
        let skipped = usize::from(!text.is_empty()) + newline_count(text, body_end);
        return (text.len(), skipped);
    }
    if text.is_empty() {
        return (0, 0);
    }
    let start = last_lines_start(text, body_end, max_lines);
    let skipped = if start == 0 {
        0
    } else {
        newline_count(text, start)
    };
    (start, skipped)
}

fn last_lines_start(text: &str, body_end: usize, max_lines: usize) -> usize {
    let mut remaining = max_lines;
    let mut search_end = body_end;
    let mut start = 0;
    loop {
        let line_start = text
            .get(..search_end)
            .and_then(|before| before.rfind('\n'))
            .map_or(0, |newline| newline + 1);
        remaining = remaining.saturating_sub(1);
        if remaining == 0 {
            start = line_start;
            break;
        }
        if line_start == 0 {
            break;
        }
        search_end = line_start - 1;
    }
    start
}

fn newline_count(text: &str, end: usize) -> usize {
    text.bytes().take(end).filter(|byte| *byte == b'\n').count()
}

fn shown_text(output: &SharedString, start: usize, skipped: usize) -> SharedString {
    if skipped == 0 && !output.ends_with('\n') && !output.contains("\r\n") {
        return output.clone();
    }
    let mut shown = String::new();
    for (index, line) in output
        .get(start..)
        .map_or("", |text| text)
        .lines()
        .enumerate()
    {
        if index > 0 {
            shown.push('\n');
        }
        shown.push_str(line);
    }
    shown.into()
}

/// Says how much of a long text is not shown.
fn hidden_note(text: String, cx: &App) -> Div {
    div()
        .agent_text(AgentText::Caption, cx)
        .text_color(cx.theme().colors().text_placeholder)
        .child(text)
}

/// The panel output and code are shown in.
fn code_panel(cx: &App) -> Div {
    ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
        .border_0()
        .v_flex()
        .w_full()
        .min_w_0()
        .px(OUTPUT_PANEL_PADDING_X)
        .py(OUTPUT_PANEL_PADDING_Y)
        .gap(px(0.))
        .agent_text(AgentText::Code, cx)
}

fn output_panel(cx: &App) -> Div {
    ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
        .border_0()
        .v_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .agent_text(AgentText::Output, cx)
}

fn output_body(cx: &App) -> Div {
    v_flex()
        .w_full()
        .min_w_0()
        .px(OUTPUT_PANEL_PADDING_X)
        .py(OUTPUT_PANEL_PADDING_Y)
        .agent_text(AgentText::Output, cx)
}

#[derive(IntoElement)]
struct SelectableText {
    id: SharedString,
    text: SharedString,
    color: Hsla,
    markdown: Option<Entity<Markdown>>,
    scroll: Option<Rc<OnceCell<ScrollHandle>>>,
}

impl SelectableText {
    fn new(id: impl Into<SharedString>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            color,
            markdown: None,
            scroll: None,
        }
    }

    fn with_markdown(mut self, markdown: Option<Entity<Markdown>>) -> Self {
        self.markdown = markdown;
        self
    }

    fn with_scroll(mut self, scroll: Option<Rc<OnceCell<ScrollHandle>>>) -> Self {
        self.scroll = scroll;
        self
    }
}

impl RenderOnce for SelectableText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let markdown = match self.markdown {
            Some(markdown) => markdown,
            None => window.use_keyed_state(self.id.clone(), cx, |_, cx| {
                Markdown::new_text(self.text.clone(), cx)
            }),
        };
        if markdown.read(cx).source() != &self.text {
            markdown.update(cx, |markdown, cx| markdown.replace(self.text.clone(), cx));
        }
        markdown.update(cx, |markdown, cx| markdown.parse_before_first_draw(cx));
        if markdown.read(cx).is_parsing() {
            return div().w_full().min_w_0().child(self.text).into_any_element();
        }
        let mut style = MarkdownStyle {
            paragraph_spacing: gpui::px(0.),
            ..Default::default()
        };
        style.base_text_style = AgentText::Code.text_style(self.color, cx);
        style.paragraph_line_height = AgentText::Code.line_height(cx);
        style.selection_background_color = cx.theme().colors().element_selection_background;
        style.syntax = cx.theme().syntax().clone();
        let mut element = MarkdownElement::new(markdown, style);
        if let Some(handle) = self.scroll.as_ref().and_then(|slot| slot.get()) {
            element = element.scroll_handle(handle.clone());
        }
        div().w_full().min_w_0().child(element).into_any_element()
    }
}

fn output_lines(
    id: &SharedString,
    output: &PreparedOutput,
    markdown: Option<Entity<Markdown>>,
    scroll: Option<Rc<OnceCell<ScrollHandle>>>,
    cx: &App,
) -> Vec<AnyElement> {
    let colors = cx.theme().colors();
    let skipped = (output.skipped > 0)
        .then(|| hidden_note(format!("… {} earlier lines", output.skipped), cx).into_any_element());
    let shown = div()
        .debug_selector(|| "output-text".into())
        .w_full()
        .min_w_0()
        .whitespace_normal()
        .text_color(colors.text_muted)
        .child(
            SelectableText::new(
                format!("{id}-output"),
                output.shown.clone(),
                colors.text_muted,
            )
            .with_markdown(markdown)
            .with_scroll(scroll),
        )
        .into_any_element();
    skipped.into_iter().chain([shown]).collect()
}

pub(super) fn render_output(
    id: impl Into<SharedString>,
    output: &PreparedOutput,
    markdown: Option<Entity<Markdown>>,
    running: bool,
    scroll: bool,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let scroll_id = id.clone();
    let handle_slot = scroll.then(Rc::<OnceCell<ScrollHandle>>::default);
    let full = output.full.clone();
    let version = output.full.len() + output.skipped;
    let content = output_body(cx)
        .children(output_lines(&id, output, markdown, handle_slot.clone(), cx))
        .into_any_element();
    copyable(
        id,
        scrolled_panel(
            scroll_id,
            version,
            running,
            content,
            scroll,
            handle_slot,
            cx,
        )
        .debug_selector(|| "thread-output".into()),
        move |_| full.to_string(),
        cx,
    )
    .into_any_element()
}

fn scrolled_panel(
    id: SharedString,
    version: usize,
    running: bool,
    content: AnyElement,
    scroll: bool,
    handle_slot: Option<Rc<OnceCell<ScrollHandle>>>,
    cx: &App,
) -> Div {
    let panel = output_panel(cx);
    if scroll {
        panel.child(OutputScrollArea {
            id,
            version,
            running,
            content,
            handle_slot,
        })
    } else {
        panel.child(content)
    }
}

/// The Markdown of a command and its output, when ⌘F searches them.
pub(super) struct CommandTexts {
    pub(super) command: Option<Entity<Markdown>>,
    pub(super) output: Option<Entity<Markdown>>,
}

/// A command and what it printed, as a terminal shows them.
pub(super) fn render_command(
    id: impl Into<SharedString>,
    selector: &'static str,
    command: &SharedString,
    show_command: bool,
    output: Option<&PreparedOutput>,
    texts: Option<&CommandTexts>,
    running: bool,
    scroll: bool,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let scroll_id = id.clone();
    let colors = cx.theme().colors();
    let copied = output.map_or(command, |output| &output.full).clone();
    let version = command.len() + output.map_or(0, |output| output.full.len() + output.skipped);
    let handle_slot = scroll.then(Rc::<OnceCell<ScrollHandle>>::default);
    let command_texts = texts.and_then(|texts| texts.command.clone());
    let output_texts = texts.and_then(|texts| texts.output.clone());
    let content = output_body(cx)
        .when(show_command, |panel| {
            panel.child(
                div()
                    .debug_selector(|| "command-text".into())
                    .w_full()
                    .min_w_0()
                    .whitespace_normal()
                    .text_color(colors.text)
                    .child(
                        SelectableText::new(format!("{id}-command"), command.clone(), colors.text)
                            .with_markdown(command_texts)
                            .with_scroll(handle_slot.clone()),
                    ),
            )
        })
        .children(
            output
                .map(|output| output_lines(&id, output, output_texts, handle_slot.clone(), cx))
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
        )
        .into_any_element();
    copyable(
        id,
        scrolled_panel(
            scroll_id,
            version,
            running,
            content,
            scroll,
            handle_slot,
            cx,
        )
        .debug_selector(|| selector.into()),
        move |_| copied.to_string(),
        cx,
    )
    .into_any_element()
}

/// Lines of a file or a list of files, of which the first are shown.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreparedLines {
    lines: Rc<[(Option<u64>, SharedString)]>,
    shown: usize,
    /// What the hidden lines are called: `lines` or `files`.
    noun: &'static str,
    gutter_digits: usize,
}

impl PreparedLines {
    pub(super) fn new(
        lines: impl IntoIterator<Item = (Option<u64>, SharedString)>,
        max_lines: usize,
        noun: &'static str,
    ) -> Self {
        let lines = lines.into_iter().collect::<Rc<[_]>>();
        let shown = lines.len().min(max_lines);
        let gutter_digits = lines
            .iter()
            .take(shown)
            .filter_map(|(number, _)| *number)
            .max()
            .map_or(0, |number| number.to_string().len());
        Self {
            lines,
            shown,
            noun,
            gutter_digits,
        }
    }

    pub(super) fn text(&self) -> String {
        let mut text = String::new();
        for (_, line) in self.lines.iter() {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

pub(super) fn render_lines(
    id: impl Into<SharedString>,
    selector: &'static str,
    lines: &PreparedLines,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let gutter = lines.gutter_digits;
    let hidden = lines.lines.len().saturating_sub(lines.shown);
    let copied = lines.clone();
    copyable(
        id,
        code_panel(cx)
            .debug_selector(|| selector.into())
            .children(lines.lines.iter().take(lines.shown).map(|(number, line)| {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_start()
                    .when_some(*number, |this, number| {
                        this.gap(px(16.)).child(
                            h_flex()
                                .w(px(40.))
                                .flex_none()
                                .justify_end()
                                .text_color(colors.editor_line_number)
                                .child(format!("{number:>gutter$}")),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(colors.text)
                            .child(line.clone()),
                    )
            }))
            .when(hidden > 0, |this| {
                this.child(hidden_note(format!("… {hidden} more {}", lines.noun), cx))
            }),
        move |_| copied.text(),
        cx,
    )
    .into_any_element()
}

/// Marks the gaps whose lines the text holds. It goes by the place of the text alone: reading a
/// long file here would stall the window for a card nobody has expanded.
fn prepare_gap_sources(
    lines: &[DiffLine],
    rows: &mut [DiffRow],
    file: Option<&FileDiff>,
    place: SourcePlace,
) {
    let Some(side) = file.and_then(DiffSide::of) else {
        return;
    };
    if !rows.iter().any(|row| row.skipped > 0) || !holds_hunks(lines, side, place) {
        return;
    }
    for row in rows.iter_mut().filter(|row| row.skipped > 0) {
        row.local_start = row
            .file_start
            .checked_sub(place.lines_before)
            .filter(|start| {
                start
                    .checked_add(row.skipped)
                    .is_some_and(|end| end <= place.line_count)
            });
    }
}

/// Whether every hunk lies within the text. One that does not is of another text.
fn holds_hunks(lines: &[DiffLine], side: DiffSide, place: SourcePlace) -> bool {
    let mut next = None;
    lines.iter().all(|line| {
        let is_in_text = match line {
            DiffLine::Hunk(header) => {
                next = side.hunk_start(header);
                false
            }
            DiffLine::Context(_) => true,
            DiffLine::Added(_) => side == DiffSide::New,
            DiffLine::Removed(_) => side == DiffSide::Old,
        };
        let Some(number) = next.filter(|_| is_in_text) else {
            return true;
        };
        next = Some(number + 1);
        number
            .checked_sub(place.lines_before + 1)
            .is_some_and(|local| local < place.line_count)
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;
