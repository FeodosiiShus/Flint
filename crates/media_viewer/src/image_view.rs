use std::{io::Cursor, path::Path, rc::Rc, sync::Arc};

use anyhow::Result;
use gpui::{
    Entity, EntityId, EventEmitter, FocusHandle, Focusable, ObjectFit, RenderImage, Subscription,
    SvgRenderer, Task, img,
};
use image::{AnimationDecoder as _, Frame, codecs::gif::GifDecoder};
use project::{ImageItem, Project, image_store::ImageItemEvent};
use smallvec::SmallVec;
use ui::prelude::*;
use util::{ResultExt as _, truncate_and_trailoff};
use workspace::{
    Pane, WorkspaceId,
    invalid_item_view::InvalidItemView,
    item::{Item, ItemBufferKind, ItemEvent, ProjectItem, TabContentParams},
};

use crate::MediaViewerEvent;

/// All frames of an animation are kept decoded. One that needs more memory shows its first frame.
const MAX_ANIMATION_BYTES: usize = 512 * 1024 * 1024;

pub(crate) fn decode(
    source: &gpui::Image,
    svg_renderer: SvgRenderer,
    max_animation_bytes: usize,
) -> Result<Arc<RenderImage>> {
    // Refuses an image that is too large, also when it became so while it was open.
    ImageItem::compute_metadata_from_bytes(source.bytes())?;
    if source.format() != gpui::ImageFormat::Gif {
        return source.to_image_data(svg_renderer);
    }
    let mut frames = SmallVec::<[Frame; 1]>::new();
    let mut decoded_bytes = 0;
    for frame in GifDecoder::new(Cursor::new(source.bytes()))?.into_frames() {
        let mut frame = match frame {
            Ok(frame) => frame,
            Err(error) if frames.is_empty() => return Err(error.into()),
            Err(error) => {
                log::warn!("the rest of an animation is damaged: {error}");
                break;
            }
        };
        decoded_bytes += frame.buffer().len();
        if decoded_bytes > max_animation_bytes && !frames.is_empty() {
            frames.truncate(1);
            break;
        }
        // GPUI draws BGRA.
        for pixel in frame.buffer_mut().chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        frames.push(frame);
    }
    anyhow::ensure!(!frames.is_empty(), "the GIF has no frames");
    Ok(Arc::new(RenderImage::new(frames)))
}

pub struct ImageView {
    image: Entity<ImageItem>,
    focus_handle: FocusHandle,
    /// The ID of the file contents that are decoded or being decoded.
    requested_contents: Option<u64>,
    decoded: Option<Rc<DecodedImage>>,
    /// Images that the next drawn frame no longer shows.
    replaced: Vec<Rc<DecodedImage>>,
    decode_task: Task<()>,
    _subscription: Subscription,
}

/// An image shared by the split views of one tab. The view that drops it last also has to remove
/// its texture from the sprite atlas. GPUI's asset cache would keep the pixels until the app quits.
struct DecodedImage {
    contents: u64,
    result: Result<Arc<RenderImage>, SharedString>,
}

impl DecodedImage {
    fn into_unused_image(self: Rc<Self>) -> Option<Arc<RenderImage>> {
        Rc::into_inner(self)?.result.ok()
    }
}

impl ImageView {
    pub(crate) fn new(image: Entity<ImageItem>, cx: &mut Context<Self>) -> Self {
        Self::with_decoded(image, None, cx)
    }

    fn with_decoded(
        image: Entity<ImageItem>,
        decoded: Option<Rc<DecodedImage>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.subscribe(&image, |_, _, event, cx| match event {
            ImageItemEvent::FileHandleChanged | ImageItemEvent::ReloadNeeded => {
                cx.emit(MediaViewerEvent::UpdateTab);
                cx.notify();
            }
            ImageItemEvent::Reloaded | ImageItemEvent::MetadataUpdated => cx.notify(),
        });
        cx.on_release(|this, cx| {
            for decoded in this.replaced.drain(..).chain(this.decoded.take()) {
                if let Some(image) = decoded.into_unused_image() {
                    cx.drop_image(image, None);
                }
            }
        })
        .detach();
        Self {
            image,
            focus_handle: cx.focus_handle(),
            requested_contents: decoded.as_ref().map(|decoded| decoded.contents),
            decoded,
            replaced: Vec::new(),
            decode_task: Task::ready(()),
            _subscription: subscription,
        }
    }

