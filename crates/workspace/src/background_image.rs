#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1345 lines")
)]
use std::{
    io::Cursor,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Weak},
};

use anyhow::{Context as _, Result, bail};
use collections::{HashMap, HashSet};
use fs::{Fs, MTime};
use gpui::{
    App, AppContext as _, Context, PathPromptOptions, RenderImage, SharedString, SvgRenderer,
    Window, WindowId,
};
use image::{DynamicImage, ImageBuffer, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage};
use project::DirectoryLister;
use settings::{BackgroundImageAnchor, BackgroundImageFill, Settings as _, SettingsLocation};
use ui::{BackgroundImageLayers, BackgroundImagePaintLayer, BackgroundImageTarget};
use util::{paths::PathExt as _, rel_path::RelPath};

use crate::{
    BackgroundImageLayerSettings, BackgroundImageSettings, Workspace,
    notifications::{
        NotificationId, NotifyTaskExt as _, simple_message_notification::MessageNotification,
    },
};

gpui::actions!(
    workspace,
    [
        SelectBackgroundImage,
        SelectEmptyFrameBackgroundImage,
        ClearBackgroundImage,
    ]
);

const MAX_BACKGROUND_IMAGE_SIDE: u32 = 8192;
const MAX_DISPLAY_BACKING_SCALE_FACTOR: f32 = 2.0;
const MIN_TILED_BACKGROUND_IMAGE_SIDE: u32 = 256;
const BLURRED_BACKGROUND_IMAGE_DIVISOR: u32 = 4;
const BLUR_KERNEL_REACH_IN_SIGMAS: f32 = 4.0;
const BACKGROUND_IMAGE_TARGETS: [BackgroundImageTarget; 2] = [
    BackgroundImageTarget::EditorAndTools,
    BackgroundImageTarget::EmptyFrame,
];
const SVG_EXTENSION: &str = "svg";
const SUPPORTED_BACKGROUND_IMAGE_EXTENSIONS: &[&str] = &[
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "bmp",
    "tif",
    "tiff",
    "ico",
    "tga",
    "qoi",
    "pnm",
    "pbm",
    "pgm",
    "ppm",
    "hdr",
    "exr",
    "dds",
    "ff",
    SVG_EXTENSION,
];

type CoverTarget = (u32, u32);
type PremultipliedImage = ImageBuffer<Rgba<u16>, Vec<u16>>;

static DECODED_BACKGROUND_IMAGES: LazyLock<
    futures::lock::Mutex<HashMap<BackgroundImageKey, CachedBackgroundImage>>,
> = LazyLock::new(|| futures::lock::Mutex::new(HashMap::default()));

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct BackgroundImageKey {
    path: PathBuf,
    mtime: MTime,
    fill: BackgroundImageFill,
    flip_horizontal: bool,
    flip_vertical: bool,
    cover_target: Option<CoverTarget>,
}

impl BackgroundImageKey {
    fn new(
        layer: &BackgroundImageLayerSettings,
        mtime: MTime,
        cover_target: Option<CoverTarget>,
    ) -> Self {
        Self {
            path: layer.path.clone(),
            mtime,
            fill: layer.fill,
            flip_horizontal: layer.flip_horizontal,
            flip_vertical: layer.flip_vertical,
            cover_target,
        }
    }
}

struct DecodedBackgroundImage {
    image: Arc<RenderImage>,
    blurred: Arc<RenderImage>,
}

impl DecodedBackgroundImage {
    fn downgrade(&self) -> CachedBackgroundImage {
        CachedBackgroundImage {
            image: Arc::downgrade(&self.image),
            blurred: Arc::downgrade(&self.blurred),
        }
    }
}

struct CachedBackgroundImage {
    image: Weak<RenderImage>,
    blurred: Weak<RenderImage>,
}

impl CachedBackgroundImage {
    fn is_alive(&self) -> bool {
        self.image.strong_count() > 0 && self.blurred.strong_count() > 0
    }

    fn upgrade(&self) -> Option<DecodedBackgroundImage> {
        Some(DecodedBackgroundImage {
            image: self.image.upgrade()?,
            blurred: self.blurred.upgrade()?,
        })
    }
}

struct LoadedBackgroundImage {
    key: BackgroundImageKey,
    decoded: DecodedBackgroundImage,
}

enum BackgroundImageLoad {
    Unchanged,
    Loaded(LoadedBackgroundImage),
}

#[derive(Default)]
struct BackgroundImageTargetState {
    layer: Option<BackgroundImageLayerSettings>,
    loaded: Option<LoadedBackgroundImage>,
    load_task: Option<gpui::Task<()>>,
    notified_errors: HashSet<(PathBuf, String)>,
}

impl BackgroundImageTargetState {
    fn paint_layer(
        &self,
        published: Option<&BackgroundImagePaintLayer>,
    ) -> Option<BackgroundImagePaintLayer> {
        let layer = self.layer.as_ref().filter(|layer| layer.opacity > 0)?;
        let Some(loaded) = self.loaded.as_ref() else {
            return published.filter(|_| self.awaits_image()).cloned();
        };
        Some(BackgroundImagePaintLayer {
            image: loaded.decoded.image.clone(),
            blurred: loaded.decoded.blurred.clone(),
            opacity: layer.opacity as f32 / settings::BackgroundImageOpacity::MAX as f32,
            mode: background_image_mode(layer.fill),
            alignment: background_image_alignment(layer.anchor),
        })
    }

    fn awaits_image(&self) -> bool {
        self.loaded.is_none() && self.load_task.is_some()
    }
}

#[derive(Default)]
pub(crate) struct BackgroundImageState {
    editor_and_tools: BackgroundImageTargetState,
    empty_frame: BackgroundImageTargetState,
    settings: Option<BackgroundImageSettings>,
    published_window: Option<WindowId>,
}

