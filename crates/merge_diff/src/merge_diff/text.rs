use std::borrow::Cow;

use crate::range::{DiffRange, MergeRange};
use crate::unicode_tables::{
    ALPHABETIC_BASIC_MULTILINGUAL_PLANE, DECIMAL_DIGIT, HIRAGANA_SCRIPT, IDEOGRAPHIC,
    JAVANESE_SCRIPT, KATAKANA_SCRIPT, THAI_SCRIPT,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ComparisonPolicy {
    Default,
    TrimWhitespaces,
    IgnoreWhitespaces,
}

#[derive(Clone, Copy)]
pub(crate) struct TwoTexts<'a> {
    pub(crate) first: &'a [u8],
    pub(crate) second: &'a [u8],
}

pub(crate) fn is_space_enter_or_tab(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n')
}

pub(crate) fn is_punctuation(byte: u8) -> bool {
    if byte == 95 {
        return false;
    }
    matches!(byte, 33..=47 | 58..=64 | 91..=96 | 123..=126)
}

pub(crate) fn is_white_space_code_point(code_point: u32) -> bool {
    code_point < 128 && is_space_enter_or_tab(code_point as u8)
}

pub(crate) fn is_alpha(code_point: u32) -> bool {
    if is_white_space_code_point(code_point) {
        return false;
    }
    code_point >= 128 || !is_punctuation(code_point as u8)
}

fn is_in_ranges(code_point: u32, ranges: &[(u32, u32)]) -> bool {
    let index = ranges.partition_point(|&(start, _)| start < code_point);
    if let Some(&(start, _)) = ranges.get(index)
        && start == code_point
    {
        return true;
    }
    if index == 0 {
        return false;
    }
    match ranges.get(index - 1) {
        Some(&(_, end)) => code_point <= end,
        None => false,
    }
}

fn is_basic_plane_alphabetic(code_point: u32) -> bool {
    is_in_ranges(code_point, &ALPHABETIC_BASIC_MULTILINGUAL_PLANE)
}

pub(crate) fn is_continuous_script(code_point: u32) -> bool {
    if code_point < 128 {
        return false;
    }
    if is_in_ranges(code_point, &DECIMAL_DIGIT) {
        return false;
    }
    if code_point >> 16 != 0 {
        return true;
    }
    if is_in_ranges(code_point, &IDEOGRAPHIC) {
        return true;
    }
    if !is_basic_plane_alphabetic(code_point) {
        return true;
    }
    is_in_ranges(code_point, &HIRAGANA_SCRIPT)
        || is_in_ranges(code_point, &KATAKANA_SCRIPT)
        || is_in_ranges(code_point, &THAI_SCRIPT)
        || is_in_ranges(code_point, &JAVANESE_SCRIPT)
}

fn whitespace_stripped_bounds(bytes: &[u8]) -> (usize, usize) {
    let start = bytes
        .iter()
        .position(|&byte| !is_space_enter_or_tab(byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&byte| !is_space_enter_or_tab(byte))
        .map_or(start, |position| position + 1);
    (start, end)
}

pub(crate) fn strip_whitespace(bytes: &[u8]) -> &[u8] {
    let (start, end) = whitespace_stripped_bounds(bytes);
    bytes.get(start..end).unwrap_or(&[])
}

pub(crate) fn strip_whitespace_str(text: &str) -> &str {
    let (start, end) = whitespace_stripped_bounds(text.as_bytes());
    text.get(start..end).unwrap_or("")
}

pub(crate) fn remove_whitespace(text: &str) -> Cow<'_, str> {
    if !text.bytes().any(is_space_enter_or_tab) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.chars()
            .filter(|character| !matches!(character, ' ' | '\t' | '\n'))
            .collect(),
    )
}

pub(crate) fn equals_ignore_whitespaces(first: &[u8], second: &[u8]) -> bool {
    let mut first = first.iter().copied().peekable();
    let mut second = second.iter().copied().peekable();
    while first.peek().is_some() && second.peek().is_some() {
        if first.peek() == second.peek() {
            first.next();
            second.next();
            continue;
        }
        let mut skipped = false;
        while first
            .peek()
            .is_some_and(|&byte| is_space_enter_or_tab(byte))
        {
            skipped = true;
            first.next();
        }
        while second
            .peek()
            .is_some_and(|&byte| is_space_enter_or_tab(byte))
        {
            skipped = true;
            second.next();
        }
        if !skipped {
            return false;
        }
    }
    first.all(is_space_enter_or_tab) && second.all(is_space_enter_or_tab)
}

