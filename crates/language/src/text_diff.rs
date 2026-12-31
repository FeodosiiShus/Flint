use crate::{CharClassifier, CharKind, CharScopeContext, LanguageScope};
use anyhow::{Context, anyhow};
use imara_diff::{Algorithm, Diff, InternedInput, Token, sources::lines};
use std::{iter, ops::Range, sync::Arc};

const MAX_WORD_DIFF_LEN: usize = 512;
const MAX_WORD_DIFF_LINE_COUNT: usize = 8;

fn text_range<'a>(text: &'a str, range: &Range<usize>) -> &'a str {
    text.get(range.clone()).unwrap_or("")
}

fn token_slice<'a>(tokens: &'a [Token], range: &Range<usize>) -> &'a [Token] {
    tokens.get(range.clone()).unwrap_or(&[])
}

fn token_range(range: &Range<u32>) -> Range<usize> {
    range.start as usize..range.end as usize
}

fn token_len(texts: &[&str], tokens: &[Token]) -> usize {
    tokens
        .iter()
        .map(|token| texts.get(token.0 as usize).map_or(0, |text| text.len()))
        .sum()
}

/// An [`InternedInput`] together with the text of each token, by token id.
///
/// `Interner` can only be read by indexing, which panics on a missing token, so the
/// texts are kept in a plain slice that is read with `get` instead.
#[derive(Default)]
struct TrackedInternedInput<'a> {
    input: InternedInput<&'a str>,
    texts: Vec<&'a str>,
}

impl<'a> TrackedInternedInput<'a> {
    fn new(before: impl Iterator<Item = &'a str>, after: impl Iterator<Item = &'a str>) -> Self {
        let mut tracked = Self::default();
        tracked.update_before(before);
        tracked.update_after(after);
        tracked
    }

    fn clear(&mut self) {
        self.input.clear();
        self.texts.clear();
    }

    fn update_before(&mut self, tokens: impl Iterator<Item = &'a str>) {
        self.input.before.clear();
        for text in tokens {
            let token = self.input.interner.intern(text);
            if token.0 as usize == self.texts.len() {
                self.texts.push(text);
            }
            self.input.before.push(token);
        }
    }

    fn update_after(&mut self, tokens: impl Iterator<Item = &'a str>) {
        self.input.after.clear();
        for text in tokens {
            let token = self.input.interner.intern(text);
            if token.0 as usize == self.texts.len() {
                self.texts.push(text);
            }
            self.input.after.push(token);
        }
    }
}

/// Computes a diff between two strings, returning a unified diff string.
pub fn unified_diff(old_text: &str, new_text: &str) -> String {
    unified_diff_with_offsets(old_text, new_text, 0, 0)
}

/// Computes a diff between two strings, returning a unified diff string with
/// hunk headers adjusted to reflect the given starting line numbers (zero-indexed).
pub fn unified_diff_with_offsets(
    old_text: &str,
    new_text: &str,
    old_start_line: u32,
    new_start_line: u32,
) -> String {
    unified_diff_with_context(old_text, new_text, old_start_line, new_start_line, 3)
}

/// Computes a diff between two strings, returning a unified diff string with
/// hunk headers adjusted to reflect the given starting line numbers (zero-indexed),
/// and a configurable number of context lines around changes.
pub fn unified_diff_with_context(
    old_text: &str,
    new_text: &str,
    old_start_line: u32,
    new_start_line: u32,
    context_lines: u32,
) -> String {
    // The builder appends its own line terminators, so tokenize without them.
    let input = TrackedInternedInput::new(old_text.lines(), new_text.lines());
    let diff = Diff::compute(Algorithm::Histogram, &input.input);
    let mut builder =
        OffsetUnifiedDiffBuilder::new(&input, old_start_line, new_start_line, context_lines);
    for hunk in diff.hunks() {
        builder.process_change(hunk.before, hunk.after);
    }
    builder.finish()
}

