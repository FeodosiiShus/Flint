use std::ops::Range;

use gpui::{
    AnyElement, App, Bounds, Hsla, IntoElement, ParentElement, Pixels, ScrollHandle, Styled,
    canvas, div, linear_color_stop, linear_gradient, point, px, size,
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

fn fade_selector(opaque_at_end: bool) -> String {
    if opaque_at_end {
        "PROJECT_TABS_FADE_RIGHT".into()
    } else {
        "PROJECT_TABS_FADE_LEFT".into()
    }
}

fn render_cut_tab_fade(fade: &CutTabFade, background: Hsla, shows_picture: bool) -> AnyElement {
    let width = fade.columns.end - fade.columns.start;
    let opaque_at_end = fade.opaque_at_end;
    if !shows_picture {
        let clear = background.opacity(0.);
        let gradient = if opaque_at_end {
            linear_gradient(
                90.,
                linear_color_stop(clear, 0.),
                linear_color_stop(background, 1.),
            )
        } else {
            linear_gradient(
                90.,
                linear_color_stop(background, 0.),
                linear_color_stop(clear, 1.),
            )
        };
        return div()
            .debug_selector(move || fade_selector(opaque_at_end))
            .size_full()
            .bg(gradient)
            .into_any_element();
    }
    let strips = canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let step_count = (width / CUT_TAB_FADE_STEP).ceil().max(1.) as usize;
            // The layout of a row of equal elements adds up their widths in device pixels,
            // rounds each edge from the left of the row and only then moves it to its place.
            // The strips do the same, so that they cover the same pixels.
            let scale_factor = window.scale_factor();
            let strip_width = width.as_f32() * scale_factor / step_count as f32;
            let mut offset = 0.;
            let mut left = bounds.left();
            let strips = (0..step_count).map(|step| {
                let progress = (step as f32 + 0.5) / step_count as f32;
                offset += strip_width;
                let right = bounds.left() + window.pixel_snap(px(offset / scale_factor));
                let strip =
                    Bounds::from_corners(point(left, bounds.top()), point(right, bounds.bottom()));
                left = right;
                let opacity = if opaque_at_end {
                    progress
                } else {
                    1. - progress
                };
                (strip, opacity)
            });
            let strips: SmallVec<[_; 24]> = strips.collect();
            ui::paint_frame_image_strips(bounds, strips, background, window, cx);
        },
    )
    .size_full();
    div()
        .debug_selector(move || fade_selector(opaque_at_end))
        .size_full()
        .child(strips)
        .into_any_element()
}

fn cut_tab_fade_layer(
    scroll_handle: ScrollHandle,
    tab_count: usize,
    background: Hsla,
) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            if !background.is_opaque() {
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
            let shows_picture =
                ui::has_background_image(ui::BackgroundImageTarget::EditorAndTools, window, cx);
            cut_tab_fades(
                viewport,
                offset,
                (0..tab_count).filter_map(|index| scroll_handle.bounds_for_item(index)),
            )
            .into_iter()
            .filter(|fade| !(fade.opaque_at_end && at_end))
            .map(|fade| {
                let width = fade.columns.end - fade.columns.start;
                let mut element = render_cut_tab_fade(&fade, background, shows_picture);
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Render, TestAppContext, Window};

    struct Row(ScrollHandle);

    impl Render for Row {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let tabs = (0..20)
                .map(|_| div().flex_none().w(px(100.)).h_full().into_any_element())
                .collect();
            div()
                .w(px(530.))
                .h(px(28.))
                .child(project_tabs_row(tabs, None, &self.0, "TABS", cx))
        }
    }

    #[gpui::test]
    fn a_cut_edge_works_out_the_picture_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let handle = ScrollHandle::new();
        let (_, cx) = cx.add_window_view({
            let handle = handle.clone();
            move |window, cx| {
                ui::set_test_background_image(window, cx);
                Row(handle)
            }
        });
        cx.run_until_parked();
        handle.set_offset(point(px(-250.), px(0.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        };
        draw(cx);
        assert!(cx.debug_bounds("PROJECT_TABS_FADE_LEFT").is_some());
        assert!(cx.debug_bounds("PROJECT_TABS_FADE_RIGHT").is_some());

        let before = ui::background_image_geometry_count();
        draw(cx);
        assert_eq!(
            ui::background_image_geometry_count() - before,
            2,
            "once for each cut edge, however wide the fade is"
        );
    }
}
