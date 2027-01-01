//! Left context shared by learning and completion, so both see the same
//! history: the previous one or two prose words, a sentence start, or
//! nothing when code, digits, or markup break the chain.

use crate::prose::{is_letter, is_soft_wrap};

/// Sentence/line start pseudo-word (Norvig's `<S>` maps onto it).
pub const BOS: &str = "<s>";

/// How far back (in characters) a gap between two words may reach.
const MAX_GAP: usize = 64;

/// One side of a left context.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Slot {
    #[default]
    /// Unknown: code or symbols broke the chain.
    None,
    /// Sentence or line start.
    Bos,
    /// A prose word, lowercased into the caller's buffer.
    Word,
}

/// Left context of a word: `v` is the word right before it, `u` the one before
/// `v`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub u: Slot,
    pub v: Slot,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gap {
    Join,
    Stop,
    Break,
}

/// `[\p{L}\p{M}']`, the characters of a word.
#[inline]
fn is_word_code(c: char) -> bool {
    c == '\'' || is_letter(c)
}

fn classify_gap(gap: &str) -> Gap {
    let mut kind = Gap::Join;
    for c in gap.chars() {
        match c {
            ' ' | '\t' | ',' | ';' | '-' | '\u{2013}' | '\u{2014}' => {}
            '\n' | '.' | '!' | '?' | ':' => kind = Gap::Stop,
            c if is_soft_wrap(c) => {}
            _ => return Gap::Break,
        }
    }
    kind
}

/// `text[..end]` when `end` is a valid byte offset, else the whole text.
fn prefix(text: &str, end: usize) -> &str {
    text.get(..end).unwrap_or(text)
}

/// Start of the gap ending at `end`: walks back over non-word characters,
/// at most [`MAX_GAP`] of them.
fn gap_start(text: &str, end: usize) -> usize {
    let mut at = end.min(text.len());
    for (steps, (i, c)) in prefix(text, end).char_indices().rev().enumerate() {
        if steps >= MAX_GAP || is_word_code(c) {
            break;
        }
        at = i;
    }
    at
}

/// The prose word ending at `end`, lowercased into `out`; returns its start,
/// or `None` when the token looks like code (glued to a symbol, camelCase).
/// Whether the character before `start` can precede a prose word.
fn preceded(text: &str, start: usize) -> bool {
    prefix(text, start)
        .chars()
        .next_back()
        .is_none_or(|before| matches!(before, ' ' | '\t' | '\n' | '-') || is_soft_wrap(before))
}

fn word_ending_at(text: &str, end: usize, out: &mut String) -> Option<usize> {
    let end = prefix(text, end).len();
    let mut start = end;
    for (i, c) in prefix(text, end).char_indices().rev() {
        if !is_word_code(c) {
            break;
        }
        start = i;
    }
    if start == end || !preceded(text, start) {
        return None;
    }
    let word = text.get(start..end)?;
    if is_camel_word(word) {
        return None;
    }
    out.clear();
    for c in word.chars() {
        out.extend(c.to_lowercase());
    }
    Some(start)
}

/// Whether `word` has a lowercase-to-uppercase step (`fooBar`).
fn is_camel_word(word: &str) -> bool {
    word.as_bytes().windows(2).any(|pair| {
        matches!(pair, [lower, upper] if lower.is_ascii_lowercase() && upper.is_ascii_uppercase())
    })
}

fn none_context() -> Context {
    Context {
        u: Slot::None,
        v: Slot::None,
    }
}

/// Buffers for the two context slots of `context_before`.
pub struct ContextWords<'a> {
    /// Buffer of the word before the word before.
    pub u: &'a mut String,
    /// Buffer of the previous word.
    pub v: &'a mut String,
}

/// Left context of the word starting at byte `end` of `text`. Word slots are
/// lowercased into `words.u` / `words.v`.
pub fn context_before(text: &str, end: usize, words: ContextWords<'_>) -> Context {
    let ContextWords { u, v } = words;
    let end = prefix(text, end).len();
    let g1 = gap_start(text, end);
    if g1 == 0 {
        return Context {
            u: Slot::None,
            v: Slot::Bos,
        };
    }
    match classify_gap(text.get(g1..end).unwrap_or("")) {
        Gap::Break => return none_context(),
        Gap::Stop => {
            return Context {
                u: Slot::None,
                v: Slot::Bos,
            };
        }
        Gap::Join => {}
    }
    let Some(prev) = word_ending_at(text, g1, v) else {
        return none_context();
    };
    context_after(text, prev, u)
}

fn context_after(text: &str, prev: usize, u: &mut String) -> Context {
    let g2 = gap_start(text, prev);
    if g2 == 0 {
        return Context {
            u: Slot::Bos,
            v: Slot::Word,
        };
    }
    match classify_gap(text.get(g2..prev).unwrap_or("")) {
        Gap::Break => Context {
            u: Slot::None,
            v: Slot::Word,
        },
        Gap::Stop => Context {
            u: Slot::Bos,
            v: Slot::Word,
        },
        Gap::Join => {
            let u_slot = if word_ending_at(text, g2, u).is_some() {
                Slot::Word
            } else {
                Slot::None
            };
            Context {
                u: u_slot,
                v: Slot::Word,
            }
        }
    }
}

/// Lowercase `text` into `out`.
pub fn lowercase_into(text: &str, out: &mut String) {
    out.clear();
    for c in text.chars() {
        out.extend(c.to_lowercase());
    }
}

/// Case "tail" of a surface form: the word with its first letter lowercased.
/// Sentence-initial capitals are positional, so only the tail identifies a
/// word's own casing (`API`, `PRs`, `OAuth`).
pub fn case_tail_into(surface: &str, out: &mut String) {
    out.clear();
    let mut chars = surface.chars();
    if let Some(first) = chars.next() {
        out.extend(first.to_lowercase());
        out.push_str(chars.as_str());
    }
}
