use super::*;
use crate::dock::{DockPosition, Panel, PanelEvent, PanelHeaderAction};
use crate::tests::init_test;
use crate::{MultiWorkspace, Workspace};
use fs::FakeFs;
use gpui::{
    AnyView, Context, EventEmitter, FocusHandle, Focusable, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, Pixels, Render, TestAppContext, UpdateGlobal as _, VisualTestContext, actions,
    point, size,
};
use project::Project;
use settings::SettingsStore;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

actions!(tool_window_tabs_test, [RunHeaderAction]);

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = tool_window_bar_test_only, no_json)]
struct ToggleNumberedPanel(u32);

fn toggle_numbered_panel(
    workspace: &mut Workspace,
    action: &ToggleNumberedPanel,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    for dock in workspace.all_docks().map(Clone::clone) {
        let target = dock
            .read(cx)
            .panel_handles()
            .enumerate()
            .find(|(_, panel)| panel.activation_priority(cx) == action.0)
            .map(|(index, panel)| (index, panel.activation_focus_handle(cx)));
        let Some((index, focus_handle)) = target else {
            continue;
        };
        dock.update(cx, |dock, cx| {
            dock.activate_panel(index, window, cx);
            dock.set_open(true, window, cx);
        });
        window.focus(&focus_handle, cx);
    }
}

struct HeaderContent;

impl Render for HeaderContent {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().flex_none().w(px(160.)).h_full()
    }
}

struct NumberedPanel {
    focus_handle: FocusHandle,
    position: DockPosition,
    priority: u32,
    name: &'static str,
    button: bool,
    count: usize,
    zoomed: bool,
    header_content: Option<Entity<HeaderContent>>,
}

impl NumberedPanel {
    fn toggle_zoom(&mut self, _: &crate::ToggleZoom, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(if self.zoomed {
            PanelEvent::ZoomOut
        } else {
            PanelEvent::ZoomIn
        });
    }
}

impl EventEmitter<PanelEvent> for NumberedPanel {}

impl Focusable for NumberedPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for NumberedPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .on_action(cx.listener(Self::toggle_zoom))
            .id("numbered-panel")
            .size_full()
            .track_focus(&self.focus_handle)
    }
}

impl Panel for NumberedPanel {
    fn persistent_name() -> &'static str {
        "NumberedPanel"
    }

    fn panel_key() -> &'static str {
        "NumberedPanel"
    }

    fn position(&self, _: &Window, _: &App) -> DockPosition {
        self.position
    }

    fn position_is_valid(&self, _: DockPosition) -> bool {
        true
    }

    fn set_position(&mut self, position: DockPosition, _: &mut Window, _: &mut Context<Self>) {
        self.position = position;
    }

    fn default_size(&self, _: &Window, _: &App) -> Pixels {
        if self.position == DockPosition::Bottom {
            px(240.)
        } else {
            ui::SIDEBAR_WIDTH
        }
    }

    fn icon(&self, _: &Window, _: &App) -> Option<IconName> {
        self.button.then_some(IconName::FileTree)
    }

    fn icon_tooltip(&self, _: &Window, _: &App) -> Option<&'static str> {
        Some(self.name)
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleNumberedPanel(self.priority))
    }

    fn icon_label(&self, _: &Window, _: &App) -> Option<String> {
        (self.count > 0).then(|| self.count.to_string())
    }

    fn activation_priority(&self) -> u32 {
        self.priority
    }

    fn header_content(&self, _: &Window, _: &App) -> Option<AnyView> {
        self.header_content.clone().map(Into::into)
    }

    fn is_zoomed(&self, _: &Window, _: &App) -> bool {
        self.zoomed
    }

    fn set_zoomed(&mut self, zoomed: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.zoomed = zoomed;
        cx.notify();
    }

    fn header_actions(&self, _: &Window, _: &App) -> Vec<PanelHeaderAction> {
        vec![PanelHeaderAction::new(
            "run",
            IconName::Plus,
            "Run Header Action",
            Box::new(RunHeaderAction),
        )]
    }
}

