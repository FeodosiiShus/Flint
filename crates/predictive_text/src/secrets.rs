//! What must never be stored: secrets, tokens, code and pasted logs. They are
//! blanked before the model sees a prompt, so they cannot even become the
//! context of another word.

use crate::prose;

/// Words after which the rest of the line is a credential.
const SECRET_KEYWORDS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api key",
    "api_key",
    "api-key",
    "apikey",
    "пароль",
];
/// Beginnings of common keys and tokens.
const SECRET_PREFIXES: &[&str] = &[
    "sk-",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "xox",
    "akia",
    "eyj",
];
const LOG_LEVELS: &[&str] = &[
    "TRACE", "DEBUG", "INFO", "WARN", "WARNING", "ERROR", "FATAL",
];
const MAX_WORD_LETTERS: usize = 30;
/// Real words stay below this; random strings reach it.
const CONSONANT_RUN: usize = 7;

/// `prompt` with everything that must not be learned overwritten by `#`, byte
/// for byte. `#` is no word and breaks the context chain.
pub fn redact(prompt: &str) -> String {
    let masked = prose::mask_non_prose(prompt);
    let mut hidden: Vec<bool> = prompt
        .bytes()
        .zip(masked.bytes())
        .map(|(original, masked)| original != masked)
        .collect();
    let mut start = 0;
    for line in prompt.split_inclusive('\n') {
        if let Some(region) = hidden.get_mut(start..start + line.len()) {
            hide_in_line(line, region);
        }
        start += line.len();
    }
    let mut safe = String::with_capacity(prompt.len());
    for (at, c) in prompt.char_indices() {
        if hidden.get(at).copied().unwrap_or(false) && c != '\n' {
            safe.extend(std::iter::repeat_n('#', c.len_utf8()));
        } else {
            safe.push(c);
        }
    }
    safe
}

fn hide_in_line(line: &str, hidden: &mut [bool]) {
    if is_log_line(line) {
        hidden.fill(true);
        return;
    }
    if let Some(at) = secret_keyword_end(line) {
        if let Some(region) = hidden.get_mut(at..) {
            region.fill(true);
        }
    }
    for token in line.split_whitespace() {
        if is_secret_token(token) {
            // `split_whitespace` yields subslices of `line`.
            let start = token.as_ptr().addr() - line.as_ptr().addr();
            if let Some(region) = hidden.get_mut(start..start + token.len()) {
                region.fill(true);
            }
        }
    }
}

/// Byte just past the first secret keyword of `line`.
fn secret_keyword_end(line: &str) -> Option<usize> {
    let lower: String = line
        .chars()
        .map(|c| {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) if l.len_utf8() == c.len_utf8() => l,
                _ => c,
            }
        })
        .collect();
    SECRET_KEYWORDS
        .iter()
        .filter_map(|keyword| {
            lower
                .match_indices(keyword)
                .find(|&(at, _)| {
                    !lower
                        .get(..at)
                        .and_then(|s| s.chars().next_back())
                        .is_some_and(char::is_alphabetic)
                })
                .map(|(at, found)| at + found.len())
        })
        .min()
}

fn is_secret_token(token: &str) -> bool {
    let token = token.trim_start_matches(|c: char| !c.is_alphanumeric());
    let lower = token.to_ascii_lowercase();
    if SECRET_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        return true;
    }
    if token.chars().filter(|c| c.is_alphabetic()).count() > MAX_WORD_LETTERS {
        return true;
    }
    let mut run = 0;
    lower.chars().any(|c| {
        if c.is_ascii_alphabetic() && !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y') {
            run += 1;
        } else {
            run = 0;
        }
        run >= CONSONANT_RUN
    })
}

/// Timestamps, log levels and stack frames mark pasted output.
fn is_log_line(line: &str) -> bool {
    let trimmed = line.trim();
    let has_level = trimmed.split_whitespace().take(3).any(|word| {
        let word = word.trim_matches(|c: char| !c.is_ascii_alphabetic());
        LOG_LEVELS.contains(&word)
    });
    let is_frame = (trimmed.starts_with("at ") && has_digit_after_colon(trimmed))
        || ["Traceback", "File \"", "thread '", "Caused by", "error["]
            .iter()
            .any(|start| trimmed.starts_with(start))
        || trimmed
            .split_once(": ")
            .is_some_and(|(number, _)| number.parse::<u32>().is_ok());
    has_level || is_frame || has_timestamp(trimmed)
}

fn has_digit_after_colon(line: &str) -> bool {
    line.as_bytes()
        .windows(2)
        .any(|pair| matches!(pair, [a, b] if *a == b':' && b.is_ascii_digit()))
}

/// `12:34:56` or `2026-01-31`.
fn has_timestamp(line: &str) -> bool {
    let matches = |pattern: &[u8]| {
        line.as_bytes().windows(pattern.len()).any(|window| {
            window.iter().zip(pattern).all(|(&byte, &expected)| {
                if expected == b'0' {
                    byte.is_ascii_digit()
                } else {
                    byte == expected
                }
            })
        })
    };
    matches(b"00:00:00") || matches(b"0000-00-00")
}