/// A unified diff builder that applies line number offsets to hunk headers.
struct OffsetUnifiedDiffBuilder<'a> {
    before: &'a [Token],
    after: &'a [Token],
    texts: &'a [&'a str],

    pos: u32,
    before_hunk_start: u32,
    after_hunk_start: u32,
    before_hunk_len: u32,
    after_hunk_len: u32,

    old_line_offset: u32,
    new_line_offset: u32,
    context_lines: u32,

    buffer: String,
    dst: String,
}

impl<'a> OffsetUnifiedDiffBuilder<'a> {
    fn new(
        input: &'a TrackedInternedInput<'a>,
        old_line_offset: u32,
        new_line_offset: u32,
        context_lines: u32,
    ) -> Self {
        Self {
            before_hunk_start: 0,
            after_hunk_start: 0,
            before_hunk_len: 0,
            after_hunk_len: 0,
            old_line_offset,
            new_line_offset,
            context_lines,
            buffer: String::with_capacity(8),
            dst: String::new(),
            texts: &input.texts,
            before: &input.input.before,
            after: &input.input.after,
            pos: 0,
        }
    }

    fn print_tokens(&mut self, tokens: &[Token], prefix: char) {
        for &token in tokens {
            let Some(text) = self.texts.get(token.0 as usize) else {
                continue;
            };
            self.buffer.push(prefix);
            self.buffer.push_str(text);
            self.buffer.push('\n');
        }
    }

    fn flush(&mut self) {
        if self.before_hunk_len == 0 && self.after_hunk_len == 0 {
            return;
        }

        let end = (self.pos + self.context_lines).min(self.before.len() as u32);
        self.update_pos(end, end);

        self.dst.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            self.before_hunk_start + 1 + self.old_line_offset,
            self.before_hunk_len,
            self.after_hunk_start + 1 + self.new_line_offset,
            self.after_hunk_len,
        ));
        self.dst.push_str(&self.buffer);
        self.buffer.clear();
        self.before_hunk_len = 0;
        self.after_hunk_len = 0;
    }

    fn update_pos(&mut self, print_to: u32, move_to: u32) {
        self.print_tokens(
            self.before
                .get(self.pos as usize..print_to as usize)
                .unwrap_or(&[]),
            ' ',
        );
        let len = print_to.saturating_sub(self.pos);
        self.pos = move_to;
        self.before_hunk_len += len;
        self.after_hunk_len += len;
    }
}

impl OffsetUnifiedDiffBuilder<'_> {
    fn process_change(&mut self, before: Range<u32>, after: Range<u32>) {
        if before.start.saturating_sub(self.pos) > self.context_lines * 2 {
            self.flush();
        }
        if self.before_hunk_len == 0 && self.after_hunk_len == 0 {
            self.pos = before.start.saturating_sub(self.context_lines);
            self.before_hunk_start = self.pos;
            self.after_hunk_start = after.start.saturating_sub(self.context_lines);
        }
        self.update_pos(before.start, before.end);
        self.before_hunk_len += before.end - before.start;
        self.after_hunk_len += after.end - after.start;
        self.print_tokens(
            self.before
                .get(before.start as usize..before.end as usize)
                .unwrap_or(&[]),
            '-',
        );
        self.print_tokens(
            self.after
                .get(after.start as usize..after.end as usize)
                .unwrap_or(&[]),
            '+',
        );
    }

    fn finish(mut self) -> String {
        self.flush();
        self.dst
    }
}

/// Computes a diff between two strings, returning a vector of old and new row
/// ranges.
pub fn line_diff(old_text: &str, new_text: &str) -> Vec<(Range<u32>, Range<u32>)> {
    let input = TrackedInternedInput::new(lines(old_text), lines(new_text));
    let mut diff = Diff::compute(Algorithm::Histogram, &input.input);
    diff.postprocess_lines(&input.input);
    diff.hunks().map(|hunk| (hunk.before, hunk.after)).collect()
}

