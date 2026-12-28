use super::*;
use crate::dock::test::TestPanel;
use gpui::{
    AnyElement, Bounds, EventEmitter, FocusHandle, Focusable, Pixels, Render, SharedString,
};

const LONG_NAME: &str = "a_very_long_file_name_that_needs_all_of_its_tab.rs";

/// `TestItem` draws no name on its tab, and the name is what the cross must not cover.
struct NamedItem {
    name: SharedString,
    is_dirty: bool,
    focus_handle: FocusHandle,
}

impl EventEmitter<()> for NamedItem {}

impl Focusable for NamedItem {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for NamedItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus_handle)
    }
}

impl crate::Item for NamedItem {
    type Event = ();

    fn tab_content_text(&self, _: usize, _: &App) -> SharedString {
        self.name.clone()
    }

    fn is_dirty(&self, _: &App) -> bool {
        self.is_dirty
    }

    fn tab_width_text(&self, _: usize, _: &App) -> Option<SharedString> {
        Some(self.name.clone())
    }

    fn tab_tooltip_content(&self, _: &App) -> Option<crate::item::TabTooltipContent> {
        Some(crate::item::TabTooltipContent::Custom(Box::new(
            ui::Tooltip::element(|_, _| {
                div()
                    .debug_selector(|| "NAMED_ITEM_TOOLTIP".into())
                    .child("tooltip")
                    .into_any_element()
            }),
        )))
    }
}

fn add_named_item(pane: &Entity<Pane>, name: &str, is_dirty: bool, cx: &mut VisualTestContext) {
    let name = SharedString::from(name.to_string());
    pane.update_in(cx, |pane, window, cx| {
        let item = cx.new(|cx| NamedItem {
            name,
            is_dirty,
            focus_handle: cx.focus_handle(),
        });
        pane.add_item(Box::new(item), false, false, None, window, cx);
    });
}

fn names(pane: &Entity<Pane>, cx: &mut VisualTestContext) -> Vec<SharedString> {
    pane.read_with(cx, |pane, cx| {
        pane.items()
            .map(|item| item.tab_content_text(0, cx))
            .collect()
    })
}

async fn open_pane(cx: &mut TestAppContext) -> (Entity<Pane>, &mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, None, cx).await;
    let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx));
    let pane = workspace.read_with(cx, |workspace, _| workspace.active_pane().clone());
    cx.simulate_resize(size(px(1200.), px(600.)));
    (pane, cx)
}

fn drawn(cx: &mut VisualTestContext, selector: String) -> Bounds<Pixels> {
    let selector = selector.leak();
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn move_away(cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(gpui::point(px(1.), px(500.)), None, Modifiers::none());
    cx.run_until_parked();
}

fn settle_tab_widths(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

/// The cross of the last drawn tab, which is the one [`CLOSE_BUTTON-close tab`] names.
fn cross(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    drawn(cx, "CLOSE_BUTTON-close tab".to_string())
}

/// Hovers the last of three tabs, which isn't open, and closes it by its cross.
fn assert_cross_over_the_tab(
    pane: &Entity<Pane>,
    name: &str,
    close_position: ClosePosition,
    cx: &mut VisualTestContext,
) {
    add_named_item(pane, "first.rs", false, cx);
    add_named_item(pane, "second.rs", false, cx);
    add_named_item(pane, name, false, cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(0, false, false, window, cx)
    });
    cx.run_until_parked();
    move_away(cx);
    let drawn_row = |cx: &mut VisualTestContext| {
        [0, 1, 2].map(|index| {
            (
                drawn(cx, format!("TAB-{index}")),
                drawn(cx, format!("TAB_CONTENT-{index}")),
            )
        })
    };
    let at_rest = drawn_row(cx);
    let (tab, content) = at_rest[2];
    assert!(
        content.size.width > px(0.),
        "the name is drawn: {content:?}"
    );
    assert_eq!(
        content.left() - tab.left(),
        tab.right() - content.right(),
        "a tab that isn't open keeps no room for its cross: {tab:?}, {content:?}"
    );

    cx.simulate_mouse_move(content.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(drawn_row(cx), at_rest, "hovering moves nothing");
    let close = cross(cx);
    let from_edge = match close_position {
        ClosePosition::Left => close.left() - tab.left(),
        ClosePosition::Right => tab.right() - close.right(),
    };
    assert_eq!(from_edge, px(7.), "{close:?} in {tab:?}");

    cx.simulate_click(close.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(names(pane, cx), ["first.rs", "second.rs"]);
}

#[gpui::test]
async fn the_cross_lies_over_the_end_of_a_short_file_name(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    assert_cross_over_the_tab(&pane, "a.rs", ClosePosition::Right, cx);
}

#[gpui::test]
async fn the_cross_lies_over_the_end_of_a_long_file_name(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    assert_cross_over_the_tab(&pane, LONG_NAME, ClosePosition::Right, cx);
}

#[gpui::test]
async fn a_cross_at_the_left_lies_over_the_start_of_the_tab(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.tabs.get_or_insert_default().close_position = Some(ClosePosition::Left);
        });
    });
    assert_cross_over_the_tab(&pane, "a.rs", ClosePosition::Left, cx);
}

