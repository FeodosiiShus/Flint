//! Images for the next message: pasted into the composer, as the terminals of
//! Claude Code and Codex take a screenshot, or picked from disk.
//! `[Image #1]` marks where one belongs in the text.

use std::path::Path;

use agent_client_protocol_schema::v1 as schema;
use anyhow::Context as _;
use base64::Engine as _;
use gpui::{
    AnyElement, ClipboardEntry, Context, Focusable as _, ImageFormat, PathPromptOptions, Window,
};
use ui::{Tooltip, prelude::*};
use workspace::{AppState, notifications::DetachAndPromptErr as _};

use super::{composer::ComposerArea, named};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PastedImage {
    pub(crate) number: usize,
    pub(crate) content: schema::ImageContent,
}

pub(crate) fn image_marker(number: usize) -> String {
    format!("[Image #{number}]")
}

impl ComposerArea {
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
        self.insert_images(
            images
                .iter()
                .map(|image| (image.format, image.bytes.as_slice())),
            window,
            cx,
        );
        true
    }

    fn insert_images<'a>(
        &mut self,
        images: impl IntoIterator<Item = (ImageFormat, &'a [u8])>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut markers = String::new();
        for (format, bytes) in images {
            let number = next_image_number(&self.pasted_images);
            self.pasted_images.push(PastedImage {
                number,
                content: schema::ImageContent::new(
                    base64::engine::general_purpose::STANDARD.encode(bytes),
                    format.mime_type(),
                ),
            });
            markers.push_str(&image_marker(number));
            markers.push(' ');
        }
        self.composer
            .update(cx, |editor, cx| editor.insert(&markers, window, cx));
    }

    pub(super) fn render_attach_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.thread.read(cx).accepts_images {
            return None;
        }
        Some(
            named(
                "attach-images",
                IconButton::new("attach-images", IconName::Image)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .aria_label("Attach Images")
                    .tooltip(Tooltip::text("Attach Images"))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_images(window, cx))),
            )
            .into_any_element(),
        )
    }

    fn pick_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        let app_state = AppState::try_global(cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = picked.await?? else {
                return Ok(());
            };
            let fs = &app_state.context("Flint has not finished starting yet")?.fs;
            let mut images = Vec::new();
            for path in paths {
                let format = image_format(&path).with_context(|| {
                    format!("{} is not a PNG, JPEG, GIF or WebP image", path.display())
                })?;
                images.push((format, fs.load_bytes(&path).await?));
            }
            this.update_in(cx, |this, window, cx| {
                this.insert_images(
                    images
                        .iter()
                        .map(|(format, bytes)| (*format, bytes.as_slice())),
                    window,
                    cx,
                );
                window.focus(&this.composer.focus_handle(cx), cx);
            })
        })
        .detach_and_prompt_err(
            "Could not attach the images",
            window,
            cx,
            |error, _, _| Some(error.to_string()),
        );
    }

    /// The pasted images whose marker is still in `text`; the rest were
    /// deleted with their marker.
    pub(super) fn take_pasted_images(&mut self, text: &str) -> Vec<schema::ImageContent> {
        drain_marked_images(&mut self.pasted_images, text)
    }
}

/// The formats every agent that takes images reads.
fn image_format(path: &Path) -> Option<ImageFormat> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "gif" => Some(ImageFormat::Gif),
        "webp" => Some(ImageFormat::Webp),
        _ => None,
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