impl BackgroundImageState {
    fn target_mut(&mut self, target: BackgroundImageTarget) -> &mut BackgroundImageTargetState {
        match target {
            BackgroundImageTarget::EditorAndTools => &mut self.editor_and_tools,
            BackgroundImageTarget::EmptyFrame => &mut self.empty_frame,
        }
    }

    fn window_images(&self, published: &ui::WindowBackgroundImages) -> ui::WindowBackgroundImages {
        if self.settings.is_none() {
            return published.clone();
        }
        ui::WindowBackgroundImages {
            editor_and_tools: self
                .editor_and_tools
                .paint_layer(published.editor_and_tools.as_ref()),
            empty_frame: self.empty_frame.paint_layer(published.empty_frame.as_ref()),
        }
    }

    fn awaits_images(&self) -> bool {
        self.settings.is_none()
            || self.editor_and_tools.awaits_image()
            || self.empty_frame.awaits_image()
    }

    fn take_images(&mut self) -> Vec<DecodedBackgroundImage> {
        [&mut self.editor_and_tools, &mut self.empty_frame]
            .into_iter()
            .filter_map(|state| {
                state.load_task = None;
                state.loaded.take()
            })
            .map(|loaded| loaded.decoded)
            .collect()
    }
}

impl Workspace {
    pub(crate) fn refresh_background_images(
        &mut self,
        reload: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = self.resolve_background_image_settings(cx);
        if !reload && self.background_image.settings.as_ref() == Some(&settings) {
            return;
        }
        let mut retired_images = Vec::new();
        for target in BACKGROUND_IMAGE_TARGETS {
            let layer = background_image_layer_settings(&settings, target).cloned();
            let retired_image = self.refresh_background_image_target(target, layer, window, cx);
            retired_images.extend(retired_image);
        }
        self.background_image.settings = Some(settings);
        self.publish_background_images(window, cx);
        for image in retired_images {
            drop_unshared_background_image(image, Some(&mut *window), cx);
        }
    }

    pub(crate) fn publish_background_images(&mut self, window: &mut Window, cx: &mut App) {
        if !self.owns_window_chrome() {
            return;
        }
        let window_id = window.window_handle().window_id();
        self.background_image.published_window = Some(window_id);
        let published = BackgroundImageLayers::window(window_id, cx)
            .cloned()
            .unwrap_or_default();
        let images = self.background_image.window_images(&published);
        drop(published);
        replace_background_images(images, window, cx);
    }

    pub(crate) fn release_background_images(&mut self, cx: &mut App) {
        let owns_window_chrome = self.owns_window_chrome();
        let awaits_images = self.background_image.awaits_images();
        let images = self.background_image.take_images();
        let mut removed = None;
        if let Some(window_id) = self.background_image.published_window.take()
            && owns_window_chrome
        {
            let shows_images_of_this_workspace = awaits_images
                || BackgroundImageLayers::window(window_id, cx)
                    .is_some_and(|published| holds_any_image(published, &images));
            if shows_images_of_this_workspace {
                removed = BackgroundImageLayers::remove_window(window_id, cx);
            }
        }
        let removed = removed.into_iter().flat_map(published_background_images);
        for image in images.into_iter().chain(removed) {
            drop_unshared_background_image(image, None, cx);
        }
    }

    pub(crate) fn select_background_image(
        &mut self,
        _: &SelectBackgroundImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_for_background_image(BackgroundImageTarget::EditorAndTools, window, cx);
    }

    pub(crate) fn select_empty_frame_background_image(
        &mut self,
        _: &SelectEmptyFrameBackgroundImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_for_background_image(BackgroundImageTarget::EmptyFrame, window, cx);
    }

    pub(crate) fn clear_background_image(
        &mut self,
        _: &ClearBackgroundImage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        settings::update_settings_file(self.app_state.fs.clone(), cx, |settings, _| {
            let background_image = settings.project.background_image.get_or_insert_default();
            let editor_and_tools = background_image.editor_and_tools.get_or_insert_default();
            editor_and_tools.path = Some(String::new());
            background_image.empty_frame.get_or_insert_default().path = Some(String::new());
        });
    }