/// Computes a diff between two strings, returning a vector of edits.
///
/// The edits are represented as tuples of byte ranges and replacement strings.
///
/// Internally, this function first performs a line-based diff, and then performs a second
/// word-based diff within hunks that replace small numbers of lines.
pub fn text_diff(old_text: &str, new_text: &str) -> Vec<(Range<usize>, Arc<str>)> {
    text_diff_with_options(old_text, new_text, DiffOptions::default())
}

/// The most edits that [`text_diff_keeping_rows`] replaces the large hunks of a text with, because
/// language servers apply the edits of a change one by one.
const MAX_ROW_EDITS: usize = 1000;

/// Like [`text_diff`], but replaces large hunks row by row instead of as a whole.
///
/// Positions inside a replaced range move to its end. If a rewritten function or a file with new
/// indentation were one edit, the cursor and the scroll position would leave their rows.
pub fn text_diff_keeping_rows(old_text: &str, new_text: &str) -> Vec<(Range<usize>, Arc<str>)> {
    let options = DiffOptions::default();
    let input = TrackedInternedInput::new(lines(old_text), lines(new_text));
    let mut hunks = Vec::new();
    let mut row_edit_count = 0;
    diff_internal(&input, &mut |old_bytes, new_bytes, old_rows, new_rows| {
        let row_edits = if old_bytes.is_empty()
            || new_bytes.is_empty()
            || should_perform_word_diff_within_hunk(
                &old_rows, &old_bytes, &new_rows, &new_bytes, &options,
            ) {
            None
        } else {
            let edits = row_edits(old_text, new_text, old_bytes.clone(), new_bytes.clone());
            row_edit_count += edits.len();
            Some(edits)
        };
        hunks.push((old_bytes, new_bytes, row_edits));
    });

    let rows_per_edit = row_edit_count.div_ceil(MAX_ROW_EDITS).max(1);
    let mut edits = Vec::new();
    for (old_bytes, new_bytes, row_edits) in hunks {
        if let Some(row_edits) = row_edits {
            edits.extend(row_edits.chunks(rows_per_edit).filter_map(|chunk| {
                let (first_old, first_new) = chunk.first()?;
                let (last_old, last_new) = chunk.last()?;
                let new_range = first_new.start..last_new.end;
                Some((
                    first_old.start..last_old.end,
                    text_range(new_text, &new_range).into(),
                ))
            }));
        } else {
            let old_start = old_bytes.start;
            edits.extend(
                text_diff(
                    text_range(old_text, &old_bytes),
                    text_range(new_text, &new_bytes),
                )
                .into_iter()
                .map(|(range, text)| (old_start + range.start..old_start + range.end, text)),
            );
        }
    }
    edits
}