fn equals_trim_whitespaces_single(first: &[u8], second: &[u8]) -> bool {
    strip_whitespace(first) == strip_whitespace(second)
}

fn find_newline(bytes: &[u8], from: usize) -> Option<usize> {
    bytes
        .get(from..)?
        .iter()
        .position(|&byte| byte == b'\n')
        .map(|position| from + position)
}

fn split_first_line(bytes: &[u8]) -> (&[u8], &[u8], bool) {
    match bytes.iter().position(|&byte| byte == b'\n') {
        Some(position) => {
            let end = position + 1;
            (
                bytes.get(..end).unwrap_or(&[]),
                bytes.get(end..).unwrap_or(&[]),
                false,
            )
        }
        None => (bytes, &[], true),
    }
}

fn equals_trim_whitespaces_multiline(first: &[u8], second: &[u8]) -> bool {
    let mut rest1 = first;
    let mut rest2 = second;
    loop {
        let (line1, next1, last1) = split_first_line(rest1);
        let (line2, next2, last2) = split_first_line(rest2);
        if last1 != last2 || !equals_trim_whitespaces_single(line1, line2) {
            return false;
        }
        if last1 {
            return true;
        }
        rest1 = next1;
        rest2 = next2;
    }
}

pub(crate) fn is_equal_texts(first: &[u8], second: &[u8], policy: ComparisonPolicy) -> bool {
    match policy {
        ComparisonPolicy::Default => first == second,
        ComparisonPolicy::TrimWhitespaces => equals_trim_whitespaces_multiline(first, second),
        ComparisonPolicy::IgnoreWhitespaces => equals_ignore_whitespaces(first, second),
    }
}

pub(crate) fn trim_start(start: usize, end: usize, ignored: impl Fn(usize) -> bool) -> usize {
    let mut start = start;
    while start < end {
        if !ignored(start) {
            break;
        }
        start += 1;
    }
    start
}

pub(crate) fn trim_end(start: usize, end: usize, ignored: impl Fn(usize) -> bool) -> usize {
    let mut end = end;
    while start < end {
        if !ignored(end - 1) {
            break;
        }
        end -= 1;
    }
    end
}

pub(crate) fn trim_text_range(text: &[u8], start: usize, end: usize) -> (usize, usize) {
    let end = end.min(text.len());
    let start = start.min(end);
    let rest = text.get(start..end).unwrap_or(&[]);
    let trimmed_start = rest
        .iter()
        .position(|&byte| !is_space_enter_or_tab(byte))
        .unwrap_or(rest.len());
    let trimmed_end = rest
        .iter()
        .rposition(|&byte| !is_space_enter_or_tab(byte))
        .map_or(trimmed_start, |position| position + 1);
    (start + trimmed_start, start + trimmed_end)
}

fn equal_ignored_forward(first: &[u8], second: &[u8]) -> usize {
    first
        .iter()
        .zip(second.iter())
        .take_while(|(first_byte, second_byte)| {
            first_byte == second_byte && is_space_enter_or_tab(**first_byte)
        })
        .count()
}

fn equal_ignored_backward(first: &[u8], second: &[u8]) -> usize {
    first
        .iter()
        .rev()
        .zip(second.iter().rev())
        .take_while(|(first_byte, second_byte)| {
            first_byte == second_byte && is_space_enter_or_tab(**first_byte)
        })
        .count()
}

pub(crate) fn expand_whitespaces_forward(texts: TwoTexts<'_>, range: &DiffRange) -> usize {
    let first = texts.first.get(range.start1..range.end1).unwrap_or(&[]);
    let second = texts.second.get(range.start2..range.end2).unwrap_or(&[]);
    equal_ignored_forward(first, second)
}

pub(crate) fn expand_whitespaces_backward(texts: TwoTexts<'_>, range: &DiffRange) -> usize {
    let first = texts.first.get(range.start1..range.end1).unwrap_or(&[]);
    let second = texts.second.get(range.start2..range.end2).unwrap_or(&[]);
    equal_ignored_backward(first, second)
}