#[gpui::test]
async fn a_click_in_the_middle_of_a_short_file_tab_opens_it(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    add_named_item(&pane, "first.rs", false, cx);
    add_named_item(&pane, "ab", false, cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(0, false, false, window, cx)
    });
    cx.run_until_parked();
    let tab = drawn(cx, "TAB-1".to_string());
    cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(tab.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(names(&pane, cx), ["first.rs", "ab"], "nothing was closed");
    assert_eq!(pane.read_with(cx, |pane, _| pane.active_item_index()), 1);
}

#[gpui::test]
async fn the_dot_and_the_cross_share_one_place(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    add_named_item(&pane, "same.rs", true, cx);
    add_named_item(&pane, "same.rs", false, cx);
    add_named_item(&pane, "open.rs", false, cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(2, false, false, window, cx)
    });
    cx.run_until_parked();
    move_away(cx);

    let unsaved = drawn(cx, "TAB-0".to_string());
    let saved = drawn(cx, "TAB-1".to_string());
    assert!(
        unsaved.size.width > saved.size.width,
        "only the unsaved tab keeps room, for its dot: {unsaved:?}, {saved:?}"
    );
    let dot = drawn(cx, "TAB_DIRTY_DOT-0".to_string());
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(1, false, false, window, cx)
    });
    cx.run_until_parked();
    let open = drawn(cx, "TAB-1".to_string());
    let close = cross(cx);
    let unsaved_now = drawn(cx, "TAB-0".to_string());
    assert_eq!(open.size.width, unsaved_now.size.width);
    assert_eq!(
        close.center().x - open.left(),
        dot.center().x - unsaved.left()
    );
}

#[gpui::test]
async fn clicking_a_short_file_tab_keeps_its_width(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    add_named_item(&pane, "same.rs", true, cx);
    add_named_item(&pane, "other.rs", false, cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(1, false, false, window, cx)
    });
    settle_tab_widths(cx);
    move_away(cx);

    let rest = drawn(cx, "TAB-0".to_string());
    assert!(
        rest.size.width < px(120.),
        "a short file tab keeps its natural width: {rest:?}"
    );
    cx.simulate_mouse_move(rest.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        drawn(cx, "TAB-0".to_string()),
        rest,
        "hovering moves nothing"
    );

    cx.simulate_click(rest.center(), Modifiers::none());
    settle_tab_widths(cx);
    move_away(cx);
    assert_eq!(
        drawn(cx, "TAB-0".to_string()).size.width,
        rest.size.width,
        "clicking the unsaved tab keeps its width"
    );
    assert_eq!(pane.read_with(cx, |pane, _| pane.active_item_index()), 0);
}

