//! Everything Kiro's V3 server tells its client beyond the protocol,
//! for the session the thread shows now.

use std::collections::HashMap;

use gpui::SharedString;

use agent_client_protocol_schema::v1 as schema;

use super::{
    CliHandle, ContextBreakdown, ContextRule, Credits, ExternalUrl, Hook, KiroTab, KnowledgeEntry,
    McpServer, SlashCommand, SteeringDocument, ToolTag, checkpoints, commands,
};

/// Everything Kiro's V3 server tells its client beyond the protocol.
#[derive(Debug, Default)]
pub struct KiroState {
    /// Whether `session/fork` takes the message to fork at.
    pub can_rewind: bool,
    /// The extension methods Kiro lists in `initialize`, if it does.
    pub(super) extension_methods: Option<std::collections::HashSet<String>>,
    pub mcp_servers: Vec<McpServer>,
    pub tool_tags: Vec<ToolTag>,
    pub steering: Vec<SteeringDocument>,
    pub hooks: Vec<Hook>,
    pub powers: Vec<SharedString>,
    pub sandbox: Option<(SharedString, Option<SharedString>)>,
    pub enterprise: bool,
    pub breakdown: Option<ContextBreakdown>,
    pub context_rules: Vec<ContextRule>,
    pub session_credits: Vec<Credits>,
    pub last_turn_credits: Vec<Credits>,
    /// What Kiro listed last, or why it could not. `None` until it answers.
    pub knowledge: Option<Result<Vec<KnowledgeEntry>, SharedString>>,
    pub prompts: Vec<SlashCommand>,
    /// Whether a model of Kiro's decides what no permission rule settles. Kiro takes the preset
    /// where it has that turned off, too, and says so in its stores.
    pub approves_for_me: bool,
    pub(super) granted_presets: &'static [&'static str],
    pub subtask_tools: HashMap<SharedString, SharedString>,
    /// Kiro's own tool calls, which are not part of the conversation.
    pub(super) hidden_tools: std::collections::HashSet<SharedString>,
    pub external_urls: Vec<ExternalUrl>,
    /// Kiro's id of each user message, by the transcript entry that shows
    /// it, so a turn can be rewound to.
    pub(super) message_ids: Vec<(usize, SharedString)>,
    /// Messages waiting to join the running turn.
    pub queued_steering: Vec<(SharedString, SharedString)>,
    pub(super) steering_messages: Vec<super::SteeringMessage>,
    pub(super) visible_tail: String,
    pub(super) permission_presets: Vec<(SharedString, SharedString)>,
    pub(super) turn_error_shown: bool,
    pub(super) turn_usage: Option<schema::Usage>,
    /// The panel tab a command asked the view to show.
    pub requested_tab: Option<KiroTab>,
    pub compacting: bool,
    pub cli: Option<CliHandle>,
    pub merge: Option<commands::Merge>,
    /// When Kiro says each replayed user message was sent, by its entry.
    pub(super) user_timestamps: Vec<(usize, SharedString)>,
    pub jobs: Vec<commands::Job>,
    /// Whether the user's settings start checkpoints in git repositories.
    pub checkpoints_on_start: bool,
    pub checkpoints: Option<checkpoints::Checkpoints>,
    /// The checkpoints of the session being switched away from, until the
    /// switch settles.
    pub(super) previous_checkpoints: Option<checkpoints::Checkpoints>,
    /// Whether the switch under way is a restore that keeps them.
    pub(super) keep_checkpoints: bool,
    /// Files a command asked the view to open in the editor.
    pub requested_files: Vec<std::path::PathBuf>,
}