pub(crate) fn expand_whitespaces(texts: TwoTexts<'_>, range: &DiffRange) -> DiffRange {
    let count1 = expand_whitespaces_forward(texts, range);
    let adjusted = DiffRange::new(
        range.start1 + count1,
        range.end1,
        range.start2 + count1,
        range.end2,
    );
    let count2 = expand_whitespaces_backward(texts, &adjusted);
    DiffRange::new(
        adjusted.start1,
        range.end1 - count2,
        adjusted.start2,
        range.end2 - count2,
    )
}

fn equal_ignored_forward3(texts: [&[u8]; 3]) -> usize {
    let [first, second, third] = texts;
    first
        .iter()
        .zip(second.iter())
        .zip(third.iter())
        .take_while(|((first_byte, second_byte), third_byte)| {
            first_byte == second_byte
                && first_byte == third_byte
                && is_space_enter_or_tab(**first_byte)
        })
        .count()
}

fn equal_ignored_backward3(texts: [&[u8]; 3]) -> usize {
    let [first, second, third] = texts;
    first
        .iter()
        .rev()
        .zip(second.iter().rev())
        .zip(third.iter().rev())
        .take_while(|((first_byte, second_byte), third_byte)| {
            first_byte == second_byte
                && first_byte == third_byte
                && is_space_enter_or_tab(**first_byte)
        })
        .count()
}

fn texts_slice<'a>(text: &'a [u8], range: &std::ops::Range<usize>) -> &'a [u8] {
    text.get(range.clone()).unwrap_or(&[])
}

pub(crate) fn expand_whitespaces_forward3(
    texts: [&[u8]; 3],
    range: &MergeRange,
    end_cut: usize,
) -> usize {
    let [text1, text2, text3] = texts;
    let first = texts_slice(
        text1,
        &(range.left.start..range.left.end.saturating_sub(end_cut)),
    );
    let second = texts_slice(
        text2,
        &(range.base.start..range.base.end.saturating_sub(end_cut)),
    );
    let third = texts_slice(
        text3,
        &(range.right.start..range.right.end.saturating_sub(end_cut)),
    );
    equal_ignored_forward3([first, second, third])
}

pub(crate) fn expand_whitespaces_backward3(texts: [&[u8]; 3], range: &MergeRange) -> usize {
    let [text1, text2, text3] = texts;
    let first = texts_slice(text1, &range.left);
    let second = texts_slice(text2, &range.base);
    let third = texts_slice(text3, &range.right);
    equal_ignored_backward3([first, second, third])
}

pub(crate) fn expand_whitespaces3(texts: [&[u8]; 3], range: &MergeRange) -> MergeRange {
    let count1 = expand_whitespaces_forward3(texts, range, 0);
    let adjusted = MergeRange::new(
        range.left.start + count1..range.left.end,
        range.base.start + count1..range.base.end,
        range.right.start + count1..range.right.end,
    );
    let count2 = expand_whitespaces_backward3(texts, &adjusted);
    MergeRange::new(
        adjusted.left.start..range.left.end - count2,
        adjusted.base.start..range.base.end - count2,
        adjusted.right.start..range.right.end - count2,
    )
}

pub(crate) fn trim3(texts: [&[u8]; 3], range: &MergeRange) -> MergeRange {
    let [text1, text2, text3] = texts;
    let (start1, end1) = trim_text_range(text1, range.left.start, range.left.end);
    let (start2, end2) = trim_text_range(text2, range.base.start, range.base.end);
    let (start3, end3) = trim_text_range(text3, range.right.start, range.right.end);
    MergeRange::new(start1..end1, start2..end2, start3..end3)
}

pub(crate) fn is_range_equals(
    texts: TwoTexts<'_>,
    range: &DiffRange,
    policy: ComparisonPolicy,
) -> bool {
    let Some(first) = texts.first.get(range.start1..range.end1) else {
        return false;
    };
    let Some(second) = texts.second.get(range.start2..range.end2) else {
        return false;
    };
    is_equal_texts(first, second, policy)
}

