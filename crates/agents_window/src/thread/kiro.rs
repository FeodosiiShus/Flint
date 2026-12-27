//! Kiro CLI's V3 agent, as `kiro-cli acp --agent-engine=v3` serves it.
//!
//! The V3 server leaves the terminal's slash commands to its client: each one
//! is a typed extension method (`_kiro/session/compact`, `_kiro/knowledge`,
//! …), an advertised config option (model, effort, autopilot), a mode (the
//! agents), or a standard session method (`session/fork` for `/rewind`,
//! `session/list` and `session/load` for `/chat`). Its state arrives as
//! `_kiro/…` snapshots (MCP servers, tools, hooks, steering, sandbox) and as
//! `session_info_update`s whose `_meta.kiro.kind` says what they carry
//! (context use, credits, compaction, steering, errors). This module does what
//! Kiro's own terminal client does with all of them, as its `tui.js` shows.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3736 lines")
)]

use std::{collections::HashMap, path::Path, time::Duration};

use agent_client_protocol_schema::v1 as schema;
use anyhow::{Context as _, Result, anyhow};
use futures::StreamExt as _;
use gpui::{Context, SharedString, Task};
use serde_json::{Map, Value, json};
use util::ResultExt as _;

use super::{
    AgentThread, ComputedDiff, OptionCategory, OptionChoice, SessionChange, SlashCommand,
    ThreadEntry, ThreadEvent, ThreadOption, ToolEntry, ToolFailure,
    activity::{Loading, LoadingEnd, SentMessage},
    elicitation::ElicitationResponse,
    message_queue::UserMessage,
};
use crate::{
    acp::{AgentCommand, AgentEvent, AgentEvents, AgentLauncher},
    harness::Harness,
};

/// Kiro's steering request: a message sent during a turn joins it. It keeps
/// its V2 name in V3, and V3 does not list it among its extension methods.
const STEER_METHOD: &str = "_session/steer";
const STEERING_MARKER_START: &str = "[STEERING ";
const LONGEST_STEERING_MARKER: usize = 4096;
const OPEN_URL_METHOD: &str = "_kiro/openExternalUrl";
const FORK_METHOD: &str = "session/fork";
const WRITE_FILE_TITLE: &str = "Write File";
const TURN_APPROVAL: &str = "turn_approval";
const REVIEW_TITLE: &str = "Review changes";
/// The sign-in Kiro lists when no one is logged in.
const KIRO_LOGIN: &str = "kiro-login";
/// The session option that lets Kiro run tools without asking.
pub(super) const AUTOPILOT_OPTION: &str = "autopilot";
/// Methods Kiro CLI 3.13.0 answers without listing them.
const UNLISTED_METHODS: &[&str] = &[
    "_kiro/account/getUsage",
    "_kiro/hooks/list",
    "_kiro/mcp/resetServer",
    "_kiro/mcp/identityProvider/signOut",
    "_kiro/powers/refresh",
];
/// The commands that are only a call of an extension method, with the one
/// they need first.
const COMMAND_METHODS: &[(&str, &str)] = &[
    ("code", "_kiro/codeIntelligence"),
    ("compact", "_kiro/session/compact"),
    ("context", "_kiro/session/context"),
    ("knowledge", "_kiro/knowledge"),
    ("memories", "_kiro/memory/list"),
    ("permissions", "_kiro/permissions/presets/list"),
    ("recap", "_kiro/session/recap"),
    ("rename", "_kiro/session/rename"),
    ("title", "_kiro/session/rename"),
    ("workflow", "_kiro/workflow/listRecipes"),
];
const SESSIONLESS_METHODS: &[&str] = &[
    "_kiro/permissions/presets/list",
    "_kiro/permissions/presets/stores",
    "_kiro/permissions/presets/add",
    "_kiro/permissions/presets/remove",
    "_kiro/mcp/identityProvider/signOut",
    "_kiro/configuration/set",
    "_kiro/workflow/listRecipes",
    "_kiro/workflow/list",
    "_kiro/workflow/new",
    "_kiro/workflow/invoke",
    "_kiro/workflow/inspect",
    "_kiro/workflow/pause",
    "_kiro/workflow/resume",
    "_kiro/workflow/retry",
    "_kiro/workflow/cancel",
];
/// Where `kiro-cli settings` keeps the settings its terminal sends to the
/// agent.
const SETTINGS_FILE: &str = ".kiro/settings/cli.json";
/// The agents Kiro's terminal offers in `/agent`; its other bundled agents
/// are reached through their own commands.
const TERMINAL_AGENTS: [&str; 3] = ["vibe", "plan", "spec"];
const DEFAULT_AGENT: &str = "vibe";
const AUTONOMOUS_AGENT: &str = "autonomous";
const PLAN_AGENT: &str = "plan";

/// The terminal's commands that work in the agents window, with the words
/// its own `/help` uses.
pub const COMMANDS: &[(&str, &str, Option<&str>)] = &[
    (
        "agent",
        "List, switch, create or edit agents",
        Some("[name | create <name> | edit [name] | swap <name> | set-default <name>]"),
    ),
    (
        "autonomous",
        "Turn autonomous mode on or off",
        Some("[on|off]"),
    ),
    (
        "chat",
        "Load a previous session, or start a new one",
        Some("[new [prompt] | save [--force] <path> | load <path> | <session-id>]"),
    ),
    (
        "checkpoint",
        "List, compare and restore the files of earlier turns",
        Some("[list | expand <tag> | diff <tag> [tag] | restore <tag> [--hard] | clean]"),
    ),
    (
        "clear",
        "Clear the conversation and start a fresh session",
        None,
    ),
    (
        "code",
        "Code intelligence status, initialization, codebase overview",
        Some("[status|init|summary]"),
    ),
    (
        "compact",
        "Compact conversation history to reduce context usage",
        Some("[instructions]"),
    ),
    (
        "context",
        "Show or manage context files",
        Some("add <path>, remove <path>, clear"),
    ),
    (
        "effort",
        "List or set the reasoning effort level",
        Some("[level]"),
    ),
    ("help", "Show available commands", None),
    ("hooks", "View configured hooks", None),
    (
        "knowledge",
        "Manage knowledge bases",
        Some("show, add <name> <path>, remove <name>, update <path>, clear"),
    ),
    (
        "jobs",
        "List, read and cancel background jobs",
        Some("[output <id> | cancel <id|all> | background]"),
    ),
    (
        "mcp",
        "Show MCP server status and sign in to servers",
        Some("[list | auth <server> | cancel-auth <server> | logout [server]]"),
    ),
    (
        "memories",
        "Manage repo-scoped memories from previous sessions",
        Some(
            "[list | show <id> | add <title>: <text> | edit <id> <text> | delete <id> | import <file> | export <file>]",
        ),
    ),
    (
        "model",
        "List or switch models",
        Some("[model | fallback [model|clear] | set-current-as-default]"),
    ),
    (
        "permissions",
        "Show or change how Kiro handles permissions",
        Some("[policies [ask-for-approval|approve-for-me] | add <preset> | remove <preset>]"),
    ),
    (
        "plan",
        "Switch to plan mode to break ideas into an implementation plan",
        Some("[prompt]"),
    ),
    (
        "powers",
        "Install or uninstall powers",
        Some("[install <name|path> | uninstall <name>]"),
    ),
    ("prompts", "Select or list available prompts", None),
    ("recap", "Summarize the session so far", None),
    (
        "config",
        "Review the session's tools, sandbox and powers",
        None,
    ),
    ("copy", "Copy Kiro's last response", None),
    ("rename", "Rename the session", Some("<title>")),
    ("rewind", "Fork the session at an earlier turn", None),
    ("sandbox", "Show the command sandbox's status", None),
    ("session-id", "Show the session's id", None),
    (
        "spawn",
        "Run a task in a new session beside this one",
        Some("<task> [--name <name>]"),
    ),
    (
        "tangent",
        "Branch a side conversation, switch between them or merge one back",
        Some("[name | ls | root | merge [name]]"),
    ),
    ("title", "Rename the session", Some("<title>")),
    ("tools", "List available tools", Some("[trust-all]")),
    ("usage", "Show plan usage and billing information", None),
    (
        "workflow",
        "Run, list, create and manage workflows",
        Some(
            "[list | run <recipe> | new <description> | retry | pause | resume | status | cancel]",
        ),
    ),
];

/// Options Kiro's terminal sets with `kiro-cli settings` rather than in the
/// chat; the panel shows them as switches instead of the composer.
const SESSION_SETTINGS: [&str; 7] = [
    "memoryReflection",
    "sessionToolsAwareness",
    "sessionToolsMessaging",
    "sessionToolsLocal",
    "sessionToolsCloud",
    "sessionToolsConductor",
    "contentCollection",
];

pub fn is_session_setting(option_id: &str) -> bool {
    SESSION_SETTINGS.contains(&option_id)
}

/// The value of a two-way setting that is not `current`, and whether
/// `current` reads as on.
pub fn toggled(option: &ThreadOption) -> Option<(bool, SharedString)> {
    if option.choices.len() != 2 {
        return None;
    }
    let is_on = matches!(option.current.as_ref(), "on" | "enabled" | "true" | "yes");
    let other = option
        .choices
        .iter()
        .find(|choice| choice.value != option.current)?
        .value
        .clone();
    Some((is_on, other))
}

/// What the Kiro panel shows; a command can ask the view to open it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KiroTab {
    Context,
    Mcp,
    Tools,
    Hooks,
    Steering,
    Knowledge,
    Rewind,
}

impl KiroTab {
    pub const ALL: [KiroTab; 7] = [
        KiroTab::Context,
        KiroTab::Mcp,
        KiroTab::Tools,
        KiroTab::Hooks,
        KiroTab::Steering,
        KiroTab::Knowledge,
        KiroTab::Rewind,
    ];

