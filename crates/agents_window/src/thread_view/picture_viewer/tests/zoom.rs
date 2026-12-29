use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PinchEvent, Pixels, Point,
    ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};
use workspace::AppState;

use super::{click, paste, png, preview, seeing_agent};
use crate::tests::window::{self, click_painted, draw, painted};

fn open_tall_picture_viewer(cx: &mut TestAppContext, pictures: usize) -> VisualTestContext {
    let app_state = window::init(cx);
    cx.update(|cx| AppState::set_global(app_state.clone(), cx));
    let (_view, mut cx) = window::open(app_state, Vec::new(), seeing_agent(), cx);
    for _ in 0..pictures {
        paste(&mut cx, &png(300, 2000));
    }
    click_painted("attached-image-1", &mut cx);
    draw(&mut cx);
    draw(&mut cx);
    cx
}

fn zoom_pinch(cx: &mut VisualTestContext, position: Point<Pixels>, delta: f32) {
    for (phase, delta) in [
        (TouchPhase::Started, 0.),
        (TouchPhase::Moved, delta),
        (TouchPhase::Ended, 0.),
    ] {
        cx.simulate_event(PinchEvent {
            position,
            delta,
            modifiers: Modifiers::none(),
            phase,
        });
    }
    draw(cx);
    draw(cx);
}

fn zoom_command_scroll(cx: &mut VisualTestContext, position: Point<Pixels>, delta_y: f32) {
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(delta_y))),
        modifiers: Modifiers::secondary_key(),
        touch_phase: TouchPhase::Moved,
    });
    draw(cx);
    draw(cx);
}

fn zoom_scroll(cx: &mut VisualTestContext, position: Point<Pixels>, delta_y: f32) {
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(delta_y))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    draw(cx);
    draw(cx);
}

fn zoom_double_click(cx: &mut VisualTestContext, position: Point<Pixels>) {
    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    draw(cx);
    draw(cx);
}

fn zoom_drag(cx: &mut VisualTestContext, from: Point<Pixels>, delta: Point<Pixels>) {
    let to = from + delta;
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    draw(cx);
    draw(cx);
}

fn zoom_viewport(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    let content = cx
        .debug_bounds("picture-viewer-1")
        .expect("the picture area is shown");
    Bounds::new(
        point(content.left() + px(16.), content.top() + px(16.)),
        size(content.size.width - px(32.), content.size.height - px(32.)),
    )
}

fn zoom_label_text(cx: &mut VisualTestContext) -> String {
    draw(cx);
    let bounds = cx
        .debug_bounds("picture-viewer-zoom-label")
        .expect("the current zoom is shown");
    let scale = cx.update(|window, _| window.scale_factor());
    cx.update(|window, cx| {
        let mut texts = Vec::new();
        for node in window.read_accessibility_tree(cx) {
            let Some(rect) = node.bounds() else {
                continue;
            };
            let inside = rect.x0 as f32 / scale >= bounds.left().as_f32() - 1.
                && rect.x1 as f32 / scale <= bounds.right().as_f32() + 1.
                && rect.y0 as f32 / scale >= bounds.top().as_f32() - 1.
                && rect.y1 as f32 / scale <= bounds.bottom().as_f32() + 1.;
            if !inside {
                continue;
            }
            if let Some(label) = node.label() {
                texts.push(label.to_string());
            }
            if let Some(value) = node.value() {
                texts.push(value.to_string());
            }
        }
        texts.join(" ")
    })
}

fn zoom_percentage(cx: &mut VisualTestContext) -> f32 {
    let text = zoom_label_text(cx);
    text.split_whitespace()
        .find_map(|word| word.strip_suffix('%')?.parse::<f32>().ok())
        .unwrap_or_else(|| panic!("the zoom label shows a percentage: {text:?}"))
}

fn assert_zoom_around(pointer: Point<Pixels>, before: Bounds<Pixels>, after: Bounds<Pixels>) {
    let relative = |bounds: Bounds<Pixels>| {
        (
            (pointer.x.as_f32() - bounds.left().as_f32()) / bounds.size.width.as_f32(),
            (pointer.y.as_f32() - bounds.top().as_f32()) / bounds.size.height.as_f32(),
        )
    };
    let (before_x, before_y) = relative(before);
    let (after_x, after_y) = relative(after);
    assert!(
        (before_x - after_x).abs() <= 0.01 && (before_y - after_y).abs() <= 0.01,
        "the point {pointer:?} stays in place: {before:?} -> {after:?}"
    );
}

