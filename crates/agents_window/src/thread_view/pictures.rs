//! The pictures of an agent, in its answers and in what its tools returned, and the small ones of
//! the user's messages.

use std::sync::Arc;

use anyhow::Result;
use gpui::{
    App, Context, ElementId, Image, IntoElement, ObjectFit, RenderImage, RenderOnce, Size,
    StyledImage as _, Subscription, Task, Window, img, size,
};
use image::{DynamicImage, Frame};
use ui::{GLASS_RADIUS_MEDIUM, Spinner, prelude::*};
use util::ResultExt as _;

use super::picture_viewer::{ViewedPicture, viewable};
use crate::{
    design::{THUMBNAIL_HEIGHT, THUMBNAIL_MAX_WIDTH},
    thread::{AgentImage, decode_picture},
};

const ANSWER_MAX_WIDTH: f32 = 736.;
const ANSWER_MAX_HEIGHT: f32 = 480.;
const FILE_MAX_WIDTH: f32 = 480.;
const FILE_MAX_HEIGHT: f32 = 360.;
/// How many pixels a decoded picture keeps for each one it is shown in, for sharp displays.
pub(super) const KEPT_SCALE: f32 = 2.;

/// A picture no larger than the row, decoded while it is in sight.
#[derive(IntoElement)]
struct Picture {
    selector: SharedString,
    image: AgentImage,
    size: Size<f32>,
}

enum DecodedPicture {
    Pending,
    Ready {
        picture: Arc<RenderImage>,
        size: Size<f32>,
    },
    Unreadable,
}

struct PictureState {
    picture: DecodedPicture,
    _decoding: Task<()>,
    _release: Subscription,
}

impl PictureState {
    /// `decode` runs in the background.
    fn new(
        decode: impl FnOnce() -> Result<(RenderImage, Size<f32>)> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let decoded = cx.background_spawn(async move { decode() });
        Self {
            picture: DecodedPicture::Pending,
            _decoding: cx.spawn(async move |this, cx| {
                let picture = match decoded.await.log_err() {
                    Some((picture, size)) => DecodedPicture::Ready {
                        picture: Arc::new(picture),
                        size,
                    },
                    None => DecodedPicture::Unreadable,
                };
                this.update(cx, |this, cx| {
                    this.picture = picture;
                    cx.notify();
                })
                .ok();
            }),
            _release: cx.on_release(|this, cx| {
                if let DecodedPicture::Ready { picture, .. } = &this.picture {
                    cx.drop_image(picture.clone(), None);
                }
            }),
        }
    }
}

/// `picture` as it is painted, without the pixels nobody would see.
pub(super) fn rendered(picture: DynamicImage, shown: Size<f32>) -> RenderImage {
    let width = (shown.width * KEPT_SCALE).ceil() as u32;
    let height = (shown.height * KEPT_SCALE).ceil() as u32;
    let picture = if picture.width() > width || picture.height() > height {
        picture.thumbnail(width, height)
    } else {
        picture
    };
    let mut pixels = picture.into_rgba8();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    RenderImage::new([Frame::new(pixels)])
}

/// The size `picture` is shown in where there is room for it.
pub(super) fn answer_shown_size(picture: Size<u32>) -> Size<f32> {
    shown_size(picture, ANSWER_MAX_WIDTH, ANSWER_MAX_HEIGHT)
}

pub(super) fn file_shown_size(picture: Size<u32>) -> Size<f32> {
    shown_size(picture, FILE_MAX_WIDTH, FILE_MAX_HEIGHT)
}

fn shown_size(picture: Size<u32>, max_width: f32, max_height: f32) -> Size<f32> {
    let (width, height) = (picture.width as f32, picture.height as f32);
    let scale = (max_width / width).min(max_height / height).min(1.);
    size(width * scale, height * scale)
}