    pub fn label(self) -> &'static str {
        match self {
            KiroTab::Context => "Context",
            KiroTab::Mcp => "MCP",
            KiroTab::Tools => "Tools",
            KiroTab::Hooks => "Hooks",
            KiroTab::Steering => "Steering",
            KiroTab::Knowledge => "Knowledge",
            KiroTab::Rewind => "Rewind",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpState {
    Connecting,
    Connected,
    Failed,
    NeedsSignIn,
    Disabled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct McpServer {
    pub name: SharedString,
    pub state: McpState,
    pub error: Option<SharedString>,
    pub tool_count: usize,
    /// Where it is declared: `user`, `workspace`, a power, the cloud.
    pub origin: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolTag {
    pub tag: SharedString,
    pub source: SharedString,
    pub description: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SteeringDocument {
    pub name: SharedString,
    pub scope: Option<SharedString>,
    /// `always`, `manual`, `fileMatch`, …
    pub inclusion: Option<SharedString>,
    pub uri: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hook {
    pub name: SharedString,
    pub trigger: Option<SharedString>,
    pub action: SharedString,
    pub matcher: Option<SharedString>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContextPart {
    pub name: SharedString,
    pub tokens: u64,
    pub percent: f64,
}

/// `/context`: how full the window is, what fills it, and the files in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContextBreakdown {
    pub percent: f64,
    /// Where Kiro compacts on its own.
    pub threshold: Option<f64>,
    pub parts: Vec<ContextPart>,
    pub files: Vec<ContextPart>,
}

/// A rule `/context add` made, as `/context show` lists them.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextRule {
    pub path: SharedString,
    pub matched: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Credits {
    pub value: f64,
    pub unit: SharedString,
    pub unit_plural: SharedString,
}

impl Credits {
    pub fn label(&self) -> String {
        let unit = if (self.value - 1.).abs() < 0.005 {
            &self.unit
        } else {
            &self.unit_plural
        };
        let value = if self.value >= 10. {
            format!("{:.1}", self.value)
        } else {
            format!("{:.2}", self.value)
        };
        if unit.is_empty() {
            value
        } else {
            format!("{value} {unit}")
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KnowledgeEntry {
    pub name: SharedString,
    pub detail: Option<SharedString>,
}

/// A page the agent asks the user to open, such as an MCP server's sign-in.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalUrl {
    pub url: SharedString,
    pub server: Option<SharedString>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentScope {
    Session,
    Workspace,
    User,
}

impl ConsentScope {
    pub const ALL: [ConsentScope; 3] = [
        ConsentScope::Session,
        ConsentScope::Workspace,
        ConsentScope::User,
    ];

    fn key(self) -> &'static str {
        match self {
            ConsentScope::Session => "session",
            ConsentScope::Workspace => "workspace",
            ConsentScope::User => "user",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ConsentScope::Session => "for this session",
            ConsentScope::Workspace => "in this workspace",
            ConsentScope::User => "for your user",
        }
    }
}

/// What Kiro asks consent for, from a permission request's
/// `_meta.kiro.consent`.
#[derive(Debug, Clone, PartialEq)]
pub struct Consent {
    pub capability: Option<SharedString>,
    pub resource: Option<SharedString>,
    pub workspace_root: Option<SharedString>,
    pub persistable: bool,
}

impl Consent {
    pub fn from_request_meta(meta: Option<&Map<String, Value>>) -> Option<Self> {
        let consent = meta?.get("kiro")?.get("consent")?;
        let text = |key: &str| text(consent, key);
        Some(Self {
            capability: text("capability"),
            resource: text("triggeringResource").or_else(|| text("resource")),
            workspace_root: text("workspaceRoot"),
            persistable: consent
                .get("persistableConsent")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        })
    }

    /// The `_meta` that goes with the chosen option, as Kiro's terminal
    /// sends it: a one-time choice covers this call, a lasting one the
    /// resource in `scope`.
    pub fn response_meta(
        &self,
        kind: schema::PermissionOptionKind,
        scope: ConsentScope,
    ) -> Map<String, Value> {
        let lasting = matches!(
            kind,
            schema::PermissionOptionKind::AllowAlways | schema::PermissionOptionKind::RejectAlways
        );
        let mut consent = Map::new();
        if let Some(capability) = &self.capability {
            consent.insert("capability".into(), json!(capability.as_ref()));
        }
        consent.insert(
            "scope".into(),
            json!(if lasting { scope.key() } else { "invocation" }),
        );
        if let Some(resource) = &self.resource {
            consent.insert("resource".into(), json!(resource.as_ref()));
        }
        if let Some(root) = &self.workspace_root {
            consent.insert("workspaceRoot".into(), json!(root.as_ref()));
        }
        let mut meta = Map::new();
        meta.insert("kiro".into(), json!({ "consent": consent }));
        meta
    }
}

/// Everything Kiro's V3 server tells its client beyond the protocol.
#[derive(Debug, Default)]
pub struct KiroState {
    /// Whether `session/fork` takes the message to fork at.
    pub can_rewind: bool,
    /// The extension methods Kiro lists in `initialize`, if it does.
    extension_methods: Option<std::collections::HashSet<String>>,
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
    granted_presets: &'static [&'static str],
    pub subtask_tools: HashMap<SharedString, SharedString>,
    /// Kiro's own tool calls, which are not part of the conversation.
    hidden_tools: std::collections::HashSet<SharedString>,
    pub external_urls: Vec<ExternalUrl>,
    /// Kiro's id of each user message, by the transcript entry that shows
    /// it, so a turn can be rewound to.
    message_ids: Vec<(usize, SharedString)>,
    /// Messages waiting to join the running turn.
    pub queued_steering: Vec<(SharedString, SharedString)>,
    steering_messages: Vec<SteeringMessage>,
    visible_tail: String,
    permission_presets: Vec<(SharedString, SharedString)>,
    turn_error_shown: bool,
    turn_usage: Option<schema::Usage>,
    /// The panel tab a command asked the view to show.
    pub requested_tab: Option<KiroTab>,
    pub compacting: bool,
    pub cli: Option<CliHandle>,
    /// What a command does once the session it switched to shows.
    pub follow_up: Option<commands::FollowUp>,
    pub merge: Option<commands::Merge>,
    /// When Kiro says each replayed user message was sent, by its entry.
    user_timestamps: Vec<(usize, SharedString)>,
    pub jobs: Vec<commands::Job>,
    /// Whether the user's settings start checkpoints in git repositories.
    pub checkpoints_on_start: bool,
    pub checkpoints: Option<checkpoints::Checkpoints>,
    /// The checkpoints of the session being switched away from, until the
    /// switch settles.
    previous_checkpoints: Option<checkpoints::Checkpoints>,
    /// Whether the switch under way is a restore that keeps them.
    keep_checkpoints: bool,
    /// Files a command asked the view to open in the editor.
    pub requested_files: Vec<std::path::PathBuf>,
}

#[derive(Debug, Clone)]
struct SteeringMessage {
    id: Option<SharedString>,
    entry: usize,
    message: UserMessage,
}

#[derive(Debug, Clone)]
pub(in crate::thread) struct KiroSessionSnapshot {
    breakdown: Option<ContextBreakdown>,
    context_rules: Vec<ContextRule>,
    session_credits: Vec<Credits>,
    last_turn_credits: Vec<Credits>,
    message_ids: Vec<(usize, SharedString)>,
    queued_steering: Vec<(SharedString, SharedString)>,
    steering_messages: Vec<SteeringMessage>,
    visible_tail: String,
    turn_error_shown: bool,
    turn_usage: Option<schema::Usage>,
    compacting: bool,
    merge: Option<commands::Merge>,
    user_timestamps: Vec<(usize, SharedString)>,
    jobs: Vec<commands::Job>,
    subtask_tools: HashMap<SharedString, SharedString>,
    checkpoints: Option<checkpoints::Checkpoints>,
    previous_checkpoints: Option<checkpoints::Checkpoints>,
    keep_checkpoints: bool,
}

/// The `kiro-cli` the terminal's commands run, kept in [`KiroState`].
#[derive(Clone)]
pub struct CliHandle(pub std::sync::Arc<dyn commands::KiroCli>);

impl std::fmt::Debug for CliHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CliHandle")
    }
}

impl KiroState {
    pub fn new(cli: std::sync::Arc<dyn commands::KiroCli>) -> Self {
        Self {
            cli: Some(CliHandle(cli)),
            ..Self::default()
        }
    }

    pub fn message_id(&self, entry_index: usize) -> Option<&SharedString> {
        self.message_ids
            .iter()
            .find(|(index, _)| *index == entry_index)
            .map(|(_, id)| id)
    }

    /// Follows the removal of an entry from the transcript.
    pub(super) fn entry_removed(&mut self, index: usize) {
        self.message_ids.retain(|(entry, _)| *entry != index);
        let entries = self
            .message_ids
            .iter_mut()
            .map(|(entry, _)| entry)
            .chain(self.merge.iter_mut().map(|merge| &mut merge.request_entry));
        for entry in entries {
            if *entry > index {
                *entry -= 1;
            }
        }
        self.steering_messages
            .retain(|steering| steering.entry != index);
        for steering in &mut self.steering_messages {
            if steering.entry > index {
                steering.entry -= 1;
            }
        }
    }

    pub fn read_initialize(&mut self, response: &schema::InitializeResponse) {
        let kiro = response
            .agent_capabilities
            .meta
            .as_ref()
            .and_then(|meta| meta.get("kiro"));

        // Checkpoints are what `session/fork` takes a message id for; the
        // schema keeps `sessionCapabilities.fork` behind a feature.
        self.can_rewind = kiro
            .and_then(|kiro| kiro.get("checkpoints"))
            .and_then(Value::as_bool)
            == Some(true);
        self.extension_methods = kiro
            .and_then(|kiro| kiro.get("extensionMethods"))
            .and_then(Value::as_array)
            .map(|methods| {
                methods
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            });
    }

    /// Whether Kiro answers `method`. It lists its extension methods in
    /// `initialize`; versions from before the list are asked for any.
    pub fn offers(&self, method: &str) -> bool {
        self.extension_methods
            .as_ref()
            .is_none_or(|methods| methods.contains(method) || UNLISTED_METHODS.contains(&method))
    }

    /// Whether this Kiro says when a turn starts, as the versions that list
    /// their extension methods do.
    pub(in crate::thread) fn tells_turn_start(&self) -> bool {
        self.extension_methods.is_some()
    }

    /// The commands Flint runs itself, without those this Kiro cannot answer.
    pub(in crate::thread) fn local_commands(&self) -> Vec<SlashCommand> {
        let mut commands = local_commands();
        commands.retain(|command| {
            COMMAND_METHODS
                .iter()
                .find(|(name, _)| *name == command.name.as_ref())
                .is_none_or(|(_, method)| self.offers(method))
        });
        commands
    }

    pub(in crate::thread) fn session_snapshot(&self) -> KiroSessionSnapshot {
        KiroSessionSnapshot {
            breakdown: self.breakdown.clone(),
            context_rules: self.context_rules.clone(),
            session_credits: self.session_credits.clone(),
            last_turn_credits: self.last_turn_credits.clone(),
            message_ids: self.message_ids.clone(),
            queued_steering: self.queued_steering.clone(),
            steering_messages: self.steering_messages.clone(),
            visible_tail: self.visible_tail.clone(),
            turn_error_shown: self.turn_error_shown,
            turn_usage: self.turn_usage.clone(),
            compacting: self.compacting,
            merge: self.merge.clone(),
            user_timestamps: self.user_timestamps.clone(),
            jobs: self.jobs.clone(),
            subtask_tools: self.subtask_tools.clone(),
            checkpoints: self.checkpoints.clone(),
            previous_checkpoints: self.previous_checkpoints.clone(),
            keep_checkpoints: self.keep_checkpoints,
        }
    }

    pub(in crate::thread) fn restore_session(&mut self, snapshot: KiroSessionSnapshot) {
        self.breakdown = snapshot.breakdown;
        self.context_rules = snapshot.context_rules;
        self.session_credits = snapshot.session_credits;
        self.last_turn_credits = snapshot.last_turn_credits;
        self.message_ids = snapshot.message_ids;
        self.queued_steering = snapshot.queued_steering;
        self.steering_messages = snapshot.steering_messages;
        self.visible_tail = snapshot.visible_tail;
        self.turn_error_shown = snapshot.turn_error_shown;
        self.turn_usage = snapshot.turn_usage;
        self.compacting = snapshot.compacting;
        self.merge = snapshot.merge;
        self.user_timestamps = snapshot.user_timestamps;
        self.jobs = snapshot.jobs;
        self.subtask_tools = snapshot.subtask_tools;
        self.checkpoints = snapshot.checkpoints;
        self.previous_checkpoints = snapshot.previous_checkpoints;
        self.keep_checkpoints = snapshot.keep_checkpoints;
    }

    fn reset_session(&mut self) {
        self.breakdown = None;
        self.context_rules.clear();
        self.session_credits.clear();
        self.last_turn_credits.clear();
        self.message_ids.clear();
        self.queued_steering.clear();
        self.steering_messages.clear();
        self.visible_tail.clear();
        self.turn_error_shown = false;
        self.turn_usage = None;
        self.compacting = false;
        self.merge = None;
        self.user_timestamps.clear();
        self.jobs.clear();
        self.subtask_tools.clear();
        if let Some(checkpoints) = self.checkpoints.take() {
            self.previous_checkpoints = Some(checkpoints);
        }
    }

    pub(in crate::thread) fn reset_for_new_process(&mut self) {
        self.can_rewind = false;
        self.extension_methods = None;
        self.mcp_servers.clear();
        self.tool_tags.clear();
        self.steering.clear();
        self.hooks.clear();
        self.powers.clear();
        self.sandbox = None;
        self.enterprise = false;
        self.prompts.clear();
        self.permission_presets.clear();
        self.compacting = false;
    }
}

/// What the client tells Kiro in `initialize`: the extension requests it
/// answers, the features its terminal turns on, and the agent settings the
/// user chose with `kiro-cli settings`.
pub fn client_meta(settings_file: Option<&Value>) -> Map<String, Value> {
    let mut kiro = Map::new();
    kiro.insert("openExternalUrl".into(), json!(true));
    kiro.insert("knowledge".into(), json!(true));
    kiro.insert("hooks".into(), json!({"enabled": true, "v2": true}));
    kiro.insert("configurationState".into(), json!(true));
    kiro.insert("sharedModelPicker".into(), json!(true));
    kiro.insert(
        "settings".into(),
        Value::Object(agent_settings(settings_file)),
    );
    let mut meta = Map::new();
    meta.insert("kiro".into(), Value::Object(kiro));
    meta
}

/// The agent settings Kiro's terminal builds from `cli.json`: the features
/// the user turned on or off, compaction and tool search tuning, and
/// knowledge indexing. Features left unset keep the terminal's defaults.
pub fn agent_settings(settings_file: Option<&Value>) -> Map<String, Value> {
    let empty = Map::new();
    let file = settings_file.and_then(Value::as_object).unwrap_or(&empty);
    let mut settings = Map::new();
    settings.insert("sessionRecap".into(), json!({"enabled": false}));
    let workflows = file
        .get("chat.enableWorkflows")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    settings.insert("workflows".into(), json!({ "enabled": workflows }));
    settings.insert("goal".into(), json!({"enabled": true}));
    for (key, feature) in [
        ("chat.enableThinking", "thinking"),
        ("chat.enableKnowledge", "knowledge"),
        ("chat.enableCodeIntelligence", "codeIntelligence"),
        ("chat.enableCheckpoint", "checkpoint"),
        ("chat.enableTangentMode", "tangentMode"),
        ("chat.disableAutoCompaction", "disableAutoCompaction"),
        ("chat.enableSubagent", "_subagent"),
        ("chat.enableDelegate", "_delegate"),
        (
            "chat.enableLargeToolOutputHandler",
            "largeToolOutputHandler",
        ),
    ] {
        if let Some(enabled) = file.get(key).and_then(Value::as_bool) {
            settings.insert(feature.into(), json!({ "enabled": enabled }));
        }
    }
    for feature in [
        "codeIntelligence",
        "knowledge",
        "thinking",
        "largeToolOutputHandler",
    ] {
        settings
            .entry(feature)
            .or_insert_with(|| json!({"enabled": true}));
    }
    if let Some(enabled) = file.get("toolSearch.enabled").and_then(Value::as_bool) {
        let mut tool_search = Map::new();
        tool_search.insert("enabled".into(), json!(enabled));
        for (key, name) in [
            ("toolSearch.minPct", "minPct"),
            ("toolSearch.minTokens", "minTokens"),
        ] {
            if let Some(value) = file.get(key).filter(|value| value.is_number()) {
                tool_search.insert(name.into(), value.clone());
            }
        }
        settings.insert("toolSearch".into(), Value::Object(tool_search));
    }
    let mut compaction = Map::new();
    for (key, name) in [
        ("compaction.excludeContextWindowPercent", "excludePercent"),
        ("compaction.excludeMessages", "excludeMessages"),
        (
            "compaction.autoCompactionThreshold",
            "autoCompactionThreshold",
        ),
    ] {
        if let Some(value) = file.get(key).filter(|value| value.is_number()) {
            compaction.insert(name.into(), value.clone());
        }
    }
    if !compaction.is_empty() {
        compaction.insert("enabled".into(), json!(true));
        settings.insert("compaction".into(), Value::Object(compaction));
    }
    if let Some(enabled) = file.get("chat.enableKnowledge").and_then(Value::as_bool) {
        let mut knowledge = Map::new();
        knowledge.insert("enabled".into(), json!(enabled));
        for (key, name) in [
            ("knowledge.defaultIncludePatterns", "includePatterns"),
            ("knowledge.defaultExcludePatterns", "excludePatterns"),
            ("knowledge.maxFiles", "maxFiles"),
            ("knowledge.chunkSize", "chunkSize"),
            ("knowledge.chunkOverlap", "chunkOverlap"),
            ("knowledge.indexType", "indexType"),
        ] {
            if let Some(value) = file.get(key) {
                knowledge.insert(name.into(), value.clone());
            }
        }
        settings.insert("knowledge".into(), Value::Object(knowledge));
    }
    settings
}

/// Reads `~/.kiro/settings/cli.json`, which may not exist.
pub fn read_settings_file(home: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(home.join(SETTINGS_FILE)).ok()?;
    serde_json::from_str(&text).log_err()
}

/// `/permissions`: the presets Kiro offers, each with what it allows.
pub fn presets_report(response: &Value) -> String {
    let presets = response
        .get("presets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|preset| {
            let id = text(preset, "id");
            let name = text(preset, "name").or_else(|| id.clone())?;
            let label = match id {
                Some(id) if id != name => format!("{name} ({id})"),
                _ => name.to_string(),
            };
            Some(match text(preset, "description") {
                Some(description) => format!("{label} — {description}"),
                None => label,
            })
        })
        .collect::<Vec<_>>();
    if presets.is_empty() {
        "Kiro offers no permission presets.".to_string()
    } else {
        format!(
            "Permission presets (turn one on with /permissions add <preset>):\n{}",
            presets.join("\n")
        )
    }
}

pub(super) fn permission_presets(response: &Value) -> Vec<(SharedString, SharedString)> {
    response
        .get("presets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|preset| {
            let id = text(preset, "id")?;
            let name = text(preset, "name").unwrap_or_else(|| id.clone());
            Some((id, name))
        })
        .collect()
}

/// An option's choices as `/model`, `/effort` and `/agent` list them, the
/// current one marked.
pub fn choices_report(option: &ThreadOption) -> String {
    let choices = option
        .choices
        .iter()
        .map(|choice| {
            let marker = if choice.value == option.current {
                "●"
            } else {
                "○"
            };
            match &choice.description {
                Some(description) => format!("{marker} {} — {description}", choice.name),
                None => format!("{marker} {}", choice.name),
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{}:\n{choices}", option.name)
}

/// The choice typed after `/model`, `/effort` or `/agent`, by its value or
/// its name, in any case.
pub fn matching_choice<'a>(option: &'a ThreadOption, typed: &str) -> Option<&'a OptionChoice> {
    let wanted = typed.trim().to_lowercase();
    option.choices.iter().find(|choice| {
        choice.value.to_lowercase() == wanted || choice.name.to_lowercase() == wanted
    })
}

/// Kiro lists its login as an agent sign-in that tells the user to run
/// `kiro-cli login` in a terminal, and turns `authenticate` down for it, so
/// the window runs it as a terminal sign-in of Kiro's own program.
pub fn run_sign_in_in_terminal(features: &mut super::sessions::AgentFeatures, program: &Path) {
    // Started with a login, Kiro names only sign-ins that renew it, which do
    // not help once it ran out.
    let names_login = features
        .auth_methods
        .iter()
        .any(|sign_in| sign_in.id == KIRO_LOGIN || sign_in.terminal_command.is_some());
    if !names_login {
        features.auth_methods.insert(
            0,
            super::sessions::SignIn {
                id: KIRO_LOGIN.into(),
                name: "Log in to Kiro".into(),
                description: None,
                terminal_command: None,
            },
        );
    }
    for sign_in in &mut features.auth_methods {
        if sign_in.id == KIRO_LOGIN && sign_in.terminal_command.is_none() {
            let program = super::sessions::shell_quote(&program.to_string_lossy());
            sign_in.terminal_command = Some(format!("{program} login").into());
        }
    }
}

/// Splits `/name args` into the name and what follows it.
pub fn parse_command(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim().strip_prefix('/')?;
    let (name, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    (!name.is_empty()).then(|| (name, args.trim()))
}

/// The commands the window runs itself, for the composer's `/` menu.
pub fn local_commands() -> Vec<SlashCommand> {
    COMMANDS
        .iter()
        .map(|(name, description, hint)| SlashCommand {
            name: (*name).into(),
            description: (*description).into(),
            hint: hint.map(SharedString::from),
        })
        .collect()
}

/// What Kiro lists in `available_commands_update` that its terminal offers
/// as commands: prompts, skills and steering, which run as `/name` text.
/// Agents are left out: the model delegates to them, they are not typed.
pub fn offered_command(meta: Option<&Map<String, Value>>) -> bool {
    let kind = meta
        .and_then(|meta| meta.get("kiro"))
        .and_then(|kiro| kiro.get("type"))
        .and_then(Value::as_str);
    !matches!(kind, Some("custom-agent" | "agent" | "mode"))
}

fn text(value: &Value, key: &str) -> Option<SharedString> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| SharedString::from(text.to_string()))
}

fn number(value: &Value, key: &str) -> Option<f64> {
    value
        .get(key)
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SubtaskSpawn {
    pub id: SharedString,
    pub name: Option<SharedString>,
    pub prompt: Option<String>,
}

pub(super) fn tool_subtask_id(meta: Option<&Map<String, Value>>) -> Option<SharedString> {
    meta.and_then(|meta| meta.get("kiro"))
        .and_then(|kiro| kiro.get("agentSubtaskId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| SharedString::from(id.to_string()))
}

pub(super) fn tool_is_subtask_spawn(meta: Option<&Map<String, Value>>) -> bool {
    meta.and_then(|meta| meta.get("kiro"))
        .and_then(|kiro| kiro.get("kind"))
        .and_then(Value::as_str)
        == Some("agent-subtask")
}

fn subtask_input(raw_input: Option<&Value>) -> (Option<SharedString>, Option<String>) {
    let name = raw_input.and_then(|input| text(input, "name"));
    let prompt = raw_input
        .and_then(|input| text(input, "prompt"))
        .map(|prompt| prompt.to_string());
    (name, prompt)
}

const SUBTASK_TITLE_PREFIX: &str = "Sub-agent: ";

pub(super) fn subtask_spawn(tool_call: &schema::ToolCall) -> Option<SubtaskSpawn> {
    if !tool_is_subtask_spawn(tool_call.meta.as_ref()) {
        return None;
    }
    let id = tool_subtask_id(tool_call.meta.as_ref())?;
    let (name, prompt) = subtask_input(tool_call.raw_input.as_ref());
    let name = name.or_else(|| {
        let title = tool_call.title.trim();
        let title = title.strip_prefix(SUBTASK_TITLE_PREFIX).unwrap_or(title);
        (!title.is_empty()).then(|| SharedString::from(title.to_string()))
    });
    Some(SubtaskSpawn { id, name, prompt })
}

pub(super) fn subtask_answer(raw_output: Option<&Value>) -> Option<String> {
    let raw_output = raw_output?;
    let value = match raw_output {
        Value::String(text) => text.trim(),
        Value::Object(fields) => ["output", "message", "answer", "result"]
            .into_iter()
            .find_map(|key| fields.get(key).and_then(Value::as_str))
            .map(str::trim)?,
        _ => return None,
    };
    (!value.is_empty()).then(|| value.to_string())
}

fn subtask_error(raw_output: Option<&Value>) -> Option<String> {
    subtask_answer(raw_output).or_else(|| {
        raw_output.and_then(|value| match value {
            Value::Object(fields) => fields
                .get("error")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(ToOwned::to_owned),
            _ => None,
        })
    })
}

fn subtask_aborted(raw_output: Option<&Value>) -> bool {
    match raw_output {
        Some(Value::Object(fields)) => fields.get("aborted").and_then(Value::as_bool) == Some(true),
        Some(Value::String(text)) => matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "aborted" | "cancelled" | "canceled" | "sub-agent execution was cancelled"
        ),
        _ => false,
    }
}

fn origin(value: &Value) -> Option<SharedString> {
    value
        .pointer("/_meta/kiro/resource/source/origin")
        .and_then(Value::as_str)
        .map(|origin| SharedString::from(origin.to_string()))
}

pub fn parse_mcp_servers(params: &Value) -> Vec<McpServer> {
    params
        .get("servers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|server| {
            let state = match server.get("status").and_then(Value::as_str) {
                Some("connected") => McpState::Connected,
                Some("connecting") => McpState::Connecting,
                Some("disabled") => McpState::Disabled,
                _ if server.get("failedAuthorization").and_then(Value::as_bool) == Some(true) => {
                    McpState::NeedsSignIn
                }
                _ => McpState::Failed,
            };
            Some(McpServer {
                name: text(server, "name")?,
                state,
                error: text(server, "errorMessage"),
                tool_count: server
                    .get("tools")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len),
                origin: origin(server),
            })
        })
        .collect()
}

pub fn parse_context_breakdown(kiro: &Value) -> Option<ContextBreakdown> {
    let percent = number(kiro, "usagePercentage")
        .or_else(|| number(kiro.get("contextUsage")?, "usagePercentage"))?;
    let threshold = number(kiro, "summarizationThreshold").or_else(|| {
        kiro.get("contextUsage")
            .and_then(|usage| number(usage, "summarizationThreshold"))
    });
    let breakdown = kiro.get("breakdown");
    let part = |key: &str, name: &str| {
        let part = breakdown?.get(key)?;
        Some(ContextPart {
            name: name.to_string().into(),
            tokens: part.get("tokens").and_then(Value::as_u64).unwrap_or(0),
            percent: number(part, "percent").unwrap_or(0.),
        })
    };
    let parts = [
        ("contextFiles", "Context files"),
        ("tools", "Tools"),
        ("memory", "Memory"),
        ("kiroResponses", "Kiro responses"),
        ("yourPrompts", "Your prompts"),
        ("sessionFiles", "Session files"),
    ]
    .into_iter()
    .filter_map(|(key, name)| part(key, name))
    .collect();
    let files = ["contextFiles", "sessionFiles"]
        .into_iter()
        .filter_map(|key| breakdown?.get(key)?.get("items")?.as_array())
        .flatten()
        .filter(|item| item.get("progressivelyLoaded").and_then(Value::as_bool) != Some(true))
        .filter_map(|item| {
            Some(ContextPart {
                name: text(item, "name")?,
                tokens: item.get("tokens").and_then(Value::as_u64).unwrap_or(0),
                percent: number(item, "percent").unwrap_or(0.),
            })
        })
        .collect();
    Some(ContextBreakdown {
        percent: percent.clamp(0., 100.),
        threshold,
        parts,
        files,
    })
}

fn parse_credits(values: Option<&Value>, value_key: &str) -> Vec<Credits> {
    values
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|credit| {
            let value = number(credit, value_key)?;
            Some(Credits {
                value,
                unit: text(credit, "unit").unwrap_or_else(|| "credit".into()),
                unit_plural: text(credit, "unitPlural").unwrap_or_else(|| "credits".into()),
            })
        })
        .collect()
}

/// Adds up credits of the same unit, as the terminal's turn summary does.
fn summed(credits: Vec<Credits>) -> Vec<Credits> {
    let mut sums: Vec<Credits> = Vec::new();
    for credit in credits {
        match sums.iter_mut().find(|sum| sum.unit == credit.unit) {
            Some(sum) => sum.value += credit.value,
            None => sums.push(credit),
        }
    }
    sums
}

/// Kiro's agent list: grouped by where each agent comes from, with the
/// bundled ones the terminal's `/agent` hides kept last.
pub fn group_agents(option: &mut ThreadOption, raw_options: &[schema::SessionConfigSelectOption]) {
    let source = |value: &str| {
        raw_options
            .iter()
            .find(|raw| raw.value.0.as_ref() == value)
            .and_then(|raw| raw.meta.as_ref())
            .and_then(|meta| meta.get("kiro"))
            .and_then(|kiro| {
                kiro.get("source").and_then(Value::as_str).or_else(|| {
                    kiro.pointer("/resource/source/origin")
                        .and_then(Value::as_str)
                })
            })
            .map(ToOwned::to_owned)
    };
    let rank = |choice: &OptionChoice| match source(&choice.value).as_deref() {
        Some("bundled") if TERMINAL_AGENTS.contains(&choice.value.as_ref()) => 0,
        Some("bundled") => 3,
        Some("workspace") => 1,
        _ => 2,
    };
    for choice in &mut option.choices {
        choice.group = Some(
            match rank(choice) {
                0 => "Kiro",
                1 => "Workspace agents",
                2 => "Your agents",
                _ => "More Kiro agents",
            }
            .into(),
        );
    }
    option.choices.sort_by_key(|choice| rank(choice));
}

/// Shows each model's credit rate the way the terminal's model picker does,
/// and files the effort option under thinking.
pub fn decorate_options(options: &mut [ThreadOption], raw: &[schema::SessionConfigOption]) {
    for option in options.iter_mut() {
        let Some(raw_option) = raw
            .iter()
            .find(|raw| raw.id.0.as_ref() == option.id.as_ref())
        else {
            continue;
        };
        let schema::SessionConfigKind::Select(select) = &raw_option.kind else {
            continue;
        };
        let raw_choices: Vec<schema::SessionConfigSelectOption> = match &select.options {
            schema::SessionConfigSelectOptions::Ungrouped(choices) => choices.clone(),
            schema::SessionConfigSelectOptions::Grouped(groups) => groups
                .iter()
                .flat_map(|group| group.options.iter().cloned())
                .collect(),
            _ => Vec::new(),
        };
        if option.id == "effortLevel" || option.id == "thinking" {
            option.category = OptionCategory::Thinking;
        }
        if option.category == OptionCategory::Mode && option.id == "mode" {
            group_agents(option, &raw_choices);
        }
        if option.category == OptionCategory::Model {
            for choice in &mut option.choices {
                let Some(kiro) = raw_choices
                    .iter()
                    .find(|raw| raw.value.0.as_ref() == choice.value.as_ref())
                    .and_then(|raw| raw.meta.as_ref())
                    .and_then(|meta| meta.get("kiro"))
                else {
                    continue;
                };
                choice.description = with_rate(
                    choice.description.take(),
                    number(kiro, "rateMultiplier"),
                    text(kiro, "rateUnit"),
                );
            }
        }
    }
}

/// How long Kiro may take to send its models. It gives up loading them after
/// 30 seconds, and says nothing then.
pub(super) const MODELS_TIME: Duration = Duration::from_secs(35);

pub(super) const MODELS_NOT_LOADED: &str = "Kiro CLI did not load its models. Check your connection, and that `kiro-cli chat --list-models` shows them in a terminal.";

/// How long the command that lists Kiro's models may take.
const LIST_TIME: Duration = Duration::from_secs(20);

/// The models `kiro-cli chat --list-models` prints, or `None` when this
/// version of Kiro has no such command, so that a session has to tell them.
pub(super) async fn list_models(
    command: &AgentCommand,
    directory: &Path,
    launcher: &dyn AgentLauncher,
    executor: &gpui::BackgroundExecutor,
) -> Result<Option<ThreadOption>> {
    let run = |arguments: &[&str]| {
        let mut command = command.clone();
        command.arguments = arguments.iter().map(ToString::to_string).collect();
        // A command this short would cut off an update that it starts.
        command
            .environment
            .push(("KIRO_NO_AUTO_UPDATE".into(), "1".into()));
        launcher.run(&command, directory, LIST_TIME, executor)
    };
    let listed = match run(&["chat", "--list-models", "--format", "json"]).await {
        Ok(listed) => listed,
        Err(error) => {
            log::warn!("Kiro CLI did not list its models: {error:#}");
            return Ok(None);
        }
    };
    if listed.success {
        let home = launcher.home_directory();
        let default = executor
            .spawn(async move { text(&read_settings_file(&home)?, "chat.defaultModel") })
            .await;
        return Ok(listed_models(&listed.stdout, default));
    }
    if let Some(account) = run(&["whoami", "--format", "json"]).await.log_err()
        && is_signed_out(&account.stdout)
    {
        return Err(super::SignInRequired {
            harness: Harness::KiroCli,
        }
        .into());
    }
    let reason = listed.stderr.trim();
    let reason = reason.strip_prefix("error: ").unwrap_or(reason);
    if reason.is_empty() || reason.contains("unexpected argument") {
        return Ok(None);
    }
    Err(anyhow!("Kiro CLI could not list its models: {reason}"))
}

fn is_signed_out(whoami: &str) -> bool {
    serde_json::from_str::<Value>(whoami)
        .is_ok_and(|whoami| whoami.get("account").is_some_and(Value::is_null))
}

/// `default` is the model the user's settings start sessions with, which the
/// list leaves out of account.
fn listed_models(output: &str, default: Option<SharedString>) -> Option<ThreadOption> {
    let listed: Value = serde_json::from_str(output.trim()).ok()?;
    let choices = listed
        .get("models")?
        .as_array()?
        .iter()
        .filter_map(|model| {
            let value = text(model, "model_id")?;
            Some(OptionChoice {
                name: text(model, "model_name").unwrap_or_else(|| value.clone()),
                description: with_rate(
                    text(model, "description"),
                    number(model, "rate_multiplier"),
                    text(model, "rate_unit"),
                ),
                value,
                group: None,
            })
        })
        .collect::<Vec<_>>();
    let is_listed = |model: &SharedString| choices.iter().any(|choice| choice.value == *model);
    let current = default
        .filter(is_listed)
        .or_else(|| text(&listed, "default_model"))
        .or_else(|| choices.first().map(|choice| choice.value.clone()))?;
    if choices.is_empty() {
        return None;
    }
    Some(ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: OptionCategory::Model,
        current,
        choices,
        source: super::OptionSource::ConfigOption,
    })
}

/// A model's description with its credit rate, the way the terminal's model
/// picker shows it.
fn with_rate(
    description: Option<SharedString>,
    rate: Option<f64>,
    unit: Option<SharedString>,
) -> Option<SharedString> {
    let Some(rate) = rate else {
        return description;
    };
    let rate = format!("{rate}× {}", unit.unwrap_or_else(|| "credits".into()));
    Some(match description {
        Some(description) => format!("{description} · {rate}").into(),
        None => rate.into(),
    })
}

/// Takes out a model option that only stands in for Kiro's list. Until its
/// models are loaded, Kiro offers just the one the session is set to, as a
/// bare id: a model it did load comes with a description or a credit rate.
pub(super) fn drop_unloaded_models(
    options: &mut Vec<ThreadOption>,
    raw: &[schema::SessionConfigOption],
) {
    let stands_in = |option: &ThreadOption| {
        raw.iter()
            .find(|raw| raw.id.0.as_ref() == option.id.as_ref())
            .is_some_and(|raw| {
                let schema::SessionConfigKind::Select(select) = &raw.kind else {
                    return false;
                };
                let schema::SessionConfigSelectOptions::Ungrouped(choices) = &select.options else {
                    return false;
                };
                matches!(choices.as_slice(), [only]
                    if only.value == select.current_value
                        && only.description.is_none()
                        && only.meta.is_none())
            })
    };
    options.retain(|option| option.category != OptionCategory::Model || !stands_in(option));
}

/// The options Kiro sends with its models some time after it opened the session `session_id`.
pub(super) async fn options_with_models_to_come(
    events: &mut AgentEvents,
    session_id: &schema::SessionId,
    executor: &gpui::BackgroundExecutor,
) -> Result<Vec<ThreadOption>> {
    let mut timeout = executor.timer(MODELS_TIME);
    loop {
        let event = match futures::future::select(events.next(), &mut timeout).await {
            futures::future::Either::Left((event, _)) => event,
            futures::future::Either::Right(_) => anyhow::bail!(MODELS_NOT_LOADED),
        };
        match event {
            Some(AgentEvent::Update(notification)) if notification.session_id == *session_id => {
                let schema::SessionUpdate::ConfigOptionUpdate(update) = notification.update else {
                    continue;
                };
                let mut options = super::thread_options(&update.config_options, None);
                decorate_options(&mut options, &update.config_options);
                drop_unloaded_models(&mut options, &update.config_options);
                if options
                    .iter()
                    .any(|option| option.category == OptionCategory::Model)
                {
                    return Ok(options);
                }
            }
            Some(AgentEvent::Closed { reason }) => anyhow::bail!(reason),
            Some(_) => {}
            None => anyhow::bail!(MODELS_NOT_LOADED),
        }
    }
}

/// The agent, model and effort of the session being left, so the next one
/// Kiro starts (on `/clear` or a new conversation) carries them over.
pub fn new_session_meta(options: &[ThreadOption]) -> Option<Map<String, Value>> {
    let mut kiro = Map::new();
    for option in options {
        let key = if option.id == "mode" {
            "modeId"
        } else if option.id == "effortLevel" {
            "effortLevel"
        } else if option.category == OptionCategory::Model {
            "modelId"
        } else {
            continue;
        };
        if option.current.is_empty() || kiro.contains_key(key) {
            continue;
        }
        kiro.insert(key.into(), json!(option.current.as_ref()));
    }
    if kiro.is_empty() {
        return None;
    }
    let mut meta = Map::new();
    meta.insert("kiro".into(), Value::Object(kiro));
    Some(meta)
}

impl AgentThread {
    pub fn kiro(&self) -> Option<&KiroState> {
        self.kiro.as_ref()
    }

