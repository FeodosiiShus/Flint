use std::rc::Rc;

use gpui::{Anchor, App, Window, point, px};

use super::PopoverMenu;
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
