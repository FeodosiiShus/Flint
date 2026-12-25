//! Recognizes edits that somebody made in a conflicted file, so that resolving its conflict doesn't
//! discard them silently.

use std::{iter::Peekable, ops::Range, vec::IntoIter};

use anyhow::Result;
use git::repository::RepoPath;
use gpui::{AsyncApp, Entity};
use language::{LineEnding, line_diff};
use project::{Project, git_store::Repository};

use super::flows::BYTE_ORDER_MARK;
use super::model_loading::open_working_tree_buffer;

/// The text the user currently has in the file: unsaved changes of an open editor, otherwise the
/// file on disk, which can be newer than the buffer. `None` if the file doesn't exist.
pub(super) async fn current_text(
    project: &Entity<Project>,
    repository: &Entity<Repository>,
    repo_path: &RepoPath,
    cx: &mut AsyncApp,
) -> Result<Option<String>> {
    let buffer = open_working_tree_buffer(project, repository, repo_path, cx).await?;
    let (is_dirty, buffer_text) =
        buffer.read_with(cx, |buffer, _| (buffer.is_dirty(), buffer.text()));
    if is_dirty {
        return Ok(Some(comparable_text(&buffer_text)));
    }
    let fs = project.read_with(cx, |project, _| project.fs().clone());
    let absolute_path = repository.read_with(cx, |repository, _| {
        repository.repo_path_to_abs_path(repo_path)
    });
    if fs.metadata(&absolute_path).await?.is_none() {
        return Ok(None);
    }
    let bytes = fs.load_bytes(&absolute_path).await?;
    // Only the buffer knows how to decode other encodings.
    Ok(Some(match String::from_utf8(bytes) {
        Ok(text) => comparable_text(&text),
        Err(_) => comparable_text(&buffer_text),
    }))
}

/// The hand-edited text of the file, or `None` if it holds what git left there. If the user picks
/// the new content, a file that equals one whole side doesn't count as edited: that text stays in
/// git, and some files, such as those with the attribute `-merge`, are left like that by git.
pub(crate) async fn hand_edited_text(
    project: &Entity<Project>,
    repository: &Entity<Repository>,
    repo_path: &RepoPath,
    picked_by_user: bool,
    cx: &mut AsyncApp,
) -> Result<Option<String>> {
    let blobs = repository
        .update(cx, |repository, cx| {
            repository.load_conflict_blobs(repo_path.clone(), cx)
        })
        .await?;
    let decode =
        |blob: Option<Vec<u8>>| blob.map(|bytes| comparable_text(&String::from_utf8_lossy(&bytes)));
    let (base, ours, theirs) = (decode(blobs.base), decode(blobs.ours), decode(blobs.theirs));
    let text = current_text(project, repository, repo_path, cx).await?;
    Ok(text.filter(|text| {
        let is_whole_side = Some(text) == ours.as_ref() || Some(text) == theirs.as_ref();
        !(picked_by_user && is_whole_side)
            && !is_left_by_git(text, base.as_deref(), ours.as_deref(), theirs.as_deref())
    }))
}

/// Buffers keep the byte order mark and the line endings apart from the text. In a conflict that
/// reaches up to the first line, the mark of each side is inside the file, at the start of a line.
pub(super) fn comparable_text(text: &str) -> String {
    let mut text = text.to_string();
    LineEnding::normalize(&mut text);
    text.split_inclusive('\n')
        .map(|line| line.strip_prefix(BYTE_ORDER_MARK).unwrap_or(line))
        .collect()
}

/// The two texts a conflicted file stands for: every conflict replaced by our lines, and every
/// conflict replaced by their lines. They don't depend on the conflict style, the labels, or how
/// git shortens a conflict.
#[derive(Debug, Default, PartialEq, Eq)]
struct Sides {
    ours: String,
    theirs: String,
}

impl Sides {
    fn push(&mut self, ours: &str, theirs: &str) {
        self.ours.push_str(ours);
        self.theirs.push_str(theirs);
    }

    /// Git ends the last line of a conflict before it writes the closing marker, even when that side
    /// has no newline at its end.
    fn is_written_as(&self, found: &Self) -> bool {
        fn is_written_as(expected: &str, found: &str) -> bool {
            match found.strip_prefix(expected) {
                Some("") => true,
                Some("\n") => !expected.is_empty() && !expected.ends_with('\n'),
                _ => false,
            }
        }
        is_written_as(&self.ours, &found.ours) && is_written_as(&self.theirs, &found.theirs)
    }
}

