//! The subagents Claude Code and Codex run as child sessions, as ACP's
//! subagents RFD describes them: `subagent_update` announces a child on its
//! parent, `session_message` carries the task and the answer between them, and
//! the child's own updates carry its session id.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2225 lines")
)]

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
    AgentThread, OptionCategory, PendingPermission, ToolEntry, new_tool, text_of, thread_options,
    tool_from_call, update_tool,
};
use crate::harness::Harness;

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
    /// The name of the model it runs on, when the agent says.
    pub model: Option<SharedString>,
    pub effort: Option<SharedString>,
    /// What its parent asked of it.
    pub task: Option<String>,
    /// What it reported back to its parent.
    pub answer: Option<String>,
    pub entries: Vec<ChildEntry>,
    pub started: Instant,
    pub duration: Option<Duration>,
    pub timed: bool,
    /// Which of the agent's messages the last thought chunk belonged to.
    pub thought_message_id: Option<String>,
}

/// Adds a chunk to a thought. Codex starts each heading in bold, and leaves out the blank line
/// between two of its reasoning items, and in a replay also between the headings of one.
pub(super) fn append_thought(thought: &mut String, chunk: &str, is_new_item: bool) {
    let headings_meet = thought.ends_with("**") && chunk.starts_with("**");
    if (is_new_item || headings_meet) && !thought.ends_with("\n\n") && !chunk.starts_with('\n') {
        thought.push_str("\n\n");
    }
    thought.push_str(chunk);
}

