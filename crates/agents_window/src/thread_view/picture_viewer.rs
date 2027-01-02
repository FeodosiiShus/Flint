//! A picture of a message large over the window: what was attached, what was sent and what the
//! agent showed. The keys and the focus it takes are given back when it is closed.

use std::{path::PathBuf, sync::Arc};

use agent_image::AgentImage;
use gpui::{
    Action, AnyElement, ClipboardItem, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, Image, ImageFormat, MouseButton, Pixels, Point, SharedString, Subscription, Task,
    Window, anchored, deferred, point,
};
use media_viewer::ImageView;
use ui::{ButtonLike, Tooltip, prelude::*};
use util::ResultExt as _;

use super::attachments::image_marker;
use crate::AgentsWindow;

/// Above the session switcher and the menus of the window.
const VIEWER_PRIORITY: usize = 3;

#[derive(Clone, PartialEq)]
pub(crate) enum ViewedPicture {
    File(PathBuf),
    Data {
        image: Arc<Image>,
        name: Option<SharedString>,
    },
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

#[derive(Clone, PartialEq, Default, Action)]
#[action(namespace = agents_window)]
pub(crate) struct ZoomPictureIn;

#[derive(Clone, PartialEq, Default, Action)]
#[action(namespace = agents_window)]
pub(crate) struct ZoomPictureOut;

#[derive(Clone, PartialEq, Default, Action)]
#[action(namespace = agents_window)]
pub(crate) struct FitPicture;

/// `child` as a button that shows `pictures[index]`.
pub(crate) fn viewable(
    selector: String,
    pictures: Arc<[ViewedPicture]>,
    index: usize,
    child: impl IntoElement,
) -> Div {
    // A click on a button leaves the focus in the text, so that it is there again afterwards.
    let button = ButtonLike::new(SharedString::from(selector.clone()))
        .style(ButtonStyle::Transparent)
        .hug_content()
        .aria_label(format!("Open Image #{}", index + 1))
        .tab_index(0isize)
        .on_click(move |_, window, cx| {
            let action = ViewPictures {
                pictures: pictures.clone(),
                index,
            };
            window.dispatch_action(Box::new(action), cx);
        })
        .child(child);
    div()
        .debug_selector(move || selector)
        .flex_none()
        .child(button)
}

pub(crate) struct PictureViewer {
    pictures: Arc<[ViewedPicture]>,
    index: usize,
    view: Option<Entity<ImageView>>,
    /// Whether the shown file is on the disk, so that another app can open it.
    file_exists: bool,
    focus_handle: FocusHandle,
    previous_focus: Option<FocusHandle>,
    _loading: Task<()>,
    _checking_file: Task<()>,
    _view_subscription: Option<Subscription>,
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
            file_exists: false,
            focus_handle,
            previous_focus,
            _loading: Task::ready(()),
            _checking_file: Task::ready(()),
            _view_subscription: None,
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
        self._view_subscription = None;
        self._loading = Task::ready(());
        self.file_exists = false;
        self._checking_file = Task::ready(());
        match picture {
            ViewedPicture::File(path) => {
                let path = path.clone();
                // gpui would go on showing what it read before the file was written again.
                gpui::ImageSource::from(path.clone()).remove_asset(cx);
                let view = cx.new(|cx| ImageView::for_file(path.clone(), cx).bare());
                self.set_view(view, cx);
                self.check_file(path, cx);
            }
            ViewedPicture::Data { image, .. } => {
                let image = image.clone();
                let view = cx.new(|cx| ImageView::for_image(image, cx).bare());
                self.set_view(view, cx);
            }
            ViewedPicture::Agent(picture) => {
                let picture = picture.clone();
                let encoded = cx.background_spawn(async move { encoded(&picture) });
                self._loading = cx.spawn(async move |this, cx| {
                    let Some(image) = encoded.await.log_err() else {
                        return;
                    };
                    this.update(cx, |this, cx| {
                        let view = cx.new(|cx| ImageView::for_image(Arc::new(image), cx).bare());
                        this.set_view(view, cx);
                        cx.notify();
                    })
                    .ok();
                });
            }
        }
        cx.notify();
    }

    fn check_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let exists = cx.background_spawn(async move { path.exists() });
        self._checking_file = cx.spawn(async move |this, cx| {
            let exists = exists.await;
            this.update(cx, |this, cx| {
                this.file_exists = exists;
                cx.notify();
            })
            .ok();
        });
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

