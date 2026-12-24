//! The card a form from the agent is answered in: omp's `ask` and plan
//! approval, Claude Code's AskUserQuestion, and MCP servers' questions and
//! sign-in pages.

use editor::Editor;
use gpui::{Entity, FocusHandle, Focusable, WeakEntity};
use markdown::{Markdown, MarkdownElement};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::{links, named};
use crate::{
    composer_card,
    text_style::{AgentText, StyledAgentText as _, markdown_style, text_field},
    thread::{
        AgentThread,
        elicitation::{
            ChoiceOption, Elicitation, ElicitationKind, ElicitationResponse, FieldInput, FieldValue,
        },
    },
};

pub struct ElicitationCard {
    thread: WeakEntity<AgentThread>,
    elicitation: Elicitation,
    message: Entity<Markdown>,
    pub(super) values: Vec<FieldValue>,
    /// The editor of each text or number field.
    pub(super) text_editors: Vec<Option<Entity<Editor>>>,
    /// The editor for the typed answer of each choice that takes one.
    other_editors: Vec<Option<Entity<Editor>>>,
    pub(super) error: Option<SharedString>,
    focus_handle: FocusHandle,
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
        let message = if elicitation.message.is_empty() {
            SharedString::from("The agent asks")
        } else {
            elicitation.message.clone()
        };
        let message = cx.new(|cx| Markdown::new(message, None, None, cx));
        Self {
            thread,
            elicitation,
            message,
            values,
            text_editors,
            other_editors,
            error: None,
            focus_handle: cx.focus_handle(),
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

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_submit() {
            self.submit(cx);
        } else {
            cx.propagate();
        }
    }