impl ChildSession {
    fn new(id: SharedString, parent: SharedString, now: Instant) -> Self {
        Self {
            id,
            parent,
            thought_message_id: None,
            title: None,
            description: None,
            state: ChildState::Running,
            stop_reason: None,
            error: None,
            cwd: None,
            can_cancel: false,
            model: None,
            effort: None,
            task: None,
            answer: None,
            entries: Vec::new(),
            started: now,
            duration: None,
            timed: true,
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
        let tool = self.entries.iter_mut().find_map(|entry| match entry {
            ChildEntry::Tool(tool) if tool.id == id => Some(tool),
            _ => None,
        })?;
        tool.forget_readings();
        Some(tool)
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
                if was_running && self.timed {
                    self.duration = Some(now.saturating_duration_since(self.started));
                }
                self.can_cancel = false;
            }
            ChildState::Running if !was_running => {
                self.started = now;
                self.duration = None;
                self.timed = true;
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
    /// The sessions Flint, not the agent, says were cancelled.
    presumed_cancelled: HashSet<SharedString>,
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

    /// Lets `update` change each tool, and say whether it did. Returns the
    /// sessions whose tools changed.
    pub(super) fn update_tools(
        &mut self,
        mut update: impl FnMut(&mut ToolEntry) -> bool,
    ) -> Vec<SharedString> {
        let mut changed = Vec::new();
        for session in &mut self.sessions {
            let mut has_changed = false;
            for entry in &mut session.entries {
                if let ChildEntry::Tool(tool) = entry
                    && update(tool)
                {
                    tool.forget_readings();
                    has_changed = true;
                }
            }
            if has_changed {
                changed.push(session.id.clone());
            }
        }
        changed
    }

    /// The session `id`, the one that started it, and so on.
    pub(super) fn with_ancestors<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a str> {
        // An agent may name sessions as each other's parents.
        std::iter::successors(Some(id), |id| Some(self.get(id)?.parent.as_ref()))
            .take(self.sessions.len() + 1)
    }

    #[cfg(test)]
    pub(in crate::thread) fn clear(&mut self) {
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
        if was_running && child.timed {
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
            self.presumed_cancelled.remove(&id);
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
        let presumed_cancelled = self.presumed_cancelled.remove(session);
        let Some(child) = self.get_mut(session) else {
            return false;
        };
        let shows_work = matches!(
            update,
            SessionUpdate::AgentMessageChunk(_)
                | SessionUpdate::AgentThoughtChunk(_)
                | SessionUpdate::ToolCall(_)
                | SessionUpdate::ToolCallUpdate(_)
        );
        if shows_work && presumed_cancelled {
            child.state = ChildState::Running;
            child.stop_reason = None;
            child.duration = None;
        }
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
                    let item = chunk.message_id.map(|id| id.0.to_string());
                    let is_new_item = item.is_some() && item != child.thought_message_id;
                    child.thought_message_id = item;
                    match child.entries.last_mut() {
                        Some(ChildEntry::Thought(thought)) => {
                            append_thought(thought, &text, is_new_item)
                        }
                        _ => child.entries.push(ChildEntry::Thought(text)),
                    }
                }
            }
            SessionUpdate::ToolCall(tool_call) => {
                let id = tool_call.tool_call_id.0.to_string();
                let entry = tool_from_call(tool_call, child.tools().find(|tool| tool.id == id));
                match child.tool_mut(&id) {
                    Some(existing) => *existing = entry,
                    None => child.entries.push(ChildEntry::Tool(entry)),
                }
            }
            SessionUpdate::ToolCallUpdate(update) => apply_tool_update(child, &update),
            // Each update holds everything the agent knows of the child.
            SessionUpdate::ConfigOptionUpdate(update) => {
                let options = thread_options(&update.config_options, None);
                let of = |category| options.iter().find(|option| option.category == category);
                child.model = of(OptionCategory::Model).map(|option| {
                    option
                        .choices
                        .iter()
                        .find(|choice| choice.value == option.current)
                        .map_or_else(|| option.current.clone(), |choice| choice.name.clone())
                });
                child.effort = of(OptionCategory::Thinking).map(|option| option.current.clone());
            }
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

    /// Returns the sessions this changed.
    pub(super) fn cancel_open_tools(&mut self) -> Vec<SharedString> {
        self.update_tools(|tool| !tool.background && tool.cancel_if_open())
    }

    /// Ends the subagents of a turn the user stopped. Agents say so
    /// themselves, except for those they lost track of; one that goes on in
    /// the background is running again with its next word. Returns the sessions
    /// this changed.
    pub(super) fn cancel_running(&mut self, now: Instant) -> Vec<SharedString> {
        let mut changed = Vec::new();
        for child in &mut self.sessions {
            if child.is_running() {
                changed.push(child.id.clone());
                child.state = ChildState::Idle;
                child.stop_reason = Some("cancelled".into());
                child.duration = child
                    .timed
                    .then(|| now.saturating_duration_since(child.started));
                self.presumed_cancelled.insert(child.id.clone());
            }
        }
        changed
    }

    /// Returns the sessions this changed.
    fn cancel_open_tools_of_cancelled(&mut self) -> Vec<SharedString> {
        let mut changed = Vec::new();
        for child in &mut self.sessions {
            if !child.cancelled() {
                continue;
            }
            let mut has_changed = false;
            for entry in &mut child.entries {
                if let ChildEntry::Tool(tool) = entry
                    && !tool.background
                    && tool.cancel_if_open()
                {
                    tool.forget_readings();
                    has_changed = true;
                }
            }
            if has_changed {
                changed.push(child.id.clone());
            }
        }
        changed
    }

    pub(super) fn forget_times(&mut self) -> Vec<SharedString> {
        self.sessions
            .iter_mut()
            .map(|child| {
                child.timed = false;
                child.duration = None;
                child.id.clone()
            })
            .collect()
    }

    /// Ends what still runs when the agent stops: nothing will report it.
    /// Returns the sessions this changed.
    pub fn stop_all(&mut self) -> Vec<SharedString> {
        let mut changed = self.update_tools(ToolEntry::cancel_if_open);
        for child in &mut self.sessions {
            if child.is_running() {
                child.state = ChildState::Unknown;
                child.can_cancel = false;
                changed.push(child.id.clone());
            }
        }
        changed
    }
}

/// The sessions a message goes between, as far as it names them.
pub(super) fn ends_of(message: &schema::SessionMessage) -> impl Iterator<Item = SharedString> {
    [&message.sender_session_id, &message.recipient_session_id]
        .into_iter()
        .filter_map(|id| match id {
            MaybeUndefined::Value(id) => Some(SharedString::from(id.0.to_string())),
            _ => None,
        })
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
        Some(tool) => {
            update_tool(tool, update);
        }
        None => {
            let mut tool = new_tool(update);
            update_tool(&mut tool, update);
            child.entries.push(ChildEntry::Tool(tool));
        }
    }
}

impl AgentThread {
    /// Claude Code's interrupt spares the subagents in the background, and the
    /// adapter says which ones it stopped. The other agents leave that to us.
    fn agent_says_which_subagents_stopped(&self) -> bool {
        match self.harness {
            Harness::ClaudeCode => true,
            Harness::Codex | Harness::Omp | Harness::KiroCli => false,
        }
    }

