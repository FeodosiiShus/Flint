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
    AnyElement, App, Bounds, Context, Entity, Focusable as _, IntoElement, Modifiers,
    ParentElement, Pixels, Quad, Render, Styled, TestAppContext, VisualTestContext, Window, div,
    px, size,
};
use settings::SettingsStore;
use ui::{
    ContextMenu, ContextMenuEntry, DocumentationSide, POPUP_MENU_METRICS, Popover, PopupRowMetrics,
    PopupRowStyle, SurfaceKind, prelude::*,
};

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

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

fn open(
    cx: &mut TestAppContext,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    init(cx);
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
    let row = PopupRowMetrics::for_style(PopupRowStyle::Menu);
    assert_eq!(second.top() - first.top(), row.row_height());
    assert_eq!(
        menu.size.height,
        (row.row_height() + POPUP_MENU_METRICS.vertical_padding + BORDER) * 2.,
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
        menu.origin
            + gpui::point(
                BORDER + row.pill_inset_x,
                BORDER + POPUP_MENU_METRICS.vertical_padding + row.pill_inset_y,
            ),
        size(
            menu.size.width - (BORDER + row.pill_inset_x) * 2.,
            row.pill_height,
        ),
    );
    assert_eq!(fill.bounds, expected.scale(scale));
    assert_eq!(fill.corner_radii.top_left, row.pill_radius.scale(scale));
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
    let row = PopupRowMetrics::for_style(PopupRowStyle::Menu);
    assert!(
        label.right() <= menu.right() - BORDER - row.pill_inset_x - row.content_padding_x,
        "{label:?} in {menu:?}"
    );
}

#[gpui::test]
fn a_menu_without_entries_says_so_in_a_row_of_the_same_size(cx: &mut TestAppContext) {
    let cx = open_menu(cx, |menu, _, _| menu);
    let menu = bounds_of(cx, SurfaceKind::Popup.debug_selector());
    let row = PopupRowMetrics::for_style(PopupRowStyle::Menu);
    assert_eq!(
        menu.size.height,
        row.row_height() + (POPUP_MENU_METRICS.vertical_padding + BORDER) * 2.
    );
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

fn tooltip_over(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    let label = bounds_of(cx, selector);
    let on_the_text = label.origin + gpui::point(px(10.), label.size.height / 2.);
    cx.simulate_mouse_move(on_the_text, None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.debug_bounds(SurfaceKind::Tooltip.debug_selector())
        .is_some()
}

#[gpui::test]
fn only_a_cut_off_entry_of_a_menu_shows_its_whole_text_in_a_tooltip(cx: &mut TestAppContext) {
    let cx = open_menu(cx, |menu, _, _| {
        menu.fixed_width(px(200.).into())
            .entry("Compare with the branch of last week", None, |_, _| {})
            .entry("Copy path", None, |_, _| {})
            .item(
                ContextMenuEntry::new("Explained beside the menu when chosen")
                    .documentation_aside(DocumentationSide::Right, |_| div().into_any_element()),
            )
    });
    assert!(!tooltip_over(cx, "MENU_ITEM-Copy path"));
    assert!(tooltip_over(
        cx,
        "MENU_ITEM-Compare with the branch of last week"
    ));
    assert!(!tooltip_over(
        cx,
        "MENU_ITEM-Explained beside the menu when chosen"
    ));
}

#[gpui::test]
fn a_note_in_a_menu_reacts_neither_to_the_mouse_nor_to_the_keyboard(cx: &mut TestAppContext) {
    cx.disable_accessibility();
    init(cx);
    let (menu, cx) = cx.add_window_view(|window, cx| {
        ContextMenu::new(window, cx, |menu, _, _| {
            menu.entry("First", None, |_, _| {})
                .label("3 files are selected")
                .entry("Last", None, |_, _| {})
        })
    });
    cx.update(|window, cx| window.focus(&menu.focus_handle(cx), cx));
    cx.run_until_parked();
    cx.dispatch_action(menu::SelectNext);
    cx.dispatch_action(menu::SelectNext);
    assert_eq!(menu.read_with(cx, |menu, _| menu.selected_index()), Some(2));

    let first = bounds_of(cx, "MENU_ITEM-First");
    let last = bounds_of(cx, "MENU_ITEM-Last");
    let on_the_note = gpui::point(first.center().x, (first.center().y + last.center().y) / 2.);
    cx.simulate_mouse_move(on_the_note, None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let menu_height = bounds_of(cx, SurfaceKind::Popup.debug_selector())
        .size
        .height;
    cx.update(|window, _| {
        let scale = window.scale_factor();
        assert!(
            !window.painted_quads().iter().any(|quad| {
                quad.bounds.contains(&on_the_note.scale(scale))
                    && quad.bounds.size.height < menu_height.scale(scale)
                    && !quad.background.is_transparent()
            }),
            "the note has no fill under the mouse"
        );
    });
}
