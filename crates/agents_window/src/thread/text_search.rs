//! Looks for the text of one edit in the texts of the others. A long session has hundreds of edits
//! of one file, and each of them is looked for in all those before it.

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

#[cfg(test)]
mod tests {
    use std::{cell::Cell, path::PathBuf};

    use super::*;
    use crate::thread::{ComputedDiff, FileDiff, combined_excerpts};

    thread_local! {
        static FINDERS: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn note_finder() {
        FINDERS.set(FINDERS.get() + 1);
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
