use std::{
    any::TypeId,
    borrow::Cow,
    collections::BTreeSet,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result};
use editor::display_map::{Crease, FoldPlaceholder};
use editor::{Editor, MultiBufferOffset, ToOffset as _};
use fs::Fs;
use gpui::{
    App, AppContext as _, ClickEvent, ClipboardEntry, ClipboardItem, Context, Div, Entity,
    ExternalPaths, Focusable as _, Hsla, Image, ImageFormat, PathPromptOptions, Window,
};
use theme::ActiveTheme as _;
use ui::{CloseButton, CloseButtonSize, Tooltip, prelude::*};
use util::ResultExt as _;
use workspace::{AppState, notifications::DetachAndPromptErr as _};

use super::{
    composer::ComposerArea,
    file_cards::{FileCard, OpenMedia},
    named,
    pictures::Thumbnail,
};
use crate::thread::{
    AgentFile,
    mentions::{mention_text, mentions},
};

const ATTACH_FAILED: &str = "Could not attach the files";
const REMOVE_INSET: Pixels = px(4.);
const REMOVE_BACKDROP_SIZE: Pixels = px(20.);

struct ImageMarkerPlaceholder;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PastedImage {
    pub(crate) number: usize,
    pub(crate) image: Arc<Image>,
}

pub(crate) fn image_marker(number: usize) -> String {
    format!("[Image #{number}]")
}

/// `text` without the markers of `images`, for where they do not go along.
pub(crate) fn without_markers(text: &str, images: &[PastedImage]) -> String {
    without_marker_numbers(text, images.iter().map(|image| image.number))
}
pub(crate) fn without_all_markers(text: &str) -> String {
    let markers = text
        .split("[Image #")
        .skip(1)
        .filter_map(|rest| rest.split_once(']')?.0.parse::<usize>().ok())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(image_marker)
        .collect::<Vec<_>>();
    remove_markers(text, &markers)
}

pub(crate) fn shown_text(text: &str, images: usize) -> SharedString {
    if images == 0 {
        return text.to_string().into();
    }
    let markers = text
        .split("[Image #")
        .skip(1)
        .filter_map(|rest| rest.split_once(']')?.0.parse::<usize>().ok())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(images)
        .map(image_marker)
        .collect::<Vec<_>>();
    remove_markers(text, &markers).trim().to_string().into()
}

fn remove_markers(text: &str, markers: &[String]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let found = markers
            .iter()
            .filter_map(|marker| rest.find(marker).map(|start| (start, marker.len())))
            .min_by_key(|(start, _)| *start);
        let Some((start, length)) = found else {
            break;
        };
        let (Some(before), Some(after)) = (rest.get(..start), rest.get(start + length..)) else {
            break;
        };
        result.push_str(before);
        rest = after.strip_prefix(' ').unwrap_or(after);
    }
    result.push_str(rest);
    result
}

/// `text` without the last marker of each of `numbers`, which is the one that was inserted.
pub(crate) fn without_marker_numbers(
    text: &str,
    numbers: impl IntoIterator<Item = usize>,
) -> String {
    let mut text = text.to_string();
    for number in numbers {
        let marker = image_marker(number);
        let Some(start) = text.rfind(&marker) else {
            continue;
        };
        let end = start + marker.len();
        let end = end + usize::from(text[end..].starts_with(' '));
        text.replace_range(start..end, "");
    }
    text
}

pub(crate) enum Attachment {
    Image(Arc<Image>),
    File(PathBuf),
    Text(String),
}

pub(crate) enum Incoming {
    Files(Vec<PathBuf>),
    Pictures {
        pictures: Vec<Image>,
        text: Option<String>,
    },
}

