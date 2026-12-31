use collections::HashMap;

use gpui::{BorrowAppContext as _, Context};
use paths::local_settings_file_relative_path;
use rpc::proto;
use settings::{
    DapSettingsContent, InvalidSettingsError, LocalSettingsKind, LocalSettingsPath, SettingsStore,
};
use worktree::WorktreeId;

use super::{SettingsObserver, SettingsObserverEvent};

pub(crate) fn apply_local_settings(
    worktree_id: WorktreeId,
    path: LocalSettingsPath,
    kind: LocalSettingsKind,
    file_content: &Option<String>,
    cx: &mut Context<'_, SettingsObserver>,
) {
    cx.update_global::<SettingsStore, _>(|store, cx| {
        let result =
            store.set_local_settings(worktree_id, path.clone(), kind, file_content.as_deref(), cx);

        match result {
            Err(InvalidSettingsError::LocalSettings { path, message }) => {
                log::error!("Failed to set local settings in {path:?}: {message}");
                cx.emit(SettingsObserverEvent::LocalSettingsUpdated(Err(
                    InvalidSettingsError::LocalSettings { path, message },
                )));
            }
            Err(InvalidSettingsError::Editorconfig { path, message }) => {
                log::error!("Failed to parse {path:?}: {message}")
            }
            Err(e) => log::error!("Failed to set local settings: {e}"),
            Ok(()) => {
                let settings_path = match &path {
                    LocalSettingsPath::InWorktree(rel_path) => rel_path
                        .as_std_path()
                        .join(local_settings_file_relative_path().as_std_path()),
                    LocalSettingsPath::OutsideWorktree(abs_path) => abs_path.to_path_buf(),
                };
                cx.emit(SettingsObserverEvent::LocalSettingsUpdated(Ok(
                    settings_path,
                )))
            }
        }
    })
}

pub(crate) fn local_settings_kind_from_proto(
    kind: proto::LocalSettingsKind,
) -> Option<LocalSettingsKind> {
    match kind {
        proto::LocalSettingsKind::Settings => Some(LocalSettingsKind::Settings),
        proto::LocalSettingsKind::Editorconfig => Some(LocalSettingsKind::Editorconfig),
        proto::LocalSettingsKind::Tasks | proto::LocalSettingsKind::Debug => None,
    }
}

pub(crate) fn local_settings_kind_to_proto(kind: LocalSettingsKind) -> proto::LocalSettingsKind {
    match kind {
        LocalSettingsKind::Settings => proto::LocalSettingsKind::Settings,
        LocalSettingsKind::Editorconfig => proto::LocalSettingsKind::Editorconfig,
    }
}

#[derive(Debug, Clone)]
pub struct DapSettings {
    pub binary: DapBinary,
    pub args: Option<Vec<String>>,
    pub env: Option<HashMap<String, String>>,
}

impl From<DapSettingsContent> for DapSettings {
    fn from(content: DapSettingsContent) -> Self {
        DapSettings {
            binary: content
                .binary
                .map_or_else(|| DapBinary::Default, |binary| DapBinary::Custom(binary)),
            args: content.args,
            env: content.env,
        }
    }
}

#[derive(Debug, Clone)]
pub enum DapBinary {
    Default,
    Custom(String),
}
