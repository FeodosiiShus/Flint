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
            let number = next_image_number(&self.pasted_images);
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
        images_still_marked(std::mem::take(&mut self.pasted_images), text)
    }
}

/// The number the next pasted image gets: one past the highest so far, so a
/// deleted marker's number is not given out again while later ones remain.
pub(crate) fn next_image_number(pasted: &[PastedImage]) -> usize {
    pasted
        .iter()
        .map(|image| image.number)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// The images whose marker `text` still holds, in the order they were pasted.
pub(crate) fn images_still_marked(
    pasted: Vec<PastedImage>,
    text: &str,
) -> Vec<schema::ImageContent> {
    pasted
        .into_iter()
        .filter(|image| text.contains(&image_marker(image.number)))
        .map(|image| image.content)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasted(number: usize) -> PastedImage {
        PastedImage {
            number,
            content: schema::ImageContent::new(format!("data-{number}"), "image/png"),
        }
    }

    fn data(images: Vec<schema::ImageContent>) -> Vec<String> {
        images.into_iter().map(|image| image.data).collect()
    }

    #[test]
    fn markers_name_the_image_number() {
        assert_eq!(image_marker(1), "[Image #1]");
        assert_eq!(image_marker(0), "[Image #0]");
        assert_eq!(image_marker(123), "[Image #123]");
    }

    #[test]
    fn the_first_image_is_number_one() {
        assert_eq!(next_image_number(&[]), 1);
    }

    #[test]
    fn numbers_follow_the_highest_so_far() {
        assert_eq!(next_image_number(&[pasted(1), pasted(2)]), 3);
        assert_eq!(next_image_number(&[pasted(5), pasted(2)]), 6);
    }

    #[test]
    fn the_number_never_overflows() {
        assert_eq!(next_image_number(&[pasted(usize::MAX)]), usize::MAX);
    }

    #[test]
    fn images_whose_marker_was_deleted_are_left_out() {
        let images = vec![pasted(1), pasted(2), pasted(3)];
        assert_eq!(
            data(images_still_marked(images, "see [Image #1] and [Image #3]")),
            ["data-1", "data-3"]
        );
    }

    #[test]
    fn no_markers_send_no_images() {
        assert!(images_still_marked(vec![pasted(1)], "").is_empty());
        assert!(images_still_marked(Vec::new(), "[Image #1]").is_empty());
    }

    #[test]
    fn a_marker_is_matched_whole() {
        let images = vec![pasted(1), pasted(10)];
        assert_eq!(
            data(images_still_marked(images, "[Image #10]")),
            ["data-10"]
        );
        assert!(images_still_marked(vec![pasted(1)], "[Image #1").is_empty());
        assert!(images_still_marked(vec![pasted(1)], "[image #1]").is_empty());
    }

    #[test]
    fn images_keep_the_order_they_were_pasted_in() {
        let images = vec![pasted(2), pasted(1)];
        assert_eq!(
            data(images_still_marked(images, "[Image #1] [Image #2]")),
            ["data-2", "data-1"]
        );
    }

    #[test]
    fn a_marker_repeated_sends_its_image_once() {
        assert_eq!(
            data(images_still_marked(
                vec![pasted(1)],
                "[Image #1] [Image #1]"
            )),
            ["data-1"]
        );
    }

    #[test]
    fn markers_among_unicode_are_found() {
        assert_eq!(
            data(images_still_marked(
                vec![pasted(1)],
                "смотри 👉[Image #1]👈"
            )),
            ["data-1"]
        );
    }
}