    fn set_view(&mut self, view: Entity<ImageView>, cx: &mut Context<Self>) {
        self._view_subscription = Some(cx.observe(&view, |_, _, cx| cx.notify()));
        self.view = Some(view);
    }

    fn zoom_in(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(view) = self.view.as_ref() {
            view.update(cx, |view, cx| view.zoom_in(pointer, cx));
        }
        cx.notify();
    }

    fn zoom_out(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(view) = self.view.as_ref() {
            view.update(cx, |view, cx| view.zoom_out(pointer, cx));
        }
        cx.notify();
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.view.as_ref() {
            view.update(cx, |view, cx| view.fit_to_window(cx));
        }
        cx.notify();
    }

    fn zoom_controls(&self, cx: &mut Context<Self>) -> Div {
        h_flex()
            .gap(px(8.))
            .child(viewer_button(
                "picture-viewer-zoom-out",
                IconName::SquareMinus,
                "Zoom Out",
                cx.listener(|this, _, window, cx| this.zoom_out(window.mouse_position(), cx)),
            ))
            .child(viewer_button(
                "picture-viewer-zoom-in",
                IconName::Plus,
                "Zoom In",
                cx.listener(|this, _, window, cx| this.zoom_in(window.mouse_position(), cx)),
            ))
            .child(viewer_button(
                "picture-viewer-fit",
                IconName::Maximize,
                "Fit",
                cx.listener(|this, _, _, cx| this.fit(cx)),
            ))
    }

    fn open_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let can_open = match self.pictures.get(self.index) {
            Some(ViewedPicture::File(_)) => self.file_exists,
            Some(ViewedPicture::Agent(_)) => true,
            Some(ViewedPicture::Data { .. }) | None => false,
        };
        if !can_open {
            return None;
        }
        Some(
            viewer_button(
                "picture-viewer-open",
                IconName::ArrowUpRight,
                "Open in App",
                cx.listener(|this, _, _, cx| {
                    let Some(picture) = this.pictures.get(this.index).cloned() else {
                        return;
                    };
                    open_picture(&picture, cx);
                }),
            )
            .into_any_element(),
        )
    }
}

fn open_picture(picture: &ViewedPicture, cx: &mut Context<PictureViewer>) {
    match picture {
        ViewedPicture::File(path) => workspace::system_open::open_with_system(path, cx),
        ViewedPicture::Agent(picture) => {
            let picture = picture.clone();
            cx.spawn(async move |_, cx| {
                let path = cx
                    .background_executor()
                    .spawn(async move { write_picture(&picture) })
                    .await;
                if let Some(path) = path {
                    cx.update(|cx| workspace::system_open::open_with_system(&path, cx));
                }
            })
            .detach();
        }
        ViewedPicture::Data { .. } => {}
    }
}

fn write_picture(picture: &AgentImage) -> Option<PathBuf> {
    let bytes = picture.bytes().ok()?;
    let folder = std::env::temp_dir().join("flint-picture-viewer");
    let path = folder.join(format!("picture-{}.png", picture.id()));
    std::fs::create_dir_all(&folder).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

fn copy_picture(picture: ViewedPicture, cx: &mut Context<PictureViewer>) {
    match picture {
        ViewedPicture::Data { image, .. } => {
            cx.write_to_clipboard(ClipboardItem::new_image(image.as_ref()));
        }
        ViewedPicture::File(path) => {
            cx.spawn(async move |_, cx| {
                let image = cx
                    .background_executor()
                    .spawn(async move {
                        std::fs::read(&path)
                            .ok()
                            .map(|bytes| Image::from_bytes(image_format(&path), bytes))
                    })
                    .await;
                if let Some(image) = image {
                    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&image)));
                }
            })
            .detach();
        }
        ViewedPicture::Agent(picture) => {
            cx.spawn(async move |_, cx| {
                let image = cx
                    .background_executor()
                    .spawn(async move { encoded(&picture).ok() })
                    .await;
                if let Some(image) = image {
                    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&image)));
                }
            })
            .detach();
        }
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

fn picture_name(picture: &ViewedPicture) -> SharedString {
    match picture {
        ViewedPicture::File(path) => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
            .into(),
        ViewedPicture::Data {
            name: Some(name), ..
        } => name.clone(),
        ViewedPicture::Data { name: None, .. } | ViewedPicture::Agent(_) => {
            SharedString::new_static("Image")
        }
    }
}

