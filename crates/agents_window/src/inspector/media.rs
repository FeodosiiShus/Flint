//! Reading the files of the panel's tabs, and showing pictures and videos among them.

use super::file_view::{
    base_text, configure_file_editor, deleted_note, desired_file_base, setup_file_editor,
};
use super::text_diff::NormalizedText;
use super::*;
use editor::{EditorSettings, MultiBuffer};
use futures::future::Either;
use settings::Settings as _;

const COLORS_DEADLINE: Duration = Duration::from_millis(100);

/// A file read from disk, ready to show in its tab.
pub(super) struct LoadedText {
    pub(super) text_diff: TextDiff,
    pub(super) base: FileTabBase,
    pub(super) is_changed: bool,
}

impl Inspector {
    /// Shows a picture or a video in the viewer the editor has for it, which reads the file itself.
    pub(super) fn load_media(
        &self,
        path: PathBuf,
        kind: FileKind,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let fs = self.session.fs.clone();
        cx.spawn(async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            this.update(cx, |this, cx| {
                let content = match metadata {
                    Ok(Some(metadata)) if !metadata.is_dir => {
                        let Some(tab) = this.open_tabs.tabs.iter_mut().find(|tab| tab.path == path)
                        else {
                            return;
                        };
                        // A file that is shown and was not written since goes on, as a video
                        // that plays.
                        let is_shown =
                            matches!(tab.content, FileContent::Image(_) | FileContent::Video(_));
                        if is_shown && tab.identity == Some(FileIdentity::of(&metadata)) {
                            return;
                        }
                        if kind == FileKind::Video {
                            FileContent::Video(cx.new(|cx| VideoView::for_file(path.clone(), cx)))
                        } else {
                            // gpui would go on showing what it read before.
                            ImageSource::from(path.clone()).remove_asset(cx);
                            FileContent::Image(cx.new(|cx| ImageView::for_file(path.clone(), cx)))
                        }
                    }
                    Ok(_) => FileContent::Failed(gpui::SharedString::new_static(
                        "The file no longer exists.",
                    )),
                    Err(error) => FileContent::Failed(format!("{error:#}").into()),
                };
                this.set_content(&path, content, cx);
            })
            .ok();
        })
    }

    /// Stops what would go on being heard although the panel is out of sight.
    pub(crate) fn pause_videos(&mut self, cx: &mut Context<Self>) {
        for tab in &self.open_tabs.tabs {
            if let FileContent::Video(view) = &tab.content {
                view.update(cx, |view, cx| view.pause(cx));
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn is_playing(&self, cx: &App) -> bool {
        self.open_tabs.tabs.iter().any(
            |tab| matches!(&tab.content, FileContent::Video(view) if view.read(cx).is_playing()),
        )
    }

    /// A video that is out of sight would go on being heard.
    pub(super) fn pause_hidden_videos(&mut self, cx: &mut Context<Self>) {
        for tab in &self.open_tabs.tabs {
            if let FileContent::Video(view) = &tab.content
                && self.open_tabs.file() != Some(tab.path.as_path())
            {
                view.update(cx, |view, cx| view.pause(cx));
            }
        }
    }

    pub(super) fn load_file(
        &self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let deleted_note = self.deleted_note_for(&path);
        let deleted_change = self.has_deleted_change(&path);
        if !deleted_change && let Some(kind) = media_kind(&path) {
            return self.load_media(path, kind, cx);
        }
        let text: Task<Result<String>> = self.text_task(&path, deleted_change, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(note) = deleted_note {
                this.update_in(cx, |this, window, cx| {
                    this.show_load_failure(&path, note.into(), window, cx)
                })
                .ok();
                return;
            }
            let text = match text.await {
                Ok(text) => text,
                Err(error) => {
                    this.update_in(cx, |this, window, cx| {
                        this.show_load_failure(&path, format!("{error:#}").into(), window, cx)
                    })
                    .ok();
                    return;
                }
            };
            let is_loaded = this
                .read_with(cx, |this, _| this.is_loaded(&path))
                .unwrap_or(false);
            if is_loaded {
                replace_loaded_text(this.clone(), &path, text, cx).await;
                return;
            }
            show_prepared_file(this.clone(), path.clone(), text, cx).await;
        })
    }

    fn deleted_note_for(&self, path: &Path) -> Option<String> {
        if !self.has_deleted_change(path) {
            return None;
        }
        let change = self
            .folder
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == path)?;
        deleted_note(change)
    }

    fn has_deleted_change(&self, path: &Path) -> bool {
        let is_deleted = self
            .open_tabs
            .tabs
            .iter()
            .find(|tab| tab.path == path)
            .is_some_and(|tab| tab.is_deleted);
        is_deleted
            && self
                .folder
                .changes
                .iter()
                .any(|change| change.diff.path.as_path() == path)
    }

    fn show_load_failure(
        &mut self,
        path: &Path,
        failure: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.open_tabs.tabs.iter().find(|tab| tab.path == path) {
            self.keep_focus_of_content(&tab.content, window, cx);
        }
        self.set_content(path, FileContent::Failed(failure), cx);
    }

    fn text_task(&self, path: &Path, deleted_change: bool, cx: &mut App) -> Task<Result<String>> {
        if deleted_change {
            return Task::ready(Ok(String::new()));
        }
        let unsaved = editor_files::unsaved_text(path, cx);
        cx.background_spawn({
            let (fs, path) = (self.session.fs.clone(), path.to_path_buf());
            async move {
                match unsaved {
                    Some(text) => Ok(text.to_string()),
                    None => load_text(fs.as_ref(), &path).await,
                }
            }
        })
    }

    fn is_loaded(&self, path: &Path) -> bool {
        self.open_tabs
            .tabs
            .iter()
            .any(|tab| tab.path == path && matches!(tab.content, FileContent::Loaded { .. }))
    }

    fn replace_text(&self, path: &Path, text: String, cx: &mut App) -> Option<Task<()>> {
        let tab = self.open_tabs.tabs.iter().find(|tab| tab.path == path)?;
        let FileContent::Loaded { text_diff, .. } = &tab.content else {
            return None;
        };
        (!text_diff.has_text(&text, cx)).then(|| text_diff.set_text(text, cx))
    }

    fn show_text(
        &mut self,
        path: &Path,
        loaded: LoadedText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let LoadedText {
            text_diff,
            base,
            is_changed,
        } = loaded;
        let multibuffer = cx.new(|cx| {
            let mut multibuffer = MultiBuffer::singleton(text_diff.buffer.clone(), cx);
            if is_changed {
                multibuffer.add_diff(text_diff.diff.clone(), cx);
            }
            multibuffer
        });
        let editor = cx.new(|cx| {
            SplittableEditor::without_workspace(
                EditorSettings::get_global(cx).diff_view_style,
                multibuffer,
                window,
                cx,
            )
        });
        let inspector = cx.weak_entity();
        setup_file_editor(&editor, path, inspector.clone(), cx);
        let left_path = path.to_path_buf();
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
        self.set_content(path, FileContent::Loaded { text_diff, editor }, cx);
        if let Some(tab) = self.open_tabs.tabs.iter_mut().find(|tab| tab.path == path) {
            tab._editor_sides = Some(subscription);
            tab.synced_base = Some(base);
            tab.synced_text = tab.text_revision;
        }
        self.sync_file_diffs(window, cx);
    }

    /// Gives the text the colors of the language that the file's name stands for.
    pub(super) fn color(
        &self,
        buffer: Entity<Buffer>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let language_registry = self.session.language_registry.clone();
        cx.spawn(async move |_, cx| {
            // Files of no known language stay plain text.
            let Some(language_registry) = language_registry
                .filter(|registry| registry.language_for_file_path(&path).is_some())
            else {
                buffer.update(cx, |buffer, cx| {
                    if buffer.language().is_some() {
                        buffer.set_language(None, cx);
                    }
                });
                return;
            };
            let Some(language) = language_registry
                .load_language_for_file_path(&path)
                .await
                .log_err()
            else {
                return;
            };
            buffer
                .update(cx, |buffer, cx| {
                    buffer.set_language_registry(language_registry);
                    buffer.set_language(Some(language), cx);
                    buffer.parsing_idle()
                })
                .await;
        })
    }
}