/// The ranges to replace in both texts to turn one hunk into the other. Rows that differ only in
/// the whitespace around them are matched first, the others in their order.
fn row_edits(
    old_text: &str,
    new_text: &str,
    old_bytes: Range<usize>,
    new_bytes: Range<usize>,
) -> Vec<(Range<usize>, Range<usize>)> {
    let old_rows = row_ranges(old_text, old_bytes.clone());
    let new_rows = row_ranges(new_text, new_bytes.clone());
    let mut input = TrackedInternedInput::default();
    input.update_before(old_rows.iter().map(|row| text_range(old_text, row).trim()));
    input.update_after(new_rows.iter().map(|row| text_range(new_text, row).trim()));
    let diff = Diff::compute(Algorithm::Histogram, &input.input);

    let mut edits = Vec::new();
    let mut push = |old: Range<usize>, new: Range<usize>| {
        if text_range(old_text, &old) != text_range(new_text, &new) {
            edits.push((old, new));
        }
    };
    let mut old_row = 0;
    let mut new_row = 0;
    let end = old_rows.len() as u32..old_rows.len() as u32;
    let new_end = new_rows.len() as u32..new_rows.len() as u32;
    for (old_hunk, new_hunk) in diff
        .hunks()
        .map(|hunk| (hunk.before, hunk.after))
        .chain([(end, new_end)])
    {
        let old_prefix: &[Range<usize>] = old_rows
            .get(old_row..old_hunk.start as usize)
            .unwrap_or(&[]);
        let new_prefix: &[Range<usize>] = new_rows
            .get(new_row..new_hunk.start as usize)
            .unwrap_or(&[]);
        for (old, new) in old_prefix.iter().zip(new_prefix.iter()) {
            let (old_start, old_end) = trimmed_bounds(old_text, old);
            let (new_start, new_end) = trimmed_bounds(new_text, new);
            push(old.start..old_start, new.start..new_start);
            push(old_end..old.end, new_end..new.end);
        }
        old_row = old_hunk.end as usize;
        new_row = new_hunk.end as usize;

        let old_hunk: &[Range<usize>] = old_rows
            .get(old_hunk.start as usize..old_row)
            .unwrap_or(&[]);
        let new_hunk: &[Range<usize>] = new_rows
            .get(new_hunk.start as usize..new_row)
            .unwrap_or(&[]);
        for (old, new) in old_hunk.iter().zip(new_hunk) {
            if text_range(old_text, old).ends_with('\n')
                && text_range(new_text, new).ends_with('\n')
            {
                push(old.start..old.end - 1, new.start..new.end - 1);
            } else {
                push(old.clone(), new.clone());
            }
        }
        let paired = old_hunk.len().min(new_hunk.len());
        let rest = |rows: &[Range<usize>], next_row: usize, all: &[Range<usize>], end: usize| {
            let end = all.get(next_row).map_or(end, |row| row.start);
            rows.get(paired).map_or(end, |row| row.start)..end
        };
        push(
            rest(old_hunk, old_row, &old_rows, old_bytes.end),
            rest(new_hunk, new_row, &new_rows, new_bytes.end),
        );
    }
    edits
}

fn row_ranges(text: &str, bytes: Range<usize>) -> Vec<Range<usize>> {
    let mut start = bytes.start;
    text_range(text, &bytes)
        .split_inclusive('\n')
        .map(|row| {
            let range = start..start + row.len();
            start = range.end;
            range
        })
        .collect()
}

/// The start and the end of the text in a row, without the whitespace around it. The start of a
/// blank row is in front of its line break.
fn trimmed_bounds(text: &str, row: &Range<usize>) -> (usize, usize) {
    let line = text_range(text, row);
    let without_break = line.strip_suffix('\n').unwrap_or(line);
    let start = row.start + without_break.len() - without_break.trim_start().len();
    let end = row.start + without_break.trim_end().len();
    (start, end.max(start))
}

/// Computes word-level diff ranges between two strings.
///
/// Returns a tuple of (old_ranges, new_ranges) where each vector contains
/// the byte ranges of changed words in the respective text.
pub fn word_diff_ranges(
    old_text: &str,
    new_text: &str,
    options: DiffOptions,
) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut input = TrackedInternedInput::default();
    input.update_before(tokenize(old_text, options.language_scope.clone()));
    input.update_after(tokenize(new_text, options.language_scope));

    let mut old_ranges: Vec<Range<usize>> = Vec::new();
    let mut new_ranges: Vec<Range<usize>> = Vec::new();

    diff_internal(&input, &mut |old_byte_range, new_byte_range, _, _| {
        if !old_byte_range.is_empty() {
            if let Some(last) = old_ranges.last_mut()
                && last.end >= old_byte_range.start
            {
                last.end = old_byte_range.end;
            } else {
                old_ranges.push(old_byte_range);
            }
        }

        if !new_byte_range.is_empty() {
            if let Some(last) = new_ranges.last_mut()
                && last.end >= new_byte_range.start
            {
                last.end = new_byte_range.end;
            } else {
                new_ranges.push(new_byte_range);
            }
        }
    });

    (old_ranges, new_ranges)
}

