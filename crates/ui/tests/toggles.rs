//! Clicks, points at and focuses `Checkbox`, `Switch`, `Radio` and `ChoiceCard`, and checks what
//! they paint against `design/elements.md`.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    AnyElement, Bounds, Context, Entity, Hsla, IntoElement, KeyUpEvent, Keystroke, Modifiers,
    MouseButton, ParentElement, Pixels, Quad, Render, Styled, TestAppContext, VisualTestContext,
    Window, div, point, px, size,
};
use settings::SettingsStore;
use theme::ActiveTheme as _;
use ui::{
    Checkbox, ChoiceCard, HOVER_FILL_OPACITY, PRESSED_FILL_OPACITY, Radio, Switch, SwitchField,
    ToggleState, light_fill, prelude::*, raised_fill, separator_color,
};

type Build = fn(bool, &mut Context<Probe>) -> AnyElement;

struct Probe {
    on: bool,
    build: Build,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p_4()
            .child(h_flex().child((self.build)(self.on, cx)))
    }
}

fn open(
    cx: &mut TestAppContext,
    on: bool,
    build: Build,
) -> (Entity<Probe>, &mut VisualTestContext) {
    cx.update(|cx| {
        if cx.has_global::<SettingsStore>() {
            return;
        }
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (probe, cx) = cx.add_window_view(move |_, _| Probe { on, build });
    cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
    redraw(cx);
    (probe, cx)
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// What is painted in one shape of `size`: its bounds, fill and outline.
#[derive(Debug, Clone, PartialEq)]
struct Shape {
    bounds: Bounds<Pixels>,
    fill: Option<Hsla>,
    outline: Option<Hsla>,
    corner_radius: Pixels,
}

fn painted(cx: &mut VisualTestContext) -> (f32, Vec<Quad>) {
    cx.update(|window, _| (window.scale_factor(), window.painted_quads()))
}

fn shapes(cx: &mut VisualTestContext, fits: impl Fn(Bounds<Pixels>) -> bool) -> Vec<Shape> {
    let (scale, quads) = painted(cx);
    let mut shapes: Vec<Shape> = Vec::new();
    for quad in quads {
        let bounds = quad.bounds.map(|value| px(value.0 / scale));
        if !fits(bounds) {
            continue;
        }
        let fill = quad.background.as_solid().filter(|color| color.a > 0.);
        let outline = (quad.border_widths.top.0 > 0. && quad.border_color.a > 0.)
            .then_some(quad.border_color);
        // GPUI may paint the fill and the outline of an element as two quads.
        match shapes.iter_mut().find(|shape| shape.bounds == bounds) {
            Some(shape) => {
                shape.fill = shape.fill.or(fill);
                shape.outline = shape.outline.or(outline);
            }
            None => shapes.push(Shape {
                bounds,
                fill,
                outline,
                corner_radius: px(quad.corner_radii.top_left.0 / scale),
            }),
        }
    }
    shapes
}

#[track_caller]
fn shape_of(cx: &mut VisualTestContext, width: f32, height: f32) -> Shape {
    let wanted = size(px(width), px(height));
    let mut found = shapes(cx, |bounds| bounds.size == wanted);
    assert_eq!(found.len(), 1, "one shape of {width} × {height} px");
    found.remove(0)
}

/// The bounds of the rings drawn inside the edge of a control.
fn focus_rings(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        window
            .painted_shadows()
            .into_iter()
            .filter(|shadow| shadow.inset == 1)
            .map(|shadow| shadow.element_bounds.map(|value| px(value.0 / scale)))
            .collect()
    })
}

fn color(cx: &mut VisualTestContext, read: impl Fn(&App) -> Hsla) -> Option<Hsla> {
    Some(cx.update(|_, cx| read(cx)))
}

fn accent(cx: &mut VisualTestContext) -> Option<Hsla> {
    color(cx, |cx| cx.theme().colors().text_accent)
}

fn point_at(cx: &mut VisualTestContext, bounds: Bounds<Pixels>) {
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
    redraw(cx);
}

fn focus_by_keyboard(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("f12");
    cx.update(|window, cx| window.focus_next(cx));
    redraw(cx);
}

fn checkbox(on: bool, cx: &mut Context<Probe>) -> AnyElement {
    Checkbox::new("checkbox", ToggleState::from(on))
        .label("Remember")
        .tab_index(0isize)
        .on_click(cx.listener(|probe, state: &ToggleState, _, cx| {
            probe.on = state.selected();
            cx.notify();
        }))
        .into_any_element()
}

fn switch(on: bool, cx: &mut Context<Probe>) -> AnyElement {
    Switch::new("switch", ToggleState::from(on))
        .tab_index(0isize)
        .on_click(cx.listener(|probe, state: &ToggleState, _, cx| {
            probe.on = state.selected();
            cx.notify();
        }))
        .into_any_element()
}

fn radio(on: bool, cx: &mut Context<Probe>) -> AnyElement {
    Radio::new("radio", on)
        .label("Merge")
        .description("Keeps every commit of both branches.")
        .tab_index(0)
        .on_click(cx.listener(|probe, _, _, cx| {
            probe.on = true;
            cx.notify();
        }))
        .into_any_element()
}

fn choice_card(on: bool, cx: &mut Context<Probe>) -> AnyElement {
    div()
        .w(px(300.))
        .child(
            ChoiceCard::radio("card", "Merge", on)
                .description("Keeps every commit of both branches.")
                .on_click(cx.listener(|probe, _, _, cx| {
                    probe.on = true;
                    cx.notify();
                })),
        )
        .into_any_element()
}

#[gpui::test]
fn an_empty_checkbox_is_a_light_box_with_an_outline(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, false, checkbox);
    let mark = shape_of(cx, 16., 16.);
    assert_eq!(mark.corner_radius, px(4.));
    assert_eq!(mark.fill, None);
    assert_eq!(mark.outline, color(cx, |cx| light_fill(0.3, cx)));
}

