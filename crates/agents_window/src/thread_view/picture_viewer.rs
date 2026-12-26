//! A picture of a message large over the window: what was attached, what was sent and what the
//! agent showed. The keys and the focus it takes are given back when it is closed.

use std::{path::PathBuf, sync::Arc};

use gpui::{
    Action, AnyElement, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Image,
    ImageFormat, MouseButton, Role, SharedString, Stateful, Subscription, Task, Window, anchored,
    deferred, point,
};
use media_viewer::ImageView;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::attachments::image_marker;
use crate::{AgentsWindow, thread::AgentImage};

/// Above the session switcher and the menus of the window.
const VIEWER_PRIORITY: usize = 3;

#[derive(Clone, PartialEq)]
pub(crate) enum ViewedPicture {
    File(PathBuf),
    Data(Arc<Image>),
    /// As the agent sent it, decoded when it is shown.
    Agent(AgentImage),
}

/// Shows one of `pictures` over the window; the arrows go through the others.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = agents_window, no_json)]
pub(crate) struct ViewPictures {
    pub pictures: Arc<[ViewedPicture]>,
    pub index: usize,
}

/// Shows the pictures attached to the message that is being written.
#[derive(Clone, PartialEq, Default, Action)]
#[action(namespace = agents_window)]
pub(crate) struct ViewAttachedImages;

/// `child` as a button that shows `pictures[index]`.
pub(crate) fn viewable(
    selector: String,
    pictures: Arc<[ViewedPicture]>,
    index: usize,
    child: impl IntoElement,
) -> Stateful<Div> {
    let debug_selector = selector.clone();
    div()
        .id(SharedString::from(selector))
        .debug_selector(move || debug_selector)
        .flex_none()
        .cursor_pointer()
        .role(Role::Button)
        .aria_label(format!("Open Image #{}", index + 1))
        .tab_index(0isize)
        // The click leaves the focus in the text, so that it is there again afterwards.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| {
            let action = ViewPictures {
                pictures: pictures.clone(),
                index,
            };
            window.dispatch_action(Box::new(action), cx);
        })
        .child(child)
}

pub(crate) struct PictureViewer {
    pictures: Arc<[ViewedPicture]>,
    index: usize,
    view: Option<Entity<ImageView>>,
    focus_handle: FocusHandle,
    previous_focus: Option<FocusHandle>,
    _loading: Task<()>,
}

impl EventEmitter<DismissEvent> for PictureViewer {}

impl Focusable for PictureViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PictureViewer {
    fn new(action: &ViewPictures, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let previous_focus = window.focused(cx);
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let mut this = Self {
            pictures: action.pictures.clone(),
            index: 0,
            view: None,
            focus_handle,
            previous_focus,
            _loading: Task::ready(()),
        };
        this.show(action.index, cx);
        this
    }

    fn show(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(picture) = self.pictures.get(index) else {
            return;
        };
        self.index = index;
        self.view = None;
        self._loading = Task::ready(());
        match picture {
            ViewedPicture::File(path) => {
                let path = path.clone();
                // gpui would go on showing what it read before the file was written again.
                gpui::ImageSource::from(path.clone()).remove_asset(cx);
                self.view = Some(cx.new(|cx| ImageView::for_file(path, cx).bare()));
            }
            ViewedPicture::Data(image) => {
                let image = image.clone();
                self.view = Some(cx.new(|cx| ImageView::for_image(image, cx).bare()));
            }
            ViewedPicture::Agent(picture) => {
                let picture = picture.clone();
                let encoded = cx.background_spawn(async move { encoded(&picture) });
                self._loading = cx.spawn(async move |this, cx| {
                    let Some(image) = encoded.await.log_err() else {
                        return;
                    };
                    this.update(cx, |this, cx| {
                        this.view =
                            Some(cx.new(|cx| ImageView::for_image(Arc::new(image), cx).bare()));
                        cx.notify();
                    })
                    .ok();
                });
            }
        }
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.pictures.len();
        if count > 1 {
            let next = if forward { 1 } else { count - 1 };
            self.show((self.index + next) % count, cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }
}

fn encoded(picture: &AgentImage) -> anyhow::Result<Image> {
    let bytes = picture.bytes()?;
    let format = match image::guess_format(&bytes)? {
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        _ => ImageFormat::Png,
    };
    Ok(Image::from_bytes(format, bytes))
}

impl Render for PictureViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let close = IconButton::new("close-picture-viewer", IconName::Close)
            .icon_color(Color::Custom(gpui::white()))
            .aria_label("Close")
            .tooltip(Tooltip::text("Close"))
            .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)));
        let number = format!("picture-viewer-{}", self.index + 1);
        let backdrop = div()
            .debug_selector(|| "picture-viewer".into())
            .key_context("PictureViewer")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
            .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| this.step(false, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.dismiss(cx)),
            )
            .occlude()
            .w(viewport.width)
            .h(viewport.height)
            .p_12()
            .bg(gpui::black().opacity(0.85))
            .child(
                div()
                    .debug_selector(move || number)
                    .size_full()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(self.view.clone()),
            )
            .child(
                div()
                    .debug_selector(|| "picture-viewer-close".into())
                    // In the margin beside the picture, below the window's own buttons.
                    .absolute()
                    .top_12()
                    .right_2p5()
                    .child(close),
            );
        deferred(anchored().position(point(px(0.), px(0.))).child(backdrop))
            .with_priority(VIEWER_PRIORITY)
    }
}

pub(crate) type OpenPictureViewer = (Entity<PictureViewer>, Subscription);

impl AgentsWindow {
    pub(crate) fn view_pictures(
        &mut self,
        action: &ViewPictures,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewer = cx.new(|cx| PictureViewer::new(action, window, cx));
        let dismissed = cx.subscribe_in(
            &viewer,
            window,
            |this, viewer, _: &DismissEvent, window, cx| {
                if let Some(focus) = viewer.read(cx).previous_focus.clone() {
                    window.focus(&focus, cx);
                }
                this.picture_viewer = None;
                cx.notify();
            },
        );
        self.picture_viewer = Some((viewer, dismissed));
        cx.notify();
    }

    pub(crate) fn view_attached_images(
        &mut self,
        _: &ViewAttachedImages,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (pasted, editor) = match self.active_session() {
            Some(session) => {
                let area = session.view.read(cx).composer_area.read(cx);
                (&area.pasted_images, &area.composer)
            }
            None => (&self.prompt_images, &self.prompt_editor),
        };
        let text = editor.read(cx).text(cx);
        let pictures: Arc<[ViewedPicture]> = pasted
            .iter()
            .filter(|pasted| text.contains(&image_marker(pasted.number)))
            .map(|pasted| ViewedPicture::Data(pasted.image.clone()))
            .collect();
        if !pictures.is_empty() {
            self.view_pictures(&ViewPictures { pictures, index: 0 }, window, cx);
        }
    }

    pub(crate) fn picture_viewer_overlay(&self) -> Option<AnyElement> {
        self.picture_viewer
            .as_ref()
            .map(|(viewer, _)| viewer.clone().into_any_element())
    }
}

#[cfg(test)]
mod tests;
