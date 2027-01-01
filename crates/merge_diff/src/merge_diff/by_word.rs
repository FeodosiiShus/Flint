#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1033 lines")
)]
use std::collections::HashMap;
use std::ops::Range;

use crate::by_char::compare_punctuation;
use crate::chunk_optimizer::optimize_word_chunks;
use crate::diff::{ChangeBuilder, FairDiff, diff};
use crate::merge_builder::build_merge;
use crate::range::{DiffRange, MergeRange};
use crate::text::{ComparisonPolicy, TwoTexts, is_alpha, is_continuous_script, is_equal_texts};
use crate::word_correctors::{match_adjustment_whitespaces, match_adjustment_whitespaces3};
use crate::{CancellationChecker, ComparisonError};

pub(crate) use crate::word_correctors::trim_spaces_corrector;

#[derive(Clone, Copy, Debug)]
pub(crate) struct InlineChunk {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) is_newline: bool,
}

pub(crate) struct WordComparison<'a> {
    pub(crate) policy: ComparisonPolicy,
    pub(crate) cancel: &'a dyn CancellationChecker,
}

pub(crate) fn get_inline_chunks(text: &str) -> Vec<InlineChunk> {
    let mut chunks = Vec::new();
    let mut word_start: Option<usize> = None;
    for (offset, character) in text.char_indices() {
        let code_point = character as u32;
        let char_count = character.len_utf8();
        let alpha = is_alpha(code_point);
        let is_word_part = alpha && !is_continuous_script(code_point);
        if is_word_part {
            if word_start.is_none() {
                word_start = Some(offset);
            }
        } else {
            if let Some(start) = word_start.take() {
                chunks.push(InlineChunk {
                    start,
                    end: offset,
                    is_newline: false,
                });
            }
            if alpha {
                chunks.push(InlineChunk {
                    start: offset,
                    end: offset + char_count,
                    is_newline: false,
                });
            } else if code_point == 10 {
                chunks.push(InlineChunk {
                    start: offset,
                    end: offset + 1,
                    is_newline: true,
                });
            }
        }
    }
    if let Some(start) = word_start {
        chunks.push(InlineChunk {
            start,
            end: text.len(),
            is_newline: false,
        });
    }
    chunks
}

pub(crate) fn inline_chunks_with_ids<'a>(
    text: &'a str,
    interner: &mut HashMap<&'a str, u32>,
) -> (Vec<InlineChunk>, Vec<u32>) {
    let chunks = get_inline_chunks(text);
    let ids = chunks
        .iter()
        .map(|chunk| {
            let next = interner.len() as u32;
            let word = text.get(chunk.start..chunk.end).unwrap_or("");
            *interner.entry(word).or_insert(next)
        })
        .collect();
    (chunks, ids)
}

struct DelimiterMatcher<'a> {
    text1: &'a [u8],
    text2: &'a [u8],
    words1: &'a [InlineChunk],
    words2: &'a [InlineChunk],
    start_shift1: usize,
    start_shift2: usize,
    builder: ChangeBuilder<'a>,
    last: Option<(usize, usize, usize, usize)>,
    cancel: &'a dyn CancellationChecker,
}

struct ComplexRanges {
    main: Range<usize>,
    first: Range<usize>,
    second: Range<usize>,
}

