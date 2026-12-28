//! The card a form from the agent is answered in: omp's `ask` and plan
//! approval, Claude Code's AskUserQuestion, and MCP servers' questions and
//! sign-in pages.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1366 lines")
)]

use agent_client_protocol_schema::v1::{PermissionOptionKind, ToolKind};
use editor::{Editor, EditorEvent};
use gpui::{
    Action, Entity, FocusHandle, Focusable, FontWeight, ScrollHandle, Stateful, Subscription,
    WeakEntity,
};
use markdown::{Markdown, MarkdownElement};
use serde_json::{Map, Value};
use ui::{CloseButton, CloseButtonSize, GLASS_RADIUS_MEDIUM, Tooltip, prelude::*};
use ui_input::InputField;
use util::ResultExt as _;

use super::{
    links, named,
    permission_prompts::{
        AllowAlways, AllowOnce, AnswerWeight, RejectOnce, answer_button, answer_row,
        question_header, wants_to,
    },
    scroll_wheel,
};
use crate::{
    design,
    text_style::{AgentText, StyledAgentText as _, markdown_style},
    thread::{
        AgentThread,
        elicitation::{
            ChoiceOption, Elicitation, ElicitationField, ElicitationKind, ElicitationResponse,
            FieldInput, FieldValue, ToolApproval,
        },
    },
};

const MAX_INSET_HEIGHT: Pixels = px(240.);
const DENY_OPTION: &str = "Deny";

mod approval;
pub(crate) mod attachments;
mod error;
mod options;

pub(in crate::thread_view) use approval::Approval;
use approval::approval_kind;
#[cfg(test)]
pub(in crate::thread_view) use approval::{ApprovalDetails, ArgumentValue};
use options::{OptionMark, option_row};

fn input_field_editor(field: &Entity<InputField>, cx: &App) -> Option<Entity<Editor>> {
    field
        .read(cx)
        .editor()
        .as_any()
        .downcast_ref::<Entity<Editor>>()
        .cloned()
}

pub(super) enum ElicitationSubject {
    Question(Entity<Markdown>),
    Approval(Approval),
}

pub(super) fn request_header(
    icon: IconName,
    tint: Color,
    title: impl IntoElement,
    asked_by: SharedString,
    trailing: Option<AnyElement>,
    _cx: &App,
) -> Div {
    h_flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap(px(8.))
        .child(
            h_flex()
                .flex_none()
                .h(px(23.))
                .child(Icon::new(icon).size(IconSize::Medium).color(tint)),
        )
        .child(
            v_flex().flex_1().min_w_0().child(title).child(
                div()
                    .w_full()
                    .min_w_0()
                    .debug_selector(|| "request-asked-by".into())
                    .child(
                        Label::new(asked_by)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    ),
            ),
        )
        .children(trailing)
}

fn scrolls_inside(element: Stateful<Div>, scroll: &ScrollHandle) -> Stateful<Div> {
    element
        .max_h(MAX_INSET_HEIGHT)
        .overflow_y_scroll()
        .track_scroll(scroll)
        .on_scroll_wheel(scroll_wheel::stop_at_end(scroll.clone()))
}

pub(super) fn request_inset(
    id: impl Into<ElementId>,
    scroll: &ScrollHandle,
    cx: &App,
) -> Stateful<Div> {
    let inset = v_flex()
        .id(id)
        .w_full()
        .min_w_0()
        .px(px(12.))
        .py(px(8.))
        .gap(px(8.))
        .rounded(GLASS_RADIUS_MEDIUM)
        .bg(design::question_code_fill(cx))
        .agent_text(AgentText::Code, cx);
    scrolls_inside(inset, scroll)
}

pub(super) fn request_actions() -> Div {
    h_flex()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .justify_start()
        .gap(px(8.))
}

struct OptionFocus {
    handle: FocusHandle,
    value: String,
}

