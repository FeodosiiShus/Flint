use component::{Component, ComponentScope, example_group, single_example};

use crate::{ScrollAxes, Scrollbars, WithScrollbar as _, prelude::*};

/// Lines of text that are longer and more than fit, with their scrollbars.
fn scrolled(id: &'static str, axes: ScrollAxes, window: &mut Window, cx: &mut App) -> AnyElement {
    let lines = (1..=12).map(|line| {
        Label::new(format!(
            "{line}. A line of text that is longer than its part"
        ))
        .color(Color::Muted)
        .into_any_element()
    });
    let scroll_handle = window
        .use_keyed_state(id, cx, |_, _| gpui::ScrollHandle::new())
        .read(cx)
        .clone();
    div()
        .w(px(180.))
        .h(px(110.))
        .child(
            div()
                .id(id)
                .size_full()
                .p_2()
                .overflow_scroll()
                .whitespace_nowrap()
                .track_scroll(&scroll_handle)
                .child(v_flex().w(px(320.)).children(lines)),
        )
        .custom_scrollbars(
            Scrollbars::always_visible(axes)
                .id(id)
                .tracked_scroll_handle(&scroll_handle),
            window,
            cx,
        )
        .into_any_element()
}

#[derive(RegisterComponent)]
struct ScrollbarExample;

impl Component for ScrollbarExample {
    fn scope() -> ComponentScope {
        ComponentScope::Layout
    }

    fn name() -> &'static str {
        "Scrollbars"
    }

    fn description() -> &'static str {
        "6 px wide, 10 px under the mouse. Shows while scrolling, or always if the system does so, as here."
    }

    fn preview(window: &mut Window, cx: &mut App) -> AnyElement {
        example_group(vec![
            single_example(
                "Vertical",
                scrolled("vertical", ScrollAxes::Vertical, window, cx),
            ),
            single_example(
                "Horizontal",
                scrolled("horizontal", ScrollAxes::Horizontal, window, cx),
            ),
            single_example("Both", scrolled("both", ScrollAxes::Both, window, cx)),
        ])
        .into_any_element()
    }
}