impl DelimiterMatcher<'_> {
    fn start_offset1(&self, index: usize) -> Option<usize> {
        self.words1
            .get(index)
            .map(|word| word.start.saturating_sub(self.start_shift1))
    }

    fn start_offset2(&self, index: usize) -> Option<usize> {
        self.words2
            .get(index)
            .map(|word| word.start.saturating_sub(self.start_shift2))
    }

    fn end_offset1(&self, index: usize) -> Option<usize> {
        self.words1
            .get(index)
            .map(|word| word.end.saturating_sub(self.start_shift1))
    }

    fn end_offset2(&self, index: usize) -> Option<usize> {
        self.words2
            .get(index)
            .map(|word| word.end.saturating_sub(self.start_shift2))
    }

    fn match_range(&mut self, range: DiffRange) -> Result<(), ComparisonError> {
        if range.start1 == range.end1 && range.start2 == range.end2 {
            return Ok(());
        }
        let text1 = self.text1.get(range.start1..range.end1).unwrap_or(&[]);
        let text2 = self.text2.get(range.start2..range.end2).unwrap_or(&[]);
        let changes = compare_punctuation(text1, text2, self.cancel)?;
        for unchanged in changes.unchanged() {
            self.builder.mark_equal_ranges(DiffRange::new(
                range.start1 + unchanged.start1,
                range.start1 + unchanged.end1,
                range.start2 + unchanged.start2,
                range.start2 + unchanged.end2,
            ));
        }
        Ok(())
    }

    fn match_complex_range_left(&mut self, ranges: ComplexRanges) -> Result<(), ComparisonError> {
        let sequence1 = self.text1.get(ranges.main.clone()).unwrap_or(&[]);
        let sequence21 = self.text2.get(ranges.first.clone()).unwrap_or(&[]);
        let sequence22 = self.text2.get(ranges.second.clone()).unwrap_or(&[]);
        let (first, second) =
            compare_punctuation_two_side(sequence1, sequence21, sequence22, self.cancel)?;
        for unchanged in first.unchanged() {
            self.builder.mark_equal_ranges(DiffRange::new(
                ranges.main.start + unchanged.start1,
                ranges.main.start + unchanged.end1,
                ranges.first.start + unchanged.start2,
                ranges.first.start + unchanged.end2,
            ));
        }
        for unchanged in second.unchanged() {
            self.builder.mark_equal_ranges(DiffRange::new(
                ranges.main.start + unchanged.start1,
                ranges.main.start + unchanged.end1,
                ranges.second.start + unchanged.start2,
                ranges.second.start + unchanged.end2,
            ));
        }
        Ok(())
    }

    fn match_complex_range_right(&mut self, ranges: ComplexRanges) -> Result<(), ComparisonError> {
        let sequence11 = self.text1.get(ranges.first.clone()).unwrap_or(&[]);
        let sequence12 = self.text1.get(ranges.second.clone()).unwrap_or(&[]);
        let sequence2 = self.text2.get(ranges.main.clone()).unwrap_or(&[]);
        let (first, second) =
            compare_punctuation_two_side(sequence2, sequence11, sequence12, self.cancel)?;
        for unchanged in first.unchanged() {
            self.builder.mark_equal_ranges(DiffRange::new(
                ranges.first.start + unchanged.start2,
                ranges.first.start + unchanged.end2,
                ranges.main.start + unchanged.start1,
                ranges.main.start + unchanged.end1,
            ));
        }
        for unchanged in second.unchanged() {
            self.builder.mark_equal_ranges(DiffRange::new(
                ranges.second.start + unchanged.start2,
                ranges.second.start + unchanged.end2,
                ranges.main.start + unchanged.start1,
                ranges.main.start + unchanged.end1,
            ));
        }
        Ok(())
    }

    fn match_complex_range(
        &mut self,
        previous: DiffRange,
        current: DiffRange,
    ) -> Result<(), ComparisonError> {
        if previous.start1 == current.start1 && previous.end1 == current.end1 {
            self.match_complex_range_left(ComplexRanges {
                main: previous.start1..previous.end1,
                first: previous.start2..previous.end2,
                second: current.start2..current.end2,
            })
        } else if previous.start2 == current.start2 && previous.end2 == current.end2 {
            self.match_complex_range_right(ComplexRanges {
                main: previous.start2..previous.end2,
                first: previous.start1..previous.end1,
                second: current.start1..current.end1,
            })
        } else {
            debug_assert!(
                previous.start1 == current.start1 && previous.end1 == current.end1
                    || previous.start2 == current.start2 && previous.end2 == current.end2
            );
            Ok(())
        }
    }

    fn match_forward_range(&mut self, range: DiffRange) {
        debug_assert!(self.last.is_none());
        self.last = Some((range.start1, range.start2, range.end1, range.end2));
    }

    fn match_backward_range(&mut self, range: DiffRange) -> Result<(), ComparisonError> {
        debug_assert!(self.last.is_some());
        let Some(last) = self.last else {
            return Ok(());
        };
        let last_range = DiffRange::new(last.0, last.2, last.1, last.3);
        self.match_backward_ranges(last_range, range)
    }

    fn match_backward_ranges(
        &mut self,
        last_range: DiffRange,
        range: DiffRange,
    ) -> Result<(), ComparisonError> {
        let same_start = last_range.start1 == range.start1 && last_range.start2 == range.start2;
        let opens_after = last_range.start1 < range.start1 && last_range.start2 < range.start2;
        if same_start {
            debug_assert!(last_range.end1 == range.end1 && last_range.end2 == range.end2);
            self.match_range(range)
        } else if opens_after {
            debug_assert!(last_range.end1 <= range.start1 && last_range.end2 <= range.start2);
            self.match_range(last_range)?;
            self.match_range(range)
        } else {
            self.match_complex_range(last_range, range)
        }
    }

    fn match_backward(&mut self, index1: usize, index2: usize) -> Result<(), ComparisonError> {
        let start1 = if index1 == 0 {
            Some(0)
        } else {
            self.end_offset1(index1 - 1)
        };
        let start2 = if index2 == 0 {
            Some(0)
        } else {
            self.end_offset2(index2 - 1)
        };
        let end1 = if index1 == self.words1.len() {
            Some(self.text1.len())
        } else {
            self.start_offset1(index1)
        };
        let end2 = if index2 == self.words2.len() {
            Some(self.text2.len())
        } else {
            self.start_offset2(index2)
        };
        let (Some(start1), Some(start2), Some(end1), Some(end2)) = (start1, start2, end1, end2)
        else {
            debug_assert!(false, "word indexes from a diff lie inside the word lists");
            return Ok(());
        };
        self.match_backward_range(DiffRange::new(start1, end1, start2, end2))?;
        self.last = None;
        Ok(())
    }

    fn forward_start(&self, index: i64, left: bool) -> Option<usize> {
        if index == -1 {
            return Some(0);
        }
        let position = usize::try_from(index).ok()?;
        if left {
            self.end_offset1(position)
        } else {
            self.end_offset2(position)
        }
    }

    fn forward_end(&self, index: i64, left: bool) -> Option<usize> {
        let next = usize::try_from(index + 1).ok()?;
        if left {
            (next == self.words1.len())
                .then_some(self.text1.len())
                .or_else(|| self.start_offset1(next))
        } else {
            (next == self.words2.len())
                .then_some(self.text2.len())
                .or_else(|| self.start_offset2(next))
        }
    }

    fn match_forward(&mut self, index1: i64, index2: i64) {
        let start1 = self.forward_start(index1, true);
        let start2 = self.forward_start(index2, false);
        let end1 = self.forward_end(index1, true);
        let end2 = self.forward_end(index2, false);
        let (Some(start1), Some(start2), Some(end1), Some(end2)) = (start1, start2, end1, end2)
        else {
            debug_assert!(false, "word indexes from a diff lie inside the word lists");
            return;
        };
        self.match_forward_range(DiffRange::new(start1, end1, start2, end2));
    }
}