#[gpui::test]
fn a_checked_checkbox_is_blue_until_it_is_clicked_again(cx: &mut TestAppContext) {
    let (probe, cx) = open(cx, false, checkbox);
    let mark = shape_of(cx, 16., 16.);
    cx.simulate_click(mark.bounds.center(), Modifiers::none());
    assert!(probe.read_with(cx, |probe, _| probe.on));
    cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
    redraw(cx);
    let checked = shape_of(cx, 16., 16.);
    assert_eq!(checked.fill, accent(cx));
    assert_eq!(checked.bounds, mark.bounds);

    let label = mark.bounds.top_right() + point(px(20.), px(8.));
    cx.simulate_click(label, Modifiers::none());
    assert!(
        !probe.read_with(cx, |probe, _| probe.on),
        "a click on the label counts too"
    );
}

#[gpui::test]
fn the_box_gets_lighter_under_the_mouse_and_moves_nothing(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, false, checkbox);
    let rest = shape_of(cx, 16., 16.);
    // Its label belongs to it.
    let label = rest.bounds.top_right() + point(px(20.), px(8.));
    cx.simulate_mouse_move(label, None, Modifiers::none());
    redraw(cx);
    let hovered = shape_of(cx, 16., 16.);
    assert_eq!(
        hovered.fill,
        color(cx, |cx| light_fill(HOVER_FILL_OPACITY, cx))
    );
    assert_eq!(hovered.bounds, rest.bounds);

    cx.simulate_mouse_down(label, MouseButton::Left, Modifiers::none());
    redraw(cx);
    assert_eq!(
        shape_of(cx, 16., 16.).fill,
        color(cx, |cx| light_fill(PRESSED_FILL_OPACITY, cx))
    );
}

#[gpui::test]
fn the_keyboard_shows_a_ring_inside_the_control_and_a_click_shows_none(cx: &mut TestAppContext) {
    let controls: [(Build, f32, f32); 3] =
        [(checkbox, 16., 16.), (switch, 26., 16.), (radio, 16., 16.)];
    for (build, width, height) in controls {
        let (probe, cx) = open(cx, false, build);
        let control = shape_of(cx, width, height);
        cx.simulate_click(control.bounds.center(), Modifiers::none());
        redraw(cx);
        assert_eq!(focus_rings(cx), [], "after a click");
        probe.update(cx, |probe, cx| {
            probe.on = false;
            cx.notify();
        });
        cx.update(|window, cx| window.blur(cx));

        focus_by_keyboard(cx);
        assert_eq!(focus_rings(cx), [control.bounds]);
        cx.simulate_keystrokes("space");
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse("space").expect("a key"),
        });
        assert!(
            probe.read_with(cx, |probe, _| probe.on),
            "space turns it on"
        );
    }
}

#[gpui::test]
fn a_disabled_control_ignores_the_mouse(cx: &mut TestAppContext) {
    let controls: [(Build, f32); 4] = [
        (
            |on, cx| {
                Checkbox::new("checkbox", ToggleState::from(on))
                    .disabled(true)
                    .on_click(cx.listener(|probe, _, _, _| probe.on = true))
                    .into_any_element()
            },
            16.,
        ),
        (
            |on, cx| {
                Switch::new("switch", ToggleState::from(on))
                    .disabled(true)
                    .on_click(cx.listener(|probe, _, _, _| probe.on = true))
                    .into_any_element()
            },
            26.,
        ),
        (
            |on, cx| {
                Radio::new("radio", on)
                    .disabled(true)
                    .on_click(cx.listener(|probe, _, _, _| probe.on = true))
                    .into_any_element()
            },
            16.,
        ),
        (
            |on, cx| {
                ChoiceCard::radio("card", "Merge", on)
                    .disabled(true)
                    .on_click(cx.listener(|probe, _, _, _| probe.on = true))
                    .into_any_element()
            },
            16.,
        ),
    ];
    for (build, width) in controls {
        let (probe, cx) = open(cx, false, build);
        let rest = shape_of(cx, width, 16.);
        if width == 26. {
            assert_eq!(rest.fill, color(cx, |cx| light_fill(0.06, cx)));
            assert_eq!(rest.outline, None);
        } else {
            assert_eq!(rest.fill, None);
            assert_eq!(rest.outline, color(cx, separator_color));
        }
        point_at(cx, rest.bounds);
        assert_eq!(shape_of(cx, width, 16.), rest);
        cx.simulate_click(rest.bounds.center(), Modifiers::none());
        assert!(!probe.read_with(cx, |probe, _| probe.on));
    }
}

