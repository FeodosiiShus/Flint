//! A narrow rail left of the scrollbar: one short mark for each message you sent, the one in
//! sight lit. Clicking a mark puts that message at the top; the rail can be focused too, and
//! the arrows then move between the marks, `Enter` jumps, and `Esc` returns to the field.

use std::collections::BTreeSet;

use super::super::attachments::without_all_markers;
use super::*;
use crate::design;
use menu::{Cancel, Confirm, SelectNext, SelectPrevious};
use theme::ActiveTheme as _;
use ui::keyboard_focus_ring;
use util::ResultExt as _;

/// The beginning of `text`: at most `max_chars` characters, cut on a whole character so a
/// Cyrillic letter or an emoji is never split, with an ellipsis when the rest is left out.
fn preview_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let end = text
        .char_indices()
        .nth(max_chars)
        .map_or(text.len(), |(end, _)| end);
    let mut cut = text.get(..end).unwrap_or(text).to_string();
    cut.push('…');
    cut
}

/// What a mark's popover shows: the message, and the first answer after it. A message made
/// only of pictures says "Image"; without an answer the popover shows only the message.
fn preview_texts(
    entries: &[ThreadEntry],
    prompt_row: usize,
    image_count: usize,
    pictures_known: bool,
) -> Vec<String> {
    let Some(ThreadEntry::User { text }) = entries.get(prompt_row) else {
        return Vec::new();
    };
    // While a stored tail is on screen its pictures are not kept, and the caller passes 0
    // with `pictures_known` false, so its markers are stripped wholesale; otherwise only
    // its own pictures' markers go.
    let shown = if image_count == 0 && !pictures_known {
        without_all_markers(text.as_ref()).trim().to_string()
    } else {
        shown_text(text.as_ref(), image_count).to_string()
    };
    let mut texts = vec![if shown.trim().is_empty() {
        "Image".to_string()
    } else {
        preview_text(shown.trim(), design::MESSAGE_PREVIEW_CHARS)
    }];
    for entry in entries.iter().skip(prompt_row + 1) {
        match entry {
            ThreadEntry::User { .. } => break,
            ThreadEntry::Assistant { text, .. } => {
                // An answer can begin with a picture or a file and only then have text.
                if !text.trim().is_empty() {
                    texts.push(preview_text(text.trim(), design::MESSAGE_PREVIEW_CHARS));
                    break;
                }
            }
            ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => {}
        }
    }
    texts
}

/// Which message indices get a mark: every one, or an even selection that always keeps the
/// first, the last and the one in sight. `slot` is the height one mark may take.
fn marks(count: usize, slot: Pixels, height: Pixels, current: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let cap = ((height / slot) as usize).max(3).min(count);
    if cap >= count {
        return (0..count).collect();
    }
    let mut picked = BTreeSet::new();
    picked.insert(0);
    picked.insert(count - 1);
    picked.insert(current.min(count - 1));
    for step in 0..count {
        if picked.len() >= cap {
            break;
        }
        let index = (step as f32 + 0.5) * count as f32 / cap as f32;
        picked.insert((index as usize).min(count - 1));
    }
    picked.into_iter().collect()
}

/// The centre of the slot of `index` when `count` marks spread over `height`.
fn slot_centre(index: usize, count: usize, height: Pixels) -> Pixels {
    if count == 0 {
        return height / 2.;
    }
    height * (index as f32 + 0.5) / count as f32
}

/// The top and height of the box that takes a click on the mark at `centre`: the mark with
/// room around it, but never taller than the slot it stands in, so that in a dense rail a
/// neighbour's box never covers this mark.
fn hit_box(centre: Pixels, mark_height: Pixels, pitch: Pixels) -> (Pixels, Pixels) {
    let height = (mark_height + px(8.)).min(pitch);
    (centre - height / 2., height)
}

impl Timeline {
    /// The rows of the messages you sent.
    pub(in crate::thread_view) fn prompt_rows(&self, cx: &App) -> Vec<usize> {
        self.thread
            .read(cx)
            .shown_entries()
            .iter()
            .enumerate()
            .filter_map(|(row, entry)| matches!(entry, ThreadEntry::User { .. }).then_some(row))
            .collect()
    }

