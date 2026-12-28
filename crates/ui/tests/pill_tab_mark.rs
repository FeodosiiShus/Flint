#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    Bounds, Context, Modifiers, Render, TestAppContext, VisualTestContext, Window, div, px,
};
use settings::SettingsStore;
use ui::{PillTab, TabCloseSlot, prelude::*};

struct MarkedTab {
    menu_open: bool,
}

impl Render for MarkedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let part = |selector: &'static str| div().size_4().debug_selector(move || selector.into());
        div().size_full().flex().items_start().p_4().child(
            PillTab::new("tab")
                .debug_selector(|| "TAB".into())
                .menu_open(self.menu_open)
                .close_slot(TabCloseSlot::over_name(1.).content(Some(part("CROSS"))))
                .name(|_, _| {
                    div()
                        .debug_selector(|| "NAME".into())
                        .child(Label::new("weather"))
                        .into_any_element()
                })
                .end_slot(part("MARK")),
        )
    }
}

fn open(menu_open: bool, cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| MarkedTab { menu_open });
    cx.run_until_parked();
    cx
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector)
}

#[gpui::test]
fn the_cross_takes_the_place_of_the_mark_under_the_mouse(cx: &mut TestAppContext) {
    let cx = open(false, cx);
    let tab = bounds(cx, "TAB").expect("the tab is painted");
    let name = bounds(cx, "NAME").expect("the name is painted");
    assert!(bounds(cx, "MARK").is_some());
    assert!(bounds(cx, "CROSS").is_none());

    cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
    cx.run_until_parked();

    assert!(bounds(cx, "MARK").is_none(), "nothing is under the cross");
    let cross = bounds(cx, "CROSS").expect("the cross shows");
    assert_eq!(bounds(cx, "TAB"), Some(tab));
    assert_eq!(bounds(cx, "NAME"), Some(name), "the name stays whole");
    assert!(cross.left() >= name.right(), "{cross:?} beside {name:?}");
    assert_eq!(tab.right() - cross.right(), px(7.));
}

#[gpui::test]
fn a_tab_with_an_open_menu_keeps_its_cross(cx: &mut TestAppContext) {
    let cx = open(true, cx);
    assert!(bounds(cx, "CROSS").is_some());
    assert!(bounds(cx, "MARK").is_none());
    assert!(bounds(cx, "NAME").is_some());
}

struct ControlTab {
    clicks: usize,
}

impl Render for ControlTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let part = |selector: &'static str| div().size_4().debug_selector(move || selector.into());
        let lock = part("LOCK")
            .id("lock")
            .on_click(cx.listener(|this, _, _, _| this.clicks += 1));
        div().size_full().flex().items_start().p_4().child(
            PillTab::new("tab")
                .debug_selector(|| "TAB".into())
                .close_slot(TabCloseSlot::over_name(1.).content(Some(part("CROSS"))))
                .name(|_, _| {
                    div()
                        .debug_selector(|| "NAME".into())
                        .child(Label::new("weather.rs"))
                        .into_any_element()
                })
                .end_control(lock),
        )
    }
}

#[gpui::test]
fn a_control_stays_beside_the_cross_and_is_clicked(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (view, cx) = cx.add_window_view(|_, _| ControlTab { clicks: 0 });
    cx.run_until_parked();
    let tab = bounds(cx, "TAB").expect("the tab is painted");
    let lock = bounds(cx, "LOCK").expect("the lock is painted");

    cx.simulate_mouse_move(lock.center(), None, Modifiers::none());
    cx.run_until_parked();

    let cross = bounds(cx, "CROSS").expect("the cross shows");
    assert_eq!(bounds(cx, "TAB"), Some(tab));
    assert_eq!(bounds(cx, "LOCK"), Some(lock), "the lock stays where it is");
    assert!(cross.right() <= lock.left(), "{cross:?} before {lock:?}");
    assert!(
        lock.left() - cross.right() <= px(6.),
        "no hole: {cross:?} {lock:?}"
    );
    cx.simulate_click(lock.center(), Modifiers::none());
    view.read_with(cx, |view, _| assert_eq!(view.clicks, 1));
}