pub(crate) struct DelimiterInput<'a> {
    text1: &'a [u8],
    text2: &'a [u8],
    words1: &'a [InlineChunk],
    words2: &'a [InlineChunk],
    changes: &'a FairDiff,
    start_shift1: usize,
    start_shift2: usize,
    cancel: &'a dyn CancellationChecker,
}

pub(crate) fn match_adjustment_delimiters(
    input: DelimiterInput<'_>,
) -> Result<FairDiff, ComparisonError> {
    let mut matcher = DelimiterMatcher {
        text1: input.text1,
        text2: input.text2,
        words1: input.words1,
        words2: input.words2,
        start_shift1: input.start_shift1,
        start_shift2: input.start_shift2,
        builder: ChangeBuilder::new(input.text1.len(), input.text2.len()),
        last: None,
        cancel: input.cancel,
    };
    matcher.match_forward(-1, -1);
    for unchanged in input.changes.unchanged() {
        for offset in 0..unchanged.end1 - unchanged.start1 {
            let index1 = unchanged.start1 + offset;
            let index2 = unchanged.start2 + offset;
            let Some(chunk1) = matcher.words1.get(index1).copied() else {
                break;
            };
            let Some(chunk2) = matcher.words2.get(index2).copied() else {
                break;
            };
            let start1 = chunk1.start.saturating_sub(matcher.start_shift1);
            let start2 = chunk2.start.saturating_sub(matcher.start_shift2);
            let end1 = chunk1.end.saturating_sub(matcher.start_shift1);
            let end2 = chunk2.end.saturating_sub(matcher.start_shift2);
            matcher.match_backward(index1, index2)?;
            matcher
                .builder
                .mark_equal_ranges(DiffRange::new(start1, end1, start2, end2));
            matcher.match_forward(index1 as i64, index2 as i64);
        }
    }
    matcher.match_backward(input.words1.len(), input.words2.len())?;
    Ok(matcher.builder.finish())
}

