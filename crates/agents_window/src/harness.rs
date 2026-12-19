use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use gpui::SharedString;
use ui::IconName;
use util::shell::ShellKind;

use crate::acp::AgentCommand;

/// A command-line coding agent the agents window can run in a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Harness {
    ClaudeCode,
    Codex,
    KiroCli,
    Omp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HarnessModel {
    /// The value passed to the harness's model flag; empty for the harness's
    /// own default.
    pub id: SharedString,
    pub label: SharedString,
}

impl HarnessModel {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }

    pub fn harness_default() -> Self {
        Self::new("", "Default model")
    }
}

impl Harness {
    pub const ALL: [Harness; 4] = [
        Harness::ClaudeCode,
        Harness::Codex,
        Harness::KiroCli,
        Harness::Omp,
    ];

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

    /// Whether a foreground process with this command name is the harness;
    /// Kiro CLI hands its chat to a `kiro-cli-chat` child.
    pub fn runs_as(self, command: &str) -> bool {
        let program = self.program();
        command == program
            || command
                .strip_prefix(program)
                .is_some_and(|suffix| suffix.starts_with('-'))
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
            Harness::ClaudeCode => "npm install -g @anthropic-ai/claude-code",
            Harness::Codex => "npm install -g @openai/codex",
            Harness::KiroCli => "curl -fsSL https://cli.kiro.dev/install | bash",
            Harness::Omp => "bun install -g @oh-my-pi/pi-coding-agent",
        }
    }

    /// Models offered before the harness reports its own list. The first entry
    /// lets the harness pick its configured default.
    pub fn known_models(self) -> Vec<HarnessModel> {
        let mut models = vec![HarnessModel::harness_default()];
        match self {
            Harness::ClaudeCode => models.extend([
                HarnessModel::new("opus", "Opus"),
                HarnessModel::new("sonnet", "Sonnet"),
                HarnessModel::new("haiku", "Haiku"),
                HarnessModel::new("fable", "Fable"),
                HarnessModel::new("opusplan", "Opus plan, Sonnet build"),
            ]),
            Harness::KiroCli => models.push(HarnessModel::new("auto", "Auto")),
            Harness::Codex | Harness::Omp => {}
        }
        models
    }

    /// The command that prints the models the harness can use right now, as
    /// JSON, for harnesses whose model list changes with the account.
    pub fn list_models_command(self) -> Option<&'static [&'static str]> {
        match self {
            Harness::ClaudeCode => None,
            Harness::Codex => Some(&["debug", "models"]),
            Harness::KiroCli => Some(&["chat", "--list-models", "--format", "json"]),
            Harness::Omp => Some(&["models", "--json"]),
        }
    }

    /// Reads the output of [`Self::list_models_command`], keeping the
    /// harness default first.
    pub fn parse_models(self, output: &str) -> anyhow::Result<Vec<HarnessModel>> {
        let json: serde_json::Value = serde_json::from_str(output.trim())?;
        let entries = json
            .get("models")
            .and_then(serde_json::Value::as_array)
            .or_else(|| json.as_array())
            .ok_or_else(|| anyhow::anyhow!("{} printed no model list", self.name()))?;
        let mut models = vec![HarnessModel::harness_default()];
        for entry in entries {
            let model = match entry {
                serde_json::Value::String(id) => Some(HarnessModel::new(id.clone(), id.clone())),
                serde_json::Value::Object(fields) => {
                    let text = |key: &str| {
                        fields
                            .get(key)
                            .and_then(serde_json::Value::as_str)
                            .filter(|value| !value.is_empty())
                    };
                    if text("visibility").is_some_and(|visibility| visibility != "list") {
                        continue;
                    }
                    let id = ["selector", "slug", "model_id", "modelId", "id"]
                        .into_iter()
                        .find_map(text);
                    let label = ["display_name", "name", "model_name", "modelName"]
                        .into_iter()
                        .find_map(text);
                    id.map(|id| HarnessModel::new(id.to_string(), label.unwrap_or(id).to_string()))
                }
                _ => None,
            };
            if let Some(model) = model
                && !models.iter().any(|existing| existing.id == model.id)
            {
                models.push(model);
            }
        }
        anyhow::ensure!(models.len() > 1, "{} listed no models", self.name());
        Ok(models)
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

    /// The arguments after the program name that start an interactive session.
    pub fn arguments(self, model: Option<&str>, prompt: Option<&str>) -> Vec<String> {
        let mut arguments = Vec::new();
        if self == Harness::KiroCli {
            arguments.push("chat".to_string());
        }
        if let Some(model) = model.filter(|model| !model.is_empty()) {
            arguments.push(
                match self {
                    Harness::Codex => "-m",
                    Harness::ClaudeCode | Harness::KiroCli | Harness::Omp => "--model",
                }
                .to_string(),
            );
            arguments.push(model.to_string());
        }
        if let Some(prompt) = prompt.map(str::trim).filter(|prompt| !prompt.is_empty()) {
            arguments.push(prompt.to_string());
        }
        arguments
    }

    /// The line typed into the session's shell, so the harness runs with the
    /// user's login environment and the shell stays when it exits.
    pub fn shell_command(
        self,
        model: Option<&str>,
        prompt: Option<&str>,
        shell_kind: ShellKind,
    ) -> String {
        let mut arguments = self.arguments(model, None);
        if let Some(prompt) = prompt.map(str::trim).filter(|prompt| !prompt.is_empty()) {
            // A prompt such as "-h" must not be read as a flag.
            arguments.push("--".to_string());
            arguments.push(prompt.to_string());
        }
        std::iter::once(self.program().to_string())
            .chain(arguments)
            .map(|argument| quote(&argument, shell_kind))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn quote(argument: &str, shell_kind: ShellKind) -> String {
    // `[`, `]` and `=` are left out because zsh globs and expands them.
    let is_plain = !argument.is_empty()
        && argument
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_./:@+,%".contains(character));
    if is_plain {
        return argument.to_string();
    }
    match shell_kind {
        ShellKind::Fish => format!("'{}'", argument.replace('\\', r"\\").replace('\'', r"\'")),
        // csh expands `!` and ends a word at a newline even inside quotes.
        ShellKind::Csh | ShellKind::Tcsh => format!(
            "'{}'",
            argument
                .replace('\'', r"'\''")
                .replace('!', r"\!")
                .replace('\n', "\\\n")
        ),
        ShellKind::Rc => format!("'{}'", argument.replace('\'', "''")),
        ShellKind::Posix => posix_quote(argument),
        ShellKind::PowerShell
        | ShellKind::Pwsh
        | ShellKind::Nushell
        | ShellKind::Cmd
        | ShellKind::Xonsh
        | ShellKind::Elvish => shell_kind
            .try_quote(argument)
            .map(|quoted| quoted.into_owned())
            .unwrap_or_else(|| posix_quote(argument)),
    }
}

fn posix_quote(argument: &str) -> String {
    format!("'{}'", argument.replace('\'', r"'\''"))
}

/// Finds the harness's executable on a `PATH`-style search list.
pub fn find_program(program: &str, search_path: Option<OsString>, cwd: &Path) -> Option<PathBuf> {
    which::which_in(program, search_path, cwd).ok()
}

pub fn session_title(harness: Harness, prompt: Option<&str>) -> SharedString {
    const MAX_TITLE_CHARS: usize = 48;
    let Some(prompt) =
        prompt.and_then(|prompt| prompt.lines().map(str::trim).find(|line| !line.is_empty()))
    else {
        return harness.name().into();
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
    fn each_harness_starts_with_its_own_model_flag() {
        let posix = ShellKind::Posix;
        assert_eq!(
            Harness::ClaudeCode.shell_command(None, None, posix),
            "claude"
        );
        assert_eq!(
            Harness::ClaudeCode.shell_command(Some("opus"), Some("fix the build"), posix),
            "claude --model opus -- 'fix the build'"
        );
        assert_eq!(
            Harness::Codex.shell_command(Some("gpt-5.5-codex"), None, posix),
            "codex -m gpt-5.5-codex"
        );
        assert_eq!(
            Harness::KiroCli.shell_command(Some("claude-sonnet-4.5"), Some("hi"), posix),
            "kiro-cli chat --model claude-sonnet-4.5 -- hi"
        );
        assert_eq!(
            Harness::Omp.shell_command(Some("anthropic/claude-opus"), None, posix),
            "omp --model anthropic/claude-opus"
        );
        assert_eq!(
            Harness::Omp.shell_command(Some(""), Some("  "), posix),
            "omp"
        );
    }

    #[test]
    fn prompts_reach_the_harness_as_one_argument() {
        assert_eq!(
            Harness::Codex.shell_command(
                None,
                Some("don't run `rm -rf $HOME`; echo"),
                ShellKind::Posix
            ),
            r"codex -- 'don'\''t run `rm -rf $HOME`; echo'"
        );
        let arguments = Harness::ClaudeCode.arguments(Some("sonnet"), Some(" two\nlines "));
        assert_eq!(arguments, ["--model", "sonnet", "two\nlines"]);
    }

    #[test]
    fn prompts_that_look_like_flags_stay_prompts() {
        assert_eq!(
            Harness::ClaudeCode.shell_command(None, Some("--help"), ShellKind::Posix),
            "claude -- --help"
        );
    }

    #[test]
    fn zsh_globs_and_assignments_are_quoted() {
        assert_eq!(
            Harness::Codex.shell_command(None, Some("fix[1]"), ShellKind::Posix),
            "codex -- 'fix[1]'"
        );
        assert_eq!(
            Harness::Omp.shell_command(Some("=ls"), None, ShellKind::Posix),
            "omp --model '=ls'"
        );
    }

    #[test]
    fn fish_reads_backslashes_inside_single_quotes() {
        assert_eq!(
            Harness::Codex.shell_command(None, Some(r"it's a\'; rm x"), ShellKind::Fish),
            r"codex -- 'it\'s a\\\'; rm x'"
        );
    }

    #[test]
    fn csh_history_and_newlines_are_escaped() {
        assert_eq!(
            Harness::Codex.shell_command(None, Some("run !!\nnow"), ShellKind::Tcsh),
            "codex -- 'run \\!\\!\\\nnow'"
        );
    }

    #[test]
    fn every_harness_offers_its_default_model_first() {
        for harness in Harness::ALL {
            assert_eq!(
                harness.known_models().first(),
                Some(&HarnessModel::harness_default()),
                "{harness:?}"
            );
        }
    }

    #[test]
    fn model_lists_are_read_from_each_harness() {
        let ids = |models: Vec<HarnessModel>| {
            models
                .into_iter()
                .map(|model| format!("{}={}", model.id, model.label))
                .collect::<Vec<_>>()
        };
        let codex = Harness::Codex
            .parse_models(
                r#"{"models":[
                    {"slug":"gpt-5.5-codex","display_name":"GPT-5.5 Codex","visibility":"list"},
                    {"slug":"internal","display_name":"Hidden","visibility":"hide"},
                    {"slug":"gpt-5.5","display_name":"GPT-5.5","visibility":"list"}]}"#,
            )
            .unwrap();
        assert_eq!(
            ids(codex),
            [
                "=Default model",
                "gpt-5.5-codex=GPT-5.5 Codex",
                "gpt-5.5=GPT-5.5"
            ]
        );
        let omp = Harness::Omp
            .parse_models(
                r#"{"models":[{"provider":"anthropic","id":"claude-opus","selector":"anthropic/claude-opus","name":"Claude Opus"}]}"#,
            )
            .unwrap();
        assert_eq!(
            ids(omp),
            ["=Default model", "anthropic/claude-opus=Claude Opus"]
        );
        let kiro = Harness::KiroCli
            .parse_models(r#"[{"model_id":"auto","model_name":"Auto"},"claude-sonnet-4.5","auto"]"#)
            .unwrap();
        assert_eq!(
            ids(kiro),
            [
                "=Default model",
                "auto=Auto",
                "claude-sonnet-4.5=claude-sonnet-4.5"
            ]
        );
        assert!(Harness::Codex.parse_models("not json").is_err());
        assert!(Harness::Omp.parse_models(r#"{"models":[]}"#).is_err());
    }

    #[test]
    fn harness_processes_are_recognized_in_the_terminal() {
        assert!(Harness::KiroCli.runs_as("kiro-cli"));
        assert!(Harness::KiroCli.runs_as("kiro-cli-chat"));
        assert!(Harness::Omp.runs_as("omp"));
        assert!(!Harness::Omp.runs_as("ompx"));
        assert!(!Harness::ClaudeCode.runs_as("codex"));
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
            Some("/bin/npx -y @agentclientprotocol/claude-agent-acp CLAUDE_CODE_EXECUTABLE=/bin/claude")
        );
        assert_eq!(
            command(Harness::Codex.acp_command(&everything)).as_deref(),
            Some("/bin/codex-acp CODEX_PATH=/bin/codex")
        );
        assert_eq!(command(Harness::KiroCli.acp_command(installed(&["omp"]))), None);
        assert_eq!(
            command(Harness::ClaudeCode.acp_command(installed(&["claude"]))),
            None,
            "the adapter needs npx when it is not installed"
        );
    }

    #[test]
    fn session_titles_come_from_the_first_prompt_line() {
        assert_eq!(session_title(Harness::Codex, None).as_ref(), "Codex");
        assert_eq!(
            session_title(Harness::Codex, Some("\n  Add tests \nmore")).as_ref(),
            "Add tests"
        );
        let long = "a".repeat(80);
        let title = session_title(Harness::Omp, Some(&long));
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
