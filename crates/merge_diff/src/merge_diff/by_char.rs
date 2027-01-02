use crate::by_word::trim_spaces_corrector;
use crate::diff::{ChangeBuilder, FairDiff, diff};
use crate::range::DiffRange;
use crate::text::{
    ComparisonPolicy, TwoTexts, expand_whitespaces_forward, is_punctuation,
    is_white_space_code_point,
};
use crate::{CancellationChecker, ComparisonError};

fn byte_at(text: &[u8], position: usize) -> Option<u8> {
    text.get(position).copied()
}

fn punctuation_codes(text: &[u8], positions: &[usize]) -> Vec<u32> {
    positions
        .iter()
        .filter_map(|&position| byte_at(text, position).map(u32::from))
        .collect()
}

struct PunctuationMarks<'a, 'b> {
    builder: &'b mut ChangeBuilder<'a>,
    positions1: &'a [usize],
    positions2: &'a [usize],
    unchanged: DiffRange,
}

fn mark_punctuation_equal(input: PunctuationMarks<'_, '_>) {
    let first = input
        .positions1
        .get(input.unchanged.start1..input.unchanged.end1)
        .unwrap_or(&[]);
    let second = input
        .positions2
        .get(input.unchanged.start2..input.unchanged.end2)
        .unwrap_or(&[]);
    for (&left, &right) in first.iter().zip(second.iter()) {
        input.builder.mark_equal(left, right, 1);
    }
}

pub(crate) fn compare_punctuation(
    text1: &[u8],
    text2: &[u8],
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let punctuation1 = punctuation_positions(text1);
    let punctuation2 = punctuation_positions(text2);
    let codes1 = punctuation_codes(text1, &punctuation1);
    let codes2 = punctuation_codes(text2, &punctuation2);
    let changes = diff(&codes1, &codes2, cancel)?;
    let mut builder = ChangeBuilder::new(text1.len(), text2.len());
    for unchanged in changes.unchanged() {
        mark_punctuation_equal(PunctuationMarks {
            builder: &mut builder,
            positions1: &punctuation1,
            positions2: &punctuation2,
            unchanged,
        });
    }
    Ok(builder.finish())
}

fn punctuation_positions(text: &[u8]) -> Vec<usize> {
    text.iter()
        .enumerate()
        .filter(|(_, byte)| is_punctuation(**byte))
        .map(|(position, _)| position)
        .collect()
}

struct CodePointsOffsets {
    code_points: Vec<u32>,
    starts: Vec<usize>,
    ends: Vec<usize>,
}

fn all_code_points_with_boundaries(text: &str) -> (Vec<u32>, Vec<usize>) {
    let mut code_points = Vec::new();
    let mut boundaries = Vec::new();
    for (offset, character) in text.char_indices() {
        code_points.push(character as u32);
        boundaries.push(offset);
    }
    boundaries.push(text.len());
    (code_points, boundaries)
}

fn non_space_code_points(text: &str) -> CodePointsOffsets {
    let mut code_points = Vec::new();
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for (offset, character) in text.char_indices() {
        let code_point = character as u32;
        if !is_white_space_code_point(code_point) {
            code_points.push(code_point);
            starts.push(offset);
            ends.push(offset + character.len_utf8());
        }
    }
    CodePointsOffsets {
        code_points,
        starts,
        ends,
    }
}

fn boundary_at(boundaries: &[usize], index: usize) -> Option<usize> {
    boundaries.get(index).copied()
}

struct EqualRangeInput<'a> {
    boundaries1: &'a [usize],
    boundaries2: &'a [usize],
    unchanged: DiffRange,
}

fn mark_equal_range(builder: &mut ChangeBuilder, input: EqualRangeInput<'_>) -> bool {
    let (Some(start1), Some(start2), Some(end1), Some(end2)) = (
        boundary_at(input.boundaries1, input.unchanged.start1),
        boundary_at(input.boundaries2, input.unchanged.start2),
        boundary_at(input.boundaries1, input.unchanged.end1),
        boundary_at(input.boundaries2, input.unchanged.end2),
    ) else {
        return false;
    };
    builder.mark_equal_ranges(DiffRange::new(start1, end1, start2, end2));
    true
}

fn compare_all_code_points(
    text1: &str,
    text2: &str,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let (code_points1, boundaries1) = all_code_points_with_boundaries(text1);
    let (code_points2, boundaries2) = all_code_points_with_boundaries(text2);
    let iterable = diff(&code_points1, &code_points2, cancel)?;
    let mut builder = ChangeBuilder::new(text1.len(), text2.len());
    for unchanged in iterable.unchanged() {
        mark_equal_range(
            &mut builder,
            EqualRangeInput {
                boundaries1: &boundaries1,
                boundaries2: &boundaries2,
                unchanged,
            },
        );
    }
    Ok(builder.finish())
}

