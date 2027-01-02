//! A picture an agent sent. It is kept once, as it came: decoded, a screenshot takes many times
//! the memory, so only the pictures in sight are decoded.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use std::io::{BufRead, Cursor, Seek};

use agent_client_protocol_schema::v1::ContentBlock;
use anyhow::{Context as _, Result, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use gpui::{SharedString, Size, size};
use image::{DynamicImage, ImageDecoder, ImageReader, metadata::Orientation};
use serde_json::Value;

/// How much of the base64 is read to learn a picture's size, a whole number of its groups of four.
const HEADER_LENGTH: usize = 64 * 1024;
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, PartialEq)]
pub struct AgentImage {
    base64: SharedString,
    size: Option<Size<u32>>,
}

impl std::fmt::Debug for AgentImage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AgentImage")
            .field("base64_length", &self.base64.len())
            .field("size", &self.size)
            .finish()
    }
}

impl AgentImage {
    /// The picture in `content`. One that is among `known` shares its data.
    pub fn of(content: &ContentBlock, known: &[Self]) -> Option<Self> {
        let ContentBlock::Image(image) = content else {
            return None;
        };
        if let Some(known) = known.iter().find(|known| known.base64 == image.data) {
            return Some(known.clone());
        }
        Some(Self {
            size: image
                .data
                .get(..HEADER_LENGTH)
                .and_then(size_of)
                .or_else(|| size_of(&image.data)),
            base64: image.data.clone().into(),
        })
    }

    /// The size it is shown in at most, in pixels of the picture. `None` if it can't be read.
    pub fn size(&self) -> Option<Size<u32>> {
        self.size
    }

    /// Tells two pictures apart without reading them.
    pub fn id(&self) -> usize {
        self.base64.as_ptr().addr()
    }

    /// The file as it was sent. Takes long, and belongs into the background.
    pub fn bytes(&self) -> Result<Vec<u8>> {
        BASE64_STANDARD
            .decode(self.base64.as_bytes())
            .context("the picture is not base64")
    }

    /// Takes long, and belongs into the background.
    pub fn decode(&self) -> Result<DynamicImage> {
        let bytes = BASE64_STANDARD
            .decode(self.base64.as_bytes())
            .context("the picture is not base64")?;
        decode_picture(&bytes)
    }
}

/// The picture in `bytes`, the right way up. Takes long, and belongs into the background.
pub fn decode_picture(bytes: &[u8]) -> Result<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()
        .context("the picture has an unknown format")?;
    ensure!(
        decoder.total_bytes() <= MAX_DECODED_BYTES,
        "the picture is too large"
    );
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder).context("the picture is damaged")?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The size of the picture that starts with `base64`, the right way up.
fn size_of(base64: &str) -> Option<Size<u32>> {
    size_in(Cursor::new(BASE64_STANDARD.decode(base64).ok()?))
}

/// The size of the picture `reader` holds, the right way up, from its header alone. `None` for one
/// that would not be decoded.
pub fn size_in(reader: impl BufRead + Seek) -> Option<Size<u32>> {
    let mut decoder = ImageReader::new(reader)
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        return None;
    }
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(match decoder.orientation().ok()? {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => size(height, width),
        Orientation::NoTransforms
        | Orientation::Rotate180
        | Orientation::FlipHorizontal
        | Orientation::FlipVertical => size(width, height),
    })
}

/// Empties the copies of `images` in `raw`: agents send a picture there once more.
pub fn drop_copies(raw: &mut Value, images: &[AgentImage]) {
    match raw {
        Value::String(text) => {
            if images.iter().any(|image| image.base64 == *text) {
                *text = String::new();
            }
        }
        Value::Array(values) => {
            for value in values {
                drop_copies(value, images);
            }
        }
        Value::Object(fields) => {
            for value in fields.values_mut() {
                drop_copies(value, images);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}
