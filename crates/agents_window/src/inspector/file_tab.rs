//! One open file: what was read from disk last, how far loading got, and how
//! far its diff is in step with its text.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, Focusable as _, Subscription,
    Task, Window,
};
use language::LanguageRegistry;
use ui::{
    Color, IconButtonShape, IconName, IconSize, LIST_ROW_HEIGHT, Label, LabelSize, Tooltip,
    prelude::*,
};

use super::disk_sync::SyncDiffsArgs;
use super::file_view::{
    FileTabBase, FileTabPlace, base_text, configure_file_editor, deleted_note, desired_file_base,
    setup_file_editor,
};
use super::media::COLORS_DEADLINE;
use super::messages::{loading_message, message};
use super::moved_files::FileIdentity;
use super::text_diff::NormalizedText;
use super::{ChangedFile, FileContent, Inspector, TextDiff, file_icon, file_name};
use crate::thread_view::{line_counts, named, relative_path};

/// What was read from disk last for this file.
pub(super) struct DiskRead {
    pub(super) path: PathBuf,
    pub(super) identity: Option<FileIdentity>,
    pub(super) is_deleted: bool,
}

/// How far reading the file from disk has got.
pub(super) struct Loading {
    pub(super) is_loading: bool,
    pub(super) is_outdated: bool,
    pub(super) task: Task<()>,
}

/// How far the shown diff is in step with the text.
pub(super) struct DiffSync {
    pub(super) text_revision: u64,
    pub(super) synced_text: u64,
    pub(super) synced_base: Option<FileTabBase>,
    pub(super) place: Option<FileTabPlace>,
    pub(super) editor_sides: Option<Subscription>,
    pub(super) task: Task<()>,
}

impl DiffSync {
    pub(super) fn is_synced(&self, base: &FileTabBase) -> bool {
        self.synced_base.as_ref() == Some(base) && self.synced_text == self.text_revision
    }

    pub(super) fn mark_loaded(&mut self, base: FileTabBase) {
        self.synced_base = Some(base);
        self.synced_text = self.text_revision;
    }
}

pub(crate) struct FileTab {
    pub(super) disk: DiskRead,
    pub(super) loading: Loading,
    pub(super) diff: DiffSync,
    pub(super) content: FileContent,
}

pub(super) struct LoadIntent<'a> {
    pub(super) path: &'a Path,
    pub(super) started_at: usize,
    pub(super) previous_identity: Option<FileIdentity>,
}

