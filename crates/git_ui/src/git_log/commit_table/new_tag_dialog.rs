use git::Oid;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    SharedString, Subscription, Window,
};
use menu::{Cancel, Confirm};
use ui::{
    DIALOG_METRICS, DialogButton, DialogWidth, Modal, ModalFooter, ModalHeader, Tooltip,
    prelude::*, strong_text,
};
use ui_input::{ErasedEditorEvent, InputField};
use workspace::ModalView;

use crate::branch_operations::{BranchContext, error_notice};
use crate::merge_tool::conflict_resolution::labels::short_hash;

const TAG_NAME_LABEL: &str = "Enter the name of new tag";
const OK_LABEL: &str = "OK";
const CANCEL_LABEL: &str = "Cancel";
const TITLE_PREFIX: &str = "Create New Tag On";
const INVALID_TAG_CHARACTERS: &str = "~^:?*[\\";

fn dialog_title(reference: &str, subject: Option<&str>) -> String {
    let short_reference = short_hash(reference);
    match subject.map(str::trim).filter(|subject| !subject.is_empty()) {
        Some(subject) => format!("{TITLE_PREFIX} {short_reference} {subject}"),
        None => format!("{TITLE_PREFIX} {short_reference}"),
    }
}

fn tag_name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("Enter a name for the new tag".to_string());
    }
    if name.starts_with('-') {
        return Some("A tag name cannot start with '-'".to_string());
    }
    if name == "HEAD" {
        return Some("HEAD is a reserved tag name".to_string());
    }
    if name.chars().any(char::is_whitespace) {
        return Some("A tag name cannot contain whitespace".to_string());
    }
    if let Some(character) = name.chars().find(|character| {
        character.is_ascii_control() || INVALID_TAG_CHARACTERS.contains(*character)
    }) {
        return Some(format!("A tag name cannot contain '{character}'"));
    }
    if name.contains("..") {
        return Some("A tag name cannot contain '..'".to_string());
    }
    if name.contains("@{") {
        return Some("A tag name cannot contain '@{'".to_string());
    }
    if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        return Some("A tag name cannot start or end with '/' or contain '//'".to_string());
    }
    if name.ends_with('.') {
        return Some("A tag name cannot end with '.'".to_string());
    }
    if name
        .split('/')
        .any(|component| component.starts_with('.') || component.ends_with(".lock"))
    {
        return Some(
            "A tag name cannot have a part starting with '.' or ending with '.lock'".to_string(),
        );
    }
    None
}

pub(super) fn open(
    context: BranchContext,
    commit: Oid,
    subject: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog_context = context.clone();
    context.open_modal(window, cx, move |window, cx| {
        NewTagDialog::new(dialog_context, commit, subject, window, cx)
    });
}

pub(crate) struct NewTagDialog {
    context: BranchContext,
    reference: String,
    pub(crate) title: SharedString,
    input: Entity<InputField>,
    _editor_subscription: Subscription,
}

impl NewTagDialog {
    fn new(
        context: BranchContext,
        commit: Oid,
        subject: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let reference = commit.to_string();
        let title: SharedString = dialog_title(&reference, subject.as_deref()).into();
        let input = cx.new(|cx| InputField::new(window, cx, "").label(TAG_NAME_LABEL));
        let dialog = cx.entity().downgrade();
        let editor = input.read(cx).editor().clone();
        let editor_subscription = editor.subscribe(
            Box::new(move |event, _window, cx| {
                if event == ErasedEditorEvent::BufferEdited {
                    dialog
                        .update(cx, |this, cx| {
                            this.refresh_error(cx);
                            cx.notify();
                        })
                        .ok();
                }
            }),
            window,
            cx,
        );
        Self {
            context,
            title,
            reference,
            input,
            _editor_subscription: editor_subscription,
        }
    }

    fn refresh_error(&mut self, cx: &mut Context<Self>) {
        let name = self.tag_name(cx);
        let error = if name.is_empty() {
            None
        } else {
            tag_name_problem(&name)
        };
        self.input
            .update(cx, |input, cx| input.set_error(error, cx));
    }

    fn tag_name(&self, cx: &App) -> String {
        self.input.read(cx).text(cx)
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        self.submit(cx);
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let name = self.tag_name(cx);
        if tag_name_problem(&name).is_some() {
            return;
        }
        cx.emit(DismissEvent);
        create_tag(self.context.clone(), name, self.reference.clone(), cx);
    }
}

fn create_tag(context: BranchContext, name: String, reference: String, cx: &mut App) {
    let receiver = context.repository.update(cx, |repository, _| {
        repository.create_tag(name.clone(), reference)
    });
    cx.spawn(async move |cx| {
        let Ok(Err(error)) = receiver.await else {
            return;
        };
        cx.update(|cx| {
            if let Some(notice) = error_notice("tag", &error) {
                context.notify(notice.title(format!("Could not create tag {name}")), cx);
            }
        });
    })
    .detach();
}

impl EventEmitter<DismissEvent> for NewTagDialog {}

impl ModalView for NewTagDialog {}

impl Focusable for NewTagDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for NewTagDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_confirm = tag_name_problem(&self.tag_name(cx)).is_none();
        v_flex()
            .key_context("NewTagDialog")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Small, window, cx)
            .child(
                Modal::new("new-tag-dialog", None)
                    .header(
                        ModalHeader::new()
                            .child(
                                div()
                                    .id("new-tag-dialog-title")
                                    .min_w_0()
                                    .tooltip(Tooltip::text(self.title.clone()))
                                    .child(
                                        Label::new(self.title.clone())
                                            .color(Color::Custom(strong_text(cx)))
                                            .weight(FontWeight::SEMIBOLD)
                                            .truncate(),
                                    ),
                            )
                            .show_dismiss_button(true),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .px(DIALOG_METRICS.padding_x)
                            .child(self.input.clone()),
                    )
                    .footer(
                        ModalFooter::new()
                            .end_button(
                                DialogButton::new("new-tag-cancel", CANCEL_LABEL)
                                    .default_button(false)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                            )
                            .end_button(
                                DialogButton::new("new-tag-confirm", OK_LABEL)
                                    .default_button(true)
                                    .disabled(!can_confirm)
                                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_names_follow_git_ref_name_rules() {
        assert_eq!(tag_name_problem("v1.0.0"), None);
        assert_eq!(tag_name_problem("refs/tags/x"), None);
        assert_eq!(tag_name_problem("head"), None);
        assert_eq!(
            tag_name_problem("-v1").as_deref(),
            Some("A tag name cannot start with '-'")
        );
        assert_eq!(
            tag_name_problem("HEAD").as_deref(),
            Some("HEAD is a reserved tag name")
        );
        assert!(tag_name_problem("").is_some());
        assert!(tag_name_problem("release 1").is_some());
        assert!(tag_name_problem("v1\t").is_some());
        assert!(tag_name_problem("a..b").is_some());
        assert!(tag_name_problem("a/.b").is_some());
        assert!(tag_name_problem("a.lock/b").is_some());
        assert!(tag_name_problem("a.").is_some());
        assert!(tag_name_problem("a~b").is_some());
        assert!(tag_name_problem("a@{b").is_some());
    }

    #[test]
    fn dialog_title_uses_the_short_hash_and_optional_subject() {
        let reference = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(dialog_title(reference, None), "Create New Tag On 01234567");
        assert_eq!(
            dialog_title(reference, Some("Add feature")),
            "Create New Tag On 01234567 Add feature"
        );
        assert_eq!(
            dialog_title(reference, Some("   ")),
            "Create New Tag On 01234567"
        );
    }
}
