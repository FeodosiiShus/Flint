//! The files an agent sent, as cards below its answer or its step. What a card shows of its file is
//! read in the background, and only while the card is in sight.

use super::ThreadView;
use crate::AgentSession;
use gpui::WindowVisibility;
use std::time::Instant;
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    io::{BufReader, Cursor},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context as _, Result};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use fs::Fs;
use gpui::{
    App, ClipboardItem, Context, DevicePixels, ElementId, MouseButton, ObjectFit, RenderImage,
    RenderOnce, Size, StyledImage as _, Subscription, SvgRenderer, SvgSize, Task, WeakEntity,
    Window, img,
};
use pulldown_cmark::{Event, Parser, Tag, TagEnd, TextMergeStream};
use ui::{ContextMenu, GLASS_RADIUS_MEDIUM, ListItem, Tooltip, prelude::*, right_click_menu};
use util::{ResultExt as _, size::format_file_size};
use workspace::AppState;

mod remembered;

#[cfg(test)]
mod picture_faults_tests;

use super::{
    links::{self, LinkTarget},
    picture_viewer::{ViewPictures, ViewedPicture},
    pictures::{KEPT_SCALE, file_shown_size, rendered},
    timeline::{Timeline, TimelineEvent},
};
use crate::{
    design::BLOCK_GAP,
    inspector, open_in_editor,
    text_style::{AgentText, StyledAgentText as _},
    thread::{AgentFile, FileKind, FileSource, decode_picture, size_in},
};

/// A larger picture is not read for its thumbnail.
const MAX_THUMBNAIL_BYTES: u64 = 32 * 1024 * 1024;
/// The largest first frame that is kept, twice the largest size it is shown in.
const POSTER_WIDTH: u32 = 960;
const POSTER_HEIGHT: u32 = 720;
const PICTURE_CANNOT_BE_READ: &str = "Can't be read";
/// Files that are handed over rather than read as source, besides pictures, videos and sound.
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "7z", "apk", "dmg", "doc", "docx", "epub", "gz", "ipa", "key", "numbers", "pages", "pdf",
    "ppt", "pptx", "tar", "tgz", "xls", "xlsx", "zip",
];

fn is_handed_over(path: &Path) -> bool {
    FileKind::of(path) != FileKind::Other
        || path.extension().is_some_and(|extension| {
            let extension = extension.to_string_lossy().to_lowercase();
            DOCUMENT_EXTENSIONS.contains(&extension.as_str())
        })
}

/// The file a link of an answer names, if it is one the user is meant to get.
fn linked_file(link: &str, directory: &Path, is_picture: bool) -> Option<AgentFile> {
    if is_picture && link.starts_with("data:") {
        return Some(AgentFile::of_uri(link, None));
    }
    match links::link_target(link, directory)? {
        LinkTarget::File(file) if is_picture || is_handed_over(&file.path) => {
            Some(AgentFile::local(file.path))
        }
        LinkTarget::Web(url) if is_picture => Some(AgentFile::of_uri(&url, None)),
        LinkTarget::File(_) | LinkTarget::Web(_) => None,
    }
}

/// The paths that stand in plain text. Only those that say where they start: other words with a
/// dot are more often names than files.
fn bare_paths(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|character: char| "()[]<>\"'*,;:!?.".contains(character)))
        .zip(text.split_whitespace())
        .filter_map(|(trimmed, word)| {
            let start = word.trim_start_matches(|character: char| "([<\"'*".contains(character));
            if start.starts_with("./") || start.starts_with("../") {
                Some(start.trim_end_matches(|character: char| ")]>\"'*,;:!?.".contains(character)))
            } else {
                (trimmed.starts_with('/') || trimmed.starts_with("~/")).then_some(trimmed)
            }
        })
}

