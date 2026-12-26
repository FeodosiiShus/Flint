use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    Entity, EntityId, EventEmitter, FocusHandle, Focusable, Image, MouseButton, ObjectFit,
    Subscription, Task, img,
};
use project::{ImageItem, Project, image_store::ImageItemEvent};
use ui::prelude::*;
use util::truncate_and_trailoff;
use workspace::{
    Pane, WorkspaceId,
    invalid_item_view::InvalidItemView,
    item::{Item, ItemBufferKind, ItemEvent, ProjectItem, TabContentParams},
};

use crate::MediaViewerEvent;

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
            _subscription: Some(subscription),
        }
    }

    pub fn for_file(path: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            source: ImageSource::File(path),
            focus_handle: cx.focus_handle(),
            is_bare: false,
            _subscription: None,
        }
    }

    pub fn for_image(image: Arc<Image>, cx: &mut Context<Self>) -> Self {
        Self {
            source: ImageSource::Data(image),
            focus_handle: cx.focus_handle(),
            is_bare: false,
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
        let picture = match &self.source {
            ImageSource::Item(image) => img(image.read(cx).image.clone()),
            ImageSource::File(path) => img(path.clone()),
            ImageSource::Data(image) => img(image.clone()),
        };
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .key_context("ImageView")
            .when(!self.is_bare, |this| {
                this.bg(cx.theme().colors().editor_background)
            })
            .items_center()
            .justify_center()
            .overflow_hidden()
            .map(|this| {
                let preview = picture
                    .object_fit(ObjectFit::Contain)
                    .debug_selector(|| "image-preview".into());
                if !self.is_bare {
                    return this.child(preview.size_full());
                }
                // No larger than the picture, so that a click beside it is one on what is below.
                this.child(
                    div()
                        .max_w_full()
                        .max_h_full()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(preview.max_w_full().max_h_full()),
                )
            })
    }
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
