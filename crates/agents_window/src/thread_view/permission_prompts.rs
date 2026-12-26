//! What the agent asks permission for. The answers stand under the tool call they are about, and
//! in a card above the composer while the transcript shows them nowhere.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

use agent_client_protocol_schema::v1::{PermissionOptionKind, ToolKind};
use gpui::{
    Action, AnyElement, App, Bounds, ClickEvent, Context, Entity, FontWeight, Pixels, ScrollHandle,
    actions, canvas,
};
use theme::ActiveTheme as _;
use ui::{
    ButtonCommon as _, ButtonLike, GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, KeyBinding, Tooltip,
    prelude::*,
};

use super::named;
use crate::{
    text_style::{AgentText, StyledAgentText as _},
    thread::{AgentThread, PendingPermission, kiro::ConsentScope},
};

actions!(
    agents_window,
    [
        /// Allows what the agent asks permission for, this time.
        AllowOnce,
        /// Allows what the agent asks permission for, now and later.
        AllowAlways,
        /// Refuses what the agent asks permission for, this time.
        RejectOnce,
    ]
);

pub(crate) struct PermissionPrompts {
    thread: Entity<AgentThread>,
    /// How far an "always" answer to a Kiro permission reaches.
    consent_scope: ConsentScope,
    /// Where the transcript last drew the answers to each request.
    placed: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    /// The requests whose answers were nowhere to be seen in the transcript.
    out_of_sight: HashSet<String>,
    details_scrolls: RefCell<HashMap<String, ScrollHandle>>,
}

fn request_key(permission: &PendingPermission) -> String {
    permission.request_id.to_string()
}

/// Whether the transcript has a card for the tool call `permission` is asked for. A subagent's
/// calls are inside its own card, so what those ask always shows above the composer.
pub(super) fn is_in_transcript(thread: &AgentThread, permission: &PendingPermission) -> bool {
    permission.child_session.is_none() && thread.tool(&permission.tool_call_id).is_some()
}

impl PermissionPrompts {
    pub(super) fn new(thread: Entity<AgentThread>) -> Self {
        Self {
            thread,
            consent_scope: ConsentScope::Session,
            placed: Rc::default(),
            out_of_sight: HashSet::default(),
            details_scrolls: RefCell::default(),
        }
    }

    pub(super) fn details_scroll(&self, permission: &PendingPermission) -> ScrollHandle {
        self.details_scrolls
            .borrow_mut()
            .entry(request_key(permission))
            .or_default()
            .clone()
    }

    /// Forgets where the answers were before the transcript draws them again.
    pub(super) fn forget_places(&self) {
        self.placed.borrow_mut().clear();
    }

    /// Whether `permission` needs a card above the composer.
    pub(super) fn floats(&self, permission: &PendingPermission, cx: &App) -> bool {
        !is_in_transcript(self.thread.read(cx), permission)
            || self.out_of_sight.contains(&request_key(permission))
    }

    /// Notes which answers the transcript shows between the heights of `visible`.
    pub(super) fn transcript_was_placed(this: &Entity<Self>, visible: Range<Pixels>, cx: &mut App) {
        let prompts = this.read(cx);
        let thread = prompts.thread.read(cx);
        let placed = prompts.placed.borrow();
        let out_of_sight = thread
            .permissions
            .iter()
            .filter(|permission| is_in_transcript(thread, permission))
            .map(request_key)
            .filter(|key| {
                placed
                    .get(key)
                    .is_none_or(|bounds| !visible.contains(&bounds.center().y))
            })
            .collect::<HashSet<_>>();
        drop(placed);
        if out_of_sight == prompts.out_of_sight {
            return;
        }
        let this = this.clone();
        // A view cannot ask to be drawn again while the window is drawn.
        cx.defer(move |cx| {
            this.update(cx, |this, cx| {
                this.out_of_sight = out_of_sight;
                cx.notify();
            })
        });
    }

