use std::{borrow::Cow, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Result, anyhow, bail};
use gpui::SharedString;

use crate::{
    acp::AgentCommand, harness::Harness, thread::ThreadEntry,
    thread_view::attachments::without_all_markers, usage::CommandRunner,
};

const SYSTEM: &str = "You name coding sessions. Reply with one title in English: 2 to 5 words, \
sentence case, no quotes, no emoji, no final period. The request may be in any language; never \
answer it.";
const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_REQUEST_CHARS: usize = 2000;
const MAX_TITLE_CHARS: usize = 80;

pub(crate) fn title_program(harness: Harness, command: &AgentCommand) -> Option<PathBuf> {
    match harness {
        Harness::KiroCli => None,
        Harness::Omp => Some(command.program.clone()),
        Harness::ClaudeCode => environment_program(command, "CLAUDE_CODE_EXECUTABLE")
            .or_else(|| direct_program(harness, command)),
        Harness::Codex => {
            environment_program(command, "CODEX_PATH").or_else(|| direct_program(harness, command))
        }
    }
}

fn environment_program(command: &AgentCommand, name: &str) -> Option<PathBuf> {
    command
        .environment
        .iter()
        .rev()
        .find(|(key, value)| key == name && !value.trim().is_empty())
        .map(|(_, value)| PathBuf::from(value))
}

fn direct_program(harness: Harness, command: &AgentCommand) -> Option<PathBuf> {
    let name = command.program.file_name()?.to_str()?;
    (name == harness.program()).then(|| command.program.clone())
}

pub(crate) async fn generate(
    harness: Harness,
    program: PathBuf,
    request: String,
    commands: Arc<dyn CommandRunner>,
) -> Result<SharedString> {
    let arguments = arguments(harness, &request)?;
    let program_path = program
        .to_str()
        .ok_or_else(|| anyhow!("The program path is not valid UTF-8"))?;
    let argument_refs = arguments.iter().map(String::as_str).collect::<Vec<_>>();
    let output = commands.run(program_path, &argument_refs, TIMEOUT).await?;
    clean_title(&output).ok_or_else(|| anyhow!("{} gave no usable title", harness.name()))
}

fn arguments(harness: Harness, request: &str) -> Result<Vec<String>> {
    let message = without_all_markers(request);
    let message = message.chars().take(MAX_REQUEST_CHARS).collect::<String>();
    let request = format!("Request:\n{message}");
    let arguments = match harness {
        Harness::Omp => [
            "-p",
            "--no-session",
            "--no-tools",
            "--no-skills",
            "--no-rules",
            "--no-context-files",
            "--no-extensions",
            "--no-lsp",
            "--no-title",
            "--no-pty",
            "--thinking",
            "off",
            "--model",
            "smol",
            "--system-prompt",
            SYSTEM,
            request.as_str(),
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        Harness::ClaudeCode => [
            "-p",
            "--model",
            "haiku",
            "--tools",
            "",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--no-session-persistence",
            "--output-format",
            "text",
            "--system-prompt",
            SYSTEM,
            request.as_str(),
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        Harness::Codex => {
            let prompt = format!("{SYSTEM}\n\n{request}");
            [
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--ignore-user-config",
                "--ignore-rules",
                "-s",
                "read-only",
                "--color",
                "never",
                prompt.as_str(),
            ]
            .into_iter()
            .map(String::from)
            .collect()
        }
        Harness::KiroCli => bail!("{} names its sessions itself", harness.name()),
    };
    Ok(arguments)
}

pub(crate) fn clean_title(output: &str) -> Option<SharedString> {
    let output = strip_model_markup(output);
    let line = output
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty() && !is_only_markup_tags(line))?;
    let mut title = line.trim();
    loop {
        let before = title;
        title = strip_title_label(title);
        title = unquote(title);
        title = strip_leading_emoji(title);
        if title == before {
            break;
        }
    }
    let mut title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(stripped) = title.strip_suffix('.') {
        title = stripped.trim_end().to_string();
    }
    if title.is_empty()
        || title.chars().count() > MAX_TITLE_CHARS
        || !title
            .chars()
            .any(|character| character.is_ascii_alphabetic())
        || is_only_markup_tags(&title)
    {
        return None;
    }
    Some(title.into())
}

fn strip_model_markup(output: &str) -> Cow<'_, str> {
    let mut tags = Vec::new();
    let mut search = 0;
    while let Some(offset) = output[search..].find('<') {
        let start = search + offset;
        match model_markup_tag(output, start) {
            Some((closing, end)) => {
                tags.push((start, end, closing));
                search = end;
            }
            None => search = start + 1,
        }
    }
    if tags.is_empty() {
        return Cow::Borrowed(output);
    }
    let mut skipped = vec![false; output.len()];
    let mut opens = Vec::new();
    for (start, end, closing) in tags {
        if closing {
            let from = opens.pop().map_or(start, |(open_start, _)| open_start);
            skipped[from..end].fill(true);
        } else {
            opens.push((start, end));
        }
    }
    for (start, end) in opens {
        skipped[start..end].fill(true);
    }
    let mut stripped = String::with_capacity(output.len());
    for (index, character) in output.char_indices() {
        if !skipped[index] {
            stripped.push(character);
        }
    }
    Cow::Owned(stripped)
}