    /// What `session/new` tells Kiro beyond the folder.
    pub(super) fn kiro_new_session_meta(&self) -> Option<Map<String, Value>> {
        self.kiro.as_ref()?;
        new_session_meta(&self.options)
    }

    /// Handles Kiro's `_kiro/…` notifications; returns whether it was one.
    pub(super) fn apply_kiro_notification(
        &mut self,
        method: &str,
        params: &Value,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.kiro.is_none() {
            return false;
        }
        let Some(name) = method.strip_prefix("_kiro/") else {
            return false;
        };
        if let (Some(session_id), Some(own)) = (
            params.get("sessionId").and_then(Value::as_str),
            self.session_id.as_ref(),
        ) && session_id != own.0.as_ref()
        {
            return true;
        }
        let Some(kiro) = self.kiro.as_mut() else {
            return false;
        };
        let mut notices: Vec<(String, bool)> = Vec::new();
        match name {
            "mcp/status" => {
                let servers = parse_mcp_servers(params);
                for server in &servers {
                    let was_failing = kiro
                        .mcp_servers
                        .iter()
                        .any(|old| old.name == server.name && old.state == server.state);
                    if server.state == McpState::NeedsSignIn && !was_failing {
                        notices.push((
                            format!("The {} MCP server needs you to sign in.", server.name),
                            true,
                        ));
                    }
                }
                kiro.mcp_servers = servers;
            }
            "tools/didChange" => kiro.tool_tags = parse_tool_tags(params),
            "steering/documents_changed" => kiro.steering = parse_steering_documents(params),
            "hooks/didChange" => kiro.hooks = parse_hooks(params),
            "powers/items_changed" => kiro.powers = parse_powers(params),
            "sandbox/status" => {
                if let Some(status) = text(params, "status") {
                    kiro.sandbox = Some((status, text(params, "reason")));
                }
            }
            "governance/state" => {
                kiro.enterprise = params.get("isEnterprise").and_then(Value::as_bool) == Some(true);
            }
            "error/rate_limit" => notices.push((
                text(params, "message")
                    .map(|message| message.to_string())
                    .unwrap_or_else(|| "Kiro is rate limited; it retries on its own.".into()),
                true,
            )),
            "customAgent/not_found" => {
                let mut notice = match text(params, "requestedAgent")
                    .or_else(|| text(params, "agentName"))
                    .or_else(|| text(params, "name"))
                {
                    Some(agent) => format!("The agent {agent} was not found."),
                    None => "The agent was not found.".to_string(),
                };
                if let Some(fallback) = text(params, "fallbackAgent") {
                    notice.push_str(&format!(" Kiro goes on with {fallback}."));
                }
                notices.push((notice, true));
            }
            "customAgent/config_error" => notices.push((
                format!(
                    "An agent's configuration has an error: {}",
                    text(params, "message")
                        .or_else(|| text(params, "error"))
                        .unwrap_or_else(|| "unknown".into())
                ),
                true,
            )),
            "job/update" => {
                if let Some(notice) = self.note_kiro_job(params) {
                    notices.push(notice);
                }
            }
            "mcp/governance_disabled" => notices.push((
                "Your organization turned MCP servers off.".to_string(),
                false,
            )),
            _ => log::debug!("skipping Kiro's {method} notification"),
        }
        for (text, is_error) in notices {
            self.push_notice(text, is_error);
        }
        cx.notify();
        true
    }

