//! Diffs, output and code as the conversation, the permission cards and the inspector show them.
//! What is drawn is prepared once, and of a diff only the lines on screen become elements.

use std::{borrow::Cow, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClipboardItem, Element, ElementId, GlobalElementId,
    HighlightStyle, Hsla, InspectorElementId, IntoElement, LayoutId, Length, Pixels, RenderOnce,
    ScrollHandle, SharedString, Style, StyledText, Window, relative, size,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use theme::ActiveTheme as _;
use ui::{GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, Tooltip, VisibleOnHover as _, prelude::*};

use crate::{
    text_style::{AgentText, StyledAgentText as _},
    thread::{DiffLine, UNPLACED_HUNK},
};

/// Long tool output and diffs are cut here in the conversation; the rest is in the file itself
/// and in the review.
pub(crate) const MAX_SHOWN_LINES: usize = 400;
/// The digits the narrowest line number column has room for.
const MIN_GUTTER_DIGITS: usize = 4;
const TAB_WIDTH: usize = 4;

pub(super) fn copy_button(id: impl Into<ElementId>, text: SharedString) -> IconButton {
    copy_button_with(id, move |_| text.to_string())
}

fn copy_button_with(
    id: impl Into<ElementId>,
    text: impl Fn(&App) -> String + 'static,
) -> IconButton {
    IconButton::new(id, IconName::Copy)
        .icon_size(IconSize::XSmall)
        .tooltip(Tooltip::text("Copy"))
        .on_click(move |_, _, cx| {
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
                .top_1()
                .right_1()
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
    rows: Vec<DiffRow>,
    /// The lines cut off at the end.
    hidden: usize,
    /// The width of the longest shown line, in characters.
    longest_line: usize,
    gutter_digits: usize,
}

/// One row of a drawn diff: a line with its number in the file, or the gap between two hunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DiffRow {
    line: Option<usize>,
    number: Option<usize>,
}

/// The rows of a diff in the conversation: no hunk headers, and every removed line right before
/// the line that replaced it.
fn paired_rows(lines: &[DiffLine], numbers: &[Option<usize>]) -> Vec<DiffRow> {
    let row = |index: usize| DiffRow {
        line: Some(index),
        number: numbers.get(index).copied().flatten(),
    };
    let mut rows: Vec<DiffRow> = Vec::with_capacity(numbers.len());
    let mut index = 0;
    while index < numbers.len() {
        match lines.get(index) {
            Some(DiffLine::Hunk(_)) => {
                if !rows.is_empty() {
                    rows.push(DiffRow {
                        line: None,
                        number: None,
                    });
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
    rows
}

impl PreparedDiff {
    pub(crate) fn new(lines: Arc<[DiffLine]>) -> Rc<Self> {
        let mut numbers = diff_line_numbers(&lines);
        numbers.truncate(MAX_SHOWN_LINES);
        let rows = paired_rows(&lines, &numbers);
        Self::of(lines, rows, MAX_SHOWN_LINES)
    }

    /// Shows every line, for the review.
    pub(crate) fn whole(lines: Arc<[DiffLine]>) -> Rc<Self> {
        let rows = diff_line_numbers(&lines)
            .into_iter()
            .enumerate()
            .map(|(line, number)| DiffRow {
                line: Some(line),
                number,
            })
            .collect();
        Self::of(lines, rows, usize::MAX)
    }

    fn of(lines: Arc<[DiffLine]>, rows: Vec<DiffRow>, max_lines: usize) -> Rc<Self> {
        let longest_line = rows
            .iter()
            .filter_map(|row| lines.get(row.line?))
            .map(|line| match line {
                DiffLine::Hunk(text) => line_width(text),
                DiffLine::Context(text) | DiffLine::Added(text) | DiffLine::Removed(text) => {
                    line_width(text) + 2
                }
            })
            .max()
            .unwrap_or(0);
        let gutter_digits = rows
            .iter()
            .filter_map(|row| row.number)
            .max()
            .map_or(0, |number| number.to_string().len())
            .max(MIN_GUTTER_DIGITS);
        let hidden = lines.len().saturating_sub(max_lines);
        Rc::new(Self {
            lines,
            rows,
            hidden,
            longest_line,
            gutter_digits,
        })
    }

    pub(crate) fn is_of(&self, lines: &Arc<[DiffLine]>) -> bool {
        Arc::ptr_eq(&self.lines, lines)
    }

    fn shown(&self) -> usize {
        self.rows.len()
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

/// How many columns a line takes: letters outside ASCII may be drawn twice as wide.
fn line_width(line: &str) -> usize {
    line.chars().fold(0, |column, character| {
        column + column_advance(character, column)
    })
}

fn column_advance(character: char, column: usize) -> usize {
    if character == '\t' {
        TAB_WIDTH - column % TAB_WIDTH
    } else if character.is_ascii() {
        1
    } else {
        2
    }
}

fn expand_tabs(line: &str) -> Cow<'_, str> {
    if !line.contains('\t') {
        return Cow::Borrowed(line);
    }
    let mut expanded = String::with_capacity(line.len());
    let mut column = 0;
    for character in line.chars() {
        let width = column_advance(character, column);
        if character == '\t' {
            for _ in 0..width {
                expanded.push(' ');
            }
        } else {
            expanded.push(character);
        }
        column += width;
    }
    Cow::Owned(expanded)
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

/// A diff in the timeline: a card of its own, since it sits between lines of text.
pub(crate) fn render_diff_card(
    id: impl Into<SharedString>,
    diff: &Rc<PreparedDiff>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id: SharedString = id.into();
    let card = ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .debug_selector(|| "diff-card".into())
        .child(render_diff(id.clone(), diff, None, window, cx));
    let diff = diff.clone();
    copyable(id, card, move |_| diff.text(), cx).into_any_element()
}

pub(crate) fn render_diff(
    id: impl Into<ElementId>,
    diff: &Rc<PreparedDiff>,
    scroll_handle: Option<&ScrollHandle>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let hidden = diff.hidden;
    let character_width = AgentText::Code.character_width(window, cx);
    let gutter_width = character_width * diff.gutter_digits as f32 + px(12.);
    let rows = DiffRows {
        diff: diff.clone(),
        row_height: AgentText::Code.row_height(cx),
        gutter_width,
        content_width: gutter_width + character_width * diff.longest_line as f32 + px(24.),
    };
    v_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .rounded_b_md()
        .agent_text(AgentText::Code, cx)
        .child(
            div()
                .id(id)
                .debug_selector(|| "diff-scroll".into())
                .w_full()
                .min_w_0()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .when_some(scroll_handle, |this, scroll_handle| {
                    this.track_scroll(scroll_handle)
                })
                .child(rows),
        )
        .when(hidden > 0, |this| {
            this.child(
                hidden_note(format!("… {hidden} more lines"), cx)
                    .px_3()
                    .py_1(),
            )
        })
        .into_any_element()
}

/// The lines of a diff, all of one height. Only those on screen are laid out and painted.
struct DiffRows {
    diff: Rc<PreparedDiff>,
    row_height: Pixels,
    gutter_width: Pixels,
    content_width: Pixels,
}

impl DiffRows {
    fn render_row(&self, index: usize, cx: &App) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let row = self.diff.rows.get(index)?;
        let number = row.number;
        let Some(line) = row.line else {
            return Some(
                div()
                    .size_full()
                    .pl(self.gutter_width)
                    .line_height(self.row_height)
                    .text_color(colors.text_muted)
                    .child("⋯")
                    .into_any_element(),
            );
        };
        let (prefix, text, background, color) = match self.diff.lines.get(line)? {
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
        let sign_color = match self.diff.lines.get(line)? {
            DiffLine::Added(_) => status.created,
            DiffLine::Removed(_) => status.deleted,
            DiffLine::Hunk(_) | DiffLine::Context(_) => color,
        };
        let text = expand_tabs(text);
        let signed = StyledText::new(format!("{prefix} {text}")).with_highlights([(
            0..prefix.len(),
            HighlightStyle {
                color: Some(sign_color),
                ..HighlightStyle::default()
            },
        )]);
        Some(
            h_flex()
                .debug_selector(move || format!("diff-row-{index}"))
                .size_full()
                .line_height(self.row_height)
                .text_color(color)
                .when_some(background, |this, background| this.bg(background))
                .whitespace_nowrap()
                .child(
                    div()
                        .w(self.gutter_width)
                        .flex_none()
                        .pr_2()
                        .text_right()
                        .text_color(colors.editor_line_number)
                        .children(number.map(|number| number.to_string())),
                )
                .child(div().flex_none().pl_1().pr_2().child(signed))
                .into_any_element(),
        )
    }
}

impl IntoElement for DiffRows {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for DiffRows {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            flex_shrink: 0.,
            ..Default::default()
        };
        style.size.width = relative(1.).into();
        style.min_size.width = Length::from(self.content_width);
        style.size.height = Length::from(self.row_height * self.diff.shown() as f32);
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let mask = window.content_mask().bounds;
        let row_at = |position: Pixels| ((position - bounds.top()) / self.row_height).max(0.);
        let first = row_at(mask.top()).floor() as usize;
        let last = (row_at(mask.bottom()).ceil() as usize).min(self.diff.shown());
        let row_size = size(
            AvailableSpace::Definite(bounds.size.width),
            AvailableSpace::Definite(self.row_height),
        );
        (first..last)
            .filter_map(|index| {
                let mut row = self.render_row(index, cx)?;
                let mut origin = bounds.origin;
                origin.y += self.row_height * index as f32;
                row.layout_as_root(row_size, window, cx);
                row.prepaint_at(origin, window, cx);
                Some(row)
            })
            .collect()
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        rows: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for row in rows {
            row.paint(window, cx);
        }
    }
}

/// The end of a tool's output, which usually says how it went, and the whole of it to copy.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreparedOutput {
    pub(super) full: SharedString,
    shown: SharedString,
    skipped: usize,
}

impl PreparedOutput {
    pub(super) fn new(output: SharedString, max_lines: usize) -> Self {
        let output = crate::thread::printed(&output).map_or(output, SharedString::from);
        let text = output.as_ref();
        let body_end = if text.ends_with('\n') {
            text.len() - 1
        } else {
            text.len()
        };
        let (start, skipped) = if max_lines == 0 {
            let skipped = if text.is_empty() {
                0
            } else {
                1 + text.as_bytes()[..body_end]
                    .iter()
                    .filter(|byte| **byte == b'\n')
                    .count()
            };
            (text.len(), skipped)
        } else if text.is_empty() {
            (0, 0)
        } else {
            let mut remaining = max_lines;
            let mut search_end = body_end;
            let mut start = 0;
            loop {
                let line_start = text[..search_end]
                    .rfind('\n')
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
            let skipped = if start == 0 {
                0
            } else {
                text.as_bytes()[..start]
                    .iter()
                    .filter(|byte| **byte == b'\n')
                    .count()
            };
            (start, skipped)
        };
        let shown = if skipped == 0 && !output.ends_with('\n') && !output.contains("\r\n") {
            output.clone()
        } else {
            let mut shown = String::new();
            for (index, line) in output[start..].lines().enumerate() {
                if index > 0 {
                    shown.push('\n');
                }
                shown.push_str(line);
            }
            shown.into()
        };
        Self {
            full: output,
            shown,
            skipped,
        }
    }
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
    v_flex()
        .w_full()
        .min_w_0()
        .px_3()
        .py_2p5()
        .gap_1()
        .rounded(GLASS_RADIUS_MEDIUM)
        .bg(ui::flat_card_fill(cx))
        .agent_text(AgentText::Output, cx)
}

#[derive(IntoElement)]
struct SelectableText {
    id: SharedString,
    text: SharedString,
    color: Hsla,
}

impl SelectableText {
    fn new(id: impl Into<SharedString>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            color,
        }
    }
}

impl RenderOnce for SelectableText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let markdown = window.use_keyed_state(self.id.clone(), cx, |_, cx| {
            Markdown::new_text(self.text.clone(), cx)
        });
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
        div()
            .w_full()
            .min_w_0()
            .child(MarkdownElement::new(markdown, style))
            .into_any_element()
    }
}

fn output_lines(id: &SharedString, output: &PreparedOutput, cx: &App) -> Vec<AnyElement> {
    let colors = cx.theme().colors();
    let skipped = (output.skipped > 0)
        .then(|| hidden_note(format!("… {} earlier lines", output.skipped), cx).into_any_element());
    let shown = div()
        .debug_selector(|| "output-text".into())
        .w_full()
        .min_w_0()
        .whitespace_normal()
        .text_color(colors.text_muted)
        .child(SelectableText::new(
            format!("{id}-output"),
            output.shown.clone(),
            colors.text_muted,
        ))
        .into_any_element();
    skipped.into_iter().chain([shown]).collect()
}

pub(super) fn render_output(
    id: impl Into<SharedString>,
    output: &PreparedOutput,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let full = output.full.clone();
    copyable(
        id.clone(),
        code_panel(cx)
            .debug_selector(|| "thread-output".into())
            .children(output_lines(&id, output, cx)),
        move |_| full.to_string(),
        cx,
    )
    .into_any_element()
}

/// A command and what it printed, as a terminal shows them.
pub(super) fn render_command(
    id: impl Into<SharedString>,
    selector: &'static str,
    command: &SharedString,
    show_command: bool,
    output: Option<&PreparedOutput>,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let colors = cx.theme().colors();
    let copied = output.map_or(command, |output| &output.full).clone();
    copyable(
        id.clone(),
        code_panel(cx)
            .debug_selector(|| selector.into())
            .when(show_command, |panel| {
                panel.child(
                    div()
                        .debug_selector(|| "command-text".into())
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(colors.text)
                        .child(SelectableText::new(
                            format!("{id}-command"),
                            command.clone(),
                            colors.text,
                        )),
                )
            })
            .children(
                output
                    .map(|output| output_lines(&id, output, cx))
                    .unwrap_or_default(),
            ),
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
                    .gap_2()
                    .when_some(*number, |this, number| {
                        this.child(
                            div()
                                .flex_none()
                                .text_color(colors.text_placeholder)
                                .child(format!("{number:>gutter$}")),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(colors.text_muted)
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

#[cfg(test)]
mod tests;