impl Incoming {
    pub(crate) fn from_clipboard(item: ClipboardItem, takes_images: bool) -> Option<Self> {
        let holds_files = item
            .entries()
            .iter()
            .any(|entry| matches!(entry, ClipboardEntry::ExternalPaths(_)));
        if holds_files {
            let paths = item
                .into_entries()
                .filter_map(|entry| match entry {
                    ClipboardEntry::ExternalPaths(paths) => Some(paths.0),
                    ClipboardEntry::String(_) | ClipboardEntry::Image(_) => None,
                })
                .flatten()
                .collect();
            return Some(Self::Files(paths));
        }
        let holds_pictures = item
            .entries()
            .iter()
            .any(|entry| matches!(entry, ClipboardEntry::Image(image) if is_picture(image)));
        if !takes_images || !holds_pictures {
            return None;
        }
        let text = item.text();
        let pictures = item
            .into_entries()
            .filter_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(image).filter(is_picture),
                ClipboardEntry::String(_) | ClipboardEntry::ExternalPaths(_) => None,
            })
            .collect();
        Some(Self::Pictures { pictures, text })
    }

    fn into_ready(self) -> Result<Vec<Attachment>, Self> {
        match self {
            Self::Pictures { pictures, .. }
                if pictures
                    .iter()
                    .all(|picture| format_to_convert(picture.format).is_none()) =>
            {
                Ok(pictures
                    .into_iter()
                    .map(|picture| Attachment::Image(Arc::new(picture)))
                    .collect())
            }
            incoming @ (Self::Files(_) | Self::Pictures { .. }) => Err(incoming),
        }
    }

    async fn read(
        self,
        takes_images: bool,
        fs: Option<Arc<dyn Fs>>,
    ) -> (Vec<Attachment>, Vec<String>) {
        let mut attachments = Vec::new();
        let mut failures = Vec::new();
        match self {
            Self::Files(paths) => {
                for path in paths {
                    match read_file(&path, takes_images, fs.as_deref()).await {
                        Ok(attachment) => attachments.push(attachment),
                        Err(error) => failures.push(format!("{}: {error:#}", path.display())),
                    }
                }
            }
            Self::Pictures { pictures, text } => {
                attachments.extend(pictures.into_iter().filter_map(|picture| {
                    match format_to_convert(picture.format) {
                        Some(format) => to_png(&picture.bytes, format)
                            .log_err()
                            .map(|png| Attachment::Image(Arc::new(png))),
                        None => Some(Attachment::Image(Arc::new(picture))),
                    }
                }));
                if attachments.is_empty() {
                    attachments.extend(text.map(Attachment::Text));
                }
            }
        }
        (attachments, failures)
    }
}

async fn read_file(path: &Path, takes_images: bool, fs: Option<&dyn Fs>) -> Result<Attachment> {
    let fs = fs.context("Flint has not finished starting yet")?;
    let metadata = fs.metadata(path).await?.context("there is no such file")?;
    match image_format(path).filter(|_| takes_images && !metadata.is_dir) {
        Some(format) => Ok(Attachment::Image(Arc::new(Image::from_bytes(
            format,
            fs.load_bytes(path).await?,
        )))),
        None => Ok(Attachment::File(path.to_path_buf())),
    }
}

fn is_picture(image: &Image) -> bool {
    !image.bytes.is_empty() && image.format != ImageFormat::Svg
}

fn format_to_convert(format: ImageFormat) -> Option<image::ImageFormat> {
    match format {
        ImageFormat::Bmp => Some(image::ImageFormat::Bmp),
        ImageFormat::Tiff => Some(image::ImageFormat::Tiff),
        ImageFormat::Ico => Some(image::ImageFormat::Ico),
        ImageFormat::Pnm => Some(image::ImageFormat::Pnm),
        ImageFormat::Png
        | ImageFormat::Jpeg
        | ImageFormat::Webp
        | ImageFormat::Gif
        | ImageFormat::Svg => None,
    }
}

fn to_png(bytes: &[u8], format: image::ImageFormat) -> Result<Image> {
    let mut png = Cursor::new(Vec::new());
    image::load_from_memory_with_format(bytes, format)?
        .write_to(&mut png, image::ImageFormat::Png)?;
    Ok(Image::from_bytes(ImageFormat::Png, png.into_inner()))
}

pub(crate) fn attach<View: 'static>(
    view: &mut View,
    incoming: Incoming,
    takes_images: bool,
    fs: Option<Arc<dyn Fs>>,
    window: &mut Window,
    cx: &mut Context<View>,
    insert: impl FnOnce(&mut View, Vec<Attachment>, &mut Window, &mut Context<View>) + 'static,
) {
    let incoming = match incoming.into_ready() {
        Ok(attachments) => return insert(view, attachments, window, cx),
        Err(incoming) => incoming,
    };
    let read = cx.background_spawn(incoming.read(takes_images, fs));
    cx.spawn_in(window, async move |view, cx| {
        let (attachments, failures) = read.await;
        view.update_in(cx, |view, window, cx| insert(view, attachments, window, cx))?;
        anyhow::ensure!(failures.is_empty(), "{}", failures.join("\n"));
        anyhow::Ok(())
    })
    .detach_and_prompt_err(ATTACH_FAILED, window, cx, |error, _, _| {
        Some(error.to_string())
    });
}

