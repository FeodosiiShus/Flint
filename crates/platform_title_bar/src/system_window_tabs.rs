use settings::{Settings, SettingsStore};

use gpui::{
    AnyWindowHandle, Context, DismissEvent, InteractiveElement, MouseButton, ParentElement,
    ScrollHandle, Styled, Subscription, SystemWindowTab, SystemWindowTabController, Window,
    WindowId, actions, canvas, div,
};

use ui::{
    CloseButton, CloseButtonSize, ContextMenu, GLASS_RADIUS_MEDIUM, IconButton, IconName, Label,
    PILL_TAB_GAP, PILL_TAB_HEIGHT, PillTab, StyledSurface as _, TAB_ROW_HEIGHT, TabCloseSlot,
    h_flex, pill_tab_label_color, prelude::*, right_click_menu, tab_row_button,
};
use workspace::{
    CloseWindow, ItemSettings, Workspace, WorkspaceSettings,
    item::{ClosePosition, ShowCloseButton},
};

actions!(
    window,
    [
        ShowNextWindowTab,
        ShowPreviousWindowTab,
        MergeAllWindows,
        MoveTabToNewWindow
    ]
);

const WINDOW_TABS_EDGE_PADDING: Pixels = px(6.);
const WINDOW_TAB_MIN_WIDTH: Pixels = px(160.);
const WINDOW_TAB_PADDING: Pixels = px(28.);
const WINDOW_TAB_CLOSE_SLOT_SIDE: Pixels = px(10.);
const WINDOW_TAB_CLOSE_NUDGE: Pixels = px(-1.);
const WINDOW_TAB_GROUP: &str = "tab";

#[derive(Clone)]
pub struct DraggedWindowTab {
    pub id: WindowId,
    pub ix: usize,
    pub handle: AnyWindowHandle,
    pub title: String,
    pub width: Pixels,
    pub is_active: bool,
}

pub struct SystemWindowTabs {
    tab_bar_scroll_handle: ScrollHandle,
    measured_tab_width: Pixels,
    last_dragged_tab: Option<DraggedWindowTab>,
    menu_tab: Option<(WindowId, Subscription)>,
}

impl SystemWindowTabs {
    pub fn new() -> Self {
        Self {
            tab_bar_scroll_handle: ScrollHandle::new(),
            measured_tab_width: px(0.),
            last_dragged_tab: None,
            menu_tab: None,
        }
    }