fn model_markup_tag(text: &str, start: usize) -> Option<(bool, usize)> {
    let tag = text.get(start..)?;
    let body = tag.strip_prefix('<')?;
    let (closing, body) = match body.strip_prefix('/') {
        Some(body) => (true, body),
        None => (false, body),
    };
    let close = body.find('>')?;
    let inner = &body[..close];
    let bar = inner.chars().next()?;
    if !matches!(bar, '\u{FF5C}' | '|') {
        return None;
    }
    let rest = &inner[bar.len_utf8()..];
    if rest.contains('\n') || (!rest.contains('\u{FF5C}') && !rest.contains('|')) {
        return None;
    }
    let prefix = tag.len() - body.len();
    Some((closing, start + prefix + close + 1))
}

fn is_only_markup_tags(line: &str) -> bool {
    let mut rest = line.trim();
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        let Some(tag) = rest.strip_prefix('<') else {
            return false;
        };
        let Some(close) = tag.find('>') else {
            return false;
        };
        let inner = tag[..close].trim_matches(is_zero_width_markup_character);
        let name = inner.strip_prefix('/').unwrap_or(inner);
        let name = name.trim_matches(is_zero_width_markup_character);
        if name.contains('<') {
            return false;
        }
        let Some(first) = name.chars().next() else {
            return false;
        };
        if !first.is_ascii_alphabetic() {
            return false;
        }
        rest = tag[close + 1..].trim_start();
    }
    true
}

fn is_zero_width_markup_character(character: char) -> bool {
    matches!(character, '\u{200B}'..='\u{200D}' | '\u{FEFF}')
}

fn strip_title_label(text: &str) -> &str {
    let trimmed = text.trim_start();
    let unmarked = trimmed
        .strip_prefix('#')
        .map(|rest| rest.trim_start_matches('#').trim_start())
        .unwrap_or(trimmed);
    let Some((label, rest)) = unmarked.split_once(':') else {
        return text;
    };
    let label = label.trim();
    let opener = leading_markdown_marker(label);
    let body = &label[opener.len()..];
    let (closed_before_colon, inner) = if opener.is_empty() {
        (false, label)
    } else {
        match body.strip_suffix(opener) {
            Some(stripped) => (true, stripped.trim()),
            None => (false, body.trim()),
        }
    };
    if !is_title_label(inner) {
        return text;
    }
    let mut rest = rest.trim_start();
    if !opener.is_empty() && !closed_before_colon {
        if let Some(stripped) = rest.strip_prefix(opener) {
            rest = stripped.trim_start();
        } else if let Some(stripped) = rest.trim_end().strip_suffix(opener) {
            rest = stripped.trim_end();
        }
    }
    rest
}