    fn prompt_for_background_image(
        &mut self,
        target: BackgroundImageTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fs = self.app_state.fs.clone();
        let paths = self.prompt_for_open_path(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(SharedString::new_static("Select Background Image")),
            },
            DirectoryLister::Local(self.project.clone(), fs.clone()),
            window,
            cx,
        );
        cx.spawn_in(window, async move |_, cx| {
            let Some(path) = paths.await?.and_then(|paths| paths.into_iter().next()) else {
                return anyhow::Ok(());
            };
            if !is_supported_background_image(&path) {
                bail!("Unsupported background image format: {}", path.display());
            }
            let compacted_path = path.compact().to_string_lossy().into_owned();
            cx.update(|_, cx| {
                settings::update_settings_file(fs, cx, move |settings, _| {
                    let background_image =
                        settings.project.background_image.get_or_insert_default();
                    let layer = match target {
                        BackgroundImageTarget::EditorAndTools => {
                            background_image.editor_and_tools.get_or_insert_default()
                        }
                        BackgroundImageTarget::EmptyFrame => {
                            background_image.empty_frame.get_or_insert_default()
                        }
                    };
                    layer.path = Some(compacted_path);
                });
            })?;
            anyhow::Ok(())
        })
        .detach_and_notify_err(self.weak_self.clone(), window, cx);
    }

    fn resolve_background_image_settings(&self, cx: &App) -> BackgroundImageSettings {
        let worktree_id = self
            .project
            .read(cx)
            .visible_worktrees(cx)
            .next()
            .map(|worktree| worktree.read(cx).id());
        let location = worktree_id.map(|worktree_id| SettingsLocation {
            worktree_id,
            path: RelPath::empty(),
        });
        BackgroundImageSettings::get(location, cx).clone()
    }

    fn refresh_background_image_target(
        &mut self,
        target: BackgroundImageTarget,
        layer: Option<BackgroundImageLayerSettings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<DecodedBackgroundImage> {
        let fs = self.app_state.fs.clone();
        let state = self.background_image.target_mut(target);
        state.layer = layer.clone();
        let Some(layer) = layer.filter(|layer| layer.opacity > 0) else {
            state.load_task = None;
            return state.loaded.take().map(|loaded| loaded.decoded);
        };
        let cached_key = state.loaded.as_ref().map(|loaded| loaded.key.clone());
        let cover_target = if layer.fill == BackgroundImageFill::Scale {
            scale_cover_target(window, cx)
        } else {
            None
        };
        let load = cx.background_spawn(load_background_image(
            fs,
            cx.svg_renderer(),
            layer.clone(),
            cached_key,
            cover_target,
        ));
        state.load_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = load.await;
            this.update_in(cx, |this, window, cx| {
                this.finish_background_image_load(target, layer, result, window, cx);
            })
            .ok();
        }));
        None
    }

    fn finish_background_image_load(
        &mut self,
        target: BackgroundImageTarget,
        layer: BackgroundImageLayerSettings,
        result: Result<BackgroundImageLoad>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.background_image.target_mut(target);
        state.load_task = None;
        let (retired_image, error_message) = match result {
            Ok(BackgroundImageLoad::Unchanged) => (None, None),
            Ok(BackgroundImageLoad::Loaded(loaded)) => (state.loaded.replace(loaded), None),
            Err(error) => {
                let message = format!("{error:#}");
                log::error!(
                    "Failed to load background image {}: {message}",
                    layer.path.display()
                );
                let is_new_error = state.notified_errors.insert((layer.path, message.clone()));
                (state.loaded.take(), is_new_error.then_some(message))
            }
        };
        self.publish_background_images(window, cx);
        if let Some(retired_image) = retired_image {
            drop_unshared_background_image(retired_image.decoded, Some(window), cx);
        }
        if let Some(message) = error_message {
            self.show_notification(background_image_notification_id(target), cx, |cx| {
                cx.new(|cx| MessageNotification::from_workspace_error(message, cx))
            });
        }
    }
}

fn background_image_layer_settings(
    settings: &BackgroundImageSettings,
    target: BackgroundImageTarget,
) -> Option<&BackgroundImageLayerSettings> {
    match target {
        BackgroundImageTarget::EditorAndTools => settings.editor_and_tools.as_ref(),
        BackgroundImageTarget::EmptyFrame => settings.empty_frame.as_ref(),
    }
}

fn background_image_notification_id(target: BackgroundImageTarget) -> NotificationId {
    match target {
        BackgroundImageTarget::EditorAndTools => {
            NotificationId::composite::<BackgroundImageState>("editor-and-tools")
        }
        BackgroundImageTarget::EmptyFrame => {
            NotificationId::composite::<BackgroundImageState>("empty-frame")
        }
    }
}

pub const PICTURE_STRENGTH_UNDER_TEXT: f32 = 0.7;

pub fn show_background_images_of(source: WindowId, window: &mut Window, cx: &mut App) {
    let mut images = BackgroundImageLayers::window(source, cx)
        .cloned()
        .unwrap_or_default();
    if let Some(picture) = &mut images.editor_and_tools {
        picture.image = picture.blurred.clone();
        picture.opacity *= PICTURE_STRENGTH_UNDER_TEXT;
    }
    replace_background_images(images, window, cx);
}

pub fn release_background_images_of(window_id: WindowId, cx: &mut App) {
    let Some(published) = BackgroundImageLayers::remove_window(window_id, cx) else {
        return;
    };
    for image in published_background_images(published) {
        drop_unshared_background_image(image, None, cx);
    }
}

fn replace_background_images(
    images: ui::WindowBackgroundImages,
    window: &mut Window,
    cx: &mut App,
) {
    let window_id = window.window_handle().window_id();
    let published = BackgroundImageLayers::window(window_id, cx)
        .cloned()
        .unwrap_or_default();
    if published == images {
        return;
    }
    BackgroundImageLayers::set_window(window_id, images, cx);
    for image in published_background_images(published) {
        drop_unshared_background_image(image, Some(&mut *window), cx);
    }
    window.refresh();
}

fn holds_any_image(
    published: &ui::WindowBackgroundImages,
    images: &[DecodedBackgroundImage],
) -> bool {
    BACKGROUND_IMAGE_TARGETS
        .into_iter()
        .filter_map(|target| published.layer(target))
        .any(|layer| {
            images
                .iter()
                .any(|decoded| Arc::ptr_eq(&decoded.image, &layer.image))
        })
}

fn published_background_images(
    published: ui::WindowBackgroundImages,
) -> impl Iterator<Item = DecodedBackgroundImage> {
    [published.editor_and_tools, published.empty_frame]
        .into_iter()
        .flatten()
        .map(|layer| DecodedBackgroundImage {
            image: layer.image,
            blurred: layer.blurred,
        })
}

fn drop_unshared_background_image(
    decoded: DecodedBackgroundImage,
    mut window: Option<&mut Window>,
    cx: &mut App,
) {
    for image in [decoded.image, decoded.blurred] {
        if Arc::strong_count(&image) == 1 {
            cx.drop_image(image, window.as_deref_mut());
        }
    }
}