fn compare_punctuation_two_side(
    text1: &[u8],
    text21: &[u8],
    text22: &[u8],
    cancel: &dyn CancellationChecker,
) -> Result<(FairDiff, FairDiff), ComparisonError> {
    let mut text2 = Vec::with_capacity(text21.len() + text22.len());
    text2.extend_from_slice(text21);
    text2.extend_from_slice(text22);
    let changes = compare_punctuation(text1, &text2, cancel)?;
    let (ranges1, ranges2) = split_iterable_two_side(&changes, text21.len());
    Ok((
        FairDiff::from_unchanged(&ranges1, text1.len(), text21.len()),
        FairDiff::from_unchanged(&ranges2, text1.len(), text22.len()),
    ))
}

fn split_iterable_two_side(changes: &FairDiff, offset: usize) -> (Vec<DiffRange>, Vec<DiffRange>) {
    let mut ranges1 = Vec::new();
    let mut ranges2 = Vec::new();
    for range in changes.unchanged() {
        if range.end2 <= offset {
            ranges1.push(range);
        } else if range.start2 >= offset {
            ranges2.push(DiffRange::new(
                range.start1,
                range.end1,
                range.start2 - offset,
                range.end2 - offset,
            ));
        } else {
            let length2 = offset - range.start2;
            ranges1.push(DiffRange::new(
                range.start1,
                range.start1 + length2,
                range.start2,
                offset,
            ));
            ranges2.push(DiffRange::new(
                range.start1 + length2,
                range.end1,
                0,
                range.end2 - offset,
            ));
        }
    }
    (ranges1, ranges2)
}

struct WordSequence<'a> {
    text: &'a str,
    chunks: Vec<InlineChunk>,
    ids: Vec<u32>,
}

fn word_sequence<'a>(text: &'a str, interner: &mut HashMap<&'a str, u32>) -> WordSequence<'a> {
    let (chunks, ids) = inline_chunks_with_ids(text, interner);
    WordSequence { text, chunks, ids }
}

fn diff_optimized_words(
    first: &WordSequence,
    second: &WordSequence,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let word_changes = diff(&first.ids, &second.ids, cancel)?;
    Ok(optimize_word_chunks(
        crate::chunk_optimizer::WordChunkOptimizeInput {
            text1: first.text.as_bytes(),
            text2: second.text.as_bytes(),
            words1: &first.chunks,
            words2: &second.chunks,
            ids1: &first.ids,
            ids2: &second.ids,
            iterable: &word_changes,
        },
    ))
}

pub(crate) fn compare_words(
    text1: &str,
    text2: &str,
    options: WordComparison<'_>,
) -> Result<Vec<DiffRange>, ComparisonError> {
    let mut interner = HashMap::new();
    let sequence1 = word_sequence(text1, &mut interner);
    let sequence2 = word_sequence(text2, &mut interner);
    let word_changes = diff_optimized_words(&sequence1, &sequence2, options.cancel)?;
    let delimiters = match_adjustment_delimiters(DelimiterInput {
        text1: text1.as_bytes(),
        text2: text2.as_bytes(),
        words1: &sequence1.chunks,
        words2: &sequence2.chunks,
        changes: &word_changes,
        start_shift1: 0,
        start_shift2: 0,
        cancel: options.cancel,
    })?;
    let texts = TwoTexts {
        first: text1.as_bytes(),
        second: text2.as_bytes(),
    };
    let iterable = match_adjustment_whitespaces(texts, &delimiters, options.policy);
    Ok(iterable.changes)
}

