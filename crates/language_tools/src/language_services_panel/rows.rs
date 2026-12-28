use gpui::{DragMoveEvent, Stateful};
use lsp::{LanguageServerName, LanguageServerSelector};
use ui::{ContextMenu, ListItem, ResizeHandle, Tooltip, right_click_menu};

use super::*;

fn server_row_details(row: &ServerRow, memory_label: Option<String>) -> String {
    if row.status_label == "Error"
        && let Some(line) = row
            .message
            .as_ref()
            .and_then(|message| message.lines().next())
    {
        format!("{} · {}", row.status_label, line)
    } else {
        let mut details = vec![row.status_label.to_string()];
        details.extend(row.version.clone());
        details.extend(memory_label);
        details.join(" · ")
    }
}

impl LanguageServicesPanel {
    pub(super) fn resize_columns(
        &mut self,
        event: &DragMoveEvent<DraggedServicesSplit>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let width = event.bounds.size.width;
        if width <= px(0.) {
            return;
        }
        let max_left = (width - ResizeHandle::GRAB_WIDTH - MIN_COLUMN_WIDTH).max(MIN_COLUMN_WIDTH);
        let left = (event.event.position.x - event.bounds.left()).clamp(MIN_COLUMN_WIDTH, max_left);
        let ratio = (left / width).clamp(0., 1.);
        if (self.list_ratio - ratio).abs() > f32::EPSILON {
            self.list_ratio = ratio;
            cx.notify();
        }
    }

    pub(super) fn render_wide_body(
        &self,
        toggle_row: Option<Div>,
        list: Stateful<Div>,
        detail: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let list_ratio = self.list_ratio;
        let split_dragging = self.split_dragging;
        let view = cx.weak_entity();
        h_flex()
            .id("language-services-detail-body")
            .flex_1()
            .min_w_0()
            .items_stretch()
            .on_drag_move::<DraggedServicesSplit>(cx.listener(Self::resize_columns))
            .on_drop::<DraggedServicesSplit>(cx.listener(
                |this, _: &DraggedServicesSplit, _, cx| {
                    if this.split_dragging {
                        this.split_dragging = false;
                        cx.notify();
                    }
                },
            ))
            .child(
                v_flex()
                    .flex_basis(DefiniteLength::Fraction(list_ratio))
                    .flex_shrink_1()
                    .min_w(MIN_COLUMN_WIDTH)
                    .h_full()
                    .when_some(toggle_row, |this, row| this.child(row))
                    .child(list),
            )
            .child(
                div()
                    .relative()
                    .w(ResizeHandle::GRAB_WIDTH)
                    .h_full()
                    .flex_none()
                    .child(
                        ResizeHandle::between_columns("language-services-split")
                            .line()
                            .full_length()
                            .dragging(split_dragging)
                            .on_drag(DraggedServicesSplit, move |_, _, _, cx| {
                                cx.stop_propagation();
                                view.update(cx, |this, cx| {
                                    this.split_dragging = true;
                                    cx.notify();
                                })
                                .ok();
                                cx.new(|_| gpui::Empty)
                            }),
                    ),
            )
            .when_some(detail, |this, detail| this.child(detail))
            .into_any_element()
    }

