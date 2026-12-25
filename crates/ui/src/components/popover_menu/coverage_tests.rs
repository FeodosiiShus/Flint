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

fn menu() -> PopoverMenu<ContextMenu> {
    PopoverMenu::<ContextMenu>::new("menu")
}

#[test]
fn popover_menu_new_has_default_state() {
    let menu = menu();
    assert_eq!(menu.id, gpui::ElementId::from("menu"));
    assert_eq!(menu.anchor, Anchor::TopLeft);
    assert_eq!(menu.attach, None);
    assert_eq!(menu.offset, None);
    assert!(!menu.full_width);
    assert!(menu.menu_builder.is_none());
    assert!(menu.child_builder.is_none());
    assert!(menu.trigger_handle.is_none());
    assert!(menu.on_open.is_none());
}

#[test]
fn popover_menu_full_width_sets_flag() {
    let menu = menu().full_width(true);
    assert!(menu.full_width);
}

#[test]
fn popover_menu_full_width_can_be_unset() {
    let menu = menu().full_width(true).full_width(false);
    assert!(!menu.full_width);
}

#[test]
fn popover_menu_anchor_updates_anchor() {
    let menu = menu().anchor(Anchor::BottomRight);
    assert_eq!(menu.anchor, Anchor::BottomRight);
}

#[test]
fn popover_menu_attach_sets_attach() {
    let menu = menu().attach(Anchor::TopCenter);
    assert_eq!(menu.attach, Some(Anchor::TopCenter));
}

#[test]
fn popover_menu_offset_sets_offset() {
    let menu = menu().offset(point(px(4.), px(-2.)));
    assert_eq!(menu.offset, Some(point(px(4.), px(-2.))));
}

#[test]
fn popover_menu_menu_sets_builder() {
    let menu: PopoverMenu<ContextMenu> = menu().menu(|_, _| None);
    assert!(menu.menu_builder.is_some());
}

#[test]
fn popover_menu_on_open_sets_callback() {
    let callback: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(|_, _| {});
    let menu = menu().on_open(callback);
    assert!(menu.on_open.is_some());
}

#[test]
fn popover_menu_with_handle_sets_trigger_handle() {
    let handle = super::PopoverMenuHandle::<ContextMenu>::default();
    let menu = menu().with_handle(handle);
    assert!(menu.trigger_handle.is_some());
}

#[test]
fn popover_menu_trigger_sets_child_builder() {
    let menu: PopoverMenu<ContextMenu> = menu().trigger(Button::new("trigger", "Open"));
    assert!(menu.child_builder.is_some());
}

#[test]
fn popover_menu_trigger_with_tooltip_sets_child_builder() {
    let menu: PopoverMenu<ContextMenu> = menu()
        .trigger_with_tooltip(Button::new("trigger", "Open"), |_, _| -> gpui::AnyView {
            unreachable!("tooltip builder is not invoked")
        });
    assert!(menu.child_builder.is_some());
}

macro_rules! resolved_attach_case {
    ($name:ident, $anchor:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let menu = menu().anchor($anchor);
            assert_eq!(menu.resolved_attach(), $expected);
        }
    };
}

resolved_attach_case!(
    popover_resolved_attach_top_left,
    Anchor::TopLeft,
    Anchor::BottomLeft
);
resolved_attach_case!(
    popover_resolved_attach_top_center,
    Anchor::TopCenter,
    Anchor::BottomCenter
);
resolved_attach_case!(
    popover_resolved_attach_top_right,
    Anchor::TopRight,
    Anchor::BottomRight
);
resolved_attach_case!(
    popover_resolved_attach_bottom_left,
    Anchor::BottomLeft,
    Anchor::TopLeft
);
resolved_attach_case!(
    popover_resolved_attach_bottom_center,
    Anchor::BottomCenter,
    Anchor::TopCenter
);
resolved_attach_case!(
    popover_resolved_attach_bottom_right,
    Anchor::BottomRight,
    Anchor::TopRight
);
resolved_attach_case!(
    popover_resolved_attach_left_center,
    Anchor::LeftCenter,
    Anchor::LeftCenter
);
resolved_attach_case!(
    popover_resolved_attach_right_center,
    Anchor::RightCenter,
    Anchor::RightCenter
);

