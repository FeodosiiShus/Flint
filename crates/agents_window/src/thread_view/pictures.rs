//! The pictures of an agent, in its answers and in what its tools returned.

use std::sync::Arc;

use gpui::{
    App, Context, ElementId, IntoElement, ObjectFit, RenderImage, RenderOnce, Size,
    StyledImage as _, Subscription, Task, Window, img, size,
};
use image::{DynamicImage, Frame};
use ui::prelude::*;
use util::ResultExt as _;

use crate::thread::AgentImage;

const MAX_WIDTH: f32 = 720.;
const MAX_HEIGHT: f32 = 400.;
/// How many pixels a decoded picture keeps for each one it is shown in, for sharp displays.
const KEPT_SCALE: f32 = 2.;

/// A picture no larger than the row, decoded while it is in sight.
#[derive(IntoElement)]
struct Picture {
    selector: SharedString,
    image: AgentImage,
    size: Size<f32>,
}

enum DecodedPicture {
    Pending,
    Ready(Arc<RenderImage>),
    Unreadable,
}

struct PictureState {
    picture: DecodedPicture,
    _decoding: Task<()>,
    _release: Subscription,
}

impl PictureState {
    fn new(image: AgentImage, shown: Size<f32>, cx: &mut Context<Self>) -> Self {
        let decoded =
            cx.background_spawn(
                async move { image.decode().map(|picture| rendered(picture, shown)) },
            );
        Self {
            picture: DecodedPicture::Pending,
            _decoding: cx.spawn(async move |this, cx| {
                let picture = match decoded.await.log_err() {
                    Some(picture) => DecodedPicture::Ready(Arc::new(picture)),
                    None => DecodedPicture::Unreadable,
                };
                this.update(cx, |this, cx| {
                    this.picture = picture;
                    cx.notify();
                })
                .ok();
            }),
            _release: cx.on_release(|this, cx| {
                if let DecodedPicture::Ready(picture) = &this.picture {
                    cx.drop_image(picture.clone(), None);
                }
            }),
        }
    }
}

/// `picture` as it is painted, without the pixels nobody would see.
fn rendered(picture: DynamicImage, shown: Size<f32>) -> RenderImage {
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
fn shown_size(picture: Size<u32>) -> Size<f32> {
    let (width, height) = (picture.width as f32, picture.height as f32);
    let scale = (MAX_WIDTH / width).min(MAX_HEIGHT / height).min(1.);
    size(width * scale, height * scale)
}

fn unreadable(selector: &str) -> AnyElement {
    let selector = format!("{selector}-unreadable");
    div()
        .debug_selector(move || selector)
        .child(
            Label::new("This picture can't be shown")
                .size(LabelSize::Small)
                .color(Color::Muted),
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
        let state = window.use_keyed_state(key, cx, |_, cx| PictureState::new(image, shown, cx));
        let picture = match &state.read(cx).picture {
            DecodedPicture::Pending => None,
            DecodedPicture::Ready(picture) => Some(picture.clone()),
            DecodedPicture::Unreadable => return unreadable(&selector),
        };
        let ready = format!("{selector}-ready");
        div()
            .debug_selector(move || selector.to_string())
            .relative()
            .flex_none()
            .w(px(shown.width))
            .max_w_full()
            .aspect_ratio(shown.width / shown.height)
            .when(picture.is_none(), |this| {
                this.bg(cx.theme().colors().element_background)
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

/// Draws pictures below each other; `prefix` tells them from those of every other row.
pub(super) fn render_pictures(prefix: &str, images: &[AgentImage]) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap_2()
        .children(images.iter().enumerate().map(|(index, image)| {
            let selector = format!("{prefix}-picture-{index}");
            match image.size() {
                Some(size) => Picture {
                    selector: selector.into(),
                    image: image.clone(),
                    size: shown_size(size),
                }
                .into_any_element(),
                None => unreadable(&selector),
            }
        }))
        .into_any_element()
}