struct Setup {
    workspace: Entity<Workspace>,
    panels: Vec<Entity<NumberedPanel>>,
}

/// Panels in the order given; their priorities are their places in it, starting at one.
async fn setup<'a>(
    panels: &[(DockPosition, &'static str)],
    cx: &'a mut TestAppContext,
) -> (Setup, &'a mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, [], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let panels = workspace.update_in(cx, |workspace, window, cx| {
        workspace.register_action(toggle_numbered_panel);
        panels
            .iter()
            .zip(1..)
            .map(|(&(position, name), priority)| {
                let panel = cx.new(|cx| NumberedPanel {
                    focus_handle: cx.focus_handle(),
                    position,
                    priority,
                    name,
                    button: true,
                    count: 0,
                    zoomed: false,
                    header_content: None,
                });
                workspace.add_panel(panel.clone(), window, cx);
                panel
            })
            .collect()
    });
    cx.run_until_parked();
    (Setup { workspace, panels }, cx)
}

const DESIGN_PANELS: [(DockPosition, &str); 7] = [
    (DockPosition::Left, "Project Panel"),
    (DockPosition::Bottom, "Git"),
    (DockPosition::Left, "Changes"),
    (DockPosition::Bottom, "Terminal Panel"),
    (DockPosition::Bottom, "Search"),
    (DockPosition::Bottom, "Project Diagnostics Panel"),
    (DockPosition::Bottom, "Language Services Panel"),
];

fn open(setup: &Setup, position: DockPosition, cx: &mut VisualTestContext) {
    setup.workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_dock(position, window, cx)
    });
    cx.run_until_parked();
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let position = bounds(cx, selector).center();
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
}

fn right_click(cx: &mut VisualTestContext, selector: &'static str) {
    let position = bounds(cx, selector).center();
    cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Right,
        click_count: 1,
        ..Default::default()
    });
    cx.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Right,
        click_count: 1,
        ..Default::default()
    });
    cx.run_until_parked();
}

fn shown_panel(setup: &Setup, position: DockPosition, cx: &mut VisualTestContext) -> Option<u32> {
    setup.workspace.read_with(cx, |workspace, cx| {
        workspace
            .dock_at_position(position)
            .read(cx)
            .visible_panel()
            .map(|panel| panel.activation_priority(cx))
    })
}

fn has_focus(setup: &Setup, panel: usize, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        setup.panels[panel]
            .focus_handle(cx)
            .contains_focused(window, cx)
    })
}

#[gpui::test]
async fn there_are_no_icon_bars_and_every_side_has_tabs(cx: &mut TestAppContext) {
    let (setup, cx) = setup(
        &[
            (DockPosition::Left, "Project Panel"),
            (DockPosition::Bottom, "Terminal Panel"),
            (DockPosition::Right, "Outline"),
        ],
        cx,
    )
    .await;
    for position in [
        DockPosition::Left,
        DockPosition::Bottom,
        DockPosition::Right,
    ] {
        open(&setup, position, cx);
    }

    for bar in ["tool_window_bar_left", "tool_window_bar_right"] {
        assert_eq!(cx.debug_bounds(bar), None, "{bar} is gone");
    }
    bounds(cx, "tool_window_tab_left_0");
    bounds(cx, "tool_window_tab_bottom_0");
    bounds(cx, "tool_window_tab_right_0");
}