    /// Reads a `session_info_update`'s `_meta.kiro`, by its `kind`.
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub(super) fn apply_kiro_session_info(
        &mut self,
        meta: Option<&Map<String, Value>>,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = meta.and_then(|meta| meta.get("kiro")).cloned() else {
            return;
        };
        let Some(kiro) = self.kiro.as_mut() else {
            return;
        };
        let replayed = info.get("replay").and_then(Value::as_bool) == Some(true);
        let kind = info.get("kind").and_then(Value::as_str).unwrap_or_default();
        if let Some(breakdown) = parse_context_breakdown(&info) {
            self.context_percent = Some(breakdown.percent);
            if breakdown.parts.is_empty()
                && let Some(previous) = &kiro.breakdown
            {
                kiro.breakdown = Some(ContextBreakdown {
                    parts: previous.parts.clone(),
                    files: previous.files.clone(),
                    ..breakdown
                });
            } else {
                kiro.breakdown = Some(breakdown);
            }
        }
        let mut notice: Option<(String, bool)> = None;
        let mut dropped_steering: Vec<(usize, UserMessage)> = Vec::new();
        match kind {
            "turn_completion" => {
                kiro.turn_usage = parse_turn_usage(&info);
                let credits = summed(parse_credits(info.get("promptTurnSummaries"), "usage"));
                if info.get("promptTurnSummaries").is_some() {
                    if !credits.is_empty() {
                        let total: f64 = credits.iter().map(|credit| credit.value).sum();
                        self.turn_credits = Some(self.turn_credits.unwrap_or(0.) + total);
                        kiro.last_turn_credits = credits;
                    } else {
                        kiro.last_turn_credits.clear();
                    }
                }
            }
            "session_usage" => {
                let credits = parse_credits(info.get("credits"), "usage");
                if !credits.is_empty() {
                    self.credits = Some(credits.iter().map(|credit| credit.value).sum());
                    kiro.session_credits = credits;
                }
            }
            "display_error" if !replayed => {
                if let Some(message) = text(&info, "message").or_else(|| {
                    info.get("displayError")
                        .and_then(|error| text(error, "message"))
                }) {
                    if self.status.is_running() {
                        kiro.turn_error_shown = true;
                    }
                    notice = Some((message.to_string(), true));
                }
            }
            "summarization_started" if !replayed => kiro.compacting = true,
            "summarization_completed" if !replayed => {
                kiro.compacting = false;
                notice = Some(("Compacted the conversation.".into(), false));
            }
            "summarization_failed" if !replayed => {
                kiro.compacting = false;
                notice = Some((
                    match text(&info, "error").or_else(|| text(&info, "message")) {
                        Some(error) => format!("Compacting failed: {error}"),
                        None => "Compacting failed.".into(),
                    },
                    true,
                ));
            }
            "model_fallback" | "model_fallback_promoted" if !replayed => {
                notice = fallback_notice(&info, kind).map(|text| (text, false));
            }
            "steering_queued" => {
                if let (Some(id), Some(content)) =
                    (text(&info, "messageId"), text(&info, "content"))
                {
                    if !kiro.queued_steering.iter().any(|(queued, _)| *queued == id) {
                        kiro.queued_steering.push((id.clone(), content.clone()));
                    }
                    if let Some(steering) = kiro.steering_messages.iter_mut().find(|steering| {
                        steering.id.as_deref() == Some(id.as_ref())
                            || steering.id.is_none() && steering.message.text == content
                    }) {
                        steering.id = Some(id);
                    }
                }
            }
            "steering_injected" => {
                let id = text(&info, "messageId");
                kiro.queued_steering
                    .retain(|(queued, _)| Some(queued) != id.as_ref());
                kiro.steering_messages
                    .retain(|steering| steering.id.as_deref() != id.as_deref());
            }
            "steering_cleared" => {
                let ids: Vec<SharedString> = info
                    .get("messageIds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(SharedString::from)
                    .collect();
                let clears_all = ids.is_empty();
                if clears_all {
                    kiro.queued_steering.clear();
                } else {
                    kiro.queued_steering
                        .retain(|(queued, _)| !ids.contains(queued));
                }
                let mut remaining = Vec::new();
                for steering in kiro.steering_messages.drain(..) {
                    let dropped = match &steering.id {
                        Some(id) => clears_all || ids.contains(id),
                        None => clears_all,
                    };
                    if dropped {
                        dropped_steering.push((steering.entry, steering.message));
                    } else {
                        remaining.push(steering);
                    }
                }
                kiro.steering_messages = remaining;
            }
            "user_message_id_assigned" => {
                if let Some(id) = text(&info, "userMessageId") {
                    // Messages sent since the turn's prompt joined the turn
                    // or wait for the next.
                    let prompt = self.sent_messages.first().and_then(|sent| sent.entry);
                    self.assign_kiro_message_id(id, prompt);
                }
            }
            "hook_update" if !replayed => {
                if let Some(hook) = info.get("hook")
                    && let Some(name) = text(hook, "name")
                {
                    let status = text(hook, "status").unwrap_or_else(|| "ran".into());
                    notice = Some((format!("Hook {name}: {status}"), status == "failed"));
                }
            }
            "recap" if !replayed => {
                if let Some(recap) = text(&info, "text") {
                    notice = Some((format!("Recap: {recap}"), false));
                }
            }
            _ => {}
        }
        if let Some((text, is_error)) = notice {
            self.push_notice(text, is_error);
        }
        if !dropped_steering.is_empty() {
            dropped_steering.sort_by_key(|(entry, _)| *entry);
            for (entry, _) in dropped_steering.iter().rev() {
                self.remove_entry(*entry);
            }
            let others_wait = !self.queue.is_empty();
            for (_, message) in dropped_steering.into_iter().rev() {
                self.queue.push_front(message);
            }
            if !others_wait {
                self.queue.pause();
            }
            self.publish(cx);
        }
        cx.notify();
    }

    /// Notes the id Kiro gave the message `entry` shows, or else the latest
    /// one that has none.
    fn assign_kiro_message_id(&mut self, id: SharedString, entry: Option<usize>) {
        let Some(kiro) = self.kiro.as_mut() else {
            return;
        };
        if kiro.message_ids.iter().any(|(_, known)| *known == id) {
            return;
        }
        let has_no_id = |index: &usize| kiro.message_ids.iter().all(|(known, _)| known != index);
        let latest = || {
            self.entries
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, entry)| {
                    matches!(entry, ThreadEntry::User { .. })
                        .then_some(index)
                        .filter(has_no_id)
                })
        };
        let Some(index) = entry.filter(has_no_id).or_else(latest) else {
            return;
        };
        kiro.message_ids.push((index, id));
    }

