use crate::{BufferDiagnosticsEditor, ProjectDiagnosticsEditor, ToggleDiagnosticsRefresh};
use gpui::{AnyElement, App, Context, ParentElement, WeakEntity, Window};
use language::DiagnosticEntry;
use text::{Anchor, BufferId};
use ui::{Tooltip, danger_color, prelude::*, tab_row_button, waiting_color};
use zed_actions::buffer_search;

pub(crate) trait DiagnosticsToolbarEditor: Send + Sync {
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
                    IconButton::new("refresh-diagnostics", IconName::GeneralRefresh)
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

impl DiagnosticsToolbarEditor for WeakEntity<ProjectDiagnosticsEditor> {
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