impl FileTab {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            disk: DiskRead {
                path,
                identity: None,
                is_deleted: false,
            },
            loading: Loading {
                is_loading: false,
                is_outdated: false,
                task: Task::ready(()),
            },
            diff: DiffSync {
                text_revision: 0,
                synced_text: 0,
                synced_base: None,
                place: None,
                editor_sides: None,
                task: Task::ready(()),
            },
            content: FileContent::Loading,
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.disk.path
    }

    pub(super) fn is_deleted(&self) -> bool {
        self.disk.is_deleted
    }

    pub(super) fn rename_path(&mut self, path: PathBuf) {
        self.disk.path = path;
    }

    pub(super) fn set_content(&mut self, content: FileContent) {
        if matches!(&content, FileContent::Loaded { .. }) {
            self.diff.text_revision += 1;
            self.diff.synced_base = None;
        }
        self.content = content;
    }

    pub(super) fn editor(&self) -> Option<&Entity<editor::SplittableEditor>> {
        match &self.content {
            FileContent::Loaded { editor, .. } => Some(editor),
            FileContent::Loading
            | FileContent::Image(_)
            | FileContent::Video(_)
            | FileContent::Failed(_) => None,
        }
    }

    pub(super) fn text_diff(&self) -> Option<&TextDiff> {
        match &self.content {
            FileContent::Loaded { text_diff, .. } => Some(text_diff),
            FileContent::Loading
            | FileContent::Image(_)
            | FileContent::Video(_)
            | FileContent::Failed(_) => None,
        }
    }

    pub(crate) fn pause_video(&self, cx: &mut App) {
        if let FileContent::Video(view) = &self.content {
            view.update(cx, |view, cx| view.pause(cx));
        }
    }

    pub(crate) fn pause_video_hidden(&self, active_file: Option<&Path>, cx: &mut App) {
        if active_file != Some(self.path()) {
            self.pause_video(cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_playing(&self, cx: &App) -> bool {
        matches!(&self.content, FileContent::Video(view) if view.read(cx).is_playing())
    }

    /// Starts a reading of this tab; the identity of the file read last goes with it.
    pub(super) fn begin_load(&mut self) -> Option<FileIdentity> {
        self.loading.is_loading = true;
        self.loading.is_outdated = false;
        self.disk.identity
    }

    /// Ends a reading that found another file under this tab; the path now
    /// shown and whether the file changed while it was being read go with it.
    pub(super) fn abandon_load(&mut self) -> (PathBuf, bool) {
        let outdated = self.loading.is_outdated;
        self.loading.is_loading = false;
        self.loading.is_outdated = false;
        (self.disk.path.clone(), outdated)
    }

    pub(super) fn finish_load(&mut self, identity: Option<FileIdentity>) -> bool {
        let outdated = self.loading.is_outdated;
        self.disk.identity = identity;
        self.loading.is_loading = false;
        self.loading.is_outdated = false;
        outdated
    }

    pub(super) fn index_being_loaded(tabs: &[FileTab], intent: &LoadIntent<'_>) -> Option<usize> {
        if let Some(index) = tabs.iter().position(|tab| tab.path() == intent.path) {
            return Some(index);
        }
        let tab = tabs.get(intent.started_at)?;
        (tab.loading.is_loading
            && tab.path() != intent.path
            && tab.disk.identity == intent.previous_identity)
            .then_some(intent.started_at)
    }

    pub(super) fn replace_text(&self, text: String, cx: &mut App) -> Option<Task<()>> {
        let text_diff = self.text_diff()?;
        (!text_diff.has_text(&text, cx)).then(|| text_diff.set_text(text, cx))
    }

    pub(super) fn show_text(
        &mut self,
        text_diff: TextDiff,
        base: FileTabBase,
        is_changed: bool,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        use editor::{EditorSettings, MultiBuffer};
        use settings::Settings as _;
        let multibuffer = cx.new(|cx| {
            let mut multibuffer = MultiBuffer::singleton(text_diff.buffer.clone(), cx);
            if is_changed {
                multibuffer.add_diff(text_diff.diff.clone(), cx);
            }
            multibuffer
        });
        let editor = cx.new(|cx| {
            editor::SplittableEditor::without_workspace(
                EditorSettings::get_global(cx).diff_view_style,
                multibuffer,
                window,
                cx,
            )
        });
        let inspector = cx.weak_entity();
        setup_file_editor(&editor, self.path(), inspector.clone(), cx);
        let left_path = self.path().to_path_buf();
        let subscription = cx.observe(&editor, {
            let mut configured_left = None;
            move |_, editor, cx| {
                let Some(left) = editor.read(cx).lhs_editor().cloned() else {
                    configured_left = None;
                    return;
                };
                if configured_left == Some(left.entity_id()) {
                    return;
                }
                configured_left = Some(left.entity_id());
                configure_file_editor(&left, &left_path, inspector.clone(), cx);
            }
        });
        self.set_content(FileContent::Loaded { text_diff, editor });
        self.diff.editor_sides = Some(subscription);
        let revision = self.diff.text_revision;
        self.diff.synced_base = Some(base);
        self.diff.synced_text = revision;
    }

    pub(super) fn render(&self, parts: FileParts, cx: &mut Context<Inspector>) -> AnyElement {
        let FileParts {
            directory,
            counts,
            change_controls,
            diff_controls,
            placeholder_visible,
        } = parts;
        let copy_path = self.path().to_path_buf();
        let flint_path = self.path().to_path_buf();
        let folder = self
            .path()
            .parent()
            .map(|parent| relative_path(parent, directory))
            .filter(|folder| !folder.is_empty());
        let mut actions = h_flex().flex_none().items_center().gap(gpui::px(2.));
        if let Some(controls) = change_controls {
            actions = actions.child(div().flex_none().child(controls));
        }
        if let Some(controls) = diff_controls {
            actions = actions.child(div().flex_none().child(controls));
        }
        actions = actions.child(
            h_flex()
                .flex_none()
                .gap(gpui::px(2.))
                .child(named(
                    "inspector-copy-path",
                    IconButton::new("inspector-copy-path", IconName::Copy)
                        .shape(IconButtonShape::Square)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text("Copy Path"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                copy_path.to_string_lossy().into_owned(),
                            ));
                        })),
                ))
                .child(named(
                    "inspector-open-in-flint",
                    IconButton::new("inspector-open-in-flint", IconName::ArrowUpRight)
                        .shape(IconButtonShape::Square)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text("Open in Flint"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(super::InspectorEvent::OpenInFlint(flint_path.clone(), None));
                        })),
                )),
        );
        let title = h_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .gap(gpui::px(8.))
            .child(file_icon(self.path(), cx))
            .child(
                div()
                    .debug_selector(|| "inspector-file-name".into())
                    .min_w_0()
                    .flex_shrink(1.)
                    .overflow_hidden()
                    .child(
                        Label::new(file_name(self.path()))
                            .size(LabelSize::Default)
                            .truncate(),
                    ),
            )
            .when_some(folder, |this, folder| {
                this.child(
                    div()
                        .debug_selector(|| "inspector-file-folder".into())
                        .min_w_0()
                        .flex_shrink(1000.)
                        .overflow_hidden()
                        .child(
                            Label::new(folder)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .truncate(),
                        ),
                )
            })
            .child(div().flex_1().min_w_0())
            .children(counts.map(|(added, removed)| {
                div()
                    .min_w_0()
                    .flex_shrink(100.)
                    .overflow_hidden()
                    .child(line_counts(added, removed))
            }));
        let header = h_flex()
            .debug_selector(|| "inspector-file-header".into())
            .w_full()
            .min_w_0()
            .flex_none()
            .h(LIST_ROW_HEIGHT)
            .pl(gpui::px(16.))
            .pr(gpui::px(8.))
            .items_center()
            .gap(gpui::px(8.))
            .child(title)
            .child(actions);
        let body = match &self.content {
            FileContent::Loading => div()
                .size_full()
                .when(placeholder_visible, |this| {
                    this.child(loading_message("Loading…"))
                })
                .into_any_element(),
            FileContent::Failed(error) => div()
                .size_full()
                .child(message(error.clone()))
                .into_any_element(),
            FileContent::Loaded { editor, .. } => {
                div().size_full().child(editor.clone()).into_any_element()
            }
            FileContent::Image(view) => div().size_full().child(view.clone()).into_any_element(),
            FileContent::Video(view) => div().size_full().child(view.clone()).into_any_element(),
        };
        v_flex()
            .w_full()
            .min_w_0()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .debug_selector(|| "inspector-file-body".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }
}