    pub(super) fn cancel_child_tools_of_turn(&mut self) {
        if !self.agent_says_which_subagents_stopped() {
            let children = self.children.cancel_open_tools();
            self.note_child_updates(children);
        }
    }

    pub(super) fn cancel_children_of_turn(&mut self, now: Instant) {
        if !self.agent_says_which_subagents_stopped() {
            let children = self.children.cancel_running(now);
            self.note_child_updates(children);
        }
    }

    /// Closes what a subagent the agent reports as cancelled left open.
    pub(super) fn close_tools_of_stopped_subagents(&mut self) {
        if self.agent_says_which_subagents_stopped() {
            let children = self.children.cancel_open_tools_of_cancelled();
            self.note_child_updates(children);
        }
    }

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
    fn thoughts_of_a_child_stay_apart() {
        let mut children = with_child("c");
        for (item, text) in [
            ("rs_1", "**Identifying ambiguity**"),
            ("rs_1", "**Confirming the plan**"),
            ("rs_2", "Planning "),
            ("rs_2", "verification"),
        ] {
            let chunk = json!({"sessionUpdate": "agent_thought_chunk", "messageId": item,
                "content": {"type": "text", "text": text}});
            assert!(children.apply("c", update(chunk), start()));
        }
        let entries = &children.get("c").unwrap().entries;
        assert!(
            matches!(
                entries.as_slice(),
                [ChildEntry::Thought(thought)] if thought
                    == "**Identifying ambiguity**\n\n**Confirming the plan**\n\nPlanning verification"
            ),
            "{entries:?}"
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
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "H"}}),
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ello"}}),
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
    fn a_child_duration_runs_from_its_start_to_going_idle() {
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

    macro_rules! child_ext_flags {
        ($name:ident, $state:expr, $reason:expr, $running:expr, $failed:expr, $cancelled:expr) => {
            #[test]
            fn $name() {
                let child = child_session($state, $reason);
                assert_eq!(child.is_running(), $running);
                assert_eq!(child.failed(), $failed);
                assert_eq!(child.cancelled(), $cancelled);
            }
        };
    }

    child_ext_flags!(
        child_ext_flags_running_none,
        ChildState::Running,
        None,
        true,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_running_error,
        ChildState::Running,
        Some("error"),
        true,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_running_cancelled,
        ChildState::Running,
        Some("cancelled"),
        true,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_needs_input_none,
        ChildState::NeedsInput,
        None,
        true,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_needs_input_error,
        ChildState::NeedsInput,
        Some("error"),
        true,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_needs_input_cancelled,
        ChildState::NeedsInput,
        Some("cancelled"),
        true,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_idle_none,
        ChildState::Idle,
        None,
        false,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_idle_end_turn,
        ChildState::Idle,
        Some("end_turn"),
        false,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_idle_error,
        ChildState::Idle,
        Some("error"),
        false,
        true,
        false
    );
    child_ext_flags!(
        child_ext_flags_idle_cancelled,
        ChildState::Idle,
        Some("cancelled"),
        false,
        false,
        true
    );
    child_ext_flags!(
        child_ext_flags_idle_error_cancelled,
        ChildState::Idle,
        Some("error cancelled"),
        false,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_unknown_none,
        ChildState::Unknown,
        None,
        false,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_unknown_error,
        ChildState::Unknown,
        Some("error"),
        false,
        false,
        false
    );
    child_ext_flags!(
        child_ext_flags_unknown_cancelled,
        ChildState::Unknown,
        Some("cancelled"),
        false,
        false,
        false
    );

    #[test]
    fn child_ext_label_falls_back_to_role_then_default() {
        let mut child = ChildSession::new("c".into(), "p".into(), start());
        assert_eq!(child.label().as_ref(), "Subagent");
        child.description = Some("general-purpose".into());
        assert_eq!(child.label().as_ref(), "general-purpose");
        child.title = Some("Fix tests".into());
        assert_eq!(child.label().as_ref(), "Fix tests");
    }

    #[test]
    fn child_ext_label_keeps_empty_title_over_role() {
        let mut child = ChildSession::new("c".into(), "p".into(), start());
        child.description = Some("role".into());
        child.title = Some("".into());
        assert_eq!(child.label().as_ref(), "");
    }

    #[test]
    fn child_ext_label_keeps_unicode_title() {
        let mut child = ChildSession::new("c".into(), "p".into(), start());
        child.title = Some("Искать ошибки 🔍".into());
        assert_eq!(child.label().as_ref(), "Искать ошибки 🔍");
    }

    #[test]
    fn child_ext_new_child_has_no_task_answer_or_duration() {
        let child = ChildSession::new("c".into(), "p".into(), start());
        assert_eq!(child.task, None);
        assert_eq!(child.answer, None);
        assert_eq!(child.duration, None);
        assert_eq!(child.stop_reason, None);
        assert_eq!(child.error, None);
        assert_eq!(child.cwd, None);
        assert!(!child.can_cancel);
        assert_eq!(child.started, start());
        assert!(child.entries.is_empty());
    }

    #[test]
    fn child_ext_tools_only_counts_tool_entries() {
        let mut children = with_child("c");
        for frame in [
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}}),
            json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "One", "status": "in_progress"}),
            json!({"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "Two", "status": "in_progress"}),
            json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hm"}}),
        ] {
            assert!(children.apply("c", update(frame), start()));
        }
        let child = children.get("c").unwrap();
        assert_eq!(child.tool_count(), 2);
        assert_eq!(
            child
                .tools()
                .map(|tool| tool.id.to_string())
                .collect::<Vec<_>>(),
            ["t1", "t2"]
        );
    }

    #[test]
    fn child_ext_tool_mut_updates_the_matching_tool_only() {
        let mut children = with_child("c");
        children.apply("c", update(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "One", "status": "in_progress"})), start());
        children.apply("c", update(json!({"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "Two", "status": "in_progress"})), start());
        let child = children.get_mut("c").unwrap();
        child.tool_mut("t2").unwrap().title = "Renamed".into();
        assert_eq!(child.tools().next().unwrap().title.as_ref(), "One");
        assert_eq!(child.tools().nth(1).unwrap().title.as_ref(), "Renamed");
        assert!(child.tool_mut("missing").is_none());
    }

    #[test]
    fn child_ext_session_of_tool_finds_the_owning_child() {
        let mut children = with_child("one");
        children.announce("parent", subagent(json!({"sessionId": "two"})), start());
        children.apply("two", update(json!({"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "Two", "status": "in_progress"})), start());
        assert_eq!(children.session_of_tool("t2").as_deref(), Some("two"));
        assert_eq!(children.session_of_tool("missing"), None);
        assert!(!children.contains("missing"));
        assert_eq!(children.iter().count(), 2);
    }

    #[test]
    fn child_ext_update_tools_reaches_every_child() {
        let mut children = with_child("one");
        children.announce("parent", subagent(json!({"sessionId": "two"})), start());
        children.apply("one", update(json!({"sessionUpdate": "tool_call", "toolCallId": "a", "title": "A", "status": "in_progress"})), start());
        children.apply("two", update(json!({"sessionUpdate": "tool_call", "toolCallId": "b", "title": "B", "status": "in_progress"})), start());
        let changed = children.update_tools(|tool| {
            tool.status = schema::ToolCallStatus::Completed;
            true
        });
        assert_eq!(changed, ["one", "two"]);
        for child in children.iter() {
            assert!(
                child
                    .tools()
                    .all(|tool| tool.status == schema::ToolCallStatus::Completed)
            );
        }
    }

    #[test]
    fn child_ext_any_running_counts_needs_input() {
        let mut children = with_child("c");
        assert!(children.any_running());
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "requires_action"}})),
            start(),
        );
        assert!(children.any_running());
        children.stop_all();
        assert!(!children.any_running());
        assert_eq!(children.get("c").unwrap().state, ChildState::Unknown);
    }

    #[test]
    fn child_ext_stop_all_clears_cancel_on_waiting_child() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "requires_action"}, "capabilities": {"cancel": {}}})),
            start(),
        );
        assert!(children.get("c").unwrap().can_cancel);
        children.stop_all();
        let child = children.get("c").unwrap();
        assert_eq!(child.state, ChildState::Unknown);
        assert!(!child.can_cancel);
    }

    #[test]
    fn child_ext_upsert_kiro_child_creates_with_default_role() {
        let mut children = ChildSessions::default();
        assert!(children.upsert_kiro_child(
            "parent",
            "child".into(),
            Some("Researcher".into()),
            Some("Find files".into()),
            start()
        ));
        let child = children.get("child").unwrap();
        assert_eq!(child.parent.as_ref(), "parent");
        assert_eq!(child.title.as_deref(), Some("Researcher"));
        assert_eq!(child.description.as_deref(), Some("Subagent"));
        assert_eq!(child.task.as_deref(), Some("Find files"));
        assert!(!child.can_cancel);
        assert_eq!(child.label().as_ref(), "Researcher");
    }

    #[test]
    fn child_ext_upsert_kiro_child_links_under_parent_once() {
        let mut children = with_child("parent");
        assert!(children.upsert_kiro_child("parent", "kid".into(), None, None, start()));
        assert!(!children.upsert_kiro_child("parent", "kid".into(), None, None, start()));
        assert_eq!(
            children.get("parent").unwrap().entries,
            [ChildEntry::Child("kid".into())]
        );
    }

    #[test]
    fn child_ext_upsert_kiro_child_ignores_blank_name_and_task() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child(
            "parent",
            "c".into(),
            Some("First".into()),
            Some("Task".into()),
            start(),
        );
        assert!(!children.upsert_kiro_child(
            "parent",
            "c".into(),
            Some("  ".into()),
            Some("   ".into()),
            start()
        ));
        children.upsert_kiro_child(
            "parent",
            "c".into(),
            Some("Second".into()),
            Some("Other task".into()),
            start(),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.title.as_deref(), Some("Second"));
        assert_eq!(child.task.as_deref(), Some("Task"));
    }

    #[test]
    fn child_ext_upsert_kiro_child_self_does_not_add_child_entry() {
        let mut children = ChildSessions::default();
        assert!(children.upsert_kiro_child("c", "c".into(), None, None, start()));
        assert!(children.get("c").unwrap().entries.is_empty());
        assert_eq!(children.get("c").unwrap().parent.as_ref(), "c");
    }

    #[test]
    fn child_ext_upsert_kiro_child_parent_unknown_still_creates_child() {
        let mut children = ChildSessions::default();
        assert!(children.upsert_kiro_child("ghost", "c".into(), None, None, start()));
        assert!(children.contains("c"));
        assert!(!children.contains("ghost"));
    }

    #[test]
    fn child_ext_upsert_kiro_child_disables_cancel_even_if_enabled() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child("parent", "c".into(), None, None, start());
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "capabilities": {"cancel": {}}})),
            start(),
        );
        assert!(children.get("c").unwrap().can_cancel);
        children.upsert_kiro_child("parent", "c".into(), None, None, seconds_later(1));
        assert!(!children.get("c").unwrap().can_cancel);
    }

    #[test]
    fn child_ext_finish_kiro_child_unknown_is_false() {
        let mut children = ChildSessions::default();
        assert!(!children.finish_kiro_child(
            "missing",
            Some("a".into()),
            None,
            "end_turn",
            start()
        ));
    }

    #[test]
    fn child_ext_finish_kiro_child_records_answer_error_and_duration() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child("parent", "c".into(), None, None, seconds_later(10));
        assert!(children.finish_kiro_child(
            "c",
            Some("done".into()),
            Some("warn".into()),
            "end_turn",
            seconds_later(17)
        ));
        let child = children.get("c").unwrap();
        assert_eq!(child.state, ChildState::Idle);
        assert_eq!(child.answer.as_deref(), Some("done"));
        assert_eq!(child.error.as_deref(), Some("warn"));
        assert_eq!(child.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(child.duration, Some(Duration::from_secs(7)));
        assert!(!child.can_cancel);
        assert!(!child.failed() && !child.cancelled());
    }

    #[test]
    fn child_ext_finish_kiro_child_error_reason_marks_failed() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child("parent", "c".into(), None, None, start());
        children.finish_kiro_child("c", None, Some("bad".into()), "error", start());
        let child = children.get("c").unwrap();
        assert!(child.failed());
        assert_eq!(child.error.as_deref(), Some("bad"));
        assert_eq!(child.duration, Some(Duration::ZERO));
    }

    #[test]
    fn child_ext_finish_kiro_child_keeps_existing_answer_when_none() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child("parent", "c".into(), None, None, start());
        children.finish_kiro_child("c", Some("first".into()), None, "end_turn", start());
        children.finish_kiro_child("c", None, Some("err".into()), "error", seconds_later(5));
        let child = children.get("c").unwrap();
        assert_eq!(child.answer.as_deref(), Some("first"));
        assert_eq!(child.error.as_deref(), Some("err"));
    }

    #[test]
    fn child_ext_finish_kiro_child_keeps_first_duration() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child("parent", "c".into(), None, None, start());
        children.finish_kiro_child("c", None, None, "end_turn", seconds_later(3));
        children.finish_kiro_child("c", None, None, "end_turn", seconds_later(30));
        assert_eq!(
            children.get("c").unwrap().duration,
            Some(Duration::from_secs(3))
        );
    }

    #[test]
    fn child_ext_finish_kiro_child_backwards_clock_is_zero() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child("parent", "c".into(), None, None, seconds_later(10));
        children.finish_kiro_child("c", None, None, "end_turn", start());
        assert_eq!(children.get("c").unwrap().duration, Some(Duration::ZERO));
    }

    #[test]
    fn child_ext_announce_state_null_keeps_current_state() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "requires_action"}})),
            start(),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": null})),
            start(),
        );
        assert_eq!(children.get("c").unwrap().state, ChildState::NeedsInput);
    }

    #[test]
    fn child_ext_announce_error_string_is_kept() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "idle", "stopReason": "error", "error": {"code": -32603, "message": " boom "}}})),
            start(),
        );
        let child = children.get("c").unwrap();
        assert!(child.failed());
        assert_eq!(child.error.as_deref(), Some("boom"));
    }

    #[test]
    fn child_ext_announce_stop_reason_and_error_objects_read_message() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {
                "state": "idle",
                "stopReason": "error",
                "error": {"code": 1, "message": "  oops  "}
            }})),
            start(),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.stop_reason.as_deref(), Some("error"));
        assert_eq!(child.error.as_deref(), Some("oops"));
        assert!(child.failed());
    }

    #[test]
    fn child_ext_announce_blank_error_is_none() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "idle", "stopReason": "error", "error": {"code": 1, "message": "   "}}})),
            start(),
        );
        assert_eq!(children.get("c").unwrap().error, None);
    }

    #[test]
    fn child_ext_waiting_to_running_keeps_started_time() {
        let mut children = ChildSessions::default();
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c"})),
            seconds_later(2),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "requires_action"}})),
            seconds_later(10),
        );
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "running"}})),
            seconds_later(11),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.state, ChildState::Running);
        assert_eq!(child.started, seconds_later(2));
        assert_eq!(child.duration, None);
    }

    #[test]
    fn child_ext_unknown_state_has_no_duration() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "lost"}})),
            seconds_later(5),
        );
        let child = children.get("c").unwrap();
        assert_eq!(child.state, ChildState::Unknown);
        assert_eq!(child.duration, None);
    }

    #[test]
    fn child_ext_message_with_multiple_texts_joins_lines() {
        let mut children = with_child("c");
        assert!(children.message(
            "parent",
            &message(json!({"messageId": "m", "senderSessionId": "parent", "recipientSessionId": "c", "content": [
                {"type": "text", "text": "line one"},
                {"type": "text", "text": "line two"}
            ]}))
        ));
        assert_eq!(
            children.get("c").unwrap().task.as_deref(),
            Some("line one\nline two")
        );
    }

    #[test]
    fn child_ext_message_with_only_images_is_empty() {
        let mut children = with_child("c");
        assert!(children.message(
            "parent",
            &message(json!({"messageId": "m", "senderSessionId": "parent", "recipientSessionId": "c", "content": [
                {"type": "image", "data": "AA==", "mimeType": "image/png"}
            ]}))
        ));
        assert_eq!(children.get("c").unwrap().task, None);
        assert!(children.get("c").unwrap().entries.is_empty());
    }

    #[test]
    fn child_ext_message_from_child_with_image_keeps_last_answer() {
        let mut children = with_child("c");
        children.message(
            "c",
            &message(json!({"messageId": "a", "content": text("42")})),
        );
        children.message(
            "c",
            &message(json!({"messageId": "b", "content": [
                {"type": "image", "data": "AA==", "mimeType": "image/png"}
            ]})),
        );
        assert_eq!(children.get("c").unwrap().answer.as_deref(), Some("42"));
    }

    #[test]
    fn child_ext_message_reported_on_parent_without_sender_uses_session() {
        let mut children = with_child("c");
        assert!(children.message(
            "parent",
            &message(json!({"messageId": "m", "recipientSessionId": "c", "content": text("task")}))
        ));
        assert_eq!(children.get("c").unwrap().task.as_deref(), Some("task"));
    }

    #[test]
    fn child_ext_message_deduplicated_by_recipient_message_id() {
        let mut children = with_child("c");
        assert!(children.message(
            "parent",
            &message(json!({"messageId": "m1", "recipientMessageId": "r1", "senderSessionId": "parent", "recipientSessionId": "c", "content": text("first")}))
        ));
        assert!(children.message(
            "c",
            &message(json!({"messageId": "r1", "senderSessionId": "c", "recipientSessionId": "parent", "content": text("second")}))
        ));
        assert_eq!(children.get("c").unwrap().task.as_deref(), Some("first"));
        assert_eq!(children.get("c").unwrap().answer, None);
    }

    #[test]
    fn child_ext_message_deduplicated_across_both_ends() {
        let mut children = with_child("c");
        assert!(children.message(
            "c",
            &message(json!({"messageId": "m1", "senderSessionId": "c", "senderMessageId": "p1", "content": text("answer")}))
        ));
        assert!(children.message(
            "parent",
            &message(json!({"messageId": "p1", "senderSessionId": "parent", "recipientSessionId": "c", "content": text("task")}))
        ));
        assert_eq!(children.get("c").unwrap().answer.as_deref(), Some("answer"));
        assert_eq!(children.get("c").unwrap().task, None);
    }

    #[test]
    fn child_ext_message_without_recipient_id_from_child_without_content() {
        let mut children = with_child("c");
        assert!(children.message(
            "c",
            &message(json!({"messageId": "m", "senderSessionId": "c", "content": []}))
        ));
        assert_eq!(children.get("c").unwrap().answer, None);
    }

    #[test]
    fn child_ext_apply_message_routes_to_child() {
        let mut children = with_child("c");
        let update = update(json!({"sessionUpdate": "session_message",
            "messageId": "m",
            "senderSessionId": "parent",
            "recipientSessionId": "c",
            "content": text("from apply")
        }));
        assert!(children.apply("parent", update, start()));
        assert_eq!(
            children.get("c").unwrap().task.as_deref(),
            Some("from apply")
        );
    }

    #[test]
    fn child_ext_apply_message_for_stranger_is_false() {
        let mut children = with_child("c");
        let update = update(json!({"sessionUpdate": "session_message",
            "messageId": "m",
            "senderSessionId": "stranger",
            "recipientSessionId": "someone",
            "content": text("hello")
        }));
        assert!(!children.apply("stranger", update, start()));
    }

    #[test]
    fn child_ext_apply_tool_update_fills_fields() {
        let mut children = with_child("c");
        assert!(children.apply(
            "c",
            update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "t",
                "title": "Shell",
                "kind": "execute",
                "status": "in_progress",
                "rawInput": {"command": "ls"},
                "rawOutput": {"stdout": "a"},
                "_meta": {"claudeCode": {"toolName": "Bash"}}
            })),
            start()
        ));
        let child = children.get("c").unwrap();
        let tool = child.tools().next().unwrap();
        assert_eq!(tool.title.as_ref(), "Shell");
        assert_eq!(tool.kind, schema::ToolKind::Execute);
        assert_eq!(tool.status, schema::ToolCallStatus::InProgress);
        assert_eq!(tool.raw_input, Some(json!({"command": "ls"})));
        assert_eq!(tool.raw_output, Some(json!({"stdout": "a"})));
        assert_eq!(tool.tool_name.as_deref(), Some("Bash"));
    }

    #[test]
    fn child_ext_apply_tool_call_records_locations_and_diff() {
        let mut children = with_child("c");
        assert!(children.apply(
            "c",
            update(json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "t",
                "title": "Edit",
                "kind": "edit",
                "status": "completed",
                "locations": [{"path": "file:///code/app/a.rs"}],
                "content": [{"type": "diff", "path": "file:///code/app/a.rs", "oldText": "a\n", "newText": "b\nc\n"}]
            })),
            start()
        ));
        let tool = children.get("c").unwrap().tools().next().unwrap();
        assert_eq!(tool.paths, [std::path::PathBuf::from("/code/app/a.rs")]);
        assert_eq!(tool.diffs.len(), 1);
        assert_eq!(tool.diffs[0].path(), std::path::Path::new("/code/app/a.rs"));
        assert_eq!(tool.diffs[0].state, crate::thread::DiffState::Pending);
        let diff = crate::thread::ComputedDiff::computed(tool.diffs[0].file.clone());
        assert_eq!((diff.added, diff.removed), (2, 1));
    }

    #[test]
    fn child_ext_apply_tool_update_with_output_sets_output() {
        let mut children = with_child("c");
        children.apply(
            "c",
            update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "t",
                "status": "completed",
                "content": [{"type": "content", "content": {"type": "text", "text": "done"}}]
            })),
            start(),
        );
        let tool = children.get("c").unwrap().tools().next().unwrap();
        assert_eq!(tool.output.as_deref(), Some("done"));
        assert_eq!(tool.status, schema::ToolCallStatus::Completed);
    }

    #[test]
    fn child_ext_apply_imageless_message_chunk_is_ignored() {
        let mut children = with_child("c");
        assert!(children.apply(
            "c",
            update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "image", "data": "AA==", "mimeType": "image/png"}})),
            start()
        ));
        assert!(children.get("c").unwrap().entries.is_empty());
    }

    #[test]
    fn child_ext_apply_other_updates_of_known_child_return_true() {
        let mut children = with_child("c");
        for frame in [
            json!({"sessionUpdate": "plan", "entries": []}),
            json!({"sessionUpdate": "usage_update", "used": 10, "size": 100}),
            json!({"sessionUpdate": "available_commands_update", "availableCommands": []}),
        ] {
            assert!(children.apply("c", update(frame), start()));
        }
        assert!(children.get("c").unwrap().entries.is_empty());
    }

    #[test]
    fn child_ext_apply_session_info_null_title_keeps_title() {
        let mut children = with_child("c");
        children.apply(
            "c",
            update(json!({"sessionUpdate": "session_info_update", "title": "Kept"})),
            start(),
        );
        children.apply(
            "c",
            update(json!({"sessionUpdate": "session_info_update", "title": null})),
            start(),
        );
        assert_eq!(children.get("c").unwrap().title.as_deref(), Some("Kept"));
    }

    #[test]
    fn child_ext_apply_subagent_update_requires_known_parent() {
        let mut children = ChildSessions::default();
        assert!(!children.apply(
            "missing",
            update(json!({"sessionUpdate": "subagent_update", "sessionId": "kid"})),
            start()
        ));
        assert!(!children.contains("kid"));
        children.announce("parent", subagent(json!({"sessionId": "c"})), start());
        assert!(children.apply(
            "c",
            update(json!({"sessionUpdate": "subagent_update", "sessionId": "kid"})),
            start()
        ));
        assert!(children.contains("kid"));
    }

    #[test]
    fn child_ext_message_after_clear_is_seen_again() {
        let mut children = with_child("c");
        let message = message(
            json!({"messageId": "m", "senderSessionId": "parent", "recipientSessionId": "c", "content": text("task")}),
        );
        assert!(children.message("parent", &message));
        assert!(children.message("parent", &message));
        children.clear();
        children.announce("parent", subagent(json!({"sessionId": "c"})), start());
        assert!(children.message("parent", &message));
        assert_eq!(children.get("c").unwrap().task.as_deref(), Some("task"));
    }

    #[test]
    fn child_ext_upsert_kiro_child_after_finish_is_not_running() {
        let mut children = ChildSessions::default();
        children.upsert_kiro_child("parent", "c".into(), None, None, start());
        children.finish_kiro_child("c", Some("ok".into()), None, "end_turn", seconds_later(1));
        assert!(!children.any_running());
        assert_eq!(children.get("c").unwrap().state, ChildState::Idle);
    }

    #[test]
    fn child_ext_announce_clears_error_when_running_again() {
        let mut children = with_child("c");
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "idle", "stopReason": "error", "error": "bad"}})),
            start(),
        );
        assert!(children.get("c").unwrap().failed());
        children.announce(
            "parent",
            subagent(json!({"sessionId": "c", "state": {"state": "running"}})),
            seconds_later(2),
        );
        let child = children.get("c").unwrap();
        assert!(child.is_running());
        assert_eq!(child.error, None);
        assert_eq!(child.stop_reason, None);
        assert_eq!(child.duration, None);
    }

    #[test]
    fn child_ext_session_ids_are_shared_strings() {
        let mut children = with_child("c");
        children.announce("parent", subagent(json!({"sessionId": "c"})), start());
        let child = children.get("c").unwrap();
        assert_eq!(child.id.as_ref(), "c");
        assert_eq!(children.iter().count(), 1);
    }
}