#[gpui::test]
async fn pinching_zooms_around_the_pointer(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let before = preview(cx);
    assert!(
        before.size.width.as_f32() < 300.,
        "the tall picture starts fitted: {before:?}"
    );
    let pointer = point(
        before.left() + before.size.width * 0.3,
        before.top() + before.size.height * 0.3,
    );

    zoom_pinch(cx, pointer, 0.5);
    let zoomed_in = preview(cx);
    assert!(
        zoomed_in.size.width > before.size.width,
        "a pinch outward zooms in: {before:?} -> {zoomed_in:?}"
    );
    assert_zoom_around(pointer, before, zoomed_in);

    zoom_pinch(cx, pointer, -0.1);
    let zoomed_out = preview(cx);
    assert!(
        zoomed_out.size.width < zoomed_in.size.width,
        "a pinch inward zooms out: {zoomed_in:?} -> {zoomed_out:?}"
    );
    assert_zoom_around(pointer, zoomed_in, zoomed_out);
}

#[gpui::test]
async fn command_scroll_zooms_around_the_pointer(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let before = preview(cx);
    assert!(
        before.size.width.as_f32() < 300.,
        "the tall picture starts fitted: {before:?}"
    );
    let pointer = point(
        before.left() + before.size.width * 0.25,
        before.top() + before.size.height * 0.25,
    );

    zoom_command_scroll(cx, pointer, 120.);
    let zoomed_in = preview(cx);
    assert!(
        zoomed_in.size.width > before.size.width,
        "command scrolling up zooms in: {before:?} -> {zoomed_in:?}"
    );
    assert_zoom_around(pointer, before, zoomed_in);

    zoom_command_scroll(cx, pointer, -60.);
    let zoomed_out = preview(cx);
    assert!(
        zoomed_out.size.width < zoomed_in.size.width,
        "command scrolling down zooms out: {zoomed_in:?} -> {zoomed_out:?}"
    );
    assert_zoom_around(pointer, zoomed_in, zoomed_out);
}

#[gpui::test]
async fn command_plus_and_minus_zoom_the_picture(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let before = preview(cx);

    cx.simulate_keystrokes("cmd-+");
    let zoomed_in = preview(cx);
    assert!(
        zoomed_in.size.width > before.size.width,
        "command plus zooms in: {before:?} -> {zoomed_in:?}"
    );
    let zoomed_in_percentage = zoom_percentage(cx);

    cx.simulate_keystrokes("cmd--");
    let zoomed_out = preview(cx);
    assert!(
        zoomed_out.size.width < zoomed_in.size.width,
        "command minus zooms out: {zoomed_in:?} -> {zoomed_out:?}"
    );
    let zoomed_out_percentage = zoom_percentage(cx);
    assert!(
        zoomed_out_percentage < zoomed_in_percentage,
        "the shown zoom falls: {zoomed_in_percentage}% -> {zoomed_out_percentage}%"
    );
}

#[gpui::test]
async fn double_click_switches_between_fit_and_actual_size(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let fitted = preview(cx);
    assert!(
        fitted.size.width.as_f32() < 300.,
        "the tall picture starts fitted: {fitted:?}"
    );
    let center = fitted.center();

    zoom_double_click(cx, center);
    let actual = preview(cx);
    assert!(
        (actual.size.width.as_f32() - 300.).abs() <= 1.,
        "a double click shows the picture at 100 percent: {actual:?}"
    );
    assert!(
        (actual.size.height.as_f32() - 2000.).abs() <= 1.,
        "a double click shows the full height: {actual:?}"
    );
    assert!(painted(cx, "picture-viewer"), "the viewer stays open");
    assert!(
        (zoom_percentage(cx) - 100.).abs() <= 1.,
        "the shown zoom is 100 percent"
    );

    zoom_double_click(cx, center);
    let fitted_again = preview(cx);
    assert!(
        (fitted_again.size.width.as_f32() - fitted.size.width.as_f32()).abs() <= 1.,
        "a second double click fits the picture again: {fitted:?} -> {fitted_again:?}"
    );
    assert!(
        (fitted_again.size.height.as_f32() - fitted.size.height.as_f32()).abs() <= 1.,
        "a second double click fits the full height again: {fitted:?} -> {fitted_again:?}"
    );
    assert!(zoom_percentage(cx) < 100.);
}

