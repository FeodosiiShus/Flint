use std::{
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use anyhow::Result;
use buffer_diff::BufferDiff;
use collections::{HashMap, HashSet};
use editor::{
    Addon, Bias, BufferOffset, Editor, EditorEvent, EditorSettings, HiddenDiffHunkRenderer,
    SelectionEffects, SplittableEditor,
    actions::ToggleGitBlameInline,
    display_map::{Block, DisplayRow},
};
use fs::Fs;
use git::status::{FileStatus, StatusCode, TrackedStatus};
use gpui::{
    App, AppContext as _, AsyncWindowContext, Context, Entity, EventEmitter, Focusable as _,
    Subscription, Task, WeakEntity, Window,
};
use language::{
    Buffer, BufferId, Capability, LanguageRegistry, Point, language_settings::SoftWrap,
};
use multi_buffer::{MultiBuffer, PathKey, excerpt_context_lines};
use settings::Settings as _;
use ui::ContextMenu;
use util::rel_path::RelPath;

use super::{
    ChangedFile, Inspector, InspectorEvent,
    file_actions::{PathMenuAction, PathMenuActions, extend_path_menu, reveal_in_file_manager},
    text_diff::{NormalizedText, TextDiff, note_buffer, relative_path},
};
use crate::{
    open_in_editor,
    thread::{DiffLine, DiffState, FileDiff},
};

pub(super) enum ChangesViewEvent {
    OpenFile { path: PathBuf, row: u32 },
}

struct NoteContent {
    text: String,
    buffer: Entity<Buffer>,
    diff: Entity<BufferDiff>,
}

enum EntryContent {
    Text(TextDiff),
    Note(NoteContent),
}

struct FileEntry {
    path: PathBuf,
    relative: Arc<RelPath>,
    key: PathKey,
    diff: Arc<FileDiff>,
    kind: ChangeKind,
    content: Option<EntryContent>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChangeKind {
    Created,
    Modified,
    Deleted,
}

impl ChangeKind {
    fn of(change: &ChangedFile, path: &Path, deleted_files: &HashSet<PathBuf>) -> Self {
        if deleted_files.contains(path) {
            Self::Deleted
        } else if change.diff.old_text.is_none() {
            Self::Created
        } else {
            Self::Modified
        }
    }

    fn status(self) -> FileStatus {
        let index_status = match self {
            Self::Created => StatusCode::Added,
            Self::Modified => StatusCode::Modified,
            Self::Deleted => StatusCode::Deleted,
        };
        FileStatus::Tracked(TrackedStatus {
            index_status,
            worktree_status: StatusCode::Unmodified,
        })
    }
}

#[derive(Clone)]
struct DesiredFile {
    path: PathBuf,
    relative: Arc<RelPath>,
    key: PathKey,
    diff: Arc<FileDiff>,
    note: Option<String>,
    kind: ChangeKind,
}

struct TextUpdate {
    desired: DesiredFile,
    shown: Option<TextDiff>,
    remove_old_excerpt: Option<PathKey>,
    old_buffer_id: Option<BufferId>,
}

struct NewText(Arc<FileDiff>);

impl AsRef<str> for NewText {
    fn as_ref(&self) -> &str {
        &self.0.new_text
    }
}

enum Step {
    Idle,
    Progressed,
    Text(TextUpdate),
}

pub(super) struct ChangesView {
    directory: PathBuf,
    language_registry: Option<Arc<LanguageRegistry>>,
    inspector: WeakEntity<Inspector>,
    editor: Entity<SplittableEditor>,
    files: Vec<FileEntry>,
    wanted: Vec<DesiredFile>,
    working: bool,
    _load_task: Option<Task<()>>,
    pending_reveal: Option<PathBuf>,
    is_cursor_placed: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ChangesViewEvent> for ChangesView {}

impl ChangesView {
    pub(super) fn new(
        directory: PathBuf,
        language_registry: Option<Arc<LanguageRegistry>>,
        inspector: WeakEntity<Inspector>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let multibuffer = cx.new(|cx| {
            let mut multibuffer = MultiBuffer::new(Capability::ReadOnly);
            multibuffer.set_all_diff_hunks_expanded(cx);
            multibuffer
        });
        let view = cx.weak_entity();
        let editor_inspector = inspector.clone();
        let editor = cx.new(|cx| {
            let splittable = SplittableEditor::without_workspace(
                EditorSettings::get_global(cx).diff_view_style,
                multibuffer.clone(),
                window,
                cx,
            );
            let rhs = splittable.rhs_editor().clone();
            rhs.update(cx, |editor, cx| {
                configure_editor(editor, window, cx, view.clone(), editor_inspector.clone());
                editor.register_addon(ChangesAddon {
                    changes_view: view.clone(),
                    inspector: editor_inspector.clone(),
                });
            });
            splittable.set_diff_hunk_renderer(Some(Arc::new(HiddenDiffHunkRenderer)), cx);
            splittable
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &editor,
                window,
                |this, _, event: &EditorEvent, _window, cx| {
                    if let EditorEvent::OpenExcerptsRequested {
                        selections_by_buffer,
                        ..
                    } = event
                    {
                        this.open_requested(selections_by_buffer, cx);
                    }
                },
            ),
            cx.observe_in(&editor, window, {
                let mut configured_left = None;
                move |this, editor: Entity<SplittableEditor>, window, cx| {
                    let Some(lhs) = editor.read(cx).lhs_editor().cloned() else {
                        configured_left = None;
                        return;
                    };
                    if configured_left == Some(lhs.entity_id()) {
                        return;
                    }
                    configured_left = Some(lhs.entity_id());
                    let view = cx.weak_entity();
                    let inspector = this.inspector.clone();
                    lhs.update(cx, |editor, cx| {
                        configure_editor(editor, window, cx, view.clone(), inspector.clone());
                        editor.register_addon(ChangesAddon {
                            changes_view: view,
                            inspector,
                        });
                    });
                }
            }),
        ];
        Self {
            directory,
            language_registry,
            inspector,
            editor,
            files: Vec::new(),
            wanted: Vec::new(),
            working: false,
            _load_task: None,
            pending_reveal: None,
            is_cursor_placed: false,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn editor(&self) -> &Entity<SplittableEditor> {
        &self.editor
    }

    pub(super) fn has_files(&self) -> bool {
        !self.files.is_empty()
    }

    fn place_cursor_at_start(&mut self, window: &mut Window, cx: &mut App) {
        if self.is_cursor_placed == self.has_files() {
            return;
        }
        self.is_cursor_placed = self.has_files();
        if !self.is_cursor_placed {
            return;
        }
        let editor = self.editor.read(cx).rhs_editor().clone();
        editor.update(cx, |editor, cx| {
            editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
                selections.select_ranges([Point::zero()..Point::zero()]);
            });
        });
    }

    pub(super) fn set_changes(
        &mut self,
        changes: &[ChangedFile],
        deleted_files: &HashSet<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let desired = desired_files(changes, deleted_files, &self.directory);
        self.wanted = desired.clone();
        let paths = desired
            .iter()
            .map(|desired| desired.path.clone())
            .collect::<HashSet<_>>();
        let mut changed = self.remove_missing(&paths, cx);
        changed |= self.reconcile(&desired, cx);
        if changed {
            self.notify_editor(cx);
            self.after_editor_changed(window, cx);
        }
        if let Some(pending) = self.pending_reveal.clone()
            && self.files.iter().any(|entry| entry.path == pending)
        {
            self.reveal(&pending, window, cx);
        }
        cx.notify();
        self.start_work(window, cx);
    }

    fn remove_missing(&mut self, paths: &HashSet<PathBuf>, cx: &mut Context<Self>) -> bool {
        let editor = self.editor.clone();
        let mut changed = false;
        self.files.retain(|entry| {
            if paths.contains(&entry.path) {
                true
            } else {
                editor.update(cx, |editor, cx| {
                    editor.remove_excerpts_for_path(entry.key.clone(), cx);
                });
                changed = true;
                false
            }
        });
        changed
    }

    fn reconcile(&mut self, desired: &[DesiredFile], cx: &mut Context<Self>) -> bool {
        let mut notes = Vec::new();
        let mut changed = false;
        for wanted in desired {
            let Some(entry) = self
                .files
                .iter_mut()
                .find(|entry| entry.path == wanted.path)
            else {
                continue;
            };
            if entry.kind != wanted.kind {
                entry.kind = wanted.kind;
                changed = true;
            }
            entry.relative = wanted.relative.clone();
            if let Some(note_text) = wanted.note.as_deref() {
                let needs_note = match entry.content.as_ref() {
                    Some(EntryContent::Note(note)) => note.text != note_text,
                    Some(EntryContent::Text(_)) | None => true,
                };
                if needs_note {
                    notes.push((wanted.clone(), note_text.to_string()));
                }
            }
        }
        for (wanted, note_text) in notes {
            self.install_note(&wanted, &note_text, cx);
            changed = true;
        }
        changed
    }

    fn install_note(&mut self, desired: &DesiredFile, note_text: &str, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        let existing = self
            .files
            .iter()
            .position(|entry| entry.path == desired.path);
        let old_key =
            existing.and_then(|index| self.files.get(index).map(|entry| entry.key.clone()));
        let old_buffer_id = existing.and_then(|index| {
            self.files[index]
                .content
                .as_ref()
                .map(|content| content_buffer_id(content, cx))
        });
        let was_folded = old_buffer_id.is_some_and(|id| is_folded(&editor, id, cx));
        let note_buffer = note_buffer(&desired.path, &self.directory, note_text.to_string(), cx);
        let max_point = note_buffer.read(cx).max_point();
        let note_diff = cx.new(|cx| {
            let snapshot = note_buffer.read(cx).snapshot();
            BufferDiff::new_unchanged(&snapshot.text, None, None, cx)
        });
        let key = desired.key.clone();
        let buffer = note_buffer.clone();
        if let Some(old_key) = old_key {
            editor.update(cx, |editor, cx| {
                editor.remove_excerpts_for_path(old_key, cx);
            });
        }
        editor.update(cx, |editor, cx| {
            editor.update_excerpts_for_path(
                key,
                buffer,
                [Point::zero()..max_point],
                0,
                note_diff.clone(),
                cx,
            );
        });
        if was_folded {
            fold_buffer(&editor, note_buffer.read(cx).remote_id(), cx);
        }
        let diff = existing
            .and_then(|index| self.files.get(index).map(|entry| entry.diff.clone()))
            .unwrap_or_else(|| desired.diff.clone());
        let entry = FileEntry {
            path: desired.path.clone(),
            relative: desired.relative.clone(),
            key: desired.key.clone(),
            diff,
            kind: desired.kind,
            content: Some(EntryContent::Note(NoteContent {
                text: note_text.to_string(),
                buffer: note_buffer,
                diff: note_diff,
            })),
        };
        match existing {
            Some(index) => self.files[index] = entry,
            None => self.files.push(entry),
        }
        self.files.sort_by(|left, right| left.key.cmp(&right.key));
    }

    fn start_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working || self.pending_desired().is_none() {
            return;
        }
        self.working = true;
        self._load_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let step = this.update_in(cx, |this, window, cx| this.next_step(window, cx));
                let Ok(step) = step else {
                    break;
                };
                match step {
                    Step::Idle => break,
                    Step::Progressed => {
                        smol::future::yield_now().await;
                    }
                    Step::Text(update) => {
                        let Ok(text_diff) = Self::compare(&this, &update, cx).await else {
                            break;
                        };
                        this.update_in(cx, |this, window, cx| {
                            this.finish_update(update, text_diff, window, cx);
                        })
                        .ok();
                        smol::future::yield_now().await;
                    }
                }
            }
            this.update_in(cx, |this, _window, _cx| {
                this.working = false;
            })
            .ok();
        }));
    }

    async fn compare(
        this: &WeakEntity<Self>,
        update: &TextUpdate,
        cx: &mut AsyncWindowContext,
    ) -> Result<TextDiff> {
        let diff = update.desired.diff.clone();
        let text_diff = match update.shown.clone() {
            Some(text_diff) => {
                cx.update(|_, cx| text_diff.set_text(NewText(diff.clone()), cx))?
                    .await;
                text_diff
            }
            None => {
                let text = cx
                    .background_spawn({
                        let diff = diff.clone();
                        async move { NormalizedText::new(diff.new_text.clone()) }
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let (text_diff, colors) = TextDiff::new(
                        &update.desired.path,
                        &this.directory,
                        text,
                        this.language_registry.clone(),
                        cx,
                    );
                    colors.detach();
                    text_diff
                })?
            }
        };
        let base_text = cx
            .background_spawn(async move { diff.old_text.as_deref().map(Arc::<str>::from) })
            .await;
        cx.update(|_, cx| text_diff.set_base_text(base_text, cx))?
            .await;
        Ok(text_diff)
    }

    fn pending_desired(&self) -> Option<DesiredFile> {
        self.wanted.iter().find_map(|wanted| {
            let entry = self.files.iter().find(|entry| entry.path == wanted.path);
            let Some(entry) = entry else {
                return Some(wanted.clone());
            };
            if wanted.note.is_some() {
                return None;
            }
            match entry.content.as_ref() {
                Some(EntryContent::Note(_)) => Some(wanted.clone()),
                Some(EntryContent::Text(_)) => {
                    (!Arc::ptr_eq(&entry.diff, &wanted.diff)).then(|| wanted.clone())
                }
                None => Some(wanted.clone()),
            }
        })
    }

    fn next_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Step {
        let Some(desired) = self.pending_desired() else {
            return Step::Idle;
        };
        if let Some(note_text) = desired.note.clone() {
            self.install_note(&desired, &note_text, cx);
            self.notify_editor(cx);
            self.after_editor_changed(window, cx);
            if self.pending_reveal.as_deref() == Some(desired.path.as_path()) {
                self.reveal(&desired.path, window, cx);
            }
            cx.notify();
            return Step::Progressed;
        }
        let index = self
            .files
            .iter()
            .position(|entry| entry.path == desired.path);
        let existing_note = index.and_then(|index| match self.files[index].content.as_ref() {
            Some(EntryContent::Note(note)) => Some(note.buffer.read(cx).remote_id()),
            Some(EntryContent::Text(_)) | None => None,
        });
        let shown = index.and_then(|index| match self.files[index].content.as_ref() {
            Some(EntryContent::Text(text)) => Some(text.clone()),
            Some(EntryContent::Note(_)) | None => None,
        });
        let remove_old_excerpt = index
            .filter(|_| shown.is_none())
            .map(|index| self.files[index].key.clone());
        Step::Text(TextUpdate {
            desired,
            shown,
            remove_old_excerpt,
            old_buffer_id: existing_note,
        })
    }

    fn finish_update(
        &mut self,
        update: TextUpdate,
        text_diff: TextDiff,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shows_text = self
            .wanted
            .iter()
            .any(|wanted| wanted.path == update.desired.path && wanted.note.is_none());
        if !shows_text {
            return;
        }
        let editor = self.editor.clone();
        let buffer_id = text_diff.buffer.read(cx).remote_id();
        let was_folded = update
            .old_buffer_id
            .or(Some(buffer_id))
            .is_some_and(|id| is_folded(&editor, id, cx));
        let ranges = text_diff.hunk_ranges(cx);
        let context = excerpt_context_lines(cx);
        let key = update.desired.key.clone();
        let buffer = text_diff.buffer.clone();
        let diff = text_diff.diff.clone();
        let remove_old = update.remove_old_excerpt.clone();
        editor.update(cx, |editor, cx| {
            if let Some(old_key) = remove_old {
                editor.remove_excerpts_for_path(old_key, cx);
            }
            editor.update_excerpts_for_path(key, buffer, ranges, context, diff, cx);
        });
        if was_folded {
            fold_buffer(&editor, buffer_id, cx);
        }
        let kind = self
            .wanted
            .iter()
            .rev()
            .find(|wanted| wanted.path == update.desired.path)
            .map_or(update.desired.kind, |wanted| wanted.kind);
        if let Some(index) = self
            .files
            .iter()
            .position(|entry| entry.path == update.desired.path)
        {
            self.files[index].relative = update.desired.relative.clone();
            self.files[index].key = update.desired.key.clone();
            self.files[index].diff = update.desired.diff.clone();
            self.files[index].kind = kind;
            self.files[index].content = Some(EntryContent::Text(text_diff));
        } else {
            self.files.push(FileEntry {
                path: update.desired.path.clone(),
                relative: update.desired.relative.clone(),
                key: update.desired.key.clone(),
                diff: update.desired.diff.clone(),
                kind,
                content: Some(EntryContent::Text(text_diff)),
            });
        }
        self.files.sort_by(|left, right| left.key.cmp(&right.key));
        self.notify_editor(cx);
        if self.pending_reveal.as_deref() == Some(update.desired.path.as_path()) {
            self.reveal(&update.desired.path, window, cx);
        }
        self.after_editor_changed(window, cx);
        cx.notify();
    }

    pub(super) fn reveal(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.reveal_installed(path, window, cx) {
            self.pending_reveal = None;
        } else {
            self.pending_reveal = Some(path.to_path_buf());
        }
    }

    fn reveal_installed(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(entry) = self.files.iter().find(|entry| entry.path == path) else {
            return false;
        };
        let Some(content) = entry.content.as_ref() else {
            return false;
        };
        let (rhs_id, lhs_id) = match content {
            EntryContent::Text(text_diff) => (
                text_diff.buffer.read(cx).remote_id(),
                Some(
                    text_diff
                        .diff
                        .read(cx)
                        .base_text_buffer()
                        .read(cx)
                        .remote_id(),
                ),
            ),
            EntryContent::Note(note) => (
                note.buffer.read(cx).remote_id(),
                Some(note.diff.read(cx).base_text_buffer().read(cx).remote_id()),
            ),
        };
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            let rhs = editor.rhs_editor().clone();
            rhs.update(cx, |rhs, cx| {
                rhs.unfold_buffer(rhs_id, cx);
            });
            if let Some(lhs) = editor.lhs_editor().cloned() {
                lhs.update(cx, |lhs, cx| {
                    if let Some(lhs_id) = lhs_id {
                        lhs.unfold_buffer(lhs_id, cx);
                    }
                });
            }
        });
        let rhs = editor.read(cx).rhs_editor().clone();
        let layout = rhs.update(cx, |rhs, cx| {
            let snapshot = rhs.display_snapshot(cx);
            let max_row = snapshot.max_point().row().0;
            let row = snapshot
                .blocks_in_range(DisplayRow(0)..DisplayRow(max_row.saturating_add(1)))
                .find_map(|(row, block)| match block {
                    Block::BufferHeader { excerpt, .. } => {
                        (excerpt.buffer_id() == rhs_id).then_some(row)
                    }
                    Block::FoldedBuffer { first_excerpt, .. } => {
                        (first_excerpt.buffer_id() == rhs_id).then_some(row)
                    }
                    Block::Custom(_) | Block::ExcerptBoundary { .. } | Block::Spacer { .. } => None,
                });
            let line_height = rhs.style(cx).text.line_height_in_pixels(window.rem_size());
            let visible = rhs.visible_line_count().unwrap_or_else(|| {
                (window.viewport_size().height.as_f32() / line_height.as_f32()).max(1.) as f64
            });
            row.map(|row| (row, max_row, visible))
        });
        if let Some((row, max_row, visible)) = layout {
            let target = (row.0 as f64).min((max_row as f64 + 1.0 - visible).max(0.0));
            rhs.update(cx, |rhs, cx| {
                rhs.set_scroll_position(gpui::point(0., target), window, cx);
            });
        }
        true
    }

    fn notify_editor(&self, cx: &mut App) {
        self.editor.update(cx, |_, cx| cx.notify());
    }

    fn after_editor_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.place_cursor_at_start(window, cx);
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.update_split(window, cx);
        });
    }

    fn open_requested(
        &mut self,
        selections: &HashMap<BufferId, (Vec<Range<BufferOffset>>, Option<u32>)>,
        cx: &mut Context<Self>,
    ) {
        let mut files = Vec::new();
        for (buffer_id, (ranges, _)) in selections {
            let Some(entry) = self.files.iter().find(|entry| {
                entry
                    .content
                    .as_ref()
                    .is_some_and(|content| content_has_buffer(content, *buffer_id, cx))
            }) else {
                continue;
            };
            let buffer = match entry.content.as_ref() {
                Some(EntryContent::Text(text_diff)) => text_diff.buffer.clone(),
                Some(EntryContent::Note(note)) => note.buffer.clone(),
                None => continue,
            };
            let offset = ranges.first().map_or(0, |range| range.start.0);
            let row = buffer.read(cx).snapshot().offset_to_point(offset).row;
            files.push((entry.path.clone(), row));
        }
        files.sort_by(|left, right| left.0.cmp(&right.0));
        for (path, row) in files {
            cx.emit(ChangesViewEvent::OpenFile { path, row });
        }
    }

    fn path_for_buffer(&self, buffer_id: BufferId, cx: &App) -> Option<PathBuf> {
        self.files
            .iter()
            .find(|entry| {
                entry
                    .content
                    .as_ref()
                    .is_some_and(|content| content_has_buffer(content, buffer_id, cx))
            })
            .map(|entry| entry.path.clone())
    }

    fn status_for_buffer(&self, buffer_id: BufferId, cx: &App) -> Option<FileStatus> {
        self.files
            .iter()
            .find(|entry| {
                entry
                    .content
                    .as_ref()
                    .is_some_and(|content| content_has_buffer(content, buffer_id, cx))
            })
            .map(|entry| entry.kind.status())
    }
}

