//! A file an agent sent, however its harness sends it: a block of the protocol, a tool's own
//! arguments, or the result of an MCP tool.

use agent_client_protocol_schema::v1::ToolCallContent;
use gpui::Context;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

use agent_client_protocol_schema::v1::{ContentBlock, EmbeddedResourceResource};
use gpui::SharedString;
use serde_json::Value;
use url::Url;

/// Claude Code's tool that hands files to the user.
const SEND_FILE_TOOL: &str = "SendUserFile";

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum FileSource {
    /// Relative paths start in the session's folder.
    Local(PathBuf),
    /// Only opened when the user asks, never fetched.
    Remote(SharedString),
    /// The file came with the message.
    Data { data: FileData, is_base64: bool },
}

/// The bytes of a file that came with a message, megabytes of them at times. They are hashed once,
/// because cards are compared and hashed for every frame.
#[derive(Clone)]
pub struct FileData {
    text: SharedString,
    hash: u64,
}

#[cfg(test)]
thread_local! {
    pub(crate) static HASHED_FILES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl From<&str> for FileData {
    fn from(text: &str) -> Self {
        #[cfg(test)]
        HASHED_FILES.set(HASHED_FILES.get() + 1);
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        Self {
            text: text.to_string().into(),
            hash: hasher.finish(),
        }
    }
}

impl std::ops::Deref for FileData {
    type Target = SharedString;

    fn deref(&self) -> &SharedString {
        &self.text
    }
}

impl PartialEq for FileData {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.text.len() == other.text.len()
    }
}

impl Eq for FileData {}

impl Hash for FileData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct AgentFile {
    pub source: FileSource,
    pub name: SharedString,
}

impl std::fmt::Debug for AgentFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let source = match &self.source {
            FileSource::Local(path) => path.to_string_lossy().into_owned(),
            FileSource::Remote(url) => url.to_string(),
            FileSource::Data { data, .. } => format!("{} bytes of data", data.len()),
        };
        write!(formatter, "AgentFile({}, {source})", self.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Image,
    Video,
    Audio,
    Other,
}

const IMAGE_EXTENSIONS: &[&str] = &[
    "avif", "bmp", "gif", "ico", "jpeg", "jpg", "png", "svg", "tif", "tiff", "webp",
];
const AUDIO_EXTENSIONS: &[&str] = &["aac", "aiff", "flac", "m4a", "mp3", "oga", "opus", "wav"];

impl FileKind {
    pub fn of(path: &Path) -> Self {
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if IMAGE_EXTENSIONS.contains(&extension.as_str()) {
            Self::Image
        } else if media_viewer::is_video_path(path) {
            Self::Video
        } else if AUDIO_EXTENSIONS.contains(&extension.as_str()) {
            Self::Audio
        } else {
            Self::Other
        }
    }
}

impl AgentFile {
    pub fn local(path: PathBuf) -> Self {
        Self {
            name: name_of(&path),
            source: FileSource::Local(path),
        }
    }

    /// The file that `uri` points to: a path, a `file:` or `data:` URL, or anything else,
    /// which is left where it is.
    pub fn of_uri(uri: &str, name: Option<&str>) -> Self {
        let mut file = if let Some(path) = Url::parse(uri)
            .ok()
            .filter(|url| url.scheme() == "file")
            .and_then(|url| url.to_file_path().ok())
        {
            Self::local(path)
        } else if let Some((mime, data)) = uri
            .strip_prefix("data:")
            .and_then(|rest| rest.split_once(";base64,"))
        {
            Self {
                name: format!("file.{}", extension_of_mime(mime)).into(),
                source: FileSource::Data {
                    data: data.into(),
                    is_base64: true,
                },
            }
        } else if uri.contains("://") || uri.starts_with("mailto:") || uri.starts_with("data:") {
            let path = uri.split(['?', '#']).next().unwrap_or(uri);
            Self {
                name: name_of(Path::new(path.trim_end_matches('/'))),
                source: FileSource::Remote(uri.to_string().into()),
            }
        } else {
            Self::local(PathBuf::from(uri))
        };
        // Codex names a link after its whole path.
        if let Some(name) = name.filter(|name| !name.is_empty() && !name.contains(['/', '\\'])) {
            file.name = name.to_string().into();
        }
        file
    }

    /// The file in a block of the protocol. Pictures are shown as pictures instead.
    pub fn of(content: &ContentBlock) -> Option<Self> {
        match content {
            ContentBlock::ResourceLink(link) => Some(Self::of_uri(&link.uri, Some(&link.name))),
            ContentBlock::Audio(audio) => Some(Self {
                name: format!("audio.{}", extension_of_mime(&audio.mime_type)).into(),
                source: FileSource::Data {
                    data: audio.data.as_str().into(),
                    is_base64: true,
                },
            }),
            ContentBlock::Resource(resource) => {
                let (uri, data, is_base64) = match &resource.resource {
                    EmbeddedResourceResource::TextResourceContents(text) => {
                        (&text.uri, &text.text, false)
                    }
                    EmbeddedResourceResource::BlobResourceContents(blob) => {
                        (&blob.uri, &blob.blob, true)
                    }
                    _ => return None,
                };
                let file = Self::of_uri(uri, None);
                if matches!(file.source, FileSource::Local(_)) && uri.starts_with("file:") {
                    return Some(file);
                }
                Some(Self {
                    name: name_of(Path::new(uri)),
                    source: FileSource::Data {
                        data: data.as_str().into(),
                        is_base64,
                    },
                })
            }
            _ => None,
        }
    }

