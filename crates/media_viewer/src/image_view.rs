use std::path::Path;

use gpui::{
    Entity, EntityId, EventEmitter, FocusHandle, Focusable, ObjectFit, Subscription, Task, img,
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

pub struct ImageView {
    image: Entity<ImageItem>,
    focus_handle: FocusHandle,
    _subscription: Subscription,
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
            image,
            focus_handle: cx.focus_handle(),
            _subscription: subscription,
        }
    }

    #[cfg(test)]
    pub(crate) fn displayed_image(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let image = self.image.read(cx).image.clone();
        image.get_render_image(window, cx)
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
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .key_context("ImageView")
            .bg(cx.theme().colors().editor_background)
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(
                img(self.image.read(cx).image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .debug_selector(|| "image-preview".into()),
            )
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
        Task::ready(Some(cx.new(|cx| Self::new(image, cx))))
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
