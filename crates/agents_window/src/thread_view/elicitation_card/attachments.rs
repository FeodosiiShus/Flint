//! Files and pictures in a typed answer, attached as in the message field. An answer is text, so
//! a picture is written to the disk and the agent gets its path.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{ExternalPaths, Image, Task};
use workspace::AppState;

use super::*;
use crate::thread_view::attachments::{
    Attachment, Incoming, PastedImage, accept_file_drops, attach, attach_button,
    attached_images_strip, hide_image_markers, image_marker, insert_written, pick_files,
    written_attachments,
};

pub(super) struct Attached {
    /// The pasted pictures of each field.
    images: Vec<Vec<PastedImage>>,
    /// How many files are still being read.
    reading: usize,
    saving: Option<Task<()>>,
    /// The answer that came from the message field, until its pictures are saved.
    from_message: Option<(String, Vec<PastedImage>)>,
    /// That answer again, if they could not be saved.
    unsaved: Option<(String, Vec<PastedImage>)>,
}

impl Attached {
    pub(super) fn new(fields: usize) -> Self {
        Self {
            images: vec![Vec::new(); fields],
            reading: 0,
            saving: None,
            from_message: None,
            unsaved: None,
        }
    }
}

struct PictureFile {
    path: PathBuf,
    image: Arc<Image>,
}

impl ElicitationCard {
    /// The editor a file goes into. A number or a fixed choice takes none.
    fn answer_editor(&self, field_index: usize) -> Option<Entity<Editor>> {
        let editors = match &self.elicitation.fields().get(field_index)?.input {
            FieldInput::Text { .. } => &self.text_editors,
            FieldInput::Choice { .. } | FieldInput::MultiChoice { .. } => &self.other_editors,
            FieldInput::Number { .. } | FieldInput::Boolean { .. } => return None,
        };
        editors.get(field_index)?.clone()
    }

    fn attach_to(
        &mut self,
        field_index: usize,
        incoming: Incoming,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.answer_editor(field_index) else {
            return;
        };
        self.attached.reading += 1;
        let fs = AppState::try_global(cx).map(|app_state| app_state.fs.clone());
        // A picked picture is on the disk already, so the agent gets it where it is.
        attach(
            self,
            incoming,
            false,
            fs,
            window,
            cx,
            move |this, attachments, window, cx| {
                this.attached.reading = this.attached.reading.saturating_sub(1);
                let Some(thread) = this.thread.upgrade() else {
                    return;
                };
                let Some(images) = this.attached.images.get_mut(field_index) else {
                    return;
                };
                let directory = thread.read(cx).directory.clone();
                let written = written_attachments(attachments, images, Some(&directory));
                insert_written(&editor, written, window, cx);
                hide_image_markers(&editor, images, window, cx);
                window.focus(&editor.focus_handle(cx), cx);
                this.error = None;
                cx.notify();
            },
        );
    }

    fn paste_into(
        &mut self,
        field_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(incoming) = cx
            .read_from_clipboard()
            .and_then(|item| Incoming::from_clipboard(item, true))
        else {
            return false;
        };
        self.attach_to(field_index, incoming, window, cx);
        true
    }