/// Whether `text` is what git itself put into the working tree for a conflict between these
/// versions. Git can choose another of several equally short diffs than we do, so an untouched file
/// is sometimes not recognized. An edit passes as untouched only inside the base section of a
/// diff3-style conflict, which no resolution uses.
fn is_left_by_git(
    text: &str,
    base: Option<&str>,
    ours: Option<&str>,
    theirs: Option<&str>,
) -> bool {
    if let (Some(only), None) | (None, Some(only)) = (ours, theirs)
        && text == only
    {
        return true;
    }
    let Some(found) = sides_of_conflicted_text(text) else {
        return false;
    };
    let ours = ours.unwrap_or_default();
    let theirs = theirs.unwrap_or_default();
    let whole_file = Sides {
        ours: ours.to_string(),
        theirs: theirs.to_string(),
    };
    whole_file.is_written_as(&found)
        || merged_sides(base.unwrap_or_default(), ours, theirs).is_written_as(&found)
}

fn is_marker(line: &str, marker: &str) -> bool {
    line.strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\n']))
}

fn sides_of_conflicted_text(text: &str) -> Option<Sides> {
    #[derive(PartialEq)]
    enum Section {
        Merged,
        Ours,
        Base,
        Theirs,
    }

    let mut sides = Sides::default();
    let mut section = Section::Merged;
    for line in text.split_inclusive('\n') {
        match section {
            Section::Merged if is_marker(line, "<<<<<<<") => section = Section::Ours,
            Section::Merged => sides.push(line, line),
            Section::Ours if is_marker(line, "|||||||") => section = Section::Base,
            Section::Ours | Section::Base if is_marker(line, "=======") => {
                section = Section::Theirs
            }
            Section::Ours => sides.push(line, ""),
            Section::Base => {}
            Section::Theirs if is_marker(line, ">>>>>>>") => section = Section::Merged,
            Section::Theirs => sides.push("", line),
        }
    }
    (section == Section::Merged).then_some(sides)
}

/// Merges like git: changes that overlap or touch are a conflict, the others are taken from the
/// side that made them.
fn merged_sides(base: &str, ours: &str, theirs: &str) -> Sides {
    let base_lines: Vec<&str> = base.split_inclusive('\n').collect();
    let mut ours = ChangedSide::new(base, ours);
    let mut theirs = ChangedSide::new(base, theirs);
    let mut sides = Sides::default();
    let mut position = 0;
    loop {
        let next_start = [ours.next_start(), theirs.next_start()]
            .into_iter()
            .flatten()
            .min();
        let start = next_start.unwrap_or(base_lines.len());
        let unchanged = base_lines[position..start].concat();
        sides.push(&unchanged, &unchanged);
        if next_start.is_none() {
            return sides;
        }

        let mut end = start;
        let (mut ours_changed, mut theirs_changed) = (false, false);
        loop {
            let ours_grew = ours.take_until(&mut end);
            let theirs_grew = theirs.take_until(&mut end);
            ours_changed |= ours_grew;
            theirs_changed |= theirs_grew;
            if !ours_grew && !theirs_grew {
                break;
            }
        }
        let our_lines = ours.take_text(start..end);
        let their_lines = theirs.take_text(start..end);
        match (ours_changed, theirs_changed) {
            (true, false) => sides.push(&our_lines, &our_lines),
            (false, true) => sides.push(&their_lines, &their_lines),
            _ => sides.push(&our_lines, &their_lines),
        }
        position = end;
    }
}

struct ChangedSide<'a> {
    lines: Vec<&'a str>,
    hunks: Peekable<IntoIter<(Range<u32>, Range<u32>)>>,
    /// How many lines this side has more than the base, before and after the hunks taken last.
    offset_before: isize,
    offset_after: isize,
}

impl<'a> ChangedSide<'a> {
    fn new(base: &str, text: &'a str) -> Self {
        Self {
            lines: text.split_inclusive('\n').collect(),
            hunks: line_diff(base, text).into_iter().peekable(),
            offset_before: 0,
            offset_after: 0,
        }
    }

    fn next_start(&mut self) -> Option<usize> {
        self.hunks.peek().map(|(base, _)| base.start as usize)
    }

