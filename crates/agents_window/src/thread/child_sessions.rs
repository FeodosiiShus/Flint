//! The subagents Claude Code and Codex run as child sessions, as ACP's
//! subagents RFD describes them: `subagent_update` announces a child on its
//! parent, `session_message` carries the task and the answer between them, and
//! the child's own updates carry its session id.

use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::AGENT_METHOD_NAMES;
use agent_client_protocol_schema::{
    MaybeUndefined,
    v1::{self as schema, SessionUpdate},
};
use gpui::{Context, SharedString};
use serde_json::Value;
use util::ResultExt as _;

use super::{
    AgentThread, PendingPermission, ToolEntry, new_tool, text_of, tool_from_call, update_tool,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildState {
    Running,
    /// Waiting on the user, such as for a permission.
    NeedsInput,
    Idle,
    /// The agent lost track of it, as after `/clear` in Claude Code.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChildEntry {
    Message(String),
    Thought(String),
    Tool(ToolEntry),
    /// A subagent this child started.
    Child(SharedString),
    /// A message another session sent the child after its task.
    Received(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChildSession {
    pub id: SharedString,
    pub parent: SharedString,
    /// The parent's name for it, such as the task's description.
    pub title: Option<SharedString>,
    /// Its role, such as Claude Code's `general-purpose`.
    pub description: Option<SharedString>,
    pub state: ChildState,
    /// Why it went idle last, such as `end_turn` or `cancelled`.
    pub stop_reason: Option<SharedString>,
    pub error: Option<SharedString>,
    pub cwd: Option<PathBuf>,
    pub can_cancel: bool,
    /// What its parent asked of it.
    pub task: Option<String>,
    /// What it reported back to its parent.
    pub answer: Option<String>,
    pub entries: Vec<ChildEntry>,
    pub started: Instant,
    pub duration: Option<Duration>,
}

impl ChildSession {
    fn new(id: SharedString, parent: SharedString, now: Instant) -> Self {
        Self {
            id,
            parent,
            title: None,
            description: None,
            state: ChildState::Running,
            stop_reason: None,
            error: None,
            cwd: None,
            can_cancel: false,
            task: None,
            answer: None,
            entries: Vec::new(),
            started: now,
            duration: None,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, ChildState::Running | ChildState::NeedsInput)
    }

    pub fn failed(&self) -> bool {
        self.state == ChildState::Idle && self.stop_reason.as_deref() == Some("error")
    }

    pub fn cancelled(&self) -> bool {
        self.state == ChildState::Idle && self.stop_reason.as_deref() == Some("cancelled")
    }

    /// The label Claude Code puts on a subagent: its title, else its role.
    pub fn label(&self) -> SharedString {
        self.title
            .clone()
            .or_else(|| self.description.clone())
            .unwrap_or_else(|| "Subagent".into())
    }

    pub fn tools(&self) -> impl Iterator<Item = &ToolEntry> {
        self.entries.iter().filter_map(|entry| match entry {
            ChildEntry::Tool(tool) => Some(tool),
            _ => None,
        })
    }

    pub fn tool_count(&self) -> usize {
        self.tools().count()
    }

    fn tool_mut(&mut self, id: &str) -> Option<&mut ToolEntry> {
        self.entries.iter_mut().find_map(|entry| match entry {
            ChildEntry::Tool(tool) if tool.id == id => Some(tool),
            _ => None,
        })
    }

    fn apply_state(&mut self, state: &schema::StateUpdate, now: Instant) {
        let state = serde_json::to_value(state).unwrap_or(Value::Null);
        let text = |key: &str| {
            state
                .get(key)
                .and_then(|value| {
                    value
                        .as_str()
                        .or_else(|| value.get("message").and_then(Value::as_str))
                })
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(|text| SharedString::from(text.to_string()))
        };
        let was_running = self.is_running();
        self.state = match state.get("state").and_then(Value::as_str) {
            Some("running") => ChildState::Running,
            Some("requires_action") => ChildState::NeedsInput,
            Some("idle") => ChildState::Idle,
            _ => ChildState::Unknown,
        };
        match self.state {
            ChildState::Idle => {
                self.stop_reason = text("stopReason");
                self.error = text("error");
                if was_running {
                    self.duration = Some(now.saturating_duration_since(self.started));
                }
                self.can_cancel = false;
            }
            ChildState::Running if !was_running => {
                self.started = now;
                self.duration = None;
                self.stop_reason = None;
                self.error = None;
            }
            ChildState::Unknown => self.can_cancel = false,
            _ => {}
        }
    }
}

/// Every child session of a thread, whichever session started it.
#[derive(Debug, Default)]
pub struct ChildSessions {
    sessions: Vec<ChildSession>,
    seen_messages: HashSet<String>,
}

impl ChildSessions {
    pub fn get(&self, id: &str) -> Option<&ChildSession> {
        self.sessions.iter().find(|session| session.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut ChildSession> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ChildSession> {
        self.sessions.iter()
    }

    pub(super) fn tools_mut(&mut self) -> impl Iterator<Item = &mut ToolEntry> {
        self.sessions
            .iter_mut()
            .flat_map(|session| session.entries.iter_mut())
            .filter_map(|entry| match entry {
                ChildEntry::Tool(tool) => Some(tool),
                _ => None,
            })
    }

    pub fn clear(&mut self) {
        self.sessions.clear();
        self.seen_messages.clear();
    }

    pub fn any_running(&self) -> bool {
        self.sessions.iter().any(ChildSession::is_running)
    }

    pub fn session_of_tool(&self, tool_id: &str) -> Option<SharedString> {
        self.sessions
            .iter()
            .find(|session| session.tools().any(|tool| tool.id == tool_id))
            .map(|session| session.id.clone())
    }

    pub fn upsert_kiro_child(
        &mut self,
        parent: &str,
        id: SharedString,
        name: Option<SharedString>,
        task: Option<String>,
        now: Instant,
    ) -> bool {
        let is_new = !self.contains(&id);
        if is_new {
            let mut child = ChildSession::new(id.clone(), parent.to_string().into(), now);
            child.description = Some("Subagent".into());
            child.can_cancel = false;
            self.sessions.push(child);
            if parent != id.as_ref()
                && let Some(parent) = self.get_mut(parent)
            {
                parent.entries.push(ChildEntry::Child(id.clone()));
            }
        }
        if let Some(child) = self.get_mut(&id) {
            if let Some(name) = name.filter(|name| !name.trim().is_empty()) {
                child.title = Some(name);
            }
            if child.description.is_none() {
                child.description = Some("Subagent".into());
            }
            if let Some(task) = task.filter(|task| !task.trim().is_empty())
                && child.task.is_none()
            {
                child.task = Some(task);
            }
            child.can_cancel = false;
        }
        is_new
    }

    pub fn finish_kiro_child(
        &mut self,
        id: &str,
        answer: Option<String>,
        error: Option<String>,
        stop_reason: &str,
        now: Instant,
    ) -> bool {
        let Some(child) = self.get_mut(id) else {
            return false;
        };
        let was_running = child.is_running();
        child.state = ChildState::Idle;
        child.stop_reason = Some(stop_reason.into());
        child.error = error.map(Into::into);
        if let Some(answer) = answer {
            child.answer = Some(answer);
        }
        if was_running {
            child.duration = Some(now.saturating_duration_since(child.started));
        }
        child.can_cancel = false;
        true
    }

    /// Takes a `subagent_update` that `parent` sent. Returns whether it named
    /// a child that was not known yet.
    pub fn announce(&mut self, parent: &str, update: schema::SubagentUpdate, now: Instant) -> bool {
        let id: SharedString = update.session_id.0.to_string().into();
        let is_new = !self.contains(&id);
        if is_new {
            self.sessions.push(ChildSession::new(
                id.clone(),
                parent.to_string().into(),
                now,
            ));
            // A session announcing itself must not become its own child.
            if parent != id.as_ref()
                && let Some(parent) = self.get_mut(parent)
            {
                parent.entries.push(ChildEntry::Child(id.clone()));
            }
        }
        let Some(child) = self.get_mut(&id) else {
            return false;
        };
        match update.title {
            MaybeUndefined::Value(title) if !title.trim().is_empty() => {
                child.title = Some(title.into())
            }
            MaybeUndefined::Null => child.title = None,
            _ => {}
        }
        match update.description {
            MaybeUndefined::Value(description) if !description.trim().is_empty() => {
                child.description = Some(description.into())
            }
            MaybeUndefined::Null => child.description = None,
            _ => {}
        }
        match update.cwd {
            MaybeUndefined::Value(cwd) => child.cwd = Some(cwd),
            MaybeUndefined::Null => child.cwd = None,
            MaybeUndefined::Undefined => {}
        }
        match update.capabilities {
            MaybeUndefined::Value(capabilities) => child.can_cancel = capabilities.cancel.is_some(),
            MaybeUndefined::Null => child.can_cancel = false,
            MaybeUndefined::Undefined => {}
        }
        if let MaybeUndefined::Value(state) = &update.state {
            child.apply_state(state, now);
        }
        is_new
    }

    /// Takes a `session_message` reported on `session`: the task a parent
    /// sent, or the answer a child sent back. Returns whether it belonged to
    /// a child; a message to or from a session that is no known child stays
    /// with the caller.
    pub fn message(&mut self, session: &str, message: &schema::SessionMessage) -> bool {
        let text = match &message.content {
            MaybeUndefined::Value(content) => content
                .iter()
                .filter_map(text_of)
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        let id_of = |id: &MaybeUndefined<schema::SessionId>| match id {
            MaybeUndefined::Value(id) => Some(id.0.to_string()),
            _ => None,
        };
        // Both ends report the same message, each under its own id and
        // naming the other's.
        let linked_ids = [
            Some(message.message_id.0.to_string()),
            match &message.sender_message_id {
                MaybeUndefined::Value(id) => Some(id.0.to_string()),
                _ => None,
            },
            match &message.recipient_message_id {
                MaybeUndefined::Value(id) => Some(id.0.to_string()),
                _ => None,
            },
        ];
        let sender = id_of(&message.sender_session_id).unwrap_or_else(|| session.to_string());
        let recipient = id_of(&message.recipient_session_id);
        let to_child = recipient
            .as_deref()
            .and_then(|recipient| self.get(recipient))
            .is_some_and(|child| child.parent == sender);
        let from_child = self.get(&sender).is_some_and(|child| {
            recipient
                .as_deref()
                .is_none_or(|recipient| child.parent == recipient)
        });
        if !to_child && !from_child && !self.contains(session) {
            return false;
        }
        if linked_ids
            .iter()
            .flatten()
            .any(|id| self.seen_messages.contains(id))
        {
            return true;
        }
        self.seen_messages.extend(linked_ids.into_iter().flatten());
        if to_child {
            if let Some(child) = recipient.as_deref().and_then(|id| self.get_mut(id)) {
                set_or_receive(child, text);
            }
        } else if from_child {
            if let Some(child) = self.get_mut(&sender)
                && !text.is_empty()
            {
                child.answer = Some(text);
            }
        } else if let Some(child) = self.get_mut(session) {
            set_or_receive(child, text);
        }
        true
    }

    /// Takes an update of the child `session`. Returns false when no child
    /// has that id.
    pub fn apply(&mut self, session: &str, update: SessionUpdate, now: Instant) -> bool {
        if let SessionUpdate::SubagentUpdate(announcement) = update {
            if !self.contains(session) {
                return false;
            }
            self.announce(session, announcement, now);
            return true;
        }
        if let SessionUpdate::SessionMessage(message) = &update {
            return self.message(session, message);
        }
        let Some(child) = self.get_mut(session) else {
            return false;
        };
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                if let Some(text) = text_of(&chunk.content) {
                    match child.entries.last_mut() {
                        Some(ChildEntry::Message(message)) => message.push_str(&text),
                        _ => child.entries.push(ChildEntry::Message(text)),
                    }
                }
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
                if let Some(text) = text_of(&chunk.content) {
                    match child.entries.last_mut() {
                        Some(ChildEntry::Thought(thought)) => thought.push_str(&text),
                        _ => child.entries.push(ChildEntry::Thought(text)),
                    }
                }
            }
            SessionUpdate::ToolCall(tool_call) => {
                let id = tool_call.tool_call_id.0.to_string();
                let entry = tool_from_call(tool_call, child.tool_mut(&id).map(|tool| &*tool));
                match child.tool_mut(&id) {
                    Some(existing) => *existing = entry,
                    None => child.entries.push(ChildEntry::Tool(entry)),
                }
            }
            SessionUpdate::ToolCallUpdate(update) => apply_tool_update(child, &update),
            SessionUpdate::SessionInfoUpdate(info) => {
                if let MaybeUndefined::Value(title) = info.title
                    && !title.trim().is_empty()
                {
                    child.title = Some(title.into());
                }
            }
            _ => {}
        }
        true
    }

    /// Applies a tool update a child's permission request carries.
    pub fn apply_tool_update(&mut self, session: &str, update: &schema::ToolCallUpdate) -> bool {
        let Some(child) = self.get_mut(session) else {
            return false;
        };
        apply_tool_update(child, update);
        true
    }

    /// Ends what still runs when the agent stops: nothing will report it.
    pub fn stop_all(&mut self) {
        for child in &mut self.sessions {
            if child.is_running() {
                child.state = ChildState::Unknown;
                child.can_cancel = false;
            }
        }
    }
}

fn set_or_receive(child: &mut ChildSession, text: String) {
    if text.is_empty() {
        return;
    }
    if child.task.is_none() {
        child.task = Some(text);
    } else if child.task.as_deref() != Some(text.as_str()) {
        child.entries.push(ChildEntry::Received(text));
    }
}

fn apply_tool_update(child: &mut ChildSession, update: &schema::ToolCallUpdate) {
    let id = update.tool_call_id.0.to_string();
    match child.tool_mut(&id) {
        Some(tool) => update_tool(tool, update),
        None => {
            let mut tool = new_tool(update);
            update_tool(&mut tool, update);
            child.entries.push(ChildEntry::Tool(tool));
        }
    }
}

impl AgentThread {
    /// The tool a permission is asked for, in the session that asks.
    pub fn permission_tool(&self, permission: &PendingPermission) -> Option<&ToolEntry> {
        if let Some(child) = &permission.child_session
            && let Some(tool) = self.children.get(child.as_ref()).and_then(|child| {
                child
                    .tools()
                    .find(|tool| tool.id == permission.tool_call_id)
            })
        {
            return Some(tool);
        }
        self.tool(&permission.tool_call_id).or_else(|| {
            self.children.iter().find_map(|child| {
                child
                    .tools()
                    .find(|tool| tool.id == permission.tool_call_id)
            })
        })
    }

    /// Stops one subagent and leaves the rest of the turn running, as the
    /// RFD's `session/cancel` on a child session does.
    pub fn cancel_child(&mut self, session_id: &str, cx: &mut Context<Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if !self
            .children
            .get(session_id)
            .is_some_and(|child| child.can_cancel && child.is_running())
        {
            return;
        }
        let child_permissions = self
            .permissions
            .iter()
            .filter(|permission| permission.child_session.as_deref() == Some(session_id))
            .map(|permission| permission.request_id.clone())
            .collect::<Vec<_>>();
        for request_id in child_permissions {
            self.answer_permission(&request_id, None, cx);
        }
        connection
            .notify(
                AGENT_METHOD_NAMES.session_cancel,
                schema::CancelNotification::new(schema::SessionId::new(session_id.to_string())),
            )
            .log_err();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::LazyLock;

    fn start() -> Instant {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        *START
    }

    fn seconds_later(seconds: u64) -> Instant {
        start() + Duration::from_secs(seconds)
    }

    fn update(value: Value) -> SessionUpdate {
        serde_json::from_value(value).unwrap()
    }

    fn subagent(value: Value) -> schema::SubagentUpdate {
        let mut value = value;
        if let Some(object) = value.as_object_mut() {
            object.insert("sessionUpdate".into(), json!("subagent_update"));
        }
        match update(value) {
            SessionUpdate::SubagentUpdate(update) => update,
            other => panic!("not a subagent update: {other:?}"),
        }
    }

    fn message(value: Value) -> schema::SessionMessage {
        let mut value = value;
        if let Some(object) = value.as_object_mut() {
            object.insert("sessionUpdate".into(), json!("session_message"));
        }
        match update(value) {
            SessionUpdate::SessionMessage(message) => message,
            other => panic!("not a session message: {other:?}"),
        }
    }

    fn text(text: &str) -> Value {
        json!([{"type": "text", "text": text}])
    }

    fn with_child(id: &str) -> ChildSessions {
        let mut children = ChildSessions::default();
        children.announce("parent", subagent(json!({"sessionId": id})), start());
        children
    }

    fn child_session(state: ChildState, stop_reason: Option<&str>) -> ChildSession {
        let mut child = ChildSession::new("c".into(), "p".into(), start());
        child.state = state;
        child.stop_reason = stop_reason.map(|reason| reason.to_string().into());
        child
    }

    #[test]
    fn a_new_child_runs_under_its_parent() {
        let child = ChildSession::new("c".into(), "p".into(), start());
        assert_eq!(child.state, ChildState::Running);
        assert!(child.is_running());
        assert!(!child.failed() && !child.cancelled());
        assert_eq!(child.parent.as_ref(), "p");
        assert_eq!(child.tool_count(), 0);
    }

    #[test]
    fn running_includes_waiting_on_the_user() {
        assert!(child_session(ChildState::Running, None).is_running());
        assert!(child_session(ChildState::NeedsInput, None).is_running());
        assert!(!child_session(ChildState::Idle, None).is_running());
        assert!(!child_session(ChildState::Unknown, None).is_running());
    }

    #[test]
    fn only_an_idle_child_failed_or_was_cancelled() {
        assert!(child_session(ChildState::Idle, Some("error")).failed());
        assert!(child_session(ChildState::Idle, Some("cancelled")).cancelled());
        assert!(!child_session(ChildState::Running, Some("error")).failed());
        assert!(!child_session(ChildState::Unknown, Some("cancelled")).cancelled());
        let finished = child_session(ChildState::Idle, Some("end_turn"));
        assert!(!finished.failed() && !finished.cancelled());
    }

    #[test]
    fn a_child_is_labelled_by_title_then_role() {
        let mut child = ChildSession::new("c".into(), "p".into(), start());
        assert_eq!(child.label().as_ref(), "Subagent");
        child.description = Some("general-purpose".into());
        assert_eq!(child.label().as_ref(), "general-purpose");
        child.title = Some("Find the bug".into());
        assert_eq!(child.label().as_ref(), "Find the bug");
    }

    #[test]
    fn announcing_a_child_twice_adds_it_once() {
        let mut children = ChildSessions::default();
        assert!(children.announce("parent", subagent(json!({"sessionId": "c"})), start()));
        assert!(!children.announce("parent", subagent(json!({"sessionId": "c"})), start()));
        assert_eq!(children.iter().count(), 1);
        assert!(children.contains("c"));
        assert!(!children.contains("parent"));
    }

    #[test]
    fn a_child_of_a_child_is_listed_in_its_parent() {
        let mut children = with_child("outer");
        children.announce("outer", subagent(json!({"sessionId": "inner"})), start());
        assert_eq!(
            children.get("outer").unwrap().entries,
            [ChildEntry::Child("inner".into())]
        );
        assert_eq!(children.get("inner").unwrap().parent.as_ref(), "outer");
    }

    #[test]
    fn announcements_set_and_clear_the_title_and_role() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "title": "Weather", "description": "researcher"})),
            start(),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.title.as_deref(), Some("Weather"));
        assert_eq!(child.description.as_deref(), Some("researcher"));
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "title": "  ", "description": "  "})),
            start(),
        );
        assert_eq!(
            children.get("c").unwrap().title.as_deref(),
            Some("Weather"),
            "blank keeps it"
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "title": null, "description": null})),
            start(),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.title, None);
        assert_eq!(child.description, None);
    }

    #[test]
    fn announcements_set_the_folder_and_cancel_capability() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "cwd": "/code", "capabilities": {"cancel": {}}})),
            start(),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.cwd.as_deref(), Some(std::path::Path::new("/code")));
        assert!(child.can_cancel);
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "capabilities": {}})),
            start(),
        );
        assert!(!children.get("c").unwrap().can_cancel);
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "capabilities": {"cancel": {}}})),
            start(),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "capabilities": null, "cwd": null})),
            start(),
        );
        let child = children.get("c").unwrap();
        assert!(!child.can_cancel);
        assert_eq!(child.cwd, None);
    }

    #[test]
    fn states_move_a_child_between_running_waiting_and_idle() {
        let mut children = with_child("c");
        let state = |children: &mut ChildSessions, state: Value| {
            children.announce(
                "parent",
                subagent(json!({"sessionId": "c", "state": state})),
                start(),
            );
            children.get("c").unwrap().state
        };
        assert_eq!(
            state(&mut children, json!({"state": "requires_action"})),
            ChildState::NeedsInput
        );
        assert_eq!(
            state(&mut children, json!({"state": "running"})),
            ChildState::Running
        );
        assert_eq!(
            state(
                &mut children,
                json!({"state": "idle", "stopReason": "end_turn"})
            ),
            ChildState::Idle
        );
        assert_eq!(
            state(&mut children, json!({"state": "lost"})),
            ChildState::Unknown
        );
    }

    #[test]
    fn going_idle_records_why_and_how_long() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "capabilities": {"cancel": {}}})),
            start(),
        );
        children.announce("parent", subagent(json!({"sessionId": "c", "state": {"state": "idle", "stopReason": "error", "error": {"code": -32603, "message": " boom "}}})), start());
        let child = children.get("c").unwrap();
        assert!(child.failed());
        assert_eq!(child.error.as_deref(), Some("boom"));
        assert_eq!(child.duration, Some(Duration::ZERO));
        assert!(!child.can_cancel);
    }

    #[test]
    fn running_again_forgets_how_it_ended() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(
                json!({"sessionId": "c", "state": {"state": "idle", "stopReason": "cancelled"}}),
            ),
            start(),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "running"}})),
            start(),
        );
        let child = children.get("c").unwrap();
        assert!(child.is_running());
        assert_eq!(child.stop_reason, None);
        assert_eq!(child.duration, None);
    }

    #[test]
    fn idle_twice_keeps_the_first_duration() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "idle"}})),
            start(),
        );
        let first = children.get("c").unwrap().duration;
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "idle"}})),
            seconds_later(9),
        );
        assert_eq!(children.get("c").unwrap().duration, first);
        assert_eq!(first, Some(Duration::ZERO));
    }

    #[test]
    fn stopping_all_leaves_finished_children_alone() {
        let mut children = with_child("running");
        children.announce(
            "parent",
            subagent(
                json!({"sessionId": "done", "state": {"state": "idle", "stopReason": "end_turn"}}),
            ),
            start(),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "running", "capabilities": {"cancel": {}}})),
            start(),
        );
        assert!(children.any_running());
        children.stop_all();
        assert!(!children.any_running());
        assert_eq!(children.get("running").unwrap().state, ChildState::Unknown);
        assert!(!children.get("running").unwrap().can_cancel);
        assert_eq!(children.get("done").unwrap().state, ChildState::Idle);
    }

    #[test]
    fn clearing_forgets_children_and_seen_messages() {
        let task = || {
            message(
                json!({"messageId": "m", "recipientSessionId": "c", "senderSessionId": "parent", "content": text("task")}),
            )
        };
        let mut children = with_child("c");
        children.message("parent", &task());
        children.clear();
        assert_eq!(children.iter().count(), 0);
        assert!(!children.any_running());
        children.announce("parent", subagent(json!({"sessionId": "c"})), start());
        assert!(children.message("parent", &task()));
        assert_eq!(
            children.get("c").unwrap().task.as_deref(),
            Some("task"),
            "the message is new again"
        );
    }

    #[test]
    fn a_message_to_a_child_is_its_task_then_what_it_receives() {
        let mut children = with_child("c");
        let to_child = |id: &str, body: &str| {
            message(
                json!({"messageId": id, "senderSessionId": "parent", "recipientSessionId": "c", "content": text(body)}),
            )
        };
        assert!(children.message("parent", &to_child("1", "Find it")));
        assert!(children.message("parent", &to_child("2", "Also this")));
        assert!(children.message("parent", &to_child("3", "Find it")));
        let child = children.get("c").unwrap();
        assert_eq!(child.task.as_deref(), Some("Find it"));
        assert_eq!(child.entries, [ChildEntry::Received("Also this".into())]);
    }

    #[test]
    fn a_message_from_a_child_is_its_answer() {
        let mut children = with_child("c");
        assert!(children.message("c", &message(json!({"messageId": "a", "senderSessionId": "c", "recipientSessionId": "parent", "content": text("42")}))));
        assert_eq!(children.get("c").unwrap().answer.as_deref(), Some("42"));
        assert!(children.message(
            "c",
            &message(json!({"messageId": "b", "senderSessionId": "c", "content": []}))
        ));
        assert_eq!(
            children.get("c").unwrap().answer.as_deref(),
            Some("42"),
            "an empty answer keeps the last"
        );
    }

    #[test]
    fn the_same_message_reported_by_both_ends_is_taken_once() {
        let mut children = with_child("c");
        assert!(children.message("parent", &message(json!({"messageId": "p-1", "senderSessionId": "parent", "recipientSessionId": "c", "content": text("task")}))));
        assert!(children.message("c", &message(json!({"messageId": "c-1", "senderMessageId": "p-1", "senderSessionId": "parent", "recipientSessionId": "c", "content": text("task again")}))));
        let child = children.get("c").unwrap();
        assert_eq!(child.task.as_deref(), Some("task"));
        assert!(child.entries.is_empty());
    }

    #[test]
    fn messages_between_strangers_stay_with_the_caller() {
        let mut children = with_child("c");
        assert!(!children.message("parent", &message(json!({"messageId": "x", "senderSessionId": "parent", "recipientSessionId": "someone", "content": text("hi")}))));
        assert!(!children.message(
            "other",
            &message(json!({"messageId": "y", "content": text("hi")}))
        ));
        assert_eq!(children.get("c").unwrap().task, None);
    }

    #[test]
    fn a_message_from_another_parent_is_not_a_task() {
        let mut children = with_child("c");
        assert!(!children.message("stranger", &message(json!({"messageId": "x", "senderSessionId": "stranger", "recipientSessionId": "c", "content": text("hi")}))));
    }

    #[test]
    fn a_message_reported_on_the_child_without_ends_is_received() {
        let mut children = with_child("c");
        assert!(children.message(
            "c",
            &message(json!({"messageId": "m", "content": text("first")}))
        ));
        let child = children.get("c").unwrap();
        assert_eq!(
            child.answer.as_deref(),
            Some("first"),
            "the child is the sender"
        );
    }

    #[test]
    fn message_text_joins_text_and_links_only() {
        let mut children = with_child("c");
        children.message("parent", &message(json!({"messageId": "m", "senderSessionId": "parent", "recipientSessionId": "c", "content": [
            {"type": "text", "text": "read"},
            {"type": "resource_link", "name": "a.rs", "uri": "file:///a.rs"},
            {"type": "image", "data": "AA==", "mimeType": "image/png"}
        ]})));
        assert_eq!(
            children.get("c").unwrap().task.as_deref(),
            Some("read\n[a.rs](file:///a.rs)")
        );
    }

    #[test]
    fn updates_of_unknown_sessions_are_not_taken() {
        let mut children = ChildSessions::default();
        assert!(!children.apply("x", update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}})), start()));
        assert!(!children.apply(
            "x",
            update(json!({"sessionUpdate": "subagent_update", "sessionId": "y"})),
            start()
        ));
        assert_eq!(children.iter().count(), 0);
        assert!(!children.apply_tool_update(
            "x",
            &serde_json::from_value(json!({"toolCallId": "t"})).unwrap()
        ));
    }

    #[test]
    fn message_and_thought_chunks_join_their_previous_chunk() {
        let mut children = with_child("c");
        for chunk in [
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Hel"}}),
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "lo"}}),
            json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hm"}}),
            json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "m"}}),
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "!"}}),
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "image", "data": "AA==", "mimeType": "image/png"}}),
        ] {
            assert!(children.apply("c", update(chunk), start()));
        }
        assert_eq!(
            children.get("c").unwrap().entries,
            [
                ChildEntry::Message("Hello".into()),
                ChildEntry::Thought("hmm".into()),
                ChildEntry::Message("!".into()),
            ]
        );
    }

    #[test]
    fn a_tool_call_is_added_once_and_replaced_after() {
        let mut children = with_child("c");
        children.apply("c", update(json!({"sessionUpdate": "tool_call", "toolCallId": "t", "title": "Read", "status": "in_progress"})), start());
        children.apply("c", update(json!({"sessionUpdate": "tool_call", "toolCallId": "t", "title": "Read a.rs", "status": "completed"})), start());
        let child = children.get("c").unwrap();
        assert_eq!(child.tool_count(), 1);
        let tool = child.tools().next().unwrap();
        assert_eq!(tool.title.as_ref(), "Read a.rs");
        assert_eq!(tool.status, schema::ToolCallStatus::Completed);
    }

    #[test]
    fn a_tool_update_for_an_unknown_tool_adds_it() {
        let mut children = with_child("c");
        children.apply("c", update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "t", "title": "Bash", "status": "in_progress"})), start());
        children.apply(
            "c",
            update(
                json!({"sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "failed"}),
            ),
            start(),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.tool_count(), 1);
        let tool = child.tools().next().unwrap();
        assert_eq!(
            (tool.title.as_ref(), tool.status),
            ("Bash", schema::ToolCallStatus::Failed)
        );
    }

    #[test]
    fn a_permission_tool_update_reaches_the_child() {
        let mut children = with_child("c");
        assert!(children.apply_tool_update(
            "c",
            &serde_json::from_value(json!({"toolCallId": "t", "title": "Write"})).unwrap()
        ));
        assert_eq!(
            children
                .get("c")
                .unwrap()
                .tools()
                .next()
                .unwrap()
                .title
                .as_ref(),
            "Write"
        );
    }

    #[test]
    fn a_session_title_names_the_child() {
        let mut children = with_child("c");
        children.apply(
            "c",
            update(json!({"sessionUpdate": "session_info_update", "title": "Named"})),
            start(),
        );
        assert_eq!(children.get("c").unwrap().title.as_deref(), Some("Named"));
        children.apply(
            "c",
            update(json!({"sessionUpdate": "session_info_update", "title": "  "})),
            start(),
        );
        assert_eq!(children.get("c").unwrap().title.as_deref(), Some("Named"));
    }

    #[test]
    fn a_child_announcing_its_own_child_is_taken() {
        let mut children = with_child("c");
        assert!(children.apply(
            "c",
            update(json!({"sessionUpdate": "subagent_update", "sessionId": "grandchild"})),
            start()
        ));
        assert_eq!(children.get("grandchild").unwrap().parent.as_ref(), "c");
    }

    #[test]
    fn other_updates_of_a_child_are_taken_and_ignored() {
        let mut children = with_child("c");
        assert!(children.apply(
            "c",
            update(json!({"sessionUpdate": "plan", "entries": []})),
            start()
        ));
        assert!(children.get("c").unwrap().entries.is_empty());
    }

    #[test]
    fn a_childs_duration_runs_from_its_start_to_going_idle() {
        let mut children = ChildSessions::default();
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c"})),
            seconds_later(10),
        );
        children.announce(
            "parent",
            subagent(
                json!({"sessionId": "c", "state": {"state": "idle", "stopReason": "end_turn"}}),
            ),
            seconds_later(52),
        );
        assert_eq!(
            children.get("c").map(|child| child.duration),
            Some(Some(Duration::from_secs(42)))
        );
    }

    #[test]
    fn running_again_restarts_the_clock() {
        let mut children = ChildSessions::default();
        children.announce("parent", subagent(json!({"sessionId": "c"})), start());
        let idle = json!({"sessionId": "c", "state": {"state": "idle"}});
        children.announce("parent", subagent(idle.clone()), seconds_later(5));
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "running"}})),
            seconds_later(100),
        );
        assert_eq!(
            children.get("c").map(|child| child.started),
            Some(seconds_later(100))
        );
        children.announce("parent", subagent(idle), seconds_later(103));
        assert_eq!(
            children.get("c").map(|child| child.duration),
            Some(Some(Duration::from_secs(3)))
        );
    }

    #[test]
    fn a_clock_that_goes_back_counts_no_time() {
        let mut children = ChildSessions::default();
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c"})),
            seconds_later(10),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "idle"}})),
            start(),
        );
        assert_eq!(
            children.get("c").map(|child| child.duration),
            Some(Some(Duration::ZERO))
        );
    }

    #[test]
    fn waiting_on_the_user_does_not_stop_the_clock() {
        let mut children = ChildSessions::default();
        children.announce("parent", subagent(json!({"sessionId": "c"})), start());
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "requires_action"}})),
            seconds_later(5),
        );
        let child = children.get("c");
        assert_eq!(child.map(|child| child.started), Some(start()));
        assert_eq!(child.map(|child| child.duration), Some(None));
    }

    #[test]
    fn a_session_announcing_itself_is_not_its_own_child() {
        let mut children = ChildSessions::default();
        assert!(children.announce("c", subagent(json!({"sessionId": "c"})), start()));
        let child = children.get("c");
        assert_eq!(
            child.map(|child| child.parent.to_string()),
            Some("c".to_string())
        );
        assert_eq!(child.map(|child| child.entries.len()), Some(0));
    }

    #[test]
    fn an_unknown_state_keeps_the_error_of_the_last_end() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "idle", "stopReason": "error", "error": {"code": 1, "message": "first"}}})),
            start(),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "paused"}})),
            start(),
        );
        let child = children.get("c");
        assert_eq!(child.map(|child| child.state), Some(ChildState::Unknown));
        assert_eq!(
            child.and_then(|child| child.error.clone()).as_deref(),
            Some("first")
        );
    }
}