#[gpui::test]
async fn a_zoomed_picture_moves_by_dragging_and_scrolling(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let fitted = preview(cx);
    zoom_double_click(cx, fitted.center());
    let actual = preview(cx);
    assert!(
        (actual.size.width.as_f32() - 300.).abs() <= 1.,
        "the picture is at actual size: {actual:?}"
    );

    zoom_drag(cx, actual.center(), point(px(0.), px(-150.)));
    let dragged = preview(cx);
    let moved_by_drag = dragged.origin.y.as_f32() - actual.origin.y.as_f32();
    assert!(
        (moved_by_drag + 150.).abs() <= 5.,
        "dragging up moves the zoomed picture up: {actual:?} -> {dragged:?}"
    );
    assert!(
        (dragged.size.width.as_f32() - actual.size.width.as_f32()).abs() <= 1.,
        "dragging keeps the zoom: {actual:?} -> {dragged:?}"
    );

    zoom_scroll(cx, dragged.center(), -100.);
    let scrolled = preview(cx);
    let moved_by_scroll = scrolled.origin.y.as_f32() - dragged.origin.y.as_f32();
    assert!(
        (moved_by_scroll + 100.).abs() <= 5.,
        "scrolling down moves the zoomed picture up: {dragged:?} -> {scrolled:?}"
    );
}

#[gpui::test]
async fn a_zoomed_picture_stays_visible_when_dragged_far(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let fitted = preview(cx);
    zoom_double_click(cx, fitted.center());
    let actual = preview(cx);
    let viewport = zoom_viewport(cx);
    let start = point(actual.center().x, viewport.bottom() - px(50.));
    let end = point(viewport.left() + px(50.), viewport.top() + px(50.));

    zoom_drag(cx, start, end - start);
    let clamped = preview(cx);
    assert!(
        clamped.left() >= viewport.left() - px(2.) && clamped.right() <= viewport.right() + px(2.),
        "the picture cannot leave the view horizontally: {clamped:?} in {viewport:?}"
    );
    assert!(
        clamped.top() <= viewport.top() + px(2.) && clamped.bottom() >= viewport.bottom() - px(2.),
        "the zoomed picture still covers the view vertically: {clamped:?} in {viewport:?}"
    );
}

#[gpui::test]
async fn a_picture_zoomed_from_beside_it_stays_in_the_view(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let gestures: [(&str, fn(&mut VisualTestContext, Point<Pixels>)); 2] = [
        ("a pinch", |cx, beside| zoom_pinch(cx, beside, 2.)),
        ("a command scroll", |cx, beside| {
            zoom_command_scroll(cx, beside, 400.)
        }),
    ];
    for (gesture, zoom) in gestures {
        let viewport = zoom_viewport(cx);
        let fitted = preview(cx);
        let beside = point(viewport.left() + px(20.), viewport.center().y);
        assert!(
            !fitted.contains(&beside),
            "the pointer is beside the picture: {beside:?} and {fitted:?}"
        );

        zoom(cx, beside);
        let zoomed = preview(cx);
        assert!(
            zoomed.size.width > fitted.size.width,
            "{gesture} beside the picture zooms in: {fitted:?} -> {zoomed:?}"
        );
        assert!(
            zoomed.left() >= viewport.left() && zoomed.right() <= viewport.right(),
            "the picture stays in the view after {gesture}: {zoomed:?} in {viewport:?}"
        );
        click_painted("picture-viewer-fit", cx);
        draw(cx);
    }
}

#[gpui::test]
async fn zoom_shortcuts_anchor_at_the_pointer_over_the_picture(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let before = preview(cx);
    assert!(
        before.size.width.as_f32() < 300.,
        "the tall picture starts fitted: {before:?}"
    );
    let pointer = point(
        before.left() + before.size.width * 0.3,
        before.top() + before.size.height * 0.3,
    );
    cx.simulate_mouse_move(pointer, None, Modifiers::none());

    cx.simulate_keystrokes("cmd-+");
    let zoomed_in = preview(cx);
    assert!(
        zoomed_in.size.width > before.size.width,
        "command plus zooms in: {before:?} -> {zoomed_in:?}"
    );
    assert_zoom_around(pointer, before, zoomed_in);

    cx.simulate_keystrokes("cmd--");
    let zoomed_out = preview(cx);
    assert!(
        zoomed_out.size.width < zoomed_in.size.width,
        "command minus zooms out: {zoomed_in:?} -> {zoomed_out:?}"
    );
    assert_zoom_around(pointer, zoomed_in, zoomed_out);
}

