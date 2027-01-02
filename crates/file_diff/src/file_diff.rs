//! A text loaded for the inspector, normalized and ready to diff.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Result, anyhow};
use buffer_diff::BufferDiff;
use gpui::{App, AppContext as _, Context, Entity, Task, WeakEntity};
use language::{
    Anchor, Buffer, Capability, DiskState, File, LanguageRegistry, LineEnding, LocalFile,
    OffsetRangeExt as _, Point, ReplicaId, Rope, TextBuffer,
};
use settings::WorktreeId;
use util::{
    ResultExt as _,
    paths::PathStyle,
    rel_path::{RelPath, RelPathBuf},
};

pub struct NormalizedText {
    line_ending: LineEnding,
    rope: Rope,
}

impl NormalizedText {
    pub fn new(mut text: String) -> Self {
        let line_ending = LineEnding::detect(&text);
        LineEnding::normalize(&mut text);
        Self {
            line_ending,
            rope: Rope::from(text),
        }
    }

    fn into_buffer(self, cx: &Context<Buffer>) -> TextBuffer {
        TextBuffer::new_normalized(
            ReplicaId::LOCAL,
            cx.entity_id().as_non_zero_u64().into(),
            self.line_ending,
            self.rope,
        )
    }
}

/// Where the text is shown: its path, the path it came from, and the session folder.
pub struct DiffPath<'a> {
    pub path: &'a Path,
    pub renamed_from: Option<&'a Path>,
    pub directory: &'a Path,
}

impl<'a> DiffPath<'a> {
    pub fn new(path: &'a Path, renamed_from: Option<&'a Path>, directory: &'a Path) -> Self {
        Self {
            path,
            renamed_from,
            directory,
        }
    }
}

#[derive(Clone)]
pub struct TextDiff {
    pub buffer: Entity<Buffer>,
    pub diff: Entity<BufferDiff>,
}

impl TextDiff {
    pub fn new(
        location: DiffPath<'_>,
        text: NormalizedText,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut App,
    ) -> (Self, Task<()>) {
        let path = location.path;
        let file: Arc<dyn File> = Arc::new(DiffFile::for_path(
            path,
            location.renamed_from,
            location.directory,
        ));
        let buffer_languages = language_registry.clone();
        let buffer = cx.new(move |cx| {
            let text_buffer = text.into_buffer(cx);
            let buffer = Buffer::build(text_buffer, Some(file), Capability::ReadWrite, cx);
            if let Some(registry) = buffer_languages.clone() {
                buffer.set_language_registry(registry);
            }
            buffer
        });
        let diff = cx.new(|cx| {
            let snapshot = buffer.read(cx).snapshot();
            BufferDiff::new(&snapshot.text, None, language_registry.clone(), cx)
        });
        let colors = load_language(
            LanguageBuffers {
                buffer: buffer.downgrade(),
                base_text_buffer: diff.read(cx).base_text_buffer().downgrade(),
                path: path.to_path_buf(),
            },
            language_registry,
            cx,
        );
        (Self { buffer, diff }, colors)
    }

    pub fn set_base_text(&self, base_text: Option<Arc<str>>, cx: &mut App) -> Task<()> {
        let buffer = self.buffer.read(cx).snapshot().text;
        self.diff
            .update(cx, |diff, cx| diff.set_base_text(base_text, buffer, cx))
    }

    pub fn has_text(&self, text: &str, cx: &App) -> bool {
        let rope = self.buffer.read(cx).as_rope();
        rope.len() == text.len() && rope.starts_with(text)
    }

    pub fn set_text(&self, text: impl AsRef<str> + Send + 'static, cx: &mut App) -> Task<()> {
        let buffer = self.buffer.clone();
        let diff = buffer.update(cx, |buffer, cx| buffer.diff(text, cx));
        cx.spawn(async move |cx| {
            let diff = diff.await;
            buffer.update(cx, |buffer, cx| {
                buffer.apply_diff(diff, cx);
            });
        })
    }

    pub fn hunk_ranges(&self, cx: &App) -> Vec<Range<Point>> {
        let buffer = self.buffer.clone();
        let buffer = buffer.read(cx);
        let snapshot = buffer.snapshot();
        self.diff
            .read(cx)
            .snapshot(cx)
            .hunks_intersecting_range(
                Anchor::min_for_buffer(buffer.remote_id())
                    ..Anchor::max_for_buffer(buffer.remote_id()),
                &snapshot,
            )
            .map(|hunk| hunk.buffer_range.to_point(&snapshot))
            .collect()
    }
}

fn renamed_relative_path(path: &Path, old_path: &Path, directory: &Path) -> Arc<RelPath> {
    let relative = relative_path(path, directory);
    let old_relative = relative_path(old_path, directory);
    let old_name = DiffFile::name_of(old_path);
    let new_name = DiffFile::name_of(path);
    if old_name.is_empty() || new_name.is_empty() {
        return relative;
    }
    let name = if old_name == new_name {
        new_name
    } else {
        format!("{old_name} → {new_name}")
    };
    let old_folder = old_relative.parent().unwrap_or(RelPath::empty());
    let new_folder = relative.parent().unwrap_or(RelPath::empty());
    let folder = if old_folder == new_folder {
        new_folder.as_unix_str().to_owned()
    } else {
        format!("{} → {}", folder_name(old_folder), folder_name(new_folder))
    };
    let mut renamed = RelPathBuf::new();
    for component in folder
        .split('/')
        .filter(|component| !component.is_empty())
        .chain([name.as_str()])
    {
        if renamed.push_component(component).is_err() {
            return relative;
        }
    }
    Arc::from(renamed.as_rel_path())
}

