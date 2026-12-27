use std::path::Path;

use file_icons::FileIcons;
use gpui::{App, Entity, SharedString};
use multi_buffer::MultiBuffer;
use settings::Settings as _;
use ui::Icon;
use workspace::item::ItemSettings;

/// The icon of the file's tab. The mark of a test's TypeScript file is green, as the design has it.
pub(super) fn of(buffer: &Entity<MultiBuffer>, cx: &App) -> Option<Icon> {
    const TYPESCRIPT: &str = "images/file_icons/typescript.svg";
    let settings = ItemSettings::get_global(cx);
    if !settings.file_icons {
        return None;
    }
    let path = super::path_for_buffer(buffer, 0, true, cx)?;
    let icon = FileIcons::get_icon(Path::new(&*path), cx)?;
    let is_test = buffer
        .read(cx)
        .as_singleton()
        .and_then(|buffer| buffer.read(cx).file().cloned())
        .is_some_and(|file| workspace::pane::is_test_file_path(file.path()));
    Some(Icon::from_path(
        if icon == TYPESCRIPT && is_test && settings.file_colors {
            SharedString::new_static("images/file_icons/typescript_test.svg")
        } else {
            icon
        },
    ))
}