pub(crate) fn pick_files<View: 'static>(
    window: &mut Window,
    cx: &mut Context<View>,
    attach_picked: impl FnOnce(&mut View, Vec<PathBuf>, &mut Window, &mut Context<View>) + 'static,
) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some("Attach".into()),
    });
    cx.spawn_in(window, async move |view, cx| {
        let Some(paths) = picked.await?? else {
            return anyhow::Ok(());
        };
        view.update_in(cx, |view, window, cx| {
            attach_picked(view, paths, window, cx)
        })
    })
    .detach_and_prompt_err(ATTACH_FAILED, window, cx, |error, _, _| {
        Some(error.to_string())
    });
}

pub(crate) fn written_attachments(
    attachments: Vec<Attachment>,
    images: &mut Vec<PastedImage>,
    directory: Option<&Path>,
) -> String {
    let mut written = String::new();
    for attachment in attachments {
        match attachment {
            Attachment::Image(image) => {
                let number = next_image_number(images);
                images.push(PastedImage { number, image });
                written.push_str(&image_marker(number));
                written.push(' ');
            }
            Attachment::File(path) => {
                let mut mentioned = mentioned_path(&path, directory);
                // Says that a bare name is a file, which a card above the message needs to know.
                if !is_file_mention(&mentioned) {
                    mentioned = format!("./{mentioned}").into();
                }
                written.push_str(&mention_text(&mentioned))
            }
            Attachment::Text(text) => written.push_str(&text),
        }
    }
    written
}

fn mentioned_path<'a>(path: &'a Path, directory: Option<&Path>) -> Cow<'a, str> {
    directory
        .and_then(|directory| path.strip_prefix(directory).ok())
        .filter(|relative| !relative.as_os_str().is_empty())
        .unwrap_or(path)
        .to_string_lossy()
}

/// Whether a mention names a file rather than a person or a package.
fn is_file_mention(path: &str) -> bool {
    Path::new(path).extension().is_some()
        || path.starts_with('/')
        || path.starts_with("./")
        || path.ends_with('/')
}

/// The files a message mentions, each once, as they are written and as they are on the disk.
pub(crate) fn mentioned_files(text: &str, directory: &Path) -> Vec<(String, AgentFile)> {
    let mut files: Vec<(String, AgentFile)> = Vec::new();
    for mention in mentions(text) {
        if !is_file_mention(&mention.path) {
            continue;
        }
        let path = directory
            .join(&mention.path)
            .components()
            .collect::<PathBuf>();
        let file = AgentFile::local(path);
        if files.iter().all(|(_, known)| known.source != file.source) {
            files.push((mention.path, file));
        }
    }
    files
}

/// The files of the message being written, each with a button that takes it out.
pub(crate) fn attached_files_strip(
    editor: &Entity<Editor>,
    directory: &Path,
    open_media: OpenMedia,
    cx: &App,
) -> Option<Div> {
    let files = mentioned_files(&editor.read(cx).text(cx), directory);
    if files.is_empty() {
        return None;
    }
    let backdrop = cx
        .theme()
        .colors()
        .elevated_surface_background
        .opacity(0.85);
    let cards = files
        .into_iter()
        .enumerate()
        .map(|(index, (mentioned, file))| {
            let number = index + 1;
            let editor = editor.clone();
            div()
                .relative()
                .flex_none()
                .max_w_full()
                .child(FileCard {
                    selector: format!("attached-file-{number}"),
                    file,
                    is_working: false,
                    is_compact: true,
                    open_media: open_media.clone(),
                })
                .child(remove_button(
                    format!("remove-attached-file-{number}"),
                    ("remove-attached-file", number),
                    "Remove File",
                    backdrop,
                    move |window, cx| {
                        remove_mentions(&editor, &mentioned, cx);
                        window.focus(&editor.focus_handle(cx), cx);
                    },
                ))
        });
    Some(h_flex().flex_wrap().gap_2().children(cards))
}

/// The files of a sent message.
pub(super) fn sent_files(
    row: usize,
    text: &str,
    directory: &Path,
    open_media: OpenMedia,
) -> Option<Div> {
    let files = mentioned_files(text, directory);
    (!files.is_empty()).then(|| {
        h_flex()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .children(
                files
                    .into_iter()
                    .enumerate()
                    .map(|(index, (_, file))| FileCard {
                        selector: format!("sent-file-{row}-file-{index}"),
                        file,
                        is_working: false,
                        is_compact: true,
                        open_media: open_media.clone(),
                    }),
            )
    })
}

