//! Checks the rows of lists and trees against `design/elements.md`: what they measure, what they
//! are filled with, and that the keyboard reaches them.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Context, Div, IntoElement, Modifiers, MouseButton, ParentElement,
    Pixels, Quad, Render, Styled, TestAppContext, VisualTestContext, Window, div, point, px,
};
use settings::SettingsStore;
use ui::{
    Divider, ListHeader, ListItem, ListItemSpacing, ListSubHeader, PopupRowStyle, prelude::*,
};

const LIST_WIDTH: Pixels = px(300.);
const SCALE: f32 = 2.;
const EDGE_INSET: Pixels = px(8.);
const ROW_RADIUS: Pixels = px(6.);

type Build = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct List(Build);

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child((self.0)(window, cx))
    }
}

fn open_list(
    cx: &mut TestAppContext,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| List(Box::new(build)));
    cx.simulate_scale_factor_change(SCALE);
    redraw(cx);
    cx
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn tagged(selector: &'static str, element: impl IntoElement) -> Div {
    div()
        .w(LIST_WIDTH)
        .debug_selector(|| selector.into())
        .child(element)
}

fn content(selector: &'static str) -> Div {
    div().size_4().debug_selector(|| selector.into())
}

#[track_caller]
fn bounds_of(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"))
}

fn fills_in(cx: &mut VisualTestContext, bounds: Bounds<Pixels>) -> Vec<Quad> {
    let area = bounds.scale(SCALE);
    cx.update(|window, _| window.painted_quads())
        .into_iter()
        .filter(|quad| area.contains(&quad.bounds.center()) && !quad.background.is_transparent())
        .collect()
}

#[gpui::test]
fn rows_are_28_px_high_and_24_px_in_a_sidebar(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        let row = |id| ListItem::new(id).inset(true).child(Label::new("main.rs"));
        v_flex()
            .child(tagged("LIST", row("list")))
            .child(tagged(
                "PICKER",
                row("picker").spacing(ListItemSpacing::Dense),
            ))
            .child(tagged(
                "TWO_LINES",
                row("two-lines").spacing(ListItemSpacing::Sparse).child(
                    v_flex()
                        .child(Label::new("web-app"))
                        .child(Label::new("src")),
                ),
            ))
            .child(tagged(
                "SIDEBAR",
                row("sidebar").spacing(ListItemSpacing::ExtraDense),
            ))
            .child(tagged(
                "COMPLETION",
                ListItem::dense("completion").child(Label::new("main")),
            ))
            .child(tagged("GIVEN", row("given").height(px(20.))))
            .into_any_element()
    });
    for (selector, height) in [
        ("LIST", 28.),
        ("PICKER", 28.),
        ("TWO_LINES", 44.),
        ("SIDEBAR", 24.),
        ("COMPLETION", 24.),
        ("GIVEN", 20.),
    ] {
        assert_eq!(
            bounds_of(cx, selector).size.height,
            px(height),
            "{selector}"
        );
    }
}

#[gpui::test]
fn the_fill_of_a_row_is_light_and_ends_before_the_edges(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        let row = |id| ListItem::new(id).inset(true).child(Label::new("main.rs"));
        v_flex()
            .child(tagged("SELECTED", row("selected").toggle_state(true)))
            .child(tagged("OTHER", row("other")))
            .into_any_element()
    });
    let fills = cx.update(|_, cx| ui::window_fills(cx));
    let selected = bounds_of(cx, "SELECTED");
    let other = bounds_of(cx, "OTHER");
    assert_eq!(fills_in(cx, other).len(), 0, "a row at rest has no fill");

    cx.simulate_mouse_move(other.center(), None, Modifiers::none());
    redraw(cx);
    for (row, color, state) in [
        (selected, fills.open, "selected"),
        (other, fills.hover, "under the mouse"),
    ] {
        let painted = fills_in(cx, row);
        assert_eq!(painted.len(), 1, "{state}: {painted:?}");
        let fill = &painted[0];
        assert_eq!(fill.background, color.into(), "{state}");
        assert_eq!(
            fill.corner_radii.top_left,
            ROW_RADIUS.scale(SCALE),
            "{state}"
        );
        let expected = Bounds::from_corners(
            point(row.left() + EDGE_INSET, row.top()),
            point(row.right() - EDGE_INSET, row.bottom()),
        );
        assert_eq!(fill.bounds, expected.scale(SCALE), "{state}");
    }
}