fn folder_name(folder: &RelPath) -> &str {
    if folder.is_empty() {
        "."
    } else {
        folder.as_unix_str()
    }
}

fn relative_path_components(path: &Path) -> RelPathBuf {
    let mut relative = RelPathBuf::new();
    for component in path.components() {
        let std::path::Component::Normal(part) = component else {
            continue;
        };
        let Some(part) = part.to_str() else {
            continue;
        };
        relative.push_component(part).log_err();
    }
    relative
}

pub fn relative_path(path: &Path, directory: &Path) -> Arc<RelPath> {
    if let Ok(relative) = path.strip_prefix(directory)
        && let Ok(relative) = RelPath::new(relative, PathStyle::local())
    {
        return Arc::from(&*relative);
    }
    let mut relative = relative_path_components(path);
    if relative.is_empty() {
        let name = DiffFile::name_of(path);
        if !name.is_empty() {
            relative.push_component(&name).log_err();
        }
    }
    Arc::from(relative.as_rel_path())
}

struct LanguageBuffers {
    buffer: WeakEntity<Buffer>,
    base_text_buffer: WeakEntity<Buffer>,
    path: PathBuf,
}

fn load_language(
    buffers: LanguageBuffers,
    language_registry: Option<Arc<LanguageRegistry>>,
    cx: &mut App,
) -> Task<()> {
    let LanguageBuffers {
        buffer,
        base_text_buffer,
        path,
    } = buffers;
    let Some(registry) = language_registry else {
        return Task::ready(());
    };
    if registry.language_for_file_path(&path).is_none() {
        return Task::ready(());
    }
    cx.spawn(async move |cx| {
        let Some(language) = registry.load_language_for_file_path(&path).await.log_err() else {
            return;
        };
        buffer
            .update(cx, |buffer, cx| {
                buffer.set_language_registry(registry.clone());
                buffer.set_language_async(Some(language.clone()), cx);
            })
            .log_err();
        base_text_buffer
            .update(cx, |base_text_buffer, cx| {
                base_text_buffer.set_language_registry(registry.clone());
                base_text_buffer.set_language_async(Some(language), cx);
            })
            .log_err();
    })
}

pub fn note_buffer(location: DiffPath<'_>, text: String, cx: &mut App) -> Entity<Buffer> {
    let file: Arc<dyn File> = Arc::new(DiffFile::for_path(
        location.path,
        location.renamed_from,
        location.directory,
    ));
    cx.new(move |cx| {
        let text_buffer = NormalizedText::new(text).into_buffer(cx);
        Buffer::build(text_buffer, Some(file), Capability::ReadWrite, cx)
    })
}

struct DiffFile {
    relative: Arc<RelPath>,
    absolute: PathBuf,
}

impl DiffFile {
    fn for_path(path: &Path, renamed_from: Option<&Path>, directory: &Path) -> Self {
        Self {
            relative: match renamed_from {
                Some(old_path) => renamed_relative_path(path, old_path, directory),
                None => relative_path(path, directory),
            },
            absolute: path.to_path_buf(),
        }
    }

    fn name_of(path: &Path) -> String {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

impl File for DiffFile {
    fn as_local(&self) -> Option<&dyn LocalFile> {
        Some(self)
    }

    fn disk_state(&self) -> DiskState {
        DiskState::Historic { was_deleted: false }
    }

    fn path(&self) -> &Arc<RelPath> {
        &self.relative
    }

    fn full_path(&self, _: &App) -> PathBuf {
        self.absolute.clone()
    }

    fn path_style(&self, _: &App) -> PathStyle {
        PathStyle::local()
    }

    fn file_name<'a>(&'a self, _: &'a App) -> &'a str {
        self.relative.file_name().unwrap_or_default()
    }

    fn worktree_id(&self, _: &App) -> WorktreeId {
        WorktreeId::from_usize(0)
    }

    fn to_proto(&self, _: &App) -> language::proto::File {
        language::proto::File {
            worktree_id: WorktreeId::from_usize(0).to_proto(),
            entry_id: None,
            path: self.relative.as_unix_str().to_owned(),
            mtime: None,
            is_deleted: false,
            is_historic: true,
        }
    }

    fn is_private(&self) -> bool {
        false
    }

    fn can_open(&self) -> bool {
        true
    }
}

impl LocalFile for DiffFile {
    fn abs_path(&self, _: &App) -> PathBuf {
        self.absolute.clone()
    }

    fn load(&self, _: &App) -> Task<Result<String>> {
        Task::ready(Err(anyhow!("The changes view keeps its own text.")))
    }

    fn load_bytes(&self, _: &App) -> Task<Result<Vec<u8>>> {
        Task::ready(Err(anyhow!("The changes view keeps its own text.")))
    }
}
