use crate::by_word::trim_spaces_corrector;
use crate::diff::{ChangeBuilder, FairDiff, diff};
use crate::range::DiffRange;
use crate::text::{
    ComparisonPolicy, TwoTexts, expand_whitespaces_forward, is_punctuation,
    is_white_space_code_point,
};
use crate::{CancellationChecker, ComparisonError};

fn byte_at(text: &[u8], position: usize) -> Result<u8, ComparisonError> {
    text.get(position)
        .copied()
        .ok_or(ComparisonError::DiffTooBig)
}

fn usize_at(values: &[usize], index: usize) -> Result<usize, ComparisonError> {
    values
        .get(index)
        .copied()
        .ok_or(ComparisonError::DiffTooBig)
}

fn text_slice(text: &str, start: usize, end: usize) -> Result<&str, ComparisonError> {
    text.get(start..end).ok_or(ComparisonError::DiffTooBig)
}

fn punctuation_codes(text: &[u8], positions: &[usize]) -> Result<Vec<u32>, ComparisonError> {
    let mut codes = Vec::with_capacity(positions.len());
    for &position in positions {
        codes.push(u32::from(byte_at(text, position)?));
    }
    Ok(codes)
}

pub(crate) fn compare_punctuation(
    text1: &[u8],
    text2: &[u8],
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let punctuation1 = punctuation_positions(text1);
    let punctuation2 = punctuation_positions(text2);
    let codes1 = punctuation_codes(text1, &punctuation1)?;
    let codes2 = punctuation_codes(text2, &punctuation2)?;
    let changes = diff(&codes1, &codes2, cancel)?;
    let mut builder = ChangeBuilder::new(text1.len(), text2.len());
    for unchanged in changes.unchanged() {
        for offset in 0..unchanged.end1 - unchanged.start1 {
            let left = usize_at(&punctuation1, unchanged.start1 + offset)?;
            let right = usize_at(&punctuation2, unchanged.start2 + offset)?;
            builder.mark_equal(left, right, 1);
        }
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

struct CharTexts<'a> {
    left: &'a str,
    right: &'a str,
    left_points: &'a CodePointsOffsets,
    right_points: &'a CodePointsOffsets,
}

struct CharCorrectorState<'a> {
    builder: ChangeBuilder<'a>,
    last1: usize,
    last2: usize,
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
        builder.mark_equal_ranges(
            usize_at(&boundaries1, unchanged.start1)?,
            usize_at(&boundaries2, unchanged.start2)?,
            usize_at(&boundaries1, unchanged.end1)?,
            usize_at(&boundaries2, unchanged.end2)?,
        );
    }
    Ok(builder.finish())
}

impl<'a> CharTexts<'a> {
    fn match_gap(
        &self,
        builder: &mut ChangeBuilder,
        range: &DiffRange,
        cancel: &dyn CancellationChecker,
    ) -> Result<(), ComparisonError> {
        let left = text_slice(self.left, range.start1, range.end1)?;
        let right = text_slice(self.right, range.start2, range.end2)?;
        let inner_changes = compare_all_code_points(left, right, cancel)?;
        for unchanged in inner_changes.unchanged() {
            builder.mark_equal_ranges(
                range.start1 + unchanged.start1,
                range.start2 + unchanged.start2,
                range.start1 + unchanged.end1,
                range.start2 + unchanged.end2,
            );
        }
        Ok(())
    }

    fn point_range(
        &self,
        left_index: usize,
        right_index: usize,
    ) -> Result<(usize, usize, usize, usize), ComparisonError> {
        let start1 = usize_at(&self.left_points.starts, left_index)?;
        let start2 = usize_at(&self.right_points.starts, right_index)?;
        let end1 = usize_at(&self.left_points.ends, left_index)?;
        let end2 = usize_at(&self.right_points.ends, right_index)?;
        Ok((start1, start2, end1, end2))
    }

