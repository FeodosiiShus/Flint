use editor::Addon;
use gpui::{AnyElement, App, WeakEntity, Window};
use language::BufferSnapshot;
use multi_buffer::ExcerptBoundaryInfo;
use project::DiagnosticSummary;
use ui::{
    Icon, IconName, IconSize, Label, LabelSize, danger_color, h_flex, prelude::*, waiting_color,
};

use crate::ProjectDiagnosticsEditor;

pub(crate) struct DiagnosticHeaderCounts {
    project_diagnostics: WeakEntity<ProjectDiagnosticsEditor>,
}

impl DiagnosticHeaderCounts {
    pub(crate) fn new(project_diagnostics: WeakEntity<ProjectDiagnosticsEditor>) -> Self {
        Self {
            project_diagnostics,
        }
    }
}

impl Addon for DiagnosticHeaderCounts {
    fn render_buffer_header_trailing_controls(
        &self,
        for_excerpt: &ExcerptBoundaryInfo,
        _: &BufferSnapshot,
        _: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let project_diagnostics = self.project_diagnostics.upgrade()?;
        let project_diagnostics = project_diagnostics.read(cx);
        let entries = project_diagnostics
            .diagnostics
            .get(&for_excerpt.buffer_id())?;
        let summary = DiagnosticSummary::new(entries.iter());
        let warning_count = if project_diagnostics.include_warnings {
            summary.warning_count
        } else {
            0
        };
        if summary.error_count == 0 && warning_count == 0 {
            return None;
        }
        let error_color = Color::Custom(danger_color(cx));
        let warning_color = waiting_color(cx);
        Some(
            h_flex()
                .flex_none()
                .gap(px(8.))
                .when(summary.error_count > 0, |this| {
                    this.child(count(
                        IconName::InspectionsErrorEmpty,
                        summary.error_count,
                        error_color,
                    ))
                })
                .when(warning_count > 0, |this| {
                    this.child(count(IconName::Warning, warning_count, warning_color))
                })
                .into_any_element(),
        )
    }

    fn to_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn count(icon: IconName, count: usize, color: Color) -> impl IntoElement {
    h_flex()
        .gap(px(4.))
        .child(Icon::new(icon).size(IconSize::XSmall).color(color))
        .child(
            Label::new(count.to_string())
                .size(LabelSize::Small)
                .color(color),
        )
}
