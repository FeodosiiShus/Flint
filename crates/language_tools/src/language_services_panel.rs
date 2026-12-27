use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use anyhow::Result;
use editor::{Editor, EditorEvent};
use fs::Fs;
use gpui::{
    Action, AsyncWindowContext, Entity, EventEmitter, FocusHandle, Focusable, Subscription, Task,
    WeakEntity,
};
use language::BinaryStatus;
use lsp::LanguageServerId;
use project::{
    LspStoreEvent,
    trusted_worktrees::{TrustedWorktrees, TrustedWorktreesEvent},
};
use settings::{IntoGpui, RegisterSetting, Settings};
use ui::{
    Banner, Indicator, ListItem, ListSubHeader, Severity, Spinner, Tooltip, danger_color,
    prelude::*, waiting_color,
};
use workspace::{
    HideButtonSetting, ItemHandle, ToggleWorktreeSecurity, Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

use crate::lsp_button::{
    ActiveEditor, LanguageServerState, LspMenuItem, ServerInfo, ServerMetadata, ToggleFocus,
};

const LANGUAGE_SERVICES_PANEL_KEY: &str = "LanguageServicesPanel";
const LANGUAGE_SERVICES_PANEL_ACTIVATION_PRIORITY: u32 = 6;
const ITEM_REFRESH_DEBOUNCE: Duration = Duration::from_millis(30);
const MEMORY_REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const BYTES_PER_MEGABYTE: f64 = 1024.0 * 1024.0;
const BYTES_PER_GIGABYTE: f64 = 1024.0 * 1024.0 * 1024.0;
const WIDE_DETAIL_MIN_WIDTH: Pixels = px(1000.);

#[derive(Debug, Clone, PartialEq, RegisterSetting)]
pub struct LanguageServicesPanelSettings {
    pub button: bool,
    pub dock: DockPosition,
    pub default_width: Pixels,
    pub default_height: Pixels,
}

impl Settings for LanguageServicesPanelSettings {
    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let language_services_panel = content.language_services_panel.clone().unwrap();
        Self {
            button: language_services_panel.button.unwrap(),
            dock: language_services_panel.dock.unwrap().into(),
            default_width: language_services_panel.default_width.unwrap().into_gpui(),
            default_height: language_services_panel.default_height.unwrap().into_gpui(),
        }
    }
}

pub(crate) fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _window, _cx| {
        workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
            workspace.toggle_panel_focus::<LanguageServicesPanel>(window, cx);
        });
    })
    .detach();
}

#[derive(Debug, Clone)]
pub(crate) enum PanelRow {
    Header(SharedString),
    ToggleAllServers { restart: bool },
    Server(ServerRow),
}

#[derive(Debug, Clone)]
pub(crate) struct ServerRow {
    pub(crate) info: ServerInfo,
    pub(crate) status_color: Color,
    pub(crate) status_label: &'static str,
    pub(crate) message: Option<SharedString>,
    pub(crate) version: Option<String>,
    pub(crate) binary_path: Option<SharedString>,
    pub(crate) process_id: Option<u32>,
}

impl ServerRow {
    fn new(info: ServerInfo, metadata: ServerMetadata) -> Self {
        let (status_color, status_label) = info.status_display();
        let message = info.display_message();
        let ServerMetadata {
            server_version,
            binary_display_path,
            process_id,
        } = metadata;
        Self {
            info,
            status_color,
            status_label,
            message,
            version: server_version.map(|version| format!("v{version}")),
            binary_path: binary_display_path,
            process_id,
        }
    }
}

fn format_memory(bytes: u64) -> String {
    let bytes = bytes as f64;
    if bytes >= BYTES_PER_GIGABYTE {
        format!("{:.1} GB", bytes / BYTES_PER_GIGABYTE)
    } else {
        format!("{:.1} MB", bytes / BYTES_PER_MEGABYTE)
    }
}