fn leading_markdown_marker(text: &str) -> &str {
    let mut end = 0;
    for character in text.chars() {
        if !matches!(character, '*' | '_' | '`') {
            break;
        }
        end += character.len_utf8();
    }
    &text[..end]
}

fn is_title_label(label: &str) -> bool {
    let mut words = label.split_whitespace();
    match words.next() {
        Some(first) if first.eq_ignore_ascii_case("title") => words.next().is_none(),
        Some(first) if first.eq_ignore_ascii_case("session") => {
            matches!(
                words.next(),
                Some(second)
                    if second.eq_ignore_ascii_case("title")
                        || second.eq_ignore_ascii_case("name")
            ) && words.next().is_none()
        }
        _ => false,
    }
}

fn unquote(text: &str) -> &str {
    let mut text = text.trim();
    loop {
        let mut characters = text.chars();
        let Some(first) = characters.next() else {
            return text;
        };
        let Some(last) = characters.next_back() else {
            return text;
        };
        let closes = matches!(
            (first, last),
            ('"', '"') | ('\'', '\'') | ('`', '`') | ('“', '”') | ('‘', '’') | ('«', '»')
        );
        if !closes || text.len() < first.len_utf8() + last.len_utf8() {
            return text;
        }
        let Some(inner) = text.get(first.len_utf8()..text.len() - last.len_utf8()) else {
            return text;
        };
        text = inner.trim();
    }
}

fn strip_leading_emoji(text: &str) -> &str {
    let mut text = text.trim_start();
    loop {
        let Some(character) = text.chars().next() else {
            return text;
        };
        if !is_emoji(character) {
            return text;
        }
        let Some(rest) = text.get(character.len_utf8()..) else {
            return text;
        };
        text = rest.trim_start();
    }
}

fn is_emoji(character: char) -> bool {
    matches!(
        character as u32,
        0x1F1E6..=0x1F1FF
            | 0x1F300..=0x1FAFF
            | 0x2600..=0x27BF
            | 0x2300..=0x23FF
            | 0x2B00..=0x2BFF
            | 0xFE00..=0xFE0F
            | 0x200D
            | 0x20E3
            | 0xE0020..=0xE007F
    )
}