/// Computes character-level diff between two strings.
///
/// Usually, you should use `text_diff`, which performs a word-wise diff.
pub fn char_diff<'a>(old_text: &'a str, new_text: &'a str) -> Vec<(Range<usize>, &'a str)> {
    let mut input = TrackedInternedInput::default();
    input.update_before(tokenize_chars(old_text));
    input.update_after(tokenize_chars(new_text));
    let mut edits: Vec<(Range<usize>, &str)> = Vec::new();
    diff_internal(&input, &mut |old_byte_range, new_byte_range, _, _| {
        let replacement = text_range(new_text, &new_byte_range);
        edits.push((old_byte_range, replacement));
    });
    edits
}

pub struct DiffOptions {
    pub language_scope: Option<LanguageScope>,
    pub max_word_diff_len: usize,
    pub max_word_diff_line_count: usize,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            language_scope: Default::default(),
            max_word_diff_len: MAX_WORD_DIFF_LEN,
            max_word_diff_line_count: MAX_WORD_DIFF_LINE_COUNT,
        }
    }
}

/// Computes a diff between two strings, using a specific language scope's
/// word characters for word-level diffing.
pub fn text_diff_with_options(
    old_text: &str,
    new_text: &str,
    options: DiffOptions,
) -> Vec<(Range<usize>, Arc<str>)> {
    let mut edits = Vec::new();
    let mut hunk_input = TrackedInternedInput::default();
    let input = TrackedInternedInput::new(lines(old_text), lines(new_text));
    diff_internal(&input, &mut |old_byte_range,
                                new_byte_range,
                                old_rows,
                                new_rows| {
        if should_perform_word_diff_within_hunk(
            &old_rows,
            &old_byte_range,
            &new_rows,
            &new_byte_range,
            &options,
        ) {
            let old_offset = old_byte_range.start;
            let new_offset = new_byte_range.start;
            hunk_input.clear();
            hunk_input.update_before(tokenize(
                text_range(old_text, &old_byte_range),
                options.language_scope.clone(),
            ));
            hunk_input.update_after(tokenize(
                text_range(new_text, &new_byte_range),
                options.language_scope.clone(),
            ));
            diff_internal(&hunk_input, &mut |old_byte_range, new_byte_range, _, _| {
                let old_byte_range =
                    old_offset + old_byte_range.start..old_offset + old_byte_range.end;
                let new_byte_range =
                    new_offset + new_byte_range.start..new_offset + new_byte_range.end;
                let replacement_text: Arc<str> = text_range(new_text, &new_byte_range).into();
                edits.push((old_byte_range, replacement_text));
            });
        } else {
            let replacement_text: Arc<str> = text_range(new_text, &new_byte_range).into();
            edits.push((old_byte_range, replacement_text));
        }
    });
    edits
}

pub fn apply_diff_patch(base_text: &str, patch: &str) -> Result<String, anyhow::Error> {
    let patch = diffy::Patch::from_str(patch).context("Failed to parse patch")?;
    let result = diffy::apply(base_text, &patch);
    result.map_err(|err| anyhow!(err))
}

pub fn apply_reversed_diff_patch(base_text: &str, patch: &str) -> Result<String, anyhow::Error> {
    let patch = diffy::Patch::from_str(patch).context("Failed to parse patch")?;
    let reversed = patch.reverse();
    diffy::apply(base_text, &reversed).map_err(|err| anyhow!(err))
}

fn should_perform_word_diff_within_hunk(
    old_row_range: &Range<u32>,
    old_byte_range: &Range<usize>,
    new_row_range: &Range<u32>,
    new_byte_range: &Range<usize>,
    options: &DiffOptions,
) -> bool {
    !old_byte_range.is_empty()
        && !new_byte_range.is_empty()
        && old_byte_range.len() <= options.max_word_diff_len
        && new_byte_range.len() <= options.max_word_diff_len
        && old_row_range.len() <= options.max_word_diff_line_count
        && new_row_range.len() <= options.max_word_diff_line_count
}