    fn respond(&mut self, response: ElicitationResponse, cx: &mut Context<Self>) {
        let request_id = self.elicitation.request_id.clone();
        self.thread
            .update(cx, |thread, cx| {
                thread.answer_elicitation(&request_id, response, cx)
            })
            .log_err();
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

    pub(super) fn pick(&mut self, field_index: usize, value: &str, cx: &mut Context<Self>) {
        let Some(slot) = self.values.get_mut(field_index) else {
            return;
        };
        match slot {
            FieldValue::Choice(choice) => {
                *choice = (choice.as_deref() != Some(value)).then(|| value.to_string());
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
        self.error = None;
        cx.notify();
    }

    fn render_options(
        &self,
        field_index: usize,
        options: &[ChoiceOption],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = |value: &str| match self.values.get(field_index) {
            Some(FieldValue::Choice(choice)) => choice.as_deref() == Some(value),
            Some(FieldValue::MultiChoice(choices)) => choices.iter().any(|choice| choice == value),
            _ => false,
        };
        let preview = options
            .iter()
            .find(|option| selected(&option.value))
            .and_then(|option| option.preview.clone());
        let buttons = options.iter().enumerate().map(|(option_index, option)| {
            let value = option.value.clone();
            let is_selected = selected(&option.value);
            named(
                format!("elicitation-option-{field_index}-{option_index}"),
                Button::new(
                    SharedString::from(format!("elicitation-option-{field_index}-{option_index}")),
                    option.title.clone(),
                )
                .style(if is_selected {
                    ButtonStyle::Filled
                } else {
                    ButtonStyle::Outlined
                })
                .toggle_state(is_selected)
                .when_some(option.description.clone(), |button, description| {
                    button.tooltip(Tooltip::text(description))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.pick(field_index, &value, cx))),
            )
        });
        v_flex()
            .gap_1()
            .child(h_flex().gap_1().flex_wrap().children(buttons))
            .when_some(preview, |this, preview| {
                this.child(
                    div()
                        .p_2()
                        .rounded_md()
                        .bg(cx.theme().colors().editor_background.opacity(0.7))
                        .agent_text(AgentText::Code, cx)
                        .child(preview),
                )
            })
    }

    fn render_field(&self, field_index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.elicitation.fields().get(field_index)?;
        let input = match &field.input {
            FieldInput::Choice { options, .. } | FieldInput::MultiChoice { options, .. } => self
                .render_options(field_index, options, cx)
                .into_any_element(),
            FieldInput::Boolean { .. } => {
                let yes_no = [
                    ChoiceOption {
                        value: "true".into(),
                        title: "Yes".into(),
                        description: None,
                        preview: None,
                    },
                    ChoiceOption {
                        value: "false".into(),
                        title: "No".into(),
                        description: None,
                        preview: None,
                    },
                ];
                let answer = match self.values.get(field_index) {
                    Some(FieldValue::Boolean(answer)) => *answer,
                    _ => None,
                };
                h_flex()
                    .gap_1()
                    .children(yes_no.into_iter().enumerate().map(|(index, option)| {
                        let picked = option.value == "true";
                        let value = option.value.clone();
                        named(
                            format!("elicitation-bool-{}", field_index * 2 + index),
                            Button::new(
                                ("elicitation-bool", field_index * 2 + index),
                                option.title,
                            )
                            .style(if answer == Some(picked) {
                                ButtonStyle::Filled
                            } else {
                                ButtonStyle::Outlined
                            })
                            .toggle_state(answer == Some(picked))
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.pick(field_index, &value, cx)
                                }),
                            ),
                        )
                    }))
                    .into_any_element()
            }
            FieldInput::Text { .. } | FieldInput::Number { .. } => {
                let editor = self.text_editors.get(field_index).cloned().flatten()?;
                text_box(editor, cx).into_any_element()
            }
        };
        let other = self
            .other_editors
            .get(field_index)
            .cloned()
            .flatten()
            .map(|editor| text_box(editor, cx));
        let shows_title =
            self.elicitation.fields().len() > 1 || self.elicitation.message.is_empty();
        Some(
            v_flex()
                .gap_1()
                .when(shows_title, |this| {
                    this.child(
                        h_flex()
                            .gap_1()
                            .child(Label::new(field.title.clone()).size(LabelSize::Small))
                            .when(field.required, |this| {
                                this.child(
                                    Label::new("*").size(LabelSize::Small).color(Color::Error),
                                )
                            }),
                    )
                })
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
}

impl Focusable for ElicitationCard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn text_box(editor: Entity<Editor>, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    div()
        .w_full()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(colors.border_variant)
        .bg(colors.editor_background.opacity(0.7))
        .child(text_field(&editor, AgentText::Secondary, cx))
}

impl Render for ElicitationCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let thread = self.thread.clone();
        let message = MarkdownElement::new(
            self.message.clone(),
            markdown_style(AgentText::Body, window, cx),
        )
        .on_url_click(move |url, window, cx| {
            if let Some(thread) = thread.upgrade() {
                let directory = thread.read(cx).directory.clone();
                links::open(&url, &directory, window, cx);
            }
        });
        let from_subagent = self
            .elicitation
            .session_id
            .as_ref()
            .zip(self.thread.upgrade())
            .is_some_and(|(session, thread)| {
                thread
                    .read(cx)
                    .session_id()
                    .is_some_and(|own| own != session.as_ref())
            });
        let decline = named(
            "elicitation-decline",
            Button::new("elicitation-decline", "Dismiss")
                .style(ButtonStyle::Subtle)
                .tooltip(Tooltip::text(
                    "Answer nothing; the agent goes on without it",
                ))
                .on_click(
                    cx.listener(|this, _, _, cx| this.respond(ElicitationResponse::Decline, cx)),
                ),
        );

        let actions = if let ElicitationKind::Url { url, .. } = &self.elicitation.kind {
            let url = url.clone();
            h_flex()
                .gap_1()
                .child(named(
                    "elicitation-open",
                    Button::new("elicitation-open", "Open")
                        .style(ButtonStyle::Filled)
                        .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                        .tooltip(Tooltip::text(url.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.open_url(&url);
                            this.respond(ElicitationResponse::Opened, cx);
                        })),
                ))
                .child(decline)
                .into_any_element()
        } else if let Some((field, options)) = self.elicitation.single_pick() {
            // Each option answers at once, as omp's plan approval does in
            // its terminal.
            let key = field.key.clone();
            h_flex()
                .gap_1()
                .flex_wrap()
                .children(options.iter().enumerate().map(|(index, option)| {
                    let key = key.clone();
                    let value = option.value.clone();
                    let button = Button::new(("elicitation-pick", index), option.title.clone())
                        .style(if index == 0 {
                            ButtonStyle::Filled
                        } else {
                            ButtonStyle::Outlined
                        })
                        .when_some(option.description.clone(), |button, description| {
                            button.tooltip(Tooltip::text(description))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut content = serde_json::Map::new();
                            content.insert(key.clone(), serde_json::Value::String(value.clone()));
                            this.respond(ElicitationResponse::Accept(content), cx);
                        }));
                    named(format!("elicitation-pick-{index}"), button)
                }))
                .child(decline)
                .into_any_element()
        } else if let Some(field) = self.elicitation.single_confirmation() {
            let key = field.key.clone();
            h_flex()
                .gap_1()
                .children(
                    [(true, "Yes"), (false, "No")]
                        .into_iter()
                        .map(|(answer, title)| {
                            let key = key.clone();
                            named(
                                format!("elicitation-confirm-{answer}"),
                                Button::new(("elicitation-confirm", answer as usize), title)
                                    .style(if answer {
                                        ButtonStyle::Filled
                                    } else {
                                        ButtonStyle::Outlined
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut content = serde_json::Map::new();
                                        content
                                            .insert(key.clone(), serde_json::Value::Bool(answer));
                                        this.respond(ElicitationResponse::Accept(content), cx);
                                    })),
                            )
                        }),
                )
                .child(decline)
                .into_any_element()
        } else {
            let fields = (0..self.elicitation.fields().len())
                .filter_map(|index| self.render_field(index, cx))
                .collect::<Vec<_>>();
            v_flex()
                .gap_3()
                .children(fields)
                .child(
                    h_flex()
                        .gap_1()
                        .child(named(
                            "elicitation-submit",
                            Button::new("elicitation-submit", "Submit")
                                .style(ButtonStyle::Filled)
                                .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                        ))
                        .child(decline)
                        .when_some(self.error.clone(), |this, error| {
                            this.child(Label::new(error).size(LabelSize::Small).color(Color::Error))
                        }),
                )
                .into_any_element()
        };

        composer_card(cx)
            .key_context("Elicitation")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|this, _: &menu::SelectNext, window, cx| {
                this.move_focus(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, window, cx| {
                this.move_focus(false, window, cx)
            }))
            .gap_2()
            .p_3()
            .border_1()
            .border_color(cx.theme().status().info_border)
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        Icon::new(IconName::Chat)
                            .size(IconSize::Small)
                            .color(Color::Accent),
                    )
                    .child(
                        v_flex()
                            .id("elicitation-message")
                            .flex_1()
                            .min_w_0()
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .when(from_subagent, |this| {
                                this.child(
                                    Label::new("A subagent asks")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                            })
                            .child(
                                div()
                                    .debug_selector(|| "elicitation-message".into())
                                    .w_full()
                                    .min_w_0()
                                    .child(message),
                            ),
                    ),
            )
            .child(actions)
    }
}
