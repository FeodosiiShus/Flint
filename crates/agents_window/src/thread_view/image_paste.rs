//! Pasting a screenshot into the composer, as the terminals of Claude Code
//! and Codex take one: the image goes with the next message, and
//! `[Image #1]` marks where it was pasted.

use agent_client_protocol_schema::v1 as schema;
use base64::Engine as _;
use gpui::{ClipboardEntry, Context, Window};

use super::ThreadView;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PastedImage {
    pub(crate) number: usize,
    pub(crate) content: schema::ImageContent,
}

pub(crate) fn image_marker(number: usize) -> String {
    format!("[Image #{number}]")
}

impl ThreadView {
    /// Takes the images on the clipboard when the agent accepts images;
    /// returns whether there were any.
    pub(super) fn paste_images(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.thread.read(cx).accepts_images {
            return false;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let images = item
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::Image(image) if !image.bytes.is_empty() => Some(image.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        if images.is_empty() {
            return false;
        }
        let mut markers = String::new();
        for image in images {
            let number = self
                .pasted_images
                .iter()
                .map(|pasted| pasted.number)
                .max()
                .unwrap_or(0)
                + 1;
            self.pasted_images.push(PastedImage {
                number,
                content: schema::ImageContent::new(
                    base64::engine::general_purpose::STANDARD.encode(&image.bytes),
                    image.format.mime_type(),
                ),
            });
            markers.push_str(&image_marker(number));
            markers.push(' ');
        }
        self.composer
            .update(cx, |editor, cx| editor.insert(&markers, window, cx));
        true
    }

    /// The pasted images whose marker is still in `text`; the rest were
    /// deleted with their marker.
    pub(super) fn take_pasted_images(&mut self, text: &str) -> Vec<schema::ImageContent> {
        std::mem::take(&mut self.pasted_images)
            .into_iter()
            .filter(|image| text.contains(&image_marker(image.number)))
            .map(|image| image.content)
            .collect()
    }
}
