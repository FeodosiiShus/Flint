//! Reading the files of the panel's tabs, and showing pictures and videos among them.

use super::*;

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
        match FileKind::of(&path) {
            // An SVG is also read as the text it is.
            kind @ (FileKind::Image | FileKind::Video)
                if !path.extension().is_some_and(|extension| extension == "svg") =>
            {
                return self.load_media(path, kind, cx);
            }
            FileKind::Image | FileKind::Video | FileKind::Audio | FileKind::Other => {}
        }
        let unsaved = editor_files::unsaved_text(&path, cx);
        let text = cx.background_spawn({
            let (fs, path) = (self.fs.clone(), path.clone());
            async move {
                match unsaved {
                    Some(text) => Ok(text.to_string()),
                    None => load_text(fs.as_ref(), &path).await,
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let text = match text.await {
                Ok(text) => text,
                Err(error) => {
                    this.update_in(cx, |this, window, cx| {
                        if let Some(tab) = this.tabs.iter().find(|tab| tab.path == path) {
                            this.keep_focus_of_content(&tab.content, window, cx);
                        }
                        this.set_content(
                            &path,
                            FileContent::Failed(format!("{error:#}").into()),
                            cx,
                        )
                    })
                    .ok();
                    return;
                }
            };
            let shown = this
                .read_with(cx, |this, _| {
                    let tab = this.tabs.iter().find(|tab| tab.path == path)?;
                    match &tab.content {
                        FileContent::Loaded { buffer, .. } => Some(buffer.clone()),
                        FileContent::Loading
                        | FileContent::Image(_)
                        | FileContent::Video(_)
                        | FileContent::Failed(_) => None,
                    }
                })
                .ok()
                .flatten();
            if let Some(buffer) = shown {
                // Only what changed is replaced, so the rest keeps its colors and its place.
                let diff = buffer.update(cx, |buffer, cx| buffer.diff(text, cx)).await;
                buffer.update(cx, |buffer, cx| buffer.apply_diff(diff, cx));
                return;
            }

            let buffer = cx.new(|cx| Buffer::local(text, cx));
            let Ok(colored) =
                this.update(cx, |this, cx| this.color(buffer.clone(), path.clone(), cx))
            else {
                return;
            };
            // The colors come with the text unless they take longer than a reader would wait.
            let deadline = cx.background_executor().timer(COLORS_DEADLINE);
            let late_colors = match futures::future::select(colored, deadline).await {
                Either::Left(_) => None,
                Either::Right((_, colored)) => Some(colored),
            };
            this.update_in(cx, |this, window, cx| {
                let editor = cx.new(|cx| read_only_editor(buffer.clone(), window, cx));
                let content = FileContent::Loaded { buffer, editor };
                this.set_content(&path, content, cx);
            })
            .ok();
            // Not a part of this task, which ends early when the file is read again.
            if let Some(colored) = late_colors {
                colored.detach();
            }
        })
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