    /// A replayed or echoed user message carries its id in `_meta.kiro`.
    pub(super) fn note_kiro_user_message(
        &mut self,
        meta: Option<&Map<String, Value>>,
        entry: Option<usize>,
    ) {
        self.note_kiro_user_timestamp(meta);
        let Some(kiro) = meta.and_then(|meta| meta.get("kiro")) else {
            return;
        };
        let Some(id) = text(kiro, "messageId") else {
            return;
        };
        // Steering messages are not turns of their own: a rewind cannot
        // fork at them.
        if text(kiro, "source").as_deref() == Some("steer") || id.starts_with("steer-") {
            return;
        }
        self.assign_kiro_message_id(id, entry);
    }

    /// Whether the failed turn's error was already shown, so the prompt's
    /// generic "Internal error" need not be.
    pub(super) fn take_kiro_turn_error(&mut self) -> bool {
        self.kiro
            .as_mut()
            .is_some_and(|kiro| std::mem::take(&mut kiro.turn_error_shown))
    }

    pub(super) fn reset_kiro_session(&mut self) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.reset_session();
        }
    }

    /// Answers permission requests on its own in YOLO, the way `/tools trust-all` does in Kiro's
    /// terminal while Autopilot is on: with the one-time allow option.
    pub(super) fn auto_approve(&mut self, cx: &mut Context<Self>) {
        if !self.approves_all_tools || self.kiro_autopilot_off() {
            return;
        }
        let approvals: Vec<(Value, schema::PermissionOptionId)> = self
            .permissions
            .iter()
            .filter_map(|permission| {
                let option = permission
                    .options
                    .iter()
                    .find(|option| option.kind == schema::PermissionOptionKind::AllowOnce)?;
                Some((permission.request_id.clone(), option.option_id.clone()))
            })
            .collect();
        for (request_id, option_id) in approvals {
            self.answer_permission_in_scope(&request_id, option_id, ConsentScope::Session, cx);
        }
        let tool_approvals = self
            .elicitations
            .iter()
            .filter(|_| self.harness == Harness::Omp)
            .filter_map(|elicitation| {
                let approval = elicitation.tool_approval()?.approval;
                Some((elicitation.request_id.clone(), approval))
            })
            .collect::<Vec<_>>();
        for (request_id, approval) in tool_approvals {
            self.answer_elicitation(&request_id, ElicitationResponse::Accept(approval), cx);
        }
    }

    fn kiro_autopilot_off(&self) -> bool {
        self.options
            .iter()
            .find(|option| option.id == AUTOPILOT_OPTION)
            .is_some_and(|option| option.current.as_ref() == "off")
    }

    /// Answers a permission; Kiro's carry the consent `_meta` it asks for,
    /// with `scope` saying how far an "always" answer reaches.
    pub fn answer_permission_in_scope(
        &mut self,
        request_id: &Value,
        option_id: schema::PermissionOptionId,
        scope: ConsentScope,
        cx: &mut Context<Self>,
    ) {
        let chosen = self
            .permissions
            .iter()
            .find(|permission| &permission.request_id == request_id)
            .and_then(|permission| {
                let option = permission
                    .options
                    .iter()
                    .find(|option| option.option_id == option_id)?;
                Some((permission, option.kind))
            });
        let meta = chosen.and_then(|(permission, kind)| {
            Some(permission.consent.as_ref()?.response_meta(kind, scope))
        });
        if let Some((tool_call_id, kind)) =
            chosen.map(|(permission, kind)| (permission.tool_call_id.clone(), kind))
        {
            self.settle_kiro_review(&tool_call_id, kind);
        }
        self.answer_permission_with_meta(request_id, Some(option_id), meta, cx);
    }

    fn settle_kiro_review(&mut self, tool_call_id: &str, answer: schema::PermissionOptionKind) {
        if !self.tool(tool_call_id).is_some_and(is_kiro_review) {
            return;
        }
        let accepted = matches!(
            answer,
            schema::PermissionOptionKind::AllowOnce | schema::PermissionOptionKind::AllowAlways
        );
        if let Some(tool) = self.entries.tool_mut(tool_call_id) {
            if accepted {
                tool.status = schema::ToolCallStatus::Completed;
                tool.diffs.clear();
            } else {
                tool.status = schema::ToolCallStatus::Failed;
                tool.failure = Some(ToolFailure::Denied);
            }
            self.changed_files_are_stale = true;
        }
    }

    pub(super) fn prepare_kiro_permission(&self, request: &mut schema::RequestPermissionRequest) {
        if self.kiro.is_none() {
            return;
        }
        let review = request
            .meta
            .as_ref()
            .and_then(|meta| meta.get("kiro"))
            .filter(|kiro| kiro.get("type").and_then(Value::as_str) == Some(TURN_APPROVAL));
        if let Some(review) = review {
            self.describe_kiro_review(review, &mut request.tool_call.fields);
            return;
        }
        let previous = self.kiro_tool(&request.tool_call.tool_call_id.0);
        if let Some(update) = kiro_edit_tool_update(&request.tool_call, previous) {
            request.tool_call = update;
        }
    }

    fn describe_kiro_review(&self, review: &Value, fields: &mut schema::ToolCallUpdateFields) {
        let mut names: Vec<&str> = Vec::new();
        let mut tool_call_ids: Vec<&str> = Vec::new();
        for file in review
            .get("files")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(name) = file
                .get("path")
                .and_then(Value::as_str)
                .and_then(|path| Path::new(path).file_name())
                .and_then(|name| name.to_str())
                && !names.contains(&name)
            {
                names.push(name);
            }
            if let Some(id) = file.get("toolCallId").and_then(Value::as_str)
                && !tool_call_ids.contains(&id)
            {
                tool_call_ids.push(id);
            }
        }
        fields.raw_input = Some(review.clone());
        if !names.is_empty() {
            fields.title = Some(format!("{REVIEW_TITLE}: {}", names.join(", ")));
        }
        let diffs = tool_call_ids
            .into_iter()
            .filter_map(|id| self.kiro_tool(id))
            .flat_map(|tool| tool.diffs.iter())
            .map(|diff| schema::ToolCallContent::Diff(sent_diff(diff)))
            .collect::<Vec<_>>();
        if !diffs.is_empty() {
            fields.content = Some(diffs);
        }
    }

    fn kiro_tool(&self, id: &str) -> Option<&ToolEntry> {
        self.tool(id).or_else(|| {
            self.children
                .iter()
                .flat_map(|child| child.tools())
                .find(|tool| tool.id.as_ref() == id)
        })
    }

    pub fn set_trust_all_tools(&mut self, trust: bool, cx: &mut Context<Self>) {
        if self.kiro.is_none() {
            return;
        }
        self.set_auto_approval(trust, cx);
        self.push_notice(
            if !trust {
                "Tools ask for approval again."
            } else if self.kiro_autopilot_off() {
                "Trusting all tools needs Autopilot. This session is Supervised, so tools still ask for approval until you switch to Autopilot."
            } else {
                "All tools are now trusted for this session. Tools will run without approval prompts."
            },
            false,
        );
        cx.notify();
    }

    pub(super) fn set_auto_approval(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.approves_all_tools = enabled;
        self.show_yolo();
        self.auto_approve(cx);
        cx.notify();
    }

    pub fn approves_all_tools(&self) -> bool {
        self.approves_all_tools
    }

    fn ensure_kiro_subagent(
        &mut self,
        id: SharedString,
        name: Option<SharedString>,
        task: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let parent = self
            .session_id
            .as_ref()
            .map(|session_id| session_id.0.to_string())
            .unwrap_or_default();
        let now = cx.background_executor().now();
        self.children
            .upsert_kiro_child(&parent, id.clone(), name, task, now);
        if self.entries.has_subagent(&id) {
            self.note_child_update(&id);
        } else {
            self.entries.push(ThreadEntry::Subagent(id));
        }
    }

    pub(super) fn apply_kiro_child_update(
        &mut self,
        subtask_id: SharedString,
        update: schema::SessionUpdate,
        cx: &mut Context<Self>,
    ) {
        self.ensure_kiro_subagent(subtask_id.clone(), None, None, cx);
        let update = self.with_kiro_child_diffs(&subtask_id, update);
        self.apply_child_update(&subtask_id, update, cx);
    }

    fn with_kiro_child_diffs(
        &self,
        subtask_id: &str,
        update: schema::SessionUpdate,
    ) -> schema::SessionUpdate {
        let previous = |id: &schema::ToolCallId| {
            self.children
                .get(subtask_id)
                .and_then(|child| child.tools().find(|tool| tool.id.as_ref() == id.0.as_ref()))
        };
        match update {
            schema::SessionUpdate::ToolCall(mut tool_call) => {
                if let Some(mut content) =
                    kiro_call_content(&tool_call, previous(&tool_call.tool_call_id))
                {
                    self.fill_in_paths(&mut content);
                    tool_call.content = content;
                }
                schema::SessionUpdate::ToolCall(tool_call)
            }
            schema::SessionUpdate::ToolCallUpdate(update) => {
                let restored = kiro_edit_tool_update(&update, previous(&update.tool_call_id));
                let mut update = restored.unwrap_or(update);
                self.fill_in_paths(update.fields.content.as_deref_mut().unwrap_or_default());
                schema::SessionUpdate::ToolCallUpdate(update)
            }
            other => other,
        }
    }

    /// Kiro fetches the settings of an Identity Center account as a tool call
    /// of its own, which can land in the user's turn. Only the call says what
    /// it is; its updates name the call.
    fn hides_kiro_tool(&mut self, id: &SharedString, meta: Option<&Map<String, Value>>) -> bool {
        let Some(kiro) = self.kiro.as_mut() else {
            return false;
        };
        let tool = meta
            .and_then(|meta| meta.get("kiro"))
            .and_then(|kiro| kiro.get("toolId"))
            .and_then(Value::as_str);
        if tool == Some("fetch_cloud_config") {
            kiro.hidden_tools.insert(id.clone());
        }
        kiro.hidden_tools.contains(id)
    }

    pub(super) fn apply_kiro_tool_call(
        &mut self,
        tool_call: &schema::ToolCall,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.kiro.is_none() {
            return false;
        }
        let tool_call_id: SharedString = tool_call.tool_call_id.0.to_string().into();
        if self.hides_kiro_tool(&tool_call_id, tool_call.meta.as_ref()) {
            return true;
        }
        if let Some(spawn) = subtask_spawn(tool_call) {
            if let Some(kiro) = self.kiro.as_mut() {
                kiro.subtask_tools.insert(tool_call_id, spawn.id.clone());
            }
            self.ensure_kiro_subagent(spawn.id, spawn.name, spawn.prompt, cx);
            return true;
        }
        let Some(subtask_id) = tool_subtask_id(tool_call.meta.as_ref()) else {
            let previous = self.tool(&tool_call.tool_call_id.0);
            if let Some(mut content) = kiro_call_content(tool_call, previous) {
                self.fill_in_paths(&mut content);
                let mut tool_call = tool_call.clone();
                tool_call.content = content;
                self.apply_kiro_replayed_tool_call(tool_call);
                return true;
            }
            return false;
        };
        self.apply_kiro_child_update(
            subtask_id,
            schema::SessionUpdate::ToolCall(tool_call.clone()),
            cx,
        );
        true
    }

    pub(super) fn apply_kiro_tool_update(
        &mut self,
        update: &schema::ToolCallUpdate,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.kiro.is_none() {
            return false;
        }
        let tool_call_id: SharedString = update.tool_call_id.0.to_string().into();
        if self.hides_kiro_tool(&tool_call_id, update.meta.as_ref()) {
            return true;
        }
        let meta_id = tool_subtask_id(update.meta.as_ref());
        let spawn_meta = tool_is_subtask_spawn(update.meta.as_ref());
        let mapped_id = self
            .kiro
            .as_ref()
            .and_then(|kiro| kiro.subtask_tools.get(&tool_call_id).cloned());
        if spawn_meta || mapped_id.is_some() {
            let Some(subtask_id) = meta_id.or(mapped_id) else {
                return false;
            };
            let (name, prompt) = subtask_input(update.fields.raw_input.as_ref());
            self.ensure_kiro_subagent(subtask_id.clone(), name, prompt, cx);
            let now = cx.background_executor().now();
            match update.fields.status {
                Some(schema::ToolCallStatus::Completed) => {
                    let answer = subtask_answer(update.fields.raw_output.as_ref());
                    self.children.finish_kiro_child(
                        subtask_id.as_ref(),
                        answer,
                        None,
                        "end_turn",
                        now,
                    );
                }
                Some(schema::ToolCallStatus::Failed) => {
                    let failure = tool_failure(update.meta.as_ref());
                    if failure == Some(ToolFailure::Cancelled)
                        || subtask_aborted(update.fields.raw_output.as_ref())
                    {
                        self.children.finish_kiro_child(
                            subtask_id.as_ref(),
                            None,
                            None,
                            "cancelled",
                            now,
                        );
                    } else {
                        let error = subtask_error(update.fields.raw_output.as_ref())
                            .unwrap_or_else(|| "Sub-agent failed".to_string());
                        self.children.finish_kiro_child(
                            subtask_id.as_ref(),
                            None,
                            Some(error),
                            "error",
                            now,
                        );
                    }
                }
                _ => {}
            }
            return true;
        }
        let Some(subtask_id) = meta_id else {
            if let Some(mut update) = kiro_edit_tool_update(update, self.tool(&tool_call_id)) {
                self.fill_in_paths(update.fields.content.as_deref_mut().unwrap_or_default());
                self.apply_kiro_replayed_tool_update(update, cx);
                return true;
            }
            return false;
        };
        self.apply_kiro_child_update(
            subtask_id,
            schema::SessionUpdate::ToolCallUpdate(update.clone()),
            cx,
        );
        true
    }

    fn apply_kiro_replayed_tool_call(&mut self, tool_call: schema::ToolCall) {
        let id = tool_call.tool_call_id.0.to_string();
        let entry = super::tool_from_call(tool_call, self.tool(&id));
        let changes_files = !entry.diffs.is_empty();
        let changed_files = match self.entries.tool_mut(&id) {
            Some(existing) => !std::mem::replace(existing, entry).diffs.is_empty(),
            None => {
                self.entries.push(ThreadEntry::Tool(entry));
                false
            }
        };
        self.changed_files_are_stale |= changes_files || changed_files;
    }

    fn apply_kiro_replayed_tool_update(
        &mut self,
        update: schema::ToolCallUpdate,
        cx: &mut Context<Self>,
    ) {
        let id = update.tool_call_id.0.to_string();
        if self.tool(&id).is_none() {
            self.entries
                .push(ThreadEntry::Tool(super::new_tool(&update)));
        }
        if let Some(tool) = self.entries.tool_mut(&id) {
            let changed_files = !tool.diffs.is_empty();
            super::update_tool(tool, &update);
            self.changed_files_are_stale |= changed_files || !tool.diffs.is_empty();
        }
        self.note_kiro_tool(&id, cx);
    }

    /// Hands a message, which the last entry shows, to the running turn through
    /// `_session/steer`; one the agent drops waits to be sent again.
    pub(super) fn kiro_steer(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        let joining = self.note_joining_message();
        let text = message.text.clone();
        let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id) else {
            self.queue_refused_message(joining, message, cx);
            return;
        };
        let response = connection.request::<_, Value>(
            STEER_METHOD,
            json!({"sessionId": session_id.0.as_ref(), "message": text.as_ref()}),
        );
        self.note_sent_message(&text);
        cx.emit(ThreadEvent::MessageSent);
        cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                let (queued, message_id) = match &response {
                    Ok(response) => (
                        response.get("queued").and_then(Value::as_bool) != Some(false),
                        response
                            .get("messageId")
                            .and_then(Value::as_str)
                            .map(SharedString::from),
                    ),
                    Err(error) => {
                        log::info!("Kiro did not take a message mid-turn: {error:#}");
                        (false, None)
                    }
                };
                if queued {
                    let Some(entry) = this
                        .take_joining_message(joining)
                        .map(|joining| joining.entry)
                    else {
                        return;
                    };
                    let mut id = message_id;
                    if id.is_none()
                        && let Some(kiro) = this.kiro.as_ref()
                    {
                        id = kiro
                            .queued_steering
                            .iter()
                            .find(|(_, content)| *content == message.text)
                            .map(|(id, _)| id.clone());
                    }
                    if let Some(kiro) = this.kiro.as_mut() {
                        kiro.steering_messages
                            .push(SteeringMessage { id, entry, message });
                    }
                } else {
                    this.queue_refused_message(joining, message, cx);
                }
            })
            .log_err();
        })
        .detach();
    }

    pub(super) fn kiro_visible_text(&mut self, chunk: &str) -> String {
        let Some(kiro) = self.kiro.as_mut() else {
            return chunk.to_string();
        };
        let longest_marker = LONGEST_STEERING_MARKER
            + self
                .sent_messages
                .iter()
                .map(|sent| sent.text.len())
                .max()
                .unwrap_or_default();
        let mut buffer = std::mem::take(&mut kiro.visible_tail);
        buffer.push_str(chunk);
        let mut visible = String::new();
        loop {
            let Some(start) = buffer.find(STEERING_MARKER_START) else {
                let hold = trailing_steering_prefix(&buffer);
                let split = buffer.len() - hold;
                visible.push_str(&buffer[..split]);
                kiro.visible_tail = buffer[split..].to_string();
                return visible;
            };
            visible.push_str(&buffer[..start]);
            if let Some(close) = steering_marker_close(&buffer, start, &self.sent_messages) {
                buffer = buffer[close + 1..].to_string();
                continue;
            }
            if buffer.len() - start > longest_marker {
                visible.push_str(&strip_final_steering_markers(
                    &buffer[start..],
                    &self.sent_messages,
                ));
                return visible;
            }
            kiro.visible_tail = buffer[start..].to_string();
            return visible;
        }
    }

    pub(super) fn show_held_kiro_text(&mut self, cx: &mut Context<Self>) {
        let held = self.kiro_flush_visible_text();
        if held.is_empty() {
            return;
        }
        self.end_open_thoughts();
        self.append_assistant_text(&held, cx);
        self.measure_message_output(&held, false, cx);
    }

    fn kiro_flush_visible_text(&mut self) -> String {
        let Some(kiro) = self.kiro.as_mut() else {
            return String::new();
        };
        let tail = std::mem::take(&mut kiro.visible_tail);
        strip_final_steering_markers(&tail, &self.sent_messages)
    }

    /// An `_kiro/openExternalUrl` request: the page is shown for the user to
    /// open, which is what the agent asked for.
    pub(super) fn answer_kiro_request(
        &mut self,
        request_id: Value,
        method: &str,
        params: &Value,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.kiro.is_none() || method != OPEN_URL_METHOD {
            return false;
        }
        let Some(connection) = self.connection.clone() else {
            return true;
        };
        let Some(url) = text(params, "url") else {
            connection
                .respond_error(request_id, -32602, "the request has no url")
                .log_err();
            return true;
        };
        if !crate::thread::elicitation::is_web_address(&url) {
            let reason = format!("Flint only opens http and https addresses, not {url}");
            self.push_notice(
                format!("Kiro asked to open a page Flint cannot show: {url}"),
                true,
            );
            connection
                .respond_error(request_id, -32602, &reason)
                .log_err();
            cx.notify();
            return true;
        }
        let server = text(params, "serverName");
        if let Some(kiro) = self.kiro.as_mut()
            && !kiro.external_urls.iter().any(|known| known.url == url)
        {
            kiro.external_urls.push(ExternalUrl {
                url,
                server: server.clone(),
            });
        }
        self.push_notice(
            match server {
                Some(server) => format!("The {server} MCP server asks you to sign in."),
                None => "Kiro asks you to open a page.".to_string(),
            },
            false,
        );
        connection
            .respond(request_id, json!({"success": true}))
            .log_err();
        cx.notify();
        true
    }

    pub fn dismiss_kiro_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.external_urls.retain(|known| known.url != url);
            cx.notify();
        }
    }

    /// Calls one of Kiro's extension methods for this session.
    fn kiro_call(
        &self,
        method: &'static str,
        mut params: Map<String, Value>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Value>> {
        let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id) else {
            return Task::ready(Err(anyhow!("the session has not started")));
        };
        if self.kiro.as_ref().is_some_and(|kiro| !kiro.offers(method)) {
            return Task::ready(Err(anyhow!(
                "This version of Kiro does not offer {method}."
            )));
        }
        // Permission presets belong to the user and the workspace: Kiro
        // turns down a session id for them.
        if !SESSIONLESS_METHODS.contains(&method) {
            params
                .entry("sessionId")
                .or_insert_with(|| json!(session_id.0.as_ref()));
        }
        let response = connection.request::<_, Value>(method, Value::Object(params));
        cx.spawn(async move |_, _| response.await)
    }

    /// Runs a call and reports what it says; `then` reads a successful
    /// answer.
    fn kiro_run(
        &self,
        method: &'static str,
        params: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Value, &mut Context<Self>) + 'static,
    ) {
        self.kiro_run_or(method, params, cx, then, |_, _, _| {});
    }

    /// [`Self::kiro_run`], where `failed` gets what the call failed with.
    fn kiro_run_or(
        &self,
        method: &'static str,
        params: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Value, &mut Context<Self>) + 'static,
        failed: impl FnOnce(&mut Self, SharedString, &mut Context<Self>) + 'static,
    ) {
        let params = match params {
            Value::Object(params) => params,
            _ => Map::new(),
        };
        let call = self.kiro_call(method, params, cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                let error = match result {
                    Ok(response)
                        if response.get("success").and_then(Value::as_bool) == Some(false) =>
                    {
                        text(&response, "message")
                            .unwrap_or_else(|| format!("{method} failed").into())
                    }
                    Ok(response) => {
                        then(this, response, cx);
                        cx.notify();
                        return;
                    }
                    Err(error) => format!("{error:#}").into(),
                };
                failed(this, error.clone(), cx);
                this.push_notice(error, true);
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    fn open_kiro_tab(&mut self, tab: KiroTab, cx: &mut Context<Self>) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.requested_tab = Some(tab);
            cx.notify();
        }
    }

    pub fn take_requested_kiro_tab(&mut self) -> Option<KiroTab> {
        self.kiro.as_mut()?.requested_tab.take()
    }

    /// Whether `input` is a terminal command the window handles itself, which
    /// does not have to wait for the running turn.
    pub(super) fn runs_kiro_command_now(&self, input: &str) -> bool {
        if self.kiro.is_none() {
            return false;
        }
        let Some((name, _)) = parse_command(input) else {
            return false;
        };
        let name = window_command_name(name);
        let waits = waits_for_the_turn(input)
            && self.commands.iter().any(|command| command.name == name)
            && self.is_in_turn()
            && !self.can_start_turn();
        !waits && COMMANDS.iter().any(|(known, _, _)| *known == name)
    }

    /// Runs a terminal command the window handles itself; returns whether
    /// `text` was one. Prompts, skills and unknown commands go to the agent
    /// as text, which is how the terminal sends them too.
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    pub(super) fn run_kiro_command(&mut self, input: &str, cx: &mut Context<Self>) -> bool {
        if !self.runs_kiro_command_now(input) {
            return false;
        }
        let Some((name, args)) = parse_command(input) else {
            return false;
        };
        let name = window_command_name(name);
        let args = args.to_string();
        match name {
            "help" => {
                let lines = COMMANDS
                    .iter()
                    .map(|(name, description, _)| format!("/{name} — {description}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                self.push_notice(lines, false);
            }
            "compact" => self.compact_kiro(Some(args).filter(|args| !args.is_empty()), cx),
            "context" => self.run_kiro_context(&args, cx),
            "usage" => self.kiro_run(
                "_kiro/account/getUsage",
                json!({}),
                cx,
                |this, response, _| {
                    let message = text(&response, "message")
                        .map(|message| message.to_string())
                        .unwrap_or_default();
                    let data = response.get("data").map(usage_lines).unwrap_or_default();
                    let report = [message, data]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    this.push_notice(
                        if report.is_empty() {
                            "Kiro reported no usage.".to_string()
                        } else {
                            report
                        },
                        false,
                    );
                },
            ),
            "clear" => self.new_conversation(cx),
            "chat" => self.run_kiro_chat(&args, cx),
            "tangent" => self.run_kiro_tangent(&args, cx),
            "spawn" => self.spawn_kiro_session(&args, cx),
            "checkpoint" => self.run_kiro_checkpoint(&args, cx),
            "powers" => self.run_kiro_powers(&args, cx),
            "workflow" => self.run_kiro_workflow(&args, cx),
            "jobs" => self.run_kiro_jobs(&args, cx),
            "rewind" => self.open_kiro_tab(KiroTab::Rewind, cx),
            "model" => {
                if !self.run_kiro_model_subcommand(&args, cx) {
                    self.choose_by_command("model", OptionCategory::Model, &args, cx);
                }
            }
            "effort" => self.choose_by_command("effortLevel", OptionCategory::Thinking, &args, cx),
            "agent" => {
                if !self.run_kiro_agent_subcommand(&args, cx) {
                    self.choose_by_command("mode", OptionCategory::Mode, &args, cx);
                }
            }
            "plan" => {
                if args.is_empty() {
                    self.set_option("mode", PLAN_AGENT.into(), cx);
                } else {
                    let message = self.message_with_images(args);
                    self.set_option_then(
                        "mode",
                        PLAN_AGENT.into(),
                        cx,
                        move |this, changed, cx| {
                            if changed {
                                this.send_to_agent(message, cx);
                            } else {
                                this.queue.push(message);
                                this.queue.pause();
                                this.publish(cx);
                                cx.notify();
                            }
                        },
                    );
                }
            }
            "autonomous" => self.set_autonomous(&args, cx),
            "tools" => match args.as_str() {
                "trust-all" => self.set_trust_all_tools(true, cx),
                "" => self.open_kiro_tab(KiroTab::Tools, cx),
                _ => self.push_notice("Usage: /tools [trust-all]", true),
            },
            "mcp" => self.run_kiro_mcp(&args, cx),
            "config" | "sandbox" => self.open_kiro_tab(KiroTab::Tools, cx),
            "session-id" => match self.session_id.clone() {
                Some(id) => self.push_notice(format!("Session id: {}", id.0), false),
                None => self.push_notice("The session has not started.", true),
            },
            "copy" => {
                let last_response = self.entries.iter().rev().find_map(|entry| match entry {
                    ThreadEntry::Assistant { text, .. } if !text.is_empty() => Some(text.clone()),
                    _ => None,
                });
                match last_response {
                    Some(text) => {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                        self.push_notice("Copied Kiro's last response.", false);
                    }
                    None => self.push_notice("Kiro has not responded yet.", true),
                }
            }
            "hooks" => self.refresh_kiro_hooks(true, cx),
            "knowledge" => self.run_kiro_knowledge(&args, cx),
            "code" => {
                let subcommand = args.split_whitespace().next().unwrap_or("status");
                let subcommand = if subcommand == "summary" {
                    "overview"
                } else {
                    subcommand
                };
                self.kiro_run(
                    "_kiro/codeIntelligence",
                    json!({ "subcommand": subcommand }),
                    cx,
                    |this, response, _| {
                        this.push_notice(code_intelligence_report(&response), false)
                    },
                );
            }
            "prompts" => self.open_kiro_tab(KiroTab::Steering, cx),
            "permissions" => {
                if !self.run_kiro_permissions(&args, cx) {
                    self.kiro_run(
                        "_kiro/permissions/presets/list",
                        json!({}),
                        cx,
                        |this, response, _| {
                            if let Some(kiro) = this.kiro.as_mut() {
                                kiro.permission_presets = permission_presets(&response);
                            }
                            this.push_notice(presets_report(&response), false);
                        },
                    );
                }
            }
            "memories" => self.run_kiro_memories(&args, cx),
            "recap" => self.kiro_run("_kiro/session/recap", json!({}), cx, |this, response, _| {
                if let Some(recap) = text(&response, "text") {
                    this.push_notice(format!("Recap: {recap}"), false);
                } else {
                    this.push_notice("Kiro has no recap of this session yet.", false);
                }
            }),
            "rename" | "title" => {
                if args.is_empty() {
                    self.push_notice(format!("Usage: /{name} <title>"), true);
                } else {
                    let title = args.clone();
                    self.kiro_run(
                        "_kiro/session/rename",
                        json!({ "title": title }),
                        cx,
                        move |this, _, cx| {
                            this.title = title.into();
                            cx.emit(ThreadEvent::TitleChanged);
                        },
                    );
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn run_queued_kiro_command(
        &mut self,
        message: &UserMessage,
        cx: &mut Context<Self>,
    ) -> bool {
        if !waits_for_the_turn(&message.text) {
            return false;
        }
        let attached = std::mem::replace(&mut self.pending_images, message.images.clone());
        let ran = self.run_kiro_command(&message.text, cx);
        let unused = std::mem::replace(&mut self.pending_images, attached);
        if ran && !unused.is_empty() {
            self.push_notice(
                "Images do not go with this command, so it left them out.",
                false,
            );
        }
        ran
    }

    /// Starts a turn with `message` even though it was typed as a command.
    fn send_to_agent(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        if self.can_start_turn() {
            self.start_turn(message, cx);
        } else {
            self.queue.push(message);
        }
    }

    fn choose_by_command(
        &mut self,
        option_id: &str,
        category: OptionCategory,
        args: &str,
        cx: &mut Context<Self>,
    ) {
        let option = self
            .options
            .iter()
            .find(|option| option.id == option_id)
            .or_else(|| self.option(category))
            .cloned();
        let Some(option) = option else {
            self.push_notice(
                match category {
                    OptionCategory::Model => {
                        "Kiro has not loaded its models yet. Try again in a moment."
                    }
                    OptionCategory::Thinking => {
                        "Effort is not available on the current model. Select a model that supports effort levels."
                    }
                    _ => "Kiro offers no agents in this session.",
                },
                true,
            );
            return;
        };
        if args.is_empty() {
            self.push_notice(choices_report(&option), false);
            return;
        }
        let Some(choice) = matching_choice(&option, args) else {
            self.push_notice(
                format!(
                    "Unknown {}: {args}. Run /{} to see the choices.",
                    option.name.to_lowercase(),
                    match category {
                        OptionCategory::Model => "model",
                        OptionCategory::Thinking => "effort",
                        _ => "agent",
                    }
                ),
                true,
            );
            return;
        };
        let value = choice.value.clone();
        self.set_option(&option.id, value, cx);
    }

    /// `/autonomous`: the autonomous agent runs shell commands without
    /// asking, so like the terminal it needs the command sandbox.
    fn set_autonomous(&mut self, args: &str, cx: &mut Context<Self>) {
        let current = self
            .options
            .iter()
            .find(|option| option.id == "mode")
            .map(|option| option.current.clone());
        let on = current.as_deref() == Some(AUTONOMOUS_AGENT);
        match args {
            "on" if on => self.push_notice("Autonomous mode is already on", false),
            "off" if !on => self.push_notice("Autonomous mode is already off", false),
            "on" => {
                let sandbox_unavailable = self
                    .kiro
                    .as_ref()
                    .and_then(|kiro| kiro.sandbox.as_ref())
                    .is_some_and(|(status, _)| status != "active" && status != "available");
                if sandbox_unavailable {
                    self.push_notice(
                        "Autonomous mode not enabled: the command sandbox is unavailable on this machine.",
                        true,
                    );
                } else {
                    self.set_option("mode", AUTONOMOUS_AGENT.into(), cx);
                }
            }
            "off" => self.set_option("mode", DEFAULT_AGENT.into(), cx),
            _ => self.push_notice(
                format!(
                    "Autonomous mode is {}. Use /autonomous on or /autonomous off.",
                    if on { "on" } else { "off" }
                ),
                false,
            ),
        }
    }

    pub fn compact_kiro(&mut self, instructions: Option<String>, cx: &mut Context<Self>) {
        let mut params = json!({});
        if let Some(instructions) = instructions {
            params["value"] = json!(instructions);
        }
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.compacting = true;
        }
        let finish = |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(kiro) = this.kiro.as_mut() {
                kiro.compacting = false;
            }
            this.run_waiting_work(cx);
        };
        self.kiro_run_or(
            "_kiro/session/compact",
            params,
            cx,
            move |this, _, cx| finish(this, cx),
            move |this, _, cx| finish(this, cx),
        );
    }

    fn run_kiro_context(&mut self, args: &str, cx: &mut Context<Self>) {
        let mut words = args.split_whitespace();
        let subcommand = words.next().unwrap_or("show");
        let rest = words.collect::<Vec<_>>();
        let force = rest.contains(&"--force");
        let path = rest
            .iter()
            .filter(|word| **word != "--force")
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        match subcommand {
            "show" => {
                self.refresh_kiro_context(cx);
                self.open_kiro_tab(KiroTab::Context, cx);
            }
            "add" | "remove" | "rm" if path.is_empty() => {
                self.push_notice(format!("Usage: /context {subcommand} <path>"), true);
            }
            "add" => self.change_kiro_context(
                json!({"subcommand": "add", "path": path, "force": force}),
                cx,
            ),
            "remove" | "rm" => {
                self.change_kiro_context(json!({"subcommand": "remove", "path": path}), cx)
            }
            "clear" => self.change_kiro_context(json!({"subcommand": "clear"}), cx),
            _ => self.push_notice(
                "Usage: /context [show | add <path> | remove <path> | clear]",
                true,
            ),
        }
    }

    pub fn change_kiro_context(&mut self, mut params: Value, cx: &mut Context<Self>) {
        if params.get("force") == Some(&json!(false))
            && let Some(params) = params.as_object_mut()
        {
            params.remove("force");
        }
        self.kiro_run("_kiro/session/context", params, cx, |this, response, cx| {
            if let Some(message) = text(&response, "message") {
                this.push_notice(message.to_string(), false);
            }
            this.refresh_kiro_context(cx);
        });
    }

    pub fn refresh_kiro_context(&mut self, cx: &mut Context<Self>) {
        self.kiro_run(
            "_kiro/session/context",
            json!({"subcommand": "show"}),
            cx,
            |this, response, _| {
                let Some(kiro) = this.kiro.as_mut() else {
                    return;
                };
                kiro.context_rules = response
                    .get("entries")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| {
                        Some(ContextRule {
                            path: text(entry, "path")?,
                            matched: entry.get("matched").and_then(Value::as_bool) != Some(false),
                        })
                    })
                    .collect();
                let percent = kiro
                    .breakdown
                    .as_ref()
                    .map(|breakdown| breakdown.percent)
                    .or(this.context_percent)
                    .unwrap_or(0.);
                let mut with_usage = response;
                with_usage["usagePercentage"] = json!(percent);
                if let Some(breakdown) = parse_context_breakdown(&with_usage)
                    && !breakdown.parts.is_empty()
                {
                    let threshold = kiro.breakdown.as_ref().and_then(|old| old.threshold);
                    kiro.breakdown = Some(ContextBreakdown {
                        threshold: breakdown.threshold.or(threshold),
                        ..breakdown
                    });
                }
            },
        );
    }

    pub fn refresh_kiro_hooks(&mut self, open: bool, cx: &mut Context<Self>) {
        if open {
            self.open_kiro_tab(KiroTab::Hooks, cx);
        }
        self.kiro_run(
            "_kiro/hooks/list",
            json!({"trigger": "all", "includeDisabled": true}),
            cx,
            |this, response, _| {
                if let Some(kiro) = this.kiro.as_mut() {
                    kiro.hooks = parse_hooks(&response);
                }
            },
        );
    }

    fn run_kiro_knowledge(&mut self, args: &str, cx: &mut Context<Self>) {
        let words: Vec<&str> = args.split_whitespace().collect();
        let subcommand = match words.first().copied().unwrap_or("show") {
            "rm" => "remove",
            other => other,
        };
        let mut params = json!({ "subcommand": subcommand });
        match (subcommand, words.len()) {
            ("add", 3..) => {
                params["name"] = json!(words[1]);
                params["path"] = json!(words[2..].join(" "));
            }
            ("remove", 2..) => params["target"] = json!(words[1..].join(" ")),
            ("update", 2..) => params["path"] = json!(words[1..].join(" ")),
            ("cancel", 2..) => params["operationId"] = json!(words[1]),
            ("add", _) => {
                self.push_notice("Usage: /knowledge add <name> <path>", true);
                return;
            }
            ("remove", _) | ("update", _) => {
                self.push_notice(format!("Usage: /knowledge {subcommand} <path>"), true);
                return;
            }
            _ => {}
        }
        if subcommand == "show" {
            self.open_kiro_tab(KiroTab::Knowledge, cx);
            self.refresh_kiro_knowledge(cx);
            return;
        }
        self.kiro_run("_kiro/knowledge", params, cx, move |this, response, cx| {
            if let Some(message) = text(&response, "message") {
                this.push_notice(message.to_string(), false);
            }
            this.refresh_kiro_knowledge(cx);
        });
    }

    pub fn refresh_kiro_knowledge(&mut self, cx: &mut Context<Self>) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.knowledge.take_if(|knowledge| knowledge.is_err());
        }
        self.kiro_run_or(
            "_kiro/knowledge",
            json!({"subcommand": "show"}),
            cx,
            |this, response, _| {
                if let Some(kiro) = this.kiro.as_mut() {
                    kiro.knowledge = Some(Ok(parse_knowledge(&response)));
                }
            },
            |this, error, _| {
                if let Some(kiro) = this.kiro.as_mut() {
                    kiro.knowledge.get_or_insert(Err(error));
                }
            },
        );
    }

    pub fn run_kiro_knowledge_command(&mut self, args: &str, cx: &mut Context<Self>) {
        self.run_kiro_knowledge(args, cx);
    }

    /// `/rewind`: copies the session up to and including the turn of
    /// `entry_index`, then shows the copy, as the terminal does.
    pub fn rewind_kiro(&mut self, entry_index: usize, cx: &mut Context<Self>) {
        if self.status.is_running() || !self.can_resume() {
            return;
        }
        let Some(message_id) = self
            .kiro
            .as_ref()
            .and_then(|kiro| kiro.message_id(entry_index))
            .cloned()
        else {
            self.push_notice(
                "Kiro has no id for this turn yet, so it cannot rewind to it.",
                true,
            );
            return;
        };
        self.fork_kiro_session(
            json!({"messageId": message_id.as_ref(), "createdReason": "rewind"}),
            self.title.clone(),
            SessionChange::Switched,
            "Rewind failed",
            cx,
        );
    }

    /// Copies the session, then shows the copy as `title`. `meta` tells Kiro
    /// what the copy is for, `change` tells the listeners.
    pub(super) fn fork_kiro_session(
        &mut self,
        meta: Value,
        title: SharedString,
        change: SessionChange,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id) else {
            return;
        };
        let response = connection.request::<_, Value>(
            FORK_METHOD,
            json!({
                "sessionId": session_id.0.as_ref(),
                "cwd": self.directory,
                "_meta": {"kiro": meta},
            }),
        );
        let loading = self.begin_loading(Loading::Fork, cx);
        cx.spawn(async move |this, cx| {
            let forked = response.await.and_then(|response| {
                text(&response, "sessionId")
                    .context("Kiro copied the session but returned no session id")
            });
            this.update(cx, |this, cx| {
                if this.loading_id != loading {
                    if let Ok(id) = forked
                        && this.features.close
                    {
                        this.close_session(schema::SessionId::new(id.to_string()), cx);
                    }
                    return;
                }
                match forked {
                    Ok(id) => this.load_session(
                        super::sessions::PastSession {
                            id,
                            cwd: this.directory.clone(),
                            title: Some(title),
                            updated_at: None,
                        },
                        false,
                        change,
                        cx,
                    ),
                    Err(error) => this.finish_loading(
                        LoadingEnd::Failed(format!("{failure}: {error:#}").into()),
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether the user message at `entry_index` can be rewound to.
    pub fn can_rewind_kiro(&self, entry_index: usize) -> bool {
        self.kiro
            .as_ref()
            .is_some_and(|kiro| kiro.can_rewind && kiro.message_id(entry_index).is_some())
            && !self.status.is_running()
    }

    /// The commands Kiro lists that its terminal shows: prompts and skills,
    /// as the Steering tab lists them too.
    pub(super) fn note_kiro_prompts(&mut self) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.prompts = self.agent_commands.clone();
        }
    }

    pub(super) fn decorate_kiro_options(&mut self, raw: &[schema::SessionConfigOption]) {
        if self.kiro.is_some() {
            decorate_options(&mut self.options, raw);
            drop_unloaded_models(&mut self.options, raw);
        }
        self.name_kiro_approvals();
        if self.harness == Harness::Omp {
            super::omp::decorate_options(&mut self.options);
        }
        self.show_yolo();
    }

    /// Names what Autopilot does in this session, which depends on the permissions Kiro gave it.
    fn name_kiro_approvals(&mut self) {
        let Some(kiro) = &self.kiro else {
            return;
        };
        let (name, description) = if kiro.approves_for_me {
            (
                "Approve for me",
                "Kiro allows what it finds safe and asks when it isn't sure",
            )
        } else if !kiro.granted_presets.is_empty() {
            (
                "Ask before commands",
                "Read and edit files in the folder, ask before running commands",
            )
        } else {
            (
                "Ask for approval",
                "Ask about everything your permission rules don't allow",
            )
        };
        for option in &mut self.options {
            if option.id == AUTOPILOT_OPTION {
                super::offer_yolo(option, "on", name, description);
            }
        }
    }

    /// Takes what the answer that opened a session says of its permissions. `granted` are the
    /// presets Kiro took for the session.
    pub(super) fn note_kiro_permissions(
        &mut self,
        granted: &'static [&'static str],
        session: &Value,
    ) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.granted_presets = granted;
            kiro.approves_for_me = session
                .pointer("/_meta/kiro/presetStores")
                .and_then(Value::as_array)
                .is_some_and(|stores| stores.iter().any(commands::has_approve_for_me));
        }
    }

    pub(super) fn set_approves_for_me(&mut self, approves: bool) {
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.approves_for_me = approves;
            self.name_kiro_approvals();
            self.options_have_changed = true;
        }
    }

    /// The tokens Kiro reported for the turn that ends, which its prompt
    /// response leaves out.
    pub(super) fn take_kiro_turn_usage(&mut self) -> Option<schema::Usage> {
        self.kiro.as_mut()?.turn_usage.take()
    }
}