fn diff_internal(
    input: &TrackedInternedInput<'_>,
    on_change: &mut dyn FnMut(Range<usize>, Range<usize>, Range<u32>, Range<u32>),
) {
    let mut old_offset = 0;
    let mut new_offset = 0;
    let mut old_token_ix = 0;
    let mut new_token_ix = 0;
    let diff = Diff::compute(Algorithm::Histogram, &input.input);
    for hunk in diff.hunks() {
        let old_tokens = hunk.before;
        let new_tokens = hunk.after;
        old_offset += token_len(
            &input.texts,
            token_slice(
                &input.input.before,
                &(old_token_ix as usize..old_tokens.start as usize),
            ),
        );
        new_offset += token_len(
            &input.texts,
            token_slice(
                &input.input.after,
                &(new_token_ix as usize..new_tokens.start as usize),
            ),
        );
        let old_len = token_len(
            &input.texts,
            token_slice(&input.input.before, &token_range(&old_tokens)),
        );
        let new_len = token_len(
            &input.texts,
            token_slice(&input.input.after, &token_range(&new_tokens)),
        );
        let old_byte_range = old_offset..old_offset + old_len;
        let new_byte_range = new_offset..new_offset + new_len;
        old_token_ix = old_tokens.end;
        new_token_ix = new_tokens.end;
        old_offset = old_byte_range.end;
        new_offset = new_byte_range.end;
        on_change(old_byte_range, new_byte_range, old_tokens, new_tokens);
    }
}

fn tokenize_chars(text: &str) -> impl Iterator<Item = &str> {
    let mut chars = text.char_indices().peekable();
    iter::from_fn(move || {
        let (start, c) = chars.next()?;
        let end = start + c.len_utf8();
        text.get(start..end)
    })
}

