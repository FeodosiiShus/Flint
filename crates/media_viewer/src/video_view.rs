use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, Render, RenderImage, SharedString, Size,
    Styled, StyledImage, Subscription, Task, WeakEntity, Window, canvas, div, fill, img, px,
};
use path::PathStyle;
use project::Project;
use ui::{LoadingGate, light_fill, prelude::*};
use util::ResultExt;
use workspace::{
    Pane, WorkspaceId,
    invalid_item_view::InvalidItemView,
    item::{Item, ItemBufferKind, ItemEvent, ProjectItem, TabContentParams},
};

use crate::{
    MediaViewerEvent,
    error_state::media_error_state,
    file_tab_title,
    video_item::VideoItem,
    video_player::{PlaybackStatus, VideoBackend, VideoFrame, create_video_backend},
};

const PROGRESS_UPDATES_PER_SECOND: f64 = 10.0;

enum VideoSource {
    Item(Entity<VideoItem>),
    /// A file that is shown outside of a project.
    File(PathBuf),
}

impl VideoSource {
    fn abs_path(&self, cx: &App) -> Option<PathBuf> {
        match self {
            Self::Item(item) => item.read(cx).abs_path(cx),
            Self::File(path) => Some(path.clone()),
        }
    }
}

pub struct VideoView {
    source: VideoSource,
    focus_handle: FocusHandle,
    player: Box<dyn VideoBackend>,
    seek_preview: Option<f32>,
    loading: LoadingGate,
    /// The image of the last rendered frame, which stays in the sprite atlas until it is dropped.
    displayed_image: Option<Arc<RenderImage>>,
    rendered_playback: Option<PlaybackSnapshot>,
    is_polling: bool,
    _item_subscription: Option<Subscription>,
}

#[derive(PartialEq)]
struct PlaybackSnapshot {
    status: PlaybackStatus,
    is_playing: bool,
    progress_step: u64,
    frame_address: Option<usize>,
}

impl VideoView {
    pub(crate) fn new(item: Entity<VideoItem>, cx: &mut Context<Self>) -> Self {
        let player = create_video_backend(item.read(cx).abs_path(cx));
        Self::with_player(VideoSource::Item(item), player, cx)
    }

    pub fn for_file(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let player = create_video_backend(Some(path.clone()));
        Self::with_player(VideoSource::File(path), player, cx)
    }

    pub fn is_playing(&self) -> bool {
        self.player.is_playing()
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if self.player.is_playing() {
            self.player.pause();
            cx.notify();
        }
    }

