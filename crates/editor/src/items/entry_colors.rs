use git::status::GitSummary;
use gpui::App;
use lsp::DiagnosticSeverity;
use ui::{IconDecorationKind, prelude::*};

use super::entry_label_color;

pub fn entry_diagnostic_aware_icon_name_and_color(
    diagnostic_severity: Option<DiagnosticSeverity>,
    cx: &App,
) -> Option<(IconName, Color)> {
    match diagnostic_severity {
        Some(DiagnosticSeverity::ERROR) => {
            Some((IconName::Close, Color::Custom(ui::danger_color(cx))))
        }
        Some(DiagnosticSeverity::WARNING) => Some((IconName::Triangle, ui::waiting_color(cx))),
        _ => None,
    }
}

pub fn entry_diagnostic_aware_icon_decoration_and_color(
    diagnostic_severity: Option<DiagnosticSeverity>,
    cx: &App,
) -> Option<(IconDecorationKind, Color)> {
    match diagnostic_severity {
        Some(DiagnosticSeverity::ERROR) => {
            Some((IconDecorationKind::X, Color::Custom(ui::danger_color(cx))))
        }
        Some(DiagnosticSeverity::WARNING) => {
            Some((IconDecorationKind::Triangle, ui::waiting_color(cx)))
        }
        _ => None,
    }
}

pub fn entry_git_aware_label_color(
    git_status: GitSummary,
    ignored: bool,
    selected: bool,
    cx: &App,
) -> Color {
    let tracked = git_status.index + git_status.worktree;
    if git_status.conflict > 0 {
        ui::waiting_color(cx)
    } else if tracked.deleted > 0 {
        Color::Deleted
    } else if tracked.modified > 0 {
        Color::Modified
    } else if tracked.added > 0 || git_status.untracked > 0 {
        Color::Created
    } else if ignored {
        Color::Ignored
    } else {
        entry_label_color(selected)
    }
}
