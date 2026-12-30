//! Ukrainian writes the apostrophe of a word as `’` or `ʼ`. The engine knows
//! only `'`, so text is normalized on the way in and suggestions are restored to
//! the user's own apostrophe on the way out.

use std::borrow::Cow;

const TYPOGRAPHIC: [char; 2] = ['\u{2019}', '\u{02BC}'];

/// `text` with every apostrophe inside a word, or at the very end of a word
/// being typed, replaced by `'`. Character positions are unchanged.
pub fn normalize(text: &str) -> Cow<'_, str> {
    if !text.contains(TYPOGRAPHIC) {
        return Cow::Borrowed(text);
    }
    let is_letter = |c: char| c.is_alphabetic() && !TYPOGRAPHIC.contains(&c);
    let mut previous = ' ';
    let mut chars = text.chars().peekable();
    let mut normalized = String::with_capacity(text.len());
    while let Some(c) = chars.next() {
        let inside = TYPOGRAPHIC.contains(&c)
            && is_letter(previous)
            && chars.peek().is_none_or(|&next| is_letter(next));
        normalized.push(if inside { '\'' } else { c });
        previous = c;
    }
    Cow::Owned(normalized)
}

/// The apostrophe the user typed last on the current line.
pub fn typed_in(before: &str) -> char {
    let line = before.rsplit('\n').next().unwrap_or(before);
    line.chars()
        .rev()
        .find(|c| *c == '\'' || TYPOGRAPHIC.contains(c))
        .unwrap_or('\'')
}

/// `text` written with `apostrophe`.
pub fn restore(text: String, apostrophe: char) -> String {
    if apostrophe == '\'' || !text.contains('\'') {
        text
    } else {
        text.replace('\'', apostrophe.encode_utf8(&mut [0; 4]))
    }
}