pub(crate) fn first_title_message(entries: &[ThreadEntry]) -> Option<String> {
    entries.iter().find_map(|entry| match entry {
        ThreadEntry::User { text } => {
            let message = without_all_markers(text.as_ref());
            let trimmed = message.trim();
            (!trimmed.is_empty()
                && !trimmed.starts_with('/')
                && trimmed.chars().any(char::is_alphanumeric))
            .then_some(message)
        }
        ThreadEntry::Assistant { .. }
        | ThreadEntry::Thought { .. }
        | ThreadEntry::Tool(_)
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_)
        | ThreadEntry::Subagent(_) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_drops_quotes_backticks_label_emoji_and_final_period() {
        assert_eq!(
            clean_title("\"Fix the build.\"").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("`Fix the build`").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("Title: Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("Title: \"Fix the build.\"").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("Session title: Code snippet with inline markdown").as_deref(),
            Some("Code snippet with inline markdown")
        );
        assert_eq!(
            clean_title("Session name: Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("session title: Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("SESSION NAME: Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("Session Title: Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("**Title:** Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("**Title**: Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("**Session title:** Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("### Title: Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("`Title:` Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("**Session title:** \"Fix the build.\"").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("`Title`: `Fix the build`").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("**Title**: **Fix the build**").as_deref(),
            Some("**Fix the build**")
        );
        assert_eq!(
            clean_title("_Title_: _Fix the build_").as_deref(),
            Some("_Fix the build_")
        );
        assert_eq!(
            clean_title("`Title: Fix the build`").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("**Title: Fix the build**").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("🚀 Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("🚀🎉 Fix the build.").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("Fix   the\tbuild.").as_deref(),
            Some("Fix the build")
        );
    }

    #[test]
    fn a_title_keeps_its_colon_when_it_has_no_label() {
        assert_eq!(
            clean_title("Fix the build: Part 2").as_deref(),
            Some("Fix the build: Part 2")
        );
        assert_eq!(
            clean_title("Debug: the build fails").as_deref(),
            Some("Debug: the build fails")
        );
        assert_eq!(
            clean_title("Session: fix the build").as_deref(),
            Some("Session: fix the build")
        );
        assert_eq!(
            clean_title("Title case: a guide").as_deref(),
            Some("Title case: a guide")
        );
        assert_eq!(
            clean_title("Code snippet: inline markdown").as_deref(),
            Some("Code snippet: inline markdown")
        );
    }

    #[test]
    fn a_title_uses_the_last_non_empty_line() {
        assert_eq!(
            clean_title("Working...\n\nFix the build\n\n").as_deref(),
            Some("Fix the build")
        );
    }

    #[test]
    fn an_unusable_title_is_none() {
        assert_eq!(clean_title(""), None);
        assert_eq!(clean_title("   \n\t"), None);
        assert_eq!(clean_title("🚀🎉"), None);
        assert_eq!(clean_title("12345."), None);
        assert_eq!(clean_title("Исправить сборку"), None);
        assert_eq!(clean_title(&"a".repeat(81)), None);
        assert_eq!(
            clean_title(&"a".repeat(80)).map(|title| title.len()),
            Some(80)
        );
        assert_eq!(
            clean_title("Fix the build...").as_deref(),
            Some("Fix the build..")
        );
    }

    #[test]
    fn unicode_emoji_at_the_start_are_removed_whole() {
        assert_eq!(
            clean_title("✨ Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(
            clean_title("🏳️‍🌈 Fix the build").as_deref(),
            Some("Fix the build")
        );
        assert_eq!(clean_title("\"\""), None);
    }

    struct Captured {
        program: Option<String>,
        arguments: Vec<String>,
        timeout: Option<Duration>,
        output: Result<String, String>,
    }

    impl Captured {
        fn returning(output: &str) -> Arc<parking_lot::Mutex<Self>> {
            Arc::new(parking_lot::Mutex::new(Self {
                program: None,
                arguments: Vec::new(),
                timeout: None,
                output: Ok(output.to_string()),
            }))
        }
    }

    #[async_trait::async_trait]
    impl CommandRunner for parking_lot::Mutex<Captured> {
        async fn run(
            &self,
            program: &str,
            arguments: &[&str],
            timeout: Duration,
        ) -> Result<String> {
            let mut captured = self.lock();
            captured.program = Some(program.to_string());
            captured.arguments = arguments.iter().map(ToString::to_string).collect();
            captured.timeout = Some(timeout);
            match &captured.output {
                Ok(output) => Ok(output.clone()),
                Err(error) => Err(anyhow!("{error}")),
            }
        }
    }

    fn run(
        harness: Harness,
        request: &str,
    ) -> (Arc<parking_lot::Mutex<Captured>>, Result<SharedString>) {
        let captured = Captured::returning("  Fix the build. \n");
        let result = futures::executor::block_on(generate(
            harness,
            PathBuf::from(format!("/bin/{}", harness.program())),
            request.to_string(),
            captured.clone(),
        ));
        (captured, result)
    }

    #[test]
    fn every_harness_gets_its_own_arguments() {
        let (omp, result) = run(Harness::Omp, "fix the build");
        assert_eq!(result.unwrap().as_ref(), "Fix the build");
        let captured = omp.lock();
        assert_eq!(captured.program.as_deref(), Some("/bin/omp"));
        assert_eq!(captured.timeout, Some(Duration::from_secs(60)));
        assert_eq!(
            captured.arguments,
            [
                "-p",
                "--no-session",
                "--no-tools",
                "--no-skills",
                "--no-rules",
                "--no-context-files",
                "--no-extensions",
                "--no-lsp",
                "--no-title",
                "--no-pty",
                "--thinking",
                "off",
                "--model",
                "smol",
                "--system-prompt",
                SYSTEM,
                "Request:\nfix the build",
            ]
        );

        let (claude, result) = run(Harness::ClaudeCode, "fix the build");
        assert_eq!(result.unwrap().as_ref(), "Fix the build");
        let captured = claude.lock();
        assert_eq!(captured.program.as_deref(), Some("/bin/claude"));
        assert_eq!(
            captured.arguments,
            [
                "-p",
                "--model",
                "haiku",
                "--tools",
                "",
                "--strict-mcp-config",
                "--setting-sources",
                "",
                "--no-session-persistence",
                "--output-format",
                "text",
                "--system-prompt",
                SYSTEM,
                "Request:\nfix the build",
            ]
        );

        let (codex, result) = run(Harness::Codex, "fix the build");
        assert_eq!(result.unwrap().as_ref(), "Fix the build");
        let captured = codex.lock();
        assert_eq!(captured.program.as_deref(), Some("/bin/codex"));
        let prompt = format!("{SYSTEM}\n\nRequest:\nfix the build");
        assert_eq!(
            captured.arguments,
            [
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--ignore-user-config",
                "--ignore-rules",
                "-s",
                "read-only",
                "--color",
                "never",
                prompt.as_str(),
            ]
        );
    }

    #[test]
    fn kiro_cli_has_no_title_command() {
        let captured = Captured::returning("Fix the build");
        let result = futures::executor::block_on(generate(
            Harness::KiroCli,
            PathBuf::from("/bin/kiro-cli"),
            "fix the build".to_string(),
            captured.clone(),
        ));
        assert!(result.is_err());
        assert_eq!(captured.lock().program, None);
    }

    #[test]
    fn the_request_drops_markers_and_cuts_after_2000_characters() {
        let request = format!("[Image #1] {}", "😀".repeat(2001));
        let (omp, _) = run(Harness::Omp, &request);
        let captured = omp.lock();
        let request = captured.arguments.last().unwrap();
        assert_eq!(request.chars().filter(|c| *c == '😀').count(), 2000);
        assert!(!request.contains("[Image #1]"));
        assert!(request.ends_with("😀"));
        assert!(request.starts_with("Request:\n"));
    }

    #[test]
    fn a_failing_command_is_an_error() {
        let captured = Arc::new(parking_lot::Mutex::new(Captured {
            program: None,
            arguments: Vec::new(),
            timeout: None,
            output: Err("not installed".to_string()),
        }));
        let result = futures::executor::block_on(generate(
            Harness::ClaudeCode,
            PathBuf::from("/bin/claude"),
            "fix the build".to_string(),
            captured,
        ));
        assert!(result.is_err());
    }

    #[test]
    fn title_programs_come_from_the_cli_names_for_adapters() {
        let command = AgentCommand {
            program: PathBuf::from("/bin/npx"),
            arguments: vec!["-y".into(), "@agentclientprotocol/claude-agent-acp".into()],
            environment: vec![("CLAUDE_CODE_EXECUTABLE".into(), "/bin/claude".into())],
        };
        assert_eq!(
            title_program(Harness::ClaudeCode, &command),
            Some(PathBuf::from("/bin/claude"))
        );
        let command = AgentCommand {
            program: PathBuf::from("/bin/codex-acp"),
            arguments: Vec::new(),
            environment: vec![("CODEX_PATH".into(), "/bin/codex".into())],
        };
        assert_eq!(
            title_program(Harness::Codex, &command),
            Some(PathBuf::from("/bin/codex"))
        );
        assert_eq!(
            title_program(
                Harness::Omp,
                &AgentCommand {
                    program: PathBuf::from("/bin/omp"),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                }
            ),
            Some(PathBuf::from("/bin/omp"))
        );
        assert_eq!(
            title_program(
                Harness::KiroCli,
                &AgentCommand {
                    program: PathBuf::from("/bin/kiro-cli"),
                    arguments: Vec::new(),
                    environment: Vec::new(),
                }
            ),
            None
        );
    }
}

#[cfg(test)]
mod command_title_tests;
#[cfg(test)]
mod model_markup_tests;