#[gpui::test]
fn a_switch_is_blue_when_on(cx: &mut TestAppContext) {
    let (probe, cx) = open(cx, false, switch);
    let off = shape_of(cx, 26., 16.);
    assert_ne!(off.fill, accent(cx));
    cx.simulate_click(off.bounds.center(), Modifiers::none());
    assert!(probe.read_with(cx, |probe, _| probe.on));
    cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
    redraw(cx);
    let on = shape_of(cx, 26., 16.);
    assert_eq!((on.fill, on.bounds), (accent(cx), off.bounds));
}

#[gpui::test]
fn a_chosen_radio_is_a_blue_circle_with_a_white_dot(cx: &mut TestAppContext) {
    let (probe, cx) = open(cx, false, radio);
    let circle = shape_of(cx, 16., 16.);
    assert_eq!(circle.corner_radius, px(8.));
    assert_eq!(circle.fill, None);

    let label = circle.bounds.top_right() + point(px(20.), px(8.));
    cx.simulate_click(label, Modifiers::none());
    assert!(probe.read_with(cx, |probe, _| probe.on));
    cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
    redraw(cx);
    let chosen = shape_of(cx, 16., 16.);
    assert_eq!((chosen.fill, chosen.bounds), (accent(cx), circle.bounds));
    let dots = shapes(cx, |bounds| {
        bounds.center() == circle.bounds.center() && bounds != circle.bounds
    });
    assert_eq!(dots.len(), 1);
    assert_eq!(dots[0].fill, Some(gpui::white()));
}

#[gpui::test]
fn only_the_outline_tells_the_chosen_card(cx: &mut TestAppContext) {
    let (probe, cx) = open(cx, false, choice_card);
    let is_card = |bounds: Bounds<Pixels>| bounds.size.width == px(300.);
    let rest = shapes(cx, is_card).remove(0);
    assert_eq!(rest.fill, color(cx, raised_fill));
    assert_eq!(rest.corner_radius, px(12.));
    assert_eq!(rest.outline, color(cx, separator_color));
    assert_ne!(rest.outline, accent(cx));

    cx.simulate_click(rest.bounds.center(), Modifiers::none());
    assert!(probe.read_with(cx, |probe, _| probe.on));
    cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
    redraw(cx);
    let chosen = shapes(cx, is_card).remove(0);
    assert_eq!(chosen.outline, accent(cx));
    assert_eq!(
        chosen.fill,
        color(cx, |cx| cx.theme().colors().text_accent.opacity(0.14))
    );
    assert_eq!(chosen.bounds, rest.bounds);

    let mark = shape_of(cx, 16., 16.);
    assert_eq!(mark.fill, accent(cx), "the card has the mark of a radio");
}

#[gpui::test]
fn the_ring_of_a_card_replaces_its_outline(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, false, choice_card);
    let is_card = |bounds: Bounds<Pixels>| bounds.size.width == px(300.);
    let rest = shapes(cx, is_card).remove(0);
    focus_by_keyboard(cx);
    assert_eq!(focus_rings(cx), [rest.bounds]);
    let focused = shapes(cx, is_card).remove(0);
    assert_eq!(
        focused.outline,
        color(cx, |cx| cx.theme().colors().border_focused)
    );
    assert_eq!(focused.bounds, rest.bounds);
}

fn switch_field(on: bool, cx: &mut Context<Probe>) -> AnyElement {
    div()
        .w(px(300.))
        .debug_selector(|| "switch-field".into())
        .child(SwitchField::new(
            "field",
            Some("Notifications"),
            Some("Shows when an answer is ready.".into()),
            ToggleState::from(on),
            cx.listener(|probe, state: &ToggleState, _, cx| {
                probe.on = state.selected();
                cx.notify();
            }),
        ))
        .into_any_element()
}

#[gpui::test]
fn the_label_of_a_switch_field_lights_and_moves_its_switch(cx: &mut TestAppContext) {
    let (probe, cx) = open(cx, false, switch_field);
    let field = cx.debug_bounds("switch-field").expect("it is painted");
    let label = field.origin + point(px(10.), px(8.));
    let rest = shape_of(cx, 26., 16.);
    cx.simulate_mouse_move(label, None, Modifiers::none());
    redraw(cx);
    let by_label = shape_of(cx, 26., 16.);
    assert_ne!(by_label.fill, rest.fill);
    assert_eq!(by_label.bounds, rest.bounds);

    point_at(cx, rest.bounds);
    assert_eq!(
        shape_of(cx, 26., 16.),
        by_label,
        "the same as over the switch"
    );

    cx.simulate_click(label, Modifiers::none());
    assert!(probe.read_with(cx, |probe, _| probe.on));
}