fn remove_mentions(editor: &Entity<Editor>, mentioned: &str, cx: &mut App) {
    editor.update(cx, |editor, cx| {
        let text = editor.text(cx);
        let removals = mentions(&text)
            .into_iter()
            .filter(|mention| mention.path == mentioned)
            .map(|mention| {
                let end = mention.range.end;
                let end =
                    end + usize::from(text.get(end..).is_some_and(|rest| rest.starts_with(' ')));
                (
                    MultiBufferOffset(mention.range.start)..MultiBufferOffset(end),
                    "",
                )
            })
            .collect::<Vec<_>>();
        editor.edit(removals, cx);
    });
}

fn mention_needs_space(preceding: &str, written: &str) -> bool {
    written.starts_with('@')
        && preceding
            .chars()
            .next_back()
            .is_some_and(|character| !character.is_whitespace())
}

pub(crate) fn append_written(draft: &mut String, written: &str) {
    if mention_needs_space(draft, written) {
        draft.push(' ');
    }
    draft.push_str(written);
}

pub(crate) fn insert_written(
    editor: &Entity<Editor>,
    written: String,
    window: &mut Window,
    cx: &mut App,
) {
    if written.is_empty() {
        return;
    }
    editor.update(cx, |editor, cx| {
        let snapshot = editor.display_snapshot(cx);
        let start = editor
            .selections
            .newest::<MultiBufferOffset>(&snapshot)
            .start
            .0;
        let needs_space = editor
            .text(cx)
            .get(..start)
            .is_some_and(|preceding| mention_needs_space(preceding, &written));
        if needs_space {
            editor.insert(&format!(" {written}"), window, cx);
        } else {
            editor.insert(&written, window, cx);
        }
    });
}

pub(crate) fn hide_image_markers(
    editor: &Entity<Editor>,
    images: &[PastedImage],
    _window: &mut Window,
    cx: &mut App,
) {
    if images.is_empty() {
        return;
    }
    let type_id = TypeId::of::<ImageMarkerPlaceholder>();
    let placeholder = FoldPlaceholder {
        render: Arc::new(|_, _, _| gpui::Empty.into_any_element()),
        constrain_width: false,
        merge_adjacent: false,
        type_tag: Some(type_id),
        collapsed_text: None,
    };
    editor.update(cx, |editor, cx| {
        let text = editor.text(cx);
        let mut folded = {
            let snapshot = editor.display_snapshot(cx);
            let buffer = snapshot.buffer_snapshot();
            snapshot
                .folds_in_range(MultiBufferOffset(0)..MultiBufferOffset(text.len()))
                .map(|fold| fold.range.start.to_offset(buffer)..fold.range.end.to_offset(buffer))
                .collect::<Vec<_>>()
        };
        let mut creases = Vec::new();
        for image in images {
            let marker = image_marker(image.number);
            for (start, found) in text.match_indices(&marker) {
                let end = start + found.len();
                let end =
                    end + usize::from(text.get(end..).is_some_and(|rest| rest.starts_with(' ')));
                let range = MultiBufferOffset(start)..MultiBufferOffset(end);
                if folded
                    .iter()
                    .any(|fold| fold.start < range.end && range.start < fold.end)
                {
                    continue;
                }
                folded.push(range.clone());
                creases.push(Crease::simple(range, placeholder.clone()));
            }
        }
        if creases.is_empty() {
            return;
        }
        editor
            .display_map
            .update(cx, |display_map, cx| display_map.fold(creases, cx));
    });
}

pub(crate) fn attach_button(
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    named(
        "attach-files",
        IconButton::new("attach-files", IconName::Plus)
            .icon_size(IconSize::Small)
            .icon_color(Color::Muted)
            .aria_label("Attach Files")
            .tooltip(Tooltip::text("Attach Files"))
            .on_click(on_click),
    )
}

pub(crate) fn accept_file_drops(
    card: Div,
    on_drop: impl Fn(&ExternalPaths, &mut Window, &mut App) + 'static,
) -> Div {
    card.drag_over::<ExternalPaths>(|style, _, _, cx| {
        let colors = cx.theme().colors();
        style
            .border_color(colors.border_focused)
            .bg(colors.drop_target_background)
    })
    .on_drop::<ExternalPaths>(on_drop)
}

pub(crate) fn attached_images_strip(
    pasted: &[PastedImage],
    editor: &Entity<Editor>,
    cx: &App,
) -> Option<Div> {
    if pasted.is_empty() {
        return None;
    }
    let text = editor.read(cx).text(cx);
    let backdrop = cx
        .theme()
        .colors()
        .elevated_surface_background
        .opacity(0.85);
    let thumbnails = pasted
        .iter()
        .filter(|pasted| text.contains(&image_marker(pasted.number)))
        .map(|pasted| thumbnail(pasted, editor.clone(), backdrop))
        .collect::<Vec<_>>();
    (!thumbnails.is_empty()).then(|| h_flex().flex_wrap().gap_2().children(thumbnails))
}