    fn with_player(
        source: VideoSource,
        player: Box<dyn VideoBackend>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this, cx| {
            if let Some(image) = this.displayed_image.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let item_subscription = match &source {
            VideoSource::Item(item) => Some(cx.observe(item, |_, _, cx| {
                cx.emit(MediaViewerEvent::UpdateTab);
                cx.notify();
            })),
            VideoSource::File(_) => None,
        };
        Self {
            _item_subscription: item_subscription,
            source,
            focus_handle: cx.focus_handle(),
            player,
            seek_preview: None,
            loading: LoadingGate::new(),
            displayed_image: None,
            rendered_playback: None,
            is_polling: false,
        }
    }

    fn playback_snapshot(&self) -> PlaybackSnapshot {
        PlaybackSnapshot {
            status: self.player.status(),
            is_playing: self.player.is_playing(),
            progress_step: (self.player.current_time() * PROGRESS_UPDATES_PER_SECOND) as u64,
            frame_address: self.player.frame().map(|frame| frame.address()),
        }
    }

    fn poll_on_next_frame(&mut self, window: &Window, cx: &Context<Self>) {
        if std::mem::replace(&mut self.is_polling, true) {
            return;
        }
        let view = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            view.update(cx, |view, cx| {
                view.is_polling = false;
                view.player.poll();
                if view.rendered_playback != Some(view.playback_snapshot()) {
                    cx.notify();
                } else if view.player.needs_animation_frame() {
                    view.poll_on_next_frame(window, cx);
                }
            })
            .ok();
        });
    }

    #[cfg(test)]
    pub(crate) fn replace_backend(
        &mut self,
        player: Box<dyn VideoBackend>,
        cx: &mut Context<Self>,
    ) {
        self.player = player;
        self.seek_preview = None;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn displayed_image(&self) -> Option<&Arc<RenderImage>> {
        self.displayed_image.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn player(&self) -> &dyn VideoBackend {
        self.player.as_ref()
    }

    pub(crate) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.player.is_playing() {
            self.player.pause();
        } else {
            self.player.play();
        }
        cx.notify();
    }

    pub(crate) fn preview_seek(&mut self, fraction: f32, cx: &mut Context<Self>) {
        self.seek_preview = Some(fraction.clamp(0.0, 1.0));
        cx.notify();
    }

    pub(crate) fn commit_seek(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let fraction = fraction.clamp(0.0, 1.0);
        if let Some(duration) = self.player.duration()
            && duration > 0.0
        {
            self.player.seek(f64::from(fraction) * duration);
        }
        self.seek_preview = None;
        cx.notify();
    }

    fn seek_bar(
        weak_view: WeakEntity<Self>,
        progress: f32,
        enabled: bool,
        track_color: Hsla,
        filled_color: Hsla,
        thumb_color: Hsla,
    ) -> impl IntoElement {
        let progress = progress.clamp(0.0, 1.0);
        canvas(
            |_bounds, _window, _cx| {},
            move |bounds, (), window, _cx| {
                let track_height = px(4.0);
                let track_origin = Point::new(
                    bounds.origin.x,
                    bounds.origin.y + (bounds.size.height - track_height) / 2.0,
                );
                let track_bounds =
                    Bounds::new(track_origin, Size::new(bounds.size.width, track_height));
                window.paint_quad(fill(track_bounds, track_color).corner_radii(px(2.0)));

                let filled_width = track_bounds.size.width * progress;
                if f32::from(filled_width) > 0.0 {
                    let filled_bounds = Bounds::new(
                        track_bounds.origin,
                        Size::new(filled_width, track_bounds.size.height),
                    );
                    window.paint_quad(fill(filled_bounds, filled_color).corner_radii(px(2.0)));
                }

                let thumb_size = px(12.0);
                let thumb_x = bounds.origin.x + (bounds.size.width - thumb_size) * progress;
                let thumb_y = bounds.origin.y + (bounds.size.height - thumb_size) / 2.0;
                let thumb_bounds = Bounds::new(
                    Point::new(thumb_x, thumb_y),
                    Size::new(thumb_size, thumb_size),
                );
                window.paint_quad(fill(thumb_bounds, thumb_color).corner_radii(px(6.0)));

                let down_view = weak_view.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _window, cx| {
                    if !enabled
                        || phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !bounds.contains(&event.position)
                    {
                        return;
                    }
                    let fraction = seek_fraction(bounds, event.position.x);
                    down_view
                        .update(cx, |view, cx| view.preview_seek(fraction, cx))
                        .log_err();
                    cx.stop_propagation();
                });

                let move_view = weak_view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                    if !enabled || phase != DispatchPhase::Bubble {
                        return;
                    }
                    let Some(entity) = move_view.upgrade() else {
                        return;
                    };
                    if entity.read(cx).seek_preview.is_none() {
                        return;
                    }
                    let fraction = seek_fraction(bounds, event.position.x);
                    move_view
                        .update(cx, |view, cx| view.preview_seek(fraction, cx))
                        .log_err();
                    cx.stop_propagation();
                });

                window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                    if !enabled
                        || phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                    {
                        return;
                    }
                    let Some(entity) = weak_view.upgrade() else {
                        return;
                    };
                    if entity.read(cx).seek_preview.is_none() {
                        return;
                    }
                    let fraction = seek_fraction(bounds, event.position.x);
                    weak_view
                        .update(cx, |view, cx| view.commit_seek(fraction, cx))
                        .log_err();
                    cx.stop_propagation();
                });
            },
        )
        .size_full()
    }

    fn render_frame(frame: VideoFrame) -> AnyElement {
        match frame {
            #[cfg(target_os = "macos")]
            VideoFrame::Surface(surface) => {
                let width = px(surface.get_width() as f32);
                let height = px(surface.get_height() as f32);
                gpui::surface(surface)
                    .object_fit(ObjectFit::Contain)
                    .size_full()
                    .max_w(width)
                    .max_h(height)
                    .into_any_element()
            }
            VideoFrame::Image(image) => img(image)
                .object_fit(ObjectFit::Contain)
                .max_w_full()
                .max_h_full()
                .into_any_element(),
        }
    }

    fn update_displayed_image(&mut self, frame: Option<&VideoFrame>, window: &mut Window) {
        let image = match frame {
            Some(VideoFrame::Image(image)) => Some(image.clone()),
            #[cfg(target_os = "macos")]
            Some(VideoFrame::Surface(_)) => None,
            None => None,
        };
        if image != self.displayed_image
            && let Some(previous_image) = std::mem::replace(&mut self.displayed_image, image)
        {
            // It is part of the presented scene until the next frame is drawn.
            window.on_next_frame(move |window, _cx| {
                window.drop_image(previous_image).log_err();
            });
        }
    }
}

