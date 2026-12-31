use std::borrow::Cow;

use language::LineEnding;

/// The words for a file whose texts are the same: only its permissions (or
/// nothing visible in the text) changed.
pub const NO_TEXT_CHANGES: &str = "No text changes";

/// The words for a file whose texts differ only in their line endings.
pub const ONLY_LINE_ENDINGS_CHANGED: &str = "Only line endings changed";

/// Why a changed file has no lines to show, in the words the Changes tab of
/// the Agents window uses. `None` when the texts differ in more than their
/// line endings; the caller then shows the lines themselves.
pub fn no_text_change_reason(old_text: Option<&str>, new_text: &str) -> Option<&'static str> {
    let old_text = old_text?;
    if old_text == new_text {
        Some(NO_TEXT_CHANGES)
    } else if line_endings_only_change(old_text, new_text) {
        Some(ONLY_LINE_ENDINGS_CHANGED)
    } else {
        None
    }
}

fn line_endings_only_change(old_text: &str, new_text: &str) -> bool {
    if !old_text.contains('\r') && !new_text.contains('\r') {
        return false;
    }
    normalize(old_text) == normalize(new_text)
}

fn normalize(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        LineEnding::normalize_cow(Cow::Borrowed(text))
    } else {
        Cow::Borrowed(text)
    }
}

#[cfg(test)]
mod tests {
    use super::no_text_change_reason;

    #[test]
    fn reasons_match_the_agents_window_words() {
        // Cyrillic letters and an emoji ride along, as elsewhere in the tests.
        let cases: &[((Option<&str>, &str), Option<&str>)] = &[
            (
                (Some("привет\n🐙\n"), "привет\n🐙\n"),
                Some("No text changes"),
            ),
            (
                (Some("one\r\ntwo\r\n"), "one\ntwo\n"),
                Some("Only line endings changed"),
            ),
            (
                (Some("one\ntwo\n"), "one\r\ntwo\n"),
                Some("Only line endings changed"),
            ),
            ((Some("one\ntwo\n"), "one\nthree\n"), None),
            ((Some("one\ntwo\n"), "one\ntwo"), None),
            ((None, "new\n"), None),
        ];
        for ((old_text, new_text), expected) in cases {
            assert_eq!(
                no_text_change_reason(*old_text, new_text),
                *expected,
                "old: {old_text:?}, new: {new_text:?}"
            );
        }
    }
}
