use crate::{BufferDiagnosticsEditor, ProjectDiagnosticsEditor, ToggleDiagnosticsRefresh};
use gpui::{Context, EventEmitter, ParentElement, Render, WeakEntity, Window};
use language::DiagnosticEntry;
use text::{Anchor, BufferId};
use ui::{Tooltip, danger_color, prelude::*, tab_row_button, waiting_color};
use workspace::{ToolbarItemEvent, ToolbarItemLocation, ToolbarItemView, item::ItemHandle};
use zed_actions::buffer_search;

pub struct ToolbarControls {
    editor: Option<Box<dyn DiagnosticsToolbarEditor>>,
}

pub(crate) trait DiagnosticsToolbarEditor: Send + Sync {
    /// Informs the toolbar whether warnings are included in the diagnostics.
    fn include_warnings(&self, cx: &App) -> bool;
    /// Toggles whether warning diagnostics should be displayed by the
    /// diagnostics editor.
    fn toggle_warnings(&self, window: &mut Window, cx: &mut App);
    /// Indicates whether the diagnostics editor is currently updating the
    /// diagnostics.
    fn is_updating(&self, cx: &App) -> bool;
    /// Requests that the diagnostics editor stop updating the diagnostics.
    fn stop_updating(&self, cx: &mut App);
    /// Requests that the diagnostics editor updates the displayed diagnostics
    /// with the latest information.
    fn refresh_diagnostics(&self, window: &mut Window, cx: &mut App);
    /// Returns a list of diagnostics for the provided buffer id.
    fn get_diagnostics_for_buffer(
        &self,
        buffer_id: BufferId,
        cx: &App,
    ) -> Vec<DiagnosticEntry<Anchor>>;
}

pub(crate) fn render_controls<T: 'static>(
    include_warnings: bool,
    is_updating: bool,
    cx: &mut Context<T>,
    on_stop_updating: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_refresh_diagnostics: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_toggle_warnings: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> AnyElement {
    let warning_color = if include_warnings {
        waiting_color(cx)
    } else {
        Color::Placeholder
    };
    let warning_tooltip = if include_warnings {
        "Exclude Warnings"
    } else {
        "Include Warnings"
    };
    let stop_color = Color::Custom(danger_color(cx));

    h_flex()
        .flex_none()
        .gap(px(4.))
        .child(tab_row_button(
            IconButton::new("toggle_search", IconName::MagnifyingGlass)
                .tooltip(Tooltip::for_action_title(
                    "Buffer Search",
                    &buffer_search::Deploy::find(),
                ))
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(buffer_search::Deploy::find()), cx);
                }),
            cx,
        ))
        .map(|div| {
            if is_updating {
                div.child(
                    tab_row_button(
                        IconButton::new("stop-updating", IconName::Stop)
                            .tooltip(Tooltip::for_action_title(
                                "Stop Diagnostics Update",
                                &ToggleDiagnosticsRefresh,
                            ))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                on_stop_updating(this, window, cx);
                            })),
                        cx,
                    )
                    .icon_color(stop_color),
                )
            } else {
                div.child(tab_row_button(
                    IconButton::new("refresh-diagnostics", IconName::ArrowCircle)
                        .tooltip(Tooltip::for_action_title(
                            "Refresh Diagnostics",
                            &ToggleDiagnosticsRefresh,
                        ))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_refresh_diagnostics(this, window, cx);
                        })),
                    cx,
                ))
            }
        })
        .child(
            tab_row_button(
                IconButton::new("toggle-warnings", IconName::Warning)
                    .toggle_state(include_warnings)
                    .tooltip(Tooltip::text(warning_tooltip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        on_toggle_warnings(this, window, cx);
                    })),
                cx,
            )
            .icon_color(warning_color)
            .selected_icon_color(warning_color),
        )
        .into_any_element()
}

pub(crate) fn action_link(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id, label)
        .style(ButtonStyle::Transparent)
        .color(Color::Accent)
        .aria_role(gpui::Role::Link)
}

impl Render for ToolbarControls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let include_warnings = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.include_warnings(cx));
        let is_updating = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.is_updating(cx));
        render_controls(
            include_warnings,
            is_updating,
            cx,
            |this, _, cx| {
                if let Some(editor) = this.editor() {
                    editor.stop_updating(cx);
                    cx.notify();
                }
            },
            |this, window, cx| {
                if let Some(editor) = this.editor() {
                    editor.refresh_diagnostics(window, cx);
                }
            },
            |this, window, cx| {
                if let Some(editor) = this.editor() {
                    editor.toggle_warnings(window, cx);
                }
            },
        )
    }
}