    pub fn kind(&self) -> FileKind {
        match &self.source {
            FileSource::Local(path) => FileKind::of(path),
            FileSource::Remote(url) => {
                FileKind::of(Path::new(url.split(['?', '#']).next().unwrap_or_default()))
            }
            FileSource::Data { .. } => FileKind::of(Path::new(self.name.as_ref())),
        }
    }
}

/// The files a tool names in its arguments or in the result of the MCP server it called.
pub fn files_of_raw(
    tool_name: Option<&str>,
    raw_input: Option<&Value>,
    raw_output: Option<&Value>,
) -> Vec<AgentFile> {
    let mut files = Vec::new();
    if tool_name == Some(SEND_FILE_TOOL)
        && let Some(paths) = raw_input
            .and_then(|input| input.get("files"))
            .and_then(Value::as_array)
    {
        files.extend(
            paths
                .iter()
                .filter_map(Value::as_str)
                .map(|path| AgentFile::of_uri(path, None)),
        );
    }
    // Codex passes what an MCP tool returned on only here.
    if let Some(blocks) =
        raw_output.and_then(|output| output.get("result")?.get("content")?.as_array())
    {
        for block in blocks {
            let file = match serde_json::from_value::<ContentBlock>(block.clone()) {
                Ok(ContentBlock::Image(image)) => Some(AgentFile {
                    name: format!("image.{}", extension_of_mime(&image.mime_type)).into(),
                    source: FileSource::Data {
                        data: image.data.as_str().into(),
                        is_base64: true,
                    },
                }),
                Ok(block) => AgentFile::of(&block),
                Err(_) => None,
            };
            files.extend(file);
        }
    }
    files
}

fn name_of(path: &Path) -> SharedString {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
        .into()
}

fn extension_of_mime(mime: &str) -> &str {
    match mime.split(';').next().unwrap_or_default() {
        "audio/mpeg" => "mp3",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/mp4" => "m4a",
        "image/jpeg" => "jpg",
        "image/svg+xml" => "svg",
        "video/quicktime" => "mov",
        "text/plain" => "txt",
        mime => mime
            .rsplit_once('/')
            .map(|(_, subtype)| subtype)
            .filter(|subtype| {
                !subtype.is_empty() && subtype.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
            .unwrap_or("bin"),
    }
}

use agent_image::AgentImage;

use super::{AgentThread, ThreadEntry, ToolEntry, ToolOutput};

impl ToolEntry {
    /// The files named in the tool's arguments or raw result.
    pub fn sent_files(&self) -> Vec<AgentFile> {
        files_of_raw(
            self.tool_name.as_deref(),
            self.raw_input.as_ref(),
            self.raw_output.as_ref(),
        )
    }

    pub fn has_files(&self) -> bool {
        !self.files.is_empty() || !self.reading(Self::sent_files).is_empty()
    }

    pub fn plan_text(&self) -> Option<SharedString> {
        // The output of a refused plan is what the agent tells its model about the refusal.
        let proposed = self
            .raw_input
            .as_ref()
            .and_then(|input| input.get("plan"))
            .and_then(|plan| plan.as_str())
            .map(|plan| SharedString::from(plan.to_string()));
        proposed
            .or_else(|| self.output.as_ref().and_then(ToolOutput::as_ref).cloned())
            .filter(|plan| !plan.trim().is_empty())
    }
}

impl AgentThread {
    /// The files that came with an answer.
    pub(crate) fn answer_files(&self, index: usize) -> &[AgentFile] {
        if self.stored_tail.is_some() {
            return &[];
        }
        self.entries.answer_files(index)
    }

    pub(super) fn add_answer_image(
        &mut self,
        image: AgentImage,
        message_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.open_answer_for_attachment(message_id, cx);
        self.entries.add_answer_image(image);
    }

    pub(super) fn add_answer_file(
        &mut self,
        file: AgentFile,
        message_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.open_answer_for_attachment(message_id, cx);
        self.entries.add_answer_file(file);
    }

    fn open_answer_for_attachment(&mut self, message_id: Option<String>, cx: &mut Context<Self>) {
        let starts_message = message_id.is_some() && message_id != self.assistant_message_id;
        if starts_message {
            self.assistant_message_id = message_id;
        }
        if starts_message || !matches!(self.entries.last(), Some(ThreadEntry::Assistant { .. })) {
            self.push_assistant_text("", cx);
        }
    }
}

pub(super) fn files_of(content: &[ToolCallContent]) -> Vec<AgentFile> {
    content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Content(content) => AgentFile::of(&content.content),
            _ => None,
        })
        .collect()
}