#[gpui::test]
async fn forty_file_tabs_shrink_to_the_floor_but_a_short_one_keeps_its_width(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = open_pane(cx).await;
    add_named_item(&pane, "a.rs", false, cx);
    for index in 0..40 {
        add_named_item(
            &pane,
            &format!("a_very_long_file_name_that_needs_all_of_its_tabs_{index}.rs"),
            false,
            cx,
        );
    }
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(1, false, false, window, cx)
    });
    settle_tab_widths(cx);
    move_away(cx);

    let short = drawn(cx, "TAB-0".to_string());
    assert!(
        short.size.width < px(120.),
        "a short tab is not widened to the shrunk floor: {short:?}"
    );
    let long = drawn(cx, "TAB-2".to_string());
    assert_eq!(
        long.size.width,
        px(120.),
        "a long tab gives way down to 120 px, no further: {long:?}"
    );
}

fn tab_widths_of(pane: &Entity<Pane>, cx: &App) -> Vec<Pixels> {
    let pane = pane.read(cx);
    (0..pane.items_len())
        .filter_map(|index| pane.tab_bar_scroll_handle.bounds_for_item(index))
        .map(|bounds| bounds.size.width)
        .collect()
}

#[gpui::test]
async fn opening_files_in_a_row_never_draws_a_tab_at_a_width_it_then_loses(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = open_pane(cx).await;
    for index in 0..14 {
        let name = if index % 3 == 0 {
            format!("{index}.rs")
        } else {
            format!("a_very_long_file_name_{index}.rs")
        };
        let item = cx.new(|cx| NamedItem {
            name: name.into(),
            is_dirty: false,
            focus_handle: cx.focus_handle(),
        });
        let first_frame = cx.update(|window, cx| {
            pane.update(cx, |pane, cx| {
                pane.add_item(Box::new(item), true, true, None, window, cx)
            });
            window.refresh();
            window.draw(cx).clear(cx);
            tab_widths_of(&pane, cx)
        });
        settle_tab_widths(cx);
        let settled = cx.update(|_, cx| tab_widths_of(&pane, cx));

        assert_eq!(first_frame, settled, "after file {index}");
    }
}

/// A tab whose title stays while what it draws changes, like the diagnostics' with their counts.
struct CountingItem {
    errors: usize,
    focus_handle: FocusHandle,
}

impl EventEmitter<()> for CountingItem {}

impl Focusable for CountingItem {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CountingItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus_handle)
    }
}

impl crate::Item for CountingItem {
    type Event = ();

    fn tab_content_text(&self, _: usize, _: &App) -> SharedString {
        "Diagnostics".into()
    }

    fn tab_content(&self, _: crate::item::TabContentParams, _: &Window, _: &App) -> AnyElement {
        div()
            .child(format!("Diagnostics {}", "9".repeat(self.errors)))
            .into_any_element()
    }
}

/// The width of the only tab in the first frame after `change`.
fn first_frame_after(
    pane: &Entity<Pane>,
    cx: &mut VisualTestContext,
    change: impl FnOnce(&mut Window, &mut App),
) -> Pixels {
    cx.update(|window, cx| {
        change(window, cx);
        window.refresh();
        window.draw(cx).clear(cx);
        tab_widths_of(pane, cx)[0]
    })
}

#[gpui::test]
async fn a_tab_that_draws_more_than_its_title_grows_in_the_same_frame(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    let item = cx.new(|cx| CountingItem {
        errors: 1,
        focus_handle: cx.focus_handle(),
    });
    pane.update_in(cx, |pane, window, cx| {
        pane.add_item(Box::new(item.clone()), true, true, None, window, cx)
    });
    settle_tab_widths(cx);
    let narrow = cx.update(|_, cx| tab_widths_of(&pane, cx)[0]);

    let wide = first_frame_after(&pane, cx, |_, cx| {
        item.update(cx, |item, cx| {
            item.errors = 12;
            cx.notify();
        })
    });

    assert!(wide > narrow, "{narrow:?} {wide:?}");
}