fn delimiters_of_base_against(
    base: &WordSequence,
    other: &WordSequence,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let word_changes = diff_optimized_words(base, other, cancel)?;
    match_adjustment_delimiters(DelimiterInput {
        text1: base.text.as_bytes(),
        text2: other.text.as_bytes(),
        words1: &base.chunks,
        words2: &other.chunks,
        changes: &word_changes,
        start_shift1: 0,
        start_shift2: 0,
        cancel,
    })
}

pub(crate) fn compare_words_three_way(
    texts: [&str; 3],
    options: WordComparison<'_>,
) -> Result<Vec<MergeRange>, ComparisonError> {
    let [text1, text2, text3] = texts;
    let mut interner = HashMap::new();
    let sequence1 = word_sequence(text1, &mut interner);
    let sequence2 = word_sequence(text2, &mut interner);
    let sequence3 = word_sequence(text3, &mut interner);
    let iterable1 = delimiters_of_base_against(&sequence2, &sequence1, options.cancel)?;
    let iterable2 = delimiters_of_base_against(&sequence2, &sequence3, options.cancel)?;
    let word_conflicts = build_merge(&iterable1, &iterable2, None);
    Ok(match_adjustment_whitespaces3(
        [text1.as_bytes(), text2.as_bytes(), text3.as_bytes()],
        &word_conflicts,
        options.policy,
    ))
}

struct WordBlock {
    words: DiffRange,
    offsets: DiffRange,
}

struct PendingChunk {
    block: WordBlock,
    has_equal_words: bool,
    has_words_inside: bool,
    is_equal_ignore_whitespaces: bool,
}

pub(crate) struct LineBlock {
    pub(crate) fragments: Vec<DiffRange>,
    pub(crate) offsets: DiffRange,
    pub(crate) newlines1: usize,
    pub(crate) newlines2: usize,
}

struct WordBlockSplitter<'a> {
    text1: &'a [u8],
    text2: &'a [u8],
    words1: &'a [InlineChunk],
    words2: &'a [InlineChunk],
    result: Vec<WordBlock>,
    last1: i64,
    last2: i64,
    pending: Option<PendingChunk>,
}

struct ChunkSpan {
    start1: i64,
    start2: i64,
    end1: i64,
    end2: i64,
}

fn get_offset(words: &[InlineChunk], text_length: usize, index: i64) -> usize {
    if index == -1 {
        return 0;
    }
    match usize::try_from(index)
        .ok()
        .and_then(|position| words.get(position))
    {
        Some(chunk) => {
            debug_assert!(chunk.is_newline);
            chunk.end
        }
        None => text_length,
    }
}

fn should_merge_chunks(chunk1: &PendingChunk, chunk2: &PendingChunk) -> bool {
    if !chunk1.has_equal_words && !chunk2.has_equal_words {
        return true;
    }
    if chunk1.is_equal_ignore_whitespaces && chunk2.is_equal_ignore_whitespaces {
        return true;
    }
    !chunk1.has_words_inside || !chunk2.has_words_inside
}

fn merge_chunks(chunk1: PendingChunk, chunk2: PendingChunk) -> PendingChunk {
    let block1 = &chunk1.block;
    let block2 = &chunk2.block;
    let block = WordBlock {
        words: DiffRange::new(
            block1.words.start1,
            block2.words.end1,
            block1.words.start2,
            block2.words.end2,
        ),
        offsets: DiffRange::new(
            block1.offsets.start1,
            block2.offsets.end1,
            block1.offsets.start2,
            block2.offsets.end2,
        ),
    };
    PendingChunk {
        block,
        has_equal_words: chunk1.has_equal_words || chunk2.has_equal_words,
        has_words_inside: chunk1.has_words_inside || chunk2.has_words_inside,
        is_equal_ignore_whitespaces: chunk1.is_equal_ignore_whitespaces
            && chunk2.is_equal_ignore_whitespaces,
    }
}