#[gpui::test]
async fn the_key_of_the_search_field_stands_together(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    let bind = |cx: &mut VisualTestContext, keystrokes: &'static str| {
        cx.update(|_, cx| {
            cx.clear_key_bindings();
            cx.bind_keys([gpui::KeyBinding::new(
                keystrokes,
                zed_actions::search_everywhere::Toggle { tab: None },
                None,
            )]);
            cx.refresh_windows();
        });
        cx.run_until_parked();
    };

    bind(cx, "shift");
    let single_shift = bounds(cx, "KEY_BINDING-shift").size.width;
    bind(cx, "shift shift");
    let joined_shift = bounds(cx, "KEY_BINDING-shift shift").size.width;
    // Layout snaps to device pixels, the size of a glyph doesn't.
    assert!(
        (joined_shift - single_shift * 2.).abs() < px(0.5),
        "the two Shift keys join with no extra room: {joined_shift:?} and {single_shift:?}"
    );

    bind(cx, "cmd-k");
    let command_k = bounds(cx, "KEY_BINDING-k").size.width;
    bind(cx, "cmd-p");
    let command_p = bounds(cx, "KEY_BINDING-p").size.width;
    bind(cx, "cmd-k cmd-p");
    let chord = bounds(cx, "KEY_BINDING-k p").size.width;
    assert!(
        chord > command_k + command_p,
        "different keystrokes stay apart: {chord:?} and {:?}",
        command_k + command_p
    );
}

#[gpui::test]
async fn the_sidebar_has_the_sizes_of_the_design(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);

    let sidebar = bounds(cx, "tool_window_left");
    let search = bounds(cx, "sidebar_search_field");
    let tab = bounds(cx, "tool_window_tab_left_0");
    let content = bounds(cx, "tool_window_content_left");
    let button = bounds(cx, "tool_windows_button");
    let editor = bounds(cx, "center_island");

    assert_eq!(sidebar.left(), px(0.), "the sidebar lies on the frame");
    assert_eq!(sidebar.size.width, px(260.));
    assert_eq!(search.size.height, px(30.));
    assert_eq!(search.left() - sidebar.left(), px(8.));
    assert_eq!(sidebar.right() - search.right(), px(8.));
    assert!(search.bottom() <= tab.top() && tab.bottom() <= content.top());
    assert!(content.bottom() <= button.top());
    assert_eq!(button.size.height, px(32.));
    assert_eq!(button.left() - sidebar.left(), px(8.));
    assert_eq!(button.bottom() + ui::SIDEBAR_INSET, sidebar.bottom());
    assert_eq!(sidebar.bottom(), editor.bottom());
    assert_eq!(
        editor.left(),
        sidebar.right(),
        "no second gap beside the sidebar"
    );
}

#[gpui::test]
async fn a_configured_panel_height_is_the_height_of_the_rows(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    cx.update(|_, cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.panel.get_or_insert_default().height = Some(52);
            });
        });
    });
    open(&setup, DockPosition::Left, cx);
    open(&setup, DockPosition::Bottom, cx);

    assert_eq!(bounds(cx, "tool_window_header_left").size.height, px(52.));
    assert_eq!(bounds(cx, "tool_window_header_bottom").size.height, px(52.));
}

#[gpui::test]
async fn the_tabs_stand_in_the_order_of_the_design(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    open(&setup, DockPosition::Bottom, cx);

    let lefts = |cx: &mut VisualTestContext, selectors: &[&'static str]| {
        selectors
            .iter()
            .map(|selector| bounds(cx, selector).left())
            .collect::<Vec<_>>()
    };
    // Dock indexes follow the priorities: Git 0, Terminal 1, Search 2, Problems 3, Services 4.
    let bottom = lefts(
        cx,
        &[
            "tool_window_tab_bottom_1",
            "tool_window_tab_bottom_2",
            "tool_window_tab_bottom_3",
            "tool_window_tab_bottom_0",
            "tool_window_tab_bottom_4",
        ],
    );
    assert!(
        bottom.is_sorted(),
        "Terminal, Search, Problems, Git, Services: {bottom:?}"
    );
    let left = lefts(cx, &["tool_window_tab_left_0", "tool_window_tab_left_1"]);
    assert!(left.is_sorted(), "Project, Changes: {left:?}");
}