    /// Gives the first answer of `kind` that a pending request offers; false when none does.
    pub(super) fn answer_first(&self, kind: PermissionOptionKind, cx: &mut Context<Self>) -> bool {
        let first = self.thread.read(cx).permissions.first().map(|permission| {
            permission
                .options
                .iter()
                .find(|option| option.kind == kind)
                .map(|option| (permission.request_id.clone(), option.option_id.clone()))
        });
        if let Some(answer) = first {
            let Some((request_id, option_id)) = answer else {
                return false;
            };
            let scope = self.consent_scope;
            self.thread.update(cx, |thread, cx| {
                thread.answer_permission_in_scope(&request_id, option_id, scope, cx)
            });
            return true;
        }
        let answer = self
            .thread
            .read(cx)
            .elicitations
            .iter()
            .find_map(|elicitation| {
                let (field, option) = elicitation.approval_option(kind)?;
                Some((
                    elicitation.request_id.clone(),
                    field.key.clone(),
                    option.value.clone(),
                ))
            });
        let Some((request_id, key, value)) = answer else {
            return false;
        };
        self.thread.update(cx, |thread, cx| {
            let mut content = serde_json::Map::new();
            content.insert(key, serde_json::Value::String(value));
            thread.answer_elicitation(
                &request_id,
                crate::thread::elicitation::ElicitationResponse::Accept(content),
                cx,
            );
        });
        true
    }

    /// The answers as the transcript shows them, which also says where they are.
    pub(super) fn render_placed_answers(
        this: &Entity<Self>,
        index: usize,
        permission: &PendingPermission,
        cx: &App,
    ) -> AnyElement {
        let placed = this.read(cx).placed.clone();
        let key = request_key(permission);
        div()
            .relative()
            .w_full()
            .child(Self::render_answers(this, index, permission, cx))
            .child(
                canvas(
                    move |bounds, _, _| {
                        placed.borrow_mut().insert(key, bounds);
                    },
                    |_, _, _, _| {},
                )
                // Without a place of its own it would lie below the answers.
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }

    /// One button per answer, with its key where the key would give this answer.
    pub(super) fn render_answers(
        this: &Entity<Self>,
        index: usize,
        permission: &PendingPermission,
        cx: &App,
    ) -> AnyElement {
        let mut kinds_with_key = Vec::new();
        let position_of = |kind: PermissionOptionKind| {
            permission
                .options
                .iter()
                .position(|option| option.kind == kind)
        };
        let refusals_first = permission.options.first().is_some_and(|option| {
            !matches!(
                option.kind,
                PermissionOptionKind::AllowOnce | PermissionOptionKind::AllowAlways
            )
        });
        let primary = if refusals_first {
            None
        } else {
            position_of(PermissionOptionKind::AllowOnce)
                .or_else(|| position_of(PermissionOptionKind::AllowAlways))
        };
        let mut accepting = Vec::new();
        let mut refusing = Vec::new();
        for (option_index, option) in permission.options.iter().enumerate() {
            let action: Option<&dyn Action> = match option.kind {
                PermissionOptionKind::AllowOnce => Some(&AllowOnce),
                PermissionOptionKind::AllowAlways => Some(&AllowAlways),
                PermissionOptionKind::RejectOnce => Some(&RejectOnce),
                _ => None,
            };
            let is_primary = primary == Some(option_index);
            let is_refusing = !matches!(
                option.kind,
                PermissionOptionKind::AllowOnce | PermissionOptionKind::AllowAlways
            );
            let has_key = index == 0 && !kinds_with_key.contains(&option.kind);
            kinds_with_key.push(option.kind);
            let request_id = permission.request_id.clone();
            let option_id = option.option_id.clone();
            let prompts = this.downgrade();
            let id = permission_option_id(index, option_index);
            let weight = if is_primary {
                AnswerWeight::Primary
            } else if is_refusing {
                AnswerWeight::Refusing
            } else {
                AnswerWeight::Other
            };
            let button = answer_button(
                id.clone(),
                option.name.clone().into(),
                weight,
                action.filter(|_| has_key),
                None,
                move |_, _, cx| {
                    prompts
                        .update(cx, |this, cx| {
                            let scope = this.consent_scope;
                            this.thread.update(cx, |thread, cx| {
                                thread.answer_permission_in_scope(
                                    &request_id,
                                    option_id.clone(),
                                    scope,
                                    cx,
                                )
                            });
                        })
                        .ok();
                },
                cx,
            );
            let button = named(id, button).max_w_full();
            if is_refusing {
                let is_first_refusal = refusing.is_empty();
                let button = if refusals_first {
                    button
                } else {
                    button.when(is_first_refusal, |button| button.ml_1())
                };
                refusing.push(button);
            } else if is_primary {
                accepting.insert(0, button);
            } else {
                let begins_after_refusals = refusals_first && accepting.is_empty();
                accepting.push(button.when(begins_after_refusals, |button| button.ml_1()));
            }
        }
        let v_flex = v_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .children(Self::render_consent(this, index, permission, cx));
        let actions = answer_row();
        if refusals_first {
            v_flex.child(actions.children(refusing).children(accepting))
        } else {
            v_flex.child(actions.children(accepting).children(refusing))
        }
        .into_any_element()
    }

    /// What a Kiro permission covers, and how far its "always" answers reach: this session, this
    /// workspace or every session of the user.
    fn render_consent(
        this: &Entity<Self>,
        index: usize,
        permission: &PendingPermission,
        cx: &App,
    ) -> Option<AnyElement> {
        let consent = permission.consent.as_ref()?;
        let subject = match (&consent.capability, &consent.resource) {
            (Some(capability), Some(resource)) => Some(format!("{capability}: {resource}")),
            (Some(capability), None) => Some(capability.to_string()),
            (None, Some(resource)) => Some(resource.to_string()),
            (None, None) => None,
        };
        let lasting = consent.persistable
            && permission.options.iter().any(|option| {
                matches!(
                    option.kind,
                    PermissionOptionKind::AllowAlways | PermissionOptionKind::RejectAlways
                )
            });
        if subject.is_none() && !lasting {
            return None;
        }
        let scope = this.read(cx).consent_scope;
        Some(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(div().flex_1().min_w_0().children(subject.map(|subject| {
                    Label::new(subject)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate()
                })))
                .when(lasting, |row| {
                    row.child(named(
                        format!("kiro-consent-scope-{index}"),
                        Self::render_scope_button(this, index, scope),
                    ))
                })
                .into_any_element(),
        )
    }

    /// Going through the scopes with clicks keeps the button's label the answer to what "always"
    /// means now.
    fn render_scope_button(
        this: &Entity<Self>,
        index: usize,
        scope: ConsentScope,
    ) -> impl IntoElement {
        let prompts = this.downgrade();
        Button::new(
            ("kiro-consent-scope", index),
            format!("Always: {}", scope.label()),
        )
        .size(ButtonSize::Compact)
        .label_size(LabelSize::Small)
        .color(Color::Muted)
        .end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
        .tooltip(Tooltip::text(
            "Where an \"always\" answer is kept; click to change",
        ))
        .on_click(move |_, _, cx| {
            prompts
                .update(cx, |this, cx| {
                    this.consent_scope = next_scope(this.consent_scope);
                    cx.notify();
                })
                .ok();
        })
    }
}

/// How much an answer stands out in its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AnswerWeight {
    Primary,
    Other,
    Refusing,
}

