use gpui::{App, Hsla};
use settings::Settings as _;
use theme::ActiveTheme as _;
use ui::Color;
use util::rel_path::RelPath;

use crate::item::{ItemBufferKind, ItemHandle, ItemSettings};

const TEST_FILE_NAME_MARKERS: [&str; 2] = ["spec", "test"];
const TEST_DIRECTORY_NAME: &str = "__tests__";

/// Whether the file belongs to the tests, which its tab shows in green.
pub fn is_test_file_path(path: &RelPath) -> bool {
    let mut components = path.components();
    let Some(file_name) = components.next_back() else {
        return false;
    };
    let marked_file_name = file_name.rsplit_once('.').is_some_and(|(stem, _)| {
        stem.split('.')
            .skip(1)
            .any(|segment| TEST_FILE_NAME_MARKERS.contains(&segment))
    });
    marked_file_name || components.any(|directory| directory == TEST_DIRECTORY_NAME)
}

/// Dimmer than a muted icon in dark themes, so that the cross doesn't compete with the name.
pub(super) fn file_tab_cross_color(cx: &App) -> Color {
    if cx.theme().appearance().is_light() {
        Color::Muted
    } else {
        Color::Placeholder
    }
}

pub(super) fn island_tab_file_color(item: &dyn ItemHandle, cx: &App) -> Option<Hsla> {
    if !ItemSettings::get_global(cx).file_colors
        || item.buffer_kind(cx) == ItemBufferKind::Multibuffer
    {
        return None;
    }
    let project_path = item.project_path(cx)?;
    is_test_file_path(&project_path.path).then(|| cx.theme().colors().tab_test_file_background)
}