/// The files an answer names in its text: its links and pictures, and the paths it writes out.
/// Code blocks are left alone.
pub(super) fn files_in_text(text: &str, directory: &Path) -> Vec<AgentFile> {
    let mut files = Vec::new();
    let mut in_code_block = false;
    let mut in_link = 0_usize;
    for event in TextMergeStream::new(Parser::new(text)) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => in_code_block = true,
            Event::End(TagEnd::CodeBlock) => in_code_block = false,
            Event::Start(Tag::Link { dest_url, .. }) => {
                in_link += 1;
                files.extend(linked_file(&dest_url, directory, false));
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                in_link += 1;
                files.extend(linked_file(&dest_url, directory, true));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => in_link = in_link.saturating_sub(1),
            Event::Code(code) if in_link == 0 && code.contains('/') => {
                if !code.contains("://") && !code.contains(char::is_whitespace) {
                    files.extend(linked_file(&code, directory, false));
                }
            }
            Event::Text(text) if in_link == 0 && !in_code_block => {
                for path in bare_paths(&text) {
                    let expanded = path
                        .strip_prefix("~/")
                        .map(|rest| util::paths::home_dir().join(rest));
                    let path = expanded
                        .as_deref()
                        .map(Path::to_string_lossy)
                        .unwrap_or(path.into());
                    files.extend(linked_file(&path, directory, false));
                }
            }
            _ => {}
        }
    }
    files
}

/// `files` with their paths made whole, each once.
pub(super) fn resolved(
    files: impl IntoIterator<Item = AgentFile>,
    directory: &Path,
) -> Vec<AgentFile> {
    let mut known = HashSet::new();
    files
        .into_iter()
        .filter_map(|mut file| {
            if let FileSource::Local(path) = &mut file.source {
                *path = directory.join(&path).components().collect::<PathBuf>();
            }
            known.insert(file.source.clone()).then_some(file)
        })
        .collect()
}

/// The files of one answer, kept while its text arrives. A finished paragraph is read once, so a
/// new piece of the answer costs no more in a long one than in a short one.
#[derive(Default)]
pub(super) struct AnswerFiles {
    /// The length of the text and the number of files sent with it, as last seen.
    seen: Option<(usize, usize)>,
    /// Up to where the text is read for good, and what it names, each file once.
    read: usize,
    named: Vec<AgentFile>,
    known: HashSet<FileSource>,
    /// What the paragraph that still grows names besides those.
    growing: Vec<AgentFile>,
    is_changed: bool,
    /// Up to where the lines are looked at for the end of a paragraph.
    scanned: usize,
    /// The code block that is open: its marker, how many of them open it, and where it starts.
    fence: Option<(char, usize, usize)>,
    after_blank_line: bool,
    files: Rc<[AgentFile]>,
}

/// Whether a line at the margin starts what can be read without the lines before it.
fn starts_block(line: &str) -> bool {
    let after_number = line.trim_start_matches(|character: char| character.is_ascii_digit());
    line.starts_with("- ")
        || line.starts_with("* ")
        || line.starts_with('|')
        || (after_number.len() < line.len() && after_number.starts_with(". "))
}

fn fence_length(line: &str, marker: char) -> usize {
    line.chars()
        .take_while(|character| *character == marker)
        .count()
}

impl AnswerFiles {
    pub(super) fn update(
        &mut self,
        text: &str,
        sent: &[AgentFile],
        directory: &Path,
    ) -> Rc<[AgentFile]> {
        if self.seen == Some((text.len(), sent.len())) {
            return self.files.clone();
        }
        let sent_before = self.seen.map(|(_, sent)| sent);
        if self.seen.is_some_and(|(length, _)| text.len() < length)
            || !text.is_char_boundary(self.scanned)
        {
            *self = Self::default();
        }
        self.seen = Some((text.len(), sent.len()));
        self.read_finished_paragraphs(text, directory);
        // Code is left alone, so an open block is not read at all.
        let end = self.fence.map_or(text.len(), |(_, _, start)| start);
        let mut growing = resolved(
            files_in_text(text.get(self.read..end).unwrap_or_default(), directory),
            directory,
        );
        growing.retain(|file| !self.known.contains(&file.source));
        // Most pieces of an answer name nothing new, and then the list stays as it is.
        if self.is_changed || growing != self.growing || sent_before != Some(sent.len()) {
            self.is_changed = false;
            self.growing = growing;
            self.files = resolved(
                sent.iter().chain(&self.named).chain(&self.growing).cloned(),
                directory,
            )
            .into();
        }
        self.files.clone()
    }

