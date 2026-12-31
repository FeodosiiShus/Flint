use gpui::TaskExt as _;
use gpui::{
    AnyElement, Context, Focusable, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    div,
};
use theme::ActiveTheme;
use ui::{Button, ButtonLink, ButtonSize, ButtonStyle, IconName, prelude::*};
use workspace::Workspace;

use crate::BufferDiagnosticsEditor;

impl Render for BufferDiagnosticsEditor {
    fn render(&mut self, _window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = cx.theme().colors().editor_background;
        let path_style = self.project.read(cx).path_style(cx);
        let filename = self.project_path.path.display(path_style).to_string();
        let error_count = self.summary.error_count;
        let warning_count = match self.include_warnings {
            true => self.summary.warning_count,
            false => 0,
        };

        let child = if error_count + warning_count == 0 {
            let label = match warning_count {
                0 => "No problems in",
                _ => "No errors in",
            };
            let icon = if self.summary.warning_count == 0 {
                IconName::InspectionsOk
            } else {
                IconName::Warning
            };
            let action: AnyElement = if self.summary.warning_count > 0 {
                let label = match self.summary.warning_count {
                    1 => "Show 1 warning".to_string(),
                    warning_count => format!("Show {} warnings", warning_count),
                };
                Button::new("diagnostics-show-warning-label", label)
                    .size(ButtonSize::Medium)
                    .style(ButtonStyle::Secondary)
                    .on_click(cx.listener(|buffer_diagnostics_editor, _, window, cx| {
                        buffer_diagnostics_editor.toggle_warnings(&Default::default(), window, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                ButtonLink::action(
                    "open-file",
                    "Open File",
                    cx.listener(|buffer_diagnostics, _, window, cx| {
                        if let Some(workspace) = Workspace::for_window(window, cx) {
                            workspace.update(cx, |workspace, cx| {
                                workspace
                                    .open_path(
                                        buffer_diagnostics.project_path.clone(),
                                        None,
                                        true,
                                        window,
                                        cx,
                                    )
                                    .detach_and_log_err(cx);
                            })
                        }
                    }),
                )
                .into_any_element()
            };
            v_flex()
                .key_context("EmptyPane")
                .size_full()
                .bg(background)
                .child(ui::background_image_layer(
                    ui::BackgroundImageTarget::EditorAndTools,
                    ui::BackgroundImageArea::Window,
                    background,
                    true,
                    gpui::Corners::default(),
                ))
                .child(ui::EmptyState::new(icon, format!("{label} {filename}")).action(action))
        } else {
            div().size_full().child(self.editor.clone())
        };

        div()
            .key_context("Diagnostics")
            .track_focus(&self.focus_handle(cx))
            .size_full()
            .child(child)
    }
}