fn desired_files(
    changes: &[ChangedFile],
    deleted_files: &HashSet<PathBuf>,
    directory: &Path,
) -> Vec<DesiredFile> {
    changes
        .iter()
        .map(|change| {
            let path = change.diff.path.clone();
            let relative = relative_path(&path, directory);
            let sort_prefix = if path.starts_with(directory) { 0 } else { 1 };
            DesiredFile {
                key: PathKey::with_sort_prefix(sort_prefix, relative.clone()),
                relative,
                kind: ChangeKind::of(change, &path, deleted_files),
                note: note_of(change),
                diff: change.diff.clone(),
                path,
            }
        })
        .collect()
}

fn content_buffer_id(content: &EntryContent, cx: &App) -> BufferId {
    match content {
        EntryContent::Text(text_diff) => text_diff.buffer.read(cx).remote_id(),
        EntryContent::Note(note) => note.buffer.read(cx).remote_id(),
    }
}

fn content_has_buffer(content: &EntryContent, buffer_id: BufferId, cx: &App) -> bool {
    match content {
        EntryContent::Text(text_diff) => {
            let buffer = text_diff.buffer.read(cx);
            if buffer.remote_id() == buffer_id {
                return true;
            }
            let diff = text_diff.diff.read(cx);
            diff.buffer_id == buffer_id || diff.base_text_buffer().read(cx).remote_id() == buffer_id
        }
        EntryContent::Note(note) => {
            note.buffer.read(cx).remote_id() == buffer_id
                || note.diff.read(cx).base_text_buffer().read(cx).remote_id() == buffer_id
        }
    }
}