fn service_dot_color(color: Color, cx: &App) -> Color {
    match color {
        Color::Success => Color::Created,
        Color::Warning => waiting_color(cx),
        Color::Error => Color::Custom(danger_color(cx)),
        other => other,
    }
}

fn server_is_starting(row: &ServerRow) -> bool {
    row.info.binary_status.as_ref().is_some_and(|status| {
        matches!(
            status.status,
            BinaryStatus::CheckingForUpdate | BinaryStatus::Downloading | BinaryStatus::Starting
        )
    })
}

fn server_status_slot(row: &ServerRow, spinner_id: (&'static str, u32), cx: &App) -> AnyElement {
    if server_is_starting(row) {
        h_flex()
            .w(px(16.))
            .h(px(16.))
            .flex_none()
            .justify_center()
            .child(Spinner::new(spinner_id))
            .into_any_element()
    } else {
        h_flex()
            .w(px(16.))
            .h(px(16.))
            .flex_none()
            .justify_center()
            .child(Indicator::dot().color(service_dot_color(row.status_color, cx)))
            .into_any_element()
    }
}

pub struct LanguageServicesPanel {
    focus_handle: FocusHandle,
    fs: Arc<dyn Fs>,
    pub(crate) server_state: Entity<LanguageServerState>,
    refresh_task: Task<()>,
    memory_refresh_task: Option<Task<()>>,
    selected_server: Option<LanguageServerId>,
    room: Rc<Cell<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl LanguageServicesPanel {
    pub async fn load(
        workspace: WeakEntity<Workspace>,
        mut cx: AsyncWindowContext,
    ) -> Result<Entity<Self>> {
        workspace.update_in(&mut cx, |workspace, window, cx| {
            cx.new(|cx| Self::new(workspace, window, cx))
        })
    }

    pub(crate) fn new(workspace: &Workspace, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let server_state = cx.new(|cx| LanguageServerState::new(workspace, cx));
        let lsp_store = workspace.project().read(cx).lsp_store();

        let mut subscriptions =
            vec![
                cx.subscribe(&lsp_store, |this, _, event: &LspStoreEvent, cx| {
                    let updated = this
                        .server_state
                        .update(cx, |state, cx| state.apply_lsp_store_event(event, cx));
                    if updated {
                        this.refresh_items(cx);
                    }
                }),
            ];
        if let Some(workspace_entity) = workspace.weak_handle().upgrade() {
            subscriptions.push(cx.subscribe_in(
                &workspace_entity,
                window,
                |this, workspace, event: &workspace::Event, _, cx| {
                    if matches!(event, workspace::Event::ActiveItemChanged) {
                        let active_item = workspace.read(cx).active_item(cx);
                        this.set_active_item(active_item, cx);
                    }
                },
            ));
        }
        if let Some(trusted_worktrees) = TrustedWorktrees::try_get_global(cx) {
            subscriptions.push(
                cx.subscribe(&trusted_worktrees, |_, _, _: &TrustedWorktreesEvent, cx| {
                    cx.notify()
                }),
            );
        }

        let mut panel = Self {
            focus_handle: cx.focus_handle(),
            fs: workspace.app_state().fs.clone(),
            server_state,
            refresh_task: Task::ready(()),
            memory_refresh_task: None,
            selected_server: None,
            room: Rc::new(Cell::new(px(0.))),
            _subscriptions: subscriptions,
        };
        panel.set_active_item(workspace.active_item(cx), cx);
        panel.refresh_items(cx);
        panel
    }

    fn measure_room(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let room = self.room.clone();
        let view = cx.weak_entity();
        gpui::canvas(
            move |bounds, window, cx| {
                let has_changed = (room.get() - bounds.size.width).abs() >= px(1.);
                if has_changed {
                    room.set(bounds.size.width);
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    pub(crate) fn rows(&self, cx: &App) -> Vec<PanelRow> {
        let state = self.server_state.read(cx);
        state
            .items
            .iter()
            .filter_map(|item| match item {
                LspMenuItem::Header { header, .. } => header.clone().map(PanelRow::Header),
                LspMenuItem::ToggleServersButton { restart } => {
                    Some(PanelRow::ToggleAllServers { restart: *restart })
                }
                LspMenuItem::WithHealthCheck { .. } | LspMenuItem::WithBinaryStatus { .. } => {
                    item.server_info().map(|info| {
                        let metadata = state.metadata_for(info.id);
                        PanelRow::Server(ServerRow::new(info, metadata))
                    })
                }
            })
            .collect()
    }

    fn refresh_items(&mut self, cx: &mut Context<Self>) {
        self.refresh_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ITEM_REFRESH_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                this.server_state
                    .update(cx, |state, cx| state.regenerate_items(cx));
                cx.notify();
            })
            .ok();
        });
    }

    fn set_active_item(
        &mut self,
        active_item: Option<Box<dyn ItemHandle>>,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = active_item.and_then(|item| item.downcast::<Editor>()) else {
            if self.server_state.read(cx).active_editor.is_some() {
                self.server_state
                    .update(cx, |state, _| state.active_editor = None);
                self.refresh_items(cx);
            }
            return;
        };

        let is_already_tracked = self
            .server_state
            .read(cx)
            .active_editor
            .as_ref()
            .and_then(|active_editor| active_editor.editor.upgrade())
            .is_some_and(|active_editor| active_editor == editor);
        if is_already_tracked {
            return;
        }

        let editor_buffers = editor
            .read(cx)
            .buffer()
            .read(cx)
            .snapshot(cx)
            .excerpts()
            .map(|excerpt| excerpt.context.start.buffer_id)
            .collect();
        let editor_subscription =
            cx.subscribe(&editor, |this, _, event: &EditorEvent, cx| match event {
                EditorEvent::BufferRangesUpdated { buffer, .. } => {
                    let buffer_id = buffer.read(cx).remote_id();
                    let updated = this.server_state.update(cx, |state, _| {
                        state.active_editor.as_mut().is_some_and(|active_editor| {
                            active_editor.editor_buffers.insert(buffer_id)
                        })
                    });
                    if updated {
                        this.refresh_items(cx);
                    }
                }
                EditorEvent::BuffersRemoved { removed_buffer_ids } => {
                    let removed = this.server_state.update(cx, |state, _| {
                        let Some(active_editor) = state.active_editor.as_mut() else {
                            return false;
                        };
                        let buffers_before = active_editor.editor_buffers.len();
                        active_editor
                            .editor_buffers
                            .retain(|buffer_id| !removed_buffer_ids.contains(buffer_id));
                        active_editor.editor_buffers.len() != buffers_before
                    });
                    if removed {
                        this.refresh_items(cx);
                    }
                }
                _ => {}
            });
        self.server_state.update(cx, |state, _| {
            state.active_editor = Some(ActiveEditor {
                editor: editor.downgrade(),
                _editor_subscription: editor_subscription,
                editor_buffers,
            });
        });
        self.refresh_items(cx);
    }

    fn render_restricted_banner() -> impl IntoElement {
        v_flex()
            .id("language-services-restricted-banner")
            .w_full()
            .px(px(8.))
            .pt(px(4.))
            .pb(px(8.))
            .child(
                Banner::new()
                    .severity(Severity::Warning)
                    .child(Label::new(
                        "Language Servers can't run until you trust this project.",
                    ))
                    .action_slot(
                        Button::new("language-services-trust", "Trust…")
                            .style(ButtonStyle::Ghost)
                            .color(Color::Accent)
                            .on_click(|_, window, cx| {
                                window.dispatch_action(ToggleWorktreeSecurity.boxed_clone(), cx);
                            }),
                    ),
            )
    }

    fn render_toggle_all_button(restart: bool, cx: &mut Context<Self>) -> Button {
        let (id, label, icon) = if restart {
            (
                "language-services-restart-all",
                "Restart All Servers",
                IconName::RotateCw,
            )
        } else {
            (
                "language-services-stop-all",
                "Stop All Servers",
                IconName::Stop,
            )
        };
        Button::new(id, label)
            .style(ButtonStyle::Secondary)
            .start_icon(Icon::new(icon))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.server_state.update(cx, |state, cx| {
                    if restart {
                        state.restart_all_servers(cx);
                    } else {
                        state.stop_all_servers(cx);
                    }
                });
            }))
    }

    fn render_server_detail(&self, row: ServerRow, cx: &mut Context<Self>) -> AnyElement {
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
                .px(px(12.))
                .py(px(8.))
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
                    .child(
                        Label::new(server_name.0.clone()).color(Color::Custom(ui::strong_text(cx))),
                    )
                    .child(
                        Label::new(row.status_label)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    ),
            )
            .child(div().flex_none().h(px(8.)))
            .children(facts.into_iter().map(|(label, value)| {
                h_flex()
                    .flex_1()
                    .min_w_0()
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
                    .flex_1()
                    .min_h_0()
                    .w_full()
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

    fn render_server_row(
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

        let mut details = vec![row.status_label.to_string()];
        details.extend(row.version.clone());
        details.extend(memory_label);
        let details = details.join(" · ");

        let status_slot = server_status_slot(
            &row,
            (
                "language-server-starting",
                u32::try_from(server_id).unwrap_or(u32::MAX),
            ),
            cx,
        );

        let view_message_button = row.message.clone().map(|message| {
            let server_name = server_name.clone();
            IconButton::new(("language-server-view-message", server_id), IconName::Info)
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
            .tooltip(Tooltip::text("View Logs"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.server_state.update(cx, |state, cx| {
                    state.view_logs(server_selector.clone(), window, cx);
                });
            }))
        });

        let restart_button =
            IconButton::new(("language-server-restart", server_id), IconName::RotateCw)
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
        if let Some(tooltip) = tooltip_text {
            item = item.tooltip(Tooltip::text(tooltip));
        }
        item
    }
}

impl EventEmitter<PanelEvent> for LanguageServicesPanel {}

impl Focusable for LanguageServicesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for LanguageServicesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_restricted = self.server_state.read(cx).is_restricted(cx);
        let rows = self.rows(cx);
        let is_empty = rows.is_empty();
        let is_wide = self.room.get() >= WIDE_DETAIL_MIN_WIDTH;

        let selected_server = if is_wide && !is_empty {
            let selected = self
                .selected_server
                .filter(|selected| {
                    rows.iter().any(|row| {
                        matches!(row, PanelRow::Server(server) if server.info.id == *selected)
                    })
                })
                .or_else(|| {
                    rows.iter().find_map(|row| match row {
                        PanelRow::Server(server) => Some(server.info.id),
                        _ => None,
                    })
                });
            if self.selected_server != selected {
                self.selected_server = selected;
            }
            selected
        } else {
            self.selected_server
        };
        let selected_row = selected_server.and_then(|selected| {
            rows.iter().find_map(|row| match row {
                PanelRow::Server(server) if server.info.id == selected => Some(server.clone()),
                _ => None,
            })
        });

        let mut row_elements = Vec::with_capacity(rows.len());
        let mut toggle_all_buttons = Vec::new();
        for row in rows {
            match row {
                PanelRow::ToggleAllServers { restart } => {
                    toggle_all_buttons.push(Self::render_toggle_all_button(restart, cx));
                }
                PanelRow::Header(name) => {
                    row_elements.push(ListSubHeader::new(name).into_any_element());
                }
                PanelRow::Server(server_row) => {
                    let is_selected = selected_server == Some(server_row.info.id);
                    row_elements.push(
                        self.render_server_row(server_row, is_selected, cx)
                            .into_any_element(),
                    );
                }
            }
        }

        let toggle_row = (!toggle_all_buttons.is_empty()).then(|| {
            h_flex()
                .flex_none()
                .w_full()
                .h(px(32.))
                .px(px(16.))
                .gap(px(8.))
                .children(toggle_all_buttons)
        });
        let list = v_flex()
            .id("language-services-rows")
            .flex_1()
            .min_h_0()
            .px(px(8.))
            .overflow_y_scroll()
            .children(row_elements);
        let empty_state = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(16.))
            .py(px(16.))
            .items_center()
            .justify_center()
            .child(
                ui::EmptyState::new(IconName::Server, "No language servers").detail(
                    if is_restricted {
                        "Project is in Restricted Mode"
                    } else {
                        "They start when a file of their language is open."
                    },
                ),
            );

        let body = if is_wide && !is_empty {
            let detail = selected_row.map(|row| self.render_server_detail(row, cx));
            h_flex()
                .flex_1()
                .min_w_0()
                .items_stretch()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .when_some(toggle_row, |this, row| this.child(row))
                        .child(list),
                )
                .child(
                    h_flex()
                        .w(px(6.))
                        .h_full()
                        .flex_none()
                        .justify_center()
                        .child(
                            h_flex()
                                .w(px(1.))
                                .h_full()
                                .flex_none()
                                .bg(ui::separator_color(cx)),
                        ),
                )
                .when_some(detail, |this, detail| this.child(detail))
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .when_some(toggle_row, |this, row| this.child(row))
                .when(is_empty, |this| this.child(empty_state))
                .when(!is_empty, |this| this.child(list))
                .into_any_element()
        };

        v_flex()
            .key_context("LanguageServicesPanel")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .child(self.measure_room(cx))
            .when(is_restricted, |this| {
                this.child(Self::render_restricted_banner())
            })
            .child(body)
    }
}