fn media_kind(path: &Path) -> Option<FileKind> {
    // An SVG is also read as the text it is.
    match FileKind::of(path) {
        kind @ (FileKind::Image | FileKind::Video)
            if !path.extension().is_some_and(|extension| extension == "svg") =>
        {
            Some(kind)
        }
        FileKind::Image | FileKind::Video | FileKind::Audio | FileKind::Other => None,
    }
}

async fn replace_loaded_text(
    this: gpui::WeakEntity<Inspector>,
    path: &Path,
    text: String,
    cx: &mut gpui::AsyncApp,
) {
    let set_text = this
        .update(cx, |this, cx| {
            let task = this.replace_text(path, text, cx);
            task
        })
        .ok()
        .flatten();
    if let Some(set_text) = set_text {
        set_text.await;
        this.update(cx, |this, _| {
            if let Some(tab) = this.open_tabs.tabs.iter_mut().find(|tab| tab.path == path) {
                tab.text_revision += 1;
            }
        })
        .ok();
    }
    this.update_in(cx, |this, window, cx| this.sync_file_diffs(window, cx))
        .ok();
}

async fn show_prepared_file(
    this: gpui::WeakEntity<Inspector>,
    path: PathBuf,
    text: String,
    cx: &mut gpui::AsyncWindowContext,
) {
    let text = cx
        .background_spawn(async move { NormalizedText::new(text) })
        .await;
    let prepared = this
        .update(cx, |this, cx| {
            let has_entry = this
                .folder
                .changes
                .iter()
                .any(|change| change.diff.path.as_path() == path.as_path());
            let (text_diff, colors) = TextDiff::new(
                &path,
                None,
                &this.session.directory,
                text,
                this.session.language_registry.clone(),
                cx,
            );
            let base = desired_file_base(&this.folder.changes, &path).unwrap_or(FileTabBase::Text);
            let compared = text_diff.set_base_text(base_text(&base, &text_diff.buffer, cx), cx);
            (has_entry, text_diff, colors, base, compared)
        })
        .ok();
    let Some((has_entry, text_diff, colors, base, compared)) = prepared else {
        return;
    };
    compared.await;
    let deadline = cx.background_executor().timer(COLORS_DEADLINE);
    let late_colors = match futures::future::select(colors, deadline).await {
        Either::Left(_) => None,
        Either::Right((_, colors)) => Some(colors),
    };
    this.update_in(cx, |this, window, cx| {
        this.show_text(
            &path,
            LoadedText {
                text_diff,
                base,
                is_changed: has_entry,
            },
            window,
            cx,
        );
    })
    .ok();
    if let Some(colors) = late_colors {
        colors.detach();
    }
}