#[gpui::test]
async fn clicks_in_the_dark_margin_close_a_zoomed_picture(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 1);
    let cx = &mut cx;
    let fitted = preview(cx);
    zoom_double_click(cx, fitted.center());
    let actual = preview(cx);
    let margin = point(actual.center().x, px(20.));
    assert!(
        actual.contains(&margin),
        "the clipped picture extends into the margin: {actual:?}"
    );

    click(cx, margin);
    assert!(
        !painted(cx, "picture-viewer"),
        "a click in the margin closes the viewer"
    );
}

#[gpui::test]
async fn zoom_controls_show_the_zoom_and_reset_on_the_next_picture(cx: &mut TestAppContext) {
    let mut cx = open_tall_picture_viewer(cx, 2);
    let cx = &mut cx;
    assert!(painted(cx, "picture-viewer-zoom-in"), "zoom in is shown");
    assert!(painted(cx, "picture-viewer-zoom-out"), "zoom out is shown");
    assert!(painted(cx, "picture-viewer-fit"), "fit is shown");
    assert!(
        painted(cx, "picture-viewer-zoom-label"),
        "the current zoom is shown"
    );
    let fitted = preview(cx);
    let fitted_percentage = zoom_percentage(cx);
    assert!(fitted.size.width.as_f32() < 300.);
    assert!(fitted_percentage < 100.);

    click_painted("picture-viewer-zoom-in", cx);
    let zoomed_in = preview(cx);
    assert!(
        zoomed_in.size.width > fitted.size.width,
        "the zoom in button zooms in: {fitted:?} -> {zoomed_in:?}"
    );
    let zoomed_in_percentage = zoom_percentage(cx);
    assert!(
        zoomed_in_percentage > fitted_percentage,
        "the shown zoom rises: {fitted_percentage}% -> {zoomed_in_percentage}%"
    );

    click_painted("picture-viewer-zoom-out", cx);
    let zoomed_out = preview(cx);
    assert!(
        zoomed_out.size.width < zoomed_in.size.width,
        "the zoom out button zooms out: {zoomed_in:?} -> {zoomed_out:?}"
    );

    click_painted("picture-viewer-zoom-in", cx);
    click_painted("picture-viewer-zoom-in", cx);
    assert!(preview(cx).size.width > fitted.size.width);
    click_painted("picture-viewer-fit", cx);
    let fitted_again = preview(cx);
    assert!(
        (fitted_again.size.width.as_f32() - fitted.size.width.as_f32()).abs() <= 1.,
        "the fit button fits the picture: {fitted:?} -> {fitted_again:?}"
    );
    assert!(
        (zoom_percentage(cx) - fitted_percentage).abs() <= 1.,
        "the shown zoom is fit again: {fitted_percentage}%"
    );

    click_painted("picture-viewer-zoom-in", cx);
    assert!(preview(cx).size.width > fitted.size.width);
    click_painted("picture-viewer-next", cx);
    assert!(painted(cx, "picture-viewer-2"));
    let next = preview(cx);
    assert!(
        (next.size.width.as_f32() - fitted.size.width.as_f32()).abs() <= 1.,
        "the next picture starts fitted: {fitted:?} -> {next:?}"
    );
    assert!(
        (zoom_percentage(cx) - fitted_percentage).abs() <= 1.,
        "the next picture starts at fit zoom: {fitted_percentage}%"
    );

    click_painted("picture-viewer-zoom-in", cx);
    assert!(preview(cx).size.width > fitted.size.width);
    click_painted("picture-viewer-previous", cx);
    assert!(painted(cx, "picture-viewer-1"));
    let previous = preview(cx);
    assert!(
        (previous.size.width.as_f32() - fitted.size.width.as_f32()).abs() <= 1.,
        "the previous picture starts fitted: {fitted:?} -> {previous:?}"
    );
}
