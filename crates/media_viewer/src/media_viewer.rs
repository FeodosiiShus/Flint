#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
mod error_state;
mod ffmpeg_player;
mod image_view;
#[cfg(test)]
mod tests;
mod video_item;
pub mod video_player;
mod video_poster;
mod video_view;

use std::path::{Path, PathBuf};

pub use image_view::ImageView;
pub use video_item::{VideoItem, is_video_file, is_video_path};
pub use video_poster::video_poster;
pub use video_view::VideoView;

use gpui::{App, SharedString};
use path::PathStyle;
use project::ProjectPath;
use workspace::{item::ItemEvent, register_project_item};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaViewerEvent {
    UpdateTab,
}

impl MediaViewerEvent {
    pub(crate) fn to_item_events(event: &Self, f: &mut dyn FnMut(ItemEvent)) {
        match event {
            Self::UpdateTab => f(ItemEvent::UpdateTab),
        }
    }
}

// A file opened on its own is the root of its worktree, so its relative path is empty.
pub(crate) fn file_tab_title(
    path: &ProjectPath,
    abs_path: Option<PathBuf>,
    detail: usize,
    cx: &App,
) -> SharedString {
    if path.path.is_empty()
        && let Some(file_name) = abs_path.as_deref().and_then(Path::file_name)
    {
        return file_name.to_string_lossy().into_owned().into();
    }
    tab_title(Some(path), detail, cx)
}

pub(crate) fn path_title(path: &Path) -> SharedString {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
        .into()
}

pub(crate) fn tab_title(path: Option<&ProjectPath>, detail: usize, _cx: &App) -> SharedString {
    let Some(path) = path else {
        return SharedString::new_static("Media");
    };
    let visible = path
        .path
        .last_n_components(detail.saturating_add(1))
        .unwrap_or(&path.path);
    visible.display(PathStyle::local()).into_owned().into()
}

pub fn init(cx: &mut App) {
    register_project_item::<ImageView>(cx);
    register_project_item::<VideoView>(cx);
}