fn unreadable(selector: &str) -> AnyElement {
    let selector = format!("{selector}-unreadable");
    h_flex()
        .debug_selector(move || selector)
        .h(px(28.))
        .gap(px(8.))
        .items_center()
        .child(
            Icon::new(IconName::Image)
                .size(IconSize::Medium)
                .color(Color::Placeholder),
        )
        .child(
            Label::new("This picture can’t be shown")
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .into_any_element()
}

impl RenderOnce for Picture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            selector,
            image,
            size: shown,
        } = self;
        let key = ElementId::NamedInteger(selector.clone(), image.id() as u64);
        let state = window.use_keyed_state(key, cx, |_, cx| {
            PictureState::new(
                move || {
                    image
                        .decode()
                        .map(|picture| (rendered(picture, shown), shown))
                },
                cx,
            )
        });
        let picture = match &state.read(cx).picture {
            DecodedPicture::Pending => None,
            DecodedPicture::Ready { picture, .. } => Some(picture.clone()),
            DecodedPicture::Unreadable => return unreadable(&selector),
        };
        let ready = format!("{selector}-ready");
        let loading = picture.is_none().then(|| {
            Spinner::new(ElementId::NamedInteger(selector.clone(), u64::MAX))
                .size(IconSize::Small)
                .color(Color::Muted)
        });
        div()
            .debug_selector(move || selector.to_string())
            .relative()
            .flex_none()
            .w(px(shown.width))
            .max_w_full()
            .aspect_ratio(shown.width / shown.height)
            .rounded(GLASS_RADIUS_MEDIUM)
            .overflow_hidden()
            .when_some(loading, |this, spinner| {
                this.bg(ui::raised_fill(cx))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(spinner)
            })
            .children(picture.map(|picture| {
                div()
                    .debug_selector(move || ready)
                    .absolute()
                    .inset_0()
                    .child(img(picture).size_full().object_fit(ObjectFit::Contain))
            }))
            .into_any_element()
    }
}

#[derive(IntoElement)]
pub(super) struct Thumbnail {
    image: Arc<Image>,
}

impl Thumbnail {
    pub(super) fn new(image: Arc<Image>) -> Self {
        Self { image }
    }
}

fn thumbnail_size(picture_width: u32, picture_height: u32) -> Size<f32> {
    let height = f32::from(THUMBNAIL_HEIGHT);
    let max_width = f32::from(THUMBNAIL_MAX_WIDTH);
    let min_width = (height / 2.).min(max_width);
    let width = (picture_width.max(1) as f32) * height / (picture_height.max(1) as f32);
    size(width.clamp(min_width, max_width), height)
}

fn filling_size(picture: &DynamicImage, box_size: Size<f32>) -> Size<f32> {
    let (width, height) = (
        picture.width().max(1) as f32,
        picture.height().max(1) as f32,
    );
    let scale = (box_size.width / width).max(box_size.height / height);
    size(width * scale, height * scale)
}

impl RenderOnce for Thumbnail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { image } = self;
        let key = ElementId::NamedInteger("thumbnail".into(), image.id());
        let loading_id = ElementId::NamedInteger("thumbnail-loading".into(), image.id());
        let state = window.use_keyed_state(key, cx, |_, cx| {
            PictureState::new(
                move || {
                    let picture = decode_picture(&image.bytes)?;
                    let box_size = thumbnail_size(picture.width(), picture.height());
                    let shown = filling_size(&picture, box_size);
                    Ok((rendered(picture, shown), box_size))
                },
                cx,
            )
        });
        let card = div()
            .h(THUMBNAIL_HEIGHT)
            .flex_none()
            .rounded(GLASS_RADIUS_MEDIUM)
            .overflow_hidden();
        match &state.read(cx).picture {
            DecodedPicture::Pending => card
                .w(THUMBNAIL_HEIGHT)
                .bg(ui::raised_fill(cx))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Spinner::new(loading_id)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                ),
            DecodedPicture::Ready { picture, size } => card.w(px(size.width)).child(
                img(picture.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            ),
            DecodedPicture::Unreadable => card
                .w(THUMBNAIL_HEIGHT)
                .bg(ui::raised_fill(cx))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Image)
                        .size(IconSize::Medium)
                        .color(Color::Placeholder),
                ),
        }
    }
}

/// Draws pictures below each other; `prefix` tells them from those of every other row.
pub(super) fn render_pictures(prefix: &str, images: &[AgentImage]) -> AnyElement {
    let pictures: Arc<[ViewedPicture]> = images.iter().cloned().map(ViewedPicture::Agent).collect();
    v_flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap(px(8.))
        .children(images.iter().enumerate().map(|(index, image)| {
            let selector = format!("{prefix}-picture-{index}");
            match image.size() {
                Some(size) => viewable(
                    format!("view-{selector}"),
                    pictures.clone(),
                    index,
                    Picture {
                        selector: selector.into(),
                        image: image.clone(),
                        size: answer_shown_size(size),
                    },
                )
                .max_w_full()
                .into_any_element(),
                None => unreadable(&selector),
            }
        }))
        .into_any_element()
}