fn seek_fraction(bounds: Bounds<Pixels>, x: Pixels) -> f32 {
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0)
}

pub(crate) fn format_time(seconds: f64) -> String {
    let total_seconds = if seconds.is_finite() && seconds > 0.0 {
        seconds.floor() as u64
    } else {
        0
    };
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl EventEmitter<MediaViewerEvent> for VideoView {}

impl Focusable for VideoView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for VideoView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.player.poll();
        if matches!(self.player.status(), PlaybackStatus::Failed(_))
            && let Some(fallback) = self.player.fallback()
        {
            self.player = fallback;
        }
        self.rendered_playback = Some(self.playback_snapshot());
        if self.player.needs_animation_frame() {
            self.poll_on_next_frame(window, cx);
        }

        let text_accent = cx.theme().colors().text_accent;
        let track_color = light_fill(0.18, cx);
        let thumb_color = if cx.theme().appearance().is_light() {
            text_accent
        } else {
            gpui::white()
        };
        let status = self.player.status();
        let frame = self.player.frame();
        // The player reports its state only when it is asked, which happens once per frame.
        let waiting = frame.is_none() && status == PlaybackStatus::Loading;
        self.loading.set_loading(waiting, cx);
        self.update_displayed_image(frame.as_ref(), window);
        let playing = self.player.is_playing();
        let ready = matches!(&status, PlaybackStatus::Ready);
        let duration = self.player.duration();
        let seek_enabled = ready && duration.is_some_and(|duration| duration > 0.0);
        let current_time = self.player.current_time();
        let progress = self.seek_preview.unwrap_or_else(|| {
            duration
                .filter(|duration| *duration > 0.0)
                .map_or(0.0, |duration| {
                    (current_time / duration).clamp(0.0, 1.0) as f32
                })
        });
        let display_time = self
            .seek_preview
            .and_then(|fraction| duration.map(|duration| duration * f64::from(fraction)))
            .unwrap_or(current_time);
        let time_text = match duration {
            Some(duration) => format!("{} / {}", format_time(display_time), format_time(duration)),
            None => format_time(display_time),
        };
        let local_path = self.source.abs_path(cx);
        let video_element = match status {
            PlaybackStatus::Failed(message) => v_flex()
                .size_full()
                .debug_selector(|| "video-error".into())
                .child(media_error_state(
                    SharedString::new_static("This video can’t be played here."),
                    message,
                    local_path,
                    ui::waiting_color(cx),
                    "video-open-with-system",
                    None,
                ))
                .into_any_element(),
            PlaybackStatus::Loading | PlaybackStatus::Ready => match frame {
                Some(frame) => Self::render_frame(frame),
                None => v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .when(self.loading.placeholder_visible(), |this| {
                        this.debug_selector(|| "video-loading".into()).child(
                            Label::new("Loading video…")
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                    })
                    .into_any_element(),
            },
        };
        let weak_view = cx.entity().downgrade();

        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .key_context("VideoView")
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .p(px(16.))
                    .child(video_element),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_none()
                    .h(px(48.))
                    .px(px(16.))
                    .gap(px(16.))
                    .items_center()
                    .child(
                        div().debug_selector(|| "video-play-pause".into()).child(
                            Button::new(
                                "video-play-pause-button",
                                if playing { "Pause" } else { "Play" },
                            )
                            .size(ButtonSize::Medium)
                            .style(ButtonStyle::Secondary)
                            .width(px(72.))
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx))),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(16.))
                            .flex()
                            .items_center()
                            .when(seek_enabled, |this| this.cursor_pointer())
                            .debug_selector(|| "video-seek".into())
                            .child(Self::seek_bar(
                                weak_view,
                                progress,
                                seek_enabled,
                                track_color,
                                text_accent,
                                thumb_color,
                            )),
                    )
                    .child(
                        div()
                            .w(px(88.))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .debug_selector(|| "video-time".into())
                            .child(
                                Label::new(time_text)
                                    .size(LabelSize::Small)
                                    .color(if ready { Color::Muted } else { Color::Disabled }),
                            ),
                    ),
            )
    }
}