pub(crate) fn is_range_equals3(
    texts: [&[u8]; 3],
    range: &MergeRange,
    policy: ComparisonPolicy,
) -> bool {
    let [text1, text2, text3] = texts;
    let Some(sequence1) = text1.get(range.left.clone()) else {
        return false;
    };
    let Some(sequence2) = text2.get(range.base.clone()) else {
        return false;
    };
    let Some(sequence3) = text3.get(range.right.clone()) else {
        return false;
    };
    is_equal_texts(sequence2, sequence1, policy) && is_equal_texts(sequence2, sequence3, policy)
}

#[derive(Clone, Debug)]
pub struct LineOffsets {
    text_length: usize,
    line_ends: Vec<usize>,
}

impl LineOffsets {
    pub fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut line_ends = Vec::new();
        let mut index = 0;
        loop {
            match find_newline(bytes, index) {
                Some(line_end) => {
                    line_ends.push(line_end);
                    index = line_end + 1;
                }
                None => {
                    line_ends.push(bytes.len());
                    break;
                }
            }
        }
        Self {
            text_length: bytes.len(),
            line_ends,
        }
    }

    pub fn text_length(&self) -> usize {
        self.text_length
    }

    pub fn line_count(&self) -> usize {
        self.line_ends.len()
    }

    pub fn line_start(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        self.line_ends
            .get(line - 1)
            .copied()
            .map_or(self.text_length, |end| (end + 1).min(self.text_length))
    }

    pub fn line_end(&self, line: usize, include_newline: bool) -> usize {
        let end = self
            .line_ends
            .get(line)
            .copied()
            .unwrap_or(self.text_length);
        if include_newline
            && end < self.text_length
            && line < self.line_ends.len().saturating_sub(1)
        {
            end + 1
        } else {
            end
        }
    }

    pub fn lines_range(
        &self,
        first_line: usize,
        last_line: usize,
        include_newline: bool,
    ) -> (usize, usize) {
        if first_line >= last_line || first_line >= self.line_count() {
            let offset = if first_line < self.line_count() {
                self.line_start(first_line)
            } else {
                self.text_length
            };
            return (offset, offset);
        }
        let start_offset = self.line_start(first_line);
        let mut end_offset = self.line_end(last_line - 1, false);
        if include_newline && end_offset < self.text_length {
            end_offset += 1;
        }
        (start_offset, end_offset.max(start_offset))
    }
}

pub(crate) fn get_line_contents<'a>(text: &'a str, offsets: &LineOffsets) -> Vec<&'a str> {
    (0..offsets.line_count())
        .map(|line| {
            let start = offsets.line_start(line);
            let end = offsets.line_end(line, false);
            text.get(start..end).unwrap_or("")
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Utf16Offsets {
    boundaries: Vec<(usize, usize)>,
    ascii_only: bool,
    byte_length: usize,
}

impl Utf16Offsets {
    pub fn new(text: &str) -> Self {
        if text.is_ascii() {
            return Self {
                boundaries: Vec::new(),
                ascii_only: true,
                byte_length: text.len(),
            };
        }
        let mut boundaries = Vec::with_capacity(text.chars().count() + 1);
        let mut utf16_offset = 0;
        for (byte_offset, character) in text.char_indices() {
            boundaries.push((byte_offset, utf16_offset));
            utf16_offset += character.len_utf16();
        }
        boundaries.push((text.len(), utf16_offset));
        Self {
            boundaries,
            ascii_only: false,
            byte_length: text.len(),
        }
    }

    pub fn to_utf16(&self, byte_offset: usize) -> Option<usize> {
        if self.ascii_only {
            return (byte_offset <= self.byte_length).then_some(byte_offset);
        }
        self.boundaries
            .binary_search_by_key(&byte_offset, |&(byte, _)| byte)
            .ok()
            .and_then(|index| self.boundaries.get(index).copied())
            .map(|(_, utf16_offset)| utf16_offset)
    }

    pub fn to_byte(&self, utf16_offset: usize) -> Option<usize> {
        if self.ascii_only {
            return (utf16_offset <= self.byte_length).then_some(utf16_offset);
        }
        self.boundaries
            .binary_search_by_key(&utf16_offset, |&(_, utf16)| utf16)
            .ok()
            .and_then(|index| self.boundaries.get(index).copied())
            .map(|(byte_offset, _)| byte_offset)
    }
}
