use std::{
    cell::{Cell, RefCell},
    future::Future,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui::{
    Asset, AssetLogger, Bounds, DispatchPhase, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, Image, ImageId, ImgResourceLoader, MouseButton, MouseDownEvent, MouseMoveEvent,
    ObjectFit, PinchEvent, Point, Resource, ScrollWheelEvent, Size, StyledImage, Subscription,
    Task, Window, canvas, checkerboard, fill, img, px,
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

mod zoom;

use zoom::ImageZoom;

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
    zoom: ImageZoom,
    natural_size: Option<Size<Pixels>>,
    viewport_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: Option<Point<Pixels>>,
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
            zoom: ImageZoom::default(),
            natural_size: None,
            viewport_bounds: Rc::new(Cell::new(None)),
            dragging: None,
            _subscription: Some(subscription),
        }
    }

    pub fn for_file(path: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            source: ImageSource::File(path),
            focus_handle: cx.focus_handle(),
            is_bare: false,
            loading: LoadingGate::new(),
            zoom: ImageZoom::default(),
            natural_size: None,
            viewport_bounds: Rc::new(Cell::new(None)),
            dragging: None,
            _subscription: None,
        }
    }

    pub fn for_image(image: Arc<Image>, cx: &mut Context<Self>) -> Self {
        Self {
            source: ImageSource::Data(image),
            focus_handle: cx.focus_handle(),
            is_bare: false,
            loading: LoadingGate::new(),
            zoom: ImageZoom::default(),
            natural_size: None,
            viewport_bounds: Rc::new(Cell::new(None)),
            dragging: None,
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

    pub fn zoom_in(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if let (Some(viewport), Some(natural)) = (self.viewport_bounds.get(), self.natural_size) {
            self.zoom.zoom_in(viewport, natural, pointer);
            cx.notify();
        }
    }

    pub fn zoom_out(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if let (Some(viewport), Some(natural)) = (self.viewport_bounds.get(), self.natural_size) {
            self.zoom.zoom_out(viewport, natural, pointer);
            cx.notify();
        }
    }

    pub fn fit_to_window(&mut self, cx: &mut Context<Self>) {
        self.zoom.reset();
        self.dragging = None;
        cx.notify();
    }

    pub fn zoom_percentage(&self) -> Option<f32> {
        let viewport = self.viewport_bounds.get()?;
        let natural = self.natural_size?;
        Some(self.zoom.percentage(viewport, natural))
    }

    fn render_picture(
        &self,
        source: gpui::ImageSource,
        natural_size: Option<Size<Pixels>>,
        has_alpha: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewport_bounds = self.viewport_bounds.clone();
        let entity_id = cx.entity_id();
        let bounds_tracker = canvas(
            move |bounds, window, cx| {
                if viewport_bounds.get() != Some(bounds) {
                    viewport_bounds.set(Some(bounds));
                    cx.notify(entity_id);
                    window.on_next_frame(move |_, cx| cx.notify(entity_id));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let container = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(bounds_tracker);
        let (Some(viewport), Some(natural_size)) = (self.viewport_bounds.get(), natural_size)
        else {
            let preview = img(source)
                .object_fit(ObjectFit::ScaleDown)
                .max_w_full()
                .max_h_full()
                .debug_selector(|| "image-preview".into());
            return container
                .flex()
                .items_center()
                .justify_center()
                .child(preview)
                .into_any_element();
        };
        let is_bare = self.is_bare;
        let picture_bounds = self.zoom.picture_bounds(viewport, natural_size);
        let visible_bounds = picture_bounds.intersect(&viewport);
        let picture = img(source)
            .object_fit(ObjectFit::Fill)
            .absolute()
            .left(picture_bounds.left() - viewport.left())
            .top(picture_bounds.top() - viewport.top())
            .w(picture_bounds.size.width)
            .h(picture_bounds.size.height)
            .debug_selector(|| "image-preview".into())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if !visible_bounds.contains(&event.position) {
                        return;
                    }
                    if is_bare {
                        cx.stop_propagation();
                    }
                    if event.click_count == 2 {
                        this.zoom.toggle_actual_size();
                        this.dragging = None;
                        cx.notify();
                    } else {
                        this.dragging = Some(event.position);
                    }
                }),
            );
        container
            .when(has_alpha || is_bare, |this| {
                this.child(transparency_pattern(
                    picture_bounds,
                    viewport,
                    has_alpha,
                    is_bare,
                ))
            })
            .child(picture)
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                if event.delta == 0. {
                    return;
                }
                let (Some(viewport), Some(natural)) =
                    (this.viewport_bounds.get(), this.natural_size)
                else {
                    return;
                };
                this.zoom
                    .zoom_from_pinch(viewport, natural, event.position, event.delta);
                cx.notify();
            }))
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                let (Some(viewport), Some(natural)) =
                    (this.viewport_bounds.get(), this.natural_size)
                else {
                    return;
                };
                if event.modifiers.secondary() {
                    if delta.y == px(0.) {
                        return;
                    }
                    this.zoom
                        .zoom_from_wheel(viewport, natural, event.position, delta.y);
                    cx.stop_propagation();
                    cx.notify();
                } else if this.zoom.pan_by(viewport, natural, delta) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some(last) = this.dragging else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.dragging = None;
                    return;
                }
                let delta = event.position - last;
                this.dragging = Some(event.position);
                let (Some(viewport), Some(natural)) =
                    (this.viewport_bounds.get(), this.natural_size)
                else {
                    return;
                };
                if this.zoom.pan_by(viewport, natural, delta) {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.dragging = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.dragging = None;
                }),
            )
            .into_any_element()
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
        let natural_size = loaded_image.map(|image| image.render_size(0));
        if self.natural_size != natural_size {
            self.natural_size = natural_size;
            let entity_id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(entity_id));
        }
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
        let content = if let Some(Err(_)) = &load_result {
            let failure = error_reason.borrow();
            let reason = match failure.as_ref() {
                Some(failure) => failure.reason.clone(),
                None => SharedString::new_static("This file is not a valid picture"),
            };
            let can_open = failure.as_ref().is_some_and(|failure| failure.can_open);
            let action_path = if can_open { path } else { None };
            let key_binding = action_path
                .as_ref()
                .map(|_| KeyBinding::for_action(&OpenWithSystem, cx));
            image_error_state(action_path, reason, warning_color, key_binding)
        } else {
            self.render_picture(source, natural_size, has_alpha, cx)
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

struct ImageErrorInfo {
    reason: SharedString,
    can_open: bool,
}

fn record_image_error(
    error_reason: &Rc<RefCell<Option<ImageErrorInfo>>>,
    result: &Option<Result<Arc<gpui::RenderImage>, gpui::ImageCacheError>>,
) {
    let Some(Err(error)) = result else {
        return;
    };
    let info = match error {
        gpui::ImageCacheError::Io(error) if error.kind() == std::io::ErrorKind::NotFound => {
            ImageErrorInfo {
                reason: SharedString::new_static("This file no longer exists"),
                can_open: false,
            }
        }
        gpui::ImageCacheError::Io(_) => ImageErrorInfo {
            reason: SharedString::new_static("This file can't be read"),
            can_open: true,
        },
        gpui::ImageCacheError::Other(_)
        | gpui::ImageCacheError::BadStatus { .. }
        | gpui::ImageCacheError::Asset(_)
        | gpui::ImageCacheError::Image(_)
        | gpui::ImageCacheError::Usvg(_) => ImageErrorInfo {
            reason: SharedString::new_static("This file is not a valid picture"),
            can_open: true,
        },
    };
    *error_reason.borrow_mut() = Some(info);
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
    picture_bounds: Bounds<Pixels>,
    viewport: Bounds<Pixels>,
    has_alpha: bool,
    stop_clicks_outside: bool,
) -> impl IntoElement {
    let click_bounds = picture_bounds.intersect(&viewport);
    canvas(
        |_, _, _| {},
        move |_, (), window, cx| {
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
                        && click_bounds.contains(&event.position)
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
