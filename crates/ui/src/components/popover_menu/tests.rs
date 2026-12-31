use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Anchor, App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement, Modifiers, MouseButton, Render, StyleRefinement, TestAppContext,
    VisualTestContext, Window, point, px, size,
};

use super::{PopoverMenu, PopoverMenuHandle};
use crate::prelude::*;
use crate::{ContextMenu, right_click_menu};

#[test]
fn the_menu_attaches_to_the_side_of_the_trigger_that_its_anchor_faces() {
    let menu = |anchor| PopoverMenu::<ContextMenu>::new("menu").anchor(anchor);
    for (anchor, attach) in [
        (Anchor::TopLeft, Anchor::BottomLeft),
        (Anchor::TopCenter, Anchor::BottomCenter),
        (Anchor::TopRight, Anchor::BottomRight),
        (Anchor::BottomLeft, Anchor::TopLeft),
        (Anchor::BottomCenter, Anchor::TopCenter),
        (Anchor::BottomRight, Anchor::TopRight),
        (Anchor::LeftCenter, Anchor::LeftCenter),
        (Anchor::RightCenter, Anchor::RightCenter),
    ] {
        assert_eq!(menu(anchor).resolved_attach(), attach, "{anchor:?}");
    }
    let explicit = menu(Anchor::TopLeft).attach(Anchor::TopRight);
    assert_eq!(
        explicit.anchor(Anchor::BottomLeft).resolved_attach(),
        Anchor::TopRight
    );
    assert_eq!(
        menu(Anchor::RightCenter).resolved_offset(),
        point(px(-4.), px(0.))
    );
}

struct TestPopoverMenu(FocusHandle);

impl Focusable for TestPopoverMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.0.clone()
    }
}

impl EventEmitter<DismissEvent> for TestPopoverMenu {}

impl Render for TestPopoverMenu {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(200.))
            .h(px(100.))
            .debug_selector(|| "test-popover-menu".to_string())
    }
}

struct CachedProbe(Rc<Cell<usize>>);

impl Render for CachedProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.set(self.0.get() + 1);
        div().debug_selector(|| "cached-probe".to_string())
    }
}

struct PopoverHost {
    handle: PopoverMenuHandle<TestPopoverMenu>,
    probe: Entity<CachedProbe>,
    previous_focus: FocusHandle,
}

impl Render for PopoverHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .child(
                div()
                    .id("popover-previous-focus")
                    .track_focus(&self.previous_focus)
                    .debug_selector(|| "popover-previous-focus".to_string()),
            )
            .child(
                self.probe
                    .clone()
                    .cached(StyleRefinement::default().size(px(20.))),
            )
            .child(
                div()
                    .debug_selector(|| "popover-trigger".to_string())
                    .child(
                        PopoverMenu::new("invalidation-menu")
                            .with_handle(self.handle.clone())
                            .menu(|_, cx| Some(cx.new(|cx| TestPopoverMenu(cx.focus_handle()))))
                            .trigger(Button::new("open-menu", "Open")),
                    ),
            )
    }
}

fn init_test_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = settings::SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

struct ContextMenuHost {
    handle: PopoverMenuHandle<ContextMenu>,
    probe: Entity<CachedProbe>,
    entries: usize,
}

impl Render for ContextMenuHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let entries = self.entries;
        let build_menu = move |window: &mut Window, cx: &mut App| {
            ContextMenu::build(window, cx, move |mut menu, _, _| {
                for index in 0..entries {
                    menu = menu.entry(format!("Entry {index}"), None, |_, _| {});
                }
                menu
            })
        };
        v_flex()
            .size_full()
            .items_start()
            .child(
                self.probe
                    .clone()
                    .cached(StyleRefinement::default().size(px(20.))),
            )
            .child(
                right_click_menu::<ContextMenu>("right-click-menu")
                    .trigger(|_, _, _| {
                        div()
                            .size(px(40.))
                            .debug_selector(|| "right-click-trigger".to_string())
                    })
                    .menu(build_menu),
            )
            .child(
                div()
                    .debug_selector(|| "context-menu-trigger".to_string())
                    .child(
                        PopoverMenu::new("context-menu")
                            .with_handle(self.handle.clone())
                            .menu(move |window, cx| Some(build_menu(window, cx)))
                            .trigger(Button::new("open-context-menu", "Open")),
                    ),
            )
    }
}