pub(crate) fn drain_marked_images(
    pasted: &mut Vec<PastedImage>,
    text: &str,
) -> Vec<schema::ImageContent> {
    images_still_marked(std::mem::take(pasted), text)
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

    #[test]
    fn marker_names_four_digits() {
        assert_eq!(image_marker(1000), "[Image #1000]");
    }

    #[test]
    fn marker_has_no_padding() {
        assert_eq!(image_marker(7), "[Image #7]");
    }

    #[test]
    fn next_number_after_non_contiguous_numbers() {
        assert_eq!(next_image_number(&[pasted(9), pasted(2), pasted(4)]), 10);
    }

    #[test]
    fn next_number_after_single_image() {
        assert_eq!(next_image_number(&[pasted(4)]), 5);
    }

    #[test]
    fn next_number_with_max_and_max_minus_one() {
        assert_eq!(
            next_image_number(&[pasted(usize::MAX), pasted(usize::MAX - 1)]),
            usize::MAX
        );
    }

    #[test]
    fn images_still_marked_keeps_all_when_all_markers_present() {
        let images = vec![pasted(1), pasted(2)];
        assert_eq!(
            data(images_still_marked(images, "[Image #1] [Image #2]")),
            ["data-1", "data-2"]
        );
    }

    #[test]
    fn images_still_marked_drops_first_when_only_later_marker() {
        let images = vec![pasted(1), pasted(2)];
        assert_eq!(data(images_still_marked(images, "[Image #2]")), ["data-2"]);
    }

    #[test]
    fn images_still_marked_drops_later_when_only_first_marker() {
        let images = vec![pasted(1), pasted(2)];
        assert_eq!(data(images_still_marked(images, "[Image #1]")), ["data-1"]);
    }

    #[test]
    fn images_still_marked_does_not_confuse_double_digit_markers() {
        let images = vec![pasted(1), pasted(11)];
        assert_eq!(
            data(images_still_marked(images, "[Image #11]")),
            ["data-11"]
        );
    }

    #[test]
    fn images_still_marked_does_not_match_extra_digits() {
        let images = vec![pasted(1)];
        assert!(images_still_marked(images, "[Image #10]").is_empty());
    }

    #[test]
    fn images_still_marked_does_not_match_inside_longer_number() {
        let images = vec![pasted(12)];
        assert!(images_still_marked(images, "[Image #123]").is_empty());
    }

    #[test]
    fn images_still_marked_ignores_spaced_marker() {
        let images = vec![pasted(1)];
        assert!(images_still_marked(images, "[Image # 1]").is_empty());
    }

    #[test]
    fn images_still_marked_ignores_trailing_space_in_marker() {
        let images = vec![pasted(1)];
        assert!(images_still_marked(images, "[Image #1 ]").is_empty());
    }

    #[test]
    fn images_still_marked_with_marker_before_text() {
        let images = vec![pasted(1)];
        assert_eq!(
            data(images_still_marked(images, "[Image #1] look at this")),
            ["data-1"]
        );
    }

    #[test]
    fn images_still_marked_with_marker_on_own_line() {
        let images = vec![pasted(2)];
        assert_eq!(
            data(images_still_marked(images, "first\n[Image #2]\nlast")),
            ["data-2"]
        );
    }

    #[test]
    fn images_still_marked_keeps_paste_order_not_number_order() {
        let images = vec![pasted(3), pasted(1), pasted(2)];
        assert_eq!(
            data(images_still_marked(
                images,
                "[Image #1] [Image #2] [Image #3]"
            )),
            ["data-3", "data-1", "data-2"]
        );
    }

    #[test]
    fn images_still_marked_empty_text_returns_empty() {
        let images = vec![pasted(1), pasted(2)];
        assert!(images_still_marked(images, "").is_empty());
    }

    #[test]
    fn images_still_marked_empty_images_with_text_returns_empty() {
        assert!(images_still_marked(Vec::new(), "[Image #1]").is_empty());
    }

    #[test]
    fn images_still_marked_keeps_image_content_metadata() {
        let image = PastedImage {
            number: 1,
            content: schema::ImageContent::new("abc", "image/jpeg"),
        };
        let images = images_still_marked(vec![image], "[Image #1]");
        assert_eq!(images, [schema::ImageContent::new("abc", "image/jpeg")]);
    }

    #[test]
    fn pasted_image_equality_compares_number_and_content() {
        let first = pasted(1);
        assert_eq!(first, pasted(1));
        assert_ne!(first, pasted(2));
    }

    #[test]
    fn images_still_marked_keeps_only_marked_images_in_order_and_drops_removed() {
        let kept = images_still_marked(
            vec![pasted(1), pasted(2), pasted(3)],
            "before [Image #3] after [Image #1]",
        );
        assert_eq!(data(kept), ["data-1", "data-3"]);
    }

    #[test]
    fn repeated_paste_numbers_do_not_reuse_deleted_numbers_while_later_remain() {
        let remaining = vec![pasted(2), pasted(3)];
        assert_eq!(next_image_number(&remaining), 4);
        assert_eq!(next_image_number(&[pasted(3)]), 4);
    }

    #[test]
    fn drain_marked_images_returns_none_when_markers_absent_and_clears() {
        let mut pasted_images = vec![pasted(1), pasted(2)];
        let taken = drain_marked_images(&mut pasted_images, "no image markers");
        assert!(taken.is_empty());
        assert!(pasted_images.is_empty());
    }

    #[test]
    fn paste_two_remove_first_marker_then_empty_text_returns_none() {
        let mut pasted_images = vec![pasted(1), pasted(2)];
        let remaining = drain_marked_images(&mut pasted_images, "keep [Image #2]");
        assert_eq!(data(remaining), ["data-2"]);
        assert!(pasted_images.is_empty());

        let after_clear = drain_marked_images(&mut pasted_images, "");
        assert!(after_clear.is_empty());
        assert!(pasted_images.is_empty());
    }
}