    /// The index, among your messages, of the last one at or above the top of the view.
    pub(in crate::thread_view) fn active_prompt(&self, prompts: &[usize]) -> usize {
        let top = self.list.logical_scroll_top().item_ix;
        prompts
            .iter()
            .rposition(|&row| row <= top)
            .unwrap_or(0)
            .min(prompts.len().saturating_sub(1))
    }

    /// Whether the rail stands in a conversation `width` wide and `height` high: at least two
    /// of your messages, a conversation taller than the view, room beside the column, and no
    /// subagent open in place of it.
    pub(in crate::thread_view) fn message_rail_visible(
        &self,
        width: Pixels,
        height: Pixels,
        cx: &App,
    ) -> bool {
        if self.opened.is_some() || height <= px(0.) || width <= px(0.) {
            return false;
        }
        // The room beside the centred column, less the scrollbar and the gaps around the rail,
        // measured from the list's own left edge so a panel beside the conversation is not
        // counted as room.
        let left = self.list.viewport_bounds().left();
        let column_right = (width - design::COLUMN_WIDTH - design::COLUMN_MARGIN * 2.) / 2.
            + design::COLUMN_MARGIN
            + design::COLUMN_WIDTH;
        let rail_left =
            left + width - SCROLLBAR_WIDTH - design::MESSAGE_RAIL_GAP - design::MESSAGE_RAIL_WIDTH;
        if rail_left < left + column_right + design::MESSAGE_RAIL_GAP {
            return false;
        }
        if self.prompt_rows(cx).len() < 2 {
            return false;
        }
        let list = &self.list;
        let last_row = list.item_count().saturating_sub(1);
        let visible_bottom = list.viewport_bounds().bottom() - self.bottom_inset.get();
        // A measured end that clears the composer fits the view. Rows below the screen may not
        // have been measured yet, which also says that the end is below the screen, as does a
        // scrollbar that can move at all.
        if let Some(last) = list.bounds_for_item(last_row)
            && last.bottom() <= visible_bottom + px(1.)
            && list.max_offset_for_scrollbar().y <= px(0.)
        {
            return false;
        }
        list.max_offset_for_scrollbar().y > px(0.)
            || list
                .bounds_for_item(last_row)
                .is_some_and(|bounds| bounds.bottom() > visible_bottom + px(1.))
    }

