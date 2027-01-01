use crate::diff::FairDiff;
use crate::range::{DiffRange, MergeRange};
use crate::text::{
    ComparisonPolicy, TwoTexts, expand_whitespaces, expand_whitespaces_backward,
    expand_whitespaces_backward3, expand_whitespaces_forward, expand_whitespaces_forward3,
    expand_whitespaces3, is_range_equals, is_range_equals3, is_space_enter_or_tab, trim_end,
    trim_start, trim_text_range, trim3,
};

fn is_leading_space(text: &[u8], start: usize) -> bool {
    let Some(&first) = text.get(start) else {
        return false;
    };
    if !is_space_enter_or_tab(first) {
        return false;
    }
    let mut index = start;
    while index > 0 {
        index -= 1;
        let Some(&byte) = text.get(index) else {
            return false;
        };
        if byte == b'\n' {
            return true;
        }
        if !is_space_enter_or_tab(byte) {
            return false;
        }
    }
    true
}

fn is_trailing_space(text: &[u8], end: usize) -> bool {
    let Some(rest) = text.get(end..) else {
        return false;
    };
    let Some(&first) = rest.first() else {
        return false;
    };
    if !is_space_enter_or_tab(first) {
        return false;
    }
    for &byte in rest {
        if byte == b'\n' {
            return true;
        }
        if !is_space_enter_or_tab(byte) {
            return false;
        }
    }
    true
}

fn is_leading_trailing_space(text: &[u8], index: Option<usize>) -> bool {
    match index {
        Some(index) => is_leading_space(text, index) || is_trailing_space(text, index),
        None => false,
    }
}

fn default_corrector(changes: &FairDiff, text1: &[u8], text2: &[u8]) -> FairDiff {
    let texts = TwoTexts {
        first: text1,
        second: text2,
    };
    let mut result = Vec::new();
    for change in &changes.changes {
        let end_cut = expand_whitespaces_backward(texts, change);
        let forward_range = DiffRange::new(
            change.start1,
            change.end1 - end_cut,
            change.start2,
            change.end2 - end_cut,
        );
        let start_cut = expand_whitespaces_forward(texts, &forward_range);
        let expanded = DiffRange::new(
            change.start1 + start_cut,
            change.end1 - end_cut,
            change.start2 + start_cut,
            change.end2 - end_cut,
        );
        if !expanded.is_empty() {
            result.push(expanded);
        }
    }
    FairDiff::new(result, text1.len(), text2.len())
}

fn merge_default_corrector(texts: [&[u8]; 3], ranges: &[MergeRange]) -> Vec<MergeRange> {
    let mut result = Vec::new();
    for range in ranges {
        let end_cut = expand_whitespaces_backward3(texts, range);
        let start_cut = expand_whitespaces_forward3(texts, range, end_cut);
        let expanded = MergeRange::new(
            range.left.start + start_cut..range.left.end - end_cut,
            range.base.start + start_cut..range.base.end - end_cut,
            range.right.start + start_cut..range.right.end - end_cut,
        );
        if !expanded.is_empty() {
            result.push(expanded);
        }
    }
    result
}

fn ignore_spaces_corrector(changes: &FairDiff, text1: &[u8], text2: &[u8]) -> FairDiff {
    let texts = TwoTexts {
        first: text1,
        second: text2,
    };
    let mut result = Vec::new();
    for change in &changes.changes {
        let expanded = expand_whitespaces(texts, change);
        let (trimmed_start1, trimmed_end1) = trim_text_range(text1, expanded.start1, expanded.end1);
        let (trimmed_start2, trimmed_end2) = trim_text_range(text2, expanded.start2, expanded.end2);
        let trimmed = DiffRange::new(trimmed_start1, trimmed_end1, trimmed_start2, trimmed_end2);
        if !trimmed.is_empty()
            && !is_range_equals(texts, &trimmed, ComparisonPolicy::IgnoreWhitespaces)
        {
            result.push(trimmed);
        }
    }
    FairDiff::new(result, text1.len(), text2.len())
}

fn merge_ignore_spaces_corrector(texts: [&[u8]; 3], ranges: &[MergeRange]) -> Vec<MergeRange> {
    let mut result = Vec::new();
    for range in ranges {
        let expanded = expand_whitespaces3(texts, range);
        let trimmed = trim3(texts, &expanded);
        if !trimmed.is_empty()
            && !is_range_equals3(texts, &trimmed, ComparisonPolicy::IgnoreWhitespaces)
        {
            result.push(trimmed);
        }
    }
    result
}

