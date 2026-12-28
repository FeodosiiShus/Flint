use std::borrow::Cow;

use memchr::memmem::{self, Finder};

/// How much of a text is looked for before all of it.
const PROBE_BYTES: usize = 32;

/// Where `part` is in `text`, if it is there just once.
pub(super) fn only_place(text: &str, part: &str) -> Option<usize> {
    if part.is_empty() {
        return text.is_empty().then_some(0);
    }
    if part.len() > text.len() {
        return None;
    }
    // Mostly there is nothing to find, and then this is enough.
    let start = part
        .as_bytes()
        .get(..PROBE_BYTES)
        .unwrap_or(part.as_bytes());
    memmem::find(text.as_bytes(), start)?;
    only_place_of(&Finder::new(part), text)
}

/// The same for the text of `finder`, which is not empty.
fn only_place_of(finder: &Finder, text: &str) -> Option<usize> {
    let length = finder.needle().len();
    if length > text.len() {
        return None;
    }
    let place = finder.find(text.as_bytes())?;
    let rest = text.as_bytes().get(place + length..)?;
    finder.find(rest).is_none().then_some(place)
}

/// `text` as Claude Code shows it in its diffs: with two spaces for each tab at the start of a
/// line, and without the carriage returns of CRLF.
pub(super) fn as_claude_shows(text: &str) -> Cow<'_, str> {
    let has = |part: &str| memmem::find(text.as_bytes(), part.as_bytes()).is_some();
    if !text.starts_with('\t') && !has("\n\t") && !has("\r\n") {
        return Cow::Borrowed(text);
    }
    let mut shown = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let unindented = line.trim_start_matches('\t');
        shown.push_str(&"  ".repeat(line.len() - unindented.len()));
        match unindented.strip_suffix("\r\n") {
            Some(unindented) => {
                shown.push_str(unindented);
                shown.push('\n');
            }
            None => shown.push_str(unindented),
        }
    }
    Cow::Owned(shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest::proptest! {
        #[test]
        fn a_text_is_found_where_it_is_the_only_one(
            text in "[ab\u{e9}]{0,60}",
            part in "[ab\u{e9}]{0,40}",
            copies in 0usize..3,
        ) {
            let text = format!("{text}{}{text}", part.repeat(copies));
            let mut places = text.match_indices(&part).map(|(place, _)| place);
            let expected = places.next().filter(|_| places.next().is_none());
            proptest::prop_assert_eq!(only_place(&text, &part), expected);
        }
    }
}