    pub fn init(cx: &mut App) {
        let mut was_use_system_window_tabs =
            WorkspaceSettings::get_global(cx).use_system_window_tabs;

        cx.observe_global::<SettingsStore>(move |cx| {
            let use_system_window_tabs = WorkspaceSettings::get_global(cx).use_system_window_tabs;
            if use_system_window_tabs == was_use_system_window_tabs {
                return;
            }
            was_use_system_window_tabs = use_system_window_tabs;

            let tabbing_identifier = if use_system_window_tabs {
                Some(String::from("zed"))
            } else {
                None
            };

            if use_system_window_tabs {
                SystemWindowTabController::init(cx);
            }

            cx.windows().iter().for_each(|handle| {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "The error has to be handled"
                )]
                let _ = handle.update(cx, |_, window, cx| {
                    window.set_tabbing_identifier(tabbing_identifier.clone());
                    if use_system_window_tabs {
                        let tabs = if let Some(tabs) = window.tabbed_windows() {
                            tabs
                        } else {
                            vec![SystemWindowTab::new(
                                SharedString::from(window.window_title()),
                                window.window_handle(),
                            )]
                        };

                        SystemWindowTabController::add_tab(cx, handle.window_id(), tabs);
                    }
                });
            });
        })
        .detach();

        cx.observe_new(|workspace: &mut Workspace, _, _| {
            workspace.register_action_renderer(|div, _, window, cx| {
                let window_id = window.window_handle().window_id();
                let controller = cx.global::<SystemWindowTabController>();

                let tab_groups = controller.tab_groups();
                let tabs = controller.tabs(window_id);
                let Some(tabs) = tabs else {
                    return div;
                };

                div.when(tabs.len() > 1, |div| {
                    div.on_action(move |_: &ShowNextWindowTab, window, cx| {
                        SystemWindowTabController::select_next_tab(
                            cx,
                            window.window_handle().window_id(),
                        );
                    })
                    .on_action(move |_: &ShowPreviousWindowTab, window, cx| {
                        SystemWindowTabController::select_previous_tab(
                            cx,
                            window.window_handle().window_id(),
                        );
                    })
                    .on_action(move |_: &MoveTabToNewWindow, window, cx| {
                        SystemWindowTabController::move_tab_to_new_window(
                            cx,
                            window.window_handle().window_id(),
                        );
                        window.move_tab_to_new_window();
                    })
                })
                .when(tab_groups.len() > 1, |div| {
                    div.on_action(move |_: &MergeAllWindows, window, cx| {
                        SystemWindowTabController::merge_all_windows(
                            cx,
                            window.window_handle().window_id(),
                        );
                        window.merge_all_windows();
                    })
                })
            });
        })
        .detach();
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render_tab(
        &self,
        ix: usize,
        item: SystemWindowTab,
        tabs: Vec<SystemWindowTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity();
        let menu_entity = entity.clone();
        let settings = ItemSettings::get_global(cx);
        let close_position = &settings.close_position;
        let show_close_button = &settings.show_close_button;

        let width = self.measured_tab_width.max(WINDOW_TAB_MIN_WIDTH);
        let is_active = window.window_handle().window_id() == item.id;
        let shows_close =
            is_active || matches!(self.menu_tab.as_ref(), Some((tab, _)) if *tab == item.id);
        let handle = item.handle;
        let window_id = item.id;
        let title = item.title.clone();

        let label = window_tab_label(("window_tab_label", ix), title, is_active, cx);

        let close_button = CloseButton::new(("window_tab_close", ix), CloseButtonSize::Inline);
        let close_button = match show_close_button {
            ShowCloseButton::Hidden => None,
            ShowCloseButton::Always => Some(close_button),
            ShowCloseButton::Hover if shows_close => Some(close_button),
            ShowCloseButton::Hover => Some(close_button.visible_on_hover(WINDOW_TAB_GROUP)),
        }
        .map(|close_button| {
            close_button.on_click(move |_, window, cx| {
                if window_id == window.window_handle().window_id() {
                    window.dispatch_action(Box::new(CloseWindow), cx);
                } else {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "The error has to be handled"
                    )]
                    let _ = handle.update(cx, |_, window, cx| {
                        window.dispatch_action(Box::new(CloseWindow), cx);
                    });
                }
            })
        });
        let close_slot = close_button.map(|close_button| {
            let nudged = match close_position {
                ClosePosition::Left => div().relative().left(WINDOW_TAB_CLOSE_NUDGE),
                ClosePosition::Right => div().relative().right(WINDOW_TAB_CLOSE_NUDGE),
            };
            TabCloseSlot::new(1.)
                .at_start(matches!(close_position, ClosePosition::Left))
                .content(Some(nudged.child(close_button)))
        });

        let pill = PillTab::new(("window_tab", ix))
            .shrinkable()
            .toggle_state(is_active)
            .when_some(close_slot, |pill, slot| pill.close_slot(slot))
            .on_drag(
                DraggedWindowTab {
                    id: item.id,
                    ix,
                    handle: item.handle,
                    title: item.title.to_string(),
                    width,
                    is_active,
                },
                move |tab, _, _, cx| {
                    entity.update(cx, |this, _cx| {
                        this.last_dragged_tab = Some(tab.clone());
                    });
                    cx.new(|_| tab.clone())
                },
            )
            .drag_over::<DraggedWindowTab>({
                let tab_ix = ix;
                move |style, dragged_tab: &DraggedWindowTab, _, cx| {
                    let mut styled_tab = style
                        .bg(cx.theme().colors().drop_target_background)
                        .border_color(cx.theme().colors().drop_target_border)
                        .border_0();

                    if tab_ix < dragged_tab.ix {
                        styled_tab = styled_tab.border_l(px(2.));
                    } else if tab_ix > dragged_tab.ix {
                        styled_tab = styled_tab.border_r(px(2.));
                    }

                    styled_tab
                }
            })
            .on_drop({
                let tab_ix = ix;
                cx.listener(move |this, dragged_tab: &DraggedWindowTab, _window, cx| {
                    this.last_dragged_tab = None;
                    Self::handle_tab_drop(dragged_tab, tab_ix, cx);
                })
            })
            .on_click(move |_, _, cx| {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "The error has to be handled"
                )]
                let _ = handle.update(cx, |_, window, _| {
                    window.activate_window();
                });
            })
            .on_mouse_up(MouseButton::Middle, move |_, window, cx| {
                if handle.window_id() == window.window_handle().window_id() {
                    window.dispatch_action(Box::new(CloseWindow), cx);
                } else {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "The error has to be handled"
                    )]
                    let _ = handle.update(cx, |_, window, cx| {
                        window.dispatch_action(Box::new(CloseWindow), cx);
                    });
                }
            });
        let pill = pill
            .child(label)
            .end_slot(div().flex_none().w(WINDOW_TAB_CLOSE_SLOT_SIDE));

        let menu = right_click_menu(ix)
            .trigger(move |_, _, _| h_flex().w_full().child(pill))
            .menu(move |window, cx| {
                let focus_handle = cx.focus_handle();
                let tabs = tabs.clone();
                let other_tabs = tabs.clone();
                let move_tabs = tabs.clone();
                let merge_tabs = tabs.clone();

                let menu = ContextMenu::build(window, cx, move |mut menu, _window_, _cx| {
                    menu = menu.fixed_width(px(216.).into());
                    menu = menu.entry("Close Tab", None, move |window, cx| {
                        Self::handle_right_click_action(
                            cx,
                            window,
                            &tabs,
                            |tab| tab.id == window_id,
                            |window, cx| {
                                window.dispatch_action(Box::new(CloseWindow), cx);
                            },
                        );
                    });

                    menu = menu.entry("Close Other Tabs", None, move |window, cx| {
                        Self::handle_right_click_action(
                            cx,
                            window,
                            &other_tabs,
                            |tab| tab.id != window_id,
                            |window, cx| {
                                window.dispatch_action(Box::new(CloseWindow), cx);
                            },
                        );
                    });

                    menu = menu.entry("Move Tab to New Window", None, move |window, cx| {
                        Self::handle_right_click_action(
                            cx,
                            window,
                            &move_tabs,
                            |tab| tab.id == window_id,
                            |window, cx| {
                                SystemWindowTabController::move_tab_to_new_window(
                                    cx,
                                    window.window_handle().window_id(),
                                );
                                window.move_tab_to_new_window();
                            },
                        );
                    });

                    menu = menu.entry("Show All Tabs", None, move |window, cx| {
                        Self::handle_right_click_action(
                            cx,
                            window,
                            &merge_tabs,
                            |tab| tab.id == window_id,
                            |window, _cx| {
                                window.toggle_window_tab_overview();
                            },
                        );
                    });

                    menu.context(focus_handle)
                });
                menu_entity.update(cx, |this, cx| {
                    let subscription = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
                        this.menu_tab = None;
                        cx.notify();
                    });
                    this.menu_tab = Some((window_id, subscription));
                    cx.notify();
                });
                menu
            });

        div()
            .id(("window_tab_slot", ix))
            .group(WINDOW_TAB_GROUP)
            .flex_1()
            .min_w(WINDOW_TAB_MIN_WIDTH)
            .child(menu)
    }

    fn handle_tab_drop(dragged_tab: &DraggedWindowTab, ix: usize, cx: &mut Context<Self>) {
        SystemWindowTabController::update_tab_position(cx, dragged_tab.id, ix);
    }

    fn handle_right_click_action<F, P>(
        cx: &mut App,
        window: &mut Window,
        tabs: &Vec<SystemWindowTab>,
        predicate: P,
        mut action: F,
    ) where
        P: Fn(&SystemWindowTab) -> bool,
        F: FnMut(&mut Window, &mut App),
    {
        for tab in tabs {
            if predicate(tab) {
                if tab.id == window.window_handle().window_id() {
                    action(window, cx);
                } else {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "The error has to be handled"
                    )]
                    let _ = tab.handle.update(cx, |_view, window, cx| {
                        action(window, cx);
                    });
                }
            }
        }
    }
}