pub(crate) fn trim_spaces_corrector(changes: &FairDiff, text1: &[u8], text2: &[u8]) -> FairDiff {
    let texts = TwoTexts {
        first: text1,
        second: text2,
    };
    let is_space1 = |index: usize| text1.get(index).copied().is_some_and(is_space_enter_or_tab);
    let is_space2 = |index: usize| text2.get(index).copied().is_some_and(is_space_enter_or_tab);
    let mut result = Vec::new();
    for change in &changes.changes {
        let mut start1 = change.start1;
        let mut end1 = change.end1;
        let mut start2 = change.start2;
        let mut end2 = change.end2;
        if is_leading_trailing_space(text1, Some(start1)) {
            start1 = trim_start(start1, end1, is_space1);
        }
        if is_leading_trailing_space(text1, end1.checked_sub(1)) {
            end1 = trim_end(start1, end1, is_space1);
        }
        if is_leading_trailing_space(text2, Some(start2)) {
            start2 = trim_start(start2, end2, is_space2);
        }
        if is_leading_trailing_space(text2, end2.checked_sub(1)) {
            end2 = trim_end(start2, end2, is_space2);
        }
        let trimmed = DiffRange::new(start1, end1, start2, end2);
        if !trimmed.is_empty() && !is_range_equals(texts, &trimmed, ComparisonPolicy::Default) {
            result.push(trimmed);
        }
    }
    FairDiff::new(result, text1.len(), text2.len())
}

struct TrimSideInput<'a> {
    text: &'a [u8],
    start: usize,
    end: usize,
}

fn trim_one_side(input: TrimSideInput<'_>, is_space: impl Fn(usize) -> bool) -> (usize, usize) {
    let TrimSideInput { text, start, end } = input;
    let mut start = start;
    let mut end = end;
    if is_leading_trailing_space(text, Some(start)) {
        start = trim_start(start, end, &is_space);
    }
    if is_leading_trailing_space(text, end.checked_sub(1)) {
        end = trim_end(start, end, &is_space);
    }
    (start, end)
}

fn merge_trim_spaces_corrector(texts: [&[u8]; 3], ranges: &[MergeRange]) -> Vec<MergeRange> {
    let [text1, text2, text3] = texts;
    let is_space1 = |index: usize| text1.get(index).copied().is_some_and(is_space_enter_or_tab);
    let is_space2 = |index: usize| text2.get(index).copied().is_some_and(is_space_enter_or_tab);
    let is_space3 = |index: usize| text3.get(index).copied().is_some_and(is_space_enter_or_tab);
    let mut result = Vec::new();
    for range in ranges {
        let side1 = TrimSideInput {
            text: text1,
            start: range.left.start,
            end: range.left.end,
        };
        let (start1, end1) = trim_one_side(side1, is_space1);
        let side2 = TrimSideInput {
            text: text2,
            start: range.base.start,
            end: range.base.end,
        };
        let (start2, end2) = trim_one_side(side2, is_space2);
        let side3 = TrimSideInput {
            text: text3,
            start: range.right.start,
            end: range.right.end,
        };
        let (start3, end3) = trim_one_side(side3, is_space3);
        let trimmed = MergeRange::new(start1..end1, start2..end2, start3..end3);
        if !trimmed.is_empty() && !is_range_equals3(texts, &trimmed, ComparisonPolicy::Default) {
            result.push(trimmed);
        }
    }
    result
}

pub(crate) fn match_adjustment_whitespaces(
    texts: TwoTexts<'_>,
    iterable: &FairDiff,
    policy: ComparisonPolicy,
) -> FairDiff {
    match policy {
        ComparisonPolicy::Default => default_corrector(iterable, texts.first, texts.second),
        ComparisonPolicy::TrimWhitespaces => {
            let default_iterable = default_corrector(iterable, texts.first, texts.second);
            trim_spaces_corrector(&default_iterable, texts.first, texts.second)
        }
        ComparisonPolicy::IgnoreWhitespaces => {
            ignore_spaces_corrector(iterable, texts.first, texts.second)
        }
    }
}

pub(crate) fn match_adjustment_whitespaces3(
    texts: [&[u8]; 3],
    conflicts: &[MergeRange],
    policy: ComparisonPolicy,
) -> Vec<MergeRange> {
    match policy {
        ComparisonPolicy::Default => merge_default_corrector(texts, conflicts),
        ComparisonPolicy::TrimWhitespaces => {
            let default_conflicts = merge_default_corrector(texts, conflicts);
            merge_trim_spaces_corrector(texts, &default_conflicts)
        }
        ComparisonPolicy::IgnoreWhitespaces => merge_ignore_spaces_corrector(texts, conflicts),
    }
}