impl EventEmitter<ToolbarItemEvent> for ToolbarControls {}

impl ToolbarItemView for ToolbarControls {
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn ItemHandle>,
        _window: &mut Window,
        _: &mut Context<Self>,
    ) -> ToolbarItemLocation {
        if let Some(pane_item) = active_pane_item.as_ref() {
            if let Some(editor) = pane_item.downcast::<ProjectDiagnosticsEditor>() {
                self.editor = Some(Box::new(editor.downgrade()));
            } else if let Some(editor) = pane_item.downcast::<BufferDiagnosticsEditor>() {
                self.editor = Some(Box::new(editor.downgrade()));
            } else {
                self.editor = None;
            }
        } else {
            self.editor = None;
        }
        ToolbarItemLocation::Hidden
    }
}

impl Default for ToolbarControls {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolbarControls {
    pub fn new() -> Self {
        ToolbarControls { editor: None }
    }

    fn editor(&self) -> Option<&dyn DiagnosticsToolbarEditor> {
        self.editor.as_deref()
    }
}

impl DiagnosticsToolbarEditor for WeakEntity<ProjectDiagnosticsEditor> {
    fn include_warnings(&self, cx: &App) -> bool {
        self.read_with(cx, |project_diagnostics_editor, _cx| {
            project_diagnostics_editor.include_warnings
        })
        .unwrap_or(false)
    }

    fn is_updating(&self, cx: &App) -> bool {
        self.read_with(cx, |project_diagnostics_editor, cx| {
            project_diagnostics_editor.update_excerpts_task.is_some()
                || project_diagnostics_editor
                    .project
                    .read(cx)
                    .language_servers_running_disk_based_diagnostics(cx)
                    .next()
                    .is_some()
        })
        .unwrap_or(false)
    }

    fn stop_updating(&self, cx: &mut App) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = self.update(cx, |project_diagnostics_editor, cx| {
            project_diagnostics_editor.update_excerpts_task = None;
            cx.notify();
        });
    }

    fn refresh_diagnostics(&self, window: &mut Window, cx: &mut App) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = self.update(cx, |project_diagnostics_editor, cx| {
            project_diagnostics_editor.refresh(window, cx);
        });
    }

    fn toggle_warnings(&self, window: &mut Window, cx: &mut App) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = self.update(cx, |project_diagnostics_editor, cx| {
            project_diagnostics_editor.toggle_warnings(&Default::default(), window, cx);
        });
    }

    fn get_diagnostics_for_buffer(
        &self,
        buffer_id: BufferId,
        cx: &App,
    ) -> Vec<DiagnosticEntry<text::Anchor>> {
        self.read_with(cx, |project_diagnostics_editor, _cx| {
            project_diagnostics_editor
                .diagnostics
                .get(&buffer_id)
                .cloned()
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }
}

impl DiagnosticsToolbarEditor for WeakEntity<BufferDiagnosticsEditor> {
    fn include_warnings(&self, cx: &App) -> bool {
        self.read_with(cx, |buffer_diagnostics_editor, _cx| {
            buffer_diagnostics_editor.include_warnings
        })
        .unwrap_or(false)
    }

    fn is_updating(&self, cx: &App) -> bool {
        self.read_with(cx, |buffer_diagnostics_editor, cx| {
            buffer_diagnostics_editor.update_excerpts_task.is_some()
                || buffer_diagnostics_editor
                    .project
                    .read(cx)
                    .language_servers_running_disk_based_diagnostics(cx)
                    .next()
                    .is_some()
        })
        .unwrap_or(false)
    }

    fn stop_updating(&self, cx: &mut App) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = self.update(cx, |buffer_diagnostics_editor, cx| {
            buffer_diagnostics_editor.update_excerpts_task = None;
            cx.notify();
        });
    }

    fn refresh_diagnostics(&self, window: &mut Window, cx: &mut App) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = self.update(cx, |buffer_diagnostics_editor, cx| {
            buffer_diagnostics_editor.update_all_excerpts(window, cx);
        });
    }

    fn toggle_warnings(&self, window: &mut Window, cx: &mut App) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = self.update(cx, |buffer_diagnostics_editor, cx| {
            buffer_diagnostics_editor.toggle_warnings(&Default::default(), window, cx);
        });
    }

    fn get_diagnostics_for_buffer(
        &self,
        _buffer_id: text::BufferId,
        cx: &App,
    ) -> Vec<language::DiagnosticEntry<text::Anchor>> {
        self.read_with(cx, |buffer_diagnostics_editor, _cx| {
            buffer_diagnostics_editor.diagnostics.clone()
        })
        .unwrap_or_default()
    }
}