/// What the panel adds around a tab's own rendering.
pub(super) struct FileParts<'a> {
    pub(super) directory: &'a Path,
    pub(super) counts: Option<(usize, usize)>,
    pub(super) change_controls: Option<AnyElement>,
    pub(super) diff_controls: Option<AnyElement>,
    pub(super) placeholder_visible: bool,
}

pub(super) struct LoadRequest {
    pub(super) fs: Arc<dyn fs::Fs>,
    pub(super) directory: PathBuf,
    pub(super) language_registry: Option<Arc<LanguageRegistry>>,
    pub(super) changes: Vec<ChangedFile>,
}

impl FileTab {
    fn read_text_task(
        &self,
        deleted_change: bool,
        path: &Path,
        request: &LoadRequest,
        cx: &mut Context<Inspector>,
    ) -> Task<anyhow::Result<String>> {
        if deleted_change {
            return Task::ready(Ok(String::new()));
        }
        let unsaved = super::editor_files::unsaved_text(path, cx);
        let fs = request.fs.clone();
        let load_path = path.to_path_buf();
        cx.background_spawn(async move {
            match unsaved {
                Some(text) => Ok(text.to_string()),
                None => super::load_text(fs.as_ref(), &load_path).await,
            }
        })
    }

    pub(super) fn load_text(
        &self,
        request: LoadRequest,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let path = self.path().to_path_buf();
        let change = request
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == self.path());
        let deleted_change = self.disk.is_deleted && change.is_some();
        let deleted_note = deleted_change
            .then(|| change.and_then(deleted_note))
            .flatten();
        let text = self.read_text_task(deleted_change, &path, &request, cx);
        let directory = request.directory;
        let language_registry = request.language_registry;
        cx.spawn_in(window, async move |this, cx| {
            if let Some(note) = deleted_note {
                fail_tab(&this, &path, note.into(), cx);
                return;
            }
            let text = match text.await {
                Ok(text) => text,
                Err(error) => {
                    fail_tab(&this, &path, format!("{error:#}").into(), cx);
                    return;
                }
            };
            let is_loaded = this
                .read_with(cx, |this, _| {
                    this.tabs
                        .iter()
                        .any(|tab| tab.path() == path.as_path() && tab.text_diff().is_some())
                })
                .unwrap_or(false);
            if is_loaded {
                refresh_loaded_text(
                    &this,
                    LoadedText {
                        path: path.clone(),
                        text,
                    },
                    cx,
                )
                .await;
                return;
            }
            let Some((has_entry, text_diff, colors, base, compared)) = prepare_fresh_text(
                &this,
                FreshText {
                    path: &path,
                    directory: &directory,
                    language_registry: &language_registry,
                    text,
                },
                cx,
            )
            .await
            else {
                return;
            };
            compared.await;
            let late_colors = await_late_colors(colors, cx).await;
            show_prepared_text(
                &this,
                PreparedText {
                    path: &path,
                    text_diff,
                    base,
                    has_entry,
                },
                cx,
            );
            if let Some(colors) = late_colors {
                colors.detach();
            }
        })
    }
}