    fn correct_changes(
        &self,
        changes: &FairDiff,
        cancel: &dyn CancellationChecker,
    ) -> Result<FairDiff, ComparisonError> {
        let mut state = CharCorrectorState {
            builder: ChangeBuilder::new(self.left.len(), self.right.len()),
            last1: 0,
            last2: 0,
        };
        for unchanged in changes.unchanged() {
            self.apply_unchanged(&mut state, &unchanged, cancel)?;
        }
        self.match_gap(
            &mut state.builder,
            &DiffRange::new(state.last1, self.left.len(), state.last2, self.right.len()),
            cancel,
        )?;
        Ok(state.builder.finish())
    }

    fn apply_unchanged(
        &self,
        state: &mut CharCorrectorState,
        unchanged: &DiffRange,
        cancel: &dyn CancellationChecker,
    ) -> Result<(), ComparisonError> {
        for offset in 0..unchanged.end1 - unchanged.start1 {
            let (start1, start2, end1, end2) =
                self.point_range(unchanged.start1 + offset, unchanged.start2 + offset)?;
            self.match_gap(
                &mut state.builder,
                &DiffRange::new(state.last1, start1, state.last2, start2),
                cancel,
            )?;
            state.builder.mark_equal_ranges(start1, start2, end1, end2);
            state.last1 = end1;
            state.last2 = end2;
        }
        Ok(())
    }
}

fn compare_two_step(
    text1: &str,
    text2: &str,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let code_points1 = non_space_code_points(text1);
    let code_points2 = non_space_code_points(text2);
    let non_space_changes = diff(&code_points1.code_points, &code_points2.code_points, cancel)?;
    let texts = CharTexts {
        left: text1,
        right: text2,
        left_points: &code_points1,
        right_points: &code_points2,
    };
    texts.correct_changes(&non_space_changes, cancel)
}

fn expand_forward_whitespaces(
    texts: &CharTexts<'_>,
    change: &DiffRange,
    left: bool,
) -> Result<usize, ComparisonError> {
    let offset1 = if change.start1 == 0 {
        0
    } else {
        usize_at(&texts.left_points.ends, change.start1 - 1)?
    };
    let offset2 = if change.start2 == 0 {
        0
    } else {
        usize_at(&texts.right_points.ends, change.start2 - 1)?
    };
    let start = if left { offset1 } else { offset2 };
    let texts = TwoTexts {
        first: texts.left.as_bytes(),
        second: texts.right.as_bytes(),
    };
    let range = DiffRange::new(offset1, texts.first.len(), offset2, texts.second.len());
    Ok(start + expand_whitespaces_forward(texts, &range))
}

fn ignore_whitespace_offsets(
    texts: &CharTexts<'_>,
    change: &DiffRange,
    is_left: bool,
) -> Result<(usize, usize), ComparisonError> {
    let (start, end, points) = if is_left {
        (change.start1, change.end1, texts.left_points)
    } else {
        (change.start2, change.end2, texts.right_points)
    };
    if start == end {
        let offset = expand_forward_whitespaces(texts, change, is_left)?;
        return Ok((offset, offset));
    }
    Ok((
        usize_at(&points.starts, start)?,
        usize_at(&points.ends, end - 1)?,
    ))
}

fn compare_ignore_whitespaces(
    text1: &str,
    text2: &str,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let code_points1 = non_space_code_points(text1);
    let code_points2 = non_space_code_points(text2);
    let changes = diff(&code_points1.code_points, &code_points2.code_points, cancel)?;
    let texts = CharTexts {
        left: text1,
        right: text2,
        left_points: &code_points1,
        right_points: &code_points2,
    };
    let mut ranges = Vec::new();
    for change in &changes.changes {
        let (start_offset1, end_offset1) = ignore_whitespace_offsets(&texts, change, true)?;
        let (start_offset2, end_offset2) = ignore_whitespace_offsets(&texts, change, false)?;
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
