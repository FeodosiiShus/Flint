//! Words a harness treats specially when they stand in a prompt, such as
//! `ultrathink`. The agent acts on them itself; Flint only paints them the way
//! the harness's terminal does, so the user sees that the word was noticed.

use std::ops::Range;

use gpui::{Hsla, hsla, rgb};

use crate::harness::Harness;

/// One letter of a keyword and the colour it is painted.
#[derive(Debug, Clone, PartialEq)]
pub struct KeywordLetter {
    pub range: Range<usize>,
    pub color: Hsla,
    /// Which colour of the keyword's gradient this is, so letters of the same
    /// colour can share one highlight.
    pub stop: usize,
}

struct OmpKeyword {
    word: &'static str,
    hue: (f32, f32),
    lightness: (f32, f32),
}

/// omp's `MAGIC_KEYWORDS`: each glows with an HSL sweep of its own.
const OMP_KEYWORDS: [OmpKeyword; 5] = [
    OmpKeyword {
        word: "ultrathink",
        hue: (0., 330.),
        lightness: (62., 62.),
    },
    OmpKeyword {
        word: "chillax",
        hue: (180., 235.),
        lightness: (62., 45.),
    },
    OmpKeyword {
        word: "orchestrate",
        hue: (150., 280.),
        lightness: (62., 62.),
    },
    OmpKeyword {
        word: "workflowz",
        hue: (30., 150.),
        lightness: (62., 62.),
    },
    OmpKeyword {
        word: "jevify",
        hue: (300., 420.),
        lightness: (62., 62.),
    },
];
const OMP_STOPS: usize = 14;
const OMP_SATURATION: f32 = 0.9;

const CLAUDE_KEYWORDS: [&str; 2] = ["ultrathink", "ultracode"];
/// Claude Code's rainbow, red to violet.
const CLAUDE_RAINBOW: [u32; 7] = [
    0xeb5f57, 0xf58b57, 0xfac35f, 0x91c882, 0x82aadc, 0x9b82c8, 0xc882b4,
];

/// How many distinct colours `keyword_letters` can return for any harness.
#[cfg(test)]
const MAX_STOPS: usize = OMP_KEYWORDS.len() * OMP_STOPS;

pub fn has_keywords(harness: Harness) -> bool {
    matches!(harness, Harness::Omp | Harness::ClaudeCode)
}

/// The letters of every keyword `harness` acts on in `text`, in text order.
pub fn keyword_letters(harness: Harness, text: &str) -> Vec<KeywordLetter> {
    match harness {
        Harness::Omp => omp_letters(text),
        Harness::ClaudeCode => claude_letters(text),
        Harness::Codex | Harness::KiroCli => Vec::new(),
    }
}