#[gpui::test]
fn levels_of_a_tree_are_16_px_apart_and_keep_the_room_of_the_chevron(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        let row = |id, level| ListItem::new(id).inset(true).indent_level(level);
        v_flex()
            .w(LIST_WIDTH)
            .child(row("folder", 0).toggle(Some(true)).child(content("FOLDER")))
            .child(row("file", 0).leaf().child(content("FILE")))
            .child(row("child", 1).leaf().child(content("CHILD")))
            .child(row("grandchild", 2).leaf().child(content("GRANDCHILD")))
            .child(tagged("OPEN", row("open", 2).leaf().toggle_state(true)))
            .into_any_element()
    });
    let left = |cx: &mut VisualTestContext, selector| bounds_of(cx, selector).left();
    let folder = left(cx, "FOLDER");
    assert_eq!(left(cx, "FILE"), folder, "a file lines up with a folder");
    assert_eq!(left(cx, "CHILD"), folder + px(16.));
    assert_eq!(left(cx, "GRANDCHILD"), folder + px(32.));

    let (_, chevron) = cx
        .debug_bounds_with_prefix("ICON-Chevron")
        .pop()
        .expect("the folder has a chevron");
    assert!(
        chevron.left() >= EDGE_INSET && chevron.right() <= folder,
        "the chevron lies inside the row, before its content: {chevron:?}"
    );

    let open = bounds_of(cx, "OPEN");
    let painted = fills_in(cx, open);
    assert_eq!(painted.len(), 1, "{painted:?}");
    assert_eq!(
        painted[0].bounds.left(),
        (open.left() + EDGE_INSET).scale(SCALE),
        "the fill starts at the same place on every level"
    );
}

#[gpui::test]
fn the_keyboard_reaches_a_row_and_presses_it(cx: &mut TestAppContext) {
    let clicks = Rc::new(Cell::new(0));
    let counted = clicks.clone();
    let cx = open_list(cx, move |_, _| {
        let row = |id, selector| {
            let clicks = counted.clone();
            ListItem::new(id)
                .inset(true)
                .tab_index(0isize)
                .child(content(selector))
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
        };
        v_flex()
            .w(LIST_WIDTH)
            .child(row("disabled", "DISABLED").disabled(true))
            .child(row("first", "FIRST"))
            .child(row("second", "SECOND"))
            .into_any_element()
    });
    let rings = |cx: &mut VisualTestContext| {
        redraw(cx);
        cx.update(|window, _| window.painted_shadows())
    };
    cx.simulate_keystrokes("f12");
    assert_eq!(rings(cx).len(), 0, "nothing has the focus yet");
    let before = bounds_of(cx, "SECOND");

    for selector in ["FIRST", "SECOND"] {
        cx.update(|window, cx| window.focus_next(cx));
        let painted = rings(cx);
        assert_eq!(painted.len(), 1, "{selector} has a ring: {painted:?}");
        let row = bounds_of(cx, selector).scale(SCALE);
        assert!(painted[0].bounds.contains(&row.center()), "{selector}");
    }
    assert_eq!(bounds_of(cx, "SECOND"), before, "the ring takes no room");

    cx.simulate_keystrokes("enter");
    let keystroke = gpui::Keystroke::parse("enter").expect("a key");
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    assert_eq!(clicks.get(), 1, "Enter presses the row with the focus");
}

