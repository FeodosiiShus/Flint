//! Looks for the text of one edit in the texts of the others. A long session has hundreds of edits
//! of one file, and each of them is looked for in all those before it.

use std::borrow::Cow;

use memchr::memmem::{self, Finder};

/// How much of a text is looked for before all of it.
const PROBE_BYTES: usize = 32;

/// Takes longer to make for a long text than to use.
pub(super) fn finder_of(part: &str) -> Finder<'_> {
    #[cfg(test)]
    tests::note_finder();
    Finder::new(part)
}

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
    only_place_of(&finder_of(part), text)
}

/// The same for the text of `finder`, which is not empty.
pub(super) fn only_place_of(finder: &Finder, text: &str) -> Option<usize> {
    let length = finder.needle().len();
    if length > text.len() {
        return None;
    }
    let place = finder.find(text.as_bytes())?;
    let rest = text.as_bytes().get(place + length..)?;
    finder.find(rest).is_none().then_some(place)
}

/// How many bytes at the end of `above` are the start of `below` as well, for each number of whole
/// lines that are.
pub(super) fn shared_lines(above: &str, below: &str) -> impl Iterator<Item = usize> {
    above.match_indices('\n').filter_map(move |(line_end, _)| {
        let shared = above.get(line_end + 1..).filter(|text| !text.is_empty())?;
        let rest = below.strip_prefix(shared)?;
        (shared.ends_with('\n') || rest.starts_with('\n')).then_some(shared.len())
    })
}

pub(super) fn common_start(one: &str, other: &str) -> usize {
    let pairs = one.bytes().zip(other.bytes());
    pairs.take_while(|(one, other)| one == other).count()
}

pub(super) fn common_end(one: &str, other: &str) -> usize {
    let pairs = one.bytes().rev().zip(other.bytes().rev());
    pairs.take_while(|(one, other)| one == other).count()
}

/// `text` as Claude Code shows it in its diffs: with two spaces for each tab at the start of a
/// line, and without the carriage returns of CRLF.
pub(super) fn as_claude_shows(text: &str) -> Cow<'_, str> {
    #[cfg(test)]
    tests::note_conversion();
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
    use std::{cell::Cell, path::PathBuf, sync::Arc};

    use super::*;
    use crate::thread::{ComputedDiff, FileDiff, combined_excerpts};

    thread_local! {
        static FINDERS: Cell<usize> = const { Cell::new(0) };
    }

    thread_local! {
        pub(super) static CONVERSIONS: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn note_finder() {
        FINDERS.set(FINDERS.get() + 1);
    }

    pub(super) fn note_conversion() {
        CONVERSIONS.set(CONVERSIONS.get() + 1);
    }

    fn finders_for(edit_count: usize) -> usize {
        let edits = (0..edit_count)
            .map(|index| {
                let body = (0..20)
                    .map(|line| format!("    let value_{index:05}_{line} = compute({line});\n"))
                    .collect::<String>();
                ComputedDiff::deferred(FileDiff {
                    path: PathBuf::from("/src/lib.rs"),
                    new_text: body.replace("compute", "derive"),
                    old_text: Some(body),
                })
            })
            .collect::<Vec<_>>();
        let edits = edits.iter().collect::<Vec<_>>();
        FINDERS.set(0);
        assert_eq!(combined_excerpts(&edits, None).len(), edit_count);
        FINDERS.get()
    }

    #[test]
    fn twice_the_edits_take_twice_the_work() {
        assert_eq!(finders_for(100), 100);
        assert_eq!(finders_for(200), 200);
    }

    #[test]
    fn a_known_excerpts_shown_text_is_not_made_again() {
        use crate::thread::{ChangedFileSource, FileDiff, SourceExcerpt, combined_excerpt_results};
        let file = Arc::new(FileDiff {
            path: PathBuf::from("/src/file.go"),
            old_text: Some("\tone\n".to_string()),
            new_text: "\tTWO\n".to_string(),
        });
        let edit = ComputedDiff::deferred(file.clone());
        let edits = [&edit];
        let source = ChangedFileSource {
            edits: vec![file.clone()],
            writes: 1,
            waits_for_edits: false,
            excerpts: vec![SourceExcerpt {
                edit: 0,
                combined: None,
                shown: Some(file.as_claude_shows().map(Arc::new)),
            }],
        };
        CONVERSIONS.set(0);
        assert_eq!(combined_excerpt_results(&edits, Some(&source)).len(), 1);
        assert_eq!(
            CONVERSIONS.get(),
            0,
            "the known excerpt keeps the text Claude Code shows"
        );
    }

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
