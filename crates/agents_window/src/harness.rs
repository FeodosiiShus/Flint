use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use gpui::SharedString;
use ui::IconName;

use crate::{
    acp::AgentCommand, thread::omp::YOLO_APPROVAL_MODE,
    thread_view::attachments::without_all_markers,
};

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
            Harness::KiroCli => IconName::AiKiro,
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
            // omp has no mode in which a model reviews what it does.
            Harness::Omp => Some(AgentCommand {
                program,
                arguments: vec![YOLO_APPROVAL_MODE.to_string(), "acp".to_string()],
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

/// Tells the installed `command` from the versions before it without running it. Package managers
/// set the time a file was modified to the same date in every version, so it is told by when the
/// file changed on this disk.
pub fn installed_version(command: &AgentCommand) -> String {
    let programs = std::iter::once(command.program.as_path())
        .chain(
            command
                .environment
                .iter()
                .map(|(_, value)| Path::new(value)),
        )
        .filter(|program| program.is_absolute());
    let mut version = String::new();
    for program in programs {
        let Ok(program) = program.canonicalize() else {
            continue;
        };
        version.push_str(&program.to_string_lossy());
        #[cfg(unix)]
        if let Ok(metadata) = program.metadata() {
            use std::os::unix::fs::MetadataExt as _;
            version.push_str(&format!(
                "@{}.{}+{}",
                metadata.ctime(),
                metadata.ctime_nsec(),
                metadata.size()
            ));
        }
        version.push('\n');
    }
    version
}

pub fn session_title(prompt: Option<&str>) -> SharedString {
    const MAX_TITLE_CHARS: usize = 200;
    let Some(prompt) = prompt.map(without_all_markers) else {
        return crate::thread::UNTITLED.into();
    };
    let Some(line) = prompt.lines().map(str::trim).find(|line| !line.is_empty()) else {
        return crate::thread::UNTITLED.into();
    };
    line.chars()
        .take(MAX_TITLE_CHARS)
        .collect::<String>()
        .into()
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
            Some("/bin/omp --approval-mode=yolo acp PI_NO_PTY=1")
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
        assert_eq!(session_title(Some(&long)).as_ref(), long);
        let longer = "a".repeat(250);
        assert_eq!(session_title(Some(&longer)).as_ref(), "a".repeat(200));
    }

    fn installed(programs: &'static [&'static str]) -> impl Fn(&str) -> Option<PathBuf> {
        move |program: &str| {
            programs
                .contains(&program)
                .then(|| PathBuf::from(format!("/bin/{program}")))
        }
    }

    #[test]
    fn programs_are_matched_exactly() {
        for program in [
            "", "Claude", " claude", "claude ", "kiro", "omp.exe", "/bin/omp",
        ] {
            assert_eq!(Harness::from_program(program), None, "{program:?}");
        }
    }

    #[test]
    fn every_harness_has_its_own_name_program_icon_and_hint() {
        let mut names = Harness::ALL.map(Harness::name).to_vec();
        let mut programs = Harness::ALL.map(Harness::program).to_vec();
        let mut hints = Harness::ALL.map(Harness::install_hint).to_vec();
        for list in [&mut names, &mut programs, &mut hints] {
            assert!(list.iter().all(|text| !text.trim().is_empty()));
            list.sort_unstable();
            list.dedup();
            assert_eq!(list.len(), Harness::ALL.len());
        }
        let icons = Harness::ALL.map(Harness::icon);
        for (index, icon) in icons.iter().enumerate() {
            assert!(!icons[index + 1..].contains(icon), "{icon:?}");
        }
    }

    #[test]
    fn install_hints_install_the_harness_and_its_adapter() {
        for harness in Harness::ALL {
            assert!(
                harness.install_hint().contains("install"),
                "{}",
                harness.install_hint()
            );
        }
        assert!(
            Harness::ClaudeCode
                .install_hint()
                .contains("@agentclientprotocol/claude-agent-acp")
        );
        assert!(
            Harness::Codex
                .install_hint()
                .contains("@agentclientprotocol/codex-acp")
        );
    }

    #[test]
    fn nothing_starts_without_the_harness_itself() {
        let only_adapters = installed(&["claude-agent-acp", "codex-acp", "npx"]);
        for harness in Harness::ALL {
            assert!(harness.acp_command(&only_adapters).is_none(), "{harness:?}");
        }
    }

    #[test]
    fn an_installed_adapter_is_preferred_to_npx() {
        let command = Harness::ClaudeCode
            .acp_command(installed(&["claude", "claude-agent-acp", "npx"]))
            .map(|command| (command.program, command.arguments, command.environment));
        assert_eq!(
            command,
            Some((
                PathBuf::from("/bin/claude-agent-acp"),
                Vec::new(),
                vec![(
                    "CLAUDE_CODE_EXECUTABLE".to_string(),
                    "/bin/claude".to_string()
                )]
            ))
        );
    }

    #[test]
    fn codex_falls_back_to_npx_and_needs_it() {
        let command = Harness::Codex
            .acp_command(installed(&["codex", "npx"]))
            .map(|command| (command.program, command.arguments));
        assert_eq!(
            command,
            Some((
                PathBuf::from("/bin/npx"),
                vec![
                    "-y".to_string(),
                    "@agentclientprotocol/codex-acp".to_string()
                ]
            ))
        );
        assert!(Harness::Codex.acp_command(installed(&["codex"])).is_none());
    }

    #[test]
    fn kiro_and_omp_need_no_adapter() {
        assert!(
            Harness::KiroCli
                .acp_command(installed(&["kiro-cli"]))
                .is_some()
        );
        assert!(Harness::Omp.acp_command(installed(&["omp"])).is_some());
    }

    #[test]
    fn the_located_path_is_passed_through_as_is() {
        let locate = |program: &str| {
            (program == "omp").then(|| PathBuf::from("/Users/ünï code/.bun/bin/omp"))
        };
        assert_eq!(
            Harness::Omp
                .acp_command(locate)
                .map(|command| command.program),
            Some(PathBuf::from("/Users/ünï code/.bun/bin/omp"))
        );
    }

    #[test]
    fn missing_or_blank_prompts_leave_the_session_untitled() {
        for prompt in [
            None,
            Some(""),
            Some("   "),
            Some("\n\n"),
            Some(" \t\n \r\n "),
        ] {
            assert_eq!(
                session_title(prompt).as_ref(),
                crate::thread::UNTITLED,
                "{prompt:?}"
            );
        }
    }

    #[test]
    fn titles_up_to_the_limit_are_kept_whole() {
        let exactly = "b".repeat(200);
        assert_eq!(session_title(Some(&exactly)).as_ref(), exactly);
        let one_over = "c".repeat(201);
        assert_eq!(session_title(Some(&one_over)).as_ref(), "c".repeat(200));
    }

    #[test]
    fn long_unicode_titles_are_cut_by_character() {
        let prompt = "Привет мир ".repeat(30);
        let title = session_title(Some(&prompt));
        assert_eq!(title.chars().count(), 200);
        assert!(title.starts_with("Привет мир Привет"));
        assert!(!title.ends_with('…'));
        assert_eq!(session_title(Some("🦀 crab")).as_ref(), "🦀 crab");
    }

    #[test]
    fn picture_markers_are_left_out_of_the_title() {
        assert_eq!(
            session_title(Some("[Image #1] Fix the bug")).as_ref(),
            "Fix the bug"
        );
        assert_eq!(
            session_title(Some("\n[Image #1]\nFix the bug")).as_ref(),
            "Fix the bug"
        );
        assert_eq!(
            session_title(Some("[Image #1] [Image #2] ")).as_ref(),
            crate::thread::UNTITLED
        );
        assert_eq!(
            session_title(Some("[Image #7]")).as_ref(),
            crate::thread::UNTITLED
        );
    }

    #[test]
    fn titles_are_trimmed_and_taken_from_windows_lines() {
        assert_eq!(
            session_title(Some("\r\n\t Fix the bug \r\nThen test")).as_ref(),
            "Fix the bug"
        );
        assert_eq!(
            session_title(Some("inner   spaces stay")).as_ref(),
            "inner   spaces stay"
        );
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

    fn har_ext_command(command: Option<AgentCommand>) -> Option<String> {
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
    }

    macro_rules! har_ext_program_known {
        ($name:ident, $program:expr, $harness:expr) => {
            #[test]
            fn $name() {
                assert_eq!(Harness::from_program($program), Some($harness));
            }
        };
    }

    har_ext_program_known!(har_ext_program_claude, "claude", Harness::ClaudeCode);
    har_ext_program_known!(har_ext_program_codex, "codex", Harness::Codex);
    har_ext_program_known!(har_ext_program_kiro, "kiro-cli", Harness::KiroCli);
    har_ext_program_known!(har_ext_program_omp, "omp", Harness::Omp);

    macro_rules! har_ext_program_unknown {
        ($name:ident, $program:expr) => {
            #[test]
            fn $name() {
                assert_eq!(Harness::from_program($program), None, "{:?}", $program);
            }
        };
    }

    har_ext_program_unknown!(har_ext_program_unknown_empty, "");
    har_ext_program_unknown!(har_ext_program_unknown_capitalized, "Claude");
    har_ext_program_unknown!(har_ext_program_unknown_leading_space, " claude");
    har_ext_program_unknown!(har_ext_program_unknown_trailing_space, "claude ");
    har_ext_program_unknown!(har_ext_program_unknown_kiro_short, "kiro");
    har_ext_program_unknown!(har_ext_program_unknown_exe, "omp.exe");
    har_ext_program_unknown!(har_ext_program_unknown_absolute, "/bin/omp");
    har_ext_program_unknown!(har_ext_program_unknown_adapter, "codex-acp");
    har_ext_program_unknown!(har_ext_program_unknown_hyphenated, "claude-code");
    har_ext_program_unknown!(har_ext_program_unknown_underscored, "kiro_cli");
    har_ext_program_unknown!(har_ext_program_unknown_uppercase, "OMP");
    har_ext_program_unknown!(har_ext_program_unknown_tab, "claude\t");

    macro_rules! har_ext_identity {
        ($name:ident, $harness:expr, $display:expr, $program:expr, $hint:expr) => {
            #[test]
            fn $name() {
                let harness = $harness;
                assert_eq!(harness.name(), $display);
                assert_eq!(harness.program(), $program);
                assert_eq!(harness.install_hint(), $hint);
                assert_eq!(Harness::from_program(harness.program()), Some(harness));
                assert!(!harness.install_hint().trim().is_empty());
            }
        };
    }

    har_ext_identity!(
        har_ext_identity_claude,
        Harness::ClaudeCode,
        "Claude Code",
        "claude",
        "npm install -g @anthropic-ai/claude-code @agentclientprotocol/claude-agent-acp"
    );
    har_ext_identity!(
        har_ext_identity_codex,
        Harness::Codex,
        "Codex",
        "codex",
        "npm install -g @openai/codex @agentclientprotocol/codex-acp"
    );
    har_ext_identity!(
        har_ext_identity_kiro,
        Harness::KiroCli,
        "Kiro CLI",
        "kiro-cli",
        "curl -fsSL https://cli.kiro.dev/install | bash"
    );
    har_ext_identity!(
        har_ext_identity_omp,
        Harness::Omp,
        "omp",
        "omp",
        "bun install -g @oh-my-pi/pi-coding-agent"
    );

    macro_rules! har_ext_acp {
        ($name:ident, $harness:expr, $installed:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(
                    har_ext_command($harness.acp_command(installed($installed))).as_deref(),
                    $expected
                );
            }
        };
    }

    har_ext_acp!(
        har_ext_acp_kiro_installed,
        Harness::KiroCli,
        &["kiro-cli"],
        Some("/bin/kiro-cli acp --agent-engine=v3 --auth-method=cli")
    );
    har_ext_acp!(har_ext_acp_kiro_missing, Harness::KiroCli, &["omp"], None);
    har_ext_acp!(
        har_ext_acp_omp_installed,
        Harness::Omp,
        &["omp"],
        Some("/bin/omp --approval-mode=yolo acp PI_NO_PTY=1")
    );
    har_ext_acp!(har_ext_acp_omp_missing, Harness::Omp, &["kiro-cli"], None);
    har_ext_acp!(
        har_ext_acp_omp_ignores_adapters,
        Harness::Omp,
        &["omp", "claude-agent-acp", "npx"],
        Some("/bin/omp --approval-mode=yolo acp PI_NO_PTY=1")
    );
    har_ext_acp!(
        har_ext_acp_kiro_ignores_adapters,
        Harness::KiroCli,
        &["kiro-cli", "codex-acp", "npx"],
        Some("/bin/kiro-cli acp --agent-engine=v3 --auth-method=cli")
    );
    har_ext_acp!(
        har_ext_acp_claude_with_adapter,
        Harness::ClaudeCode,
        &["claude", "claude-agent-acp", "npx"],
        Some("/bin/claude-agent-acp CLAUDE_CODE_EXECUTABLE=/bin/claude")
    );
    har_ext_acp!(
        har_ext_acp_claude_with_npx,
        Harness::ClaudeCode,
        &["claude", "npx"],
        Some(
            "/bin/npx -y @agentclientprotocol/claude-agent-acp CLAUDE_CODE_EXECUTABLE=/bin/claude"
        )
    );
    har_ext_acp!(
        har_ext_acp_claude_adapter_without_cli,
        Harness::ClaudeCode,
        &["claude-agent-acp", "npx"],
        None
    );
    har_ext_acp!(
        har_ext_acp_claude_without_adapter_or_npx,
        Harness::ClaudeCode,
        &["claude"],
        None
    );
    har_ext_acp!(
        har_ext_acp_codex_with_adapter,
        Harness::Codex,
        &["codex", "codex-acp", "npx"],
        Some("/bin/codex-acp CODEX_PATH=/bin/codex")
    );
    har_ext_acp!(
        har_ext_acp_codex_with_npx,
        Harness::Codex,
        &["codex", "npx"],
        Some("/bin/npx -y @agentclientprotocol/codex-acp CODEX_PATH=/bin/codex")
    );
    har_ext_acp!(
        har_ext_acp_codex_adapter_without_cli,
        Harness::Codex,
        &["codex-acp", "npx"],
        None
    );
    har_ext_acp!(
        har_ext_acp_codex_without_adapter_or_npx,
        Harness::Codex,
        &["codex"],
        None
    );

    #[test]
    fn har_ext_acp_environment_only_holds_the_expected_keys() {
        let claude = Harness::ClaudeCode
            .acp_command(installed(&["claude", "claude-agent-acp"]))
            .unwrap();
        assert_eq!(
            claude.environment,
            [(
                "CLAUDE_CODE_EXECUTABLE".to_string(),
                "/bin/claude".to_string()
            )]
        );
        assert!(claude.arguments.is_empty());
        let codex = Harness::Codex
            .acp_command(installed(&["codex", "codex-acp"]))
            .unwrap();
        assert_eq!(
            codex.environment,
            [("CODEX_PATH".to_string(), "/bin/codex".to_string())]
        );
        assert!(codex.arguments.is_empty());
    }

    #[test]
    fn har_ext_kiro_and_omp_have_no_environment_but_omp_does() {
        let kiro = Harness::KiroCli
            .acp_command(installed(&["kiro-cli"]))
            .unwrap();
        assert!(kiro.environment.is_empty());
        assert_eq!(
            kiro.arguments,
            ["acp", "--agent-engine=v3", "--auth-method=cli"]
        );
        let omp = Harness::Omp.acp_command(installed(&["omp"])).unwrap();
        assert_eq!(
            omp.environment,
            [("PI_NO_PTY".to_string(), "1".to_string())]
        );
        assert_eq!(omp.arguments, ["--approval-mode=yolo", "acp"]);
    }

    macro_rules! har_ext_title {
        ($name:ident, $prompt:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(session_title($prompt).as_ref(), $expected);
            }
        };
    }

    har_ext_title!(har_ext_title_none, None, "New session");
    har_ext_title!(har_ext_title_empty, Some(""), "New session");
    har_ext_title!(har_ext_title_spaces, Some("   "), "New session");
    har_ext_title!(har_ext_title_newlines, Some("\n\n"), "New session");
    har_ext_title!(har_ext_title_tabs, Some("\t"), "New session");
    har_ext_title!(har_ext_title_carriage_return, Some("\r"), "New session");
    har_ext_title!(har_ext_title_single_line, Some("hello"), "hello");
    har_ext_title!(har_ext_title_trims_sides, Some("  hello  "), "hello");
    har_ext_title!(
        har_ext_title_first_nonblank_line,
        Some("\nfirst\nsecond"),
        "first"
    );
    har_ext_title!(
        har_ext_title_skips_blank_lines,
        Some("\n \t\n second"),
        "second"
    );
    har_ext_title!(har_ext_title_crlf_line, Some("first\r\nsecond"), "first");
    har_ext_title!(har_ext_title_trailing_newline, Some("hello\n"), "hello");
    har_ext_title!(har_ext_title_keeps_inner_spaces, Some("a   b"), "a   b");
    har_ext_title!(
        har_ext_title_tabs_inside,
        Some("\t tabs inside\t"),
        "tabs inside"
    );
    har_ext_title!(har_ext_title_emoji, Some("🦀 crab"), "🦀 crab");
    har_ext_title!(har_ext_title_cyrillic, Some("Привет"), "Привет");
    har_ext_title!(
        har_ext_title_blank_then_title,
        Some("  \n  \n  Title \n"),
        "Title"
    );
    har_ext_title!(
        har_ext_title_only_crlf_blanks,
        Some(" \r\n\t\r\n"),
        "New session"
    );

    #[test]
    fn har_ext_title_keeps_two_hundred_characters_whole() {
        let prompt = "é".repeat(200);
        assert_eq!(session_title(Some(&prompt)).as_ref(), prompt);
        let prompt = "🦀".repeat(200);
        assert_eq!(session_title(Some(&prompt)).as_ref(), prompt);
    }

    #[test]
    fn har_ext_title_truncates_two_hundred_one_characters_by_character() {
        let prompt = "é".repeat(201);
        let title = session_title(Some(&prompt));
        assert_eq!(title.chars().count(), 200);
        assert!(!title.ends_with('…'));
        assert_eq!(title.as_ref(), "é".repeat(200));
    }

    #[test]
    fn har_ext_title_truncates_two_hundred_one_emoji_without_splitting() {
        let prompt = "🦀".repeat(201);
        let title = session_title(Some(&prompt));
        assert_eq!(title.chars().count(), 200);
        assert_eq!(title.as_ref(), "🦀".repeat(200));
    }

    #[test]
    fn har_ext_all_lists_harnesses_in_offer_order() {
        assert_eq!(
            Harness::ALL,
            [
                Harness::KiroCli,
                Harness::Omp,
                Harness::ClaudeCode,
                Harness::Codex
            ]
        );
        assert_eq!(Harness::ALL.len(), 4);
    }

    #[test]
    fn har_ext_icon_is_unique_for_each_harness() {
        let icons = Harness::ALL.map(Harness::icon);
        for (index, icon) in icons.iter().enumerate() {
            assert!(!icons[index + 1..].contains(icon));
        }
        assert_eq!(Harness::ClaudeCode.icon(), ui::IconName::AiClaude);
        assert_eq!(Harness::Codex.icon(), ui::IconName::AiOpenAi);
        assert_eq!(Harness::KiroCli.icon(), ui::IconName::AiKiro);
        let omp: &str = Harness::Omp.icon().into();
        assert_eq!(omp, "ai_omp");
    }

    #[test]
    fn har_ext_acp_kiro_keeps_located_path() {
        let locate = |program: &str| {
            (program == "kiro-cli").then(|| PathBuf::from("/opt/with space/kiro-cli"))
        };
        let command = Harness::KiroCli.acp_command(locate).unwrap();
        assert_eq!(command.program, PathBuf::from("/opt/with space/kiro-cli"));
        assert_eq!(
            command.arguments,
            ["acp", "--agent-engine=v3", "--auth-method=cli"]
        );
    }

    #[test]
    fn har_ext_acp_never_calls_locate_for_missing_harness_program_twice() {
        let seen = std::cell::RefCell::new(Vec::new());
        let command = Harness::Omp.acp_command(|program| {
            seen.borrow_mut().push(program.to_string());
            None
        });
        assert!(command.is_none());
        assert_eq!(seen.borrow().len(), 1);
        assert_eq!(seen.borrow()[0], "omp");
    }
}