fn image_format(path: &std::path::Path) -> ImageFormat {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => ImageFormat::Jpeg,
        Some("gif") => ImageFormat::Gif,
        Some("webp") => ImageFormat::Webp,
        Some("bmp") => ImageFormat::Bmp,
        Some("tif" | "tiff") => ImageFormat::Tiff,
        _ => ImageFormat::Png,
    }
}

fn viewer_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .debug_selector(move || id.into())
        .size(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(gpui::black().opacity(0.62))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            IconButton::new(id, icon)
                .style(ButtonStyle::Ghost)
                .box_size(px(28.))
                .corner_radius(px(14.))
                .icon_size(IconSize::Medium)
                .icon_color(Color::Custom(gpui::white()))
                .aria_label(label)
                .tooltip(Tooltip::text(label))
                .on_click(on_click),
        )
}

impl Render for PictureViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let copy = viewer_button(
            "picture-viewer-copy",
            IconName::Copy,
            "Copy",
            cx.listener(|this, _, _, cx| {
                let Some(picture) = this.pictures.get(this.index).cloned() else {
                    return;
                };
                copy_picture(picture, cx);
            }),
        );
        let open = self.open_button(cx);
        let close = div()
            .debug_selector(|| "picture-viewer-close".into())
            .child(viewer_button(
                "picture-viewer-close-button",
                IconName::Close,
                "Close",
                cx.listener(|this, _, _, cx| this.dismiss(cx)),
            ));
        let zoom_controls = self.zoom_controls(cx);
        let top = h_flex()
            .absolute()
            .top(px(12.))
            .right(px(12.))
            .gap(px(8.))
            .child(zoom_controls)
            .child(copy)
            .children(open)
            .child(close);
        let name = self.pictures.get(self.index).map(picture_name);
        let count = format!("{} of {}", self.index + 1, self.pictures.len());
        let zoom = self
            .view
            .as_ref()
            .and_then(|view| view.read(cx).zoom_percentage())
            .unwrap_or(100.);
        let zoom_label = div()
            .debug_selector(|| "picture-viewer-zoom-label".into())
            .child(
                Label::new(format!("{zoom:.0}%"))
                    .size(LabelSize::Small)
                    .color(Color::Custom(gpui::white())),
            );
        let label = h_flex()
            .absolute()
            .bottom(px(12.))
            .left_0()
            .right_0()
            .justify_center()
            .child(
                h_flex()
                    .h(px(28.))
                    .flex_none()
                    .items_center()
                    .px(px(12.))
                    .gap(px(12.))
                    .rounded(px(14.))
                    .bg(gpui::black().opacity(0.62))
                    .children(name.map(|name| Label::new(name).color(Color::Custom(gpui::white()))))
                    .child(zoom_label)
                    .child(
                        Label::new(count)
                            .size(LabelSize::Small)
                            .color(Color::Custom(gpui::white().opacity(0.62))),
                    ),
            );
        let number = format!("picture-viewer-{}", self.index + 1);
        let backdrop = div()
            .debug_selector(|| "picture-viewer".into())
            .key_context("PictureViewer")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
            .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &ZoomPictureIn, window, cx| {
                this.zoom_in(window.mouse_position(), cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomPictureOut, window, cx| {
                this.zoom_out(window.mouse_position(), cx)
            }))
            .on_action(cx.listener(|this, _: &FitPicture, _, cx| this.fit(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.dismiss(cx)),
            )
            .occlude()
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .p(px(48.))
            .bg(gpui::black().opacity(0.85))
            .child(
                div()
                    .debug_selector(move || number)
                    .size_full()
                    .children(self.view.clone()),
            )
            .child(top)
            .when(self.pictures.len() > 1, |this| {
                this.child(
                    h_flex()
                        .absolute()
                        .left(px(12.))
                        .top_0()
                        .bottom_0()
                        .items_center()
                        .child(viewer_button(
                            "picture-viewer-previous",
                            IconName::ChevronLeft,
                            "Previous Picture",
                            cx.listener(|this, _, _, cx| this.step(false, cx)),
                        )),
                )
                .child(
                    h_flex()
                        .absolute()
                        .right(px(12.))
                        .top_0()
                        .bottom_0()
                        .items_center()
                        .child(viewer_button(
                            "picture-viewer-next",
                            IconName::ChevronRight,
                            "Next Picture",
                            cx.listener(|this, _, _, cx| this.step(true, cx)),
                        )),
                )
            })
            .child(label);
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
            .map(|pasted| ViewedPicture::Data {
                image: pasted.image.clone(),
                name: pasted.name.clone(),
            })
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