/// The tokens of a `turn_completion`, which Kiro puts at its top level or
/// under `tokenUsage`, `usage` or `metrics`.
/// A `_kiro/tools/didChange`'s tool tags.
pub fn parse_tool_tags(params: &Value) -> Vec<ToolTag> {
    params
        .get("tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|tag| {
            Some(ToolTag {
                tag: text(tag, "tag")?,
                source: text(tag, "source").unwrap_or_else(|| "builtin".into()),
                description: text(tag, "description"),
            })
        })
        .collect()
}

/// A `_kiro/steering/documents_changed`'s documents.
pub fn parse_steering_documents(params: &Value) -> Vec<SteeringDocument> {
    params
        .get("documents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|document| {
            Some(SteeringDocument {
                name: text(document, "name")?,
                scope: text(document, "scope"),
                inclusion: text(document, "inclusion"),
                uri: text(document, "uri"),
            })
        })
        .collect()
}

/// A `_kiro/powers/items_changed`'s powers, by name or id.
pub fn parse_powers(params: &Value) -> Vec<SharedString> {
    params
        .get("powers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|power| text(power, "name").or_else(|| text(power, "id")))
        .collect()
}

/// What a `model_fallback` or `model_fallback_promoted` session info says
/// about the main turn; a subagent's fallback is not shown.
pub fn fallback_notice(info: &Value, kind: &str) -> Option<String> {
    if info.get("agentSubtaskId").and_then(Value::as_str).is_some() {
        return None;
    }
    let from = text(info, "from").unwrap_or_else(|| "the model".into());
    let cause = match info.get("trigger").and_then(Value::as_str) {
        Some("refusal") => "refused",
        Some("availability") => "is unavailable",
        _ => "failed",
    };
    Some(match text(info, "to") {
        Some(to) if kind == "model_fallback_promoted" => {
            format!("{to} now answers for {from} in this session.")
        }
        Some(to) => format!("{from} {cause}; {to} answered instead."),
        None => format!("{from} {cause}."),
    })
}

pub fn parse_turn_usage(info: &Value) -> Option<schema::Usage> {
    let source = ["tokenUsage", "usage", "metrics"]
        .into_iter()
        .filter_map(|key| info.get(key).filter(|value| value.is_object()))
        .find(|value| value.get("outputTokens").is_some())
        .unwrap_or(info);
    let tokens = |key: &str| source.get(key).and_then(Value::as_u64);
    let output = tokens("outputTokens")?;
    let input = tokens("inputTokens")
        .or_else(|| tokens("uncachedInputTokens"))
        .unwrap_or(0);
    let cache_read = tokens("cacheReadInputTokens").or_else(|| tokens("cachedTokens"));
    let cache_write = tokens("cacheWriteInputTokens");
    let total = tokens("totalTokens").unwrap_or(input + output);
    Some(
        schema::Usage::new(total, input, output)
            .cached_read_tokens(cache_read)
            .cached_write_tokens(cache_write),
    )
}

/// The id Kiro gives a user message it reports.
pub(super) fn message_id_of(meta: Option<&Map<String, Value>>) -> Option<String> {
    Some(text(meta?.get("kiro")?, "messageId")?.to_string())
}

/// Why a tool did not run, which Kiro says in `_meta.kiro.failureReason`:
/// `cancelled`, `denied`, or `error` for a tool that went wrong.
pub(super) fn tool_failure(meta: Option<&Map<String, Value>>) -> Option<ToolFailure> {
    match meta?.get("kiro")?.get("failureReason")?.as_str()? {
        "cancelled" => Some(ToolFailure::Cancelled),
        "denied" => Some(ToolFailure::Denied),
        _ => None,
    }
}

fn parse_hooks(params: &Value) -> Vec<Hook> {
    params
        .get("hooks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|hook| {
            let meta = hook.get("_meta");
            let action = hook.get("action");
            Some(Hook {
                name: text(hook, "name")?,
                trigger: meta
                    .and_then(|meta| text(meta, "trigger"))
                    .or_else(|| text(hook, "trigger")),
                action: action
                    .and_then(|action| text(action, "command").or_else(|| text(action, "prompt")))
                    .unwrap_or_default(),
                matcher: meta
                    .and_then(|meta| text(meta, "matcher"))
                    .or_else(|| text(hook, "matcher")),
                enabled: meta
                    .and_then(|meta| meta.get("enabled"))
                    .or_else(|| hook.get("enabled"))
                    .and_then(Value::as_bool)
                    != Some(false),
            })
        })
        .collect()
}

