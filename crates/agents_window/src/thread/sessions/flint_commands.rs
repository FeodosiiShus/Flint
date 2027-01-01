//! The terminal commands Flint runs itself, which no adapter lists:
//! `/resume`, `/clear` and the screens of the terminal UI.

use super::{AgentThread, SlashCommand};
use crate::harness::Harness;

/// A terminal command the adapter leaves out, which Flint runs itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlintCommand {
    /// `/resume`: pick a past conversation.
    Resume,
    /// Claude Code's `/clear` and Codex's `/new`.
    NewConversation,
    /// `/diff`: what the session changed.
    ShowChanges,
    /// Claude Code's `/memory`, `/agents`, `/permissions` and `/hooks`,
    /// whose terminal screens edit these files.
    OpenFile(ClaudeFile),
}

/// The files Claude Code's settings screens edit, in the session's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeFile {
    /// `CLAUDE.md`, the project memory.
    Memory,
    /// `.claude/agents`, the project's subagents.
    Agents,
    /// `.claude/settings.json`, which holds permission rules and hooks.
    Settings,
}

impl ClaudeFile {
    pub fn path(self) -> &'static str {
        match self {
            Self::Memory => "CLAUDE.md",
            Self::Agents => ".claude/agents",
            Self::Settings => ".claude/settings.json",
        }
    }
}

/// Every Flint command: its name, what it does, and for which harnesses.
pub(crate) const FLINT_COMMANDS: &[(&str, &str, FlintCommand, &[Harness])] = &[
    (
        "clear",
        "Clear conversation history and start fresh",
        FlintCommand::NewConversation,
        &[Harness::ClaudeCode, Harness::Codex],
    ),
    (
        "new",
        "Start a new chat during a conversation",
        FlintCommand::NewConversation,
        &[Harness::Codex],
    ),
    (
        "resume",
        "Resume a past conversation",
        FlintCommand::Resume,
        &[Harness::ClaudeCode, Harness::Codex, Harness::Omp],
    ),
    (
        "diff",
        "Show the changes the session made",
        FlintCommand::ShowChanges,
        &[Harness::ClaudeCode, Harness::Codex, Harness::Omp],
    ),
    (
        "memory",
        "Edit the project memory, CLAUDE.md",
        FlintCommand::OpenFile(ClaudeFile::Memory),
        &[Harness::ClaudeCode],
    ),
    (
        "agents",
        "Manage the project's subagents in .claude/agents",
        FlintCommand::OpenFile(ClaudeFile::Agents),
        &[Harness::ClaudeCode],
    ),
    (
        "permissions",
        "Edit permission rules in .claude/settings.json",
        FlintCommand::OpenFile(ClaudeFile::Settings),
        &[Harness::ClaudeCode],
    ),
    (
        "hooks",
        "Edit hooks in .claude/settings.json",
        FlintCommand::OpenFile(ClaudeFile::Settings),
        &[Harness::ClaudeCode],
    ),
];

impl AgentThread {
    /// The terminal's commands that the agent does not list itself:
    /// claude-agent-acp hides `/clear` and the screens of the terminal UI,
    /// and neither adapter has `/resume` or `/diff`.
    fn flint_command_table(
        &self,
    ) -> impl Iterator<Item = (&'static str, &'static str, FlintCommand)> {
        FLINT_COMMANDS
            .iter()
            .filter(|(_, _, command, harnesses)| {
                harnesses.contains(&self.harness)
                    && (*command != FlintCommand::Resume || self.can_resume())
            })
            .filter(|(name, ..)| {
                !self
                    .agent_commands
                    .iter()
                    .any(|command| command.name == *name)
            })
            .map(|(name, description, command, _)| (*name, *description, *command))
    }

    pub(in crate::thread) fn flint_commands(&self) -> Vec<SlashCommand> {
        self.flint_command_table()
            .map(|(name, description, _)| SlashCommand {
                name: name.into(),
                description: description.into(),
                hint: None,
            })
            .collect()
    }

    /// The Flint command `text` runs, when it is only that command.
    pub fn flint_command(&self, text: &str) -> Option<FlintCommand> {
        let name = text.trim().strip_prefix('/')?;
        if name.contains(char::is_whitespace) {
            return None;
        }
        self.flint_command_table()
            .find(|(command_name, ..)| *command_name == name)
            .map(|(_, _, command)| command)
    }
}