fn scale_cover_target(window: &Window, cx: &App) -> Option<CoverTarget> {
    let viewport_size = window.viewport_size();
    let window_scale_factor = window.scale_factor();
    let mut width = f32::from(viewport_size.width) * window_scale_factor;
    let mut height = f32::from(viewport_size.height) * window_scale_factor;
    for display in cx.displays() {
        let display_size = display.bounds().size;
        width = width.max(f32::from(display_size.width) * MAX_DISPLAY_BACKING_SCALE_FACTOR);
        height = height.max(f32::from(display_size.height) * MAX_DISPLAY_BACKING_SCALE_FACTOR);
    }
    Some((pixel_count(width)?, pixel_count(height)?))
}

fn pixel_count(value: f32) -> Option<u32> {
    if !value.is_finite() || value < 1.0 {
        return None;
    }
    Some(value.ceil() as u32)
}

fn cover_dimensions(source: (u32, u32), target: CoverTarget) -> Option<(u32, u32)> {
    let (source_width, source_height) = source;
    let (target_width, target_height) = target;
    if source_width == 0 || source_height == 0 || target_width == 0 || target_height == 0 {
        return None;
    }
    let width_driven = u64::from(target_width) * u64::from(source_height)
        >= u64::from(target_height) * u64::from(source_width);
    let (width, height) = if width_driven {
        if target_width >= source_width {
            return None;
        }
        let height =
            (u64::from(source_height) * u64::from(target_width)).div_ceil(u64::from(source_width));
        (u64::from(target_width), height)
    } else {
        if target_height >= source_height {
            return None;
        }
        let width =
            (u64::from(source_width) * u64::from(target_height)).div_ceil(u64::from(source_height));
        (width, u64::from(target_height))
    };
    Some((
        u32::try_from(width).ok()?.max(1),
        u32::try_from(height).ok()?.max(1),
    ))
}

fn background_image_mode(fill: BackgroundImageFill) -> ui::BackgroundImageMode {
    match fill {
        BackgroundImageFill::Plain => ui::BackgroundImageMode::Plain,
        BackgroundImageFill::Scale => ui::BackgroundImageMode::Scale,
        BackgroundImageFill::Tile => ui::BackgroundImageMode::Tile,
    }
}

fn background_image_alignment(anchor: BackgroundImageAnchor) -> ui::BackgroundImageAlignment {
    match anchor {
        BackgroundImageAnchor::TopLeft => ui::BackgroundImageAlignment::TopLeft,
        BackgroundImageAnchor::TopCenter => ui::BackgroundImageAlignment::TopCenter,
        BackgroundImageAnchor::TopRight => ui::BackgroundImageAlignment::TopRight,
        BackgroundImageAnchor::CenterLeft => ui::BackgroundImageAlignment::CenterLeft,
        BackgroundImageAnchor::Center => ui::BackgroundImageAlignment::Center,
        BackgroundImageAnchor::CenterRight => ui::BackgroundImageAlignment::CenterRight,
        BackgroundImageAnchor::BottomLeft => ui::BackgroundImageAlignment::BottomLeft,
        BackgroundImageAnchor::BottomCenter => ui::BackgroundImageAlignment::BottomCenter,
        BackgroundImageAnchor::BottomRight => ui::BackgroundImageAlignment::BottomRight,
    }
}

fn validate_background_image_path(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        bail!("Background image path must be absolute: {}", path.display());
    }
    Ok(())
}

fn is_supported_background_image(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
        return false;
    };
    SUPPORTED_BACKGROUND_IMAGE_EXTENSIONS
        .iter()
        .any(|supported| extension.eq_ignore_ascii_case(supported))
}

fn is_svg_background_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(SVG_EXTENSION))
}

async fn load_background_image(
    fs: Arc<dyn Fs>,
    svg_renderer: SvgRenderer,
    layer: BackgroundImageLayerSettings,
    cached_key: Option<BackgroundImageKey>,
    cover_target: Option<CoverTarget>,
) -> Result<BackgroundImageLoad> {
    validate_background_image_path(&layer.path)?;
    let metadata = fs
        .metadata(&layer.path)
        .await
        .with_context(|| format!("Failed to read background image {}", layer.path.display()))?
        .with_context(|| format!("Background image not found: {}", layer.path.display()))?;
    if metadata.is_dir {
        bail!("Background image is a directory: {}", layer.path.display());
    }
    let key = BackgroundImageKey::new(&layer, metadata.mtime, cover_target);
    if cached_key.as_ref() == Some(&key) {
        return Ok(BackgroundImageLoad::Unchanged);
    }
    let mut decoded_images = DECODED_BACKGROUND_IMAGES.lock().await;
    decoded_images.retain(|_, cached| cached.is_alive());
    if let Some(decoded) = decoded_images
        .get(&key)
        .and_then(CachedBackgroundImage::upgrade)
    {
        return Ok(BackgroundImageLoad::Loaded(LoadedBackgroundImage {
            key,
            decoded,
        }));
    }
    let bytes = fs
        .load_bytes(&layer.path)
        .await
        .with_context(|| format!("Failed to read background image {}", layer.path.display()))?;
    let decoded = decode_background_image(&bytes, &layer, cover_target, &svg_renderer)
        .with_context(|| format!("Failed to decode background image {}", layer.path.display()))?;
    decoded_images.insert(key.clone(), decoded.downgrade());
    Ok(BackgroundImageLoad::Loaded(LoadedBackgroundImage {
        key,
        decoded,
    }))
}

