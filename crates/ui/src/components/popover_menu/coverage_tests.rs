use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Anchor, App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement, Modifiers, Render, StyleRefinement, TestAppContext, Window,
    point, px,
};

use super::{PopoverMenu, PopoverMenuHandle};
use crate::ContextMenu;
use crate::prelude::*;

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
        div().debug_selector(|| "test-popover-menu".to_string())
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