struct CrampedHost {
    handle: PopoverMenuHandle<TestPopoverMenu>,
    trigger_left: Pixels,
}

const LEFT_SIDE_DISTANCE: Pixels = px(60.);

impl Render for CrampedHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(
            div()
                .absolute()
                .top(px(40.))
                .left(self.trigger_left)
                .debug_selector(|| "cramped-trigger".to_string())
                .child(
                    PopoverMenu::new("cramped-menu")
                        .with_handle(self.handle.clone())
                        .menu(|_, cx| Some(cx.new(|cx| TestPopoverMenu(cx.focus_handle()))))
                        .trigger(Button::new("open-cramped-menu", "Open"))
                        .anchor(Anchor::TopLeft)
                        .attach(Anchor::TopRight)
                        .offset(point(px(0.), px(0.)))
                        .left_side_when_cramped(LEFT_SIDE_DISTANCE),
                ),
        )
    }
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn right_click_and_context_menus_do_not_redraw_unrelated_cached_views(cx: &mut TestAppContext) {
    init_test_theme(cx);
    let render_count = Rc::new(Cell::new(0));
    let probe_count = render_count.clone();
    let (host, visual_cx) = cx.add_window_view(|_, cx| ContextMenuHost {
        handle: PopoverMenuHandle::default(),
        probe: cx.new(|_| CachedProbe(probe_count)),
        entries: 1,
    });
    draw(visual_cx);
    let trigger_bounds = visual_cx
        .debug_bounds("right-click-trigger")
        .expect("the right-click trigger is painted");
    render_count.set(0);

    visual_cx.simulate_mouse_down(
        trigger_bounds.center(),
        MouseButton::Right,
        Modifiers::none(),
    );
    draw(visual_cx);
    assert!(visual_cx.debug_bounds("MENU_ITEM-Entry 0").is_some());
    assert_eq!(render_count.get(), 0, "opening the right-click menu");

    visual_cx.simulate_click(point(px(10.), px(600.)), Modifiers::none());
    draw(visual_cx);
    assert!(visual_cx.debug_bounds("MENU_ITEM-Entry 0").is_none());
    assert_eq!(render_count.get(), 0, "closing the right-click menu");

    let handle = visual_cx.read(|cx| host.read(cx).handle.clone());
    visual_cx.update(|window, cx| handle.show(window, cx));
    draw(visual_cx);
    assert!(visual_cx.debug_bounds("MENU_ITEM-Entry 0").is_some());
    assert_eq!(render_count.get(), 0, "opening the context menu");

    visual_cx.update(|_, cx| handle.hide(cx));
    draw(visual_cx);
    assert!(visual_cx.debug_bounds("MENU_ITEM-Entry 0").is_none());
    assert_eq!(render_count.get(), 0, "closing the context menu");
}

#[gpui::test]
fn left_side_when_cramped_opens_left_near_the_right_edge_and_right_elsewhere(
    cx: &mut TestAppContext,
) {
    init_test_theme(cx);
    let (host, visual_cx) = cx.add_window_view(|_, _| CrampedHost {
        handle: PopoverMenuHandle::default(),
        trigger_left: px(100.),
    });
    draw(visual_cx);
    let handle = visual_cx.read(|cx| host.read(cx).handle.clone());
    visual_cx.update(|window, cx| handle.show(window, cx));

    for scale_factor in [1., 2.] {
        visual_cx.simulate_scale_factor_change(scale_factor);
        for window_width in [px(800.), px(1400.)] {
            visual_cx.simulate_resize(size(window_width, px(600.)));
            for (trigger_left, opens_left) in [
                (window_width - px(120.), true),
                (window_width - px(400.), false),
                (px(100.), false),
            ] {
                host.update(visual_cx, |host, cx| {
                    host.trigger_left = trigger_left;
                    cx.notify();
                });
                draw(visual_cx);
                draw(visual_cx);
                let trigger = visual_cx
                    .debug_bounds("cramped-trigger")
                    .expect("the trigger is painted");
                let menu = visual_cx
                    .debug_bounds("test-popover-menu")
                    .expect("the menu is painted");
                let (actual, expected) = if opens_left {
                    (menu.right(), trigger.right() - LEFT_SIDE_DISTANCE)
                } else {
                    (menu.left(), trigger.right())
                };
                assert!(
                    (actual - expected).abs() <= px(1.),
                    "window {window_width:?} at {scale_factor}x with the trigger at \
                     {trigger_left:?}: menu {menu:?}, trigger {trigger:?}"
                );
                assert!(menu.left() >= px(0.) && menu.right() <= window_width);
            }
        }
    }
}

