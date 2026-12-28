use std::{
    cell::RefCell,
    future::Future,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui::{
    Asset, AssetLogger, DevicePixels, DispatchPhase, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, Image, ImageId, ImgResourceLoader, MouseButton, MouseDownEvent, ObjectFit, Resource,
    Size, StyledImage, Subscription, Task, Window, canvas, checkerboard, fill, img, px,
};
use project::{ImageItem, Project, image_store::ImageItemEvent};
use ui::{KeyBinding, LoadingGate, Spinner, light_fill, prelude::*};
use util::truncate_and_trailoff;
use workspace::{
    Pane, WorkspaceId,
    invalid_item_view::InvalidItemView,
    item::{Item, ItemBufferKind, ItemEvent, ProjectItem, TabContentParams},
};
use zed_actions::workspace::OpenWithSystem;

use crate::{MediaViewerEvent, error_state::media_error_state};

#[derive(Clone)]
struct DecodedImage {
    render_image: Arc<gpui::RenderImage>,
    has_alpha: bool,
}

impl DecodedImage {
    fn new(render_image: Arc<gpui::RenderImage>) -> Self {
        let has_alpha = image_has_alpha(&render_image);
        Self {
            render_image,
            has_alpha,
        }
    }
}

fn image_has_alpha(image: &gpui::RenderImage) -> bool {
    (0..image.frame_count()).any(|frame_index| {
        image
            .as_bytes(frame_index)
            .is_some_and(|bytes| bytes.chunks_exact(4).any(|pixel| pixel[3] != u8::MAX))
    })
}

struct DecodedImageAsset;

impl Asset for DecodedImageAsset {
    type Source = Arc<Image>;
    type Output = Result<DecodedImage, gpui::ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            source
                .to_image_data(renderer)
                .map(DecodedImage::new)
                .map_err(Into::into)
        }
    }
}

type DecodedImageLoader = AssetLogger<DecodedImageAsset>;

#[derive(Clone)]
struct AlphaSource {
    id: ImageId,
    image: Arc<gpui::RenderImage>,
}

impl Hash for AlphaSource {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

struct ImageAlphaAsset;

impl Asset for ImageAlphaAsset {
    type Source = AlphaSource;
    type Output = bool;

    fn load(
        source: Self::Source,
        _cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { image_has_alpha(&source.image) }
    }
}

enum ImageSource {
    Item(Entity<ImageItem>),
    /// A file that is shown outside of a project.
    File(PathBuf),
    /// A picture that is in no file, such as a pasted one.
    Data(Arc<Image>),
}

pub struct ImageView {
    source: ImageSource,
    focus_handle: FocusHandle,
    /// Shown over something else, which stays visible beside the picture.
    is_bare: bool,
    loading: LoadingGate,
    _subscription: Option<Subscription>,
}

impl ImageView {
    pub(crate) fn new(image: Entity<ImageItem>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&image, |_, _, event, cx| match event {
            ImageItemEvent::FileHandleChanged | ImageItemEvent::ReloadNeeded => {
                cx.emit(MediaViewerEvent::UpdateTab);
                cx.notify();
            }
            ImageItemEvent::Reloaded | ImageItemEvent::MetadataUpdated => cx.notify(),
        });
        Self {
            source: ImageSource::Item(image),
            focus_handle: cx.focus_handle(),
            is_bare: false,
            loading: LoadingGate::new(),
            _subscription: Some(subscription),
        }
    }

    pub fn for_file(path: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            source: ImageSource::File(path),
            focus_handle: cx.focus_handle(),
            is_bare: false,
            loading: LoadingGate::new(),
            _subscription: None,
        }
    }

    pub fn for_image(image: Arc<Image>, cx: &mut Context<Self>) -> Self {
        Self {
            source: ImageSource::Data(image),
            focus_handle: cx.focus_handle(),
            is_bare: false,
            loading: LoadingGate::new(),
            _subscription: None,
        }
    }
}