pub(super) struct PreparedText<'a> {
    pub(super) path: &'a Path,
    pub(super) text_diff: TextDiff,
    pub(super) base: FileTabBase,
    pub(super) has_entry: bool,
}

fn show_prepared_text(
    this: &gpui::WeakEntity<Inspector>,
    prepared: PreparedText<'_>,
    cx: &mut gpui::AsyncWindowContext,
) {
    let PreparedText {
        path,
        text_diff,
        base,
        has_entry,
    } = prepared;
    this.update_in(cx, |this, window, cx| {
        if this.active_file.as_deref() == Some(path) {
            this.shown_before = None;
        }
        if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path() == path) {
            tab.show_text(text_diff, base, has_entry, window, cx);
        }
        let active = this.active_file.clone();
        this.disk_sync.sync_file_diffs(
            SyncDiffsArgs {
                tabs: &mut this.tabs,
                changes: &this.changes,
                active_file: &active,
                shown_before: &mut this.shown_before,
            },
            window,
            cx,
        );
        cx.notify();
    })
    .ok();
}

async fn await_late_colors(colors: Task<()>, cx: &gpui::AsyncWindowContext) -> Option<Task<()>> {
    let deadline = cx.background_executor().timer(COLORS_DEADLINE);
    match futures::future::select(colors, deadline).await {
        futures::future::Either::Left(_) => None,
        futures::future::Either::Right((_, colors)) => Some(colors),
    }
}

pub(super) struct LoadedText {
    pub(super) path: PathBuf,
    pub(super) text: String,
}

