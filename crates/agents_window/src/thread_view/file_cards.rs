//! The files an agent sent, as cards below its answer or its step. What a card shows of its file is
//! read in the background, and only while the card is in sight.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context as _, Result};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use fs::Fs;
use gpui::{
    App, ClipboardItem, Context, ElementId, MouseButton, ObjectFit, RenderImage, RenderOnce,
    StyledImage as _, Subscription, Task, WeakEntity, Window, img,
};
use pulldown_cmark::{Event, Parser, Tag, TagEnd, TextMergeStream};
use ui::{ContextMenu, prelude::*, right_click_menu};
use util::{ResultExt as _, size::format_file_size};
use workspace::AppState;

use super::{
    links::{self, LinkTarget},
    pictures::{rendered, shown_size},
    timeline::{Timeline, TimelineEvent},
};
use crate::{
    design::{BUBBLE_RADIUS, FILE_CARD_WIDTH, THUMBNAIL_HEIGHT, THUMBNAIL_MAX_WIDTH},
    inspector, open_in_editor,
    thread::{AgentFile, FileKind, FileSource, decode_picture},
};

/// A larger picture is not read for its thumbnail.
const MAX_THUMBNAIL_BYTES: u64 = 32 * 1024 * 1024;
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

/// Whether a text can name a file at all. An answer is asked this for every piece of it that
/// arrives, so prose is not read as Markdown a second time.
fn may_name_files(text: &str) -> bool {
    text.contains("![")
        || text.match_indices('.').any(|(dot, _)| {
            let after = text.get(dot + 1..).unwrap_or_default();
            let length = after
                .find(|character: char| !character.is_ascii_alphanumeric())
                .unwrap_or(after.len());
            length > 0
                && after.get(..length).is_some_and(|extension| {
                    is_handed_over(Path::new(&format!("file.{extension}")))
                })
        })
}

/// The files an answer names in its text: its links and pictures, and the paths it writes out.
/// Code blocks are left alone.
pub(super) fn files_in_text(text: &str, directory: &Path) -> Vec<AgentFile> {
    let mut files = Vec::new();
    if !may_name_files(text) {
        return files;
    }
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
    let mut resolved: Vec<AgentFile> = Vec::new();
    for mut file in files {
        if let FileSource::Local(path) = &mut file.source {
            *path = directory.join(&path).components().collect::<PathBuf>();
        }
        if resolved.iter().all(|known| known.source != file.source) {
            resolved.push(file);
        }
    }
    resolved
}

#[derive(Default)]
struct Preview {
    detail: SharedString,
    thumbnail: Option<Arc<RenderImage>>,
    is_missing: bool,
}

impl Preview {
    fn missing(reason: &'static str) -> Self {
        Self {
            detail: reason.into(),
            thumbnail: None,
            is_missing: true,
        }
    }

    fn of_size(size: u64) -> Self {
        Self {
            detail: format_file_size(size, true).into(),
            thumbnail: None,
            is_missing: false,
        }
    }
}

fn picture_thumbnail(bytes: &[u8]) -> Result<Arc<RenderImage>> {
    let picture = decode_picture(bytes)?;
    let size = shown_size(gpui::size(picture.width(), picture.height()));
    let scale = (f32::from(THUMBNAIL_MAX_WIDTH) / size.width).min(1.);
    Ok(Arc::new(rendered(
        picture,
        gpui::size(size.width * scale, size.height * scale),
    )))
}