#[gpui::test]
async fn a_tab_opens_its_tool_window_and_gives_it_the_focus(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);

    click(cx, "tool_window_tab_left_1");
    assert_eq!(shown_panel(&setup, DockPosition::Left, cx), Some(3));
    assert!(has_focus(&setup, 2, cx));

    click(cx, "tool_window_tab_left_1");
    assert_eq!(
        shown_panel(&setup, DockPosition::Left, cx),
        Some(3),
        "the open tab doesn't close its side"
    );
    assert!(has_focus(&setup, 2, cx));
}

#[gpui::test]
async fn the_bottom_side_is_opened_by_its_button_and_closed_again(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    assert_eq!(shown_panel(&setup, DockPosition::Bottom, cx), None);

    click(cx, "tool_windows_button");
    assert_eq!(
        shown_panel(&setup, DockPosition::Bottom, cx),
        Some(4),
        "the first time it shows Terminal"
    );
    assert!(has_focus(&setup, 3, cx));

    click(cx, "tool_window_tab_bottom_2");
    click(cx, "tool_windows_button");
    assert_eq!(shown_panel(&setup, DockPosition::Bottom, cx), None);
    cx.update(|window, cx| {
        let editor = setup.workspace.read(cx).active_pane().focus_handle(cx);
        assert!(
            editor.contains_focused(window, cx),
            "the editor has the focus again"
        );
    });

    click(cx, "tool_windows_button");
    assert_eq!(
        shown_panel(&setup, DockPosition::Bottom, cx),
        Some(5),
        "the tool window that was open last"
    );
}

#[gpui::test]
async fn the_button_and_the_problems_tab_count_the_errors(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    assert_eq!(cx.debug_bounds("tool_windows_button_errors"), None);
    let tab_width = |cx: &mut VisualTestContext| {
        open(&setup, DockPosition::Bottom, cx);
        let width = bounds(cx, "tool_window_tab_bottom_3").size.width;
        open(&setup, DockPosition::Bottom, cx);
        width
    };
    let without_count = tab_width(cx);

    setup.panels[5].update(cx, |panel, cx| {
        panel.count = 2;
        cx.notify();
    });
    cx.run_until_parked();

    bounds(cx, "tool_windows_button_errors");
    assert!(
        tab_width(cx) > without_count,
        "Problems 2 is wider than Problems"
    );
}

#[gpui::test]
async fn a_right_click_on_a_tab_shows_where_its_window_can_go(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);

    right_click(cx, "tool_window_tab_left_0");

    for entry in [
        "MENU_ITEM-Dock Left",
        "MENU_ITEM-Dock Right",
        "MENU_ITEM-Dock Bottom",
    ] {
        bounds(cx, entry);
    }
    assert_eq!(
        cx.debug_bounds("MENU_ITEM-Hide"),
        None,
        "that is the row's menu"
    );
}

#[gpui::test]
async fn the_menu_of_a_tool_window_tab_is_not_covered_by_its_tooltip(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    let tab = bounds(cx, "tool_window_tab_left_0").center();
    cx.simulate_mouse_move(tab, None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    bounds(cx, "SURFACE-Tooltip");

    right_click(cx, "tool_window_tab_left_0");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("SURFACE-Tooltip"), None);
}

#[gpui::test]
async fn a_zoomed_tool_window_keeps_its_row_and_zoom_out_brings_the_layout_back(
    cx: &mut TestAppContext,
) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    cx.dispatch_action(ToggleNumberedPanel(4));
    cx.run_until_parked();
    let before = bounds(cx, "tool_window_bottom");

    cx.dispatch_action(crate::ToggleZoom);
    cx.run_until_parked();

    let island = bounds(cx, "zoomed_island");
    let tab = bounds(cx, "tool_window_tab_bottom_0");
    assert!(island.contains(&tab.center()), "{tab:?} {island:?}");
    assert!(tab.top() < island.top() + px(48.), "{tab:?} {island:?}");

    click(cx, "tool_window_zoom_out_bottom");

    assert_eq!(cx.debug_bounds("zoomed_island"), None);
    assert_eq!(bounds(cx, "tool_window_bottom"), before);
    bounds(cx, "tool_window_tab_left_0");
}

