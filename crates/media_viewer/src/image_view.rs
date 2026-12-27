use std::{
    cell::RefCell,
    future::Future,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui::{
    Asset, Bounds, Entity, EntityId, EventEmitter, FocusHandle, Focusable, Image,
    ImgResourceLoader, MouseButton, ObjectFit, Resource, StyledImage, Subscription, Task, Window,
    canvas, fill, img, point, px, size,
};
use project::{ImageItem, Project, image_store::ImageItemEvent};
use ui::{LoadingGate, Spinner, light_fill, prelude::*};
use util::truncate_and_trailoff;
use workspace::{
    Pane, WorkspaceId,
    invalid_item_view::InvalidItemView,
    item::{Item, ItemBufferKind, ItemEvent, ProjectItem, TabContentParams},
};

use crate::{MediaViewerEvent, error_state::media_error_state};

struct DecodedImageAsset;

impl Asset for DecodedImageAsset {
    type Source = Arc<Image>;
    type Output = Result<Arc<gpui::RenderImage>, gpui::ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move { source.to_image_data(renderer).map_err(Into::into) }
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = match &self.source {
            ImageSource::Item(image) => image.read(cx).abs_path(cx),
            ImageSource::File(path) => Some(path.clone()),
            ImageSource::Data(_) => None,
        };
        let error_reason = Rc::new(RefCell::new(None));
        let (source, load_result): (gpui::ImageSource, _) = match &self.source {
            ImageSource::Item(image) => {
                let image = image.read(cx).image.clone();
                let result = cx.fetch_asset::<DecodedImageAsset>(&image);
                let error_reason = error_reason.clone();
                let source = gpui::ImageSource::from(move |window: &mut Window, cx: &mut App| {
                    let result = window.use_asset::<DecodedImageAsset>(&image, cx);
                    record_image_error(&error_reason, &result);
                    result
                });
                (source, result)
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
                (source, result)
            }
            ImageSource::Data(image) => {
                let image = image.clone();
                let result = cx.fetch_asset::<DecodedImageAsset>(&image);
                let error_reason = error_reason.clone();
                let source = gpui::ImageSource::from(move |window: &mut Window, cx: &mut App| {
                    let result = window.use_asset::<DecodedImageAsset>(&image, cx);
                    record_image_error(&error_reason, &result);
                    result
                });
                (source, result)
            }
        };
        record_image_error(&error_reason, &load_result);
        self.loading.set_loading(load_result.is_none(), cx);
        let warning_color = ui::waiting_color(cx);
        let preview = img(source)
            .object_fit(ObjectFit::Contain)
            .max_w_full()
            .max_h_full()
            .debug_selector(|| "image-preview".into())
            .with_fallback({
                let path = path.clone();
                let error_reason = error_reason.clone();
                move || {
                    let reason = error_reason
                        .borrow()
                        .clone()
                        .unwrap_or_else(|| SharedString::new_static("Could not open image"));
                    image_error_state(path.clone(), reason, warning_color)
                }
            });
        let is_bare = self.is_bare;
        v_flex()
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .key_context("ImageView")
            .items_center()
            .justify_center()
            .overflow_hidden()
            .p(px(16.))
            .child(
                div()
                    .relative()
                    .max_w_full()
                    .max_h_full()
                    // No larger than the picture, so that a click beside it is one on what is below.
                    .when(is_bare, |this| {
                        this.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    .child(transparency_pattern())
                    .child(preview),
            )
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
) -> AnyElement {
    div()
        .debug_selector(|| "image-error".into())
        .child(media_error_state(
            SharedString::new_static("Could not open file"),
            reason,
            path,
            warning_color,
            "image-open-with-system",
        ))
        .into_any_element()
}

fn transparency_pattern() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, (), window, cx| {
            let color = light_fill(0.09, cx);
            let cell = 8.;
            let columns = (f32::from(bounds.size.width) / cell).ceil() as i32;
            let rows = (f32::from(bounds.size.height) / cell).ceil() as i32;
            let left_edge = f32::from(bounds.origin.x);
            let top_edge = f32::from(bounds.origin.y);
            let right_edge = f32::from(bounds.right());
            let bottom_edge = f32::from(bounds.bottom());
            for row in 0..rows {
                for column in (row % 2..columns).step_by(2) {
                    let left = (left_edge + cell * column as f32).max(left_edge);
                    let top = (top_edge + cell * row as f32).max(top_edge);
                    let right = (left + cell).min(right_edge);
                    let bottom = (top + cell).min(bottom_edge);
                    if left < right && top < bottom {
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(left), px(top)),
                                size(px(right - left), px(bottom - top)),
                            ),
                            color,
                        ));
                    }
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Item for ImageView {
    type Event = MediaViewerEvent;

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