#[gpui::test]
fn a_click_on_a_row_shows_no_ring(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        ListItem::new("row")
            .inset(true)
            .tab_index(0isize)
            .child(content("ROW"))
            .on_click(|_, _, _| {})
            .into_any_element()
    });
    let row = bounds_of(cx, "ROW").center();
    cx.simulate_click(row, Modifiers::none());
    redraw(cx);
    let focused = cx.update(|window, cx| window.focused(cx).is_some());
    assert!(focused, "the click moves the focus to the row");
    assert_eq!(
        cx.update(|window, _| window.painted_shadows()).len(),
        0,
        "the ring is for the keyboard"
    );
}

#[gpui::test]
fn a_heading_is_inset_like_the_rows_below_it(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        v_flex()
            .w(LIST_WIDTH)
            .child(
                ListSubHeader::new("Recent")
                    .inset(true)
                    .end_slot(content("HEADING_END").into_any_element()),
            )
            .child(
                ListItem::new("row")
                    .inset(true)
                    .end_slot(content("ROW_END")),
            )
            .into_any_element()
    });
    assert_eq!(
        bounds_of(cx, "HEADING_END").right(),
        bounds_of(cx, "ROW_END").right()
    );
}

#[gpui::test]
fn a_line_between_parts_shows_on_every_surface(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        tagged("LINE", Divider::horizontal()).into_any_element()
    });
    let expected = cx.update(|_, cx| ui::separator_color(cx));
    let line = bounds_of(cx, "LINE");
    let painted = fills_in(cx, line);
    assert_eq!(painted.len(), 1, "{painted:?}");
    assert_eq!(painted[0].background, expected.into());
    assert_eq!(line.size.height, px(1.));
}

#[gpui::test]
fn the_fills_of_a_row_are_light_in_lists_and_in_menus(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        let row = |id, style| ListItem::new(id).inset(true).popup_row_style(style);
        v_flex()
            .child(tagged("LIST", row("list", PopupRowStyle::List)))
            .child(tagged(
                "LIST_SELECTED",
                row("list-selected", PopupRowStyle::List).toggle_state(true),
            ))
            .child(tagged("MENU", row("menu", PopupRowStyle::Menu)))
            .child(tagged(
                "MENU_SELECTED",
                row("menu-selected", PopupRowStyle::Menu).toggle_state(true),
            ))
            .into_any_element()
    });
    let assert_fill = |cx: &mut VisualTestContext, selector, opacity: f32| {
        redraw(cx);
        let color = cx.update(|_, cx| ui::light_fill(opacity, cx));
        let row = bounds_of(cx, selector);
        let painted = fills_in(cx, row);
        assert_eq!(painted.len(), 1, "{selector}: {painted:?}");
        assert_eq!(painted[0].background, color.into(), "{selector}, {opacity}");
    };
    for (at_rest, selected) in [("LIST", "LIST_SELECTED"), ("MENU", "MENU_SELECTED")] {
        let center = bounds_of(cx, at_rest).center();
        cx.simulate_mouse_move(center, None, Modifiers::none());
        assert_fill(cx, at_rest, 0.06);
        assert_fill(cx, selected, 0.09);
        cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
        assert_fill(cx, at_rest, 0.14);
        cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());

        let center = bounds_of(cx, selected).center();
        cx.simulate_mouse_move(center, None, Modifiers::none());
        assert_fill(cx, selected, 0.09);
    }
}

#[gpui::test]
fn the_header_of_a_list_is_inset_like_its_rows(cx: &mut TestAppContext) {
    let cx = open_list(cx, |_, _| {
        v_flex()
            .w(LIST_WIDTH)
            .child(
                ListHeader::new("Projects")
                    .inset(true)
                    .start_slot(content("HEADER"))
                    .end_slot(content("HEADER_END")),
            )
            .child(
                ListItem::new("row")
                    .inset(true)
                    .start_slot(content("ROW"))
                    .end_slot(content("ROW_END")),
            )
            .into_any_element()
    });
    assert_eq!(bounds_of(cx, "HEADER").left(), bounds_of(cx, "ROW").left());
    assert_eq!(
        bounds_of(cx, "HEADER_END").right(),
        bounds_of(cx, "ROW_END").right()
    );
}
