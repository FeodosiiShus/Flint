//! Reading the files of the panel's tabs, and showing pictures and videos among them.

use super::file_disk::FileLoadPlan;
use super::file_view::{base_text, configure_file_editor, desired_file_base, setup_file_editor};
use super::moved_files::MovedFile;
use super::*;
use editor::{EditorSettings, MultiBuffer};
use file_diff::{DiffPath, NormalizedText};
use futures::future::Either;
use settings::Settings as _;

const COLORS_DEADLINE: Duration = Duration::from_millis(100);

fn keep_focus_of(
    focus_handle: &FocusHandle,
    part: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    if part.contains_focused(window, cx) {
        window.focus(focus_handle, cx);
    }
}

impl FileContent {
    pub(super) fn keep_focus(&self, focus_handle: &FocusHandle, window: &mut Window, cx: &mut App) {
        match self {
            Self::Loaded { editor, .. } => {
                let (rhs_editor, lhs_editor) = {
                    let editor = editor.read(cx);
                    (editor.rhs_editor().clone(), editor.lhs_editor().cloned())
                };
                for editor in [Some(rhs_editor), lhs_editor].into_iter().flatten() {
                    keep_focus_of(focus_handle, &editor.focus_handle(cx), window, cx);
                }
            }
            Self::Image(view) => {
                keep_focus_of(focus_handle, &view.focus_handle(cx), window, cx);
            }
            Self::Video(view) => {
                keep_focus_of(focus_handle, &view.focus_handle(cx), window, cx);
            }
            Self::Loading | Self::Failed(_) => {}
        }
    }

    pub(super) fn pause_video(&self, cx: &mut App) {
        if let Self::Video(view) = self {
            view.update(cx, |view, cx| view.pause(cx));
        }
    }

    #[cfg(test)]
    pub(super) fn is_playing(&self, cx: &App) -> bool {
        matches!(self, Self::Video(view) if view.read(cx).is_playing())
    }
}

impl FileTab {
    pub(super) fn follow_moved(
        &mut self,
        file: &MovedFile,
        moved_to: &Path,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Inspector>,
    ) {
        self.path = moved_to.to_path_buf();
        self.disk.set_identity(Some(file.identity));
        if file.path.extension() != moved_to.extension() {
            self.recolor(language_registry, cx).detach();
        }
    }
    pub(super) fn pause_if_hidden(&self, active_file: Option<&Path>, cx: &mut Context<Inspector>) {
        if active_file != Some(self.path.as_path()) {
            self.content.pause_video(cx);
        }
    }

    fn load_media(&self, fs: Arc<dyn Fs>, kind: FileKind, cx: &mut Context<Inspector>) -> Task<()> {
        let path = self.path.clone();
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
                    Ok(_) => {
                        FileContent::Failed(SharedString::new_static("The file no longer exists."))
                    }
                    Err(error) => FileContent::Failed(format!("{error:#}").into()),
                };
                this.set_content(&path, content, cx);
            })
            .ok();
        })
    }

    fn show_failed(
        &self,
        message: SharedString,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let path = self.path.clone();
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

    pub(super) fn load_file(
        &self,
        changes: &[ChangedFile],
        fs: Arc<dyn Fs>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let path = self.path.clone();
        let change = changes
            .iter()
            .find(|change| change.diff.path.as_path() == path.as_path());
        match self.disk.load_plan(&path, change) {
            FileLoadPlan::Media(kind) => self.load_media(fs, kind, cx),
            FileLoadPlan::DeletedNote(note) => self.show_failed(note.into(), window, cx),
            FileLoadPlan::Text { deleted } => {
                let text = load_text_task(fs, &path, deleted, cx);
                self.load_text_content(text, window, cx)
            }
        }
    }

    fn load_text_content(
        &self,
        text: Task<Result<String>>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let path = self.path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let text = match text.await {
                Ok(text) => text,
                Err(error) => {
                    this.update_in(cx, |this, window, cx| {
                        if let Some(tab) = this.tabs.iter().find(|tab| tab.path == path) {
                            this.keep_focus_of_content(&tab.content, window, cx);
                        }
                        let failed = FileContent::Failed(format!("{error:#}").into());
                        this.set_content(&path, failed, cx);
                    })
                    .log_err();
                    return;
                }
            };
            if let Some(next) = this
                .update_in(cx, |this, window, cx| {
                    let tab = this.tabs.iter().find(|tab| tab.path == path)?;
                    Some(if matches!(tab.content, FileContent::Loaded { .. }) {
                        tab.replace_loaded_text(text, window, cx)
                    } else {
                        tab.show_new_text(text, window, cx)
                    })
                })
                .log_err()
                .flatten()
            {
                next.await;
            }
        })
    }

    fn replace_loaded_text(
        &self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let path = self.path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let set_text = this
                .update(cx, |this, cx| {
                    let tab = this.tabs.iter().find(|tab| tab.path == path)?;
                    let FileContent::Loaded { text_diff, .. } = &tab.content else {
                        return None;
                    };
                    (!text_diff.has_text(&text, cx)).then(|| text_diff.set_text(text, cx))
                })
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
        })
    }

    fn show_new_text(
        &self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let path = self.path.clone();
        cx.spawn_in(window, async move |this, cx| {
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
                    let compared =
                        text_diff.set_base_text(base_text(&base, &text_diff.buffer, cx), cx);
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
                if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.path == path) {
                    let subscription = tab.show_text(text_diff, has_entry, window, cx);
                    tab.diff_sync.sync_with_new_editor(base, subscription);
                }
                if this.active_file.as_deref() == Some(path.as_path()) {
                    this.shown_before = None;
                }
                cx.notify();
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
        })
    }

    fn show_text(
        &mut self,
        text_diff: TextDiff,
        is_changed: bool,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) -> Subscription {
        let path = self.path.clone();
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
        setup_file_editor(&editor, &path, inspector.clone(), cx);
        let left_path = path;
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
        self.diff_sync.text_loaded();
        self.content = FileContent::Loaded { text_diff, editor };
        subscription
    }

    pub(super) fn recolor(
        &self,
        language_registry: Option<Arc<LanguageRegistry>>,
        cx: &mut Context<Inspector>,
    ) -> Task<()> {
        let FileContent::Loaded { text_diff, .. } = &self.content else {
            return Task::ready(());
        };
        let buffer = text_diff.buffer.clone();
        let path = self.path.clone();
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

#[cfg(test)]
pub(crate) fn is_playing(inspector: &Inspector, cx: &App) -> bool {
    inspector.tabs.iter().any(|tab| tab.content.is_playing(cx))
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