    fn read_finished_paragraphs(&mut self, text: &str, directory: &Path) {
        let rest = text.get(self.scanned..).unwrap_or_default();
        for line in rest.split_inclusive('\n') {
            if !line.ends_with('\n') {
                break;
            }
            let start = self.scanned;
            self.scanned += line.len();
            let trimmed = line.trim();
            if let Some((marker, length, _)) = self.fence {
                if fence_length(trimmed, marker) >= length
                    && trimmed.trim_start_matches(marker).is_empty()
                {
                    self.fence = None;
                }
                continue;
            }
            if trimmed.is_empty() {
                self.after_blank_line = true;
                continue;
            }
            // An indented line goes on with what is above it.
            if !line.starts_with(char::is_whitespace)
                && (self.after_blank_line || starts_block(line))
                && let Some(finished) = text.get(self.read..start)
            {
                for file in resolved(files_in_text(finished, directory), directory) {
                    if self.known.insert(file.source.clone()) {
                        self.named.push(file);
                        self.is_changed = true;
                    }
                }
                self.read = start;
            }
            self.after_blank_line = false;
            self.fence = ['`', '~']
                .into_iter()
                .map(|marker| (marker, fence_length(trimmed, marker)))
                // After backticks no other may follow on the line: ```npm test``` is code in
                // a sentence.
                .find(|(marker, length)| {
                    *length >= 3
                        && !(*marker == '`' && trimmed.trim_start_matches('`').contains('`'))
                })
                .map(|(marker, length)| (marker, length, start));
        }
    }
}

/// A picture and the size it is shown in.
type Thumbnail = (Arc<RenderImage>, Size<f32>);

#[derive(Default, Clone)]
struct Preview {
    detail: SharedString,
    thumbnail: Option<Thumbnail>,
    is_missing: bool,
    is_folder: bool,
}

impl Preview {
    fn missing(reason: &'static str) -> Self {
        Self {
            detail: reason.into(),
            thumbnail: None,
            is_missing: true,
            is_folder: false,
        }
    }

    fn of_size(size: u64) -> Self {
        Self {
            detail: spaced_size(size).into(),
            thumbnail: None,
            is_missing: false,
            is_folder: false,
        }
    }
}

fn spaced_size(size: u64) -> String {
    let mut text = format_file_size(size, true);
    if let Some(unit) = text.find(|character: char| character.is_alphabetic()) {
        text.insert(unit, ' ');
    }
    text
}

fn picture_thumbnail(bytes: &[u8], svg_renderer: &SvgRenderer) -> Result<Thumbnail> {
    if let Ok(picture) = decode_picture(bytes) {
        let shown = file_shown_size(gpui::size(picture.width(), picture.height()));
        return Ok((Arc::new(rendered(picture, shown)), shown));
    }
    let svg = svg_renderer
        .parse_svg(bytes)
        .map_err(|error| anyhow::Error::msg(error.to_string()))?;
    let natural = svg.size();
    let natural = gpui::size(
        natural.width.max(1.).round() as u32,
        natural.height.max(1.).round() as u32,
    );
    let shown = file_shown_size(natural);
    let width = (shown.width * KEPT_SCALE).ceil().max(1.) as i32;
    let height = (shown.height * KEPT_SCALE).ceil().max(1.) as i32;
    let frame = svg_renderer
        .render_parsed(
            &svg,
            SvgSize::ExactSize(gpui::size(DevicePixels(width), DevicePixels(height))),
        )
        .map_err(|error| anyhow::Error::msg(error.to_string()))?;
    Ok((frame, shown))
}

fn video_thumbnail(path: &Path) -> Result<Thumbnail> {
    let poster = media_viewer::video_poster(path, POSTER_WIDTH, POSTER_HEIGHT)?;
    let pixels = poster.size(0);
    let shown = file_shown_size(gpui::size(
        pixels.width.0.unsigned_abs(),
        pixels.height.0.unsigned_abs(),
    ));
    Ok((Arc::new(poster), shown))
}