    pub(super) fn render_server_detail(
        &self,
        row: ServerRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.server_state.read(cx);
        let server_selector = row.info.server_selector();
        let has_logs = state.has_logs(&server_selector, cx);
        let memory_label = row
            .process_id
            .map(|process_id| format_memory(state.memory_usage(process_id)));

        let server_id = row.info.id.0;
        let server_name = row.info.name.clone();
        let can_stop = row.info.can_stop();

        let mut facts = Vec::new();
        if let Some(version) = row.version.clone() {
            facts.push(("Version", version));
        }
        if let Some(memory) = memory_label {
            facts.push(("Memory", memory));
        }
        if let Some(process_id) = row.process_id {
            facts.push(("Process ID", process_id.to_string()));
        }
        if let Some(path) = row.binary_path.clone() {
            facts.push(("Program", path.to_string()));
        }

        let restart_button =
            Button::new(("language-services-detail-restart", server_id), "Restart")
                .style(ButtonStyle::Secondary)
                .start_icon(Icon::new(IconName::RotateCw))
                .on_click(cx.listener({
                    let server_name = server_name.clone();
                    move |this, _, _, cx| {
                        this.server_state
                            .update(cx, |state, cx| state.restart_server(&server_name, cx));
                    }
                }));

        let stop_button = can_stop.then(|| {
            let server_selector = server_selector.clone();
            Button::new(("language-services-detail-stop", server_id), "Stop")
                .style(ButtonStyle::Secondary)
                .start_icon(Icon::new(IconName::Stop))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.server_state.update(cx, |state, cx| {
                        state.stop_server(server_selector.clone(), cx);
                    });
                }))
        });

        let view_logs_button = has_logs.then(|| {
            let server_selector = server_selector.clone();
            Button::new(("language-services-detail-logs", server_id), "View Logs")
                .style(ButtonStyle::Secondary)
                .start_icon(Icon::new(IconName::FileTextOutlined))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.server_state.update(cx, |state, cx| {
                        state.view_logs(server_selector.clone(), window, cx);
                    });
                }))
        });

        let message_card = row.message.clone().map(|message| {
            ui::flat_card(ui::GLASS_RADIUS_MEDIUM, cx)
                .w_full()
                .flex_none()
                .px(px(11.))
                .py(px(7.))
                .child(
                    Label::new(message)
                        .buffer_font(cx)
                        .color(Color::Custom(cx.theme().colors().editor_foreground)),
                )
        });

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(16.))
            .pt(px(4.))
            .pb(px(16.))
            .child(
                h_flex()
                    .h(px(24.))
                    .flex_none()
                    .gap(px(8.))
                    .child(server_status_slot(
                        &row,
                        (
                            "language-services-detail-starting",
                            u32::try_from(server_id).unwrap_or(u32::MAX),
                        ),
                        cx,
                    ))
                    .child(Label::new(server_name.0).color(Color::Custom(ui::strong_text(cx))))
                    .child(
                        Label::new(row.status_label)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    ),
            )
            .child(div().flex_none().h(px(8.)))
            .children(facts.into_iter().map(|(label, value)| {
                h_flex()
                    .flex_none()
                    .w_full()
                    .h(px(24.))
                    .gap(px(8.))
                    .child(
                        h_flex()
                            .w(px(88.))
                            .flex_none()
                            .child(Label::new(label).color(Color::Placeholder)),
                    )
                    .child(Label::new(value).truncate())
            }))
            .child(
                v_flex()
                    .id("language-services-detail-message")
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .when_some(message_card, |this, card| this.pt(px(8.)).child(card)),
            )
            .child(div().flex_none().h(px(12.)))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(restart_button)
                    .children(stop_button)
                    .children(view_logs_button),
            )
            .into_any_element()
    }

    pub(super) fn render_server_row(
        &self,
        row: ServerRow,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = self.server_state.read(cx);
        let server_selector = row.info.server_selector();
        let has_logs = state.has_logs(&server_selector, cx);
        let memory_label = row
            .process_id
            .map(|process_id| format_memory(state.memory_usage(process_id)));

        let selected_server_id = row.info.id;
        let server_id = selected_server_id.0;
        let server_name = row.info.name.clone();
        let can_stop = row.info.can_stop();
        let tooltip_text = match (&row.binary_path, &row.message) {
            (Some(path), Some(message)) => Some(SharedString::from(format!("{path}\n{message}"))),
            (Some(path), None) => Some(path.clone()),
            (None, Some(message)) => Some(message.clone()),
            (None, None) => None,
        };

        let details = server_row_details(&row, memory_label);

        let status_slot = server_status_slot(
            &row,
            (
                "language-server-starting",
                u32::try_from(server_id).unwrap_or(u32::MAX),
            ),
            cx,
        );

        let menu_message = row.message.clone();
        let menu_server_name = server_name.clone();
        let menu_selector = server_selector.clone();

        let view_message_button = row.message.map(|message| {
            let server_name = server_name.clone();
            IconButton::new(("language-server-view-message", server_id), IconName::Info)
                .aria_label("View Message")
                .tooltip(Tooltip::text("View Message"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.server_state.update(cx, |state, cx| {
                        state.view_message(server_name.clone(), message.clone(), window, cx);
                    });
                }))
        });

        let view_logs_button = has_logs.then(|| {
            let server_selector = server_selector.clone();
            IconButton::new(
                ("language-server-view-logs", server_id),
                IconName::FileTextOutlined,
            )
            .aria_label("View Logs")
            .tooltip(Tooltip::text("View Logs"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.server_state.update(cx, |state, cx| {
                    state.view_logs(server_selector.clone(), window, cx);
                });
            }))
        });

        let restart_button =
            IconButton::new(("language-server-restart", server_id), IconName::RotateCw)
                .aria_label("Restart Server")
                .tooltip(Tooltip::text("Restart Server"))
                .on_click(cx.listener({
                    let server_name = server_name.clone();
                    move |this, _, _, cx| {
                        this.server_state
                            .update(cx, |state, cx| state.restart_server(&server_name, cx));
                    }
                }));

        let stop_button = can_stop.then(|| {
            let server_selector = server_selector.clone();
            IconButton::new(("language-server-stop", server_id), IconName::Stop)
                .aria_label("Stop Server")
                .tooltip(Tooltip::text("Stop Server"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.server_state.update(cx, |state, cx| {
                        state.stop_server(server_selector.clone(), cx);
                    });
                }))
        });

        let mut item = ListItem::new(("language-server-row", server_id))
            .rounded()
            .height(px(44.))
            .horizontal_padding(px(8.), px(8.))
            .toggle_state(is_selected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected_server = Some(selected_server_id);
                cx.notify();
            }));
        if !is_selected {
            item = item.show_end_slot_on_hover();
        }
        item = item
            .start_slot(status_slot)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(server_name.0).truncate())
                    .child(
                        Label::new(details)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate(),
                    ),
            )
            .end_slot(
                h_flex()
                    .flex_none()
                    .gap(px(2.))
                    .children(view_message_button)
                    .children(view_logs_button)
                    .child(restart_button)
                    .children(stop_button),
            );
        let panel = cx.entity();
        right_click_menu(("language-server-row-menu", server_id))
            .trigger(move |is_menu_open, _, _| match tooltip_text {
                // The tooltip would lie on the menu of the row.
                Some(tooltip) if !is_menu_open => item.tooltip(Tooltip::text(tooltip)),
                _ => item,
            })
            .menu(Self::server_row_menu(
                panel,
                menu_message,
                menu_server_name,
                menu_selector,
                has_logs,
                can_stop,
            ))
    }

    fn server_row_menu(
        panel: Entity<Self>,
        message: Option<SharedString>,
        server_name: LanguageServerName,
        server_selector: LanguageServerSelector,
        has_logs: bool,
        can_stop: bool,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let has_view_entries = message.is_some() || has_logs;
        move |window, cx| {
            let panel = panel.clone();
            let message = message.clone();
            let server_name = server_name.clone();
            let server_selector = server_selector.clone();
            ContextMenu::build(window, cx, move |mut menu, window, _| {
                if let Some(message) = message {
                    let panel = panel.clone();
                    let server_name = server_name.clone();
                    menu = menu.entry(
                        "View Message",
                        None,
                        window.handler_for(&panel, move |this, window, cx| {
                            this.server_state.update(cx, |state, cx| {
                                state.view_message(
                                    server_name.clone(),
                                    message.clone(),
                                    window,
                                    cx,
                                );
                            });
                        }),
                    );
                }
                if has_logs {
                    let panel = panel.clone();
                    let selector = server_selector.clone();
                    menu = menu.entry(
                        "View Logs",
                        None,
                        window.handler_for(&panel, move |this, window, cx| {
                            this.server_state.update(cx, |state, cx| {
                                state.view_logs(selector.clone(), window, cx);
                            });
                        }),
                    );
                }
                if has_view_entries {
                    menu = menu.separator();
                }
                let restart_panel = panel.clone();
                menu = menu.entry(
                    "Restart Server",
                    None,
                    window.handler_for(&restart_panel, move |this, _, cx| {
                        this.server_state.update(cx, |state, cx| {
                            state.restart_server(&server_name, cx);
                        });
                    }),
                );
                if can_stop {
                    menu = menu.entry(
                        "Stop Server",
                        None,
                        window.handler_for(&panel, move |this, _, cx| {
                            this.server_state.update(cx, |state, cx| {
                                state.stop_server(server_selector.clone(), cx);
                            });
                        }),
                    );
                }
                menu
            })
        }
    }
}