    /// Takes the hunks that start at or before the base line `end` and moves `end` behind them.
    fn take_until(&mut self, end: &mut usize) -> bool {
        let mut taken = false;
        while let Some((base, side)) = self.hunks.next_if(|(base, _)| base.start as usize <= *end) {
            *end = (*end).max(base.end as usize);
            self.offset_after = side.end as isize - base.end as isize;
            taken = true;
        }
        taken
    }

    /// The text of this side for the base lines whose hunks were taken last.
    fn take_text(&mut self, base: Range<usize>) -> String {
        let start = base.start.saturating_add_signed(self.offset_before);
        let end = base.end.saturating_add_signed(self.offset_after);
        self.offset_before = self.offset_after;
        self.lines
            .get(start..end)
            .map(|lines| lines.concat())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\n";
    const OURS: &str = "ONE\ntwo\nthree\nfour\nours\nsix\n";
    const THEIRS: &str = "one\ntwo\nTHREE\nfour\ntheirs\nsix\n";
    const LEFT_BY_GIT: &str =
        "ONE\ntwo\nTHREE\nfour\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\nsix\n";

    fn is_left(text: &str) -> bool {
        is_left_by_git(text, Some(BASE), Some(OURS), Some(THEIRS))
    }

    #[test]
    fn a_conflict_is_recognized_in_every_style_and_with_any_labels() {
        assert!(is_left(LEFT_BY_GIT));
        assert!(is_left(&LEFT_BY_GIT.replace("HEAD", "ours:renamed.txt")));
        assert!(is_left(
            &LEFT_BY_GIT.replace("=======", "||||||| 1234567\nfive\n=======")
        ));
    }

    #[test]
    fn every_kind_of_edit_is_noticed() {
        for edited in [
            // A line was added, changed or removed outside the conflict.
            LEFT_BY_GIT.replace("six\n", "six\nseven\n"),
            LEFT_BY_GIT.replace("two", "TWO"),
            LEFT_BY_GIT.replace("two\n", ""),
            // One side was edited inside the conflict.
            LEFT_BY_GIT.replace("theirs", "both"),
            // The conflict was resolved to one side, or to something else.
            "ONE\ntwo\nTHREE\nfour\nours\nsix\n".to_string(),
            "ONE\ntwo\nTHREE\nfour\nboth\nsix\n".to_string(),
            // The file was replaced by one side, emptied, or a marker was removed.
            OURS.to_string(),
            THEIRS.to_string(),
            String::new(),
            LEFT_BY_GIT.replace(">>>>>>> feature\n", ""),
        ] {
            assert!(!is_left(&edited), "the edit was not noticed: {edited:?}");
        }
    }

    #[test]
    fn a_byte_order_mark_inside_a_conflict_is_not_an_edit() {
        let text = comparable_text(
            "<<<<<<< HEAD\none\nours\n=======\n\u{feff}one\ntheirs\n>>>>>>> feature\n",
        );
        let theirs = comparable_text("\u{feff}one\r\ntheirs\r\n");
        assert_eq!(theirs, "one\ntheirs\n");
        assert!(is_left_by_git(
            &text,
            Some("one\ntwo\n"),
            Some("one\nours\n"),
            Some(&theirs)
        ));
    }

    #[test]
    fn sides_without_a_final_newline_are_recognized() {
        let text = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\n";
        assert!(is_left_by_git(
            text,
            Some("base"),
            Some("ours"),
            Some("theirs")
        ));
        let without_blank_line = "<<<<<<< HEAD\n=======\ntheirs\n>>>>>>> feature\n";
        assert!(!is_left_by_git(
            without_blank_line,
            Some("base\n"),
            Some("\n"),
            Some("theirs\n")
        ));
    }

    #[test]
    fn a_file_that_only_one_side_has_is_compared_with_that_side() {
        for (ours, theirs) in [(Some("added\n"), None), (None, Some("added\n"))] {
            assert!(is_left_by_git("added\n", None, ours, theirs));
            assert!(!is_left_by_git("added\nby hand\n", None, ours, theirs));
            assert!(!is_left_by_git("", None, ours, theirs));
        }
    }

    #[test]
    fn a_file_added_on_both_sides_is_one_conflict() {
        let text = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\n";
        assert!(is_left_by_git(text, None, Some("ours\n"), Some("theirs\n")));
        assert!(!is_left_by_git(
            &format!("by hand\n{text}"),
            None,
            Some("ours\n"),
            Some("theirs\n")
        ));
    }
}