/// Takes long, and belongs into the background.
async fn preview_of(file: AgentFile, fs: Arc<dyn Fs>, svg_renderer: SvgRenderer) -> Preview {
    match &file.source {
        FileSource::Local(path) => {
            let metadata = match fs.metadata(path).await {
                Ok(Some(metadata)) => metadata,
                Ok(None) => return Preview::missing("File not found"),
                Err(error) => {
                    log::warn!("cannot read {}: {error:#}", path.display());
                    return Preview::missing(PICTURE_CANNOT_BE_READ);
                }
            };
            if metadata.is_dir {
                return Preview {
                    detail: "Folder".into(),
                    is_folder: true,
                    ..Preview::default()
                };
            }
            let mut preview = Preview::of_size(metadata.len);
            match file.kind() {
                FileKind::Image if metadata.len <= MAX_THUMBNAIL_BYTES => {
                    match fs.load_bytes(path).await {
                        Ok(bytes) => {
                            preview.thumbnail = picture_thumbnail(&bytes, &svg_renderer).log_err();
                        }
                        Err(error) => {
                            log::warn!("cannot read {}: {error:#}", path.display());
                            return Preview::missing(PICTURE_CANNOT_BE_READ);
                        }
                    }
                }
                FileKind::Video => preview.thumbnail = video_thumbnail(path).log_err(),
                FileKind::Image | FileKind::Audio | FileKind::Other => {}
            }
            preview
        }
        FileSource::Remote(url) => Preview {
            detail: url.clone(),
            ..Preview::default()
        },
        FileSource::Data { data, is_base64 } => {
            let bytes = match data_bytes(data, *is_base64) {
                Ok(bytes) => bytes,
                Err(error) => {
                    log::warn!("cannot read {}: {error:#}", file.name);
                    return Preview::missing(PICTURE_CANNOT_BE_READ);
                }
            };
            let mut preview = Preview::of_size(bytes.len() as u64);
            if file.kind() == FileKind::Image {
                preview.thumbnail = picture_thumbnail(&bytes, &svg_renderer).log_err();
            }
            preview
        }
    }
}

fn data_bytes(data: &str, is_base64: bool) -> Result<Vec<u8>> {
    if is_base64 {
        BASE64_STANDARD
            .decode(data)
            .context("the file is not base64")
    } else {
        Ok(data.as_bytes().to_vec())
    }
}

struct CardState {
    preview: Preview,
    _loading: Task<()>,
    _release: Subscription,
}

impl CardState {
    fn new(file: AgentFile, is_typing: bool, cx: &mut Context<Self>) -> Self {
        let key = remembered::key(&file.source);
        let recalled = remembered::recall(key, cx);
        // Its place is taken, so the frame that fills it is read even while the agent types.
        let is_awaited = recalled.is_none() && remembered::size(key, cx).is_some();
        let svg_renderer = cx.svg_renderer();
        let preview = AppState::try_global(cx)
            .filter(|_| !is_typing || is_awaited)
            .map(|app_state| {
                cx.background_spawn(preview_of(file, app_state.fs.clone(), svg_renderer))
            });
        Self {
            preview: recalled.unwrap_or_default(),
            _loading: cx.spawn(async move |this, cx| {
                let Some(preview) = preview else {
                    return;
                };
                let preview = preview.await;
                this.update(cx, |this, cx| {
                    remembered::remember(key, &preview, cx);
                    this.preview = preview;
                    cx.notify();
                })
                .ok();
            }),
            // A frame the cache let go of while the card showed it was painted again.
            _release: cx.on_release(move |this, cx| {
                if let Some((frame, _)) = this.preview.thumbnail.take()
                    && !remembered::keeps(key, &frame, cx)
                {
                    cx.drop_image(frame, None);
                }
            }),
        }
    }
}