struct SideAnchorHost {
    trigger_left: Pixels,
    handle: PopoverMenuHandle<TestPopoverMenu>,
}

impl Render for SideAnchorHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(
            div()
                .absolute()
                .top(px(100.))
                .left(self.trigger_left)
                .debug_selector(|| "side-anchor-trigger".to_string())
                .child(
                    PopoverMenu::new("side-anchor-menu")
                        .with_handle(self.handle.clone())
                        .anchor(Anchor::LeftCenter)
                        .menu(|_, cx| Some(cx.new(|cx| TestPopoverMenu(cx.focus_handle()))))
                        .trigger(Button::new("open-side-anchor-menu", "Open")),
                ),
        )
    }
}

#[gpui::test]
fn a_left_center_anchor_opens_the_menu_four_pixels_right_of_the_trigger(cx: &mut TestAppContext) {
    init_test_theme(cx);
    let (host, visual_cx) = cx.add_window_view(|_, _| SideAnchorHost {
        trigger_left: px(300.),
        handle: PopoverMenuHandle::default(),
    });
    draw(visual_cx);
    let trigger = visual_cx
        .debug_bounds("side-anchor-trigger")
        .expect("the trigger is painted");
    let handle = visual_cx.read(|cx| host.read(cx).handle.clone());
    visual_cx.update(|window, cx| handle.show(window, cx));
    draw(visual_cx);
    draw(visual_cx);
    let menu = visual_cx
        .debug_bounds("test-popover-menu")
        .expect("the menu is painted");
    assert!(
        (menu.left() - (trigger.left() + px(4.))).abs() <= px(1.),
        "the menu is not 4 px from the trigger: menu {menu:?}, trigger {trigger:?}"
    );
}

#[gpui::test]
fn opening_a_popover_menu_does_not_redraw_unrelated_cached_views(cx: &mut TestAppContext) {
    init_test_theme(cx);
    let render_count = Rc::new(Cell::new(0));
    let probe_count = render_count.clone();
    let (host, visual_cx) = cx.add_window_view(|_, cx| PopoverHost {
        handle: PopoverMenuHandle::default(),
        probe: cx.new(|_| CachedProbe(probe_count)),
        previous_focus: cx.focus_handle(),
    });
    let previous_focus = visual_cx.read(|cx| host.read(cx).previous_focus.clone());
    visual_cx.update(|window, cx| window.focus(&previous_focus, cx));
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    let trigger_bounds = visual_cx
        .debug_bounds("popover-trigger")
        .expect("the trigger is painted");
    render_count.set(0);

    visual_cx.simulate_click(trigger_bounds.center(), Modifiers::none());
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(visual_cx.update(|_, cx| host.read(cx).handle.is_deployed()));
    assert_eq!(
        render_count.get(),
        0,
        "opening the menu redrew a view that does not present it"
    );

    visual_cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        render_count.get(),
        0,
        "the first deferred frame redrew a view that does not present the menu"
    );

    visual_cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(visual_cx.update(|window, cx| host.read(cx).handle.is_focused(window, cx)));
    assert!(visual_cx.debug_bounds("test-popover-menu").is_some());

    let handle = visual_cx.read(|cx| host.read(cx).handle.clone());
    visual_cx.update(|_, cx| handle.hide(cx));
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(!visual_cx.update(|_, cx| host.read(cx).handle.is_deployed()));
    assert!(
        visual_cx.update(|window, cx| host.read(cx).previous_focus.is_focused(window)),
        "closing the menu restored the previous focus"
    );

    render_count.set(0);
    let trigger_bounds = visual_cx
        .debug_bounds("popover-trigger")
        .expect("the trigger is still painted");
    visual_cx.simulate_click(trigger_bounds.center(), Modifiers::none());
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(visual_cx.update(|_, cx| host.read(cx).handle.is_deployed()));
    assert_eq!(
        render_count.get(),
        0,
        "reopening the menu redrew a view that does not present it"
    );
}

