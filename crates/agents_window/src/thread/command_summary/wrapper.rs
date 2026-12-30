use serde_json::Value;

use super::{collapse, first_line};

const GENERIC_TITLES: [&str; 5] = ["terminal", "bash", "shell", "run command", "execute_bash"];
const SHELLS: [&str; 3] = ["sh", "bash", "zsh"];

pub(crate) fn named_command(command: &Value) -> Option<String> {
    let text = match command {
        Value::String(text) => unwrapped_script(text).unwrap_or_else(|| text.clone()),
        Value::Array(words) => match words.as_slice() {
            [.., flag, script] if matches!(flag.as_str(), Some("-lc" | "-c")) => {
                script.as_str()?.to_string()
            }
            _ => return None,
        },
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub(crate) fn named_title(title: &str) -> String {
    unwrapped_script(title).unwrap_or_else(|| title.to_string())
}

pub(crate) fn title_repeats_command(title: &str, raw: &str, command: &str) -> bool {
    fn matches_title(title: &str, candidate: &str) -> bool {
        let plain = |text: &str| collapse(&text.replace("\\`", "`").replace('`', ""));
        let title = plain(title);
        let title = title.strip_prefix("$ ").unwrap_or(&title);
        if title.is_empty()
            || GENERIC_TITLES
                .iter()
                .any(|generic| title.eq_ignore_ascii_case(generic))
        {
            return true;
        }
        let opening = plain(first_line(candidate));
        let candidate = plain(candidate);
        title == candidate
            || title == opening
            || title
                .strip_suffix('…')
                .or_else(|| title.strip_suffix("..."))
                .is_some_and(|start| candidate.starts_with(start.trim_end()))
            || ["-lc ", "-c "].iter().any(|flag| {
                title.split_once(flag).is_some_and(|(shell, script)| {
                    shell.trim_end().ends_with("sh")
                        && script.trim_matches(['\'', '"']) == candidate
                })
            })
    }
    matches_title(title, raw) || matches_title(title, command)
}

pub(crate) fn unwrapped_script(command: &str) -> Option<String> {
    let command = command.trim();
    let shell_end = command.find(char::is_whitespace)?;
    let shell = command[..shell_end].rsplit('/').next()?;
    if !SHELLS.contains(&shell) {
        return None;
    }
    let mut rest = command[shell_end..].trim_start();
    let mut has_command_flag = false;
    while let Some(flag) = take_flag(&mut rest)? {
        if !flag.starts_with("--") && flag[1..].contains('c') {
            has_command_flag = true;
        }
    }
    if !has_command_flag {
        return None;
    }
    let script = one_shell_word(rest)?;
    (!script.trim().is_empty()).then_some(script)
}

fn take_flag<'a>(rest: &mut &'a str) -> Option<Option<&'a str>> {
    if !rest.starts_with('-') {
        return Some(None);
    }
    let end = rest.find(char::is_whitespace)?;
    let flag = &rest[..end];
    let letters = flag.strip_prefix("--").unwrap_or(&flag[1..]);
    if letters.is_empty() || !letters.chars().all(|letter| letter.is_ascii_alphabetic()) {
        return None;
    }
    *rest = rest[end..].trim_start();
    if rest.is_empty() {
        return None;
    }
    Some(Some(flag))
}

fn one_shell_word(input: &str) -> Option<String> {
    let characters: Vec<char> = input.chars().collect();
    let mut output = String::new();
    let mut index = 0;
    while index < characters.len() {
        match characters[index] {
            '\'' => {
                index = single_quoted(&characters, index + 1, &mut output)?;
            }
            '"' => {
                index = double_quoted(&characters, index + 1, &mut output)?;
            }
            '\\' => {
                output.push(*characters.get(index + 1)?);
                index += 2;
            }
            '$' | '`' | ';' | '&' | '|' | '<' | '>' | '(' | ')' => return None,
            character if character.is_whitespace() => {
                if characters[index..].iter().any(|c| !c.is_whitespace()) {
                    return None;
                }
                break;
            }
            character => {
                output.push(character);
                index += 1;
            }
        }
    }
    Some(output)
}

fn single_quoted(characters: &[char], mut index: usize, output: &mut String) -> Option<usize> {
    loop {
        match characters.get(index)? {
            '\'' => {
                let escaped_quote: &[char] = &['\\', '\'', '\''];
                if characters.get(index + 1..index + 4) == Some(escaped_quote) {
                    output.push('\'');
                    index += 4;
                } else {
                    return Some(index + 1);
                }
            }
            character => {
                output.push(*character);
                index += 1;
            }
        }
    }
}

fn double_quoted(characters: &[char], mut index: usize, output: &mut String) -> Option<usize> {
    loop {
        match characters.get(index)? {
            '"' => return Some(index + 1),
            '\\' => {
                let next = *characters.get(index + 1)?;
                if matches!(next, '$' | '`' | '"' | '\\') {
                    output.push(next);
                } else if next != '\n' {
                    output.push('\\');
                    output.push(next);
                }
                index += 2;
            }
            character => {
                output.push(*character);
                index += 1;
            }
        }
    }
}
