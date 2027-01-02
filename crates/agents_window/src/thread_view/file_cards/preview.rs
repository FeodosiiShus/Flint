//! What a card shows of its file: its size, a thumbnail, or why it can't be read.

use std::{path::Path, sync::Arc};

use agent_image::decode_picture;
use anyhow::{Context as _, Result};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use fs::Fs;
use gpui::{DevicePixels, RenderImage, SharedString, Size, SvgRenderer, SvgSize};
use util::{ResultExt as _, size::format_file_size};

use crate::{
    thread::{AgentFile, FileKind, FileSource},
    thread_view::pictures::{KEPT_SCALE, file_shown_size, rendered},
};

/// A larger picture is not read for its thumbnail.
pub(super) const MAX_THUMBNAIL_BYTES: u64 = 32 * 1024 * 1024;
/// The largest first frame that is kept, twice the largest size it is shown in.
const POSTER_WIDTH: u32 = 960;
const POSTER_HEIGHT: u32 = 720;
const PICTURE_CANNOT_BE_READ: &str = "Can't be read";

/// A picture and the size it is shown in.
pub(super) type Thumbnail = (Arc<RenderImage>, Size<f32>);

#[derive(Default, Clone)]
pub(super) struct Preview {
    pub detail: SharedString,
    pub thumbnail: Option<Thumbnail>,
    pub is_missing: bool,
    pub is_folder: bool,
}

impl Preview {
    fn missing(reason: &'static str) -> Self {
        Self {
            detail: reason.into(),
            thumbnail: None,
            is_missing: true,
            is_folder: false,
        }
    }

    fn of_size(size: u64) -> Self {
        Self {
            detail: spaced_size(size).into(),
            thumbnail: None,
            is_missing: false,
            is_folder: false,
        }
    }
}

fn spaced_size(size: u64) -> String {
    let mut text = format_file_size(size, true);
    if let Some(unit) = text.find(|character: char| character.is_alphabetic()) {
        text.insert(unit, ' ');
    }
    text
}

pub(super) fn picture_thumbnail(bytes: &[u8], svg_renderer: &SvgRenderer) -> Result<Thumbnail> {
    if let Ok(picture) = decode_picture(bytes) {
        let shown = file_shown_size(gpui::size(picture.width(), picture.height()));
        return Ok((Arc::new(rendered(picture, shown)), shown));
    }
    let svg = svg_renderer
        .parse_svg(bytes)
        .map_err(|error| anyhow::Error::msg(error.to_string()))?;
    let natural = svg.size();
    let natural = gpui::size(
        natural.width.max(1.).round() as u32,
        natural.height.max(1.).round() as u32,
    );
    let shown = file_shown_size(natural);
    let width = (shown.width * KEPT_SCALE).ceil().max(1.) as i32;
    let height = (shown.height * KEPT_SCALE).ceil().max(1.) as i32;
    let frame = svg_renderer
        .render_parsed(
            &svg,
            SvgSize::ExactSize(gpui::size(DevicePixels(width), DevicePixels(height))),
        )
        .map_err(|error| anyhow::Error::msg(error.to_string()))?;
    Ok((frame, shown))
}

fn video_thumbnail(path: &Path) -> Result<Thumbnail> {
    let poster = media_viewer::video_poster(path, POSTER_WIDTH, POSTER_HEIGHT)?;
    let pixels = poster.size(0);
    let shown = file_shown_size(gpui::size(
        pixels.width.0.unsigned_abs(),
        pixels.height.0.unsigned_abs(),
    ));
    Ok((Arc::new(poster), shown))
}

/// Takes long, and belongs into the background.
pub(super) async fn preview_of(
    file: AgentFile,
    fs: Arc<dyn Fs>,
    svg_renderer: SvgRenderer,
) -> Preview {
    match &file.source {
        FileSource::Local(path) => {
            let metadata = match fs.metadata(path).await {
                Ok(Some(metadata)) => metadata,
                Ok(None) => return Preview::missing("File not found"),
                Err(error) => {
                    log::warn!("cannot read {}: {error:#}", path.display());
                    return Preview::missing(PICTURE_CANNOT_BE_READ);
                }
            };
            if metadata.is_dir {
                return Preview {
                    detail: "Folder".into(),
                    is_folder: true,
                    ..Preview::default()
                };
            }
            let mut preview = Preview::of_size(metadata.len);
            match file.kind() {
                FileKind::Image if metadata.len <= MAX_THUMBNAIL_BYTES => {
                    match fs.load_bytes(path).await {
                        Ok(bytes) => {
                            preview.thumbnail = picture_thumbnail(&bytes, &svg_renderer).log_err();
                        }
                        Err(error) => {
                            log::warn!("cannot read {}: {error:#}", path.display());
                            return Preview::missing(PICTURE_CANNOT_BE_READ);
                        }
                    }
                }
                FileKind::Video => preview.thumbnail = video_thumbnail(path).log_err(),
                FileKind::Image | FileKind::Audio | FileKind::Other => {}
            }
            preview
        }
        FileSource::Remote(url) => Preview {
            detail: url.clone(),
            ..Preview::default()
        },
        FileSource::Data { data, is_base64 } => {
            let bytes = match data_bytes(data, *is_base64) {
                Ok(bytes) => bytes,
                Err(error) => {
                    log::warn!("cannot read {}: {error:#}", file.name);
                    return Preview::missing(PICTURE_CANNOT_BE_READ);
                }
            };
            let mut preview = Preview::of_size(bytes.len() as u64);
            if file.kind() == FileKind::Image {
                preview.thumbnail = picture_thumbnail(&bytes, &svg_renderer).log_err();
            }
            preview
        }
    }
}

pub(super) fn data_bytes(data: &str, is_base64: bool) -> Result<Vec<u8>> {
    if is_base64 {
        BASE64_STANDARD
            .decode(data)
            .context("the file is not base64")
    } else {
        Ok(data.as_bytes().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_has_a_space_before_its_unit() {
        assert_eq!(spaced_size(2100), "2.1 KB");
        assert_eq!(spaced_size(3), "3 B");
    }
}
