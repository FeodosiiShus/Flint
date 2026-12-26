use std::path::Path;

use anyhow::{Context as _, Result};
use gpui::RenderImage;
use image::{Frame, RgbaImage};

use crate::ffmpeg_player::MediaDecoder;

/// The first frame of a video, no larger than `width` by `height`. Reads only as far as that
/// frame, takes long, and belongs into the background.
pub fn video_poster(path: &Path, width: u32, height: u32) -> Result<RenderImage> {
    let frame = MediaDecoder::open(path)?
        .next_video(None)?
        .context("the video has no frame")?;
    let size = frame.image.size(0);
    let pixels = frame
        .image
        .as_bytes(0)
        .context("the video frame is empty")?;
    // The channels are in the order the renderer wants, which scaling keeps.
    let pixels = RgbaImage::from_raw(
        size.width.0.unsigned_abs(),
        size.height.0.unsigned_abs(),
        pixels.to_vec(),
    )
    .context("truncated video frame")?;
    // Scaled down only: a small video is shown in its own size.
    let poster = if pixels.width() > width || pixels.height() > height {
        image::DynamicImage::ImageRgba8(pixels)
            .thumbnail(width, height)
            .into_rgba8()
    } else {
        pixels
    };
    Ok(RenderImage::new(smallvec::smallvec![Frame::new(poster)]))
}