/// Writes a file that came with a message to the disk, so that it can be opened like any other.
/// Nothing runs it: it is only read by what shows it.
async fn save(data: SharedString, is_base64: bool, name: &str, fs: Arc<dyn Fs>) -> Result<PathBuf> {
    let bytes = data_bytes(&data, is_base64)?;
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    let folder = paths::temp_dir()
        .join("agent-files")
        .join(format!("{:x}", hasher.finish()));
    let name = Path::new(name)
        .file_name()
        .context("the file has no usable name")?;
    let path = folder.join(name);
    fs.create_dir(&folder).await?;
    fs.write(&path, &bytes).await?;
    Ok(path)
}

fn is_media(kind: FileKind) -> bool {
    matches!(kind, FileKind::Image | FileKind::Video)
}

/// Pictures and videos open in the panel beside the conversation, the rest in the editor.
fn open_path(path: PathBuf, timeline: &WeakEntity<Timeline>, window: &mut Window, cx: &mut App) {
    if is_media(FileKind::of(&path)) {
        timeline
            .update(cx, |_, cx| cx.emit(TimelineEvent::OpenFile(path)))
            .ok();
    } else {
        let project = timeline.upgrade().map(|timeline| {
            timeline
                .read(cx)
                .thread
                .read(cx)
                .working_directory()
                .to_path_buf()
        });
        links::open_file(
            util::paths::PathWithPosition::from_path(path),
            project,
            window,
            cx,
        );
    }
}

fn open(file: &AgentFile, timeline: &WeakEntity<Timeline>, window: &mut Window, cx: &mut App) {
    match &file.source {
        FileSource::Local(path) => open_path(path.clone(), timeline, window, cx),
        FileSource::Remote(url) => {
            // Other schemes could start a program.
            if ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| url.starts_with(scheme))
            {
                cx.open_url(url);
            }
        }
        FileSource::Data { data, is_base64 } => {
            let Some(app_state) = AppState::try_global(cx) else {
                return;
            };
            let (data, is_base64, name) = ((**data).clone(), *is_base64, file.name.clone());
            let timeline = timeline.clone();
            window
                .spawn(cx, async move |cx| {
                    let path = cx
                        .background_spawn(async move {
                            save(data, is_base64, &name, app_state.fs.clone()).await
                        })
                        .await?;
                    cx.update(|window, cx| open_path(path, &timeline, window, cx))
                })
                .detach_and_log_err(cx);
        }
    }
}

pub(super) fn file_menu(
    file: &AgentFile,
    is_missing: bool,
    project: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Entity<ContextMenu> {
    let source = file.source.clone();
    ContextMenu::build(window, cx, move |menu, _, _| match source {
        FileSource::Local(path) => {
            let revealed = path.clone();
            let copied = path.to_string_lossy().into_owned();
            let open_project = project.clone();
            menu.item(
                ui::ContextMenuEntry::new("Open in Editor")
                    .disabled(is_missing)
                    .handler(move |window, cx| {
                        open_in_editor::show_file_in_editor(
                            path.clone(),
                            open_project.clone(),
                            None,
                            window,
                            cx,
                        )
                    }),
            )
            .item(
                ui::ContextMenuEntry::new(ui::utils::reveal_in_file_manager_label(false))
                    .disabled(is_missing)
                    .handler(move |window, cx| {
                        if let Some(app_state) = AppState::try_global(cx) {
                            inspector::reveal_in_file_manager(
                                app_state.fs.clone(),
                                revealed.clone(),
                                open_in_editor::FILE_IS_MISSING,
                                window,
                                cx,
                            );
                        }
                    }),
            )
            .entry("Copy Path", None, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))
            })
        }
        FileSource::Remote(url) => menu.entry("Copy Link", None, move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()))
        }),
        FileSource::Data { .. } => menu,
    })
}

pub(super) type PressedFile = Rc<dyn Fn(AgentFile, bool, &mut App)>;