#[gpui::test]
fn closing_a_refreshed_menu_focuses_what_had_the_focus_before_the_first_one(
    cx: &mut TestAppContext,
) {
    init_test_theme(cx);
    let (host, cx) = cx.add_window_view(|_, cx| PopoverHost {
        handle: PopoverMenuHandle::default(),
        probe: cx.new(|_| CachedProbe(Rc::default())),
        previous_focus: cx.focus_handle(),
    });
    let (handle, previous_focus) = cx.read(|cx| {
        let host = host.read(cx);
        (host.handle.clone(), host.previous_focus.clone())
    });
    let settle = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            draw(cx);
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        draw(cx);
    };
    cx.update(|window, cx| window.focus(&previous_focus, cx));
    draw(cx);
    let trigger = cx
        .debug_bounds("popover-trigger")
        .expect("the trigger is painted");
    cx.simulate_click(trigger.center(), Modifiers::none());
    settle(cx);
    assert!(cx.update(|window, cx| handle.is_focused(window, cx)));

    let first_menu_focus = cx.update(|window, cx| window.focused(cx));
    cx.update(|window, cx| {
        handle.refresh_menu(
            window,
            cx,
            Rc::new(|_, cx| Some(cx.new(|cx| TestPopoverMenu(cx.focus_handle())))),
        )
    });
    settle(cx);
    assert!(cx.update(|window, cx| handle.is_focused(window, cx)));
    assert_ne!(
        cx.update(|window, cx| window.focused(cx)),
        first_menu_focus,
        "another menu is open now"
    );

    cx.update(|_, cx| handle.hide(cx));
    draw(cx);
    assert!(!handle.is_deployed());
    assert!(cx.update(|window, _| previous_focus.is_focused(window)));
}

#[gpui::test]
fn a_long_menu_in_the_smallest_window_stays_inside_and_its_last_entry_is_reached(
    cx: &mut TestAppContext,
) {
    init_test_theme(cx);
    let entries = 40;
    let (host, visual_cx) = cx.add_window_view(|_, cx| ContextMenuHost {
        handle: PopoverMenuHandle::default(),
        probe: cx.new(|_| CachedProbe(Rc::default())),
        entries,
    });
    let smallest_window = size(px(405.), px(277.));
    visual_cx.simulate_resize(smallest_window);
    draw(visual_cx);
    let trigger = visual_cx
        .debug_bounds("context-menu-trigger")
        .expect("the trigger is painted");
    let settle = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            draw(cx);
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        draw(cx);
    };
    visual_cx.simulate_click(trigger.center(), Modifiers::none());
    // A keyboard user opens the menu without the mouse over a row.
    visual_cx.simulate_mouse_move(point(px(400.), px(270.)), None, Modifiers::none());
    visual_cx.run_until_parked();
    settle(visual_cx);
    let handle = visual_cx.read(|cx| host.read(cx).handle.clone());
    assert!(
        visual_cx.update(|window, cx| handle.is_focused(window, cx)),
        "the menu has focus, so SelectLast reaches its last entry"
    );
    visual_cx.dispatch_action(menu::SelectLast);
    visual_cx.run_until_parked();
    // The click left the mouse over a row; the next draw would hover it and
    // clear the selection. Move away first, as a keyboard user would not hover.
    visual_cx.simulate_mouse_move(point(px(400.), px(270.)), None, Modifiers::none());
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));

    let selected = handle
        .deployed_menu()
        .and_then(|menu| menu.read_with(visual_cx, |menu, _| menu.selected_index()));
    assert_eq!(
        selected,
        Some(entries - 1),
        "SelectLast selects the last entry"
    );
    let surface = visual_cx
        .debug_bounds("SURFACE-Popup")
        .expect("the menu surface is painted");
    let last_selector: &'static str =
        Box::leak(format!("MENU_ITEM-Entry {}", entries - 1).into_boxed_str());
    let last = visual_cx
        .debug_bounds(last_selector)
        .expect("the last entry is painted");
    let title_bar_extent =
        visual_cx.update(|window, cx| crate::utils::title_bar_extent(window, cx));
    assert!(
        surface.top() >= title_bar_extent,
        "the menu {surface:?} starts below the {title_bar_extent:?} title bar"
    );
    assert!(
        surface.bottom() <= smallest_window.height
            && surface.left() >= px(0.)
            && surface.right() <= smallest_window.width
            && last.top() >= surface.top()
            && last.bottom() <= surface.bottom(),
        "the menu {surface:?} stays inside the {smallest_window:?} window and \
         the last entry {last:?} is painted inside it"
    );
}
