use agent_client_protocol_schema::v1::{PermissionOptionId, PermissionOptionKind};
use gpui::{Context, SharedString};
use serde_json::{Map, Value};

use super::{
    AgentThread,
    elicitation::{Elicitation, ElicitationResponse},
};

pub(crate) const REFUSING_PLACEHOLDER: &str = "Send a message to refuse and say what to do instead";
pub(crate) const ANSWERING_PLACEHOLDER: &str = "Type your answer…";

impl AgentThread {
    fn is_in_main_session(&self, session_id: Option<&SharedString>) -> bool {
        session_id.is_none_or(|session| {
            self.session_id
                .as_ref()
                .is_some_and(|own| own.0.as_ref() == session.as_ref())
        })
    }

    fn main_permission_refusal(&self) -> Option<(&Value, &PermissionOptionId)> {
        let permission = self
            .permissions
            .iter()
            .find(|permission| permission.child_session.is_none())?;
        let option = permission
            .options
            .iter()
            .find(|option| option.kind == PermissionOptionKind::RejectOnce)
            .or_else(|| {
                permission
                    .options
                    .iter()
                    .find(|option| option.kind == PermissionOptionKind::RejectAlways)
            })?;
        Some((&permission.request_id, &option.option_id))
    }

    pub(crate) fn message_refuses_request(&self) -> bool {
        self.main_permission_refusal().is_some()
            || self.elicitations.iter().any(|elicitation| {
                self.is_in_main_session(elicitation.session_id.as_ref())
                    && elicitation.refusal_option().is_some()
            })
    }

    pub(crate) fn message_text_question(&self) -> Option<&Elicitation> {
        self.elicitations.iter().find(|elicitation| {
            self.is_in_main_session(elicitation.session_id.as_ref())
                && elicitation.takes_text_answer()
        })
    }

    pub(crate) fn message_placeholder(&self) -> Option<&'static str> {
        if self.message_refuses_request() {
            Some(REFUSING_PLACEHOLDER)
        } else if self.message_text_question().is_some() {
            Some(ANSWERING_PLACEHOLDER)
        } else {
            None
        }
    }

    pub(crate) fn message_text_answer(
        &self,
        text: &str,
    ) -> Option<(Value, Result<Map<String, Value>, String>)> {
        if self.is_command(text.trim()) {
            return None;
        }
        let elicitation = self.message_text_question()?;
        Some((
            elicitation.request_id.clone(),
            elicitation.text_answer(text),
        ))
    }

    pub(super) fn refuse_message_request(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.is_command(text.trim()) {
            return false;
        }
        let permission = self
            .main_permission_refusal()
            .map(|(request_id, option_id)| (request_id.clone(), option_id.clone()));
        if let Some((request_id, option_id)) = permission {
            self.answer_permission(&request_id, Some(option_id), cx);
            return true;
        }
        let elicitation = self.elicitations.iter().find_map(|elicitation| {
            if !self.is_in_main_session(elicitation.session_id.as_ref()) {
                return None;
            }
            let content = elicitation.refusal_content()?;
            Some((elicitation.request_id.clone(), content))
        });
        if let Some((request_id, content)) = elicitation {
            self.answer_elicitation(&request_id, ElicitationResponse::Accept(content), cx);
            return true;
        }
        false
    }
}
