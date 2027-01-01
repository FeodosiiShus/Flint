//! Pictures and videos among the panel's files, and the language colors of a
//! renamed file's buffer.

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{App, AppContext as _, Context, Entity, ImageSource, Task};
use language::{Buffer, LanguageRegistry};
use media_viewer::{ImageView, VideoView};
use util::ResultExt as _;

use super::Inspector;
use crate::thread::FileKind;

pub(super) const COLORS_DEADLINE: Duration = Duration::from_millis(100);

pub(super) fn load_media_content(
    path: PathBuf,
    kind: FileKind,
    cx: &mut App,
) -> super::FileContent {
    if kind == FileKind::Video {
        super::FileContent::Video(cx.new(|cx| VideoView::for_file(path.clone(), cx)))
    } else {
        ImageSource::from(path.clone()).remove_asset(cx);
        super::FileContent::Image(cx.new(|cx| ImageView::for_file(path.clone(), cx)))
    }
}

pub(super) fn color_buffer(
    buffer: Entity<Buffer>,
    path: PathBuf,
    language_registry: Option<Arc<LanguageRegistry>>,
    cx: &mut Context<Inspector>,
) -> Task<()> {
    cx.spawn(async move |_, cx| {
        let Some(registry) =
            language_registry.filter(|registry| registry.language_for_file_path(&path).is_some())
        else {
            buffer.update(cx, |buffer, cx| {
                if buffer.language().is_some() {
                    buffer.set_language(None, cx);
                }
            });
            return;
        };
        let Some(language) = registry.load_language_for_file_path(&path).await.log_err() else {
            return;
        };
        buffer
            .update(cx, |buffer, cx| {
                buffer.set_language_registry(registry);
                buffer.set_language(Some(language), cx);
                buffer.parsing_idle()
            })
            .await;
    })
}