fn text_slice(text: &str, range: std::ops::Range<usize>) -> Option<&str> {
    text.get(range)
}

struct MatchGapInput<'a, 'b> {
    builder: &'b mut ChangeBuilder<'a>,
    text1: &'a str,
    text2: &'a str,
    range: DiffRange,
    cancel: &'a dyn CancellationChecker,
}

fn match_gap(input: MatchGapInput<'_, '_>) -> Result<(), ComparisonError> {
    let slice1 = text_slice(input.text1, input.range.start1..input.range.end1).unwrap_or("");
    let slice2 = text_slice(input.text2, input.range.start2..input.range.end2).unwrap_or("");
    let inner_changes = compare_all_code_points(slice1, slice2, input.cancel)?;
    for unchanged in inner_changes.unchanged() {
        input.builder.mark_equal_ranges(DiffRange::new(
            input.range.start1 + unchanged.start1,
            input.range.start1 + unchanged.end1,
            input.range.start2 + unchanged.start2,
            input.range.start2 + unchanged.end2,
        ));
    }
    Ok(())
}

struct SpanInput<'a> {
    code_points1: &'a CodePointsOffsets,
    code_points2: &'a CodePointsOffsets,
    unchanged: DiffRange,
}

struct SpanSet<'a> {
    starts1: &'a [usize],
    ends1: &'a [usize],
    starts2: &'a [usize],
    ends2: &'a [usize],
}

fn span_slice(values: &[usize], start: usize, end: usize) -> &[usize] {
    values.get(start..end).unwrap_or(&[])
}

fn span_set(input: SpanInput<'_>) -> SpanSet<'_> {
    SpanSet {
        starts1: span_slice(
            &input.code_points1.starts,
            input.unchanged.start1,
            input.unchanged.end1,
        ),
        ends1: span_slice(
            &input.code_points1.ends,
            input.unchanged.start1,
            input.unchanged.end1,
        ),
        starts2: span_slice(
            &input.code_points2.starts,
            input.unchanged.start2,
            input.unchanged.end2,
        ),
        ends2: span_slice(
            &input.code_points2.ends,
            input.unchanged.start2,
            input.unchanged.end2,
        ),
    }
}

#[derive(Clone, Copy)]
struct ByteRange {
    start: usize,
    end: usize,
}

#[derive(Clone, Copy)]
struct SpanValue {
    last: ByteRange,
    span: (usize, usize, usize, usize),
}

struct CorrectorInput<'a> {
    code_points1: &'a CodePointsOffsets,
    code_points2: &'a CodePointsOffsets,
    text1: &'a str,
    text2: &'a str,
    changes: &'a FairDiff,
    cancel: &'a dyn CancellationChecker,
}

struct EqualSpanInput<'a, 'b> {
    builder: &'b mut ChangeBuilder<'a>,
    text1: &'a str,
    text2: &'a str,
    cancel: &'a dyn CancellationChecker,
    value: SpanValue,
}

fn equal_span(input: EqualSpanInput<'_, '_>) -> Result<ByteRange, ComparisonError> {
    let (start1, end1, start2, end2) = input.value.span;
    let last = input.value.last;
    match_gap(MatchGapInput {
        builder: input.builder,
        text1: input.text1,
        text2: input.text2,
        range: DiffRange::new(last.start, start1, last.end, start2),
        cancel: input.cancel,
    })?;
    Ok(ByteRange {
        start: end1,
        end: end2,
    })
}

fn default_char_change_corrector(input: CorrectorInput<'_>) -> Result<FairDiff, ComparisonError> {
    let mut builder = ChangeBuilder::new(input.text1.len(), input.text2.len());
    let mut last = ByteRange { start: 0, end: 0 };
    for unchanged in input.changes.unchanged() {
        let spans = span_set(SpanInput {
            code_points1: input.code_points1,
            code_points2: input.code_points2,
            unchanged,
        });
        for ((&start1, &end1), (&start2, &end2)) in spans
            .starts1
            .iter()
            .zip(spans.ends1.iter())
            .zip(spans.starts2.iter().zip(spans.ends2.iter()))
        {
            let next = equal_span(EqualSpanInput {
                builder: &mut builder,
                text1: input.text1,
                text2: input.text2,
                cancel: input.cancel,
                value: SpanValue {
                    last,
                    span: (start1, end1, start2, end2),
                },
            })?;
            builder.mark_equal_ranges(DiffRange::new(start1, end1, start2, end2));
            last = next;
        }
    }
    match_gap(MatchGapInput {
        builder: &mut builder,
        text1: input.text1,
        text2: input.text2,
        range: DiffRange::new(last.start, input.text1.len(), last.end, input.text2.len()),
        cancel: input.cancel,
    })?;
    Ok(builder.finish())
}