pub(super) fn sent_images(row: usize, images: &[Arc<Image>]) -> Div {
    h_flex()
        .flex_wrap()
        .justify_end()
        .gap_2()
        .children(images.iter().enumerate().map(|(index, image)| {
            let number = index + 1;
            div()
                .debug_selector(move || format!("sent-image-{row}-{number}"))
                .flex_none()
                .child(Thumbnail::new(image.clone()))
        }))
}

fn thumbnail(pasted: &PastedImage, editor: Entity<Editor>, backdrop: Hsla) -> Div {
    let number = pasted.number;
    div()
        .debug_selector(move || format!("attached-image-{number}"))
        .relative()
        .flex_none()
        .child(Thumbnail::new(pasted.image.clone()))
        .child(remove_button(
            format!("remove-attached-image-{number}"),
            ("remove-attached-image", number),
            "Remove Image",
            backdrop,
            move |window, cx| {
                remove_marker(&editor, number, cx);
                window.focus(&editor.focus_handle(cx), cx);
            },
        ))
}

/// The cross in the corner of a picture or a file of the message being written.
fn remove_button(
    selector: String,
    (id, number): (&'static str, usize),
    label: &'static str,
    backdrop: Hsla,
    on_remove: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let described = match id {
        "remove-attached-image" => format!("Remove Image #{number}"),
        _ => format!("{label} {number}"),
    };
    named(
        selector,
        CloseButton::new((id, number), CloseButtonSize::Inline)
            .icon_color(Color::Default)
            .aria_label(described)
            .tooltip(Tooltip::text(label))
            .on_click(move |_, window, cx| on_remove(window, cx)),
    )
    .absolute()
    .top(REMOVE_INSET)
    .right(REMOVE_INSET)
    .size(REMOVE_BACKDROP_SIZE)
    .rounded_full()
    .flex()
    .items_center()
    .justify_center()
    .bg(backdrop)
}

fn remove_marker(editor: &Entity<Editor>, number: usize, cx: &mut App) {
    let marker = image_marker(number);
    editor.update(cx, |editor, cx| {
        let text = editor.text(cx);
        let removals = text
            .match_indices(&marker)
            .map(|(start, found)| {
                let end = start + found.len();
                let end = end + usize::from(text[end..].starts_with(' '));
                (MultiBufferOffset(start)..MultiBufferOffset(end), "")
            })
            .collect::<Vec<_>>();
        editor.edit(removals, cx);
    });
}

impl ComposerArea {
    pub(super) fn paste_attachments(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(incoming) = self.copied_attachments(cx) else {
            return false;
        };
        self.attach(incoming, window, cx);
        true
    }

    fn copied_attachments(&self, cx: &Context<Self>) -> Option<Incoming> {
        let takes_images = self.thread.read(cx).may_accept_images();
        let item = cx.read_from_clipboard()?;
        Incoming::from_clipboard(item, takes_images)
    }

    /// Pastes into the box a waiting message is changed in.
    pub(super) fn paste_into_queued_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((editor, _)) = &self.queued_edit else {
            return false;
        };
        let editor = editor.clone();
        let Some(incoming) = self.copied_attachments(cx) else {
            return false;
        };
        let takes_images = self.thread.read(cx).may_accept_images();
        let fs = AppState::try_global(cx).map(|app_state| app_state.fs.clone());
        attach(
            self,
            incoming,
            takes_images,
            fs,
            window,
            cx,
            move |this, attachments, window, cx| {
                // The change may have ended while the files were read.
                let is_open = this
                    .queued_edit
                    .as_ref()
                    .is_some_and(|(current, _)| *current == editor);
                if !is_open {
                    return;
                }
                let directory = this.thread.read(cx).directory.as_path();
                let written =
                    written_attachments(attachments, &mut this.queued_edit_images, Some(directory));
                insert_written(&editor, written, window, cx);
                hide_image_markers(&editor, &this.queued_edit_images, window, cx);
                cx.notify();
            },
        );
        true
    }

    pub(super) fn attach(
        &mut self,
        incoming: Incoming,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let takes_images = self.thread.read(cx).may_accept_images();
        let fs = AppState::try_global(cx).map(|app_state| app_state.fs.clone());
        attach(
            self,
            incoming,
            takes_images,
            fs,
            window,
            cx,
            |this, attachments, window, cx| {
                this.insert_attachments(attachments, window, cx);
                window.focus(&this.composer.focus_handle(cx), cx);
            },
        );
    }

    pub(crate) fn insert_attachments(
        &mut self,
        attachments: Vec<Attachment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let directory = self.thread.read(cx).directory.as_path();
        let written = written_attachments(attachments, &mut self.pasted_images, Some(directory));
        insert_written(&self.composer, written, window, cx);
        hide_image_markers(&self.composer, &self.pasted_images, window, cx);
        cx.notify();
    }

    /// The pasted images whose marker is still in `text`; the rest were
    /// deleted with their marker.
    pub(super) fn take_pasted_images(&mut self, text: &str) -> Vec<Arc<Image>> {
        drain_marked_images(&mut self.pasted_images, text)
    }
}