/// A picture, or the first frame of a video, with nothing around it.
fn picture(
    selector: &str,
    file: &AgentFile,
    detail: SharedString,
    frame: Option<Arc<RenderImage>>,
    shown: Size<f32>,
) -> (Div, Option<SharedString>) {
    let play = (file.kind() == FileKind::Video).then(|| {
        let selector = format!("{selector}-play");
        div()
            .debug_selector(move || selector)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(gpui::black().opacity(0.62))
                    .child(
                        Icon::new(IconName::PlayFilled)
                            .size(IconSize::Medium)
                            .color(Color::Custom(gpui::white())),
                    ),
            )
    });
    let ready = format!("{selector}-thumbnail-ready");
    let tooltip = if detail.is_empty() {
        file.name.to_string()
    } else {
        format!("{} · {detail}", file.name)
    };
    let picture = div()
        .relative()
        .flex_none()
        .w(px(shown.width))
        .max_w_full()
        .aspect_ratio(shown.width / shown.height)
        .rounded(GLASS_RADIUS_MEDIUM)
        .overflow_hidden()
        .children(frame.map(|frame| {
            div()
                .debug_selector(move || ready)
                .absolute()
                .inset_0()
                .child(img(frame).size_full().object_fit(ObjectFit::Contain))
        }))
        .children(play);
    (picture, Some(tooltip.into()))
}

/// Every other file, and one that cannot be shown: a line with its name and size.
fn row_of_text(
    selector: &str,
    file: &AgentFile,
    detail: SharedString,
    is_missing: bool,
    is_folder: bool,
    cx: &App,
) -> (Div, Option<SharedString>) {
    let kind = file.kind();
    let icon = if is_folder {
        IconName::Folder
    } else {
        match kind {
            FileKind::Image => IconName::Image,
            FileKind::Video => IconName::PlayOutlined,
            FileKind::Audio | FileKind::Other => IconName::File,
        }
    };
    let icon_color = if is_missing {
        Color::Disabled
    } else {
        Color::Muted
    };
    // A video that was read and has no frame is as little to be seen as a missing file.
    let is_muted = is_missing || (kind == FileKind::Video && !detail.is_empty());
    let colors = cx.theme().colors();
    let name_color = if is_muted {
        colors.text_muted
    } else {
        colors.text
    };
    let missing = format!("{selector}-missing");
    let row = div().min_w_0().mx(px(-8.)).child(
        ListItem::new(SharedString::from(format!("{selector}-row")))
            .rounded()
            .horizontal_padding(px(8.), px(8.))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(Icon::new(icon).size(IconSize::Medium).color(icon_color))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .agent_text(AgentText::Body, cx)
                            .text_color(name_color)
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .when(is_missing, |this| this.debug_selector(move || missing))
                            .flex_none()
                            .agent_text(AgentText::Caption, cx)
                            .text_color(colors.text_placeholder)
                            .child(detail),
                    ),
            ),
    );
    (row, None)
}

#[derive(IntoElement)]
struct FileCard {
    /// A row of the conversation has a menu of its own, which takes the right click before the
    /// card. So the card says that the click was on it.
    on_right_press: PressedFile,
    selector: String,
    file: AgentFile,
    /// The agent may still be writing the file, so it is read again once the turn ends.
    is_typing: bool,
    timeline: WeakEntity<Timeline>,
    /// The picture files of its row, which the viewer goes through.
    gallery: Arc<[PathBuf]>,
}

