//! Checks what `design/elements.md` says about the elements that float over content.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, IntoElement, Modifiers, ParentElement, Pixels, Quad,
    Render, Styled, TestAppContext, VisualTestContext, Window, div, px, size,
};
use settings::SettingsStore;
use ui::{ContextMenu, Popover, SurfaceKind, prelude::*};

const ROW_HEIGHT: Pixels = px(28.);
const ROW_RADIUS: Pixels = px(6.);
const ROW_TO_EDGE: Pixels = px(6.);
const POPOVER_PADDING: Pixels = px(12.);
/// The editor subtracts it, twice, from the height of its lists.
const LIST_PADDING: Pixels = px(7.);
const BORDER: Pixels = px(1.);

struct Probe<F>(F);

impl<F: Fn(&mut Window, &mut App) -> AnyElement + 'static> Render for Probe<F> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().items_start().p_4().child((self.0)(window, cx))
    }
}

fn open(
    cx: &mut TestAppContext,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Probe(build));
    cx.run_until_parked();
    cx
}

fn open_menu(
    cx: &mut TestAppContext,
    build: impl Fn(ContextMenu, &mut Window, &mut Context<ContextMenu>) -> ContextMenu + Copy + 'static,
) -> &mut VisualTestContext {
    open(cx, move |window, cx| {
        let menu: Entity<ContextMenu> =
            window.use_keyed_state("menu", cx, |window, cx| ContextMenu::new(window, cx, build));
        menu.into_any_element()
    })
}

#[track_caller]
fn bounds_of(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"))
}

/// The fill that shows behind the row at `position` while the mouse is over it.
#[track_caller]
fn hovered_fill(cx: &mut VisualTestContext, row: Bounds<Pixels>) -> Quad {
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let menu = bounds_of(cx, SurfaceKind::Popup.debug_selector());
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let center = row.center().scale(scale);
        window
            .painted_quads()
            .into_iter()
            .rfind(|quad| {
                quad.bounds.contains(&center)
                    && quad.bounds.size.height < menu.size.height.scale(scale)
                    && !quad.background.is_transparent()
            })
            .expect("the row under the mouse has a fill")
    })
}

#[gpui::test]
fn rows_of_a_menu_are_28_px_high_and_6_px_from_its_edges(cx: &mut TestAppContext) {
    let cx = open_menu(cx, |menu, _, _| {
        menu.entry("First", None, |_, _| {})
            .entry("Second", None, |_, _| {})
    });
    let menu = bounds_of(cx, SurfaceKind::Popup.debug_selector());
    let first = bounds_of(cx, "MENU_ITEM-First");
    let second = bounds_of(cx, "MENU_ITEM-Second");
    assert_eq!(second.top() - first.top(), ROW_HEIGHT);
    assert_eq!(
        menu.size.height,
        (ROW_HEIGHT + ROW_TO_EDGE + BORDER) * 2.,
        "the menu ends 6 px after its last row"
    );

    let fill = hovered_fill(cx, first);
    assert_eq!(
        bounds_of(cx, SurfaceKind::Popup.debug_selector()),
        menu,
        "the mouse changes a colour, never a size"
    );
    let scale = cx.update(|window, _| window.scale_factor());
    let expected = Bounds::new(
        menu.origin + gpui::point(ROW_TO_EDGE + BORDER, ROW_TO_EDGE + BORDER),
        size(menu.size.width - (ROW_TO_EDGE + BORDER) * 2., ROW_HEIGHT),
    );
    assert_eq!(fill.bounds, expected.scale(scale));
    assert_eq!(fill.corner_radii.top_left, ROW_RADIUS.scale(scale));
}

#[gpui::test]
fn a_long_entry_of_a_menu_ends_before_the_edge(cx: &mut TestAppContext) {
    let cx = open_menu(cx, |menu, _, _| {
        menu.fixed_width(px(200.).into())
            .entry("Compare with the branch of last week", None, |_, _| {})
            .submenu("Everything about the branch of last week", |menu, _, _| {
                menu
            })
    });
    let menu = bounds_of(cx, SurfaceKind::Popup.debug_selector());
    let label = bounds_of(cx, "MENU_ITEM-Compare with the branch of last week");
    assert!(
        label.right() <= menu.right() - ROW_TO_EDGE - BORDER,
        "{label:?} in {menu:?}"
    );
}

#[gpui::test]
fn a_menu_without_entries_says_so_in_a_row_of_the_same_size(cx: &mut TestAppContext) {
    let cx = open_menu(cx, |menu, _, _| menu);
    let menu = bounds_of(cx, SurfaceKind::Popup.debug_selector());
    assert_eq!(menu.size.height, ROW_HEIGHT + (ROW_TO_EDGE + BORDER) * 2.);
}

#[gpui::test]
fn content_of_a_popover_is_12_px_from_its_edges(cx: &mut TestAppContext) {
    let cx = open(cx, |_, _| {
        Popover::new()
            .child(
                div()
                    .debug_selector(|| "CONTENT".into())
                    .w(px(100.))
                    .h(px(40.)),
            )
            .into_any_element()
    });
    let popover = bounds_of(cx, SurfaceKind::Popup.debug_selector());
    let content = bounds_of(cx, "CONTENT");
    assert_eq!(content.left() - popover.left(), POPOVER_PADDING);
    assert_eq!(content.top() - popover.top(), POPOVER_PADDING);
    assert_eq!(popover.right() - content.right(), POPOVER_PADDING);
    assert_eq!(popover.bottom() - content.bottom(), POPOVER_PADDING);
}

#[gpui::test]
fn a_popover_for_a_list_adds_room_only_above_and_below_it(cx: &mut TestAppContext) {
    let cx = open(cx, |_, _| {
        Popover::for_list()
            .child(
                div()
                    .debug_selector(|| "LIST".into())
                    .w(px(100.))
                    .h(px(48.)),
            )
            .into_any_element()
    });
    let popover = bounds_of(cx, SurfaceKind::Popup.debug_selector());
    let list = bounds_of(cx, "LIST");
    assert_eq!(list.left() - popover.left(), BORDER);
    assert_eq!(popover.right() - list.right(), BORDER);
    assert_eq!(list.top() - popover.top(), BORDER + LIST_PADDING);
    assert_eq!(popover.bottom() - list.bottom(), BORDER + LIST_PADDING);
}
