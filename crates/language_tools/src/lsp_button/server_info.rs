use std::path::Path;

use gpui::SharedString;
use language::{BinaryStatus, ServerHealth};
use lsp::LanguageServerSelector;
use path::PathStyle;
use ui::prelude::*;
use util::paths::PathExt;

use super::{LanguageServerHealthStatus, ServerInfo};

impl LanguageServerHealthStatus {
    pub(super) fn health(&self) -> Option<ServerHealth> {
        self.health.as_ref().map(|(_, health)| *health)
    }

    pub(super) fn message(&self) -> Option<SharedString> {
        self.health
            .as_ref()
            .and_then(|(message, _)| message.clone())
    }
}

pub(super) fn tooltip_for_server_binary(
    server_binary: &lsp::LanguageServerBinary,
    path_style: PathStyle,
) -> SharedString {
    let runtime = path_style.file_name(&server_binary.path).and_then(|name| {
        ["node", "python"]
            .into_iter()
            .find(|runtime| name.starts_with(runtime))
    });

    let target_path = runtime
        .and_then(|_runtime| {
            server_binary
                .arguments
                .iter()
                .find(|arg| !arg.to_string_lossy().starts_with('-'))
        })
        .map(Path::new)
        .unwrap_or(&server_binary.path);

    let display_path = path_style.normalize(&target_path.compact().to_string_lossy());

    match runtime {
        Some(runtime) => format!("{display_path} ({runtime})").into(),
        None => display_path.into(),
    }
}

impl ServerInfo {
    pub(crate) fn server_selector(&self) -> LanguageServerSelector {
        LanguageServerSelector::Id(self.id)
    }

    pub(crate) fn can_stop(&self) -> bool {
        self.binary_status.as_ref().is_none_or(|status| {
            matches!(status.status, BinaryStatus::None | BinaryStatus::Starting)
        })
    }

    pub(crate) fn status_display(&self) -> (Color, &'static str) {
        self.binary_status
            .as_ref()
            .and_then(|binary_status| match binary_status.status {
                BinaryStatus::None => None,
                BinaryStatus::CheckingForUpdate
                | BinaryStatus::Downloading
                | BinaryStatus::Starting => Some((Color::Modified, "Starting…")),
                BinaryStatus::Stopping | BinaryStatus::Stopped => {
                    Some((Color::Disabled, "Stopped"))
                }
                BinaryStatus::Failed { .. } => Some((Color::Error, "Error")),
            })
            .or_else(|| {
                Some(match self.health? {
                    ServerHealth::Ok => (Color::Success, "Running"),
                    ServerHealth::Warning => (Color::Warning, "Warning"),
                    ServerHealth::Error => (Color::Error, "Error"),
                })
            })
            .unwrap_or((Color::Success, "Running"))
    }

    pub(crate) fn display_message(&self) -> Option<SharedString> {
        self.message
            .as_ref()
            .or_else(|| self.binary_status.as_ref()?.message.as_ref())
            .cloned()
    }
}