    /// The popover beside the mark of `prompt_row` when it is pointed at: the beginning of
    /// the message and of its answer, on a raised surface left of the rail. It is a child of
    /// the mark's hit box, so it starts at the hit box's top, at the mark.
    fn render_message_preview(&self, prompt_row: usize, cx: &App) -> AnyElement {
        let thread = self.thread.read(cx);
        let (image_count, pictures_known) = match thread.shown_images(prompt_row) {
            Some(images) => (images.len(), true),
            None => (0, false),
        };
        let texts = preview_texts(
            thread.shown_entries(),
            prompt_row,
            image_count,
            pictures_known,
        );
        let mut card = div()
            .debug_selector(move || format!("message-preview-{prompt_row}"))
            .absolute()
            .right_full()
            .mr(design::MESSAGE_PREVIEW_GAP)
            .top(px(0.))
            .w(design::MESSAGE_PREVIEW_WIDTH)
            .p(design::MESSAGE_PREVIEW_PADDING)
            .rounded(ui::GLASS_RADIUS_LARGE)
            .popup_surface(cx)
            .flex()
            .flex_col()
            .gap(design::MESSAGE_PREVIEW_TEXT_GAP)
            .occlude();
        for (index, text) in texts.iter().enumerate() {
            card = card.child(
                div()
                    .debug_selector(move || format!("message-preview-{prompt_row}-text-{index}"))
                    .child(
                        Label::new(text.clone())
                            .size(LabelSize::Small)
                            .line_clamp(3)
                            .color(if index == 0 {
                                Color::Default
                            } else {
                                Color::Muted
                            }),
                    ),
            );
        }
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(0.))
            .child(card)
            .into_any_element()
    }

    pub(in crate::thread_view) fn rail_is_focused(&self, window: &Window) -> bool {
        self.rail_focus.is_focused(window)
    }

    /// The shown mark of the rail, as an index among your messages: the keyboard's mark, or
    /// in its stead the nearest shown mark to the message in sight, so that the steps begin
    /// at the highlighted mark.
    fn shown_prompt(&self, prompts: &[usize], shown: &[usize], active: usize) -> usize {
        let wanted = match self.focused_prompt {
            Some(index) if shown.contains(&index) => index,
            _ => active,
        };
        if shown.contains(&wanted) {
            return wanted;
        }
        shown
            .iter()
            .copied()
            .min_by_key(|&index| index.abs_diff(wanted))
            .unwrap_or(active)
            .min(prompts.len().saturating_sub(1))
    }

    /// Moves the keyboard between the marks, clamping at the first and the last one.
    fn step_rail(
        &mut self,
        step: isize,
        prompts: &[usize],
        shown: &[usize],
        active: usize,
        _window: &Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.shown_prompt(prompts, shown, active);
        let Some(position) = shown.iter().position(|&index| index == current) else {
            return;
        };
        let last = shown.len().saturating_sub(1);
        let next = (position as isize + step).clamp(0, last as isize) as usize;
        self.focused_prompt = shown.get(next).copied();
        cx.notify();
    }

    /// Jumps to the mark whose preview stands, as a click on it does: the keyboard's mark
    /// while it is still shown, and in its stead the mark in sight.
    fn confirm_rail(
        &mut self,
        prompts: &[usize],
        shown: &[usize],
        active: usize,
        _window: &Window,
        cx: &mut Context<Self>,
    ) {
        let index = self.shown_prompt(prompts, shown, active);
        let Some(&row) = prompts.get(index) else {
            return;
        };
        self.hovered_prompt = None;
        self.focused_prompt = Some(index);
        self.scroll_to_row(row, cx);
    }

    /// Gives the keyboard back to the message field and takes the preview away.
    fn leave_rail(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.focused_prompt = None;
        cx.emit(TimelineEvent::RailGone);
        cx.notify();
    }

    /// The marks for `prompts`, the one at `active` lit, over a rail `height` high.
    pub(in crate::thread_view) fn render_message_rail(
        &self,
        height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let prompts = self.prompt_rows(cx);
        if prompts.len() < 2 {
            return None;
        }
        let active = self.active_prompt(&prompts);
        let slot = if prompts.len() as f32 * design::MESSAGE_MARK_STEP.as_f32() <= height.as_f32() {
            design::MESSAGE_MARK_STEP
        } else {
            design::MESSAGE_MARK_MIN_SLOT
        };
        let shown = marks(prompts.len(), slot, height, active);
        let shown_count = shown.len();
        let is_focused = self.rail_is_focused(window);
        let shown_prompt = self.shown_prompt(&prompts, &shown, active);
        let fill = cx.theme().colors().text_muted;
        let active_fill = ui::strong_text(cx);
        let ring_color = cx.theme().colors().border_focused;
        let step_prompts = std::rc::Rc::new(prompts.clone());
        let step_shown = std::rc::Rc::new(shown.clone());
        let step_active = active;
        let confirm_prompts = step_prompts.clone();
        let confirm_shown = step_shown.clone();
        let next_prompts = step_prompts.clone();
        let next_shown = step_shown.clone();
        let mut container = div()
            .id("thread-message-rail")
            .debug_selector(|| "thread-message-rail".into())
            .key_context("AgentMessageRail")
            .track_focus(&self.rail_focus)
            .tab_index(-1)
            .role(gpui::Role::ListBox)
            .aria_label("Your messages")
            .capture_action(cx.listener(move |this, _: &SelectNext, window, cx| {
                this.step_rail(1, &next_prompts, &next_shown, step_active, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(move |this, _: &SelectPrevious, window, cx| {
                this.step_rail(-1, &step_prompts, &step_shown, step_active, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(move |this, _: &Confirm, window, cx| {
                this.confirm_rail(&confirm_prompts, &confirm_shown, step_active, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(move |this, _: &Cancel, window, cx| {
                this.leave_rail(window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(
                move |_: &mut Self, _: &editor::actions::Tab, window, cx| {
                    window.focus_next(cx);
                    cx.stop_propagation();
                },
            ))
            .capture_action(cx.listener(
                move |_: &mut Self, _: &editor::actions::Backtab, window, cx| {
                    window.focus_prev(cx);
                    cx.stop_propagation();
                },
            ))
            .when(is_focused, |container| {
                container.shadow(vec![keyboard_focus_ring(ring_color)])
            })
            .relative()
            .w(design::MESSAGE_RAIL_WIDTH)
            .h(height)
            .flex_none();
        for (position, &index) in shown.iter().enumerate() {
            let Some(&row) = prompts.get(index) else {
                continue;
            };
            let is_active = index == active;
            let mark_height = if is_active {
                design::MESSAGE_MARK_ACTIVE_HEIGHT
            } else {
                design::MESSAGE_MARK_HEIGHT
            };
            let mark_width = if is_active {
                design::MESSAGE_MARK_ACTIVE_WIDTH
            } else {
                design::MESSAGE_MARK_WIDTH
            };
            let pitch = height / shown_count as f32;
            let (hit_top, hit_height) = hit_box(
                slot_centre(position, shown_count, height),
                mark_height,
                pitch,
            );
            let hovered = self.hovered_prompt == Some(index);
            let keyboard = is_focused && index == shown_prompt;
            let previewed = hovered || keyboard;
            let hit_timeline = self.this.clone();
            let hit = div()
                .id(SharedString::from(format!("message-mark-hit-{index}")))
                .debug_selector(move || format!("message-mark-hit-{index}"))
                .absolute()
                .left_0()
                .w(design::MESSAGE_RAIL_WIDTH)
                .top(hit_top)
                .h(hit_height)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_hover({
                    let hover_timeline = self.this.clone();
                    move |&is_hovered, _, cx| {
                        hover_timeline
                            .update(cx, |this, cx| {
                                if is_hovered {
                                    this.hovered_prompt = Some(index);
                                } else if this.hovered_prompt == Some(index) {
                                    this.hovered_prompt = None;
                                }
                                cx.notify();
                            })
                            .log_err();
                    }
                })
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default();
                })
                .when(previewed, |hit| {
                    hit.child(self.render_message_preview(row, cx))
                })
                .on_click(move |_, _, cx| {
                    hit_timeline
                        .update(cx, |this, cx| {
                            this.hovered_prompt = None;
                            this.focused_prompt = None;
                            this.scroll_to_row(row, cx);
                        })
                        .log_err();
                })
                .child(
                    div()
                        .flex_none()
                        .debug_selector(move || format!("message-mark-{index}"))
                        .w(mark_width)
                        .h(mark_height)
                        .rounded_full()
                        .bg(if is_active { active_fill } else { fill }),
                );
            container = container.child(hit);
        }
        Some(container.into_any_element())
    }

    /// The rail left of the scrollbar, when it stands: a column that holds the marks in their
    /// even slots over the height the list has above the composer.
    pub(super) fn render_message_rail_row(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bounds = self.list.viewport_bounds();
        let height = bounds.size.height - self.bottom_inset.get();
        let visible = self.message_rail_visible(bounds.size.width, height, cx);
        if !visible && self.hovered_prompt.is_some() {
            self.hovered_prompt = None;
            cx.notify();
        }
        let rail = if visible {
            self.render_message_rail(height, window, cx)
        } else {
            None
        };
        if !visible && self.rail_focus.is_focused(window) {
            self.focused_prompt = None;
            let timeline = self.this.clone();
            let rail_focus = self.rail_focus.clone();
            window.defer(cx, move |window, cx| {
                if rail_focus.is_focused(window) {
                    timeline
                        .update(cx, |this, cx| {
                            this.focused_prompt = None;
                            cx.emit(TimelineEvent::RailGone);
                            cx.notify();
                        })
                        .log_err();
                }
            });
            cx.notify();
        }
        let mut row = h_flex()
            .absolute()
            .top_0()
            .right_0()
            .bottom(self.bottom_inset.get())
            .items_center()
            .pr(SCROLLBAR_WIDTH + design::MESSAGE_RAIL_GAP);
        if let Some(rail) = rail {
            row = row.flex_none().child(rail);
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_keep_the_first_the_last_and_the_one_in_sight() {
        let picked = marks(200, design::MESSAGE_MARK_MIN_SLOT, px(600.), 137);
        assert!(picked.contains(&0));
        assert!(picked.contains(&199));
        assert!(picked.contains(&137));
        assert!(picked.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(
            picked.len() as f32 * design::MESSAGE_MARK_MIN_SLOT.as_f32() <= 600.,
            "marks never overlap: {} marks",
            picked.len()
        );
    }

    #[test]
    fn a_short_rail_keeps_every_message() {
        assert_eq!(
            marks(5, design::MESSAGE_MARK_MIN_SLOT, px(600.), 2),
            vec![0, 1, 2, 3, 4]
        );
        assert_eq!(
            marks(1, design::MESSAGE_MARK_MIN_SLOT, px(600.), 0),
            vec![0]
        );
        assert!(marks(0, design::MESSAGE_MARK_MIN_SLOT, px(600.), 0).is_empty());
    }

    #[test]
    fn a_dense_marks_click_box_never_covers_its_neighbours() {
        // Marks 4 px apart: each box is its slot, so the boxes only touch.
        let (top, height) = hit_box(px(2.), px(2.), px(4.));
        assert_eq!((top, height), (px(0.), px(4.)));
        let (next_top, next_height) = hit_box(px(6.), px(2.), px(4.));
        assert_eq!(next_top, top + height);
        assert_eq!(next_height, px(4.));
        // A lit mark is taller, but its box still ends where the next slot begins.
        let (lit_top, lit_height) = hit_box(px(2.), design::MESSAGE_MARK_ACTIVE_HEIGHT, px(4.));
        assert_eq!(lit_top + lit_height, px(4.));
        // A mark with room around it keeps the room.
        assert_eq!(hit_box(px(50.), px(2.), px(100.)), (px(45.), px(10.)));
    }

    #[test]
    fn a_preview_cut_never_splits_a_letter_or_an_emoji() {
        assert_eq!(preview_text("hello", 10), "hello");
        assert_eq!(preview_text("hello world", 5), "hello…");
        assert_eq!(preview_text("привет мир", 6), "привет…");
        assert_eq!(preview_text("a🎉b🎉c", 3), "a🎉b…");
        assert!(preview_text("привет 🎉abc", 8).ends_with('…'));
    }

    #[gpui::test]
    async fn a_preview_skips_empty_answers_and_strips_markers_without_pictures(
        cx: &mut gpui::TestAppContext,
    ) {
        // No pictures are kept for these entries (as on a stored tail), so the marker goes.
        let entries = vec![
            ThreadEntry::User {
                text: "[Image #1]".into(),
            },
            ThreadEntry::Assistant {
                text: String::new(),
                markdown: cx.new(|cx| Markdown::new("".into(), None, None, cx)),
            },
            ThreadEntry::Assistant {
                text: "the answer".to_string(),
                markdown: cx.new(|cx| Markdown::new("the answer".into(), None, None, cx)),
            },
            ThreadEntry::User {
                text: "next".into(),
            },
        ];
        assert_eq!(
            preview_texts(&entries, 0, 0, false),
            vec!["Image".to_string(), "the answer".to_string()]
        );
        assert_eq!(
            preview_texts(&entries, 0, 0, true),
            vec!["[Image #1]".to_string(), "the answer".to_string()],
            "a known message without pictures keeps its text as typed"
        );
    }

    #[test]
    fn slots_spread_over_the_height() {
        assert_eq!(slot_centre(0, 2, px(100.)), px(25.));
        assert_eq!(slot_centre(1, 2, px(100.)), px(75.));
        assert_eq!(slot_centre(0, 1, px(100.)), px(50.));
        assert!(slot_centre(2, 5, px(100.)) > slot_centre(1, 5, px(100.)));
    }
}