    /// Runs while rendering, so that tabs in the background don't decode anything.
    fn decode_if_changed(&mut self, cx: &mut Context<Self>) {
        let source = self.image.read(cx).image.clone();
        let contents = source.id();
        if self.requested_contents.replace(contents) == Some(contents) {
            return;
        }
        let svg_renderer = cx.svg_renderer();
        let decoded =
            cx.background_spawn(async move { decode(&source, svg_renderer, MAX_ANIMATION_BYTES) });
        self.decode_task = cx.spawn(async move |this, cx| {
            let result = decoded.await.map_err(|error| {
                log::error!("failed to decode an image: {error:#}");
                SharedString::from(format!("{error:#}"))
            });
            this.update(cx, |this, cx| {
                let decoded = Rc::new(DecodedImage { contents, result });
                this.replaced.extend(this.decoded.replace(decoded));
                cx.notify();
            })
            .ok();
        });
    }

    fn release_replaced_images(&mut self, window: &mut Window) {
        for decoded in self.replaced.drain(..) {
            // It is part of the presented scene until the next frame is drawn.
            window.on_next_frame(move |window, _cx| {
                if let Some(image) = decoded.into_unused_image() {
                    window.drop_image(image).log_err();
                }
            });
        }
    }

    #[cfg(test)]
    pub(crate) fn displayed_image(&self) -> Option<Arc<RenderImage>> {
        self.decoded.as_ref()?.result.clone().ok()
    }
}

impl EventEmitter<MediaViewerEvent> for ImageView {}

impl Focusable for ImageView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ImageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.decode_if_changed(cx);
        self.release_replaced_images(window);
        let content = self.decoded.as_ref().map(|decoded| match &decoded.result {
            // An image without an ID stays on the first frame of its animation.
            Ok(image) => img(image.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .id("image")
                .debug_selector(|| "image-preview".into())
                .into_any_element(),
            Err(error) => div()
                .p_4()
                .debug_selector(|| "image-error".into())
                .child(
                    Label::new(format!("Could not show this image: {error}"))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        });
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .key_context("ImageView")
            .bg(cx.theme().colors().editor_background)
            .items_center()
            .justify_center()
            .overflow_hidden()
            .children(content)
    }
}

impl Item for ImageView {
    type Event = MediaViewerEvent;

    fn tab_content_text(&self, detail: usize, cx: &App) -> SharedString {
        let image = self.image.read(cx);
        let project_path = image.project_path(cx);
        crate::file_tab_title(&project_path, image.abs_path(cx), detail, cx)
    }

    fn tab_tooltip_text(&self, cx: &App) -> Option<SharedString> {
        let image = self.image.read(cx);
        let tooltip = match image.abs_path(cx) {
            Some(abs_path) => abs_path.display().to_string(),
            None => image
                .project_path(cx)
                .path
                .display(path::PathStyle::local())
                .into_owned(),
        };
        Some(tooltip.into())
    }

    fn tab_icon(&self, _window: &Window, _cx: &App) -> Option<Icon> {
        Some(Icon::new(IconName::Image).color(Color::Muted))
    }

    fn tab_content(&self, params: TabContentParams, _window: &Window, cx: &App) -> AnyElement {
        let text = self.tab_content_text(params.detail.unwrap_or_default(), cx);
        let text = match params.max_title_len {
            Some(max_title_len) => truncate_and_trailoff(&text, max_title_len),
            None => text.to_string(),
        };
        Label::new(text)
            .single_line()
            .color(params.text_color())
            .size(params.label_size.unwrap_or_default())
            .when(params.preview, |this| this.italic())
            .into_any_element()
    }

    fn to_item_events(event: &Self::Event, f: &mut dyn FnMut(ItemEvent)) {
        MediaViewerEvent::to_item_events(event, f);
    }

    fn for_each_project_item(
        &self,
        cx: &App,
        f: &mut dyn FnMut(EntityId, &dyn project::ProjectItem),
    ) {
        f(self.image.entity_id(), self.image.read(cx));
    }

    fn buffer_kind(&self, _cx: &App) -> ItemBufferKind {
        ItemBufferKind::Singleton
    }

    fn can_split(&self) -> bool {
        true
    }

    fn clone_on_split(
        &self,
        _workspace_id: Option<WorkspaceId>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<Entity<Self>>> {
        let image = self.image.clone();
        let decoded = self.decoded.clone();
        Task::ready(Some(cx.new(|cx| Self::with_decoded(image, decoded, cx))))
    }

    fn show_toolbar(&self) -> bool {
        false
    }
}

impl ProjectItem for ImageView {
    type Item = ImageItem;

    fn for_project_item(
        _project: Entity<Project>,
        _pane: Option<&Pane>,
        image: Entity<Self::Item>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(image, cx)
    }

    fn for_broken_project_item(
        abs_path: &Path,
        is_local: bool,
        error: &anyhow::Error,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InvalidItemView> {
        Some(InvalidItemView::new(abs_path, is_local, error, window, cx))
    }
}