fn decode_background_image(
    bytes: &[u8],
    layer: &BackgroundImageLayerSettings,
    cover_target: Option<CoverTarget>,
    svg_renderer: &SvgRenderer,
) -> Result<DecodedBackgroundImage> {
    let mut image = if is_svg_background_image(&layer.path) {
        rasterize_svg(bytes, svg_renderer)?
    } else {
        decode_raster_image(bytes, &layer.path)?
    };
    if image.width() == 0 || image.height() == 0 {
        bail!("image has no pixels");
    }
    let cover = cover_target
        .filter(|_| layer.fill == BackgroundImageFill::Scale)
        .and_then(|target| cover_dimensions((image.width(), image.height()), target))
        .filter(|&(width, height)| width.max(height) <= MAX_BACKGROUND_IMAGE_SIDE);
    if let Some((width, height)) = cover {
        image = image.resize_exact(width, height, image::imageops::FilterType::Triangle);
    } else if image.width().max(image.height()) > MAX_BACKGROUND_IMAGE_SIDE {
        image = image.resize(
            MAX_BACKGROUND_IMAGE_SIDE,
            MAX_BACKGROUND_IMAGE_SIDE,
            image::imageops::FilterType::Triangle,
        );
    }
    if layer.flip_horizontal {
        image = image.fliph();
    }
    if layer.flip_vertical {
        image = image.flipv();
    }
    let mut buffer = image.into_rgba8();
    if layer.fill == BackgroundImageFill::Tile {
        buffer = expand_for_tiling(buffer);
    }
    let blurred = blur_background_image(&buffer, layer.fill, cover_target);
    Ok(DecodedBackgroundImage {
        image: render_image(buffer),
        blurred: render_image(blurred),
    })
}

fn render_image(mut buffer: RgbaImage) -> Arc<RenderImage> {
    for pixel in buffer.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

fn blur_background_image(
    source: &RgbaImage,
    fill: BackgroundImageFill,
    cover_target: Option<CoverTarget>,
) -> RgbaImage {
    let logical_sigma = f32::from(ui::GLASS_BLUR_RADIUS) / 2.0;
    let sigma = logical_sigma
        * image_pixels_per_logical_pixel(source.dimensions(), fill, cover_target)
        / BLURRED_BACKGROUND_IMAGE_DIVISOR as f32;
    let downsampled = downsample_premultiplied(source);
    let blurred = match fill {
        BackgroundImageFill::Tile => blur_wrapping_around(&downsampled, sigma),
        BackgroundImageFill::Plain | BackgroundImageFill::Scale => {
            image::imageops::blur(&downsampled, sigma)
        }
    };
    unpremultiply(&blurred)
}

fn image_pixels_per_logical_pixel(
    (width, height): (u32, u32),
    fill: BackgroundImageFill,
    cover_target: Option<CoverTarget>,
) -> f32 {
    match fill {
        BackgroundImageFill::Plain | BackgroundImageFill::Tile => 1.0,
        BackgroundImageFill::Scale => {
            let cover_scale = cover_target.map_or(1.0, |(target_width, target_height)| {
                (target_width as f32 / width as f32).max(target_height as f32 / height as f32)
            });
            MAX_DISPLAY_BACKING_SCALE_FACTOR / cover_scale
        }
    }
}

fn downsample_premultiplied(source: &RgbaImage) -> PremultipliedImage {
    let (width, height) = source.dimensions();
    let downsampled_width = width.div_ceil(BLURRED_BACKGROUND_IMAGE_DIVISOR);
    let downsampled_height = height.div_ceil(BLURRED_BACKGROUND_IMAGE_DIVISOR);
    let row_length = width as usize * 4;
    ImageBuffer::from_fn(downsampled_width, downsampled_height, |x, y| {
        let columns = source_span(x, downsampled_width, width);
        let rows = source_span(y, downsampled_height, height);
        let count = (columns.len() * rows.len()) as u64;
        let mut sums = [0u64; 4];
        let block_rows = &source.as_raw()[rows.start * row_length..rows.end * row_length];
        for row in block_rows.chunks_exact(row_length) {
            for pixel in row[columns.start * 4..columns.end * 4].chunks_exact(4) {
                let alpha = u64::from(pixel[3]);
                for (sum, channel) in sums.iter_mut().zip(&pixel[..3]) {
                    *sum += u64::from(*channel) * alpha;
                }
                sums[3] += alpha * u64::from(u8::MAX);
            }
        }
        Rgba(sums.map(|sum| u16::try_from((sum + count / 2) / count).unwrap_or(u16::MAX)))
    })
}

fn source_span(index: u32, count: u32, length: u32) -> Range<usize> {
    let boundary = |index: u32| (u64::from(index) * u64::from(length) / u64::from(count)) as usize;
    boundary(index)..boundary(index + 1)
}

fn blur_wrapping_around(source: &PremultipliedImage, sigma: f32) -> PremultipliedImage {
    let (width, height) = source.dimensions();
    let margin = (sigma * BLUR_KERNEL_REACH_IN_SIGMAS).ceil() as u32;
    let wrap = |position: u32, length: u32| (position + length - margin % length) % length;
    let surrounded = ImageBuffer::from_fn(width + 2 * margin, height + 2 * margin, |x, y| {
        *source.get_pixel(wrap(x, width), wrap(y, height))
    });
    let blurred = image::imageops::blur(&surrounded, sigma);
    image::imageops::crop_imm(&blurred, margin, margin, width, height).to_image()
}

fn unpremultiply(source: &PremultipliedImage) -> RgbaImage {
    RgbaImage::from_fn(source.width(), source.height(), |x, y| {
        let [red, green, blue, alpha] = source.get_pixel(x, y).0.map(u32::from);
        if alpha == 0 {
            return Rgba([0; 4]);
        }
        let straight = |premultiplied: u32| {
            let color = (premultiplied * u32::from(u8::MAX) + alpha / 2) / alpha;
            u8::try_from(color).unwrap_or(u8::MAX)
        };
        let coverage = (alpha + u32::from(u8::MAX) / 2) / u32::from(u8::MAX);
        Rgba([
            straight(red),
            straight(green),
            straight(blue),
            u8::try_from(coverage).unwrap_or(u8::MAX),
        ])
    })
}

fn decode_raster_image(bytes: &[u8], path: &Path) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .context("reading image format")?;
    if reader.format().is_none()
        && let Ok(format) = ImageFormat::from_path(path)
    {
        reader.set_format(format);
    }
    let decoder = reader.into_decoder().context("creating image decoder")?;
    decode_oriented_image(decoder)
}