pub struct ElicitationCard {
    thread: WeakEntity<AgentThread>,
    elicitation: Elicitation,
    pub(super) subject: ElicitationSubject,
    pub(super) values: Vec<FieldValue>,
    /// The editor of each text or number field.
    pub(super) text_editors: Vec<Option<Entity<Editor>>>,
    /// The field of each text or number field.
    text_fields: Vec<Option<Entity<InputField>>>,
    /// The editor for the typed answer of each choice that takes one.
    other_editors: Vec<Option<Entity<Editor>>>,
    /// The field for the typed answer of each choice that takes one.
    other_fields: Vec<Option<Entity<InputField>>>,
    option_focuses: Vec<Vec<OptionFocus>>,
    pub(super) error: Option<SharedString>,
    error_field: Option<usize>,
    attached: attachments::Attached,
    current_field: usize,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ElicitationCard {
    pub fn new(
        thread: WeakEntity<AgentThread>,
        elicitation: Elicitation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let values = elicitation.initial_values();
        let mut text_editors = Vec::new();
        let mut text_fields = Vec::new();
        let mut other_editors = Vec::new();
        let mut other_fields = Vec::new();
        for (field, value) in elicitation.fields().iter().zip(&values) {
            let takes_text = matches!(
                field.input,
                FieldInput::Text { .. } | FieldInput::Number { .. }
            );
            let placeholder = field
                .description
                .clone()
                .unwrap_or_else(|| "Your answer…".into());
            let initial = match value {
                FieldValue::Text(text) => text.clone(),
                _ => String::new(),
            };
            let field_entity = takes_text.then(|| {
                let field_entity = cx.new(|cx| InputField::new(window, cx, placeholder.as_ref()));
                if !initial.is_empty() {
                    field_entity.update(cx, |field, cx| {
                        field.set_text(&initial, window, cx);
                        cx.notify();
                    });
                }
                field_entity
            });
            text_editors.push(
                field_entity
                    .as_ref()
                    .and_then(|field| input_field_editor(field, cx)),
            );
            text_fields.push(field_entity);
            let other_field = field
                .other_key
                .as_ref()
                .map(|_| cx.new(|cx| InputField::new(window, cx, "Other answer…")));
            other_editors.push(
                other_field
                    .as_ref()
                    .and_then(|field| input_field_editor(field, cx)),
            );
            other_fields.push(other_field);
        }
        let subject = match elicitation.tool_approval() {
            Some(asked) => ElicitationSubject::Approval(Approval::new(asked)),
            None => {
                let question = elicitation.question();
                ElicitationSubject::Question(AgentThread::asked_markdown(question, &thread, cx))
            }
        };
        let shows_options =
            elicitation.tool_approval().is_none() && elicitation.single_confirmation().is_none();
        let option_focuses = elicitation
            .fields()
            .iter()
            .map(|field| {
                if !shows_options {
                    return Vec::new();
                }
                match &field.input {
                    FieldInput::Choice { options, .. }
                    | FieldInput::MultiChoice { options, .. } => options
                        .iter()
                        .map(|option| OptionFocus {
                            handle: cx.focus_handle(),
                            value: option.value.clone(),
                        })
                        .collect(),
                    FieldInput::Boolean { .. } => ["true", "false"]
                        .into_iter()
                        .map(|value| OptionFocus {
                            handle: cx.focus_handle(),
                            value: value.to_string(),
                        })
                        .collect(),
                    FieldInput::Text { .. } | FieldInput::Number { .. } => Vec::new(),
                }
            })
            .collect();
        let mut subscriptions = Vec::new();
        for field_index in 0..text_editors.len() {
            if let Some(editor) = text_editors.get(field_index).cloned().flatten() {
                subscriptions.push(cx.subscribe(
                    &editor,
                    move |this: &mut Self, _, event: &EditorEvent, cx| {
                        if matches!(event, EditorEvent::BufferEdited) {
                            this.clear_error(cx);
                            cx.notify();
                        }
                    },
                ));
            }
            if let Some(editor) = other_editors.get(field_index).cloned().flatten() {
                let clears_choice = matches!(
                    elicitation
                        .fields()
                        .get(field_index)
                        .map(|field| &field.input),
                    Some(FieldInput::Choice { .. })
                );
                let other = editor.clone();
                subscriptions.push(cx.subscribe(
                    &editor,
                    move |this: &mut Self, _, event: &EditorEvent, cx| {
                        if matches!(event, EditorEvent::BufferEdited) {
                            let has_text = !other.read(cx).text(cx).trim().is_empty();
                            if clears_choice
                                && has_text
                                && let Some(FieldValue::Choice(choice)) =
                                    this.values.get_mut(field_index)
                            {
                                *choice = None;
                            }
                            this.clear_error(cx);
                            cx.notify();
                        }
                    },
                ));
            }
        }
        let attached = attachments::Attached::new(text_editors.len());
        Self {
            thread,
            elicitation,
            subject,
            values,
            text_editors,
            text_fields,
            other_editors,
            other_fields,
            option_focuses,
            error: None,
            error_field: None,
            attached,
            current_field: 0,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn request_id(&self) -> &serde_json::Value {
        &self.elicitation.request_id
    }

    fn option_focus(&self, field_index: usize, option_index: usize) -> Option<&FocusHandle> {
        self.option_focuses
            .get(field_index)
            .and_then(|options| options.get(option_index))
            .map(|option| &option.handle)
    }

    fn focused_option(&self, window: &Window) -> Option<(usize, String)> {
        self.option_focuses
            .iter()
            .enumerate()
            .find_map(|(field_index, options)| {
                options
                    .iter()
                    .find(|option| option.handle.is_focused(window))
                    .map(|option| (field_index, option.value.clone()))
            })
    }

    fn focus_targets(&self, cx: &App) -> Vec<FocusHandle> {
        let mut targets = Vec::new();
        for field_index in 0..self.elicitation.fields().len() {
            if let Some(options) = self.option_focuses.get(field_index) {
                targets.extend(options.iter().map(|option| option.handle.clone()));
            }
            if let Some(editor) = self.text_editors.get(field_index).and_then(Option::as_ref) {
                targets.push(editor.focus_handle(cx));
            }
            if let Some(editor) = self.other_editors.get(field_index).and_then(Option::as_ref) {
                targets.push(editor.focus_handle(cx));
            }
        }
        targets
    }

    /// Moves to the next or previous option or field, around the ends.
    fn move_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.focus_targets(cx);
        let Some(last) = targets.len().checked_sub(1) else {
            return;
        };
        let focused = targets.iter().position(|handle| handle.is_focused(window));
        let next = match (focused, forward) {
            (Some(index), true) if index < last => index + 1,
            (Some(_) | None, true) => 0,
            (Some(index), false) if index > 0 => index - 1,
            (Some(_) | None, false) => last,
        };
        if let Some(handle) = targets.get(next) {
            window.focus(handle, cx);
        }
    }

    /// Whether the card ends in a Submit button, rather than in buttons that answer at once.
    fn has_submit(&self) -> bool {
        match self.elicitation.kind {
            ElicitationKind::Url { .. } => false,
            ElicitationKind::Form(_) => {
                self.elicitation.single_pick().is_none()
                    && self.elicitation.single_confirmation().is_none()
            }
        }
    }

    fn is_field_answered(&self, field_index: usize, cx: &App) -> bool {
        let Some(field) = self.elicitation.fields().get(field_index) else {
            return true;
        };
        if self.has_files_in(field_index) {
            return true;
        }
        match &field.input {
            FieldInput::Text { .. } | FieldInput::Number { .. } => self
                .text_editors
                .get(field_index)
                .and_then(Option::as_ref)
                .is_some_and(|editor| !editor.read(cx).text(cx).trim().is_empty()),
            FieldInput::Choice { .. } | FieldInput::MultiChoice { .. } => {
                let picked = match self.values.get(field_index) {
                    Some(FieldValue::Choice(choice)) => choice.is_some(),
                    Some(FieldValue::MultiChoice(choices)) => !choices.is_empty(),
                    _ => false,
                };
                picked
                    || (field.other_key.is_some()
                        && self
                            .other_editors
                            .get(field_index)
                            .and_then(Option::as_ref)
                            .is_some_and(|editor| !editor.read(cx).text(cx).trim().is_empty()))
            }
            FieldInput::Boolean { .. } => matches!(
                self.values.get(field_index),
                Some(FieldValue::Boolean(Some(_)))
            ),
        }
    }

    /// The question to go on with after the one at `start`. One that may stay open is passed only
    /// once, on the way to the last question.
    fn next_unanswered_field(&self, start: usize, cx: &App) -> Option<usize> {
        let fields = self.elicitation.fields();
        let is_open = |field_index: &usize| !self.is_field_answered(*field_index, cx);
        (start + 1..fields.len()).find(is_open).or_else(|| {
            (0..start.min(fields.len()))
                .filter(|field_index| fields[*field_index].required)
                .find(is_open)
        })
    }

    fn go_to_field(&mut self, field_index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.current_field = field_index;
        let handle = self
            .option_focuses
            .get(field_index)
            .and_then(|options| options.first())
            .map(|option| option.handle.clone())
            .or_else(|| {
                self.text_editors
                    .get(field_index)
                    .and_then(Option::as_ref)
                    .map(|editor| editor.focus_handle(cx))
            })
            .or_else(|| {
                self.other_editors
                    .get(field_index)
                    .and_then(Option::as_ref)
                    .map(|editor| editor.focus_handle(cx))
            })
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&handle, cx);
        cx.notify();
    }

    fn advance_or_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_submit() {
            return;
        }
        match self.next_unanswered_field(self.current_field, cx) {
            Some(next) => self.go_to_field(next, window, cx),
            None => self.submit(cx),
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((field_index, value)) = self.focused_option(window) {
            self.choose_option(field_index, &value, window, cx);
        } else if self.has_submit() {
            self.advance_or_submit(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn choose_option(
        &mut self,
        field_index: usize,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let single_key = self
            .elicitation
            .single_pick()
            .map(|(field, _)| field.key.clone());
        if let Some(key) = single_key {
            self.accept_one(&key, Value::String(value.to_string()), cx);
        } else {
            self.pick_with_window(field_index, value, window, cx);
        }
    }

    /// Enter in the empty message field. It shows an open question before it passes it.
    pub(super) fn press_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_submit() && !self.is_field_answered(self.current_field, cx) {
            self.go_to_field(self.current_field, window, cx);
        } else {
            self.advance_or_submit(window, cx);
        }
    }

    /// The question whose text field has the keyboard, and what is typed there.
    pub(super) fn focused_answer(&self, window: &Window, cx: &App) -> Option<(usize, String)> {
        let fields = self.text_editors.iter().enumerate();
        fields
            .chain(self.other_editors.iter().enumerate())
            .find_map(|(field_index, editor)| {
                let editor = editor.as_ref()?;
                editor
                    .focus_handle(cx)
                    .is_focused(window)
                    .then(|| (field_index, editor.read(cx).text(cx)))
            })
    }

    pub(super) fn choose_number(
        &mut self,
        digit: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !(1..=9).contains(&digit) {
            return false;
        }
        if let Some((field, options)) = self.elicitation.single_pick() {
            let Some(option) = options.get(digit - 1).cloned() else {
                return false;
            };
            let key = field.key.clone();
            self.accept_one(&key, Value::String(option.value), cx);
            return true;
        }
        if let Some(field) = self.elicitation.single_confirmation().cloned() {
            let answer = match digit {
                1 => true,
                2 => false,
                _ => return false,
            };
            self.accept_one(&field.key, Value::Bool(answer), cx);
            return true;
        }
        if let Some((field_index, _)) = self.focused_answer(window, cx) {
            self.current_field = field_index;
        }
        let field_index = self.current_field;
        let Some(field) = self.elicitation.fields().get(field_index) else {
            return false;
        };
        let value = match &field.input {
            FieldInput::Choice { options, .. } | FieldInput::MultiChoice { options, .. } => {
                let Some(option) = options.get(digit - 1) else {
                    return false;
                };
                option.value.clone()
            }
            FieldInput::Boolean { .. } => match digit {
                1 => "true".to_string(),
                2 => "false".to_string(),
                _ => return false,
            },
            FieldInput::Text { .. } | FieldInput::Number { .. } => return false,
        };
        self.pick_with_window(field_index, &value, window, cx);
        true
    }

    fn respond(&mut self, response: ElicitationResponse, cx: &mut Context<Self>) {
        let request_id = self.elicitation.request_id.clone();
        self.thread
            .update(cx, |thread, cx| {
                thread.answer_elicitation(&request_id, response, cx)
            })
            .log_err();
    }

    fn accept_one(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        let mut content = Map::new();
        content.insert(key.to_string(), value);
        self.respond(ElicitationResponse::Accept(content), cx);
    }

    pub(super) fn submit(&mut self, cx: &mut Context<Self>) {
        if self.is_attaching(cx) {
            return;
        }
        if self.submit_disabled(cx) {
            return;
        }
        let mut values = self.values.clone();
        for (value, editor) in values.iter_mut().zip(&self.text_editors) {
            if let Some(editor) = editor {
                *value = FieldValue::Text(editor.read(cx).text(cx));
            }
        }
        let others = self
            .other_editors
            .iter()
            .map(|editor| {
                editor
                    .as_ref()
                    .map(|editor| editor.read(cx).text(cx))
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        self.send_answer(values, others, cx);
    }

    pub(super) fn submit_label(&self, cx: &App) -> SharedString {
        let unanswered = (0..self.elicitation.fields().len())
            .filter(|field_index| !self.is_field_answered(*field_index, cx))
            .count();
        if unanswered == 0 {
            "Submit".into()
        } else {
            format!("Submit, {unanswered} unanswered").into()
        }
    }

    #[cfg(test)]
    pub(super) fn pick(&mut self, field_index: usize, value: &str, cx: &mut Context<Self>) {
        self.pick_value(field_index, value, None, cx);
    }

    fn pick_with_window(
        &mut self,
        field_index: usize,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_value(field_index, value, Some(window), cx);
    }

    fn pick_value(
        &mut self,
        field_index: usize,
        value: &str,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.values.get_mut(field_index) else {
            return;
        };
        let mut clear_other = false;
        match slot {
            FieldValue::Choice(choice) => {
                let picked = (choice.as_deref() != Some(value)).then(|| value.to_string());
                clear_other = picked.is_some();
                *choice = picked;
            }
            FieldValue::MultiChoice(choices) => {
                if let Some(position) = choices.iter().position(|choice| choice == value) {
                    choices.remove(position);
                } else {
                    choices.push(value.to_string());
                }
            }
            FieldValue::Boolean(answer) => {
                let picked = value == "true";
                *answer = (*answer != Some(picked)).then_some(picked);
            }
            FieldValue::Text(_) => {}
        }
        self.drop_files_for_option(clear_other, field_index);
        if clear_other && let Some(window) = window {
            let field = self.other_fields.get(field_index).cloned().flatten();
            let editor = self.other_editors.get(field_index).cloned().flatten();
            if let Some(field) = field {
                field.update(cx, |field, cx| {
                    field.set_text("", window, cx);
                    cx.notify();
                });
            } else if let Some(editor) = editor {
                editor.update(cx, |editor, cx| editor.set_text("", window, cx));
            }
        }
        let completes = matches!(
            self.elicitation
                .fields()
                .get(field_index)
                .map(|field| &field.input),
            Some(FieldInput::Choice { .. } | FieldInput::Boolean { .. })
        ) && matches!(
            self.values.get(field_index),
            Some(FieldValue::Choice(Some(_)) | FieldValue::Boolean(Some(_)))
        );
        if completes && let Some(next) = self.next_unanswered_field(field_index, cx) {
            self.current_field = next;
        }
        self.clear_error(cx);
        cx.notify();
    }

    fn asker(&self, cx: &App) -> &'static str {
        let Some(thread) = self.thread.upgrade() else {
            return "The agent";
        };
        let thread = thread.read(cx);
        let from_subagent = self.elicitation.session_id.as_ref().is_some_and(|session| {
            thread
                .session_id()
                .is_some_and(|own| own != session.as_ref())
        });
        if from_subagent {
            "A subagent asks"
        } else {
            thread.harness.name()
        }
    }

    fn render_message(
        &self,
        message: &Entity<Markdown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        message.update(cx, |message, cx| message.parse_before_first_draw(cx));
        let mut style = markdown_style(AgentText::Message, window, cx);
        style.base_text_style.color = design::question_title_color(cx).color(cx);
        let thread = self.thread.clone();
        let message =
            MarkdownElement::new(message.clone(), style).on_url_click(move |url, window, cx| {
                if let Some(thread) = thread.upgrade() {
                    let directory = thread.read(cx).directory.clone();
                    links::open(&url, &directory, window, cx);
                }
            });
        scrolls_inside(
            v_flex().id("elicitation-message").w_full().min_w_0(),
            &self.scroll,
        )
        .child(
            div()
                .debug_selector(|| "elicitation-message".into())
                .flex_none()
                .w_full()
                .min_w_0()
                .child(message),
        )
        .into_any_element()
    }

    fn render_options(
        &self,
        field_index: usize,
        options: &[ChoiceOption],
        mark: OptionMark,
        cx: &mut Context<Self>,
    ) -> Div {
        let selected = |value: &str| match self.values.get(field_index) {
            Some(FieldValue::Choice(choice)) => choice.as_deref() == Some(value),
            Some(FieldValue::MultiChoice(choices)) => choices.iter().any(|choice| choice == value),
            _ => false,
        };
        let preview = options
            .iter()
            .find(|option| selected(&option.value))
            .and_then(|option| option.preview.clone());
        let rows = options.iter().enumerate().map(|(option_index, option)| {
            let value = option.value.clone();
            let number = (field_index == self.current_field && option_index < 9).then(|| {
                (
                    format!("elicitation-number-{field_index}-{}", option_index + 1),
                    (option_index + 1).to_string(),
                )
            });
            option_row(
                format!("elicitation-option-{field_index}-{option_index}"),
                number,
                mark,
                selected(&option.value),
                option.title.clone(),
                option.description.clone(),
                self.option_focus(field_index, option_index),
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pick_with_window(field_index, &value, window, cx)
            }))
        });
        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .child(v_flex().min_w_0().mx(px(-8.)).gap(px(2.)).children(rows))
            .when_some(preview, |this, preview| {
                this.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(GLASS_RADIUS_MEDIUM)
                        .bg(ui::flat_card_fill(cx))
                        .agent_text(AgentText::Code, cx)
                        .child(preview),
                )
            })
    }

    fn render_yes_no(&self, field_index: usize, cx: &mut Context<Self>) -> Div {
        let answer = match self.values.get(field_index) {
            Some(FieldValue::Boolean(answer)) => *answer,
            _ => None,
        };
        v_flex().min_w_0().mx(px(-8.)).gap(px(2.)).children(
            [(true, "true", "Yes"), (false, "false", "No")]
                .into_iter()
                .enumerate()
                .map(|(index, (picked, value, title))| {
                    let number = (field_index == self.current_field && index < 9).then(|| {
                        (
                            format!("elicitation-number-{field_index}-{}", index + 1),
                            (index + 1).to_string(),
                        )
                    });
                    option_row(
                        format!("elicitation-bool-{}", field_index * 2 + index),
                        number,
                        OptionMark::Radio,
                        answer == Some(picked),
                        title.into(),
                        None,
                        self.option_focus(field_index, index),
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_with_window(field_index, value, window, cx)
                    }))
                }),
        )
    }

    fn render_field_title(
        &self,
        field_index: usize,
        field: &ElicitationField,
        cx: &App,
    ) -> Option<Div> {
        self.elicitation.needs_title(field).then(|| {
            h_flex()
                .debug_selector(move || format!("elicitation-field-title-{field_index}"))
                .w_full()
                .min_w_0()
                .h(px(24.))
                .gap(px(4.))
                .child(
                    div()
                        .min_w_0()
                        .child(Label::new(field.title.clone()).weight(FontWeight::SEMIBOLD)),
                )
                .when(field.required, |this| {
                    this.child(Label::new("*").color(Color::Custom(ui::danger_color(cx))))
                })
        })
    }

    fn render_field(&self, field_index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.elicitation.fields().get(field_index)?;
        let is_text_field = matches!(
            field.input,
            FieldInput::Text { .. } | FieldInput::Number { .. }
        );
        let has_title = self.elicitation.needs_title(field);
        let input = match &field.input {
            FieldInput::Choice { options, .. } => self
                .render_options(field_index, options, OptionMark::Radio, cx)
                .into_any_element(),
            FieldInput::MultiChoice { options, .. } => self
                .render_options(field_index, options, OptionMark::Checkbox, cx)
                .into_any_element(),
            FieldInput::Boolean { .. } => self.render_yes_no(field_index, cx).into_any_element(),
            FieldInput::Text { .. } | FieldInput::Number { .. } => {
                let input_field = self.text_fields.get(field_index).cloned().flatten()?;
                let editor = self.text_editors.get(field_index).cloned().flatten()?;
                let text = div()
                    .w_full()
                    .min_w_0()
                    .debug_selector(move || format!("elicitation-text-{field_index}"))
                    .child(input_field);
                self.with_attachments(field_index, editor, text, cx)
            }
        };
        let other = self
            .other_editors
            .get(field_index)
            .cloned()
            .flatten()
            .and_then(|editor| {
                let input_field = self.other_fields.get(field_index).cloned().flatten()?;
                let text = div()
                    .w_full()
                    .min_w_0()
                    .debug_selector(move || format!("elicitation-other-{field_index}"))
                    .child(input_field);
                Some(
                    div()
                        .w_full()
                        .min_w_0()
                        .pl(px(24.))
                        .child(self.with_attachments(field_index, editor, text, cx)),
                )
            });
        Some(
            v_flex()
                .w_full()
                .min_w_0()
                .children(self.render_field_title(field_index, field, cx))
                .when_some(
                    field
                        .description
                        .clone()
                        .filter(|_| !matches!(field.input, FieldInput::Text { .. })),
                    |this, description| {
                        this.child(
                            div().when(has_title, |this| this.pt(px(4.))).child(
                                Label::new(description)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                    },
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .when(is_text_field && has_title, |this| this.pt(px(4.)))
                        .child(input),
                )
                .when_some(other, |this, other| this.child(other.pt(px(6.))))
                .into_any_element(),
        )
    }

    fn render_approval_buttons(
        &self,
        approval: &Approval,
        key: &str,
        options: &[ChoiceOption],
        cx: &mut Context<Self>,
    ) -> Div {
        let once = self
            .elicitation
            .approval_option(PermissionOptionKind::AllowOnce)
            .map(|(_, option)| option.value.clone());
        let always = self
            .elicitation
            .approval_option(PermissionOptionKind::AllowAlways)
            .map(|(_, option)| option.value.clone());
        let reject = self
            .elicitation
            .approval_option(PermissionOptionKind::RejectOnce)
            .map(|(_, option)| option.value.clone());
        let mut accepting = Vec::new();
        let mut refusing = Vec::new();
        for (index, option) in options.iter().enumerate() {
            let is_primary = option.value == approval.approving;
            let is_refusing = option.value == DENY_OPTION;
            let action: Option<&dyn Action> = if once.as_ref() == Some(&option.value) {
                Some(&AllowOnce)
            } else if always.as_ref() == Some(&option.value) {
                Some(&AllowAlways)
            } else if reject.as_ref() == Some(&option.value) {
                Some(&RejectOnce)
            } else {
                None
            };
            let key = key.to_string();
            let value = option.value.clone();
            let weight = if is_primary {
                AnswerWeight::Primary
            } else if is_refusing {
                AnswerWeight::Refusing
            } else {
                AnswerWeight::Other
            };
            let button = answer_button(
                format!("elicitation-pick-{index}").into(),
                option.title.clone(),
                weight,
                action,
                option.description.clone(),
                cx.listener(move |this, _, _, cx| {
                    this.accept_one(&key, Value::String(value.clone()), cx)
                }),
                cx,
            );
            let button = named(format!("elicitation-pick-{index}"), button).max_w_full();
            if is_refusing {
                refusing.push(button);
            } else if is_primary {
                accepting.insert(0, button);
            } else {
                accepting.push(button);
            }
        }
        answer_row().children(accepting).children(refusing)
    }

    fn render_url(&self, url: &SharedString, cx: &App) -> AnyElement {
        let host = url::Url::parse(url)
            .ok()
            .and_then(|url| url.host_str().map(ToOwned::to_owned));
        v_flex()
            .w_full()
            .min_w_0()
            .debug_selector(|| "elicitation-url".into())
            .when_some(host, |this, host| {
                this.child(
                    Label::new(host)
                        .size(LabelSize::Default)
                        .color(Color::Custom(ui::strong_text(cx))),
                )
            })
            .child(
                Label::new(url.clone())
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            )
            .into_any_element()
    }

    fn render_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        if let ElicitationKind::Url { url, .. } = &self.elicitation.kind {
            let url = url.clone();
            let thread = self.thread.clone();
            let open_url = url.clone();
            let notice_url = url.clone();
            return request_actions()
                .child(named(
                    "elicitation-open",
                    Button::new("elicitation-open", "Open")
                        .style(ButtonStyle::Primary)
                        .size(ButtonSize::Medium)
                        .start_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::Medium))
                        .tooltip(Tooltip::text(url))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.open_url(&open_url);
                            this.respond(ElicitationResponse::Opened, cx);
                            if let Some(thread) = thread.upgrade() {
                                let notice = format!(
                                    "Opened {notice_url}. Copy the address from this message to open it again."
                                );
                                thread.update(cx, |thread, cx| {
                                    thread.push_notice(notice, false);
                                    cx.notify();
                                });
                            }
                        })),
                ))
                .into_any_element();
        }
        if let Some((field, options)) = self.elicitation.single_pick() {
            return match &self.subject {
                ElicitationSubject::Approval(approval) => self
                    .render_approval_buttons(approval, &field.key, options, cx)
                    .into_any_element(),
                // Each option answers at once, as omp's plan approval does in
                // its terminal.
                ElicitationSubject::Question(_) => v_flex()
                    .w_full()
                    .min_w_0()
                    .children(self.render_field_title(0, field, cx))
                    .child(v_flex().min_w_0().mx(px(-8.)).gap(px(2.)).children(
                        options.iter().enumerate().map(|(index, option)| {
                            let key = field.key.clone();
                            let value = option.value.clone();
                            let number = (index < 9).then(|| {
                                (
                                    format!("elicitation-number-0-{}", index + 1),
                                    (index + 1).to_string(),
                                )
                            });
                            option_row(
                                format!("elicitation-pick-{index}"),
                                number,
                                OptionMark::Radio,
                                false,
                                option.title.clone(),
                                option.description.clone(),
                                self.option_focus(0, index),
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.accept_one(&key, Value::String(value.clone()), cx)
                                },
                            ))
                        }),
                    ))
                    .into_any_element(),
            };
        }
        if let Some(field) = self.elicitation.single_confirmation() {
            return request_actions()
                .children(
                    [(true, "Yes"), (false, "No")]
                        .into_iter()
                        .map(|(answer, title)| {
                            let key = field.key.clone();
                            named(
                                format!("elicitation-confirm-{answer}"),
                                Button::new(("elicitation-confirm", answer as usize), title)
                                    .style(if answer {
                                        ButtonStyle::Primary
                                    } else {
                                        ButtonStyle::Secondary
                                    })
                                    .size(ButtonSize::Medium)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.accept_one(&key, Value::Bool(answer), cx)
                                    })),
                            )
                        }),
                )
                .into_any_element();
        }
        let fields = (0..self.elicitation.fields().len())
            .filter_map(|index| self.render_field(index, cx))
            .collect::<Vec<_>>();
        let card_error = if self.error_field.is_none() {
            self.error.clone()
        } else {
            None
        };
        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .child(v_flex().w_full().min_w_0().gap(px(24.)).children(fields))
            .when_some(card_error, |this, error| {
                this.child(
                    div()
                        .min_w_0()
                        .debug_selector(|| "elicitation-error".into())
                        .child(
                            Label::new(error)
                                .size(LabelSize::Small)
                                .color(Color::Custom(ui::danger_color(cx))),
                        ),
                )
            })
            .child(
                request_actions().child(named(
                    "elicitation-submit",
                    Button::new("elicitation-submit", self.submit_label(cx))
                        .style(ButtonStyle::Primary)
                        .size(ButtonSize::Medium)
                        .disabled(self.submit_disabled(cx))
                        .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                )),
            )
            .into_any_element()
    }
}