impl RenderOnce for FileCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            on_right_press,
            selector,
            file,
            is_typing,
            timeline,
            gallery,
        } = self;
        let mut hasher = DefaultHasher::new();
        (&file, is_typing).hash(&mut hasher);
        let key = ElementId::NamedInteger(selector.clone().into(), hasher.finish());
        let state = window.use_keyed_state(key.clone(), cx, |_, cx| {
            CardState::new(file.clone(), is_typing, cx)
        });
        let project = timeline.upgrade().map(|timeline| {
            timeline
                .read(cx)
                .thread
                .read(cx)
                .working_directory()
                .to_path_buf()
        });
        let preview = &state.read(cx).preview;
        let (detail, thumbnail, is_missing, is_folder) = (
            preview.detail.clone(),
            preview.thumbnail.clone(),
            preview.is_missing,
            preview.is_folder,
        );
        let remembered = detail
            .is_empty()
            .then(|| remembered::size(remembered::key(&file.source), cx))
            .flatten();
        let shown = match (thumbnail, remembered) {
            (Some((frame, shown)), _) => picture(&selector, &file, detail, Some(frame), shown),
            (None, Some(shown)) => picture(&selector, &file, detail, None, shown),
            (None, None) => row_of_text(&selector, &file, detail, is_missing, is_folder, cx),
        };
        let (shown, tooltip) = shown;
        let is_row = tooltip.is_none();
        let card = shown
            .id(key.clone())
            .debug_selector(move || selector)
            .cursor_pointer()
            .when_some(tooltip, |this, tooltip| {
                this.tooltip(Tooltip::text(tooltip))
            })
            .capture_any_mouse_down({
                let file = file.clone();
                move |event, _, cx| {
                    if event.button == MouseButton::Right {
                        on_right_press(file.clone(), is_missing, cx);
                    }
                }
            })
            .on_click({
                let file = file.clone();
                move |_, window, cx| {
                    if !view_picture(&file, &gallery, window, cx) {
                        open(&file, &timeline, window, cx)
                    }
                }
            });
        let menu = right_click_menu(key)
            .trigger(move |_, _, _| card)
            .menu(move |window, cx| file_menu(&file, is_missing, project.clone(), window, cx));
        // A row has its line to itself; pictures stand side by side.
        div()
            .max_w_full()
            .min_w_0()
            .when(is_row, |this| this.w_full().flex().flex_col())
            .child(menu)
    }
}

/// The key of a picture whose size is worth reading ahead: one that is not known yet.
pub(super) fn unsized_picture(file: &AgentFile, cx: &App) -> Option<u64> {
    if file.kind() != FileKind::Image || matches!(file.source, FileSource::Remote(_)) {
        return None;
    }
    let key = remembered::key(&file.source);
    remembered::size(key, cx).is_none().then_some(key)
}

/// Reads the size `source` is shown in from the header of its picture. Belongs into the
/// background.
pub(super) async fn read_size(source: FileSource, fs: Arc<dyn Fs>) -> Option<Size<f32>> {
    let size = match source {
        FileSource::Local(path) => {
            let metadata = fs.metadata(&path).await.log_err()??;
            if metadata.is_dir || metadata.len > MAX_THUMBNAIL_BYTES {
                return None;
            }
            size_in(BufReader::new(fs.open_sync(&path).await.log_err()?))
        }
        FileSource::Data { data, is_base64 } => {
            size_in(Cursor::new(data_bytes(&data, is_base64).log_err()?))
        }
        FileSource::Remote(_) => None,
    };
    size.map(file_shown_size)
}

pub(super) fn remember_size(key: u64, shown: Size<f32>, cx: &mut App) {
    remembered::remember_size(key, shown, cx);
}

/// Whether `source` was read and takes its place at once from now on.
#[cfg(test)]
pub(super) fn has_known_size(source: &FileSource, cx: &App) -> bool {
    remembered::size(remembered::key(source), cx).is_some()
}

fn is_viewed_picture(path: &Path) -> bool {
    FileKind::of(path) == FileKind::Image
}

/// Shows a picture file large over the window. Returns whether `file` is one.
fn view_picture(file: &AgentFile, gallery: &[PathBuf], window: &mut Window, cx: &mut App) -> bool {
    let FileSource::Local(path) = &file.source else {
        return false;
    };
    let Some(index) = gallery.iter().position(|picture| picture == path) else {
        return false;
    };
    let pictures = gallery.iter().cloned().map(ViewedPicture::File).collect();
    window.dispatch_action(Box::new(ViewPictures { pictures, index }), cx);
    true
}