pub(super) fn answer_row() -> Div {
    h_flex().w_full().min_w_0().flex_wrap().gap_2()
}

/// An answer to a question of the agent. Only the primary one is filled and shows its key; the
/// others say theirs on hover.
pub(super) fn answer_button(
    id: SharedString,
    name: SharedString,
    weight: AnswerWeight,
    action: Option<&dyn Action>,
    description: Option<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    if weight != AnswerWeight::Primary {
        let tooltip_action = action.map(|action| action.boxed_clone());
        let tooltip_name = description.clone().unwrap_or_else(|| name.clone());
        return Button::new(id, name)
            .style(if weight == AnswerWeight::Refusing {
                ButtonStyle::Subtle
            } else {
                ButtonStyle::Filled
            })
            .when(weight == AnswerWeight::Refusing, |button| {
                button.color(Color::Muted)
            })
            .size(ButtonSize::Medium)
            .truncate(true)
            .when(
                tooltip_action.is_some() || description.is_some(),
                |button| match tooltip_action {
                    Some(action) => button.tooltip(move |_, cx| {
                        Tooltip::for_action(tooltip_name.clone(), action.as_ref(), cx)
                    }),
                    None => button.tooltip(Tooltip::text(tooltip_name)),
                },
            )
            .on_click(on_click)
            .into_any_element();
    }
    let on_accent = Color::Custom(gpui::white().opacity(0.7));
    // `ButtonLike` has no solid accent style, so the fill is behind it.
    div()
        .max_w_full()
        .min_w_0()
        .rounded(GLASS_RADIUS_SMALL)
        .bg(cx.theme().colors().text_accent)
        .hover(|style| style.opacity(0.9))
        .child(
            ButtonLike::new(id)
                .style(ButtonStyle::Transparent)
                .size(ButtonSize::Medium)
                .aria_label(name.clone())
                .child(
                    h_flex()
                        .min_w_0()
                        .px_1()
                        .gap_2()
                        .child(
                            div().min_w_0().child(
                                Label::new(name)
                                    .color(Color::Custom(gpui::white()))
                                    .truncate(),
                            ),
                        )
                        .children(action.map(|action| {
                            KeyBinding::for_action(action, cx)
                                .size(rems(0.75))
                                .color(on_accent)
                        })),
                )
                .when_some(description, |button, description| {
                    button.tooltip(Tooltip::text(description))
                })
                .on_click(on_click),
        )
        .into_any_element()
}

