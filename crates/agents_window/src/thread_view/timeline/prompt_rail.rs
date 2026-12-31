//! A rail with one mark for each of the user's own messages, to jump through a long
//! conversation. Marks are `prompt-rail-mark-{n}` by their order among the user's
//! messages, the one in sight additionally draws `prompt-rail-active` inside itself,
//! and a mark the keyboard is on draws `prompt-rail-focused` inside itself. The
//! preview popover is `prompt-rail-preview`; its user line is
//! `prompt-rail-preview-user: …` with the shown text's first line, or `Image` for a
//! message of only pictures, and its answer line is
//! `prompt-rail-preview-answer: …` with the first line of the answer that follows,
//! the way a link preview names its text.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Bounds, Context, MouseButton, Pixels, SharedString, Task, Window, point, px,
};
use ui::prelude::*;

use super::super::attachments::shown_text;
use super::{SCROLLBAR_WIDTH, Timeline, TimelineEvent};
use crate::{
    text_style::AgentText,
    thread::{AgentThread, ThreadEntry},
};

/// How long the pointer rests on a mark before its preview shows.
pub(super) const PREVIEW_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
/// How wide the marks are, left of the scrollbar.
pub(super) const RAIL_WIDTH: Pixels = gpui::px(24.);
/// The gap a mark keeps from the one above it, more than the mark itself is high.
pub(super) const MARK_GAP: Pixels = gpui::px(2.);
/// How far a preview stands left of the rail.
pub(super) const PREVIEW_GAP: Pixels = gpui::px(8.);
/// How wide the preview is at most.
pub(super) const PREVIEW_MAX_WIDTH: Pixels = gpui::px(280.);
/// The timeline has to be at least this wide for the rail to stand beside the text.
pub(super) const RAIL_MIN_WIDTH: Pixels = gpui::px(840.);

/// One of the user's messages: where it stands in the entries and what its preview says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PromptMark {
    /// The index of the message among the user's messages.
    pub(super) index: usize,
    /// The entry row the message stands at.
    pub(super) row: usize,
    /// What the message shows: its first line as shown, or `Image` for only pictures.
    pub(super) user: SharedString,
    /// The first line of the answer that follows, when there is one.
    pub(super) answer: Option<SharedString>,
}

/// Which marks to show: an even selection, always with the first and the last one and
/// the one in sight, never more than `visible` of them.
pub(super) fn shown_marks(total: usize, visible: usize, active: Option<usize>) -> Vec<usize> {
    if total == 0 || visible == 0 {
        return Vec::new();
    }
    if visible >= total {
        return (0..total).collect();
    }
    let mut picked: Vec<usize> = Vec::with_capacity(visible);
    for value in [Some(0), total.checked_sub(1), active]
        .into_iter()
        .flatten()
    {
        if !picked.contains(&value) && picked.len() < visible {
            picked.push(value);
        }
    }
    while picked.len() < visible {
        picked.sort_unstable();
        let next = picked
            .windows(2)
            .filter_map(|pair| match (pair.first(), pair.get(1)) {
                (Some(&low), Some(&high)) if high > low + 1 => {
                    Some((high - low, low + (high - low) / 2))
                }
                _ => None,
            })
            .max()
            .map(|(_, mid)| mid);
        let Some(mid) = next.filter(|mid| !picked.contains(mid)) else {
            break;
        };
        picked.push(mid);
    }
    picked.sort_unstable();
    picked.dedup();
    picked.truncate(visible);
    picked
}

/// The index of the last of the user's messages at or above `top`, among `rows` being
/// the entry rows of the user's messages. `None` when the top is above the first one.
pub(super) fn active_prompt(rows: &[usize], top: usize) -> Option<usize> {
    rows.iter().rposition(|&row| row <= top)
}

/// How many marks fit in `height` at one mark a line high with `MARK_GAP` between them.
pub(super) fn fit_count(height: Pixels, cx: &App) -> usize {
    let step = AgentText::Message.row_height(cx) + MARK_GAP;
    if step <= gpui::px(0.) {
        return 0;
    }
    ((height / step).floor() as usize).max(1)
}