impl Focusable for ElicitationCard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ElicitationCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let decline = named(
            "elicitation-decline",
            CloseButton::new("elicitation-decline", CloseButtonSize::Header)
                .aria_label("Dismiss")
                .tooltip(Tooltip::text(
                    "Answer nothing; the agent goes on without it",
                ))
                .on_click(
                    cx.listener(|this, _, _, cx| this.respond(ElicitationResponse::Decline, cx)),
                ),
        )
        .into_any_element();
        let (header, details) = match &self.subject {
            ElicitationSubject::Approval(approval) => {
                let asker = match self.asker(cx) {
                    "A subagent asks" => "A subagent",
                    asker => asker,
                };
                let kind = approval_kind(&approval.tool);
                let title = match kind {
                    Some(kind) => wants_to(asker, Some(kind)),
                    None => approval.title.clone(),
                };
                let header = question_header(title, Some(decline), cx)
                    .debug_selector(|| "elicitation-title".into());
                let details = approval
                    .details
                    .as_ref()
                    .map(|details| self.render_details(details, cx));
                (header, details)
            }
            ElicitationSubject::Question(message) => {
                let purpose: SharedString = match &self.elicitation.kind {
                    ElicitationKind::Url { .. } => "Open a page".into(),
                    ElicitationKind::Form(fields) if fields.len() > 1 => {
                        format!("{} questions", fields.len()).into()
                    }
                    ElicitationKind::Form(_) => "Question".into(),
                };
                let header = request_header(
                    IconName::Chat,
                    Color::Custom(ui::link_color(cx)),
                    self.render_message(message, window, cx),
                    format!("{} · {purpose}", self.asker(cx)).into(),
                    Some(decline),
                    cx,
                );
                (header, None)
            }
        };
        let address = match &self.elicitation.kind {
            ElicitationKind::Url { url, .. } => Some(self.render_url(url, cx)),
            ElicitationKind::Form(_) => None,
        };
        let actions = self.render_actions(cx);
        let card = match &self.subject {
            ElicitationSubject::Approval(_) => design::approval_card(cx),
            ElicitationSubject::Question(_) => design::question_card(cx),
        };

        self.accept_drops_on_card(card, cx)
            .w_full()
            .debug_selector(|| "elicitation-card".into())
            .key_context("Elicitation")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|this, _: &menu::SelectNext, window, cx| {
                this.move_focus(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, window, cx| {
                this.move_focus(false, window, cx)
            }))
            .child(header)
            .children(details)
            .children(address)
            .child(actions)
    }
}