/// What `asker` wants to do with a tool of this kind, as the title of the question.
pub(super) fn wants_to(asker: &str, kind: Option<ToolKind>) -> SharedString {
    let deed = match kind {
        Some(ToolKind::Execute) => "run a command",
        Some(ToolKind::Edit) => "edit a file",
        Some(ToolKind::Delete) => "delete a file",
        Some(ToolKind::Move) => "move a file",
        Some(ToolKind::Read) => "read a file",
        Some(ToolKind::Search) => "search the code",
        Some(ToolKind::Fetch) => "open a page",
        Some(ToolKind::SwitchMode) => "start on its plan",
        _ => "use a tool",
    };
    format!("{asker} wants to {deed}").into()
}

pub(super) fn question_title(thread: &AgentThread, permission: &PendingPermission) -> SharedString {
    let asker: SharedString = match &permission.child_session {
        None => thread.harness.name().into(),
        Some(child_session) => thread.children.get(child_session).map_or_else(
            || "A subagent".into(),
            |child| format!("The {} subagent", child.label()).into(),
        ),
    };
    let kind = thread.permission_tool(permission).map(|tool| tool.kind);
    wants_to(&asker, kind)
}

/// The first line of a question: the warning sign and what is asked.
pub(super) fn question_header(title: SharedString, trailing: Option<AnyElement>) -> Div {
    h_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(
            Icon::new(IconName::Warning)
                .size(IconSize::Small)
                .color(Color::Warning),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .debug_selector(|| "question-title".into())
                .child(Label::new(title).weight(FontWeight::MEDIUM).truncate()),
        )
        .children(trailing)
}

/// What is asked about, when the call has nothing else to show for it.
pub(super) fn command_box(text: SharedString, cx: &App) -> Div {
    div()
        .w_full()
        .min_w_0()
        .p_2p5()
        .rounded(GLASS_RADIUS_MEDIUM)
        .bg(ui::flat_card_fill(cx))
        .agent_text(AgentText::Code, cx)
        .child(text)
}

fn next_scope(scope: ConsentScope) -> ConsentScope {
    let index = ConsentScope::ALL
        .iter()
        .position(|each| *each == scope)
        .unwrap_or(0);
    ConsentScope::ALL
        .get(index + 1)
        .copied()
        .unwrap_or(ConsentScope::Session)
}

fn permission_option_id(card_index: usize, option_index: usize) -> SharedString {
    SharedString::from(format!("permission-option-{card_index}-{option_index}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_option_ids_stay_unique_past_sixteen_options() {
        let mut ids = HashSet::new();
        for card_index in 0..3 {
            for option_index in 0..24 {
                assert!(
                    ids.insert(permission_option_id(card_index, option_index)),
                    "every permission option has its own id"
                );
            }
        }
    }

    #[test]
    fn the_consent_scope_cycles_through_session_workspace_and_user() {
        assert_eq!(next_scope(ConsentScope::Session), ConsentScope::Workspace);
        assert_eq!(next_scope(ConsentScope::Workspace), ConsentScope::User);
        assert_eq!(next_scope(ConsentScope::User), ConsentScope::Session);
    }

    #[test]
    fn cycling_consent_scope_three_times_returns_to_start() {
        let start = ConsentScope::Workspace;
        let twice = next_scope(next_scope(next_scope(start)));
        assert_eq!(twice, start);
    }
}
