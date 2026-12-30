//! Files and pictures in a typed answer, attached as in the message field. An answer is text, so
//! a picture is written to the disk and the agent gets its path.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{Image, Task};
use ui::Chip;
use workspace::AppState;

use super::*;
use crate::thread::elicitation::with_paths;
use crate::thread_view::attachments::{
    Attachment, Incoming, PastedImage, accept_file_drops, attach, attach_button,
    attached_images_strip, hide_image_markers, image_marker, insert_written, pick_files,
    without_markers, written_attachments,
};

pub(super) struct Attached {
    /// The pasted pictures of each field.
    images: Vec<Vec<PastedImage>>,
    /// The files of each field, shown as chips.
    files: Vec<Vec<PathBuf>>,
    /// How many files are still being read.
    reading: usize,
    saving: Option<Task<()>>,
    /// The answer that came from the message field, until its pictures are saved.
    from_message: Option<(String, Vec<PastedImage>)>,
    /// That answer again, if they could not be saved.
    unsaved: Option<(String, Vec<PastedImage>)>,
}

impl Attached {
    pub(super) fn is_busy(&self) -> bool {
        self.reading > 0 || self.saving.is_some()
    }

    pub(super) fn new(fields: usize) -> Self {
        Self {
            images: vec![Vec::new(); fields],
            files: vec![Vec::new(); fields],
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
                let directory = thread.read(cx).working_directory().to_path_buf();
                let (files, attachments) = attachments
                    .into_iter()
                    .partition::<Vec<_>, _>(|attachment| matches!(attachment, Attachment::File(_)));
                this.add_files(field_index, files);
                let Some(images) = this.attached.images.get_mut(field_index) else {
                    return;
                };
                let written = written_attachments(attachments, images, Some(&directory));
                insert_written(&editor, written, window, cx);
                hide_image_markers(&editor, images, window, cx);
                window.focus(&editor.focus_handle(cx), cx);
                this.notify_answer_field(field_index, cx);
                this.clear_error(cx);
                cx.notify();
            },
        );
    }

    fn add_files(&mut self, field_index: usize, files: Vec<Attachment>) {
        let Some(chips) = self.attached.files.get_mut(field_index) else {
            return;
        };
        for file in files {
            if let Attachment::File(path) = file
                && !chips.contains(&path)
            {
                chips.push(path);
            }
        }
        // Like typing an own answer, this takes the place of a picked option.
        if !chips.is_empty()
            && let Some(FieldValue::Choice(choice)) = self.values.get_mut(field_index)
        {
            *choice = None;
        }
    }

    pub(super) fn has_files_in(&self, field_index: usize) -> bool {
        self.attached
            .files
            .get(field_index)
            .is_some_and(|files| !files.is_empty())
    }

    /// Whether anything waits in the card, or is being read into it.
    pub(in crate::thread_view) fn holds_attachments(&self, cx: &App) -> bool {
        self.attached.reading > 0
            || self.attached.files.iter().any(|files| !files.is_empty())
            || (0..self.attached.images.len())
                .any(|field_index| !self.marked_pictures(field_index, cx).is_empty())
    }

    /// The pictures of a field whose marker is still in its box.
    fn marked_pictures(&self, field_index: usize, cx: &App) -> Vec<PastedImage> {
        let Some(editor) = self.answer_editor(field_index) else {
            return Vec::new();
        };
        let text = editor.read(cx).text(cx);
        let images = self.attached.images.get(field_index).into_iter().flatten();
        images
            .filter(|pasted| text.contains(&image_marker(pasted.number)))
            .cloned()
            .collect()
    }

    /// Takes the files of a field away, as a picked option takes the place of an own answer.
    pub(super) fn drop_files_for_option(&mut self, is_picked: bool, field_index: usize) {
        if let Some(files) = self.attached.files.get_mut(field_index)
            && is_picked
        {
            files.clear();
        }
        if let Some(images) = self.attached.images.get_mut(field_index)
            && is_picked
        {
            images.clear();
        }
    }

    pub(super) fn note_field_begun(
        &self,
        editor: &Entity<Editor>,
        event: &EditorEvent,
        cx: &mut App,
    ) {
        crate::thread_view::attachments::restore::note_begun(editor, event, cx);
    }

    pub(super) fn restore_field_markers(
        &mut self,
        field_index: usize,
        editor: &Entity<Editor>,
        cx: &mut App,
    ) {
        let images = self
            .attached
            .images
            .get(field_index)
            .map(|images| images.as_slice())
            .unwrap_or(&[]);
        crate::thread_view::attachments::restore::restore_missing_markers(editor, images, cx);
    }

    fn render_chips(&self, field_index: usize, cx: &mut Context<Self>) -> Option<Div> {
        let files = self.attached.files.get(field_index)?;
        let chips = files.iter().enumerate().map(|(index, path)| {
            let name: SharedString = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
                .into();
            let full = path.to_string_lossy().into_owned();
            h_flex()
                .debug_selector(move || format!("attached-file-{field_index}-{index}"))
                .min_w_0()
                .max_w_full()
                .gap(px(4.))
                .child(
                    Chip::new(name.clone())
                        .truncate()
                        .icon(IconName::File)
                        .label_size(LabelSize::Small)
                        .tooltip(Tooltip::text(full)),
                )
                .child(
                    div()
                        .flex_none()
                        .debug_selector(move || {
                            format!("remove-attached-file-{field_index}-{index}")
                        })
                        .child(
                            CloseButton::new(
                                ("remove-attached-file", index),
                                CloseButtonSize::Inline,
                            )
                            .aria_label(format!("Remove {name}"))
                            .tooltip(Tooltip::text("Remove File"))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(files) = this.attached.files.get_mut(field_index)
                                        && index < files.len()
                                    {
                                        files.remove(index);
                                        this.clear_error(cx);
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                )
        });
        (!files.is_empty()).then(|| h_flex().w_full().flex_wrap().gap(px(8.)).children(chips))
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
            .gap(px(8.))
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
                .gap(px(8.))
                .children(strip)
                .children(self.render_chips(field_index, cx))
                .child(row),
            cx.listener(move |this, paths: &[PathBuf], window, cx| {
                this.attach_to(field_index, Incoming::Files(paths.to_vec()), window, cx)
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

    pub(super) fn notify_answer_field(&self, field_index: usize, cx: &mut Context<Self>) {
        let field = self
            .other_fields
            .get(field_index)
            .and_then(Option::as_ref)
            .or_else(|| self.text_fields.get(field_index).and_then(Option::as_ref))
            .cloned();
        if let Some(field) = field {
            field.update(cx, |_, cx| cx.notify());
        }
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
            cx.listener(move |this, paths: &[PathBuf], window, cx| {
                this.attach_to(field_index, Incoming::Files(paths.to_vec()), window, cx)
            }),
        )
    }

    /// Whether the answer has to wait for files. Says so under the fields.
    pub(super) fn is_attaching(&mut self, cx: &mut Context<Self>) -> bool {
        if self.attached.saving.is_some() {
            return true;
        }
        if self.attached.reading > 0 {
            self.set_error(
                SharedString::new_static("The files are still being attached"),
                cx,
            );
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
        let pictures = self.place_attachments(&mut values, &mut others, cx);
        let content = match self.elicitation.content(&values, &others) {
            Ok(content) => content,
            Err(error) => {
                self.attached.from_message = None;
                self.set_error(error.into(), cx);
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
                        this.set_error(format!("Could not save the picture: {error}").into(), cx);
                        this.attached.unsaved = from_message;
                        cx.notify();
                    }
                }
            })
            .log_err();
        }));
        true
    }

    /// Names the files and pictures of each field below what was typed there, and says which
    /// pictures to write.
    fn place_attachments(
        &self,
        values: &mut [FieldValue],
        others: &mut [String],
        cx: &App,
    ) -> Vec<PictureFile> {
        let mut pictures = Vec::new();
        let Some(thread) = self.thread.upgrade() else {
            return pictures;
        };
        let folder = answer_pictures_folder(thread.read(cx).session_id().unwrap_or_default());
        for (field_index, files) in self.attached.files.iter().enumerate() {
            let text = match values.get_mut(field_index) {
                Some(FieldValue::Text(text)) => Some(text),
                _ => others.get_mut(field_index),
            };
            let Some(text) = text else {
                continue;
            };
            // A message answers the only field, with its own pictures beside the card's.
            let message_images = self
                .attached
                .from_message
                .as_ref()
                .map(|(_, images)| images.as_slice());
            let card_images = self.marked_pictures(field_index, cx);
            let marked = message_images
                .unwrap_or_default()
                .iter()
                .filter(|pasted| text.contains(&image_marker(pasted.number)));
            let mut paths = files.clone();
            for pasted in card_images.iter().chain(marked) {
                let path = picture_path(&folder, &pasted.image);
                paths.push(path.clone());
                pictures.push(PictureFile {
                    path,
                    image: pasted.image.clone(),
                });
            }
            let typed = without_markers(text, message_images.unwrap_or(&card_images));
            *text = with_paths(&typed, &paths);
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