fn note_of(change: &ChangedFile) -> Option<String> {
    if let [DiffLine::Hunk(note)] = change.lines.as_ref()
        && !note.starts_with("@@")
    {
        return Some(note.clone());
    }
    if !change.lines.is_empty() {
        return None;
    }
    match change.state {
        DiffState::Pending => Some("Comparing…".to_string()),
        DiffState::TooLarge => Some("Too large to compare line by line".to_string()),
        DiffState::Ready => {
            if change.diff.new_text.is_empty() {
                Some("Empty file".to_string())
            } else {
                Some("No text changes".to_string())
            }
        }
    }
}

fn is_folded(editor: &Entity<SplittableEditor>, buffer_id: BufferId, cx: &App) -> bool {
    editor
        .read(cx)
        .rhs_editor()
        .read(cx)
        .is_buffer_folded(buffer_id, cx)
}

fn fold_buffer(editor: &Entity<SplittableEditor>, buffer_id: BufferId, cx: &mut App) {
    editor.update(cx, |editor, cx| {
        editor.rhs_editor().update(cx, |rhs, cx| {
            rhs.fold_buffer(buffer_id, cx);
        });
    });
}

fn configure_editor(
    editor: &mut Editor,
    window: &mut Window,
    cx: &mut Context<Editor>,
    view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
) {
    editor.set_read_only(true);
    editor.set_show_gutter(true, cx);
    editor.set_show_line_numbers(true, cx);
    editor.set_show_code_actions(false, cx);
    editor.disable_inline_diagnostics();
    editor.disable_diagnostics(cx);
    editor.disable_code_lens(cx);
    editor.disable_mouse_wheel_zoom();
    editor.set_soft_wrap_mode(SoftWrap::EditorWidth, cx);
    editor.set_show_wrap_guides(false, cx);
    editor.set_show_indent_guides(false, cx);
    editor.set_show_breakpoints(false, cx);
    editor.set_show_bookmarks(false, cx);
    editor.set_delegate_open_excerpts(true);
    if editor.git_blame_inline_enabled() {
        editor.toggle_git_blame_inline(&ToggleGitBlameInline, window, cx);
    }
    editor.set_custom_context_menu(move |editor, point, window, cx| {
        custom_context_menu(editor, point, view.clone(), inspector.clone(), window, cx)
    });
}