    /// `text`, the box of an answer, with its pictures, its button and what can be put on it.
    pub(super) fn with_attachments(
        &self,
        field_index: usize,
        editor: Entity<Editor>,
        text: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.answer_editor(field_index).as_ref() != Some(&editor) {
            return text.into_any_element();
        }
        let strip = self
            .attached
            .images
            .get(field_index)
            .and_then(|images| attached_images_strip(images, &editor, cx));
        let button = attach_button(cx.listener(move |_, _, window, cx| {
            pick_files(window, cx, move |this: &mut Self, paths, window, cx| {
                this.attach_to(field_index, Incoming::Files(paths), window, cx)
            })
        }));
        let row = h_flex()
            .w_full()
            .min_w_0()
            .gap_1()
            .child(div().flex_1().min_w_0().child(text))
            .child(
                div()
                    .id(("elicitation-attach", field_index))
                    .debug_selector(move || format!("elicitation-attach-{field_index}"))
                    .flex_none()
                    .child(button),
            );
        let field = accept_file_drops(
            v_flex()
                .w_full()
                .min_w_0()
                .gap_1p5()
                .children(strip)
                .child(row),
            cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                this.attach_to(
                    field_index,
                    Incoming::Files(paths.paths().to_vec()),
                    window,
                    cx,
                )
            }),
        )
        .capture_action(cx.listener(
            move |this, _: &editor::actions::Paste, window, cx| {
                if this.paste_into(field_index, window, cx) {
                    cx.stop_propagation();
                }
            },
        ));
        // Two fields may each have a first picture, which have the same id.
        div()
            .id(("elicitation-answer", field_index))
            .w_full()
            .min_w_0()
            .child(field)
            .into_any_element()
    }

    /// A drop beside the fields goes to the one that is being answered.
    pub(super) fn accept_drops_on_card(&self, card: Div, cx: &mut Context<Self>) -> Div {
        if !self.has_submit() {
            return card;
        }
        let field_index = std::iter::once(self.current_field)
            .chain(0..self.elicitation.fields().len())
            .find(|field_index| self.answer_editor(*field_index).is_some());
        let Some(field_index) = field_index else {
            return card;
        };
        accept_file_drops(
            card,
            cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                this.attach_to(
                    field_index,
                    Incoming::Files(paths.paths().to_vec()),
                    window,
                    cx,
                )
            }),
        )
    }

    /// Whether the answer has to wait for files. Says so under the fields.
    pub(super) fn is_attaching(&mut self, cx: &mut Context<Self>) -> bool {
        if self.attached.saving.is_some() {
            return true;
        }
        if self.attached.reading > 0 {
            self.error = Some(SharedString::new_static(
                "The files are still being attached",
            ));
            cx.notify();
            return true;
        }
        false
    }

    /// Answers with what was written in the message field. `None` if pictures can't answer this.
    pub(in crate::thread_view) fn answer_from_message(
        &mut self,
        text: &str,
        images: Vec<PastedImage>,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let [field] = self.elicitation.fields() else {
            return None;
        };
        let (value, other) = match &field.input {
            FieldInput::Text { .. } => (FieldValue::Text(text.to_string()), String::new()),
            FieldInput::Choice { .. } => (FieldValue::Choice(None), text.to_string()),
            FieldInput::MultiChoice { .. } => {
                (FieldValue::MultiChoice(Vec::new()), text.to_string())
            }
            FieldInput::Number { .. } | FieldInput::Boolean { .. } => return None,
        };
        if self.is_attaching(cx) {
            return Some(false);
        }
        *self.attached.images.first_mut()? = images.clone();
        self.attached.from_message = Some((text.to_string(), images));
        Some(self.send_answer(vec![value], vec![other], cx))
    }

    pub(in crate::thread_view) fn take_unsaved_message(
        &mut self,
    ) -> Option<(String, Vec<PastedImage>)> {
        self.attached.unsaved.take()
    }

    /// Accepts the form, after its pictures are written where its answers say they are.
    pub(super) fn send_answer(
        &mut self,
        mut values: Vec<FieldValue>,
        mut others: Vec<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let pictures = self.place_pictures(&mut values, &mut others, cx);
        let content = match self.elicitation.content(&values, &others) {
            Ok(content) => content,
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
                return false;
            }
        };
        let app_state = AppState::try_global(cx);
        let Some(app_state) = app_state.filter(|_| !pictures.is_empty()) else {
            self.respond(ElicitationResponse::Accept(content), cx);
            return true;
        };
        let fs = app_state.fs.clone();
        let written = cx.background_spawn(async move {
            for picture in pictures {
                if let Some(folder) = picture.path.parent() {
                    fs.create_dir(folder).await?;
                }
                fs.write(&picture.path, &picture.image.bytes).await?;
            }
            anyhow::Ok(())
        });
        self.attached.saving = Some(cx.spawn(async move |this, cx| {
            let written = written.await;
            this.update(cx, |this, cx| {
                this.attached.saving = None;
                let from_message = this.attached.from_message.take();
                match written {
                    Ok(()) => this.respond(ElicitationResponse::Accept(content), cx),
                    Err(error) => {
                        this.error = Some(format!("Could not save the picture: {error}").into());
                        this.attached.unsaved = from_message;
                        cx.notify();
                    }
                }
            })
            .log_err();
        }));
        true
    }

    /// Puts the path of each picture where its marker stands, and says which files to write.
    fn place_pictures(
        &self,
        values: &mut [FieldValue],
        others: &mut [String],
        cx: &App,
    ) -> Vec<PictureFile> {
        let mut pictures = Vec::new();
        let Some(thread) = self.thread.upgrade() else {
            return pictures;
        };
        let thread = thread.read(cx);
        let folder = answer_pictures_folder(thread.session_id().unwrap_or_default());
        for (field_index, images) in self.attached.images.iter().enumerate() {
            let text = match values.get_mut(field_index) {
                Some(FieldValue::Text(text)) => Some(text),
                _ => others.get_mut(field_index),
            };
            let Some(text) = text else {
                continue;
            };
            for pasted in images {
                let marker = image_marker(pasted.number);
                if !text.contains(&marker) {
                    continue;
                }
                let path = picture_path(&folder, &pasted.image);
                let written = written_attachments(
                    vec![Attachment::File(path.clone())],
                    &mut Vec::new(),
                    Some(&thread.directory),
                );
                *text = text
                    .replace(&format!("{marker} "), &written)
                    .replace(&marker, &written);
                pictures.push(PictureFile {
                    path,
                    image: pasted.image.clone(),
                });
            }
        }
        pictures
    }
}

/// Where the pictures of the answers of a session are kept, until the session is deleted.
fn answer_pictures_folder(session_id: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    session_id.hash(&mut hasher);
    paths::data_dir()
        .join("agent-answer-pictures")
        .join(format!("{:x}", hasher.finish()))
}

pub(crate) fn delete_answer_pictures(session_id: &str, cx: &App) {
    let Some(app_state) = AppState::try_global(cx) else {
        return;
    };
    let folder = answer_pictures_folder(session_id);
    cx.background_spawn(async move {
        let options = fs::RemoveOptions {
            recursive: true,
            ignore_if_not_exists: true,
        };
        app_state.fs.remove_dir(&folder, options).await
    })
    .detach_and_log_err(cx);
}

fn picture_path(folder: &Path, image: &Image) -> PathBuf {
    let extension = match image.format {
        gpui::ImageFormat::Jpeg => "jpg",
        gpui::ImageFormat::Gif => "gif",
        gpui::ImageFormat::Webp => "webp",
        gpui::ImageFormat::Png
        | gpui::ImageFormat::Svg
        | gpui::ImageFormat::Bmp
        | gpui::ImageFormat::Tiff
        | gpui::ImageFormat::Ico
        | gpui::ImageFormat::Pnm => "png",
    };
    folder.join(format!("{}.{extension}", image.id))
}