impl Item for VideoView {
    type Event = MediaViewerEvent;

    fn tab_width_text(&self, detail: usize, cx: &App) -> Option<SharedString> {
        Some(self.tab_content_text(detail, cx))
    }

    fn tab_content_text(&self, detail: usize, cx: &App) -> SharedString {
        match &self.source {
            VideoSource::Item(item) => {
                let item = item.read(cx);
                file_tab_title(item.path(), item.abs_path(cx), detail, cx)
            }
            VideoSource::File(path) => crate::path_title(path),
        }
    }

    fn tab_icon(&self, _window: &Window, _cx: &App) -> Option<Icon> {
        Some(Icon::new(IconName::PlayOutlined).color(Color::Muted))
    }

    fn tab_tooltip_text(&self, cx: &App) -> Option<SharedString> {
        match &self.source {
            VideoSource::Item(item) => {
                let item = item.read(cx);
                Some(
                    item.abs_path(cx)
                        .map(|path| SharedString::from(path.display().to_string()))
                        .unwrap_or_else(|| {
                            item.path()
                                .path
                                .display(PathStyle::local())
                                .into_owned()
                                .into()
                        }),
                )
            }
            VideoSource::File(path) => Some(path.display().to_string().into()),
        }
    }

    fn tab_content(&self, params: TabContentParams, _window: &Window, cx: &App) -> AnyElement {
        let text = self.tab_content_text(params.detail.unwrap_or_default(), cx);
        let text = match params.max_title_len {
            Some(max_title_len) => util::truncate_and_trailoff(&text, max_title_len),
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
        if let VideoSource::Item(item) = &self.source {
            f(item.entity_id(), item.read(cx));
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
            VideoSource::Item(item) => {
                let item = item.clone();
                cx.new(|cx| Self::new(item, cx))
            }
            VideoSource::File(path) => {
                let path = path.clone();
                cx.new(|cx| Self::for_file(path, cx))
            }
        };
        Task::ready(Some(view))
    }

    fn deactivated(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.player.pause();
    }

    fn workspace_deactivated(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.player.pause();
    }

    fn show_toolbar(&self) -> bool {
        false
    }
}

impl ProjectItem for VideoView {
    type Item = VideoItem;

    fn for_project_item(
        _project: Entity<Project>,
        _pane: Option<&Pane>,
        item: Entity<VideoItem>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(item, cx)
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