#[test]
fn popover_menu_explicit_attach_wins_over_anchor_mapping() {
    let menu = menu().anchor(Anchor::TopLeft).attach(Anchor::TopRight);
    assert_eq!(menu.resolved_attach(), Anchor::TopRight);
}

#[test]
fn popover_menu_explicit_attach_survives_anchor_change() {
    let menu = menu().attach(Anchor::BottomCenter).anchor(Anchor::TopRight);
    assert_eq!(menu.resolved_attach(), Anchor::BottomCenter);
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
}

impl Render for ContextMenuHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let build_menu = |window: &mut Window, cx: &mut App| {
            ContextMenu::build(window, cx, |menu, _, _| menu.entry("Copy", None, |_, _| {}))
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
    assert!(visual_cx.debug_bounds("MENU_ITEM-Copy").is_some());
    assert_eq!(render_count.get(), 0, "opening the right-click menu");

    visual_cx.simulate_click(point(px(10.), px(600.)), Modifiers::none());
    draw(visual_cx);
    assert!(visual_cx.debug_bounds("MENU_ITEM-Copy").is_none());
    assert_eq!(render_count.get(), 0, "closing the right-click menu");

    let handle = visual_cx.read(|cx| host.read(cx).handle.clone());
    visual_cx.update(|window, cx| handle.show(window, cx));
    draw(visual_cx);
    assert!(visual_cx.debug_bounds("MENU_ITEM-Copy").is_some());
    assert_eq!(render_count.get(), 0, "opening the context menu");

    visual_cx.update(|_, cx| handle.hide(cx));
    draw(visual_cx);
    assert!(visual_cx.debug_bounds("MENU_ITEM-Copy").is_none());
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

struct RightClickHost {
    previous_focus: FocusHandle,
}

impl Render for RightClickHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str| {
            right_click_menu::<ContextMenu>(id)
                .trigger(move |_, _, _| {
                    div()
                        .w(px(400.))
                        .h(px(40.))
                        .debug_selector(move || id.to_string())
                })
                .menu(|window, cx| {
                    ContextMenu::build(window, cx, |menu, _, _| menu.entry("Copy", None, |_, _| {}))
                })
        };
        v_flex()
            .size_full()
            .items_start()
            .child(
                div()
                    .id("right-click-previous-focus")
                    .size(px(20.))
                    .track_focus(&self.previous_focus),
            )
            .child(tab("first-tab"))
            .child(tab("second-tab"))
    }
}

#[gpui::test]
fn a_right_click_while_a_menu_is_open_opens_the_menu_there(cx: &mut TestAppContext) {
    init_test_theme(cx);
    cx.update(|cx| cx.bind_keys([gpui::KeyBinding::new("escape", menu::Cancel, None)]));
    let (host, cx) = cx.add_window_view(|_, cx| RightClickHost {
        previous_focus: cx.focus_handle(),
    });
    let previous_focus = cx.read(|cx| host.read(cx).previous_focus.clone());
    let settle = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            draw(cx);
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        draw(cx);
    };

    for second_target in ["first-tab", "second-tab"] {
        cx.update(|window, cx| window.focus(&previous_focus, cx));
        draw(cx);
        let first = cx
            .debug_bounds("first-tab")
            .expect("the first tab is painted");
        cx.simulate_mouse_down(
            point(first.left() + px(300.), first.center().y),
            MouseButton::Right,
            Modifiers::none(),
        );
        settle(cx);
        assert!(cx.debug_bounds("MENU_ITEM-Copy").is_some());

        let second = cx
            .debug_bounds(second_target)
            .expect("the tab beside the menu is painted");
        let position = point(second.left() + px(10.), second.center().y);
        cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
        settle(cx);
        let row = cx
            .debug_bounds("MENU_ITEM-Copy")
            .unwrap_or_else(|| panic!("no menu after the second right click on {second_target}"));
        assert!(
            row.left() >= position.x && row.left() < position.x + px(100.),
            "the menu opens at the mouse: {row:?}, {position:?}"
        );

        cx.simulate_keystrokes("escape");
        settle(cx);
        assert!(
            cx.debug_bounds("MENU_ITEM-Copy").is_none(),
            "the menu has the keyboard, so Escape closes it"
        );
        assert!(
            cx.update(|window, _| previous_focus.is_focused(window)),
            "the focus is back where it was before both menus ({second_target})"
        );
    }
}