fn parse_knowledge(response: &Value) -> Vec<KnowledgeEntry> {
    response
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = text(entry, "name")
                .or_else(|| text(entry, "description"))
                .or_else(|| text(entry, "path"))?;
            let detail = [
                text(entry, "path"),
                entry
                    .get("itemCount")
                    .or_else(|| entry.get("fileCount"))
                    .and_then(Value::as_u64)
                    .map(|count| SharedString::from(format!("{count} files"))),
                text(entry, "indexType"),
            ]
            .into_iter()
            .flatten()
            .filter(|part| *part != name)
            .map(|part| part.to_string())
            .collect::<Vec<_>>()
            .join(" · ");
            Some(KnowledgeEntry {
                name,
                detail: (!detail.is_empty()).then(|| detail.into()),
            })
        })
        .collect()
}

/// The language servers `/code status` reports, and whether the index is
/// built.
fn code_intelligence_report(response: &Value) -> String {
    let Some(status) = response.get("status") else {
        return text(response, "message")
            .map(|message| message.to_string())
            .unwrap_or_else(|| "Code intelligence reported nothing.".to_string());
    };
    let initialized = status.get("initialized").and_then(Value::as_bool) == Some(true);
    let mut lines = vec![if initialized {
        "Code intelligence is initialized.".to_string()
    } else {
        "Code intelligence is not initialized. Run /code init.".to_string()
    }];
    for server in status
        .get("lspServers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(name), Some(state)) = (text(server, "name"), text(server, "status")) else {
            continue;
        };
        let languages = server
            .get("languages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("{name} ({languages}): {}", state.replace('_', " ")));
    }
    lines.join("\n")
}

