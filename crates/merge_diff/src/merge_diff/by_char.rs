use crate::by_word::trim_spaces_corrector;
use crate::diff::{ChangeBuilder, FairDiff, diff};
use crate::range::DiffRange;
use crate::text::{
    ComparisonPolicy, TwoTexts, expand_whitespaces_forward, is_punctuation,
    is_white_space_code_point,
};
use crate::{CancellationChecker, ComparisonError};

pub(crate) fn compare_punctuation(
    text1: &[u8],
    text2: &[u8],
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let (punctuation1, codes1) = punctuation_positions(text1);
    let (punctuation2, codes2) = punctuation_positions(text2);
    let changes = diff(&codes1, &codes2, cancel)?;
    let mut builder = ChangeBuilder::new(text1.len(), text2.len());
    for unchanged in changes.unchanged() {
        let Some(positions1) = punctuation1.get(unchanged.start1..unchanged.end1) else {
            continue;
        };
        let Some(positions2) = punctuation2.get(unchanged.start2..unchanged.end2) else {
            continue;
        };
        for (&position1, &position2) in positions1.iter().zip(positions2.iter()) {
            builder.mark_equal(position1, position2, 1);
        }
    }
    Ok(builder.finish())
}

fn punctuation_positions(text: &[u8]) -> (Vec<usize>, Vec<u32>) {
    let mut positions = Vec::new();
    let mut codes = Vec::new();
    for (position, byte) in text.iter().enumerate() {
        if is_punctuation(*byte) {
            positions.push(position);
            codes.push(u32::from(*byte));
        }
    }
    (positions, codes)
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
        let (Some(&start1), Some(&end1), Some(&start2), Some(&end2)) = (
            boundaries1.get(unchanged.start1),
            boundaries1.get(unchanged.end1),
            boundaries2.get(unchanged.start2),
            boundaries2.get(unchanged.end2),
        ) else {
            continue;
        };
        builder.mark_equal_ranges(DiffRange::new(start1, end1, start2, end2));
    }
    Ok(builder.finish())
}

struct CharMatchGapInput<'a> {
    text1: &'a str,
    text2: &'a str,
    range: DiffRange,
    cancel: &'a dyn CancellationChecker,
}

fn match_gap(
    builder: &mut ChangeBuilder<'_>,
    input: CharMatchGapInput<'_>,
) -> Result<(), ComparisonError> {
    let text1 = input
        .text1
        .get(input.range.start1..input.range.end1)
        .unwrap_or("");
    let text2 = input
        .text2
        .get(input.range.start2..input.range.end2)
        .unwrap_or("");
    let inner_changes = compare_all_code_points(text1, text2, input.cancel)?;
    for unchanged in inner_changes.unchanged() {
        builder.mark_equal_ranges(DiffRange::new(
            input.range.start1 + unchanged.start1,
            input.range.start1 + unchanged.end1,
            input.range.start2 + unchanged.start2,
            input.range.start2 + unchanged.end2,
        ));
    }
    Ok(())
}

struct CharCorrectorInput<'a> {
    code_points1: &'a CodePointsOffsets,
    code_points2: &'a CodePointsOffsets,
    text1: &'a str,
    text2: &'a str,
    changes: &'a FairDiff,
    cancel: &'a dyn CancellationChecker,
}

fn default_char_change_corrector(
    input: CharCorrectorInput<'_>,
) -> Result<FairDiff, ComparisonError> {
    let mut builder = ChangeBuilder::new(input.text1.len(), input.text2.len());
    let mut last1 = 0;
    let mut last2 = 0;
    for unchanged in input.changes.unchanged() {
        for offset in 0..unchanged.end1.saturating_sub(unchanged.start1) {
            let Some(index1) = unchanged.start1.checked_add(offset) else {
                continue;
            };
            let Some(index2) = unchanged.start2.checked_add(offset) else {
                continue;
            };
            let (Some(&start1), Some(&start2), Some(&end1), Some(&end2)) = (
                input.code_points1.starts.get(index1),
                input.code_points2.starts.get(index2),
                input.code_points1.ends.get(index1),
                input.code_points2.ends.get(index2),
            ) else {
                continue;
            };
            match_gap(
                &mut builder,
                CharMatchGapInput {
                    text1: input.text1,
                    text2: input.text2,
                    range: DiffRange::new(last1, start1, last2, start2),
                    cancel: input.cancel,
                },
            )?;
            builder.mark_equal_ranges(DiffRange::new(start1, end1, start2, end2));
            last1 = end1;
            last2 = end2;
        }
    }
    match_gap(
        &mut builder,
        CharMatchGapInput {
            text1: input.text1,
            text2: input.text2,
            range: DiffRange::new(last1, input.text1.len(), last2, input.text2.len()),
            cancel: input.cancel,
        },
    )?;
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
    default_char_change_corrector(CharCorrectorInput {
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

fn expand_forward_whitespaces(input: ExpandForwardInput<'_>) -> usize {
    let ExpandForwardInput {
        code_points1,
        code_points2,
        text1,
        text2,
        change,
        left,
    } = input;
    let offset1 = if change.start1 == 0 {
        0
    } else {
        change
            .start1
            .checked_sub(1)
            .and_then(|index| code_points1.ends.get(index))
            .copied()
            .unwrap_or(0)
    };
    let offset2 = if change.start2 == 0 {
        0
    } else {
        change
            .start2
            .checked_sub(1)
            .and_then(|index| code_points2.ends.get(index))
            .copied()
            .unwrap_or(0)
    };
    let start = if left { offset1 } else { offset2 };
    let texts = TwoTexts {
        first: text1.as_bytes(),
        second: text2.as_bytes(),
    };
    let range = DiffRange::new(offset1, text1.len(), offset2, text2.len());
    start + expand_whitespaces_forward(texts, &range)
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
        let (start_offset1, end_offset1) = if change.start1 == change.end1 {
            let offset = expand_forward_whitespaces(ExpandForwardInput {
                code_points1: &code_points1,
                code_points2: &code_points2,
                text1,
                text2,
                change,
                left: true,
            });
            (offset, offset)
        } else {
            let start = code_points1.starts.get(change.start1).copied().unwrap_or(0);
            let end = change
                .end1
                .checked_sub(1)
                .and_then(|index| code_points1.ends.get(index))
                .copied()
                .unwrap_or(start);
            (start, end)
        };
        let (start_offset2, end_offset2) = if change.start2 == change.end2 {
            let offset = expand_forward_whitespaces(ExpandForwardInput {
                code_points1: &code_points1,
                code_points2: &code_points2,
                text1,
                text2,
                change,
                left: false,
            });
            (offset, offset)
        } else {
            let start = code_points2.starts.get(change.start2).copied().unwrap_or(0);
            let end = change
                .end2
                .checked_sub(1)
                .and_then(|index| code_points2.ends.get(index))
                .copied()
                .unwrap_or(start);
            (start, end)
        };
        ranges.push(DiffRange::new(
            start_offset1,
            end_offset1,
            start_offset2,
            end_offset2,
        ));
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
