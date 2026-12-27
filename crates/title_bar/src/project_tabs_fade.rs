use std::ops::Range;

use gpui::{
    AnyElement, App, Bounds, Corners, Hsla, IntoElement, ParentElement, Pixels, ScrollHandle,
    Styled, canvas, div, point, px, size,
};
use smallvec::SmallVec;
use ui::{PILL_TAB_GAP, prelude::*};

const PROJECT_TABS_FADE_WIDTH: Pixels = px(24.);
const CUT_TAB_FADE_STEP: Pixels = px(1.);

#[derive(Debug, PartialEq)]
struct CutTabFade {
    columns: Range<Pixels>,
    opaque_at_end: bool,
}

fn cut_tab_fades(
    viewport: Bounds<Pixels>,
    scroll_offset: Pixels,
    tab_bounds: impl IntoIterator<Item = Bounds<Pixels>>,
) -> SmallVec<[CutTabFade; 2]> {
    let mut fades = SmallVec::new();
    for bounds in tab_bounds {
        let left = bounds.left() + scroll_offset;
        let right = bounds.right() + scroll_offset;
        if left < viewport.left() && right > viewport.left() {
            let width = PROJECT_TABS_FADE_WIDTH
                .min(viewport.left() - left)
                .min(viewport.size.width);
            fades.push(CutTabFade {
                columns: viewport.left()..viewport.left() + width,
                opaque_at_end: false,
            });
        }
        if left < viewport.right() && right > viewport.right() {
            let width = PROJECT_TABS_FADE_WIDTH
                .min(right - viewport.right())
                .min(viewport.size.width);
            fades.push(CutTabFade {
                columns: viewport.right() - width..viewport.right(),
                opaque_at_end: true,
            });
        }
    }
    fades
}

fn render_cut_tab_fade(fade: &CutTabFade, background: Hsla) -> impl IntoElement {
    let width = fade.columns.end - fade.columns.start;
    let step_count = (width / CUT_TAB_FADE_STEP).ceil().max(1.) as usize;
    let opaque_at_end = fade.opaque_at_end;
    h_flex()
        .debug_selector(move || {
            if opaque_at_end {
                "PROJECT_TABS_FADE_RIGHT".into()
            } else {
                "PROJECT_TABS_FADE_LEFT".into()
            }
        })
        .size_full()
        .children((0..step_count).map(move |step| {
            let progress = (step as f32 + 0.5) / step_count as f32;
            div()
                .relative()
                .flex_1()
                .h_full()
                .opacity(if opaque_at_end {
                    progress
                } else {
                    1. - progress
                })
                .bg(background)
                .child(ui::frame_image_layer(Corners::default()))
        }))
}

fn cut_tab_fade_layer(
    scroll_handle: ScrollHandle,
    tab_count: usize,
    background: Hsla,
) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            if window.on_glass_surface() || !background.is_opaque() {
                return SmallVec::<[AnyElement; 2]>::new();
            }
            let viewport = scroll_handle.bounds();
            let max_offset = scroll_handle.max_offset().x;
            if max_offset <= Pixels::ZERO
                || viewport.size.width <= Pixels::ZERO
                || viewport.size.height <= Pixels::ZERO
            {
                return SmallVec::new();
            }
            let offset = scroll_handle.offset().x;
            let at_end = -offset >= max_offset;
            let height = viewport.size.height;
            cut_tab_fades(
                viewport,
                offset,
                (0..tab_count).filter_map(|index| scroll_handle.bounds_for_item(index)),
            )
            .into_iter()
            .filter(|fade| !(fade.opaque_at_end && at_end))
            .map(|fade| {
                let width = fade.columns.end - fade.columns.start;
                let mut element = render_cut_tab_fade(&fade, background).into_any_element();
                element.prepaint_as_root(
                    point(fade.columns.start, viewport.top()),
                    size(width, height).into(),
                    window,
                    cx,
                );
                element
            })
            .collect()
        },
        |_, fades, window, cx| {
            for mut fade in fades {
                fade.paint(window, cx);
            }
        },
    )
    .absolute()
}

pub(crate) fn project_tabs_row(
    tab_elements: Vec<AnyElement>,
    menu: Option<AnyElement>,
    scroll_handle: &ScrollHandle,
    selector: &'static str,
    cx: &App,
) -> AnyElement {
    let tab_count = tab_elements.len();
    let background = cx.theme().colors().background;
    div()
        .relative()
        .h_full()
        .flex_shrink_1()
        .min_w_0()
        .child(
            h_flex()
                .id("project-tabs")
                .debug_selector(move || selector.into())
                .h_full()
                .w_full()
                .min_w_0()
                .gap(PILL_TAB_GAP)
                .overflow_x_scroll()
                .track_scroll(scroll_handle)
                .children(tab_elements)
                .children(menu),
        )
        .child(cut_tab_fade_layer(
            scroll_handle.clone(),
            tab_count,
            background,
        ))
        .into_any_element()
}