/// The formats every agent that takes images reads.
fn image_format(path: &Path) -> Option<ImageFormat> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "gif" => Some(ImageFormat::Gif),
        "webp" => Some(ImageFormat::Webp),
        _ => None,
    }
}

/// The number the next pasted image gets: one past the highest so far, so a
/// deleted marker's number is not given out again while later ones remain.
pub(crate) fn next_image_number(pasted: &[PastedImage]) -> usize {
    pasted
        .iter()
        .map(|image| image.number)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// The images whose marker `text` still holds, in the order they were pasted.
pub(crate) fn images_still_marked(pasted: Vec<PastedImage>, text: &str) -> Vec<Arc<Image>> {
    pasted
        .into_iter()
        .filter(|image| text.contains(&image_marker(image.number)))
        .map(|pasted| pasted.image)
        .collect()
}

pub(crate) fn drain_marked_images(pasted: &mut Vec<PastedImage>, text: &str) -> Vec<Arc<Image>> {
    images_still_marked(std::mem::take(pasted), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasted(number: usize) -> PastedImage {
        PastedImage {
            number,
            image: Arc::new(Image::from_bytes(
                gpui::ImageFormat::Png,
                format!("data-{number}").into_bytes(),
            )),
        }
    }

    fn data(images: Vec<Arc<Image>>) -> Vec<String> {
        images
            .into_iter()
            .map(|image| String::from_utf8(image.bytes.clone()).unwrap())
            .collect()
    }

    #[test]
    fn markers_name_the_image_number() {
        assert_eq!(image_marker(1), "[Image #1]");
        assert_eq!(image_marker(0), "[Image #0]");
        assert_eq!(image_marker(123), "[Image #123]");
    }

    #[test]
    fn the_first_image_is_number_one() {
        assert_eq!(next_image_number(&[]), 1);
    }

    #[test]
    fn numbers_follow_the_highest_so_far() {
        assert_eq!(next_image_number(&[pasted(1), pasted(2)]), 3);
        assert_eq!(next_image_number(&[pasted(5), pasted(2)]), 6);
    }

    #[test]
    fn the_number_never_overflows() {
        assert_eq!(next_image_number(&[pasted(usize::MAX)]), usize::MAX);
    }

    #[test]
    fn images_whose_marker_was_deleted_are_left_out() {
        let images = vec![pasted(1), pasted(2), pasted(3)];
        assert_eq!(
            data(images_still_marked(images, "see [Image #1] and [Image #3]")),
            ["data-1", "data-3"]
        );
    }

    #[test]
    fn no_markers_send_no_images() {
        assert!(images_still_marked(vec![pasted(1)], "").is_empty());
        assert!(images_still_marked(Vec::new(), "[Image #1]").is_empty());
    }

    #[test]
    fn a_marker_is_matched_whole() {
        let images = vec![pasted(1), pasted(10)];
        assert_eq!(
            data(images_still_marked(images, "[Image #10]")),
            ["data-10"]
        );
        assert!(images_still_marked(vec![pasted(1)], "[Image #1").is_empty());
        assert!(images_still_marked(vec![pasted(1)], "[image #1]").is_empty());
    }

    #[test]
    fn images_keep_the_order_they_were_pasted_in() {
        let images = vec![pasted(2), pasted(1)];
        assert_eq!(
            data(images_still_marked(images, "[Image #1] [Image #2]")),
            ["data-2", "data-1"]
        );
    }

    #[test]
    fn a_marker_repeated_sends_its_image_once() {
        assert_eq!(
            data(images_still_marked(
                vec![pasted(1)],
                "[Image #1] [Image #1]"
            )),
            ["data-1"]
        );
    }

    #[test]
    fn markers_among_unicode_are_found() {
        assert_eq!(
            data(images_still_marked(
                vec![pasted(1)],
                "смотри 👉[Image #1]👈"
            )),
            ["data-1"]
        );
    }

    #[test]
    fn marker_names_four_digits() {
        assert_eq!(image_marker(1000), "[Image #1000]");
    }

    #[test]
    fn marker_has_no_padding() {
        assert_eq!(image_marker(7), "[Image #7]");
    }

    #[test]
    fn next_number_after_non_contiguous_numbers() {
        assert_eq!(next_image_number(&[pasted(9), pasted(2), pasted(4)]), 10);
    }

    #[test]
    fn next_number_after_single_image() {
        assert_eq!(next_image_number(&[pasted(4)]), 5);
    }

    #[test]
    fn next_number_with_max_and_max_minus_one() {
        assert_eq!(
            next_image_number(&[pasted(usize::MAX), pasted(usize::MAX - 1)]),
            usize::MAX
        );
    }

    #[test]
    fn images_still_marked_keeps_all_when_all_markers_present() {
        let images = vec![pasted(1), pasted(2)];
        assert_eq!(
            data(images_still_marked(images, "[Image #1] [Image #2]")),
            ["data-1", "data-2"]
        );
    }

    #[test]
    fn images_still_marked_drops_first_when_only_later_marker() {
        let images = vec![pasted(1), pasted(2)];
        assert_eq!(data(images_still_marked(images, "[Image #2]")), ["data-2"]);
    }

    #[test]
    fn images_still_marked_drops_later_when_only_first_marker() {
        let images = vec![pasted(1), pasted(2)];
        assert_eq!(data(images_still_marked(images, "[Image #1]")), ["data-1"]);
    }

    #[test]
    fn images_still_marked_does_not_confuse_double_digit_markers() {
        let images = vec![pasted(1), pasted(11)];
        assert_eq!(
            data(images_still_marked(images, "[Image #11]")),
            ["data-11"]
        );
    }

    #[test]
    fn images_still_marked_does_not_match_extra_digits() {
        let images = vec![pasted(1)];
        assert!(images_still_marked(images, "[Image #10]").is_empty());
    }

    #[test]
    fn images_still_marked_does_not_match_inside_longer_number() {
        let images = vec![pasted(12)];
        assert!(images_still_marked(images, "[Image #123]").is_empty());
    }

    #[test]
    fn images_still_marked_ignores_spaced_marker() {
        let images = vec![pasted(1)];
        assert!(images_still_marked(images, "[Image # 1]").is_empty());
    }

    #[test]
    fn images_still_marked_ignores_trailing_space_in_marker() {
        let images = vec![pasted(1)];
        assert!(images_still_marked(images, "[Image #1 ]").is_empty());
    }

    #[test]
    fn images_still_marked_with_marker_before_text() {
        let images = vec![pasted(1)];
        assert_eq!(
            data(images_still_marked(images, "[Image #1] look at this")),
            ["data-1"]
        );
    }

    #[test]
    fn images_still_marked_with_marker_on_own_line() {
        let images = vec![pasted(2)];
        assert_eq!(
            data(images_still_marked(images, "first\n[Image #2]\nlast")),
            ["data-2"]
        );
    }

    #[test]
    fn images_still_marked_keeps_paste_order_not_number_order() {
        let images = vec![pasted(3), pasted(1), pasted(2)];
        assert_eq!(
            data(images_still_marked(
                images,
                "[Image #1] [Image #2] [Image #3]"
            )),
            ["data-3", "data-1", "data-2"]
        );
    }

    #[test]
    fn images_still_marked_empty_text_returns_empty() {
        let images = vec![pasted(1), pasted(2)];
        assert!(images_still_marked(images, "").is_empty());
    }

    #[test]
    fn images_still_marked_empty_images_with_text_returns_empty() {
        assert!(images_still_marked(Vec::new(), "[Image #1]").is_empty());
    }

    #[test]
    fn images_still_marked_keeps_image_content_metadata() {
        let image = Arc::new(Image::from_bytes(gpui::ImageFormat::Jpeg, b"abc".to_vec()));
        let pasted = PastedImage {
            number: 1,
            image: image.clone(),
        };
        let images = images_still_marked(vec![pasted], "[Image #1]");
        assert_eq!(images, [image]);
    }

    #[test]
    fn pasted_image_equality_compares_number_and_content() {
        let first = pasted(1);
        assert_eq!(first, pasted(1));
        assert_ne!(first, pasted(2));
    }

    #[test]
    fn images_still_marked_keeps_only_marked_images_in_order_and_drops_removed() {
        let kept = images_still_marked(
            vec![pasted(1), pasted(2), pasted(3)],
            "before [Image #3] after [Image #1]",
        );
        assert_eq!(data(kept), ["data-1", "data-3"]);
    }

    #[test]
    fn repeated_paste_numbers_do_not_reuse_deleted_numbers_while_later_remain() {
        let remaining = vec![pasted(2), pasted(3)];
        assert_eq!(next_image_number(&remaining), 4);
        assert_eq!(next_image_number(&[pasted(3)]), 4);
    }

    #[test]
    fn drain_marked_images_returns_none_when_markers_absent_and_clears() {
        let mut pasted_images = vec![pasted(1), pasted(2)];
        let taken = drain_marked_images(&mut pasted_images, "no image markers");
        assert!(taken.is_empty());
        assert!(pasted_images.is_empty());
    }

    #[test]
    fn paste_two_remove_first_marker_then_empty_text_returns_none() {
        let mut pasted_images = vec![pasted(1), pasted(2)];
        let remaining = drain_marked_images(&mut pasted_images, "keep [Image #2]");
        assert_eq!(data(remaining), ["data-2"]);
        assert!(pasted_images.is_empty());

        let after_clear = drain_marked_images(&mut pasted_images, "");
        assert!(after_clear.is_empty());
        assert!(pasted_images.is_empty());
    }

    #[test]
    fn shown_text_removes_only_the_pictures_own_markers() {
        assert_eq!(
            shown_text("look [Image #1] here", 0),
            "look [Image #1] here"
        );
        assert_eq!(shown_text("look [Image #1] here", 1), "look here");
        assert_eq!(
            shown_text("[Image #1] [Image #7] page", 1),
            "[Image #7] page"
        );
        assert_eq!(shown_text("[Image #2] [Image #1] see", 2), "see");
        assert_eq!(shown_text("  [Image #1]  ", 1), "");
        assert_eq!(shown_text("plain  ", 1), "plain");
        assert_eq!(shown_text("[Image #1] x [Image #1]", 1), "x");
    }

    #[test]
    fn without_all_markers_drops_every_marker_and_one_space() {
        assert_eq!(
            without_all_markers("[Image #1] fix [Image #7] this "),
            "fix this "
        );
        assert_eq!(without_all_markers("only [Image #1]"), "only ");
        assert_eq!(without_all_markers("[Image #1]"), "");
    }

    #[gpui::test]
    fn hidden_markers_keep_the_text_and_one_backspace_removes_marker_and_picture(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            workspace::AppState::test(cx);
            editor::init(cx);
        });
        let (editor, cx) = cx.add_window_view(|window, cx| {
            let mut editor = Editor::auto_height(1, 4, window, cx);
            editor.set_text("[Image #1] ", window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
            editor
        });
        let images = vec![pasted(1)];
        cx.update(|window, cx| {
            hide_image_markers(&editor, &images, window, cx);
        });
        cx.update(|window, cx| {
            assert_eq!(editor.read(cx).text(cx), "[Image #1] ");
            let snapshot = editor.update(cx, |editor, cx| editor.display_snapshot(cx));
            let folds = snapshot
                .folds_in_range(MultiBufferOffset(0)..MultiBufferOffset(11))
                .collect::<Vec<_>>();
            assert_eq!(folds.len(), 1);
            assert_eq!(
                folds[0].range.start.to_offset(snapshot.buffer_snapshot())
                    ..folds[0].range.end.to_offset(snapshot.buffer_snapshot()),
                MultiBufferOffset(0)..MultiBufferOffset(11)
            );
            assert!(!folds[0].placeholder.constrain_width);
            assert!(!folds[0].placeholder.merge_adjacent);
            editor.update(cx, |editor, cx| {
                editor.backspace(&editor::actions::Backspace, window, cx);
            });
        });
        cx.update(|_, cx| {
            assert_eq!(editor.read(cx).text(cx), "");
        });
        assert!(images_still_marked(images, "").is_empty());
    }

    #[gpui::test]
    fn hiding_markers_again_does_not_fold_them_twice(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            workspace::AppState::test(cx);
            editor::init(cx);
        });
        let (editor, cx) = cx.add_window_view(|window, cx| {
            let mut editor = Editor::auto_height(1, 4, window, cx);
            editor.set_text("[Image #1] keep", window, cx);
            editor
        });
        let images = vec![pasted(1)];
        for _ in 0..2 {
            cx.update(|window, cx| {
                hide_image_markers(&editor, &images, window, cx);
            });
        }
        cx.update(|_, cx| {
            let snapshot = editor.update(cx, |editor, cx| editor.display_snapshot(cx));
            assert_eq!(
                snapshot
                    .folds_in_range(MultiBufferOffset(0)..MultiBufferOffset(11))
                    .count(),
                1
            );
        });
    }
}
