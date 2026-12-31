//! A rail with one mark for each of the user's own messages, to jump through a long
//! conversation. Marks are `prompt-rail-mark-{n}` by their order among the user's
//! messages, the one in sight additionally draws `prompt-rail-active` inside itself,
//! and a mark the keyboard is on draws `prompt-rail-focused` inside itself. The
//! preview popover is `prompt-rail-preview`; its user line is
//! `prompt-rail-preview-user: …` with the shown text's first line, or `Image` for a
//! message of only pictures, and its answer line is
//! `prompt-rail-preview-answer: …` with the first line of the answer that follows,
//! the way a link preview names its text.

use gpui::{AnyElement, App, Pixels, SharedString};
use ui::prelude::*;

use super::super::attachments::shown_text;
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
/// How much room on every side of the window a preview keeps.
pub(super) const PREVIEW_MARGIN: Pixels = gpui::px(8.);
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
    let mut marks: Vec<PromptMark> = Vec::new();
    for (row, entry) in entries.iter().enumerate() {
        let ThreadEntry::User { text } = entry else {
            continue;
        };
        let image_count = thread.shown_images(row).map_or(0, |images| images.len());
        let shown = shown_text(text.as_ref(), image_count);
        let user: SharedString = line_of(&shown).unwrap_or_else(|| "Image".into());
        let answer = entries.iter().skip(row + 1).find_map(|next| match next {
            ThreadEntry::User { .. } => None,
            ThreadEntry::Assistant { text, .. } => line_of(text),
            ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => None,
        });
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

/// The first non-empty line of `text`, trimmed. No byte index is cut, so a line in any
/// language stays whole.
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
            (200, 3, Some(199), &[0, 199]),
            (200, 3, Some(57), &[0, 57, 199]),
            (200, 4, Some(57), &[0, 57, 99, 199]),
            (10, 4, Some(5), &[0, 4, 5, 9]),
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
