use std::{borrow::Cow, ops::Range, path::PathBuf, sync::Arc};

use git::status::DiffStat;
use language::LineEnding;

use super::{
    ComputedDiff, DiffLine, DiffState, FileDiff, MAX_DIFF_BYTES, UNPLACED_HUNK, trim_newline,
};

const CONTEXT_LINES: u32 = 3;
const COMPARING_NOTE: &str = "Comparing…";

pub(crate) fn too_large_note(size: usize) -> String {
    format!(
        "Too large to compare line by line ({} MB)",
        size.div_ceil(1024 * 1024)
    )
}

impl ComputedDiff {
    pub(crate) fn waiting_for_texts(
        path: PathBuf,
        is_new: bool,
        stat: DiffStat,
        previous: Option<&Self>,
    ) -> Self {
        let previous = previous.filter(|previous| previous.file.old_text.is_none() == is_new);
        let (file, lines) = match previous {
            Some(previous) => (previous.file.clone(), previous.lines.clone()),
            None => (
                Arc::new(FileDiff {
                    path,
                    old_text: (!is_new).then(String::new),
                    new_text: String::new(),
                }),
                Arc::from([DiffLine::Hunk(COMPARING_NOTE.to_string())]),
            ),
        };
        Self {
            file,
            lines,
            added: 0,
            removed: 0,
            state: DiffState::Pending,
            place: previous.and_then(|previous| previous.place),
            line: None,
            renamed_from: None,
        }
        .counted_by_git(stat)
    }

    pub(crate) fn with_texts(file: FileDiff, stat: Option<DiffStat>) -> Self {
        let size = file.size();
        if size > MAX_DIFF_BYTES {
            return Self::with_note(
                file.path,
                file.old_text.is_none(),
                stat.unwrap_or_default(),
                too_large_note(size),
            );
        }
        let note = file.old_text.as_deref().and_then(|old_text| {
            if old_text == file.new_text.as_str() {
                Some("No text changes")
            } else if line_endings_match(old_text, &file.new_text) {
                Some("Only line endings changed")
            } else {
                None
            }
        });
        if let Some(note) = note {
            return Self::with_note(file.path, false, stat.unwrap_or_default(), note.to_string());
        }
        let diff = Self::new(file);
        match stat {
            Some(stat) => diff.counted_by_git(stat),
            None => diff,
        }
    }

    pub(crate) fn with_note(path: PathBuf, is_new: bool, stat: DiffStat, note: String) -> Self {
        Self {
            file: Arc::new(FileDiff {
                path,
                old_text: (!is_new).then(String::new),
                new_text: String::new(),
            }),
            lines: Arc::from([DiffLine::Hunk(note)]),
            added: 0,
            removed: 0,
            state: DiffState::Ready,
            place: None,
            line: None,
            renamed_from: None,
        }
        .counted_by_git(stat)
    }

    fn counted_by_git(mut self, stat: DiffStat) -> Self {
        self.added = stat.added as usize;
        self.removed = stat.deleted as usize;
        self
    }
}

fn line_endings_match(old_text: &str, new_text: &str) -> bool {
    if !old_text.contains('\r') && !new_text.contains('\r') {
        return false;
    }
    normalize_line_endings(old_text) == normalize_line_endings(new_text)
}

fn normalize_line_endings(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        LineEnding::normalize_cow(Cow::Borrowed(text))
    } else {
        Cow::Borrowed(text)
    }
}

