use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use gpui::SharedString;
use ui::IconName;

use crate::acp::AgentCommand;

/// A command-line coding agent the agents window can chat with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Harness {
    ClaudeCode,
    Codex,
    KiroCli,
    Omp,
}

impl Harness {
    /// In the order the composer offers them.
    pub const ALL: [Harness; 4] = [
        Harness::KiroCli,
        Harness::Omp,
        Harness::ClaudeCode,
        Harness::Codex,
    ];

    /// The harness whose [`Self::program`] is `program`.
    pub fn from_program(program: &str) -> Option<Harness> {
        Harness::ALL
            .into_iter()
            .find(|harness| harness.program() == program)
    }

    pub fn name(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "Claude Code",
            Harness::Codex => "Codex",
            Harness::KiroCli => "Kiro CLI",
            Harness::Omp => "omp",
        }
    }

    pub fn program(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "claude",
            Harness::Codex => "codex",
            Harness::KiroCli => "kiro-cli",
            Harness::Omp => "omp",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Harness::ClaudeCode => IconName::AiClaude,
            Harness::Codex => IconName::AiOpenAi,
            Harness::KiroCli => IconName::Sparkle,
            Harness::Omp => IconName::Terminal,
        }
    }

    pub fn install_hint(self) -> &'static str {
        match self {
            Harness::ClaudeCode => {
                "npm install -g @anthropic-ai/claude-code @agentclientprotocol/claude-agent-acp"
            }
            Harness::Codex => "npm install -g @openai/codex @agentclientprotocol/codex-acp",
            Harness::KiroCli => "curl -fsSL https://cli.kiro.dev/install | bash",
            Harness::Omp => "bun install -g @oh-my-pi/pi-coding-agent",
        }
    }

    /// How to start the harness as an Agent Client Protocol server, or `None`
    /// when what it needs is not installed. `locate` finds a program on the
    /// user's `PATH`.
    ///
    /// Claude Code and Codex speak the protocol through adapters that drive
    /// the user's own CLI, so they keep its login and settings.
    pub fn acp_command(self, locate: impl Fn(&str) -> Option<PathBuf>) -> Option<AgentCommand> {
        let program = locate(self.program())?;
        let adapter = |adapter: &str, package: &str, variable: &str| {
            let environment = vec![(variable.to_string(), program.to_string_lossy().into_owned())];
            if let Some(adapter) = locate(adapter) {
                return Some(AgentCommand {
                    program: adapter,
                    arguments: Vec::new(),
                    environment,
                });
            }
            Some(AgentCommand {
                program: locate("npx")?,
                arguments: vec!["-y".to_string(), package.to_string()],
                environment,
            })
        };
        match self {
            Harness::KiroCli => Some(AgentCommand {
                arguments: ["acp", "--agent-engine=v3", "--auth-method=cli"]
                    .map(String::from)
                    .to_vec(),
                program,
                environment: Vec::new(),
            }),
            Harness::Omp => Some(AgentCommand {
                program,
                arguments: vec!["acp".to_string()],
                // Without a terminal omp's tools would wait on a pty nobody reads.
                environment: vec![("PI_NO_PTY".to_string(), "1".to_string())],
            }),
            Harness::ClaudeCode => adapter(
                "claude-agent-acp",
                "@agentclientprotocol/claude-agent-acp",
                "CLAUDE_CODE_EXECUTABLE",
            ),
            Harness::Codex => adapter("codex-acp", "@agentclientprotocol/codex-acp", "CODEX_PATH"),
        }
    }
}

/// Finds the harness's executable on a `PATH`-style search list.
pub fn find_program(program: &str, search_path: Option<OsString>, cwd: &Path) -> Option<PathBuf> {
    which::which_in(program, search_path, cwd).ok()
}

pub fn session_title(prompt: Option<&str>) -> SharedString {
    const MAX_TITLE_CHARS: usize = 48;
    let Some(prompt) =
        prompt.and_then(|prompt| prompt.lines().map(str::trim).find(|line| !line.is_empty()))
    else {
        return crate::thread::UNTITLED.into();
    };
    if prompt.chars().count() <= MAX_TITLE_CHARS {
        return prompt.to_string().into();
    }
    let mut title: String = prompt.chars().take(MAX_TITLE_CHARS - 1).collect();
    title.push('…');
    title.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harnesses_are_offered_kiro_first_and_found_by_program() {
        assert_eq!(
            Harness::ALL,
            [
                Harness::KiroCli,
                Harness::Omp,
                Harness::ClaudeCode,
                Harness::Codex
            ]
        );
        for harness in Harness::ALL {
            assert_eq!(Harness::from_program(harness.program()), Some(harness));
        }
        assert_eq!(Harness::from_program("vim"), None);
    }

    #[test]
    fn harnesses_start_as_protocol_servers() {
        let installed = |programs: &'static [&'static str]| {
            move |program: &str| {
                programs
                    .contains(&program)
                    .then(|| PathBuf::from(format!("/bin/{program}")))
            }
        };
        let command = |command: Option<AgentCommand>| {
            command.map(|command| {
                let mut words = vec![command.program.to_string_lossy().into_owned()];
                words.extend(command.arguments);
                words.extend(
                    command
                        .environment
                        .into_iter()
                        .map(|(name, value)| format!("{name}={value}")),
                );
                words.join(" ")
            })
        };
        let everything = installed(&["kiro-cli", "omp", "claude", "codex", "npx", "codex-acp"]);
        assert_eq!(
            command(Harness::KiroCli.acp_command(&everything)).as_deref(),
            Some("/bin/kiro-cli acp --agent-engine=v3 --auth-method=cli")
        );
        assert_eq!(
            command(Harness::Omp.acp_command(&everything)).as_deref(),
            Some("/bin/omp acp PI_NO_PTY=1")
        );
        assert_eq!(
            command(Harness::ClaudeCode.acp_command(&everything)).as_deref(),
            Some(
                "/bin/npx -y @agentclientprotocol/claude-agent-acp CLAUDE_CODE_EXECUTABLE=/bin/claude"
            )
        );
        assert_eq!(
            command(Harness::Codex.acp_command(&everything)).as_deref(),
            Some("/bin/codex-acp CODEX_PATH=/bin/codex")
        );
        assert_eq!(
            command(Harness::KiroCli.acp_command(installed(&["omp"]))),
            None
        );
        assert_eq!(
            command(Harness::ClaudeCode.acp_command(installed(&["claude"]))),
            None,
            "the adapter needs npx when it is not installed"
        );
    }

    #[test]
    fn session_titles_come_from_the_first_prompt_line() {
        assert_eq!(session_title(None).as_ref(), "New session");
        assert_eq!(
            session_title(Some("\n  Add tests \nmore")).as_ref(),
            "Add tests"
        );
        let long = "a".repeat(80);
        let title = session_title(Some(&long));
        assert_eq!(title.chars().count(), 48);
        assert!(title.ends_with('…'));
    }

    #[test]
    fn programs_are_found_on_the_search_path() {
        let directory =
            std::env::temp_dir().join(format!("agents-window-path-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let program = directory.join("fake-harness");
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let found = find_program(
            "fake-harness",
            Some(directory.clone().into_os_string()),
            &directory,
        );
        std::fs::remove_dir_all(&directory).unwrap();
        assert_eq!(found, Some(program));
        assert_eq!(
            find_program("fake-harness", Some(OsString::new()), Path::new("/")),
            None
        );
    }
}