fn tokenize(text: &str, language_scope: Option<LanguageScope>) -> impl Iterator<Item = &str> {
    let classifier =
        CharClassifier::new(language_scope).scope_context(Some(CharScopeContext::Completion));
    let mut chars = text.char_indices();
    let mut prev = None;
    let mut start_ix = 0;
    iter::from_fn(move || {
        for (ix, c) in chars.by_ref() {
            let mut token = None;
            let kind = classifier.kind(c);
            if let Some((prev_char, prev_kind)) = prev
                && (kind != prev_kind || (kind == CharKind::Punctuation && c != prev_char))
            {
                token = text.get(start_ix..ix);
                start_ix = ix;
            }
            prev = Some((c, kind));
            if token.is_some() {
                return token;
            }
        }
        if start_ix < text.len() {
            let token = text.get(start_ix..);
            start_ix = text.len();
            return token;
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::prelude::*;

    #[test]
    fn test_tokenize() {
        let text = "";
        assert_eq!(tokenize(text, None).collect::<Vec<_>>(), Vec::<&str>::new());

        let text = " ";
        assert_eq!(tokenize(text, None).collect::<Vec<_>>(), vec![" "]);

        let text = "one";
        assert_eq!(tokenize(text, None).collect::<Vec<_>>(), vec!["one"]);

        let text = "one\n";
        assert_eq!(tokenize(text, None).collect::<Vec<_>>(), vec!["one", "\n"]);

        let text = "one.two(three)";
        assert_eq!(
            tokenize(text, None).collect::<Vec<_>>(),
            vec!["one", ".", "two", "(", "three", ")"]
        );

        let text = "one two three()";
        assert_eq!(
            tokenize(text, None).collect::<Vec<_>>(),
            vec!["one", " ", "two", " ", "three", "(", ")"]
        );

        let text = "   one\n two three";
        assert_eq!(
            tokenize(text, None).collect::<Vec<_>>(),
            vec!["   ", "one", "\n ", "two", " ", "three"]
        );

        let text = "Привет 🎉 мир";
        assert_eq!(
            tokenize(text, None).collect::<Vec<_>>(),
            vec!["Привет", " ", "🎉", " ", "мир"]
        );
    }

    fn apply(old_text: &str, edits: &[(Range<usize>, Arc<str>)]) -> String {
        let mut text = String::new();
        let mut end = 0;
        for (range, replacement) in edits {
            assert!(range.start >= end, "the edits are in order: {edits:?}");
            text.push_str(&old_text[end..range.start]);
            text.push_str(replacement);
            end = range.end;
        }
        text.push_str(&old_text[end..]);
        text
    }

    #[gpui::test(iterations = 300)]
    fn test_text_diff_keeping_rows_makes_the_new_text(mut rng: StdRng) {
        let mut random_text = |rows: usize| {
            let mut text = String::new();
            for _ in 0..rng.random_range(0..=rows) {
                let indent = " ".repeat(rng.random_range(0..4));
                let word = ["", "}", "é = 1", "call();", "a b"][rng.random_range(0..5)];
                let trailing = ["", " ", "\u{a0}"][rng.random_range(0..3)];
                text.push_str(&format!("{indent}{word}{trailing}\n"));
            }
            if rng.random_bool(0.3) {
                text.pop();
            }
            text
        };
        let old_text = random_text(40);
        let new_text = random_text(40);
        let edits = text_diff_keeping_rows(&old_text, &new_text);
        assert_eq!(apply(&old_text, &edits), new_text);
    }

    #[test]
    fn test_text_diff_keeping_rows_limits_the_edits_of_large_hunks() {
        let old_text = (0..5000)
            .map(|row| format!("row {row}\n"))
            .collect::<String>();
        let new_text = (0..5000)
            .map(|row| format!("  row {row}\n"))
            .collect::<String>();
        let edits = text_diff_keeping_rows(&old_text, &new_text);
        assert_eq!(edits.len(), MAX_ROW_EDITS);
        assert_eq!(apply(&old_text, &edits), new_text);
    }

    #[test]
    fn test_text_diff_cyrillic_and_emoji() {
        let old_text = "Привет 🎉\nмир\n";
        let new_text = "  Привет 🎊\nмир\n";
        let edits = text_diff_keeping_rows(old_text, new_text);
        assert_eq!(apply(old_text, &edits), new_text);
        assert_eq!(char_diff("🎉", "🎉🎊"), vec![(4..4, "🎊")]);
        assert_eq!(unified_diff(old_text, new_text).contains("Привет"), true);
    }

    #[test]
    fn test_text_diff() {
        let old_text = "one two three";
        let new_text = "one TWO three";
        assert_eq!(text_diff(old_text, new_text), [(4..7, "TWO".into()),]);

        let old_text = "one\ntwo\nthree\n";
        let new_text = "one\ntwo\nAND\nTHEN\nthree\n";
        assert_eq!(
            text_diff(old_text, new_text),
            [(8..8, "AND\nTHEN\n".into()),]
        );

        let old_text = "one two\nthree four five\nsix seven eight nine\nten\n";
        let new_text = "one two\nthree FOUR five\nsix SEVEN eight nine\nten\nELEVEN\n";
        assert_eq!(
            text_diff(old_text, new_text),
            [
                (14..18, "FOUR".into()),
                (28..33, "SEVEN".into()),
                (49..49, "ELEVEN\n".into())
            ]
        );
    }

    #[test]
    fn test_line_diff_postprocesses_sliders() {
        assert_eq!(
            line_diff("dup\n\n\n\n", "dup\n\n\n\n\n"),
            vec![(3..3, 3..4)]
        );
        assert_eq!(line_diff("\n\n\n\n\n", "\n\n\n\n"), vec![(3..4, 3..3)]);
        assert_eq!(line_diff("a\nb\nc\n", "a\nB\nc\n"), vec![(1..2, 1..2)]);
    }

    #[test]
    fn test_apply_diff_patch() {
        let old_text = "one two\nthree four five\nsix seven eight nine\nten\n";
        let new_text = "one two\nthree FOUR five\nsix SEVEN eight nine\nten\nELEVEN\n";
        let patch = unified_diff(old_text, new_text);
        assert_eq!(apply_diff_patch(old_text, &patch).unwrap(), new_text);
    }

    #[test]
    fn test_apply_reversed_diff_patch() {
        let old_text = "one two\nthree four five\nsix seven eight nine\nten\n";
        let new_text = "one two\nthree FOUR five\nsix SEVEN eight nine\nten\nELEVEN\n";
        let patch = unified_diff(old_text, new_text);
        assert_eq!(
            apply_reversed_diff_patch(new_text, &patch).unwrap(),
            old_text
        );
    }

    #[test]
    fn test_char_diff() {
        assert_eq!(char_diff("", ""), vec![]);
        assert_eq!(char_diff("", "abc"), vec![(0..0, "abc")]);
        assert_eq!(char_diff("abc", ""), vec![(0..3, "")]);
        assert_eq!(char_diff("ac", "abc"), vec![(1..1, "b")]); // "b" inserted
        assert_eq!(char_diff("abc", "ac"), vec![(1..2, "")]); // "b" deleted
        assert_eq!(char_diff("abc", "adc"), vec![(1..2, "d")]); // "b" replaced with "d"
        assert_eq!(char_diff("日", "日本語"), vec![(3..3, "本語")]); // "本語" inserted
        assert_eq!(char_diff("日本語", "日"), vec![(3..9, "")]); // "本語" deleted
        assert_eq!(char_diff("🎉", "🎉🎊🎈"), vec![(4..4, "🎊🎈")]); // "🎊🎈" inserted
        assert_eq!(
            char_diff("test日本", "test日本語です"),
            vec![(10..10, "語です")]
        );
    }

    #[test]
    fn test_unified_diff_with_offsets() {
        let old_text = "foo\nbar\nbaz\n";
        let new_text = "foo\nBAR\nbaz\n";

        let expected_diff_body = " foo\n-bar\n+BAR\n baz\n";

        let diff_no_offset = unified_diff(old_text, new_text);
        assert_eq!(
            diff_no_offset,
            format!("@@ -1,3 +1,3 @@\n{}", expected_diff_body)
        );

        let diff_with_offset = unified_diff_with_offsets(old_text, new_text, 9, 11);
        assert_eq!(
            diff_with_offset,
            format!("@@ -10,3 +12,3 @@\n{}", expected_diff_body)
        );

        let diff_with_offset = unified_diff_with_offsets(old_text, new_text, 99, 104);
        assert_eq!(
            diff_with_offset,
            format!("@@ -100,3 +105,3 @@\n{}", expected_diff_body)
        );
    }

    #[test]
    fn test_unified_diff_with_context() {
        // Test that full context includes all lines from the start
        let old_text = "line1\nline2\nline3\nline4\nline5\nCHANGE_ME\nline7\nline8\n";
        let new_text = "line1\nline2\nline3\nline4\nline5\nCHANGED\nline7\nline8\n";

        // With default 3 lines of context, the diff starts at line 3
        let diff_default = unified_diff_with_offsets(old_text, new_text, 0, 0);
        assert_eq!(
            diff_default,
            "@@ -3,6 +3,6 @@\n line3\n line4\n line5\n-CHANGE_ME\n+CHANGED\n line7\n line8\n"
        );

        // With full context (8 lines), the diff starts at line 1
        let diff_full_context = unified_diff_with_context(old_text, new_text, 0, 0, 8);
        assert_eq!(
            diff_full_context,
            "@@ -1,8 +1,8 @@\n line1\n line2\n line3\n line4\n line5\n-CHANGE_ME\n+CHANGED\n line7\n line8\n"
        );

        // With 0 context, only the changed line is shown
        let diff_no_context = unified_diff_with_context(old_text, new_text, 0, 0, 0);
        assert_eq!(diff_no_context, "@@ -6,1 +6,1 @@\n-CHANGE_ME\n+CHANGED\n");
    }
}