fn usage_lines(data: &Value) -> String {
    let mut lines = Vec::new();
    if let Some(plan) = text(data, "planName") {
        lines.push(format!("Plan: {plan}"));
    }
    let breakdown = data
        .get("usageBreakdowns")
        .and_then(Value::as_array)
        .and_then(|breakdowns| {
            breakdowns
                .iter()
                .find(|breakdown| {
                    breakdown
                        .get("resourceType")
                        .and_then(Value::as_str)
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("CREDIT"))
                })
                .or_else(|| breakdowns.first())
        });
    if let Some(breakdown) = breakdown {
        let label = text(breakdown, "displayName").unwrap_or_else(|| "Credits".into());
        let used = usage_amount(breakdown.get("used"));
        let limit = usage_amount(breakdown.get("limit"));
        let percent = breakdown.get("percentage").and_then(Value::as_f64);
        let line = match (used, limit) {
            (Some(used), Some(limit)) => Some(format!(
                "{label}: {used} used of {limit} included{}",
                percent
                    .map(|percent| format!(" ({})", usage_percent(percent)))
                    .unwrap_or_default()
            )),
            (Some(used), None) => Some(format!("{label}: {used} used")),
            (None, Some(limit)) => Some(format!("{label}: {limit} included")),
            (None, None) => None,
        };
        if let Some(line) = line {
            lines.push(line);
        }
    }
    if let Some(reset) = text(data, "billingCycleReset") {
        lines.push(format!("Resets: {reset}"));
    }
    if let Some(bonuses) = data.get("bonusCredits").and_then(Value::as_array) {
        for bonus in bonuses {
            let name = text(bonus, "name");
            let used = usage_amount(bonus.get("used"));
            let total = usage_amount(bonus.get("total"));
            let quantity = match (used, total) {
                (Some(used), Some(total)) => Some(format!("{used} used of {total}")),
                (Some(used), None) => Some(format!("{used} used")),
                (None, Some(total)) => Some(format!("{total} total")),
                (None, None) => None,
            };
            let days = bonus.get("daysUntilExpiry").and_then(Value::as_u64);
            let mut line = match name {
                Some(name) => format!("Bonus credits: {name}"),
                None => "Bonus credits".to_string(),
            };
            if let Some(quantity) = &quantity {
                line.push_str(&format!(" — {quantity}"));
            }
            if let Some(days) = days {
                line.push_str(&format!(
                    " ({} left)",
                    if days == 1 {
                        "1 day".to_string()
                    } else {
                        format!("{days} days")
                    }
                ));
            }
            if quantity.is_some() || days.is_some() {
                lines.push(line);
            }
        }
    }
    if let Some(enabled) = data.get("overagesEnabled").and_then(Value::as_bool) {
        lines.push(format!(
            "Overages: {}",
            if enabled { "enabled" } else { "disabled" }
        ));
    }
    if let Some(capable) = data.get("overageCapable").and_then(Value::as_bool) {
        lines.push(format!(
            "Overage capable: {}",
            if capable { "yes" } else { "no" }
        ));
    }
    lines.join("\n")
}

fn usage_amount(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if let Some(integer) = value.as_i64() {
        return Some(integer.to_string());
    }
    let number = value.as_f64()?;
    Some(if number.fract() == 0. {
        format!("{number:.0}")
    } else {
        format!("{number}")
    })
}

fn usage_percent(percent: f64) -> String {
    if percent.fract() == 0. {
        format!("{percent:.0}%")
    } else {
        format!("{percent}%")
    }
}

/// The name [`COMMANDS`] has for a command.
fn window_command_name(name: &str) -> &str {
    if name == "resume" { "chat" } else { name }
}

fn waits_for_the_turn(text: &str) -> bool {
    match parse_command(text) {
        Some(("compact" | "clear", _)) => true,
        Some(("plan", args)) => !args.is_empty(),
        _ => false,
    }
}

fn is_kiro_review(tool: &ToolEntry) -> bool {
    tool.raw_input
        .as_ref()
        .and_then(|input| input.get("type"))
        .and_then(Value::as_str)
        == Some(TURN_APPROVAL)
}

fn kiro_edit_diff(title: Option<&str>, raw_input: Option<&Value>) -> Option<schema::Diff> {
    let input = raw_input?;
    let path = input
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())?;
    if let Some(new_text) = input.get("newStr").and_then(Value::as_str) {
        // Without an old text this would be a whole file, but it is put into one.
        let old_text = input
            .get("oldStr")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Some(
            schema::Diff::new(path.to_string(), new_text.to_string())
                .old_text(old_text.to_string()),
        );
    }
    let written = input
        .get("text")
        .and_then(Value::as_str)
        .filter(|_| title == Some(WRITE_FILE_TITLE))?;
    Some(schema::Diff::new(path.to_string(), written.to_string()))
}

fn is_placeholder_diff(content: &schema::ToolCallContent) -> bool {
    matches!(
        content,
        schema::ToolCallContent::Diff(diff)
            if diff.path.as_os_str().is_empty()
                || diff.new_text.is_empty()
                    && diff.old_text.as_ref().is_none_or(|old| old.is_empty())
    )
}

fn sent_diff(diff: &ComputedDiff) -> schema::Diff {
    schema::Diff::new(diff.file.path.clone(), diff.file.new_text.clone())
        .old_text(diff.file.old_text.clone())
}

fn kiro_edit_content(
    content: Option<&[schema::ToolCallContent]>,
    title: Option<&str>,
    raw_input: Option<&Value>,
    previous: Option<&ToolEntry>,
) -> Option<Vec<schema::ToolCallContent>> {
    let given = content.unwrap_or_default();
    let has_placeholder = given.iter().any(is_placeholder_diff);
    let has_diff = given.iter().any(|content| {
        matches!(content, schema::ToolCallContent::Diff(_)) && !is_placeholder_diff(content)
    });
    let title = title.or_else(|| previous.map(|tool| tool.title.as_ref()));
    let restored = if has_diff {
        Vec::new()
    } else if let Some(diff) = kiro_edit_diff(title, raw_input) {
        vec![diff]
    } else {
        match previous.filter(|_| content.is_some()) {
            Some(tool) if !tool.diffs.is_empty() => tool.diffs.iter().map(sent_diff).collect(),
            Some(tool) => kiro_edit_diff(title, tool.raw_input.as_ref())
                .into_iter()
                .collect(),
            None => Vec::new(),
        }
    };
    if restored.is_empty() && !has_placeholder {
        return None;
    }
    Some(
        given
            .iter()
            .filter(|content| !is_placeholder_diff(content))
            .cloned()
            .chain(restored.into_iter().map(schema::ToolCallContent::Diff))
            .collect(),
    )
}

fn kiro_call_content(
    tool_call: &schema::ToolCall,
    previous: Option<&ToolEntry>,
) -> Option<Vec<schema::ToolCallContent>> {
    kiro_edit_content(
        Some(&tool_call.content),
        Some(&tool_call.title),
        tool_call.raw_input.as_ref(),
        previous,
    )
}

fn kiro_edit_tool_update(
    update: &schema::ToolCallUpdate,
    previous: Option<&ToolEntry>,
) -> Option<schema::ToolCallUpdate> {
    let content = kiro_edit_content(
        update.fields.content.as_deref(),
        update.fields.title.as_deref(),
        update.fields.raw_input.as_ref(),
        previous,
    )?;
    let mut update = update.clone();
    update.fields.content = Some(content);
    Some(update)
}

fn steering_marker_close(text: &str, start: usize, sent: &[SentMessage]) -> Option<usize> {
    if let Some(colon) = text[start..].find(": ") {
        let content = start + colon + 2;
        let close = sent.iter().find_map(|sent| {
            let rest = text[content..].strip_prefix(sent.text.as_str())?;
            rest.starts_with(']').then_some(content + sent.text.len())
        });
        if close.is_some() {
            return close;
        }
    }
    let mut depth = 0usize;
    for (offset, character) in text[start..].char_indices() {
        match character {
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(start + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn trailing_steering_prefix(text: &str) -> usize {
    let mut hold = 0;
    for length in 1..=STEERING_MARKER_START.len().min(text.len()) {
        let start = text.len() - length;
        if text.is_char_boundary(start) && &text[start..] == &STEERING_MARKER_START[..length] {
            hold = length;
        }
    }
    hold
}

fn strip_final_steering_markers(text: &str, sent: &[SentMessage]) -> String {
    let mut visible = String::new();
    let mut position = 0;
    while let Some(relative) = text[position..].find(STEERING_MARKER_START) {
        let start = position + relative;
        visible.push_str(&text[position..start]);
        let close = steering_marker_close(text, start, sent)
            .or_else(|| text[start..].find(']').map(|offset| start + offset));
        match close {
            Some(close) => position = close + 1,
            None => {
                visible.push_str(&text[start..]);
                return visible;
            }
        }
    }
    visible.push_str(&text[position..]);
    visible
}

pub mod checkpoints;
pub mod commands;
#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod matrix_tests;
#[cfg(test)]
mod tests;