#[gpui::test]
async fn a_narrow_row_keeps_its_content_and_puts_nothing_under_the_more_button(
    cx: &mut TestAppContext,
) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    let header_content = cx.new(|_| HeaderContent);
    setup.panels[5].update(cx, |panel, cx| {
        panel.header_content = Some(header_content);
        cx.notify();
    });
    cx.dispatch_action(ToggleNumberedPanel(6));
    cx.run_until_parked();

    for width in [560., 1512.] {
        cx.simulate_resize(size(px(width), px(800.)));
        cx.run_until_parked();

        let words = bounds(cx, "tool_window_words_bottom");
        let content = bounds(cx, "tool_window_header_content_bottom");
        assert!(content.size.width >= px(120.), "{width}: {content:?}");
        assert!(content.right() <= px(width), "{width}: {content:?}");
        let open_word = bounds(cx, "tool_window_tab_bottom_3");
        assert!(
            // The focus outline of a word stands a little around it.
            words.left() <= open_word.left() && open_word.right() <= words.right() + px(4.),
            "{width}: the open window is named: {open_word:?} {words:?}"
        );
        if let Some(more) = cx.debug_bounds("tool_window_more_bottom") {
            assert!(words.right() <= more.left(), "{width}: {words:?} {more:?}");
            assert!(
                more.right() <= content.left(),
                "{width}: {more:?} {content:?}"
            );
        } else {
            assert!(width > 1000., "a narrow row offers the rest behind `⋯`");
        }
    }
}

#[gpui::test]
async fn the_more_button_takes_room_only_while_the_words_do_not_fit(cx: &mut TestAppContext) {
    let panels = [
        (DockPosition::Left, "Project Panel"),
        (DockPosition::Left, "Changes"),
    ];
    let (setup, cx) = setup(&panels, cx).await;
    open(&setup, DockPosition::Left, cx);
    cx.simulate_resize(size(px(1512.), px(800.)));

    for count in [2, 12] {
        setup.panels[1].update(cx, |panel, cx| {
            panel.count = count;
            cx.notify();
        });
        for width in [200., 260., 320., 560., 260.] {
            setup.workspace.update_in(cx, |workspace, window, cx| {
                workspace.resize_left_dock(px(width), window, cx);
            });
            cx.run_until_parked();
            let case = format!("width {width}, count {count}");

            let header = bounds(cx, "tool_window_header_left");
            let words = bounds(cx, "tool_window_words_left");
            let last_word = bounds(cx, "tool_window_tab_left_1");
            let more = cx.debug_bounds("tool_window_more_left");
            assert_eq!(more.is_some(), width < 260., "{case}: {words:?}");
            match more {
                Some(more) => assert!(words.right() <= more.left(), "{case}: {more:?}"),
                None => assert!(
                    last_word.right() <= words.right() + px(4.),
                    "{case}: the count is whole: {last_word:?} {words:?}"
                ),
            }

            cx.simulate_mouse_move(header.center(), None, Modifiers::none());
            cx.run_until_parked();
            assert_eq!(bounds(cx, "tool_window_words_left"), words, "{case}");
            assert_eq!(bounds(cx, "tool_window_tab_left_1"), last_word, "{case}");
            assert_eq!(cx.debug_bounds("tool_window_more_left"), more, "{case}");
        }
    }
}

#[gpui::test]
async fn the_row_menu_has_what_the_header_buttons_did(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Bottom, cx);
    assert_eq!(
        cx.debug_bounds("tool_window_header_action_run_bottom"),
        None,
        "the row of the bottom side has no buttons"
    );
    let header = bounds(cx, "tool_window_header_bottom");
    assert_eq!(header.size.height, px(40.));
    let ran = Rc::new(Cell::new(0));
    cx.update(|_, cx| {
        let ran = ran.clone();
        cx.on_action(move |_: &RunHeaderAction, _| ran.set(ran.get() + 1));
    });
    let empty = point(header.right() - px(20.), header.center().y);
    let open_row_menu = |cx: &mut VisualTestContext| {
        cx.simulate_event(MouseDownEvent {
            position: empty,
            button: MouseButton::Right,
            click_count: 1,
            ..Default::default()
        });
        cx.run_until_parked();
    };

    open_row_menu(cx);
    click(cx, "MENU_ITEM-Run Header Action");
    assert_eq!(ran.get(), 1);

    open_row_menu(cx);
    click(cx, "MENU_ITEM-Hide");
    assert_eq!(shown_panel(&setup, DockPosition::Bottom, cx), None);
}