/// Draws the cards of `files` below each other; `prefix` tells them from those of every other row.
pub(super) fn render_file_cards(
    prefix: &str,
    files: &[AgentFile],
    is_typing: bool,
    timeline: WeakEntity<Timeline>,
) -> Option<AnyElement> {
    let target = timeline.clone();
    let on_right_press: PressedFile = Rc::new(move |file, is_missing, cx| {
        target
            .update(cx, |timeline, _| {
                timeline.pressed_file = Some((file, is_missing))
            })
            .ok();
    });
    let gallery: Arc<[PathBuf]> = files
        .iter()
        .filter_map(|file| match &file.source {
            FileSource::Local(path) if is_viewed_picture(path) => Some(path.clone()),
            FileSource::Local(_) | FileSource::Remote(_) | FileSource::Data { .. } => None,
        })
        .collect();
    (!files.is_empty()).then(|| {
        h_flex()
            .flex_wrap()
            .w_full()
            .min_w_0()
            .items_start()
            .gap(BLOCK_GAP)
            .children(files.iter().enumerate().map(|(index, file)| FileCard {
                on_right_press: on_right_press.clone(),
                selector: format!("{prefix}-file-{index}"),
                file: file.clone(),
                is_typing,
                timeline: timeline.clone(),
                gallery: gallery.clone(),
            }))
            .into_any_element()
    })
}

impl ThreadView {
    pub(super) fn open_in_panel(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(window, cx);
        if let Some(inspector) = self.inspector.as_ref() {
            inspector.update(cx, move |inspector, cx| {
                inspector.open_file(path, window, cx)
            });
        }
    }

    pub(super) fn window_visibility_changed(
        &mut self,
        visibility: WindowVisibility,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if visibility.is_visible() {
            cx.notify();
        } else {
            self.pause_media(cx);
        }
    }

    /// Stops what would go on being heard although the session or its panel is out of sight.
    pub(crate) fn pause_media(&mut self, cx: &mut Context<Self>) {
        if let Some(inspector) = &self.inspector {
            inspector.update(cx, |inspector, cx| inspector.pause_videos(cx));
        }
    }
}

impl AgentSession {
    /// Notes when the session that was shown was last worked in, and silences it.
    pub(crate) fn leave(&mut self, now: Instant, cx: &mut App) {
        self.last_worked = now;
        self.view
            .clone()
            .update(cx, |view, cx| view.pause_media(cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_has_a_space_before_its_unit() {
        assert_eq!(spaced_size(2100), "2.1 KB");
        assert_eq!(spaced_size(3), "3 B");
    }

    #[test]
    fn backticks_around_words_on_one_line_open_no_block() {
        let mut answer = AnswerFiles::default();
        let files = answer.update(
            "```npm test```\n\nSee ./yes.mp4\n",
            &[],
            Path::new("/code/app"),
        );
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn a_code_block_ends_with_as_many_marks_as_opened_it() {
        let text = "````md\n```\n./no.mp4\n```\n````\n\nSee ./yes.mp4\n\nThen ./too.mp4\n";
        let mut answer = AnswerFiles::default();
        let files = answer.update(text, &[], Path::new("/code/app"));
        let names = files
            .iter()
            .map(|file| file.name.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(names, ["yes.mp4", "too.mp4"]);
    }

    #[test]
    fn an_answer_that_arrives_in_pieces_names_the_same_files() {
        let text = "See [a](out/a.mp4).\nStill `out/b.png`.\n\n```sh\nplay /tmp/no.mp4\n\n\
            [no](out/no.zip)\n```\n- ![c](out/c.png)\n- and [again](out/a.mp4)\n\n  \
            goes on with ./d.pdf\n\n| e |\n|---|\n| [e](out/e.zip) |\n\nLast ./f.mp3";
        let directory = Path::new("/code/app");
        let whole = resolved(files_in_text(text, directory), directory);
        assert_eq!(whole.len(), 6);
        let mut answer = AnswerFiles::default();
        let mut files = answer.update("", &[], directory);
        for (end, character) in text.char_indices() {
            let end = end + character.len_utf8();
            files = answer.update(&text[..end], &[], directory);
        }
        assert_eq!(&files[..], &whole[..]);
        assert!(
            answer.read > text.len() / 2,
            "finished paragraphs are not read again"
        );
    }
}
