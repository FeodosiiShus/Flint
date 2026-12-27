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
    Action, Entity, FocusHandle, Focusable, FontWeight, MouseButton, Role, ScrollHandle, Stateful,
    Subscription, Toggled, WeakEntity,
};
use markdown::{Markdown, MarkdownElement};
use serde_json::{Map, Value};
use ui::{
    CloseButton, CloseButtonSize, GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, GLASS_RADIUS_XSMALL,
    TintColor, Tooltip, prelude::*,
};
use util::ResultExt as _;

use super::{
    links, named,
    permission_prompts::{
        AllowAlways, AllowOnce, AnswerWeight, RejectOnce, answer_button, answer_row,
        question_header, wants_to,
    },
};
use crate::{
    composer_card, design,
    text_style::{AgentText, StyledAgentText as _, markdown_style, text_field},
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
const COMMAND_ARGUMENT: &str = "command";
const ARGUMENTS_HEADING: &str = "Arguments:";
const ARGUMENTS_LINE: &str = "\nArguments:";

pub(super) enum ElicitationSubject {
    Question(Entity<Markdown>),
    Approval(Approval),
}

pub(super) struct Approval {
    pub(super) title: SharedString,
    tool: SharedString,
    pub(super) details: Option<ApprovalDetails>,
    approving: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum ApprovalDetails {
    Arguments {
        notes: SharedString,
        arguments: Vec<(SharedString, ArgumentValue)>,
    },
    Preformatted(SharedString),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum ArgumentValue {
    Text(SharedString),
    Command(SharedString),
}

#[derive(Clone, Copy)]
enum OptionMark {
    Radio,
    Checkbox,
}

impl Approval {
    fn new(asked: ToolApproval) -> Self {
        Self {
            title: format!("Allow {}?", asked.tool).into(),
            tool: asked.tool.clone(),
            details: approval_details(&asked.details),
            approving: asked
                .approval
                .values()
                .find_map(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        }
    }
}

fn approval_details(details: &str) -> Option<ApprovalDetails> {
    if details.is_empty() {
        return None;
    }
    let parts = match details.strip_prefix(ARGUMENTS_HEADING) {
        Some(arguments) => Some(("", arguments)),
        None => details.split_once(ARGUMENTS_LINE),
    };
    let parsed = parts.and_then(|(notes, arguments)| {
        serde_json::from_str::<Map<String, Value>>(arguments.trim())
            .ok()
            .map(|arguments| (notes, arguments))
    });
    Some(match parsed {
        Some((notes, arguments)) => ApprovalDetails::Arguments {
            notes: notes.trim().to_string().into(),
            arguments: arguments
                .into_iter()
                .map(|(name, value)| {
                    let value = argument_value(&name, value);
                    (name.into(), value)
                })
                .collect(),
        },
        None => ApprovalDetails::Preformatted(details.to_string().into()),
    })
}

fn argument_value(name: &str, value: Value) -> ArgumentValue {
    match value {
        Value::String(command) if name == COMMAND_ARGUMENT => {
            ArgumentValue::Command(command.into())
        }
        value => ArgumentValue::Text(argument_text(value).into()),
    }
}

fn argument_text(value: Value) -> String {
    match value {
        Value::String(text) if text.is_empty() => "(empty)".to_string(),
        Value::String(text) => text,
        Value::Array(items) if items.is_empty() => "(none)".to_string(),
        Value::Array(items) => items
            .into_iter()
            .map(|item| match item {
                Value::String(text) => text,
                item => format!("{item:#}"),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        value => format!("{value:#}"),
    }
}

/// The kind of an omp tool that asks for approval; `None` for one that only its name describes.
fn approval_kind(tool: &str) -> Option<ToolKind> {
    match tool {
        "bash" | "eval" => Some(ToolKind::Execute),
        "edit" | "write" | "ast_edit" => Some(ToolKind::Edit),
        "read" => Some(ToolKind::Read),
        "fetch" | "browser" | "web_search" => Some(ToolKind::Fetch),
        _ => None,
    }
}

pub(super) fn request_header(
    icon: IconName,
    tint: Color,
    title: impl IntoElement,
    asked_by: SharedString,
    trailing: Option<AnyElement>,
    cx: &App,
) -> Div {
    h_flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap_2p5()
        .child(
            h_flex()
                .flex_none()
                .size_7()
                .justify_center()
                .rounded(GLASS_RADIUS_MEDIUM)
                .bg(tint.color(cx).opacity(0.14))
                .child(Icon::new(icon).size(IconSize::Small).color(tint)),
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
                            .color(Color::Muted),
                    ),
            ),
        )
        .children(trailing)
}

fn scrolls_inside(element: Stateful<Div>, scroll: &ScrollHandle) -> Stateful<Div> {
    let handle = scroll.clone();
    element
        .max_h(MAX_INSET_HEIGHT)
        .overflow_y_scroll()
        .track_scroll(scroll)
        .on_scroll_wheel(move |_, _, cx| {
            if handle.max_offset().y > px(0.) {
                cx.stop_propagation();
            }
        })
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
        .p_2p5()
        .gap_2()
        .rounded(GLASS_RADIUS_MEDIUM)
        .bg(ui::flat_card_fill(cx))
        .agent_text(AgentText::Code, cx);
    scrolls_inside(inset, scroll)
}

pub(super) fn request_actions() -> Div {
    h_flex()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .justify_end()
        .gap_2()
}

fn option_mark(mark: OptionMark, selected: bool, cx: &App) -> Div {
    let colors = cx.theme().colors();
    let frame = h_flex()
        .flex_none()
        .mt_0p5()
        .size_3p5()
        .justify_center()
        .border_1()
        .border_color(if selected {
            colors.text_accent
        } else {
            colors.border
        });
    match mark {
        OptionMark::Radio => frame.rounded_full().when(selected, |frame| {
            frame.child(div().size_1p5().rounded_full().bg(colors.text_accent))
        }),
        OptionMark::Checkbox => frame.rounded(GLASS_RADIUS_XSMALL).when(selected, |frame| {
            frame.child(
                Icon::new(IconName::Check)
                    .size(IconSize::XSmall)
                    .color(Color::Accent),
            )
        }),
    }
}

fn option_row(
    selector: String,
    number: Option<(String, String)>,
    mark: OptionMark,
    selected: bool,
    title: SharedString,
    description: Option<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let accent = colors.text_accent;
    let hover_background = colors.ghost_element_hover;
    let description_selector = format!("{selector}-description");
    let role = match mark {
        OptionMark::Radio => Role::RadioButton,
        OptionMark::Checkbox => Role::CheckBox,
    };
    h_flex()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .role(role)
        .aria_label(title.clone())
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .w_full()
        .min_w_0()
        .items_start()
        .gap_2p5()
        .px_2p5()
        .py_2()
        .when_some(number, |row, (selector, number)| {
            row.child(
                div().flex_none().debug_selector(move || selector).child(
                    Label::new(number)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
            )
        })
        .rounded(GLASS_RADIUS_MEDIUM)
        .border_1()
        .border_color(if selected {
            accent
        } else {
            colors.border_variant
        })
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .when(selected, |row| row.bg(accent.opacity(0.08)))
        .when(!selected, |row| {
            row.hover(move |style| style.bg(hover_background).border_color(accent.opacity(0.5)))
        })
        .child(option_mark(mark, selected, cx))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(Label::new(title))
                .children(description.map(|description| {
                    div()
                        .w_full()
                        .min_w_0()
                        .debug_selector(move || description_selector)
                        .child(
                            Label::new(description)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                })),
        )
}

pub struct ElicitationCard {
    thread: WeakEntity<AgentThread>,
    elicitation: Elicitation,
    pub(super) subject: ElicitationSubject,
    pub(super) values: Vec<FieldValue>,
    /// The editor of each text or number field.
    pub(super) text_editors: Vec<Option<Entity<Editor>>>,
    /// The editor for the typed answer of each choice that takes one.
    other_editors: Vec<Option<Entity<Editor>>>,
    pub(super) error: Option<SharedString>,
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
        let mut other_editors = Vec::new();
        for (field, value) in elicitation.fields().iter().zip(&values) {
            let takes_text = matches!(
                field.input,
                FieldInput::Text { .. } | FieldInput::Number { .. }
            );
            text_editors.push(takes_text.then(|| {
                let placeholder = field
                    .description
                    .clone()
                    .unwrap_or_else(|| "Your answer…".into());
                let initial = match value {
                    FieldValue::Text(text) => text.clone(),
                    _ => String::new(),
                };
                cx.new(|cx| {
                    let mut editor = Editor::single_line(window, cx);
                    editor.set_placeholder_text(&placeholder, window, cx);
                    editor.set_text(initial, window, cx);
                    editor
                })
            }));
            other_editors.push(field.other_key.as_ref().map(|_| {
                cx.new(|cx| {
                    let mut editor = Editor::single_line(window, cx);
                    editor.set_placeholder_text("Other answer…", window, cx);
                    editor
                })
            }));
        }
        let subject = match elicitation.tool_approval() {
            Some(asked) => ElicitationSubject::Approval(Approval::new(asked)),
            None => {
                let question = elicitation.question();
                ElicitationSubject::Question(cx.new(|cx| Markdown::new(question, None, None, cx)))
            }
        };
        let mut subscriptions = Vec::new();
        for field_index in 0..text_editors.len() {
            if let Some(editor) = text_editors.get(field_index).cloned().flatten() {
                subscriptions.push(cx.subscribe(
                    &editor,
                    move |this: &mut Self, _, event: &EditorEvent, cx| {
                        if matches!(event, EditorEvent::BufferEdited) {
                            this.error = None;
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
                            this.error = None;
                            cx.notify();
                        }
                    },
                ));
            }
        }
        Self {
            thread,
            elicitation,
            subject,
            values,
            text_editors,
            other_editors,
            error: None,
            current_field: 0,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn request_id(&self) -> &serde_json::Value {
        &self.elicitation.request_id
    }

    /// The fields text can be typed in, from top to bottom.
    fn editors(&self) -> Vec<Entity<Editor>> {
        self.text_editors
            .iter()
            .zip(&self.other_editors)
            .flat_map(|(text, other)| text.iter().chain(other))
            .cloned()
            .collect()
    }

    /// Moves to the next or previous field text can be typed in, around the ends.
    fn move_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let editors = self.editors();
        let Some(last) = editors.len().checked_sub(1) else {
            return;
        };
        let focused = editors
            .iter()
            .position(|editor| editor.focus_handle(cx).is_focused(window));
        let next = match (focused, forward) {
            (Some(index), true) if index < last => index + 1,
            (Some(_) | None, true) => 0,
            (Some(index), false) if index > 0 => index - 1,
            (Some(_) | None, false) => last,
        };
        if let Some(editor) = editors.get(next) {
            window.focus(&editor.focus_handle(cx), cx);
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
        let editor = self
            .text_editors
            .get(field_index)
            .and_then(Option::as_ref)
            .or_else(|| self.other_editors.get(field_index).and_then(Option::as_ref));
        let handle = editor.map_or_else(
            || self.focus_handle.clone(),
            |editor| editor.focus_handle(cx),
        );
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
        if self.has_submit() {
            self.advance_or_submit(window, cx);
        } else {
            cx.propagate();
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
        match self.elicitation.content(&values, &others) {
            Ok(content) => self.respond(ElicitationResponse::Accept(content), cx),
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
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
        if clear_other
            && let Some(window) = window
            && let Some(editor) = self.other_editors.get(field_index).cloned().flatten()
        {
            editor.update(cx, |editor, cx| editor.set_text("", window, cx));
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
        self.error = None;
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
        let mut style = markdown_style(AgentText::Body, window, cx);
        if !self.elicitation.question().contains('\n') {
            style.base_text_style.font_weight = FontWeight::MEDIUM;
        }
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

    fn render_details(&self, details: &ApprovalDetails, cx: &App) -> AnyElement {
        let inset = request_inset("approval-details", &self.scroll, cx)
            .debug_selector(|| "approval-details".into());
        let preformatted = |text: &SharedString| {
            div()
                .flex_none()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .child(text.clone())
        };
        match details {
            ApprovalDetails::Preformatted(text) => {
                inset.child(preformatted(text)).into_any_element()
            }
            ApprovalDetails::Arguments { notes, arguments } => inset
                .when(!notes.is_empty(), |inset| {
                    inset.child(preformatted(notes).text_color(cx.theme().colors().text_muted))
                })
                .children(
                    arguments
                        .iter()
                        .map(|(name, value)| self.render_argument(name, value, cx)),
                )
                .into_any_element(),
        }
    }

    fn render_argument(&self, name: &SharedString, value: &ArgumentValue, cx: &App) -> Div {
        let colors = cx.theme().colors();
        let selector = format!("approval-argument-{name}");
        let value = match value {
            ArgumentValue::Text(text) => div()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .child(text.clone()),
            ArgumentValue::Command(command) => h_flex()
                .debug_selector(|| "approval-command".into())
                .w_full()
                .min_w_0()
                .items_start()
                .gap_1()
                .p_2()
                .rounded(GLASS_RADIUS_SMALL)
                .bg(ui::flat_card_fill(cx))
                .child(div().flex_none().text_color(colors.text_accent).child("$"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .child(command.clone()),
                ),
        };
        v_flex()
            .debug_selector(move || selector)
            .flex_none()
            .w_full()
            .min_w_0()
            .child(div().text_color(colors.text_muted).child(name.clone()))
            .child(value)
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
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pick_with_window(field_index, &value, window, cx)
            }))
        });
        v_flex()
            .w_full()
            .min_w_0()
            .gap_1p5()
            .children(rows)
            .when_some(preview, |this, preview| {
                this.child(
                    div()
                        .p_2()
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
        v_flex().w_full().min_w_0().gap_1p5().children(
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
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_with_window(field_index, value, window, cx)
                    }))
                }),
        )
    }

    fn render_field_title(&self, field_index: usize, field: &ElicitationField) -> Option<Div> {
        self.elicitation.needs_title(field).then(|| {
            h_flex()
                .debug_selector(move || format!("elicitation-field-title-{field_index}"))
                .w_full()
                .min_w_0()
                .items_start()
                .gap_1()
                .child(
                    div()
                        .min_w_0()
                        .child(Label::new(field.title.clone()).weight(FontWeight::MEDIUM)),
                )
                .when(field.required, |this| {
                    this.child(Label::new("*").color(Color::Error))
                })
        })
    }

    fn render_field(&self, field_index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.elicitation.fields().get(field_index)?;
        let input = match &field.input {
            FieldInput::Choice { options, .. } => self
                .render_options(field_index, options, OptionMark::Radio, cx)
                .into_any_element(),
            FieldInput::MultiChoice { options, .. } => self
                .render_options(field_index, options, OptionMark::Checkbox, cx)
                .into_any_element(),
            FieldInput::Boolean { .. } => self.render_yes_no(field_index, cx).into_any_element(),
            FieldInput::Text { .. } | FieldInput::Number { .. } => {
                let editor = self.text_editors.get(field_index).cloned().flatten()?;
                div()
                    .w_full()
                    .min_w_0()
                    .debug_selector(move || format!("elicitation-text-{field_index}"))
                    .child(text_box(editor, cx))
                    .into_any_element()
            }
        };
        let other = self
            .other_editors
            .get(field_index)
            .cloned()
            .flatten()
            .map(|editor| {
                div()
                    .w_full()
                    .min_w_0()
                    .debug_selector(move || format!("elicitation-other-{field_index}"))
                    .child(text_box(editor, cx))
            });
        Some(
            v_flex()
                .w_full()
                .min_w_0()
                .gap_1p5()
                .when(field_index > 0, |this| {
                    this.pt_3()
                        .border_t_1()
                        .border_color(cx.theme().colors().border_variant)
                })
                .children(self.render_field_title(field_index, field))
                .when_some(
                    field
                        .description
                        .clone()
                        .filter(|_| !matches!(field.input, FieldInput::Text { .. })),
                    |this, description| {
                        this.child(
                            Label::new(description)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                    },
                )
                .child(input)
                .children(other)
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
                let is_first_refusal = refusing.is_empty();
                refusing.push(button.when(is_first_refusal, |button| button.ml_1()));
            } else if is_primary {
                accepting.insert(0, button);
            } else {
                accepting.push(button);
            }
        }
        answer_row().children(accepting).children(refusing)
    }

    fn render_url(&self, url: &SharedString) -> AnyElement {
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
                        .size(LabelSize::Small)
                        .color(Color::Default),
                )
            })
            .child(
                Label::new(url.clone())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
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
                        .style(ButtonStyle::Tinted(TintColor::Accent))
                        .size(ButtonSize::Medium)
                        .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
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
                    .gap_1p5()
                    .children(self.render_field_title(0, field))
                    .children(options.iter().enumerate().map(|(index, option)| {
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
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.accept_one(&key, Value::String(value.clone()), cx)
                        }))
                    }))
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
                                        ButtonStyle::Tinted(TintColor::Accent)
                                    } else {
                                        ButtonStyle::Outlined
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
        v_flex()
            .w_full()
            .min_w_0()
            .gap_3()
            .children(fields)
            .child(
                request_actions()
                    .when_some(self.error.clone(), |this, error| {
                        this.child(
                            div()
                                .min_w_0()
                                .debug_selector(|| "elicitation-error".into())
                                .child(
                                    Label::new(error).size(LabelSize::Small).color(Color::Error),
                                ),
                        )
                    })
                    .child(named(
                        "elicitation-submit",
                        Button::new("elicitation-submit", self.submit_label(cx))
                            .style(ButtonStyle::Tinted(TintColor::Accent))
                            .size(ButtonSize::Medium)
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

fn text_box(editor: Entity<Editor>, cx: &App) -> impl IntoElement {
    ui::field(cx)
        .w_full()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(text_field(&editor, AgentText::Body, cx)),
        )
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
                let header = question_header(title, Some(decline))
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
                    Color::Accent,
                    self.render_message(message, window, cx),
                    format!("{} · {purpose}", self.asker(cx)).into(),
                    Some(decline),
                    cx,
                );
                (header, None)
            }
        };
        let is_approval = matches!(self.subject, ElicitationSubject::Approval(_));
        let address = match &self.elicitation.kind {
            ElicitationKind::Url { url, .. } => Some(self.render_url(url)),
            ElicitationKind::Form(_) => None,
        };
        let actions = self.render_actions(cx);

        composer_card(cx)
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
            .when(is_approval, |card| {
                card.border_color(design::question_border())
            })
            .gap_3()
            .p_3()
            .child(header)
            .children(details)
            .children(address)
            .child(actions)
    }
}