#[gpui::test]
async fn a_new_name_or_font_is_measured_again(cx: &mut TestAppContext) {
    use super::super::tab_slot::layouts::MEASURED;

    let (pane, cx) = open_pane(cx).await;
    let item = cx.new(|cx| NamedItem {
        name: "a.rs".into(),
        is_dirty: false,
        focus_handle: cx.focus_handle(),
    });
    pane.update_in(cx, |pane, window, cx| {
        pane.add_item(Box::new(item.clone()), true, true, None, window, cx)
    });
    settle_tab_widths(cx);
    let short = cx.update(|_, cx| tab_widths_of(&pane, cx)[0]);

    let renamed = first_frame_after(&pane, cx, |_, cx| {
        item.update(cx, |item, _| item.name = "a_longer_name.rs".into())
    });
    assert!(renamed > short, "{short:?} {renamed:?}");

    let larger = first_frame_after(&pane, cx, |_, cx| {
        set_ui_font(cx, |theme| theme.ui_font_size = Some(22.0.into()));
    });
    assert!(larger > renamed, "{renamed:?} {larger:?}");

    let measured = MEASURED.get();
    first_frame_after(&pane, cx, |_, cx| {
        set_ui_font(cx, |theme| {
            theme.ui_font_weight = Some(settings::FontWeightContent(700.));
        });
    });
    assert!(
        MEASURED.get() > measured,
        "a heavier font is measured again"
    );
}

fn set_ui_font(cx: &mut App, change: impl FnOnce(&mut settings::ThemeSettingsContent)) {
    use gpui::UpdateGlobal as _;

    settings::SettingsStore::update_global(cx, |store, cx| {
        store.update_user_settings(cx, |settings| change(&mut settings.theme));
    });
}

#[gpui::test]
async fn a_short_tab_makes_room_for_a_cross_under_the_mouse_in_the_same_frame(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = open_pane(cx).await;
    cx.update(|_, cx| set_close_button(cx, settings::ShowCloseButton::Hidden));
    for name in ["a.c", "b.c", "c.c"] {
        add_named_item(&pane, name, false, cx);
    }
    pane.update_in(cx, |pane, window, cx| {
        pane.activate_item(2, false, false, window, cx)
    });
    settle_tab_widths(cx);
    let without_cross = cx.update(|_, cx| tab_widths_of(&pane, cx)[0]);

    let with_cross = first_frame_after(&pane, cx, |_, cx| {
        set_close_button(cx, settings::ShowCloseButton::Hover)
    });

    assert!(
        with_cross > without_cross,
        "{without_cross:?} {with_cross:?}"
    );
}

fn set_close_button(cx: &mut App, show: settings::ShowCloseButton) {
    use gpui::UpdateGlobal as _;

    settings::SettingsStore::update_global(cx, |store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.tabs.get_or_insert_default().show_close_button = Some(show);
        });
    });
}

/// A locked file with an icon of its own, which the settings can turn off.
struct LockedItem {
    focus_handle: FocusHandle,
}

impl EventEmitter<()> for LockedItem {}

impl Focusable for LockedItem {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for LockedItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus_handle)
    }
}

impl crate::Item for LockedItem {
    type Event = ();

    fn tab_content_text(&self, _: usize, _: &App) -> SharedString {
        "locked.rs".into()
    }

    fn tab_width_text(&self, _: usize, _: &App) -> Option<SharedString> {
        Some("locked.rs".into())
    }

    fn tab_icon(&self, _: &Window, cx: &App) -> Option<ui::Icon> {
        <crate::item::ItemSettings as settings::Settings>::get_global(cx)
            .file_icons
            .then(|| ui::Icon::new(ui::IconName::File))
    }

    fn capability(&self, _: &App) -> language::Capability {
        language::Capability::Read
    }
}

