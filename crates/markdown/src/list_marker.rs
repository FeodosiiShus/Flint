use crate::parser::{MarkdownEvent, MarkdownTag, MarkdownTagEnd};
use crate::{CheckboxToggleCallback, MarkdownStyle, ReadingStyle};
use gpui::{
    AnyElement, ElementId, Hsla, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Pixels, Styled as _, TextRun, TextStyle, Window, div, px,
};
use std::ops::Range;
use ui::{Checkbox, Clickable as _, ToggleState, h_flex};

const LIST_MARKER_GAP: Pixels = px(4.);

/// The box of a task. `line_height` is that of its text, which the box is centred on.
pub(crate) fn task(
    id: ElementId,
    checked: bool,
    on_toggle: Option<(CheckboxToggleCallback, Range<usize>)>,
    marker_start: usize,
    width: Option<Pixels>,
    line_height: Option<Pixels>,
) -> AnyElement {
    let checkbox = Checkbox::new(id, ToggleState::from(checked));
    let checkbox = if let Some((on_toggle, source_range)) = on_toggle {
        checkbox
            .on_click(move |_state, window, cx| {
                on_toggle(source_range.clone(), !checked, window, cx);
            })
            .into_any_element()
    } else {
        checkbox.visualization_only(true).into_any_element()
    };
    let Some(width) = width else {
        return checkbox;
    };
    let marker = h_flex().w(width).flex_none();
    let marker = match line_height {
        Some(line_height) => marker.h(line_height),
        None => marker.pt(px(4.)),
    };
    marker
        .child(
            div()
                .debug_selector(move || format!("markdown-task-marker-{marker_start}"))
                .child(checkbox),
        )
        .into_any_element()
}

pub(crate) fn numbered(
    bullet_index: u64,
    last_bullet_number: Option<u64>,
    marker_start: usize,
    reading: Option<(&ReadingStyle, Hsla)>,
    style: &MarkdownStyle,
    text_style: &TextStyle,
    window: &Window,
) -> AnyElement {
    if let Some((reading, color)) = reading {
        return reading_numbered(bullet_index, reading, color);
    }
    let last_bullet_number = last_bullet_number.unwrap_or(bullet_index);
    let minimum = if last_bullet_number >= 100 {
        style.list_wide_marker_width.or(style.list_marker_width)
    } else {
        style.list_marker_width
    };
    let width = minimum.map(|minimum| {
        let marker = format!("{last_bullet_number}.");
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let run = TextRun {
            len: marker.len(),
            font: text_style.font(),
            ..Default::default()
        };
        let text_width = window
            .text_system()
            .layout_line(&marker, font_size, &[run], None)
            .width;
        minimum.max(text_width + LIST_MARKER_GAP)
    });
    let mut marker = div().debug_selector(move || format!("markdown-list-marker-{marker_start}"));
    if let Some(width) = width {
        marker = marker
            .w(width)
            .pr(LIST_MARKER_GAP)
            .flex_none()
            .whitespace_nowrap();
    }
    if let Some(color) = style.list_marker_color {
        marker = marker.text_color(color);
    }
    marker
        .child(format!("{}.", bullet_index))
        .into_any_element()
}

fn reading_numbered(bullet_index: u64, reading: &ReadingStyle, color: Hsla) -> AnyElement {
    let width = if bullet_index >= 100 {
        reading.list_wide_marker_width
    } else {
        reading.list_marker_width
    };
    div()
        .w(width)
        .flex_none()
        .text_color(color)
        .child(format!("{}.", bullet_index))
        .into_any_element()
}

pub(crate) fn last_bullet_number(first: u64, events: &[(Range<usize>, MarkdownEvent)]) -> u64 {
    let mut list_depth = 0usize;
    let mut item_count = 0u64;
    for (_, event) in events {
        match event {
            MarkdownEvent::Start(MarkdownTag::List(_)) => list_depth += 1,
            MarkdownEvent::End(MarkdownTagEnd::List(_)) => {
                list_depth = list_depth.saturating_sub(1);
                if list_depth == 0 {
                    break;
                }
            }
            MarkdownEvent::Start(MarkdownTag::Item) if list_depth == 1 => {
                item_count += 1;
            }
            _ => {}
        }
    }
    first + item_count.saturating_sub(1)
}