impl Panel for LanguageServicesPanel {
    fn persistent_name() -> &'static str {
        LANGUAGE_SERVICES_PANEL_KEY
    }

    fn panel_key() -> &'static str {
        LANGUAGE_SERVICES_PANEL_KEY
    }

    fn position(&self, _: &Window, cx: &App) -> DockPosition {
        LanguageServicesPanelSettings::get_global(cx).dock
    }

    fn position_is_valid(&self, _: DockPosition) -> bool {
        true
    }

    fn set_position(&mut self, position: DockPosition, _: &mut Window, cx: &mut Context<Self>) {
        settings::update_settings_file(self.fs.clone(), cx, move |settings, _| {
            settings
                .language_services_panel
                .get_or_insert_default()
                .dock = Some(position.into())
        });
    }

    fn default_size(&self, window: &Window, cx: &App) -> Pixels {
        let settings = LanguageServicesPanelSettings::get_global(cx);
        match self.position(window, cx) {
            DockPosition::Left | DockPosition::Right => settings.default_width,
            DockPosition::Bottom => settings.default_height,
        }
    }

    fn icon(&self, _: &Window, cx: &App) -> Option<IconName> {
        LanguageServicesPanelSettings::get_global(cx)
            .button
            .then_some(IconName::BoltOutlined)
    }

    fn icon_tooltip(&self, _: &Window, _: &App) -> Option<&'static str> {
        Some("Language Services Panel")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn icon_label(&self, _: &Window, cx: &App) -> Option<String> {
        let servers_needing_attention = self.server_state.read(cx).servers_needing_attention();
        (servers_needing_attention > 0).then(|| servers_needing_attention.to_string())
    }

    fn activation_priority(&self) -> u32 {
        LANGUAGE_SERVICES_PANEL_ACTIVATION_PRIORITY
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.memory_refresh_task = active.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(MEMORY_REFRESH_INTERVAL)
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
        if active {
            self.refresh_items(cx);
        }
    }

    fn hide_button_setting(&self, _: &App) -> Option<HideButtonSetting> {
        Some(HideButtonSetting::new(|settings| {
            settings
                .language_services_panel
                .get_or_insert_default()
                .button = Some(false);
        }))
    }
}
