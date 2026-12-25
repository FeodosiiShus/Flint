//! What the agent asks permission for. The answers stand under the tool call they are about, and
//! in a card above the composer while the transcript shows them nowhere.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

use agent_client_protocol_schema::v1::PermissionOptionKind;
use gpui::{
    Action, AnyElement, App, Bounds, Context, Entity, Pixels, ScrollHandle, actions, canvas,
};
use theme::ActiveTheme as _;
use ui::{KeyBinding, TintColor, Tooltip, prelude::*};

use super::{elicitation_card::request_actions, named};
use crate::thread::{AgentThread, PendingPermission, kiro::ConsentScope};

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

    pub(super) fn asked_by(thread: &AgentThread, permission: &PendingPermission) -> SharedString {
        let asker: SharedString = match &permission.child_session {
            None => thread.harness.name().into(),
            Some(child_session) => thread.children.get(child_session).map_or_else(
                || "A subagent asks".into(),
                |child| format!("Asked by the {} subagent", child.label()).into(),
            ),
        };
        format!("{asker} · Permission").into()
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
            let button = Button::new(id.clone(), option.name.clone())
                .style(if is_primary {
                    ButtonStyle::Tinted(TintColor::Accent)
                } else if is_refusing {
                    ButtonStyle::OutlinedGhost
                } else {
                    ButtonStyle::Outlined
                })
                .size(ButtonSize::Medium)
                .truncate(true)
                .key_binding(
                    action
                        .filter(|_| has_key)
                        .map(|action| KeyBinding::for_action(action, cx).size(rems(0.75))),
                )
                .on_click(move |_, _, cx| {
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
                });
            let button = named(id, button).max_w_full();
            if is_refusing {
                let is_first_refusal = refusing.is_empty();
                let button = if refusals_first {
                    button
                } else {
                    button.when(is_first_refusal, |button| button.ml_3())
                };
                refusing.push(button);
            } else if is_primary {
                accepting.insert(0, button);
            } else {
                let begins_after_refusals = refusals_first && accepting.is_empty();
                accepting.push(button.when(begins_after_refusals, |button| button.ml_3()));
            }
        }
        let v_flex = v_flex()
            .w_full()
            .min_w_0()
            .p_2p5()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().colors().border_variant.opacity(0.6))
            .children(Self::render_consent(this, index, permission, cx));
        let actions = request_actions();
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
                .px_1()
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