fn compare_two_step(
    text1: &str,
    text2: &str,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let code_points1 = non_space_code_points(text1);
    let code_points2 = non_space_code_points(text2);
    let non_space_changes = diff(&code_points1.code_points, &code_points2.code_points, cancel)?;
    default_char_change_corrector(CorrectorInput {
        code_points1: &code_points1,
        code_points2: &code_points2,
        text1,
        text2,
        changes: &non_space_changes,
        cancel,
    })
}

struct ExpandForwardInput<'a> {
    code_points1: &'a CodePointsOffsets,
    code_points2: &'a CodePointsOffsets,
    text1: &'a str,
    text2: &'a str,
    change: &'a DiffRange,
    left: bool,
}

fn previous_end(ends: &[usize], start: usize) -> usize {
    start
        .checked_sub(1)
        .and_then(|index| ends.get(index).copied())
        .unwrap_or(0)
}

fn expand_forward_whitespaces(input: ExpandForwardInput<'_>) -> usize {
    let ExpandForwardInput {
        code_points1,
        code_points2,
        text1,
        text2,
        change,
        left,
    } = input;
    let offset1 = previous_end(&code_points1.ends, change.start1);
    let offset2 = previous_end(&code_points2.ends, change.start2);
    let start = if left { offset1 } else { offset2 };
    let texts = TwoTexts {
        first: text1.as_bytes(),
        second: text2.as_bytes(),
    };
    let range = DiffRange::new(offset1, text1.len(), offset2, text2.len());
    start + expand_whitespaces_forward(texts, &range)
}

fn change_span_offsets(
    code_points: &CodePointsOffsets,
    start: usize,
    end: usize,
) -> Option<(usize, usize)> {
    Some((
        *code_points.starts.get(start)?,
        *code_points.ends.get(end.checked_sub(1)?)?,
    ))
}

struct ChangeOffsetsInput<'a> {
    code_points1: &'a CodePointsOffsets,
    code_points2: &'a CodePointsOffsets,
    text1: &'a str,
    text2: &'a str,
    change: &'a DiffRange,
}

fn change_offsets(input: ChangeOffsetsInput<'_>) -> Option<DiffRange> {
    let (start1, end1) = if input.change.start1 == input.change.end1 {
        let offset = expand_forward_whitespaces(ExpandForwardInput {
            code_points1: input.code_points1,
            code_points2: input.code_points2,
            text1: input.text1,
            text2: input.text2,
            change: input.change,
            left: true,
        });
        (offset, offset)
    } else {
        change_span_offsets(input.code_points1, input.change.start1, input.change.end1)?
    };
    let (start2, end2) = if input.change.start2 == input.change.end2 {
        let offset = expand_forward_whitespaces(ExpandForwardInput {
            code_points1: input.code_points1,
            code_points2: input.code_points2,
            text1: input.text1,
            text2: input.text2,
            change: input.change,
            left: false,
        });
        (offset, offset)
    } else {
        change_span_offsets(input.code_points2, input.change.start2, input.change.end2)?
    };
    Some(DiffRange::new(start1, end1, start2, end2))
}

fn compare_ignore_whitespaces(
    text1: &str,
    text2: &str,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let code_points1 = non_space_code_points(text1);
    let code_points2 = non_space_code_points(text2);
    let changes = diff(&code_points1.code_points, &code_points2.code_points, cancel)?;
    let mut ranges = Vec::new();
    for change in &changes.changes {
        let input = ChangeOffsetsInput {
            code_points1: &code_points1,
            code_points2: &code_points2,
            text1,
            text2,
            change,
        };
        if let Some(range) = change_offsets(input) {
            ranges.push(range);
        }
    }
    Ok(FairDiff::new(ranges, text1.len(), text2.len()))
}

pub(crate) fn compare_chars(
    text1: &str,
    text2: &str,
    policy: ComparisonPolicy,
    cancel: &dyn CancellationChecker,
) -> Result<Vec<DiffRange>, ComparisonError> {
    let iterable = match policy {
        ComparisonPolicy::Default => compare_two_step(text1, text2, cancel)?,
        ComparisonPolicy::TrimWhitespaces => {
            let iterable = compare_two_step(text1, text2, cancel)?;
            trim_spaces_corrector(&iterable, text1.as_bytes(), text2.as_bytes())
        }
        ComparisonPolicy::IgnoreWhitespaces => compare_ignore_whitespaces(text1, text2, cancel)?,
    };
    Ok(iterable.changes)
}