/// omp matches the exact lowercase word as prose: not inside code or markup,
/// and not as part of an identifier, path or file name.
fn omp_letters(text: &str) -> Vec<KeywordLetter> {
    if !OMP_KEYWORDS
        .iter()
        .any(|keyword| text.contains(keyword.word))
    {
        return Vec::new();
    }
    let prose = mask_non_prose(text);
    let mut letters = Vec::new();
    for (keyword_index, keyword) in OMP_KEYWORDS.iter().enumerate() {
        for (start, _) in prose.match_indices(keyword.word) {
            let end = start + keyword.word.len();
            if !omp_left_boundary(&prose[..start]) || !omp_right_boundary(&prose[end..]) {
                continue;
            }
            let length = keyword.word.chars().count();
            for (letter_index, (offset, character)) in keyword.word.char_indices().enumerate() {
                let stop = letter_index * OMP_STOPS / length;
                let position = stop as f32 / OMP_STOPS as f32;
                let hue = (keyword.hue.0 + position * (keyword.hue.1 - keyword.hue.0)) % 360.;
                let lightness =
                    keyword.lightness.0 + position * (keyword.lightness.1 - keyword.lightness.0);
                letters.push(KeywordLetter {
                    range: start + offset..start + offset + character.len_utf8(),
                    color: hsla(hue / 360., OMP_SATURATION, lightness / 100., 1.),
                    stop: keyword_index * OMP_STOPS + stop,
                });
            }
        }
    }
    letters.sort_by_key(|letter| letter.range.start);
    letters
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn omp_left_boundary(before: &str) -> bool {
    if before.ends_with("::") {
        return false;
    }
    match before.chars().next_back() {
        Some(character) => !(is_word_character(character) || "./\\-".contains(character)),
        None => true,
    }
}

fn omp_right_boundary(after: &str) -> bool {
    let mut characters = after.chars();
    match characters.next() {
        None => true,
        Some(character) if is_word_character(character) || "/\\-(".contains(character) => false,
        // A dot is a sentence end unless a file extension follows it.
        Some('.') => !characters
            .next()
            .is_some_and(|next| is_word_character(next) || next == '-'),
        Some(_) => true,
    }
}

/// Claude Code matches the keyword as a whole word, in any case.
fn claude_letters(text: &str) -> Vec<KeywordLetter> {
    let bytes = text.as_bytes();
    let mut letters = Vec::new();
    for word in CLAUDE_KEYWORDS {
        let length = word.len();
        for (start, window) in bytes.windows(length).enumerate() {
            if !window.eq_ignore_ascii_case(word.as_bytes()) {
                continue;
            }
            let end = start + length;
            let before = text[..start].chars().next_back();
            let after = text[end..].chars().next();
            if before.is_some_and(is_word_character) || after.is_some_and(is_word_character) {
                continue;
            }
            for (letter_index, (offset, character)) in text[start..end].char_indices().enumerate() {
                let stop = letter_index % CLAUDE_RAINBOW.len();
                letters.push(KeywordLetter {
                    range: start + offset..start + offset + character.len_utf8(),
                    color: rgb(CLAUDE_RAINBOW[stop]).into(),
                    stop,
                });
            }
        }
    }
    letters.sort_by_key(|letter| letter.range.start);
    letters
}

/// `text` with code blocks, inline code and markup blanked out, keeping every
/// byte offset where it was.
fn mask_non_prose(text: &str) -> String {
    if !text.contains('`') && !text.contains('<') && !text.contains("~~~") {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let mut masked = vec![false; bytes.len()];

    let mut fence: Option<(u8, usize)> = None;
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let line_end = line_start + line.trim_end_matches('\n').len();
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        let run = |marker: u8| trimmed.bytes().take_while(|byte| *byte == marker).count();
        match fence {
            Some((marker, length)) => {
                masked[line_start..line_end].fill(true);
                if indent < 4 && run(marker) >= length && trimmed[run(marker)..].trim().is_empty() {
                    fence = None;
                }
            }
            None => {
                for marker in [b'`', b'~'] {
                    if indent < 4 && run(marker) >= 3 {
                        fence = Some((marker, run(marker)));
                        masked[line_start..line_end].fill(true);
                        break;
                    }
                }
            }
        }
        line_start += line.len();
    }

    let mut index = 0;
    while index < bytes.len() {
        if masked[index] {
            index += 1;
            continue;
        }
        match bytes[index] {
            b'`' => {
                let run_length = bytes[index..]
                    .iter()
                    .take_while(|byte| **byte == b'`')
                    .count();
                let delimiter = &text[index..index + run_length];
                let search_from = index + run_length;
                let close = text[search_from..]
                    .match_indices(delimiter)
                    .map(|(offset, _)| search_from + offset)
                    .find(|close| {
                        bytes.get(close + run_length) != Some(&b'`')
                            && bytes.get(close.wrapping_sub(1)) != Some(&b'`')
                    });
                match close {
                    Some(close) => {
                        let end = close + run_length;
                        masked[index..end].fill(true);
                        index = end;
                    }
                    None => index += run_length,
                }
            }
            b'<' => index = mask_markup(text, index, &mut masked),
            _ => index += 1,
        }
    }

    let mut prose = String::with_capacity(text.len());
    for (offset, character) in text.char_indices() {
        if masked[offset] && character != '\n' {
            prose.extend(std::iter::repeat_n(' ', character.len_utf8()));
        } else {
            prose.push(character);
        }
    }
    prose
}

/// Blanks the comment or tag starting at `start`, with what an element
/// encloses up to its closing tag. Returns where scanning goes on.
fn mask_markup(text: &str, start: usize, masked: &mut [bool]) -> usize {
    let rest = &text[start..];
    if rest.starts_with("<!--") {
        let end = rest
            .find("-->")
            .map(|end| start + end + 3)
            .unwrap_or(text.len());
        masked[start..end].fill(true);
        return end;
    }
    let name_length = rest[1..]
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || "-_:".contains(*character))
        .count();
    let is_closing = rest[1..].starts_with('/');
    if name_length == 0 && !is_closing {
        return start + 1;
    }
    let Some(tag_end) = rest.find('>').map(|end| start + end + 1) else {
        return start + 1;
    };
    let name = &rest[1..1 + name_length];
    let self_closing = text[..tag_end].ends_with("/>");
    let end = if is_closing || self_closing || name.is_empty() {
        tag_end
    } else {
        let closing_tag = format!("</{name}>");
        text[tag_end..]
            .find(&closing_tag)
            .map(|offset| tag_end + offset + closing_tag.len())
            .unwrap_or(tag_end)
    };
    masked[start..end].fill(true);
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(harness: Harness, text: &str) -> Vec<String> {
        let mut words: Vec<String> = Vec::new();
        let mut last_end = None;
        for letter in keyword_letters(harness, text) {
            let letter_text = &text[letter.range.clone()];
            match words.last_mut() {
                Some(word) if last_end == Some(letter.range.start) => word.push_str(letter_text),
                _ => words.push(letter_text.to_string()),
            }
            last_end = Some(letter.range.end);
        }
        words
    }

    #[test]
    fn omp_keywords_glow_only_as_lowercase_prose() {
        assert_eq!(
            words(
                Harness::Omp,
                "ultrathink: why does chillax fail? orchestrate, workflowz and jevify."
            ),
            [
                "ultrathink",
                "chillax",
                "orchestrate",
                "workflowz",
                "jevify"
            ]
        );
        assert!(words(Harness::Omp, "Ultrathink ULTRATHINK").is_empty());
        for bound in [
            "ultrathinking",
            "my_ultrathink",
            "src/ultrathink",
            "ultrathink/mod.rs",
            "ultrathink.rs",
            "pre-ultrathink",
            "ultrathink-mode",
            "ultrathink()",
            "crate::ultrathink",
            ".ultrathink",
        ] {
            assert!(words(Harness::Omp, bound).is_empty(), "{bound}");
        }
        assert_eq!(words(Harness::Omp, "(ultrathink)"), ["ultrathink"]);
        assert_eq!(words(Harness::Omp, "\"ultrathink\" now."), ["ultrathink"]);
        assert_eq!(words(Harness::Omp, "go ultrathink."), ["ultrathink"]);
    }

    #[test]
    fn omp_ignores_keywords_in_code_and_markup() {
        assert!(words(Harness::Omp, "run `ultrathink` here").is_empty());
        assert!(words(Harness::Omp, "``a ` ultrathink``").is_empty());
        assert!(words(Harness::Omp, "```\nultrathink\n```").is_empty());
        assert!(words(Harness::Omp, "~~~sh\nchillax\n~~~").is_empty());
        assert!(words(Harness::Omp, "<note>ultrathink</note>").is_empty());
        assert!(words(Harness::Omp, "<!-- ultrathink -->").is_empty());
        assert_eq!(
            words(Harness::Omp, "```\ncode\n```\nnow ultrathink"),
            ["ultrathink"]
        );
        assert_eq!(words(Harness::Omp, "a < b, ultrathink"), ["ultrathink"]);
        assert_eq!(words(Harness::Omp, "`unclosed ultrathink"), ["ultrathink"]);
    }

    #[test]
    fn omp_paints_a_gradient_across_each_word() {
        let letters = keyword_letters(Harness::Omp, "ultrathink");
        assert_eq!(letters.len(), 10);
        assert_eq!(letters[0].color, hsla(0., 0.9, 0.62, 1.));
        assert!(letters.windows(2).all(|pair| pair[0].stop < pair[1].stop));
        assert!(letters.iter().all(|letter| letter.stop < MAX_STOPS));

        let chillax = keyword_letters(Harness::Omp, "chillax");
        let first = chillax.first().map(|letter| letter.color);
        let last = chillax.last().map(|letter| letter.color);
        assert!(
            first
                .zip(last)
                .is_some_and(|(first, last)| first.l > last.l)
        );
        let jevify = keyword_letters(Harness::Omp, "jevify");
        assert!(jevify.iter().all(|letter| letter.color.h <= 1.));
    }

    #[test]
    fn claude_keywords_match_whole_words_in_any_case() {
        assert_eq!(
            words(Harness::ClaudeCode, "Ultrathink about it, then ULTRACODE"),
            ["Ultrathink", "ULTRACODE"]
        );
        assert!(words(Harness::ClaudeCode, "ultrathinking ultracode_x").is_empty());
        assert_eq!(
            words(Harness::ClaudeCode, "src/ultrathink.rs"),
            ["ultrathink"]
        );
        let letters = keyword_letters(Harness::ClaudeCode, "ultrathink");
        assert_eq!(letters[0].color, Hsla::from(rgb(0xeb5f57)));
        assert_eq!(letters[7].stop, 0, "the rainbow starts over");
    }

    #[test]
    fn omp_keywords_at_the_edges_repeated_and_side_by_side() {
        assert_eq!(words(Harness::Omp, "ultrathink"), ["ultrathink"]);
        assert_eq!(
            words(Harness::Omp, "ultrathink then ultrathink"),
            ["ultrathink", "ultrathink"]
        );
        assert_eq!(
            words(Harness::Omp, "ultrathink chillax"),
            ["ultrathink", "chillax"]
        );
        assert_eq!(
            words(Harness::Omp, "first line\nultrathink\n"),
            ["ultrathink"]
        );
        for punctuated in ["ultrathink!", "ultrathink?", "ultrathink,", "ultrathink..."] {
            assert_eq!(
                words(Harness::Omp, punctuated),
                ["ultrathink"],
                "{punctuated}"
            );
        }
        for not_lowercase in ["UltraThink", "CHILLAX", "Orchestrate", "jeVify"] {
            assert!(
                words(Harness::Omp, not_lowercase).is_empty(),
                "{not_lowercase}"
            );
        }
        assert!(words(Harness::Omp, "ultrathink2 chillax_ 3jevify").is_empty());
        assert!(words(Harness::Omp, "").is_empty());
    }

    #[test]
    fn claude_keywords_at_the_edges_repeated_and_in_code() {
        assert_eq!(
            words(Harness::ClaudeCode, "uLtRaThInK"),
            ["uLtRaThInK"],
            "any mix of case"
        );
        assert_eq!(
            words(
                Harness::ClaudeCode,
                "ultrathink. Then ultrathink again, ultracode"
            ),
            ["ultrathink", "ultrathink", "ultracode"]
        );
        assert_eq!(
            words(Harness::ClaudeCode, "ultrathink ultracode"),
            ["ultrathink", "ultracode"]
        );
        assert_eq!(
            words(Harness::ClaudeCode, "run `ultrathink`"),
            ["ultrathink"],
            "Claude Code reads the word wherever it stands as a word"
        );
        for joined in ["ultrathink2", "2ultrathink", "_ultrathink", "ultracodes"] {
            assert!(words(Harness::ClaudeCode, joined).is_empty(), "{joined}");
        }
        assert!(words(Harness::ClaudeCode, "chillax orchestrate").is_empty());
        assert_eq!(
            words(Harness::ClaudeCode, "ёж ultrathink ёж"),
            ["ultrathink"],
            "letters of other scripts around it keep the offsets right"
        );
    }

    #[test]
    fn other_harnesses_have_no_keywords() {
        for harness in [Harness::Codex, Harness::KiroCli] {
            assert!(!has_keywords(harness));
            assert!(keyword_letters(harness, "ultrathink chillax").is_empty());
        }
        assert!(has_keywords(Harness::Omp) && has_keywords(Harness::ClaudeCode));
    }

    #[test]
    fn multibyte_text_keeps_offsets() {
        let text = "ёжик ultrathink — 🎉 chillax";
        for letter in keyword_letters(Harness::Omp, text) {
            assert!(text.is_char_boundary(letter.range.start));
            assert!(text.is_char_boundary(letter.range.end));
        }
        assert_eq!(words(Harness::Omp, text), ["ultrathink", "chillax"]);
        assert_eq!(words(Harness::Omp, "<b>ж</b> ultrathink"), ["ultrathink"]);
    }
}
