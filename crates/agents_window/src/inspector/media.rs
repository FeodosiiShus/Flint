//! Reading the files of the panel's tabs, and showing pictures and videos among them.

use super::file_disk::FileLoadPlan;
use super::file_view::{base_text, configure_file_editor, desired_file_base, setup_file_editor};
use super::*;
use editor::{EditorSettings, MultiBuffer};
use file_diff::{DiffPath, NormalizedText};
use futures::future::Either;
use gpui::AsyncWindowContext;
use settings::Settings as _;

const COLORS_DEADLINE: Duration = Duration::from_millis(100);

impl Inspector {
    /// Shows a picture or a video in the viewer the editor has for it, which reads the file itself.
    pub(super) fn load_media(
        &self,
        path: PathBuf,
        kind: FileKind,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let fs = self.fs.clone();
        cx.spawn(async move |this, cx| {
            let metadata = fs.metadata(&path).await;
            this.update(cx, |this, cx| {
                let content = match metadata {
                    Ok(Some(metadata)) if !metadata.is_dir => {
                        let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path == path) else {
                            return;
                        };
                        // A file that is shown and was not written since goes on, as a video
                        // that plays.
                        let is_shown =
                            matches!(tab.content, FileContent::Image(_) | FileContent::Video(_));
                        if is_shown && tab.disk.is_same_file(&metadata) {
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
        for tab in &self.tabs {
            if let FileContent::Video(view) = &tab.content {
                view.update(cx, |view, cx| view.pause(cx));
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn is_playing(&self, cx: &App) -> bool {
        self.tabs.iter().any(
            |tab| matches!(&tab.content, FileContent::Video(view) if view.read(cx).is_playing()),
        )
    }

    /// A video that is out of sight would go on being heard.
    pub(super) fn pause_hidden_videos(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let FileContent::Video(view) = &tab.content
                && self.active_file.as_ref() != Some(&tab.path)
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
        let change = self
            .changes
            .iter()
            .find(|change| change.diff.path.as_path() == path.as_path());
        let plan = self
            .tabs
            .iter()
            .find(|tab| tab.path == path)
            .map(|tab| tab.disk.load_plan(&path, change))
            .unwrap_or_else(|| DiskFile::new().load_plan(&path, change));
        match plan {
            FileLoadPlan::Media(kind) => self.load_media(path, kind, cx),
            FileLoadPlan::DeletedNote(note) => failed_file_task(path, note.into(), window, cx),
            FileLoadPlan::Text { deleted } => {
                let text = load_text_task(self.fs.clone(), &path, deleted, cx);
                cx.spawn_in(window, async move |this, cx| {
                    load_text_content(this, path, text, cx).await;
                })
            }
        }
    }

    fn is_loaded(&self, path: &Path) -> bool {
        self.tabs
            .iter()
            .any(|tab| tab.path == path && matches!(tab.content, FileContent::Loaded { .. }))
    }

    fn replace_text(&self, path: &Path, text: String, cx: &mut App) -> Option<Task<()>> {
        let tab = self.tabs.iter().find(|tab| tab.path == path)?;
        let FileContent::Loaded { text_diff, .. } = &tab.content else {
            return None;
        };
        (!text_diff.has_text(&text, cx)).then(|| text_diff.set_text(text, cx))
    }

    fn show_text(
        &mut self,
        path: &Path,
        text_diff: TextDiff,
        is_changed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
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
        subscription
    }

    /// Gives the text the colors of the language that the file's name stands for.
    pub(super) fn color(
        &self,
        buffer: Entity<Buffer>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let language_registry = self.language_registry.clone();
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

pub(super) fn media_kind(path: &Path) -> Option<FileKind> {
    match FileKind::of(path) {
        // An SVG is also read as the text it is.
        kind @ (FileKind::Image | FileKind::Video)
            if !path.extension().is_some_and(|extension| extension == "svg") =>
        {
            Some(kind)
        }
        FileKind::Image | FileKind::Video | FileKind::Audio | FileKind::Other => None,
    }
}

fn load_text_task(
    fs: Arc<dyn Fs>,
    path: &Path,
    deleted: bool,
    cx: &mut App,
) -> Task<Result<String>> {
    if deleted {
        return Task::ready(Ok(String::new()));
    }
    let unsaved = editor_files::unsaved_text(path, cx);
    let path = path.to_path_buf();
    cx.background_spawn(async move {
        match unsaved {
            Some(text) => Ok(text.to_string()),
            None => load_text(fs.as_ref(), &path).await,
        }
    })
}

fn failed_file_task(
    path: PathBuf,
    message: SharedString,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> Task<()> {
    cx.spawn_in(window, async move |this, cx| {
        this.update_in(cx, |this, window, cx| {
            if let Some(tab) = this.tabs.iter().find(|tab| tab.path == path) {
                this.keep_focus_of_content(&tab.content, window, cx);
            }
            this.set_content(&path, FileContent::Failed(message), cx);
        })
        .log_err();
    })
}

async fn load_text_content(
    this: WeakEntity<Inspector>,
    path: PathBuf,
    text: Task<Result<String>>,
    cx: &mut AsyncWindowContext,
) {
    let text = match text.await {
        Ok(text) => text,
        Err(error) => {
            this.update_in(cx, |this, window, cx| {
                if let Some(tab) = this.tabs.iter().find(|tab| tab.path == path) {
                    this.keep_focus_of_content(&tab.content, window, cx);
                }
                this.set_content(&path, FileContent::Failed(format!("{error:#}").into()), cx);
            })
            .log_err();
            return;
        }
    };
    let is_loaded = this
        .read_with(cx, |this, _| this.is_loaded(&path))
        .log_err()
        .unwrap_or(false);
    if is_loaded {
        replace_loaded_text(this, path, text, cx).await;
        return;
    }
    show_new_text(this, path, text, cx).await;
}

async fn replace_loaded_text(
    this: WeakEntity<Inspector>,
    path: PathBuf,
    text: String,
    cx: &mut AsyncWindowContext,
) {
    let set_text = this
        .update(cx, |this, cx| this.replace_text(&path, text, cx))
        .log_err()
        .flatten();
    if let Some(set_text) = set_text {
        set_text.await;
        this.update(cx, |this, _| {
            if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path == path) {
                tab.diff_sync.text_revised();
            }
        })
        .log_err();
    }
    this.update_in(cx, |this, window, cx| {
        for index in 0..this.tabs.len() {
            if let Some(tab) = this.tabs.get_mut(index) {
                let action = tab.sync_file_diffs(&this.changes, window, cx);
                action.apply(&tab.path.clone(), this, window, cx);
            }
        }
    })
    .log_err();
}

async fn show_new_text(
    this: WeakEntity<Inspector>,
    path: PathBuf,
    text: String,
    cx: &mut AsyncWindowContext,
) {
    let text = cx
        .background_spawn(async move { NormalizedText::new(text) })
        .await;
    let prepared = this
        .update(cx, |this, cx| {
            let has_entry = this
                .changes
                .iter()
                .any(|change| change.diff.path.as_path() == path.as_path());
            let (text_diff, colors) = TextDiff::new(
                DiffPath::new(&path, None, &this.directory),
                text,
                this.language_registry.clone(),
                cx,
            );
            let base = desired_file_base(&this.changes, &path).unwrap_or(FileTabBase::Text);
            let compared = text_diff.set_base_text(base_text(&base, &text_diff.buffer, cx), cx);
            (has_entry, text_diff, colors, base, compared)
        })
        .log_err();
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
        let subscription = this.show_text(&path, text_diff, has_entry, window, cx);
        if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path == path) {
            tab.diff_sync.sync_with_new_editor(base, subscription);
        }
        for index in 0..this.tabs.len() {
            if let Some(tab) = this.tabs.get_mut(index) {
                let action = tab.sync_file_diffs(&this.changes, window, cx);
                action.apply(&tab.path.clone(), this, window, cx);
            }
        }
    })
    .log_err();
    if let Some(colors) = late_colors {
        colors.detach();
    }
}