/// The marks of a conversation: one per message of the user, with what its preview shows.
pub(super) fn prompt_marks(thread: &AgentThread) -> Vec<PromptMark> {
    let entries = thread.shown_entries();
    // One entry per row: the first line of an assistant entry's text, and whether
    // the row is a user message at all.
    let answers: Vec<EntryKind<'_>> = entries
        .iter()
        .map(|entry| match entry {
            ThreadEntry::Assistant { text, .. } => EntryKind::Answer(text.as_str()),
            ThreadEntry::User { .. } => EntryKind::User,
            ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => EntryKind::Other,
        })
        .collect();
    let mut marks: Vec<PromptMark> = Vec::new();
    for (row, entry) in entries.iter().enumerate() {
        let ThreadEntry::User { text } = entry else {
            continue;
        };
        let image_count = thread.shown_images(row).map_or(0, |images| images.len());
        let shown = shown_text(text.as_ref(), image_count);
        let user: SharedString = line_of(&shown).unwrap_or_else(|| "Image".into());
        let answer = answer_of(&answers, row);
        let index = marks.len();
        marks.push(PromptMark {
            index,
            row,
            user,
            answer,
        });
    }
    marks
}

/// What follows the user message at `row`, among `kinds` being one entry per row:
/// `User` for a user message, `Answer(text)` for an assistant entry, and `Other`
/// for anything else. The answer is the first `Answer` before the next `User`, so
/// an unanswered or failed turn never borrows the answer of a later message. An
/// assistant entry without a line of text is no answer either.
fn answer_of(kinds: &[EntryKind<'_>], row: usize) -> Option<SharedString> {
    for next in kinds.iter().skip(row + 1) {
        match next {
            EntryKind::User => return None,
            EntryKind::Answer(text) => return line_of(text),
            EntryKind::Other => {}
        }
    }
    None
}

/// One row of the conversation, as far as a mark's answer needs it.
enum EntryKind<'a> {
    User,
    Answer(&'a str),
    Other,
}

/// The top padding and bottom padding of the preview together, with a little room.
const PREVIEW_VERTICAL_PADDING: Pixels = gpui::px(24.);

/// Where a preview stands vertically: at its mark's centre `center_y`, but never
/// below `bottom_of_view` and never above `top_of_view`. The composer covers
/// everything below `bottom_of_view`, so the preview of a bottom-most mark rises
/// instead of sliding behind the message field.
fn preview_top(
    label_height: Pixels,
    has_answer: bool,
    center_y: Pixels,
    top_of_view: Pixels,
    bottom_of_view: Pixels,
) -> Pixels {
    let lines = if has_answer { 2. } else { 1. };
    let gap = if has_answer {
        gpui::px(4.)
    } else {
        gpui::px(0.)
    };
    let height = label_height * lines + gap + PREVIEW_VERTICAL_PADDING;
    center_y.min((bottom_of_view - height).max(top_of_view))
}
fn line_of(text: &str) -> Option<SharedString> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(SharedString::from)
}

/// The preview of one mark, in the look other popovers of the Agents window have.
pub(super) fn render_preview(mark: &PromptMark, cx: &App) -> AnyElement {
    let user = mark.user.clone();
    let answer = mark.answer.clone();
    v_flex()
        .debug_selector(|| "prompt-rail-preview".into())
        .w_full()
        .max_w(PREVIEW_MAX_WIDTH)
        .popup_surface(cx)
        .px(gpui::px(12.))
        .py(gpui::px(10.))
        .gap(gpui::px(4.))
        .child(
            div()
                .debug_selector(move || format!("prompt-rail-preview-user: {user}"))
                .child(
                    Label::new(mark.user.clone())
                        .size(LabelSize::Small)
                        .color(Color::Custom(ui::strong_text(cx)))
                        .truncate(),
                ),
        )
        .children(answer.map(|text| {
            let shown = text.clone();
            div()
                .debug_selector(move || format!("prompt-rail-preview-answer: {shown}"))
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
        }))
        .into_any_element()
}

/// Whether a timeline `width` wide leaves room for the rail beside the text.
pub(super) fn rail_fits(width: Pixels) -> bool {
    width >= RAIL_MIN_WIDTH
}