impl WordBlockSplitter<'_> {
    fn has_words_inside(&self, block: &WordBlock) -> bool {
        (block.words.start1..block.words.end1)
            .any(|index| self.words1.get(index).is_some_and(|word| !word.is_newline))
            || (block.words.start2..block.words.end2)
                .any(|index| self.words2.get(index).is_some_and(|word| !word.is_newline))
    }

    fn is_equal_ignore_whitespaces(&self, block: &WordBlock) -> bool {
        let first = self
            .text1
            .get(block.offsets.start1..block.offsets.end1)
            .unwrap_or(&[]);
        let second = self
            .text2
            .get(block.offsets.start2..block.offsets.end2)
            .unwrap_or(&[]);
        is_equal_texts(first, second, ComparisonPolicy::IgnoreWhitespaces)
    }

    fn create_chunk(&self, span: ChunkSpan, has_equal_words: bool) -> PendingChunk {
        let start_offset1 = get_offset(self.words1, self.text1.len(), span.start1);
        let start_offset2 = get_offset(self.words2, self.text2.len(), span.start2);
        let end_offset1 = get_offset(self.words1, self.text1.len(), span.end1);
        let end_offset2 = get_offset(self.words2, self.text2.len(), span.end2);
        let words_start1 = (span.start1 + 1).max(0) as usize;
        let words_start2 = (span.start2 + 1).max(0) as usize;
        let words_end1 = (span.end1 + 1).min(self.words1.len() as i64) as usize;
        let words_end2 = (span.end2 + 1).min(self.words2.len() as i64) as usize;
        let block = WordBlock {
            words: DiffRange::new(words_start1, words_end1, words_start2, words_end2),
            offsets: DiffRange::new(start_offset1, end_offset1, start_offset2, end_offset2),
        };
        let has_words_inside = self.has_words_inside(&block);
        let is_equal_ignore_whitespaces = self.is_equal_ignore_whitespaces(&block);
        PendingChunk {
            block,
            has_equal_words,
            has_words_inside,
            is_equal_ignore_whitespaces,
        }
    }

    fn add_line_chunk(&mut self, end1: i64, end2: i64, has_equal_words: bool) {
        if self.last1 > end1 || self.last2 > end2 {
            return;
        }
        let chunk = self.create_chunk(
            ChunkSpan {
                start1: self.last1,
                start2: self.last2,
                end1,
                end2,
            },
            has_equal_words,
        );
        let offsets = chunk.block.offsets;
        if offsets.is_empty() {
            return;
        }
        self.pending = match self.pending.take() {
            Some(pending) => {
                if should_merge_chunks(&pending, &chunk) {
                    Some(merge_chunks(pending, chunk))
                } else {
                    self.result.push(pending.block);
                    Some(chunk)
                }
            }
            None => Some(chunk),
        };
        self.last1 = end1;
        self.last2 = end2;
    }

    fn is_first_in_line(words: &[InlineChunk], index: usize) -> bool {
        index == 0 || words.get(index - 1).is_some_and(|word| word.is_newline)
    }
}

struct WordBlockInput<'a> {
    text1: &'a [u8],
    text2: &'a [u8],
    words1: &'a [InlineChunk],
    words2: &'a [InlineChunk],
    iterable: &'a FairDiff,
}

fn split_unchanged(
    splitter: &mut WordBlockSplitter<'_>,
    unchanged: &DiffRange,
    mut has_equal_words: bool,
) -> bool {
    for offset in 0..unchanged.end1 - unchanged.start1 {
        let index1 = unchanged.start1 + offset;
        let index2 = unchanged.start2 + offset;
        let Some(word1) = splitter.words1.get(index1).copied() else {
            continue;
        };
        let Some(word2) = splitter.words2.get(index2).copied() else {
            continue;
        };
        if word1.is_newline && word2.is_newline {
            splitter.add_line_chunk(index1 as i64, index2 as i64, has_equal_words);
            has_equal_words = false;
        } else {
            let first1 = WordBlockSplitter::is_first_in_line(splitter.words1, index1);
            let first2 = WordBlockSplitter::is_first_in_line(splitter.words2, index2);
            if first1 && first2 {
                splitter.add_line_chunk(index1 as i64 - 1, index2 as i64 - 1, has_equal_words);
            }
            has_equal_words = true;
        }
    }
    has_equal_words
}

fn split_into_word_blocks(input: WordBlockInput<'_>) -> Vec<WordBlock> {
    let mut splitter = WordBlockSplitter {
        text1: input.text1,
        text2: input.text2,
        words1: input.words1,
        words2: input.words2,
        result: Vec::new(),
        last1: -1,
        last2: -1,
        pending: None,
    };
    let mut has_equal_words = false;
    for unchanged in input.iterable.unchanged() {
        has_equal_words = split_unchanged(&mut splitter, &unchanged, has_equal_words);
    }
    splitter.add_line_chunk(
        input.words1.len() as i64,
        input.words2.len() as i64,
        has_equal_words,
    );
    if let Some(pending) = splitter.pending.take() {
        splitter.result.push(pending.block);
    }
    splitter.result
}