pub(super) fn unified_lines(
    old_text: &str,
    new_text: &str,
    lines_before: Option<usize>,
) -> Vec<DiffLine> {
    let changes = language::line_diff(old_text, new_text);
    let old_lines = old_text.split_inclusive('\n').collect::<Vec<_>>();
    let new_lines = new_text.split_inclusive('\n').collect::<Vec<_>>();
    let old_line_count = old_lines.len() as u32;
    let mut lines = Vec::new();
    let hunks = changes.chunk_by(|(before, _), (next, _)| {
        next.start.saturating_sub(before.end) <= 2 * CONTEXT_LINES
    });
    for hunk in hunks {
        let (Some((first_old, first_new)), Some((last_old, last_new))) =
            (hunk.first(), hunk.last())
        else {
            continue;
        };
        let leading = first_old.start.min(CONTEXT_LINES);
        let trailing = old_line_count
            .saturating_sub(last_old.end)
            .min(CONTEXT_LINES);
        let old_range = first_old.start - leading..last_old.end + trailing;
        let new_range = first_new.start - leading..last_new.end + trailing;
        lines.push(DiffLine::Hunk(match lines_before {
            Some(lines_before) => format!(
                "@@ -{} +{} @@",
                hunk_range(&old_range, lines_before),
                hunk_range(&new_range, lines_before)
            ),
            None => UNPLACED_HUNK.to_string(),
        }));
        let mut position = old_range.start;
        for (removed, added) in hunk {
            push_lines(
                &mut lines,
                &old_lines,
                position..removed.start,
                DiffLine::Context,
            );
            push_lines(&mut lines, &old_lines, removed.clone(), DiffLine::Removed);
            push_lines(&mut lines, &new_lines, added.clone(), DiffLine::Added);
            position = removed.end;
        }
        push_lines(
            &mut lines,
            &old_lines,
            position..old_range.end,
            DiffLine::Context,
        );
    }
    lines
}

fn hunk_range(range: &Range<u32>, lines_before: usize) -> String {
    let count = range.len();
    let start = range.start as usize + usize::from(count > 0) + lines_before;
    if count == 1 {
        start.to_string()
    } else {
        format!("{start},{count}")
    }
}

fn push_lines(
    lines: &mut Vec<DiffLine>,
    source: &[&str],
    range: Range<u32>,
    kind: fn(String) -> DiffLine,
) {
    let texts = source
        .get(range.start as usize..range.end as usize)
        .unwrap_or_default();
    lines.extend(texts.iter().map(|text| kind(trim_newline(text))));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(old_text: &str, new_text: &str) -> (usize, usize) {
        super::super::count_lines(&unified_lines(old_text, new_text, Some(0)))
    }

    #[test]
    fn hunks_have_three_lines_of_context_and_join_when_these_meet() {
        let old_text = (1..=20).map(|line| format!("{line}\n")).collect::<String>();
        let new_text = old_text
            .replace("\n5\n", "\nfive\n")
            .replace("\n11\n", "\neleven\n");
        let joined = unified_lines(&old_text, &new_text, Some(0));
        assert_eq!(joined[0], DiffLine::Hunk("@@ -2,13 +2,13 @@".into()));
        assert_eq!(
            joined
                .iter()
                .filter(|line| matches!(line, DiffLine::Hunk(_)))
                .count(),
            1
        );

        let new_text = old_text
            .replace("\n5\n", "\nfive\n")
            .replace("\n13\n", "\n");
        let apart = unified_lines(&old_text, &new_text, Some(0))
            .into_iter()
            .filter(|line| matches!(line, DiffLine::Hunk(_)))
            .collect::<Vec<_>>();
        assert_eq!(
            apart,
            [
                DiffLine::Hunk("@@ -2,7 +2,7 @@".into()),
                DiffLine::Hunk("@@ -10,7 +10,6 @@".into()),
            ]
        );
    }

    #[test]
    fn line_endings_count_as_git_counts_them() {
        assert_eq!(counts("a\nb\n", "a\r\nb\r\n"), (2, 2));
        assert_eq!(counts("a\nb\n", "a\nb"), (1, 1));
        assert_eq!(counts("", "a\nb\n"), (2, 0));
        assert_eq!(counts("a\nb\n", ""), (0, 2));
        assert_eq!(counts("a\n", "a\n"), (0, 0));
    }

    #[test]
    fn a_new_and_an_emptied_file_start_at_line_zero_as_in_git() {
        assert_eq!(
            unified_lines("", "a\n", Some(0))[0],
            DiffLine::Hunk("@@ -0,0 +1 @@".into())
        );
        assert_eq!(
            unified_lines("a\n", "", Some(0))[0],
            DiffLine::Hunk("@@ -1 +0,0 @@".into())
        );
    }
}