#[gpui::test]
async fn a_hidden_tool_window_is_behind_the_more_button(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Bottom, cx);
    assert_eq!(cx.debug_bounds("tool_window_more_bottom"), None);

    setup.panels[1].update(cx, |panel, cx| {
        panel.button = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("tool_window_tab_bottom_0"), None);

    click(cx, "tool_window_more_bottom");
    click(cx, "MENU_ITEM-Git");

    assert_eq!(shown_panel(&setup, DockPosition::Bottom, cx), Some(2));
    bounds(cx, "tool_window_tab_bottom_0");
}

#[gpui::test]
async fn the_more_button_shows_while_the_tabs_do_not_fit(cx: &mut TestAppContext) {
    let (setup, cx) = setup(
        &[
            (DockPosition::Left, "Project Panel"),
            (DockPosition::Left, "A Tool Window With A Long Name"),
            (DockPosition::Left, "Another Tool Window With A Long Name"),
        ],
        cx,
    )
    .await;
    open(&setup, DockPosition::Left, cx);

    bounds(cx, "tool_window_more_left");
}

#[gpui::test]
async fn the_options_button_opens_the_menu_of_the_shown_window(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    let content = bounds(cx, "tool_window_content_left").center();
    cx.simulate_mouse_move(content, None, Modifiers::none());

    click(cx, "tool_window_options_left");
    bounds(cx, "MENU_ITEM-Run Header Action");
    bounds(cx, "MENU_ITEM-Dock Right");
    click(cx, "MENU_ITEM-Hide");

    assert_eq!(shown_panel(&setup, DockPosition::Left, cx), None);
    open(&setup, DockPosition::Bottom, cx);
    assert_eq!(
        cx.debug_bounds("tool_window_options_bottom"),
        None,
        "the row of the bottom side has no buttons"
    );
}

#[gpui::test]
async fn the_search_field_opens_search_everywhere(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);
    let opened = Rc::new(Cell::new(0));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.on_action(move |_: &zed_actions::search_everywhere::Toggle, _| {
            opened.set(opened.get() + 1)
        });
    });

    click(cx, "sidebar_search_field");

    assert_eq!(opened.get(), 1);
}

#[gpui::test]
async fn opening_switching_and_closing_a_side_is_done_in_one_frame(cx: &mut TestAppContext) {
    let (setup, cx) = setup(&DESIGN_PANELS, cx).await;
    open(&setup, DockPosition::Left, cx);

    let steps = [
        "tool_windows_button",
        "tool_window_tab_bottom_2",
        "tool_window_tab_left_1",
        "tool_windows_button",
    ];
    for selector in steps {
        click(cx, selector);
        // Away from anything that could light up under the mouse.
        cx.simulate_mouse_move(point(px(900.), px(200.)), None, Modifiers::none());
        cx.run_until_parked();
        let first = cx.update(|window, _| window.painted_quads());
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        let later = cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.painted_quads()
        });
        assert_eq!(
            first.iter().map(|quad| quad.bounds).collect::<Vec<_>>(),
            later.iter().map(|quad| quad.bounds).collect::<Vec<_>>(),
            "{selector} changes nothing after its first frame"
        );
    }

    for position in [DockPosition::Left, DockPosition::Left] {
        open(&setup, position, cx);
        let first = cx.update(|window, _| window.painted_quads().len());
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(first, cx.update(|window, _| window.painted_quads().len()));
    }
}