/// Takes long, and belongs into the background.
async fn preview_of(file: AgentFile, fs: Arc<dyn Fs>) -> Preview {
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
                    ..Preview::default()
                };
            }
            let mut preview = Preview::of_size(metadata.len);
            match file.kind() {
                FileKind::Image if metadata.len <= MAX_THUMBNAIL_BYTES => {
                    match fs.load_bytes(path).await {
                        Ok(bytes) => preview.thumbnail = picture_thumbnail(&bytes).log_err(),
                        Err(error) => {
                            log::warn!("cannot read {}: {error:#}", path.display());
                            return Preview::missing(PICTURE_CANNOT_BE_READ);
                        }
                    }
                }
                FileKind::Video => {
                    let width = f32::from(THUMBNAIL_MAX_WIDTH) as u32 * 2;
                    let height = f32::from(THUMBNAIL_HEIGHT) as u32 * 2;
                    preview.thumbnail = media_viewer::video_poster(path, width, height)
                        .log_err()
                        .map(Arc::new);
                }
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
                preview.thumbnail = picture_thumbnail(&bytes).log_err();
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
    fn new(file: AgentFile, cx: &mut Context<Self>) -> Self {
        let preview = AppState::try_global(cx)
            .map(|app_state| cx.background_spawn(preview_of(file, app_state.fs.clone())));
        Self {
            preview: Preview::default(),
            _loading: cx.spawn(async move |this, cx| {
                let Some(preview) = preview else {
                    return;
                };
                let preview = preview.await;
                this.update(cx, |this, cx| {
                    this.preview = preview;
                    cx.notify();
                })
                .ok();
            }),
            _release: cx.on_release(|this, cx| {
                if let Some(thumbnail) = this.preview.thumbnail.take() {
                    cx.drop_image(thumbnail, None);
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
        links::open_file(util::paths::PathWithPosition::from_path(path), window, cx);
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
            let (data, is_base64, name) = (data.clone(), *is_base64, file.name.clone());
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
    window: &mut Window,
    cx: &mut App,
) -> gpui::Entity<ContextMenu> {
    let source = file.source.clone();
    ContextMenu::build(window, cx, move |menu, _, _| match source {
        FileSource::Local(path) => {
            let revealed = path.clone();
            let copied = path.to_string_lossy().into_owned();
            menu.item(
                ui::ContextMenuEntry::new("Open in Editor")
                    .disabled(is_missing)
                    .handler(move |window, cx| {
                        open_in_editor::show_file_in_editor(path.clone(), window, cx)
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

#[derive(IntoElement)]
struct FileCard {
    /// A row of the conversation has a menu of its own, which takes the right click before the
    /// card. So the card says that the click was on it.
    on_right_press: PressedFile,
    selector: String,
    file: AgentFile,
    /// The agent may still be writing the file, so it is read again once the turn ends.
    is_working: bool,
    timeline: WeakEntity<Timeline>,
}

impl RenderOnce for FileCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            on_right_press,
            selector,
            file,
            is_working,
            timeline,
        } = self;
        let mut hasher = DefaultHasher::new();
        (&file, is_working).hash(&mut hasher);
        let key = ElementId::NamedInteger(selector.clone().into(), hasher.finish());
        let state =
            window.use_keyed_state(key.clone(), cx, |_, cx| CardState::new(file.clone(), cx));
        let preview = &state.read(cx).preview;
        let (detail, thumbnail, is_missing) = (
            preview.detail.clone(),
            preview.thumbnail.clone(),
            preview.is_missing,
        );
        let colors = cx.theme().colors();
        let kind = file.kind();
        let icon = match kind {
            FileKind::Image => IconName::Image,
            FileKind::Video => IconName::PlayOutlined,
            FileKind::Audio | FileKind::Other => IconName::File,
        };
        let play = (kind == FileKind::Video && !is_missing).then(|| {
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
                        .p_1()
                        .rounded_full()
                        .bg(gpui::black().opacity(0.55))
                        .child(Icon::new(IconName::PlayFilled).color(Color::Custom(gpui::white()))),
                )
        });
        let ready = format!("{selector}-thumbnail-ready");
        let picture = div()
            .relative()
            .flex_none()
            .h_full()
            .w(if is_media(kind) {
                THUMBNAIL_MAX_WIDTH
            } else {
                THUMBNAIL_HEIGHT
            })
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(colors.element_background)
            .map(|this| match thumbnail {
                Some(thumbnail) => this.child(
                    div()
                        .debug_selector(move || ready)
                        .absolute()
                        .inset_0()
                        .child(img(thumbnail).size_full().object_fit(ObjectFit::Cover)),
                ),
                None => this.child(Icon::new(icon).color(Color::Muted)),
            })
            .children(play);
        let missing = format!("{selector}-missing");
        let name = file.name.clone();
        let card = ui::raised_card(BUBBLE_RADIUS, cx)
            .id(key.clone())
            .debug_selector(move || selector)
            .flex()
            .flex_none()
            .w(FILE_CARD_WIDTH)
            .max_w_full()
            .h(THUMBNAIL_HEIGHT)
            .overflow_hidden()
            .cursor_pointer()
            .child(picture)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .px_3()
                    .child(Label::new(name).truncate())
                    .child(
                        div()
                            .when(is_missing, |this| this.debug_selector(move || missing))
                            .h_5()
                            .child(
                                Label::new(detail)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                    ),
            )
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
                move |_, window, cx| open(&file, &timeline, window, cx)
            });
        right_click_menu(key)
            .trigger(move |_, _, _| card)
            .menu(move |window, cx| file_menu(&file, is_missing, window, cx))
    }
}

/// Draws the cards of `files` below each other; `prefix` tells them from those of every other row.
pub(super) fn render_file_cards(
    prefix: &str,
    files: &[AgentFile],
    is_working: bool,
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
    (!files.is_empty()).then(|| {
        v_flex()
            .w_full()
            .min_w_0()
            .items_start()
            .gap_2()
            .children(files.iter().enumerate().map(|(index, file)| FileCard {
                on_right_press: on_right_press.clone(),
                selector: format!("{prefix}-file-{index}"),
                file: file.clone(),
                is_working,
                timeline: timeline.clone(),
            }))
            .into_any_element()
    })
}