impl ImageView {
    /// Without the background of an editor tab.
    pub fn bare(mut self) -> Self {
        self.is_bare = true;
        self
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
        let path = match &self.source {
            ImageSource::Item(image) => image.read(cx).abs_path(cx),
            ImageSource::File(path) => Some(path.clone()),
            ImageSource::Data(_) => None,
        };
        let error_reason = Rc::new(RefCell::new(None));
        let (source, load_result, decoded_alpha): (
            gpui::ImageSource,
            Option<Result<Arc<gpui::RenderImage>, gpui::ImageCacheError>>,
            Option<bool>,
        ) = match &self.source {
            ImageSource::Item(image) => {
                let image = image.read(cx).image.clone();
                let decoded = cx.fetch_asset::<DecodedImageLoader>(&image);
                let has_alpha = decoded
                    .as_ref()
                    .and_then(|result| result.as_ref().ok())
                    .map(|decoded| decoded.has_alpha);
                let result = decoded.map(|result| result.map(|decoded| decoded.render_image));
                let error_reason = error_reason.clone();
                let source = gpui::ImageSource::from(move |window: &mut Window, cx: &mut App| {
                    let result = window
                        .use_asset::<DecodedImageLoader>(&image, cx)
                        .map(|result| result.map(|decoded| decoded.render_image));
                    record_image_error(&error_reason, &result);
                    result
                });
                (source, result, has_alpha)
            }
            ImageSource::File(path) => {
                let resource = Resource::Path(path.clone().into());
                let result = cx.fetch_asset::<ImgResourceLoader>(&resource);
                let error_reason = error_reason.clone();
                let source = gpui::ImageSource::from(move |window: &mut Window, cx: &mut App| {
                    let result = window.use_asset::<ImgResourceLoader>(&resource, cx);
                    record_image_error(&error_reason, &result);
                    result
                });
                (source, result, None)
            }
            ImageSource::Data(image) => {
                let image = image.clone();
                let decoded = cx.fetch_asset::<DecodedImageLoader>(&image);
                let has_alpha = decoded
                    .as_ref()
                    .and_then(|result| result.as_ref().ok())
                    .map(|decoded| decoded.has_alpha);
                let result = decoded.map(|result| result.map(|decoded| decoded.render_image));
                let error_reason = error_reason.clone();
                let source = gpui::ImageSource::from(move |window: &mut Window, cx: &mut App| {
                    let result = window
                        .use_asset::<DecodedImageLoader>(&image, cx)
                        .map(|result| result.map(|decoded| decoded.render_image));
                    record_image_error(&error_reason, &result);
                    result
                });
                (source, result, has_alpha)
            }
        };
        record_image_error(&error_reason, &load_result);
        self.loading.set_loading(load_result.is_none(), cx);
        let warning_color = ui::waiting_color(cx);
        let loaded_image = load_result.as_ref().and_then(|result| result.as_ref().ok());
        let picture_size = loaded_image.map(|image| image.size(0));
        let has_alpha = match decoded_alpha {
            Some(has_alpha) => has_alpha,
            None => loaded_image
                .and_then(|image| {
                    window.use_asset::<ImageAlphaAsset>(
                        &AlphaSource {
                            id: image.id,
                            image: image.clone(),
                        },
                        cx,
                    )
                })
                .unwrap_or(false),
        };
        let is_bare = self.is_bare;
        let content = if let Some(Err(_)) = &load_result {
            let reason = error_reason
                .borrow()
                .clone()
                .unwrap_or_else(|| SharedString::new_static("Could not open image"));
            let key_binding = path
                .as_ref()
                .map(|_| KeyBinding::for_action(&OpenWithSystem, cx));
            image_error_state(path, reason, warning_color, key_binding)
        } else {
            let preview = img(source)
                .object_fit(ObjectFit::ScaleDown)
                .max_w_full()
                .max_h_full()
                .debug_selector(|| "image-preview".into());
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .when_some(
                    picture_size.filter(|_| has_alpha || is_bare),
                    |this, image_size| {
                        this.child(transparency_pattern(image_size, has_alpha, is_bare))
                    },
                )
                .child(preview)
                .into_any_element()
        };
        v_flex()
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .key_context("ImageView")
            .items_center()
            .justify_center()
            .overflow_hidden()
            .p(px(16.))
            .child(content)
            .when(self.loading.placeholder_visible(), |this| {
                this.child(
                    v_flex()
                        .absolute()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .debug_selector(|| "image-loading".into())
                        .child(Spinner::new("image-loading").size(IconSize::Medium)),
                )
            })
    }
}

fn record_image_error(
    error_reason: &Rc<RefCell<Option<SharedString>>>,
    result: &Option<Result<Arc<gpui::RenderImage>, gpui::ImageCacheError>>,
) {
    if let Some(Err(error)) = result {
        *error_reason.borrow_mut() = Some(error.to_string().into());
    }
}

fn image_error_state(
    path: Option<PathBuf>,
    reason: SharedString,
    warning_color: Color,
    key_binding: Option<KeyBinding>,
) -> AnyElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .debug_selector(|| "image-error".into())
        .child(media_error_state(
            SharedString::new_static("Could not open file"),
            reason,
            path,
            warning_color,
            "image-open-with-system",
            key_binding,
        ))
        .into_any_element()
}

fn transparency_pattern(
    image_size: Size<DevicePixels>,
    has_alpha: bool,
    stop_clicks_outside: bool,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let picture_bounds = ObjectFit::ScaleDown.get_bounds(bounds, image_size);
            if has_alpha {
                window.paint_quad(fill(
                    picture_bounds,
                    checkerboard(light_fill(0.09, cx), 8.0 * window.scale_factor()),
                ));
            }
            if stop_clicks_outside {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && picture_bounds.contains(&event.position)
                    {
                        cx.stop_propagation();
                    }
                });
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Item for ImageView {
    type Event = MediaViewerEvent;

    fn tab_width_text(&self, detail: usize, cx: &App) -> Option<SharedString> {
        Some(self.tab_content_text(detail, cx))
    }

    fn tab_content_text(&self, detail: usize, cx: &App) -> SharedString {
        match &self.source {
            ImageSource::Item(image) => {
                let image = image.read(cx);
                let project_path = image.project_path(cx);
                crate::file_tab_title(&project_path, image.abs_path(cx), detail, cx)
            }
            ImageSource::File(path) => crate::path_title(path),
            ImageSource::Data(_) => "Image".into(),
        }
    }

    fn tab_tooltip_text(&self, cx: &App) -> Option<SharedString> {
        let tooltip = match &self.source {
            ImageSource::Item(image) => {
                let image = image.read(cx);
                match image.abs_path(cx) {
                    Some(abs_path) => abs_path.display().to_string(),
                    None => image
                        .project_path(cx)
                        .path
                        .display(path::PathStyle::local())
                        .into_owned(),
                }
            }
            ImageSource::File(path) => path.display().to_string(),
            ImageSource::Data(_) => return None,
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
            .truncate()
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
        if let ImageSource::Item(image) = &self.source {
            f(image.entity_id(), image.read(cx));
        }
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
        let view = match &self.source {
            ImageSource::Item(image) => {
                let image = image.clone();
                cx.new(|cx| Self::new(image, cx))
            }
            ImageSource::File(path) => {
                let path = path.clone();
                cx.new(|cx| Self::for_file(path, cx))
            }
            ImageSource::Data(image) => {
                let image = image.clone();
                cx.new(|cx| Self::for_image(image, cx))
            }
        };
        Task::ready(Some(view))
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
