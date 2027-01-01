//! A narrow rail left of the scrollbar: one short mark for each message you sent, the one in
//! sight lit. Clicking a mark puts that message at the top.

use std::collections::BTreeSet;

use super::*;
use crate::design;
use theme::ActiveTheme as _;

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

    /// The marks for `prompts`, the one at `active` lit, over a rail `height` high.
    pub(in crate::thread_view) fn render_message_rail(
        &self,
        height: Pixels,
        cx: &App,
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
        let fill = cx.theme().colors().text_muted;
        let active_fill = ui::strong_text(cx);
        let mut container = div()
            .id("thread-message-rail")
            .debug_selector(|| "thread-message-rail".into())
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
            let timeline = self.this.clone();
            let pitch = height / shown_count as f32;
            let (hit_top, hit_height) = hit_box(
                slot_centre(position, shown_count, height),
                mark_height,
                pitch,
            );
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
                .on_click(move |_, _, cx| {
                    timeline
                        .update(cx, |this, cx| this.scroll_to_row(row, cx))
                        .ok();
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
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bounds = self.list.viewport_bounds();
        let height = bounds.size.height - self.bottom_inset.get();
        let visible = self.message_rail_visible(bounds.size.width, height, cx);
        let rail = if visible {
            self.render_message_rail(height, cx)
        } else {
            None
        };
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
    fn slots_spread_over_the_height() {
        assert_eq!(slot_centre(0, 2, px(100.)), px(25.));
        assert_eq!(slot_centre(1, 2, px(100.)), px(75.));
        assert_eq!(slot_centre(0, 1, px(100.)), px(50.));
        assert!(slot_centre(2, 5, px(100.)) > slot_centre(1, 5, px(100.)));
    }
}