impl Timeline {
    /// Refreshes the rail from what is on screen: its marks, which of them stand, and
    /// which one is in sight. Nothing is shown for fewer than two messages, for a
    /// conversation that fits the view, or in a window too narrow for the rail beside
    /// the text. While a subagent is open the timeline renders that view instead
    /// and never reaches here, so the rail simply stays as it was; closing the
    /// subagent clears a mark the keyboard had (`close_subagent`).
    pub(super) fn refresh_rail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let viewport = self.list.viewport_bounds();
        self.rail_marks = prompt_marks(self.thread.read(cx));
        let total = self.rail_marks.len();
        let rows: Vec<usize> = self.rail_marks.iter().map(|mark| mark.row).collect();
        let top = self.list.logical_scroll_top();
        let at_end = self.list.is_following_tail()
            || self.list.max_offset_for_scrollbar().y <= px(0.)
            || top.item_ix >= self.list.item_count().saturating_sub(1);
        self.rail_active = if at_end && total > 0 {
            Some(total - 1)
        } else {
            active_prompt(&rows, top.item_ix)
        };
        // Whether the conversation is taller than what is in sight. The
        // last row's bounds, or their absence below the screen, say it.
        // While following the tail the last row sits at the visible bottom
        // either way, so the first row says it instead: it sits at the top
        // only when nothing is scrolled away. Following the tail also
        // leaves the logical scroll top in the leading overdraw far above
        // the screen, which `bounds_for_item` walks down from, so the
        // first row's bounds are the scroll top's own.
        let visible_bottom = viewport.bottom() - self.bottom_inset.get();
        let overflows = if self.list.is_following_tail() {
            let first_visible = top.item_ix;
            if first_visible == 0 && top.offset_in_item <= px(0.) {
                false
            } else {
                self.list.bounds_for_item(first_visible).is_some()
            }
        } else {
            self.list
                .bounds_for_item(self.list.item_count().saturating_sub(1))
                .is_none_or(|bounds| bounds.bottom() > visible_bottom + px(1.))
        };
        let wide = rail_fits(viewport.size.width);
        if total < 2 || !overflows || !wide {
            // The rail goes away, and with it the element that has the
            // keyboard: give the keys back before it vanishes.
            if self.rail_focused.is_some() {
                self.rail_leave_keyboard(window, cx);
            }
            self.rail_shown.clear();
            return;
        }
        let visible = fit_count(
            (viewport.size.height - self.bottom_inset.get()).max(px(0.)),
            cx,
        );
        self.rail_shown = shown_marks(total, visible, self.rail_active);
        if let Some(focused) = self.rail_focused
            && !self.rail_shown.contains(&focused)
        {
            self.rail_focused = None;
        }
        if let Some(hovered) = self.rail_hovered
            && !self.rail_shown.contains(&hovered)
        {
            self.rail_hovered = None;
            self.rail_preview_due = false;
            self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
            self._rail_preview_timer = Task::ready(());
        }
    }

    fn rail_mark(&self, index: usize) -> Option<&PromptMark> {
        self.rail_marks.iter().find(|mark| mark.index == index)
    }

    fn rail_preview_mark(&self) -> Option<&PromptMark> {
        if let Some(index) = self.rail_focused {
            return self.rail_mark(index);
        }
        if self.rail_preview_due {
            let index = self.rail_hovered?;
            return self.rail_mark(index);
        }
        None
    }

    fn rail_preview_index(&self) -> Option<usize> {
        self.rail_preview_mark().map(|mark| mark.index)
    }

    fn rail_jump(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(mark) = self.rail_mark(index) {
            let row = mark.row;
            self.scroll_to_row(row, cx);
        }
    }

    fn rail_step(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(&first) = self.rail_shown.first() else {
            return;
        };
        let current = self.rail_focused.unwrap_or(first);
        let position = self.rail_shown.iter().position(|&index| index == current);
        let stepped = match (position, next) {
            (Some(at), true) => self.rail_shown.get(at + 1).copied(),
            (Some(at), false) => at
                .checked_sub(1)
                .and_then(|at| self.rail_shown.get(at))
                .copied(),
            (None, true) => self
                .rail_shown
                .iter()
                .copied()
                .find(|&index| index > current),
            (None, false) => self
                .rail_shown
                .iter()
                .copied()
                .rfind(|&index| index < current),
        };
        if let Some(index) = stepped {
            self.rail_focused = Some(index);
            self.rail_hovered = Some(index);
            self.rail_preview_due = true;
            self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
            self._rail_preview_timer = Task::ready(());
            cx.notify();
        }
    }

    fn rail_take_keyboard(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.rail_return_focus.is_none() {
            self.rail_return_focus = window.focused(cx);
        }
        if self.rail_return_focus.is_none() {
            self.rail_return_focus = self.thread_view_composer_focus.clone();
        }
        self.rail_focused = Some(index);
        self.rail_hovered = Some(index);
        self.rail_preview_due = true;
        self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
        self._rail_preview_timer = Task::ready(());
        let handle = self.rail_focus.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Clears a mark the keyboard had, without focusing anything: the caller
    /// decides where the keys go.
    pub(crate) fn forget_rail_keyboard(&mut self, _cx: &mut Context<Self>) {
        if self.rail_focused.take().is_none() {
            return;
        }
        self.rail_hovered = None;
        self.rail_preview_due = false;
        self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
        self._rail_preview_timer = Task::ready(());
        self.rail_return_focus = None;
    }

    fn rail_leave_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rail_focused = None;
        self.rail_hovered = None;
        self.rail_preview_due = false;
        self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
        self._rail_preview_timer = Task::ready(());
        let target = self
            .rail_return_focus
            .take()
            .or_else(|| self.thread_view_composer_focus.clone());
        if let Some(handle) = target {
            window.focus(&handle, cx);
        }
        cx.emit(TimelineEvent::RailEscaped);
        cx.notify();
    }

    fn rail_hover(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        if self.rail_hovered == Some(index) {
            return;
        }
        self.rail_hovered = Some(index);
        self.rail_preview_due = false;
        self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
        let generation = self.rail_hover_generation;
        self._rail_preview_timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PREVIEW_DELAY).await;
            this.update_in(cx, |this, _window, cx| {
                if this.rail_hover_generation == generation && this.rail_hovered == Some(index) {
                    this.rail_preview_due = true;
                    cx.notify();
                }
            })
            .ok();
        });
    }

    fn rail_unhover(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        // The preview stands over the mark it previews, so GPUI reports the pointer
        // as having left the mark while it is still on it. Only leave once the
        // pointer is truly off the mark's own bounds.
        let still_on_mark = self
            .rail_mark_bounds
            .get(&index)
            .is_some_and(|bounds| bounds.contains(&window.mouse_position()));
        if still_on_mark {
            return;
        }
        if self.rail_hovered == Some(index) && self.rail_focused != Some(index) {
            self.rail_hovered = None;
            self.rail_preview_due = false;
            self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
            self._rail_preview_timer = Task::ready(());
            cx.notify();
        }
    }

    /// The rail with one mark for each of the user's messages, at the right edge of the
    /// conversation, left of the scrollbar, and its preview beside it.
    pub(super) fn render_prompt_rail(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.rail_shown.is_empty() {
            return None;
        }
        let viewport = self.list.viewport_bounds();
        if viewport.size.width <= px(0.) || viewport.size.height <= px(0.) {
            return None;
        }
        let rail_x = viewport.right() - SCROLLBAR_WIDTH - RAIL_WIDTH;
        let rail_height = (viewport.size.height - self.bottom_inset.get()).max(px(0.));
        let mark_height = AgentText::Message.row_height(cx);
        let step = mark_height + MARK_GAP;
        let total_height = step * (self.rail_shown.len() as f32) - MARK_GAP;
        let top_pad = ((rail_height - total_height) / 2.).max(px(0.));
        let colors = cx.theme().colors();
        let strong = ui::strong_text(cx);
        let muted = colors.text_muted;
        self.rail_mark_bounds = self
            .rail_shown
            .iter()
            .enumerate()
            .map(|(at, &index)| {
                let top = viewport.top() + top_pad + step * (at as f32);
                (
                    index,
                    Bounds::from_corners(
                        point(rail_x, top),
                        point(rail_x + RAIL_WIDTH, top + mark_height),
                    ),
                )
            })
            .collect::<HashMap<_, _>>();
        let mut marks: Vec<AnyElement> = Vec::with_capacity(self.rail_shown.len());
        for &index in &self.rail_shown {
            let is_active = self.rail_active == Some(index);
            let is_focused = self.rail_focused == Some(index);
            let is_hovered = self.rail_hovered == Some(index);
            let line_color = if is_active || is_focused {
                strong
            } else if is_hovered {
                muted
            } else {
                colors.border_variant
            };
            let inner = div()
                .w(if is_active {
                    RAIL_WIDTH * 0.85
                } else {
                    RAIL_WIDTH * 0.6
                })
                .h(px(2.))
                .border_b_1()
                .border_color(line_color);
            let mut inner = inner;
            if is_focused {
                inner = inner.debug_selector(|| "prompt-rail-focused".into());
            }
            if is_active {
                inner = inner.debug_selector(|| "prompt-rail-active".into());
            }
            let mark = div()
                .id(("prompt-rail-mark", index))
                .debug_selector(move || format!("prompt-rail-mark-{index}"))
                .w(RAIL_WIDTH)
                .h(mark_height)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered {
                        this.rail_hover(index, window, cx);
                    } else {
                        this.rail_unhover(index, window, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.rail_jump(index, cx);
                        this.rail_take_keyboard(index, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(inner)
                .into_any_element();
            marks.push(mark);
        }
        let preview = match (
            self.rail_preview_mark(),
            self.rail_preview_index()
                .and_then(|i| self.rail_shown.iter().position(|&shown| shown == i)),
        ) {
            (Some(mark), Some(at)) => {
                let element = render_preview(mark, cx);
                let center_y = viewport.top() + top_pad + step * (at as f32) + mark_height / 2.;
                let label_height = AgentText::Caption.row_height(cx);
                let top = preview_top(
                    label_height,
                    mark.answer.is_some(),
                    center_y,
                    viewport.top(),
                    viewport.bottom() - self.bottom_inset.get(),
                );
                Some(
                    div()
                        .absolute()
                        .left(rail_x - PREVIEW_GAP - PREVIEW_MAX_WIDTH)
                        .top(top)
                        .child(element)
                        .into_any_element(),
                )
            }
            _ => None,
        };
        let rail = div()
            .debug_selector(|| "prompt-rail".into())
            .absolute()
            .left(rail_x)
            .top(viewport.top() + top_pad)
            .w(RAIL_WIDTH)
            .flex()
            .flex_col()
            .gap(MARK_GAP)
            .key_context("PromptRail")
            .track_focus(&self.rail_focus)
            .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| this.rail_step(true, cx)))
            .on_action(
                cx.listener(|this, _: &menu::SelectPrevious, _, cx| this.rail_step(false, cx)),
            )
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| {
                if let Some(index) = this.rail_focused {
                    this.rail_jump(index, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &menu::Cancel, window, cx| {
                this.rail_leave_keyboard(window, cx)
            }))
            .children(marks)
            .into_any_element();
        // The wrapper fills the timeline without taking part in its column,
        // so the rail and its preview stand beside the scrolling list, not in it.
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .child(rail)
                .children(preview)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_marks_keeps_first_last_and_active() {
        let cases: &[(usize, usize, Option<usize>, &[usize])] = &[
            (0, 5, None, &[]),
            (3, 0, Some(0), &[]),
            (5, 5, Some(4), &[0, 1, 2, 3, 4]),
            (5, 9, Some(0), &[0, 1, 2, 3, 4]),
            (200, 3, Some(199), &[0, 99, 199]),
            (200, 3, Some(57), &[0, 57, 199]),
            (200, 4, Some(57), &[0, 57, 128, 199]),
            (10, 4, Some(5), &[0, 2, 5, 9]),
            (10, 1, Some(3), &[0]),
            (10, 2, Some(3), &[0, 9]),
        ];
        for &(total, visible, active, expected) in cases {
            let shown = shown_marks(total, visible, active);
            assert_eq!(
                shown.as_slice(),
                expected,
                "total {total}, visible {visible}, active {active:?}"
            );
            assert!(shown.len() <= visible, "no more than fit: {shown:?}");
            assert!(
                shown.windows(2).all(|pair| pair[0] < pair[1]),
                "increasing: {shown:?}"
            );
            if total > 0 && visible > 0 {
                assert_eq!(shown.first(), Some(&0), "first is always there");
                if visible >= 2 && total > 1 {
                    assert_eq!(shown.last(), Some(&(total - 1)), "last is there");
                }
                if visible >= 3 {
                    if let Some(active) = active {
                        assert!(
                            shown.contains(&active),
                            "active {active} shown in {shown:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn active_prompt_is_the_last_at_or_above_the_top() {
        let rows = [0, 2, 4, 6];
        let cases: &[(usize, Option<usize>)] = &[
            (0, Some(0)),
            (1, Some(0)),
            (2, Some(1)),
            (3, Some(1)),
            (6, Some(3)),
            (99, Some(3)),
        ];
        for &(top, expected) in cases {
            assert_eq!(active_prompt(&rows, top), expected, "top {top}");
        }
        assert_eq!(active_prompt(&[], 0), None);
        assert_eq!(active_prompt(&[3, 5], 2), None);
    }

    #[test]
    fn answer_of_stops_at_the_next_user_message() {
        let answered = [
            EntryKind::User,
            EntryKind::Answer("first answer\nmore"),
            EntryKind::User,
            EntryKind::Answer("second answer"),
        ];
        assert_eq!(answer_of(&answered, 0).as_deref(), Some("first answer"));
        assert_eq!(answer_of(&answered, 2).as_deref(), Some("second answer"));

        let unanswered = [
            EntryKind::User,
            EntryKind::Other,
            EntryKind::User,
            EntryKind::Answer("second answer"),
        ];
        assert_eq!(
            answer_of(&unanswered, 0),
            None,
            "a failed turn shows no answer, not the next message's"
        );

        let blank = [
            EntryKind::User,
            EntryKind::Answer("  \n"),
            EntryKind::User,
            EntryKind::Answer("second answer"),
        ];
        assert_eq!(answer_of(&blank, 0), None, "a blank answer is no answer");

        let back_to_back = [
            EntryKind::User,
            EntryKind::User,
            EntryKind::Answer("second answer"),
        ];
        assert_eq!(answer_of(&back_to_back, 0), None);
        assert_eq!(
            answer_of(&back_to_back, 1).as_deref(),
            Some("second answer")
        );
        assert_eq!(answer_of(&answered, 3), None);
    }

    #[test]
    fn preview_top_stays_above_the_composer_and_below_the_top() {
        let label = gpui::px(18.);
        // A preview at the mark's centre, when the room below it is enough.
        assert_eq!(
            preview_top(label, true, gpui::px(200.), gpui::px(0.), gpui::px(600.)),
            gpui::px(200.)
        );
        // Two lines near the bottom: the top rises so the popover ends at the line.
        assert_eq!(
            preview_top(label, true, gpui::px(580.), gpui::px(0.), gpui::px(600.),),
            gpui::px(536.)
        );
        // One line near the bottom.
        assert_eq!(
            preview_top(label, false, gpui::px(580.), gpui::px(0.), gpui::px(600.),),
            gpui::px(558.)
        );
        // A window too short for the preview: it starts at the top of the view.
        assert_eq!(
            preview_top(label, true, gpui::px(30.), gpui::px(20.), gpui::px(70.),),
            gpui::px(20.)
        );
    }

    #[test]
    fn line_of_keeps_a_first_line_whole() {
        assert_eq!(line_of("  hello\nworld  ").as_deref(), Some("hello"));
        assert_eq!(
            line_of("😀 Привіт, це питання?\nвідповідь").as_deref(),
            Some("😀 Привіт, це питання?")
        );
        assert_eq!(line_of("\n  \n"), None);
        assert_eq!(line_of(""), None);
    }
}