fn rasterize_svg(bytes: &[u8], svg_renderer: &SvgRenderer) -> Result<DynamicImage> {
    // render_single_frame multiplies the scale by SMOOTH_SVG_SCALE_FACTOR. Dividing it out
    // rasterizes the SVG at its own size, like WebStorm's SVGLoader.load(stream, 1).
    let rendered = svg_renderer
        .render_single_frame(bytes, 1. / gpui::SMOOTH_SVG_SCALE_FACTOR)
        .context("rendering SVG")?;
    let rendered_size = rendered.size(0);
    let width = u32::try_from(rendered_size.width.0).context("reading SVG width")?;
    let height = u32::try_from(rendered_size.height.0).context("reading SVG height")?;
    let mut pixels = rendered
        .as_bytes(0)
        .context("SVG rendered no pixels")?
        .to_vec();
    // The renderer returns BGRA; the rest of the pipeline works on RGBA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let buffer = RgbaImage::from_raw(width, height, pixels).context("reading SVG pixels")?;
    Ok(DynamicImage::ImageRgba8(buffer))
}

fn decode_oriented_image(mut decoder: impl ImageDecoder) -> Result<DynamicImage> {
    let orientation = decoder.orientation().context("reading orientation")?;
    let mut image = DynamicImage::from_decoder(decoder).context("decoding image")?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn expand_for_tiling(buffer: RgbaImage) -> RgbaImage {
    let (width, height) = buffer.dimensions();
    let expanded_width = tiled_length(width);
    let expanded_height = tiled_length(height);
    if expanded_width == width && expanded_height == height {
        return buffer;
    }
    RgbaImage::from_fn(expanded_width, expanded_height, |x, y| {
        *buffer.get_pixel(x % width, y % height)
    })
}

fn tiled_length(length: u32) -> u32 {
    if length == 0 || length >= MIN_TILED_BACKGROUND_IMAGE_SIDE {
        return length;
    }
    // An odd repeat count keeps one original tile in the middle of the expanded image, so a
    // centred anchor still centres one tile, as in WebStorm.
    let repeat = MIN_TILED_BACKGROUND_IMAGE_SIDE.div_ceil(length);
    length * (repeat | 1)
}

#[cfg(test)]
mod tests {
    use std::{
        io::Cursor,
        path::{Path, PathBuf},
        sync::Arc,
    };

    use gpui::{App, DevicePixels, RenderImage, Size, SvgRenderer};
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
    use settings::{
        BackgroundImageAnchor, BackgroundImageFill, LocalSettingsKind, LocalSettingsPath,
        Settings as _, SettingsLocation, SettingsStore, WorktreeId,
    };
    use util::rel_path::RelPath;

    use super::{
        cover_dimensions, decode_background_image, is_supported_background_image,
        validate_background_image_path,
    };
    use crate::{BackgroundImageLayerSettings, BackgroundImageSettings};

    fn svg_renderer() -> SvgRenderer {
        SvgRenderer::new(Arc::new(()))
    }

    fn layer_settings(
        opacity: u32,
        fill: BackgroundImageFill,
        flip_horizontal: bool,
    ) -> BackgroundImageLayerSettings {
        BackgroundImageLayerSettings {
            path: util::paths::home_dir().join("background.png"),
            opacity,
            fill,
            anchor: BackgroundImageAnchor::Center,
            flip_horizontal,
            flip_vertical: false,
        }
    }

    fn layer_path(layer: &BackgroundImageLayerSettings) -> PathBuf {
        layer.path.clone()
    }

    fn pixel(image: &RenderImage, x: usize, y: usize) -> [u8; 4] {
        let width = image.size(0).width.0 as usize;
        let start = (y * width + x) * 4;
        let bytes = image.as_bytes(0).expect("the image should have one frame");
        std::array::from_fn(|channel| bytes[start + channel])
    }

    fn encode_png(source: RgbaImage) -> Vec<u8> {
        let image = DynamicImage::ImageRgba8(source);
        let mut bytes = Vec::new();
        let mut cursor = Cursor::new(&mut bytes);
        let result = image.write_to(&mut cursor, ImageFormat::Png);
        assert!(result.is_ok(), "encoding the test image should succeed");
        bytes
    }

    #[gpui::test]
    fn test_background_image_settings_without_path_are_disabled(cx: &mut App) {
        let mut store = SettingsStore::test(cx);
        assert_eq!(
            store.get::<BackgroundImageSettings>(None),
            &BackgroundImageSettings::default()
        );

        let result = store.set_user_settings(
            r#"{
                "background_image": {
                    "editor_and_tools": { "path": "   ", "opacity": 40 },
                    "empty_frame": { "opacity": 40 }
                }
            }"#,
            cx,
        );
        assert!(result.result().is_ok());
        assert_eq!(
            store.get::<BackgroundImageSettings>(None),
            &BackgroundImageSettings::default()
        );
    }

    #[gpui::test]
    fn test_background_image_settings_expand_home_and_clamp_opacity(cx: &mut App) {
        let mut store = SettingsStore::test(cx);
        let result = store.set_user_settings(
            r#"{
                "background_image": {
                    "editor_and_tools": {
                        "path": "~/Pictures/background.png",
                        "opacity": 250,
                        "fill": "tile",
                        "flip_vertical": true
                    }
                }
            }"#,
            cx,
        );
        assert!(result.result().is_ok());

        let home_dir = util::paths::home_dir();
        let settings = store.get::<BackgroundImageSettings>(None);
        assert_eq!(
            settings.editor_and_tools,
            Some(BackgroundImageLayerSettings {
                path: home_dir.join("Pictures").join("background.png"),
                opacity: 100,
                fill: BackgroundImageFill::Tile,
                anchor: BackgroundImageAnchor::Center,
                flip_horizontal: false,
                flip_vertical: true,
            })
        );
        assert_eq!(settings.empty_frame, None);
    }

    #[gpui::test]
    fn test_background_image_project_settings_override_user_settings(cx: &mut App) {
        let mut store = SettingsStore::test(cx);
        let worktree_id = WorktreeId::from_usize(1);
        let user_result = store.set_user_settings(
            r#"{ "background_image": { "editor_and_tools": { "path": "~/user.png" } } }"#,
            cx,
        );
        assert!(user_result.result().is_ok());
        let project_settings =
            r#"{ "background_image": { "editor_and_tools": { "path": "~/project.png" } } }"#;
        let project_result = store.set_local_settings(
            worktree_id,
            LocalSettingsPath::InWorktree(RelPath::empty().into()),
            LocalSettingsKind::Settings,
            Some(project_settings),
            cx,
        );
        assert!(project_result.is_ok());
        cx.set_global(store);

        let home_dir = util::paths::home_dir();
        let location = SettingsLocation {
            worktree_id,
            path: RelPath::empty(),
        };
        let project = BackgroundImageSettings::get(Some(location), cx);
        let project_path = project.editor_and_tools.as_ref().map(layer_path);
        assert_eq!(project_path, Some(home_dir.join("project.png")));

        let user = BackgroundImageSettings::get_global(cx);
        let user_path = user.editor_and_tools.as_ref().map(layer_path);
        assert_eq!(user_path, Some(home_dir.join("user.png")));
    }

    #[test]
    fn test_background_image_relative_path_is_rejected() {
        let relative = validate_background_image_path(Path::new("images/background.png"));
        assert!(relative.is_err());

        let absolute_path = util::paths::home_dir().join("background.png");
        assert!(validate_background_image_path(&absolute_path).is_ok());
    }

    #[test]
    fn test_background_image_blurred_is_a_quarter_and_spreads_edges_without_bleeding_colors() {
        let source = RgbaImage::from_fn(80, 40, |x, _| {
            if x < 40 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 255, 0, 0])
            }
        });
        let decoded = decode_background_image(
            &encode_png(source),
            &layer_settings(100, BackgroundImageFill::Plain, false),
            None,
            &svg_renderer(),
        )
        .expect("the test image should decode");

        assert_eq!(
            decoded.blurred.size(0),
            Size {
                width: DevicePixels(20),
                height: DevicePixels(10),
            }
        );
        assert_eq!(pixel(&decoded.blurred, 0, 5), [0, 0, 255, 255]);
        assert_eq!(pixel(&decoded.blurred, 19, 5)[3], 0);
        let inside = pixel(&decoded.blurred, 7, 5);
        let outside = pixel(&decoded.blurred, 12, 5);
        assert!(
            (160..255).contains(&inside[3]) && (1..96).contains(&outside[3]),
            "the edge spreads to both sides, got {inside:?} and {outside:?}"
        );
        assert_eq!(&inside[..3], [0, 0, 255]);
        assert_eq!(
            &outside[..3],
            [0, 0, 255],
            "the colour of fully transparent pixels takes no part in the blur"
        );
    }

    #[test]
    fn test_background_image_tile_blur_wraps_around_the_edges() {
        let source = RgbaImage::from_fn(320, 320, |x, _| {
            if x < 160 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let decoded = decode_background_image(
            &encode_png(source),
            &layer_settings(100, BackgroundImageFill::Tile, false),
            None,
            &svg_renderer(),
        )
        .expect("the test image should decode");

        let first = pixel(&decoded.blurred, 0, 40)[0];
        let last = pixel(&decoded.blurred, 79, 40)[0];
        assert!(
            first > 60 && last < 195 && first.abs_diff(last) < 60,
            "opposite edges of a tile continue into each other, got {first} and {last}"
        );
    }

    #[test]
    fn test_background_image_decode_flips_and_keeps_alpha() {
        let mut source = RgbaImage::new(2, 1);
        source.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        source.put_pixel(1, 0, Rgba([0, 255, 0, 200]));
        let decoded = decode_background_image(
            &encode_png(source),
            &layer_settings(50, BackgroundImageFill::Scale, true),
            None,
            &svg_renderer(),
        );

        let bytes = decoded
            .as_ref()
            .ok()
            .and_then(|decoded| decoded.image.as_bytes(0).map(<[u8]>::to_vec));
        assert_eq!(bytes, Some(vec![0, 255, 0, 200, 0, 0, 255, 255]));
    }

    #[test]
    fn test_background_image_decode_rasterizes_svg_at_its_own_size() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2" shape-rendering="crispEdges">
            <rect width="4" height="2" fill="#ff0000"/>
        </svg>"##;
        let layer = BackgroundImageLayerSettings {
            path: util::paths::home_dir().join("background.svg"),
            ..layer_settings(50, BackgroundImageFill::Plain, false)
        };

        let decoded = decode_background_image(svg, &layer, None, &svg_renderer());
        let image = decoded.as_ref().ok().map(|decoded| &decoded.image);
        assert_eq!(
            image.map(|image| image.size(0)),
            Some(Size {
                width: DevicePixels(4),
                height: DevicePixels(2),
            }),
            "an SVG is rasterized at its own size, like WebStorm's SVGLoader.load(stream, 1)"
        );
        let first_pixel = image
            .and_then(|image| image.as_bytes(0))
            .and_then(|bytes| bytes.get(..4))
            .map(<[u8]>::to_vec);
        assert_eq!(
            first_pixel,
            Some(vec![0, 0, 255, 255]),
            "the SVG goes through the same BGRA conversion as raster images"
        );
    }

    #[test]
    fn test_background_image_svg_files_can_be_chosen() {
        assert!(is_supported_background_image(Path::new(
            "/Users/me/Pictures/logo.svg"
        )));
        assert!(is_supported_background_image(Path::new(
            "/Users/me/Pictures/logo.SVG"
        )));
        assert!(is_supported_background_image(Path::new(
            "/Users/me/Pictures/photo.png"
        )));
        assert!(!is_supported_background_image(Path::new(
            "/Users/me/Pictures/notes.txt"
        )));
    }

    #[test]
    fn test_background_image_tile_expansion_reaches_minimum_side_with_an_odd_repeat_count() {
        let bytes = encode_png(RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255])));

        let tiled = decode_background_image(
            &bytes,
            &layer_settings(100, BackgroundImageFill::Tile, false),
            None,
            &svg_renderer(),
        );
        assert_eq!(
            tiled.as_ref().ok().map(|decoded| decoded.image.size(0)),
            Some(Size {
                width: DevicePixels(261),
                height: DevicePixels(258),
            })
        );

        let scaled = decode_background_image(
            &bytes,
            &layer_settings(100, BackgroundImageFill::Scale, false),
            None,
            &svg_renderer(),
        );
        assert_eq!(
            scaled.as_ref().ok().map(|decoded| decoded.image.size(0)),
            Some(Size {
                width: DevicePixels(3),
                height: DevicePixels(2),
            })
        );
    }

    #[test]
    fn test_background_image_cover_dimensions_keep_aspect_and_cover_target() {
        assert_eq!(
            cover_dimensions((5120, 2880), (2560, 1440)),
            Some((2560, 1440))
        );
        assert_eq!(
            cover_dimensions((4000, 3000), (1000, 1000)),
            Some((1334, 1000))
        );
        assert_eq!(
            cover_dimensions((3000, 4000), (1000, 1000)),
            Some((1000, 1334))
        );

        let cases = [
            ((5120, 2880), (3024, 1964)),
            ((6000, 4000), (2560, 1600)),
            ((1001, 501), (500, 250)),
            ((3, 2), (1, 1)),
            ((9999, 7), (3, 5)),
        ];
        for (source, target) in cases {
            let Some((width, height)) = cover_dimensions(source, target) else {
                panic!("{source:?} should shrink to cover {target:?}");
            };
            assert!(width >= target.0 && height >= target.1);
            assert!(width <= source.0 && height <= source.1);
            let tolerance = u64::from(source.0.max(source.1));
            assert!(
                (u64::from(width) * u64::from(source.1))
                    .abs_diff(u64::from(height) * u64::from(source.0))
                    <= tolerance,
                "{source:?} to {width}x{height} should keep the aspect ratio"
            );
        }
    }

    #[test]
    fn test_background_image_cover_dimensions_round_up() {
        assert_eq!(cover_dimensions((1001, 501), (500, 250)), Some((500, 251)));
        assert_eq!(cover_dimensions((9999, 7), (3, 5)), Some((7143, 5)));
    }

    #[test]
    fn test_background_image_cover_dimensions_never_upscale() {
        assert_eq!(cover_dimensions((100, 100), (200, 200)), None);
        assert_eq!(cover_dimensions((100, 100), (100, 100)), None);
        assert_eq!(cover_dimensions((4000, 500), (1000, 1000)), None);
        assert_eq!(cover_dimensions((500, 4000), (1000, 1000)), None);
        assert_eq!(cover_dimensions((0, 100), (50, 50)), None);
        assert_eq!(cover_dimensions((100, 100), (0, 50)), None);
    }

    #[test]
    fn test_background_image_decode_scale_downsizes_to_cover_target() {
        let bytes = encode_png(RgbaImage::from_pixel(400, 200, Rgba([10, 20, 30, 255])));

        let image = decode_background_image(
            &bytes,
            &layer_settings(100, BackgroundImageFill::Scale, false),
            Some((100, 100)),
            &svg_renderer(),
        );
        assert_eq!(
            image.as_ref().ok().map(|decoded| decoded.image.size(0)),
            Some(Size {
                width: DevicePixels(200),
                height: DevicePixels(100),
            })
        );

        let not_larger = decode_background_image(
            &bytes,
            &layer_settings(100, BackgroundImageFill::Scale, false),
            Some((400, 200)),
            &svg_renderer(),
        );
        assert_eq!(
            not_larger
                .as_ref()
                .ok()
                .map(|decoded| decoded.image.size(0)),
            Some(Size {
                width: DevicePixels(400),
                height: DevicePixels(200),
            })
        );
    }

    #[test]
    fn test_background_image_decode_plain_and_tile_ignore_cover_target() {
        let wide = encode_png(RgbaImage::from_pixel(400, 200, Rgba([10, 20, 30, 255])));
        let plain = decode_background_image(
            &wide,
            &layer_settings(100, BackgroundImageFill::Plain, false),
            Some((100, 100)),
            &svg_renderer(),
        );
        assert_eq!(
            plain.as_ref().ok().map(|decoded| decoded.image.size(0)),
            Some(Size {
                width: DevicePixels(400),
                height: DevicePixels(200),
            })
        );

        let small = encode_png(RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255])));
        let tiled = decode_background_image(
            &small,
            &layer_settings(100, BackgroundImageFill::Tile, false),
            Some((1, 1)),
            &svg_renderer(),
        );
        assert_eq!(
            tiled.as_ref().ok().map(|decoded| decoded.image.size(0)),
            Some(Size {
                width: DevicePixels(261),
                height: DevicePixels(258),
            })
        );
    }
}