fn custom_context_menu(
    editor: &mut Editor,
    point: editor::DisplayPoint,
    view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Entity<ContextMenu>> {
    let snapshot = editor.display_snapshot(cx);
    let point = snapshot.display_point_to_point(point, Bias::Right);
    let (buffer, _) = snapshot.buffer_snapshot().point_to_buffer_point(point)?;
    let buffer_id = buffer.remote_id();
    let path = buffer
        .file()
        .and_then(|file| file.as_local())
        .map(|local| local.abs_path(cx))
        .or_else(|| {
            view.read_with(cx, |view, app| view.path_for_buffer(buffer_id, app))
                .ok()
                .flatten()
        })?;
    let has_selection = editor.has_non_empty_selection(&snapshot);
    let focus = editor.focus_handle(cx);
    Some(ContextMenu::build(window, cx, move |menu, _, cx| {
        let menu = menu
            .context(focus.clone())
            .action_disabled_when(!has_selection, "Copy", Box::new(editor::actions::Copy))
            .separator();
        extend_inspector_path_menu(menu, &path, &inspector, true, cx)
    }))
}

pub(super) fn extend_inspector_path_menu(
    menu: ContextMenu,
    path: &Path,
    inspector: &WeakEntity<Inspector>,
    include_copy_path: bool,
    cx: &mut App,
) -> ContextMenu {
    let Some(inspector_entity) = inspector.upgrade() else {
        return menu;
    };
    let (deleted, directory, fs) = inspector_entity.read_with(cx, |inspector, _| {
        (
            inspector.file_tree.deleted_files.contains(path),
            inspector.directory.clone(),
            inspector.fs.clone(),
        )
    });
    let actions = path_menu_actions(inspector.clone(), fs);
    extend_path_menu(
        menu,
        path,
        false,
        deleted,
        &directory,
        actions,
        include_copy_path,
    )
}

fn path_menu_actions(inspector: WeakEntity<Inspector>, fs: Arc<dyn Fs>) -> PathMenuActions {
    let open_inspector = inspector.clone();
    let open: PathMenuAction = Rc::new(move |path, window, cx| {
        open_inspector
            .update(cx, |this, cx| this.open_file(path, window, cx))
            .ok();
    });
    let open_in_flint: PathMenuAction = Rc::new(move |path, _window, cx| {
        inspector
            .update(cx, |_, cx| cx.emit(InspectorEvent::OpenInFlint(path)))
            .ok();
    });
    let reveal: Rc<dyn Fn(PathBuf, bool, &mut Window, &mut App)> =
        Rc::new(move |path, is_directory, window, cx| {
            let missing = if is_directory {
                open_in_editor::FOLDER_IS_MISSING
            } else {
                open_in_editor::FILE_IS_MISSING
            };
            reveal_in_file_manager(fs.clone(), path, missing, window, cx);
        });
    PathMenuActions {
        open,
        open_in_flint,
        reveal,
    }
}

struct ChangesAddon {
    changes_view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
}

impl Addon for ChangesAddon {
    fn to_any(&self) -> &dyn std::any::Any {
        self
    }

    fn override_status_for_buffer_id(&self, buffer_id: BufferId, cx: &App) -> Option<FileStatus> {
        self.changes_view
            .upgrade()?
            .read(cx)
            .status_for_buffer(buffer_id, cx)
    }

    fn extend_buffer_header_context_menu(
        &self,
        menu: ContextMenu,
        buffer: &language::BufferSnapshot,
        _window: &mut Window,
        cx: &mut App,
    ) -> ContextMenu {
        let Some(path) = buffer
            .file()
            .and_then(|file| file.as_local())
            .map(|local| local.abs_path(cx))
        else {
            return menu;
        };
        extend_inspector_path_menu(menu, &path, &self.inspector, false, cx)
    }
}

#[cfg(test)]
mod tests;