fn subiterable(changed: &[DiffRange], bounds: &DiffRange, first_index: usize) -> FairDiff {
    let mut result = Vec::new();
    let mut index = first_index;
    while let Some(range) = changed.get(index).copied() {
        index += 1;
        if range.end1 < bounds.start1 || range.end2 < bounds.start2 {
            continue;
        }
        if range.start1 > bounds.end1 || range.start2 > bounds.end2 {
            break;
        }
        let new_range = DiffRange::new(
            range.start1.max(bounds.start1) - bounds.start1,
            range.end1.min(bounds.end1) - bounds.start1,
            range.start2.max(bounds.start2) - bounds.start2,
            range.end2.min(bounds.end2) - bounds.start2,
        );
        if !new_range.is_empty() {
            result.push(new_range);
        }
    }
    FairDiff::new(
        result,
        bounds.end1 - bounds.start1,
        bounds.end2 - bounds.start2,
    )
}

fn collect_word_block_sub_iterables(
    word_changes: &FairDiff,
    word_blocks: &[WordBlock],
) -> Vec<FairDiff> {
    let changed = &word_changes.changes;
    let mut index = 0;
    let mut sub_iterables = Vec::new();
    for block in word_blocks {
        while let Some(range) = changed.get(index).copied() {
            if range.end1 < block.words.start1 || range.end2 < block.words.start2 {
                index += 1;
                continue;
            }
            break;
        }
        sub_iterables.push(subiterable(changed, &block.words, index));
    }
    sub_iterables
}

fn count_newlines(words: &[InlineChunk]) -> usize {
    words.iter().filter(|word| word.is_newline).count()
}

pub(crate) fn compare_and_split(
    text1: &str,
    text2: &str,
    options: WordComparison<'_>,
) -> Result<Vec<LineBlock>, ComparisonError> {
    let mut interner = HashMap::new();
    let sequence1 = word_sequence(text1, &mut interner);
    let sequence2 = word_sequence(text2, &mut interner);
    let word_changes = diff_optimized_words(&sequence1, &sequence2, options.cancel)?;
    let word_blocks = split_into_word_blocks(WordBlockInput {
        text1: text1.as_bytes(),
        text2: text2.as_bytes(),
        words1: &sequence1.chunks,
        words2: &sequence2.chunks,
        iterable: &word_changes,
    });
    let sub_iterables = collect_word_block_sub_iterables(&word_changes, &word_blocks);
    let mut line_blocks = Vec::with_capacity(word_blocks.len());
    for (block, sub_iterable) in word_blocks.iter().zip(&sub_iterables) {
        let offsets = block.offsets;
        let words = block.words;
        let sub_text1 = text1
            .as_bytes()
            .get(offsets.start1..offsets.end1)
            .unwrap_or(&[]);
        let sub_text2 = text2
            .as_bytes()
            .get(offsets.start2..offsets.end2)
            .unwrap_or(&[]);
        let sub_words1 = sequence1
            .chunks
            .get(words.start1..words.end1)
            .unwrap_or(&[]);
        let sub_words2 = sequence2
            .chunks
            .get(words.start2..words.end2)
            .unwrap_or(&[]);
        let delimiters = match_adjustment_delimiters(DelimiterInput {
            text1: sub_text1,
            text2: sub_text2,
            words1: sub_words1,
            words2: sub_words2,
            changes: sub_iterable,
            start_shift1: offsets.start1,
            start_shift2: offsets.start2,
            cancel: options.cancel,
        })?;
        let texts = TwoTexts {
            first: sub_text1,
            second: sub_text2,
        };
        let iterable = match_adjustment_whitespaces(texts, &delimiters, options.policy);
        line_blocks.push(LineBlock {
            fragments: iterable.changes,
            offsets,
            newlines1: count_newlines(sub_words1),
            newlines2: count_newlines(sub_words2),
        });
    }
    Ok(line_blocks)
}