fn window_tab_label(
    id: impl Into<ElementId>,
    title: SharedString,
    is_active: bool,
    cx: &App,
) -> impl IntoElement {
    let colors = cx.theme().colors();
    let rest = if is_active {
        ui::strong_text(cx)
    } else {
        colors.text_muted
    };
    let hover = if is_active {
        ui::strong_text(cx)
    } else {
        colors.text
    };
    div()
        .id(id)
        .min_w_0()
        .overflow_x_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_ui(cx)
        .font_weight(theme_settings::ThemeSettings::get_global(cx).ui_font.weight)
        .text_color(rest)
        .group_hover(WINDOW_TAB_GROUP, move |style| style.text_color(hover))
        .child(title)
}

impl Render for SystemWindowTabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let use_system_window_tabs = WorkspaceSettings::get_global(cx).use_system_window_tabs;
        let entity = cx.entity();

        let controller = cx.global::<SystemWindowTabController>();
        let visible = controller.is_visible();
        let current_window_tab = vec![SystemWindowTab::new(
            SharedString::from(window.window_title()),
            window.window_handle(),
        )];
        let tabs = controller
            .tabs(window.window_handle().window_id())
            .unwrap_or(&current_window_tab)
            .clone();

        let tab_items = tabs
            .iter()
            .enumerate()
            .map(|(ix, item)| self.render_tab(ix, item.clone(), tabs.clone(), window, cx))
            .collect::<Vec<_>>();

        let number_of_tabs = tab_items.len().max(1);
        if (!window.tab_bar_visible() && !visible)
            || (!use_system_window_tabs && number_of_tabs == 1)
        {
            return h_flex().into_any_element();
        }

        h_flex()
            .w_full()
            .h(TAB_ROW_HEIGHT)
            .px(WINDOW_TABS_EDGE_PADDING)
            .gap(PILL_TAB_GAP)
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    if let Some(tab) = this.last_dragged_tab.take() {
                        SystemWindowTabController::move_tab_to_new_window(cx, tab.id);
                        if tab.id == window.window_handle().window_id() {
                            window.move_tab_to_new_window();
                        } else {
                            #[expect(
                                clippy::let_underscore_must_use,
                                reason = "The error has to be handled"
                            )]
                            let _ = tab.handle.update(cx, |_, window, _cx| {
                                window.move_tab_to_new_window();
                            });
                        }
                    }
                }),
            )
            .child(
                h_flex()
                    .id("window tabs")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(PILL_TAB_GAP)
                    .overflow_x_scroll()
                    .track_scroll(&self.tab_bar_scroll_handle)
                    .children(tab_items)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, _, cx| {
                                let entity = entity.clone();
                                entity.update(cx, |this, cx| {
                                    let gaps =
                                        PILL_TAB_GAP * (number_of_tabs.saturating_sub(1) as f32);
                                    let width = (bounds.size.width - gaps) / number_of_tabs as f32;
                                    if width != this.measured_tab_width {
                                        this.measured_tab_width = width;
                                        cx.notify();
                                    }
                                });
                            },
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .child(tab_row_button(
                IconButton::new("plus", IconName::Plus).on_click(|_event, window, cx| {
                    window.dispatch_action(
                        Box::new(zed_actions::OpenRecent {
                            create_new_window: Some(true),
                        }),
                        cx,
                    );
                }),
                cx,
            ))
            .into_any_element()
    }
}

impl Render for DraggedWindowTab {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let label = Label::new(self.title.clone())
            .truncate()
            .color(pill_tab_label_color(self.is_active, cx));

        h_flex().p(px(12.)).child(
            h_flex()
                .h(PILL_TAB_HEIGHT)
                .w(self.width)
                .px(WINDOW_TAB_PADDING)
                .justify_center()
                .popup_surface(cx)
                .rounded(GLASS_RADIUS_MEDIUM)
                .font_ui(cx)
                .child(label),
        )
    }
}