async fn refresh_loaded_text(
    this: &gpui::WeakEntity<Inspector>,
    loaded: LoadedText,
    cx: &mut gpui::AsyncWindowContext,
) {
    let LoadedText { path, text } = loaded;
    let set_text = this
        .update(cx, |this, cx| {
            let tab = this.tabs.iter().find(|tab| tab.path() == path.as_path())?;
            tab.replace_text(text, cx)
        })
        .ok()
        .flatten();
    if let Some(set_text) = set_text {
        set_text.await;
        this.update(cx, |this, _| {
            if let Some(tab) = this
                .tabs
                .iter_mut()
                .find(|tab| tab.path() == path.as_path())
            {
                tab.diff.text_revision += 1;
            }
        })
        .ok();
    }
    this.update_in(cx, |this, window, cx| {
        let active = this.active_file.clone();
        this.disk_sync.sync_file_diffs(
            SyncDiffsArgs {
                tabs: &mut this.tabs,
                changes: &this.changes,
                active_file: &active,
                shown_before: &mut this.shown_before,
            },
            window,
            cx,
        );
    })
    .ok();
}

pub(super) struct FreshText<'a> {
    pub(super) path: &'a Path,
    pub(super) directory: &'a Path,
    pub(super) language_registry: &'a Option<Arc<LanguageRegistry>>,
    pub(super) text: String,
}

async fn prepare_fresh_text(
    this: &gpui::WeakEntity<Inspector>,
    fresh: FreshText<'_>,
    cx: &mut gpui::AsyncWindowContext,
) -> Option<(bool, TextDiff, Task<()>, FileTabBase, Task<()>)> {
    let FreshText {
        path,
        directory,
        language_registry,
        text,
    } = fresh;
    let text = cx
        .background_spawn(async move { NormalizedText::new(text) })
        .await;
    this.update(cx, |this, cx| {
        let has_entry = this
            .changes
            .iter()
            .any(|change| change.diff.path.as_path() == path);
        let (text_diff, colors) =
            TextDiff::new(path, None, directory, text, language_registry.clone(), cx);
        let base = desired_file_base(&this.changes, path).unwrap_or(FileTabBase::Text);
        let compared = text_diff.set_base_text(base_text(&base, &text_diff.buffer, cx), cx);
        (has_entry, text_diff, colors, base, compared)
    })
    .ok()
}

fn fail_tab(
    this: &gpui::WeakEntity<Inspector>,
    path: &Path,
    text: gpui::SharedString,
    cx: &mut gpui::AsyncWindowContext,
) {
    this.update_in(cx, |this, window, cx| {
        let focus_handle = this.focus_handle.clone();
        keep_focus_of_tab(&this.tabs, path, &focus_handle, window, cx);
        if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path() == path) {
            tab.set_content(FileContent::Failed(text));
        }
        if this.active_file.as_deref() == Some(path) {
            this.shown_before = None;
        }
        cx.notify();
    })
    .ok();
}

pub(super) fn keep_focus_of_content(
    content: &FileContent,
    panel_focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    match content {
        FileContent::Loaded { editor, .. } => {
            let (rhs_editor, lhs_editor) = {
                let editor = editor.read(cx);
                (editor.rhs_editor().clone(), editor.lhs_editor().cloned())
            };
            keep_focus_of(panel_focus, &rhs_editor.focus_handle(cx), window, cx);
            if let Some(lhs_editor) = lhs_editor {
                keep_focus_of(panel_focus, &lhs_editor.focus_handle(cx), window, cx);
            }
        }
        FileContent::Image(view) => keep_focus_of(panel_focus, &view.focus_handle(cx), window, cx),
        FileContent::Video(view) => keep_focus_of(panel_focus, &view.focus_handle(cx), window, cx),
        FileContent::Loading | FileContent::Failed(_) => {}
    }
}

pub(super) fn keep_focus_of_tab(
    tabs: &[FileTab],
    path: &Path,
    panel_focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(tab) = tabs.iter().find(|tab| tab.path() == path) {
        keep_focus_of_content(&tab.content, panel_focus, window, cx);
    }
}

pub(super) fn keep_focus_of(
    panel_focus: &FocusHandle,
    part: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    if part.contains_focused(window, cx) {
        window.focus(panel_focus, cx);
    }
}

pub(crate) fn pause_all_videos(tabs: &[FileTab], cx: &mut App) {
    for tab in tabs {
        tab.pause_video(cx);
    }
}

#[cfg(test)]
pub(crate) fn any_playing(tabs: &[FileTab], cx: &App) -> bool {
    tabs.iter().any(|tab| tab.is_playing(cx))
}
