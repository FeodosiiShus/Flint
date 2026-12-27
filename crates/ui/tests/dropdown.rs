//! Opens `DropdownMenu` with the mouse and the keyboard, and checks what it paints against
//! `design/elements.md`.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    Bounds, Context, Entity, Hsla, IntoElement, KeyUpEvent, Keystroke, Modifiers, ParentElement,
    Pixels, Render, Styled, TestAppContext, VisualTestContext, Window, div, point, px,
};
use settings::SettingsStore;
use ui::{
    ContextMenu, DropdownMenu, IconPosition, OPEN_FILL_OPACITY, light_fill, prelude::*, raised_fill,
};

const BRANCHES: [&str; 2] = ["main", "feature"];
const TRIGGER_WIDTH: Pixels = px(320.);

struct Probe {
    branch: &'static str,
    disabled: bool,
    label: Option<&'static str>,
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let probe = cx.weak_entity();
        let current = self.branch;
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for branch in BRANCHES {
                let probe = probe.clone();
                menu = menu.toggleable_entry(
                    branch,
                    branch == current,
                    IconPosition::Start,
                    None,
                    move |_, cx| {
                        probe
                            .update(cx, |probe, cx| {
                                probe.branch = branch;
                                cx.notify();
                            })
                            .expect("the probe is there");
                    },
                );
            }
            menu
        });
        div().size_full().p_4().child(
            div()
                .w(TRIGGER_WIDTH)
                .debug_selector(|| "trigger".into())
                .child(
                    DropdownMenu::new("branch", self.label.unwrap_or(current), menu)
                        .full_width(true)
                        .tab_index(0)
                        .disabled(self.disabled),
                ),
        )
    }
}

fn open(cx: &mut TestAppContext, probe: Probe) -> (Entity<Probe>, &mut VisualTestContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (probe, cx) = cx.add_window_view(move |_, _| probe);
    cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
    redraw(cx);
    (probe, cx)
}

fn branch(disabled: bool) -> Probe {
    Probe {
        branch: "main",
        disabled,
        label: None,
    }
}

fn redraw(cx: &mut VisualTestContext) {
    // A menu takes the focus two frames after it opened.
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

fn trigger(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("trigger").expect("the dropdown is painted")
}

fn menu(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.debug_bounds("SURFACE-Popup")
}

/// The fill and the outline of the quad that covers the trigger, and its radius.
fn look(cx: &mut VisualTestContext) -> (Option<Hsla>, bool, Pixels) {
    let bounds = trigger(cx);
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let target = bounds.scale(scale);
        let quads: Vec<_> = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.bounds == target)
            .collect();
        let radius = quads
            .first()
            .map(|quad| px(quad.corner_radii.top_left.0 / scale))
            .expect("the dropdown has a surface");
        (
            quads.iter().find_map(|quad| {
                quad.background
                    .as_solid()
                    .filter(|color: &Hsla| color.a > 0.)
            }),
            quads
                .iter()
                .any(|quad| quad.border_widths.top.0 > 0. && quad.border_color.a > 0.),
            radius,
        )
    })
}

fn color(cx: &mut VisualTestContext, read: impl Fn(&App) -> Hsla) -> Option<Hsla> {
    Some(cx.update(|_, cx| read(cx)))
}

#[gpui::test]
fn a_dropdown_looks_like_a_field(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, branch(false));
    let rest = trigger(cx);
    assert_eq!(rest.size.height, px(28.));
    let raised = color(cx, raised_fill);
    assert_eq!(look(cx), (raised, false, px(8.)));

    cx.simulate_mouse_move(rest.center(), None, Modifiers::none());
    redraw(cx);
    assert_eq!(
        look(cx).0,
        color(cx, |cx| light_fill(OPEN_FILL_OPACITY, cx))
    );
    assert_eq!(trigger(cx), rest);
}

#[gpui::test]
fn its_menu_opens_below_it_and_is_as_wide(cx: &mut TestAppContext) {
    let (probe, cx) = open(cx, branch(false));
    let field = trigger(cx);
    assert_eq!(menu(cx), None);

    cx.simulate_click(field.center(), Modifiers::none());
    redraw(cx);
    let opened = menu(cx).expect("a click opens the menu");
    assert_eq!(opened.left(), field.left());
    assert_eq!(opened.size.width, field.size.width);
    assert!(
        opened.top() >= field.bottom(),
        "it does not cover the field"
    );
    assert_eq!(trigger(cx), field);

    let second_row = point(opened.center().x, opened.bottom() - px(18.));
    cx.simulate_mouse_move(second_row, None, Modifiers::none());
    cx.simulate_click(second_row, Modifiers::none());
    redraw(cx);
    assert_eq!(probe.read_with(cx, |probe, _| probe.branch), "feature");
    assert_eq!(menu(cx), None, "a choice closes the menu");
}

#[gpui::test]
fn the_keyboard_opens_it_and_chooses(cx: &mut TestAppContext) {
    let (probe, cx) = open(cx, branch(false));
    cx.simulate_keystrokes("f12");
    cx.update(|window, cx| window.focus_next(cx));
    redraw(cx);
    let field = trigger(cx);
    let rings: Vec<_> = cx.update(|window, _| {
        let scale = window.scale_factor();
        window
            .painted_shadows()
            .into_iter()
            .filter(|shadow| shadow.inset == 1)
            .map(|shadow| shadow.element_bounds.map(|value| px(value.0 / scale)))
            .collect()
    });
    assert_eq!(rings, [field]);

    cx.simulate_keystrokes("space");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("space").expect("a key"),
    });
    redraw(cx);
    assert!(menu(cx).is_some(), "space opens the menu");
    cx.dispatch_action(menu::SelectNext);
    cx.dispatch_action(menu::Confirm);
    redraw(cx);
    assert_eq!(probe.read_with(cx, |probe, _| probe.branch), "feature");
}

#[gpui::test]
fn a_disabled_dropdown_opens_nothing(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, branch(true));
    let rest = look(cx);
    let field = trigger(cx);
    cx.simulate_mouse_move(field.center(), None, Modifiers::none());
    redraw(cx);
    assert_eq!(look(cx), rest);
    cx.simulate_click(field.center(), Modifiers::none());
    redraw(cx);
    assert_eq!(menu(cx), None);
}

#[gpui::test]
fn a_long_choice_ends_before_the_chevron(cx: &mut TestAppContext) {
    let (_, cx) = open(
        cx,
        Probe {
            label: Some("a-branch-with-a-name-that-is-much-longer-than-the-field-it-is-shown-in"),
            ..branch(false)
        },
    );
    let field = trigger(cx);
    let chevron = cx
        .debug_bounds("ICON-ChevronDown")
        .expect("the chevron is painted");
    assert_eq!(field.size.width, TRIGGER_WIDTH);
    assert!(chevron.right() <= field.right(), "{chevron:?} in {field:?}");
}