#[gpui::test]
async fn a_locked_tab_is_measured_again_when_file_icons_go(cx: &mut TestAppContext) {
    use gpui::UpdateGlobal as _;

    let (pane, cx) = open_pane(cx).await;
    let set_file_icons = |cx: &mut App, shown: bool| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.tabs.get_or_insert_default().file_icons = Some(shown);
            });
        });
    };
    cx.update(|_, cx| set_file_icons(cx, true));
    let item = cx.new(|cx| LockedItem {
        focus_handle: cx.focus_handle(),
    });
    pane.update_in(cx, |pane, window, cx| {
        pane.add_item(Box::new(item), true, true, None, window, cx)
    });
    settle_tab_widths(cx);
    let with_icon = cx.update(|_, cx| tab_widths_of(&pane, cx)[0]);

    let without_icon = first_frame_after(&pane, cx, |_, cx| set_file_icons(cx, false));

    assert!(without_icon < with_icon, "{with_icon:?} {without_icon:?}");
}

#[gpui::test]
async fn a_squeezed_tab_is_laid_out_once_a_frame(cx: &mut TestAppContext) {
    use super::super::tab_slot::layouts::{MEASURED, PLACED};

    let (pane, cx) = open_pane(cx).await;
    for index in 0..20 {
        add_named_item(
            &pane,
            &format!("a_very_long_file_name_{index}.rs"),
            false,
            cx,
        );
    }
    settle_tab_widths(cx);
    let (measured, placed) = (MEASURED.get(), PLACED.get());

    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    assert_eq!(MEASURED.get() - measured, 0, "nothing is measured again");
    assert!(
        PLACED.get() - placed <= 20,
        "each tab once: {}",
        PLACED.get() - placed
    );
    assert!(PLACED.get() > placed, "the tabs are squeezed");
}

#[gpui::test]
async fn an_open_tab_wider_than_its_row_cuts_the_name_and_keeps_its_cross(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    add_named_item(&pane, &LONG_NAME.repeat(2), false, cx);
    let width = px(400.);
    cx.simulate_resize(size(width, px(600.)));
    settle_tab_widths(cx);
    move_away(cx);

    let tab = drawn(cx, "TAB-0".to_string());
    let close = cross(cx);
    assert!(tab.right() <= width, "{tab:?}");
    assert!(close.right() <= tab.right(), "{close:?} {tab:?}");
}

#[gpui::test]
async fn the_menu_of_a_tab_is_not_covered_by_its_tooltip(cx: &mut TestAppContext) {
    let (pane, cx) = open_pane(cx).await;
    add_named_item(&pane, "a.rs", false, cx);
    settle_tab_widths(cx);

    let tab = drawn(cx, "TAB-0".to_string());
    cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("NAMED_ITEM_TOOLTIP").is_some());

    cx.simulate_mouse_down(tab.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(tab.center(), MouseButton::Right, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("NAMED_ITEM_TOOLTIP").is_none());
}

#[gpui::test]
async fn tool_window_tabs_show_their_cross_over_the_name(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, None, cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(700.)));
    let pane = workspace.update_in(cx, |workspace, window, cx| {
        let pane = cx.new(|cx| {
            let mut pane = Pane::new(
                workspace.weak_handle(),
                project.clone(),
                Default::default(),
                None,
                NewFile.boxed_clone(),
                false,
                window,
                cx,
            );
            pane.set_tab_bar_in_tool_window_header(true);
            pane
        });
        let panel = cx.new(|cx| {
            let mut panel = TestPanel::new(crate::dock::DockPosition::Bottom, 100, cx);
            panel.pane = Some(pane.clone());
            panel
        });
        workspace.add_panel(panel, window, cx);
        workspace.toggle_dock(crate::dock::DockPosition::Bottom, window, cx);
        pane
    });
    assert_cross_over_the_tab(&pane, "a.rs", ClosePosition::Right, cx);
}
