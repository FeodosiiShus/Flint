//! Prose gating: which words of a prompt are completable prose, and whether a
//! prompt looks typed rather than pasted.
//!
//! The length caps are measured in UTF-16 units, as in omp, the engine this is
//! ported from. Offsets are byte offsets into the UTF-8 text.

use std::borrow::Cow;

/// Prompts longer than this (UTF-16 units) get no completion at all.
pub const MAX_BUFFER: usize = 20_000;
/// Lines longer than this (UTF-16 units) get no completion.
pub const MAX_LINE: usize = 1_000;
/// A token containing one of these is code, a path or a command, not prose.
const CODEISH: &[char] = &[
    '\\', '/', '@', '_', '=', ':', '{', '}', '[', ']', '<', '>', '$', '^', ',', '#', '|', '%', '&',
    '+', '~', '`',
];

/// JavaScript `\s`: the characters `String.prototype.trim` strips.
pub const fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `[\p{L}\p{M}]`: a letter or combining mark.
pub fn is_letter(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    c.is_alphabetic() || is_mark(c)
}

/// `[\p{L}\p{M}']`: a character of a completable word.
pub fn is_word_char(c: char) -> bool {
    c == '\'' || is_letter(c)
}

/// Combining marks (`\p{M}`) that the `Alphabetic` property misses: the
/// general-purpose combining blocks plus variation selectors.
const fn is_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{0483}'..='\u{0489}'
            | '\u{0591}'..='\u{05BD}'
            | '\u{0610}'..='\u{061A}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0900}'..='\u{0903}'
            | '\u{093A}'..='\u{094F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{302A}'..='\u{302F}'
            | '\u{3099}'..='\u{309A}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_blank(text: &str) -> bool {
    text.chars().all(is_js_space)
}

/// Markdown fence opener (up to 3 spaces, then 3+ backticks or tildes):
/// returns the indent and marker byte lengths.
fn fence_open(line: &[u8]) -> Option<(usize, usize)> {
    let indent = line.iter().take(4).take_while(|&&b| b == b' ').count();
    if indent > 3 {
        return None;
    }
    let marker = line
        .iter()
        .skip(indent)
        .take_while(|&&b| b == b'`' || b == b'~')
        .count();
    (marker >= 3).then_some((indent, marker))
}

/// `[A-Za-z][A-Za-z0-9-]*` at `at`; returns the end of the name.
fn tag_name_end(text: &[u8], at: usize) -> Option<usize> {
    if !text.get(at).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut end = at + 1;
    while text
        .get(end)
        .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'-')
    {
        end += 1;
    }
    Some(end)
}

fn backtick_run_end(text: &[u8], mut i: usize) -> usize {
    while text.get(i) == Some(&b'`') {
        i += 1;
    }
    i
}

/// End of the closing backtick run of exactly `run` backticks, skipping masked
/// bytes.
fn find_backtick_close(masked: MaskedBytes<'_>, from: usize, run: usize) -> Option<usize> {
    let text = masked.bytes;
    let masked = masked.masked;
    let mut k = from;
    while k < text.len() {
        if masked.get(k).copied().unwrap_or(false) {
            k += 1;
        } else if text.get(k) == Some(&b'`') {
            let end = backtick_run_end(text, k);
            if end - k == run {
                return Some(end);
            }
            k = end;
        } else {
            k += 1;
        }
    }
    None
}

/// Index of the `>` closing a tag whose attributes start at `from`, honoring
/// quotes.
fn find_tag_end(text: &[u8], from: usize) -> Option<usize> {
    let mut quote = 0u8;
    for (k, &b) in text.iter().enumerate().skip(from) {
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = b,
            b'>' => return Some(k),
            b'<' => return None,
            _ => {}
        }
    }
    None
}

fn update_depth(depth: usize, closing: bool, opens: bool) -> (usize, bool) {
    if closing {
        let d = depth.saturating_sub(1);
        (d, d == 0)
    } else if opens {
        (depth + 1, false)
    } else {
        (depth, false)
    }
}

/// Tag starting at `k`: byte after `<`, whether it is closing, name end, `>`.
fn tag_at(text: &[u8], k: usize) -> Option<(usize, usize, usize, bool)> {
    let mut m = k + 1;
    let closing = text.get(m) == Some(&b'/');
    if closing {
        m += 1;
    }
    let name_end = tag_name_end(text, m)?;
    let gt = find_tag_end(text, name_end)?;
    Some((m, name_end, gt, closing))
}

/// End (past `>`) of the `</name>` balancing an opening `<name>`, counting
/// nesting.
fn find_matching_close(masked: MaskedBytes<'_>, start: usize, name: &[u8]) -> Option<usize> {
    let text = masked.bytes;
    let masked = masked.masked;
    let mut depth = 1usize;
    let mut k = start;
    while k < text.len() {
        if masked.get(k).copied().unwrap_or(false) || text.get(k) != Some(&b'<') {
            k += 1;
            continue;
        }
        let Some((m, name_end, gt, closing)) = tag_at(text, k) else {
            k += 1;
            continue;
        };
        if text
            .get(m..name_end)
            .is_some_and(|slice| slice.eq_ignore_ascii_case(name))
        {
            let opens = gt == 0 || text.get(gt - 1) != Some(&b'/');
            let (new_depth, finished) = update_depth(depth, closing, opens);
            depth = new_depth;
            if finished {
                return Some(gt + 1);
            }
        }
        k = gt + 1;
    }
    None
}

/// Mask the HTML/XML construct at `<` (index `i`); returns the end of the
/// masked region, or `i` when the `<` starts no tag.
fn mask_html_comment(text: &[u8], i: usize, masked: &mut [bool]) -> Option<usize> {
    if !text.get(i..).is_some_and(|s| s.starts_with(b"<!--")) {
        return None;
    }
    let n = text.len();
    let stop = text
        .get(i + 4..)
        .and_then(|s| s.array_windows().position(|w| w == b"-->"))
        .map_or(n, |at| i + 4 + at + 3);
    if let Some(region) = masked.get_mut(i..stop) {
        region.fill(true);
    }
    Some(stop)
}

fn mask_tag_body(
    masked: MaskedBytesMut<'_>,
    tag_end: usize,
    name_range: std::ops::Range<usize>,
) -> usize {
    let text = masked.bytes;
    let masked = masked.masked;
    let j = name_range.start;
    let name_end = name_range.end;
    let Some(name) = text.get(j..name_end) else {
        return tag_end;
    };
    let Some(close) = find_matching_close(
        MaskedBytes {
            bytes: text,
            masked,
        },
        tag_end,
        name,
    ) else {
        return tag_end;
    };
    if let Some(region) = masked.get_mut(tag_end..close) {
        region.fill(true);
    }
    close
}

fn parse_tag(text: &[u8], i: usize) -> Option<(usize, usize, usize, bool)> {
    let mut j = i + 1;
    let closing = text.get(j) == Some(&b'/');
    if closing {
        j += 1;
    }
    let name_end = tag_name_end(text, j)?;
    let gt = find_tag_end(text, name_end)?;
    Some((j, name_end, gt, closing))
}

fn mask_tag_at(text: &[u8], i: usize, masked: &mut [bool]) -> usize {
    if let Some(stop) = mask_html_comment(text, i, masked) {
        return stop;
    }
    let Some((j, name_end, gt, closing)) = parse_tag(text, i) else {
        return i;
    };
    let tag_end = gt + 1;
    if let Some(region) = masked.get_mut(i..tag_end) {
        region.fill(true);
    }
    if closing || (gt > 0 && text.get(gt - 1) == Some(&b'/')) {
        return tag_end;
    }
    mask_tag_body(
        MaskedBytesMut {
            bytes: text,
            masked,
        },
        tag_end,
        j..name_end,
    )
}

struct MaskedBytes<'a> {
    bytes: &'a [u8],
    masked: &'a [bool],
}

struct MaskedBytesMut<'a> {
    bytes: &'a [u8],
    masked: &'a mut [bool],
}

struct FenceLine<'a> {
    text: &'a str,
    line: &'a [u8],
}

struct ActiveFence<'a> {
    text: &'a str,
    line: &'a [u8],
    masked: &'a mut [bool],
    info: FenceInfo,
    open: Option<(usize, usize)>,
}

struct InactiveFence<'a> {
    line: &'a [u8],
    masked: &'a mut [bool],
    open: Option<(usize, usize)>,
    range: (usize, usize),
}

#[derive(Clone, Copy)]
struct FenceInfo {
    fence_char: u8,
    fence_len: usize,
    line_start: usize,
    nl: usize,
}

fn is_closing_fence(line: FenceLine<'_>, info: FenceInfo, open: Option<(usize, usize)>) -> bool {
    let text = line.text;
    let line = line.line;
    let Some((indent, marker)) = open else {
        return false;
    };
    if line.get(indent) != Some(&info.fence_char) {
        return false;
    }
    if marker < info.fence_len {
        return false;
    }
    text.get(info.line_start + indent + marker..info.nl)
        .map_or(true, is_blank)
}

fn open_fence_char(line: &[u8], indent: usize, marker: usize) -> Option<u8> {
    let ch = line.get(indent).copied()?;
    if ch == b'`'
        && line
            .get(indent + marker..)
            .is_some_and(|s| s.contains(&b'`'))
    {
        return None;
    }
    Some(ch)
}

fn handle_active_fence(state: ActiveFence<'_>) -> (u8, usize) {
    let ActiveFence {
        text,
        line,
        masked,
        info,
        open,
    } = state;
    if let Some(region) = masked.get_mut(info.line_start..info.nl) {
        region.fill(true);
    }
    if is_closing_fence(FenceLine { text, line }, info, open) {
        (0, 0)
    } else {
        (info.fence_char, info.fence_len)
    }
}

fn handle_inactive_fence(state: InactiveFence<'_>) -> (u8, usize) {
    let InactiveFence {
        line,
        masked,
        open,
        range,
    } = state;
    let (line_start, nl) = range;
    if let Some((indent, marker)) = open {
        if let Some(ch) = open_fence_char(line, indent, marker) {
            if let Some(region) = masked.get_mut(line_start..nl) {
                region.fill(true);
            }
            return (ch, marker);
        }
    }
    (0, 0)
}

/// Phase 1: blank fenced code blocks.
fn mask_fenced_code(bytes: &[u8], text: &str, masked: &mut [bool]) {
    let n = bytes.len();
    let mut fence_char = 0u8;
    let mut fence_len = 0usize;
    let mut line_start = 0usize;
    loop {
        let nl = bytes
            .get(line_start..)
            .and_then(|s| s.iter().position(|&b| b == b'\n').map(|at| line_start + at))
            .unwrap_or(n);
        let line = bytes.get(line_start..nl).unwrap_or(&[]);
        let open = fence_open(line);
        let (new_char, new_len) = if fence_char != 0 {
            handle_active_fence(ActiveFence {
                text,
                line,
                masked,
                info: FenceInfo {
                    fence_char,
                    fence_len,
                    line_start,
                    nl,
                },
                open,
            })
        } else {
            handle_inactive_fence(InactiveFence {
                line,
                masked,
                open,
                range: (line_start, nl),
            })
        };
        fence_char = new_char;
        fence_len = new_len;
        if nl == n {
            break;
        }
        line_start = nl + 1;
    }
}

/// Phase 2: blank inline code spans and HTML/XML.
fn mask_inline(bytes: &[u8], masked: &mut [bool]) {
    let n = bytes.len();
    let mut i = 0usize;
    while i < n {
        if masked.get(i).copied().unwrap_or(false) {
            i += 1;
            continue;
        }
        match bytes.get(i).copied() {
            Some(b'`') => {
                let run_end = backtick_run_end(bytes, i);
                if let Some(close) =
                    find_backtick_close(MaskedBytes { bytes, masked }, run_end, run_end - i)
                {
                    if let Some(region) = masked.get_mut(i..close) {
                        region.fill(true);
                    }
                    i = close;
                } else {
                    i = run_end;
                }
            }
            Some(b'<') => {
                let end = mask_tag_at(bytes, i, masked);
                i = if end > i { end } else { i + 1 };
            }
            Some(_) | None => i += 1,
        }
    }
}

/// Copy of `text` with fenced code, inline code, and HTML/XML blanked out.
///
/// Masked characters become spaces (newlines kept), one per UTF-8 byte, so
/// byte offsets are preserved. Returns the input unchanged when nothing can
/// open such a region.
pub fn mask_non_prose(text: &str) -> Cow<'_, str> {
    if !text.contains('`') && !text.contains('<') && !text.contains("~~~") {
        return Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut masked = vec![false; n];

    // Phase 1: fenced code blocks, line by line.
    mask_fenced_code(bytes, text, &mut masked);

    // Phase 2: inline code spans and HTML/XML over the rest.
    mask_inline(bytes, &mut masked);

    let mut out = bytes.to_vec();
    for (byte, &hidden) in out.iter_mut().zip(&masked) {
        if hidden && *byte != b'\n' {
            *byte = b' ';
        }
    }
    // Masked regions start and end at ASCII delimiters, so every multi-byte
    // character is replaced whole and the result stays UTF-8.
    Cow::Owned(String::from_utf8_lossy(&out).into_owned())
}

/// Share of non-whitespace characters (UTF-16 weighted) that survive
/// [`mask_non_prose`]; 0 for blank text.
pub fn prose_fraction(text: &str) -> f64 {
    let masked = mask_non_prose(text);
    // `mask_non_prose` substitutes masked bytes with spaces, so a masked
    // multi-byte character fans out into several spaces and `masked.chars()` no
    // longer aligns with `text.char_indices()`; compare per character over byte
    // ranges instead.
    let masked_bytes = masked.as_bytes();
    let mut total = 0usize;
    let mut prose = 0usize;
    for (offset, c) in text.char_indices() {
        if is_js_space(c) {
            continue;
        }
        let units = c.len_utf16();
        total += units;
        let hidden = masked_bytes
            .get(offset..offset + c.len_utf8())
            .map_or(true, |slice| slice.iter().all(|&byte| byte == b' '));
        if !hidden {
            prose += units;
        }
    }
    if total == 0 {
        0.0
    } else {
        prose as f64 / total as f64
    }
}

/// Shape rule for "a human typed this": `min..=max` UTF-16 units, at most 25
/// lines of at most 600 units each, not a slash command, ≥ 60 % prose.
fn looks_typed(prompt: &str, max: usize) -> bool {
    let len = utf16_len(prompt);
    if !(8..=max).contains(&len) {
        return false;
    }
    let mut lines = 0usize;
    for line in prompt.split('\n') {
        lines += 1;
        if lines > 25 || utf16_len(line) > 600 {
            return false;
        }
    }
    if prompt.trim_start_matches(is_js_space).starts_with('/') {
        return false;
    }
    prose_fraction(prompt) >= 0.6
}

/// The eval's typed-like rule (`build-dataset.ts`): 8–1500 UTF-16 units, ≤ 25
/// lines, no line over 600, not a slash command, ≥ 60 % prose.
pub fn is_typed_like(prompt: &str) -> bool {
    looks_typed(prompt, 1500)
}

/// The paste filter for learned vocabulary: [`is_typed_like`] with a
/// 5000-unit cap, so long hand-written prompts still count.
pub fn is_learnable(prompt: &str) -> bool {
    looks_typed(prompt, 5000)
}

/// One completable prose word of a prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProseWord {
    /// Byte offset of the word in the prompt.
    pub start: usize,
    /// Byte offset just past the word.
    pub end: usize,
}

/// `[\p{L}\p{M}']+` matches of `line` as byte ranges.
fn word_spans(line: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut chars = line.char_indices().peekable();
    std::iter::from_fn(move || {
        let start = loop {
            let (at, c) = chars.next()?;
            if is_word_char(c) {
                break at;
            }
        };
        let mut end = line.len();
        while let Some(&(at, c)) = chars.peek() {
            if !is_word_char(c) {
                end = at;
                break;
            }
            chars.next();
        }
        Some((start, end))
    })
}

/// Characters a prose token may be wrapped in, or followed by.
pub const fn is_soft_wrap(c: char) -> bool {
    matches!(
        c,
        '(' | ')'
            | '"'
            | '*'
            | '\u{AB}'
            | '\u{BB}'
            | '\u{201C}'
            | '\u{201D}'
            | '\u{2018}'
            | '\u{2019}'
    )
}

/// Whether a word may start at byte `start` of `line`: anything else right
/// before it glues it into a path, a name or code.
pub fn may_precede_word(line: &str, start: usize) -> bool {
    line.get(..start)
        .and_then(|s| s.chars().next_back())
        .is_none_or(|c| {
            is_js_space(c) || is_soft_wrap(c) || matches!(c, '-' | '\u{2013}' | '\u{2014}')
        })
}

/// Whether a whitespace-delimited token is prose: no code characters, digits,
/// camelCase or dots between letters once its punctuation is set aside.
pub fn is_prose_token(token: &str) -> bool {
    let token = token
        .trim_start_matches(is_soft_wrap)
        .trim_end_matches(|c| is_soft_wrap(c) || matches!(c, ',' | '.' | ';' | ':' | '!' | '?'));
    let mut previous = ' ';
    let mut chars = token.chars().peekable();
    while let Some(c) = chars.next() {
        if CODEISH.contains(&c) || c.is_ascii_digit() {
            return false;
        }
        if previous.is_lowercase() && c.is_uppercase() {
            return false;
        }
        if c == '.' && is_letter(previous) && chars.peek().is_some_and(|&next| is_letter(next)) {
            return false;
        }
        previous = c;
    }
    true
}

/// The whitespace-delimited token around the byte range `start..end` of `line`.
pub fn token_around(line: &str, start: usize, end: usize) -> &str {
    let token_start = line
        .get(..start)
        .and_then(|s| {
            s.char_indices()
                .rev()
                .find(|&(_, c)| is_js_space(c))
                .map(|(at, c)| at + c.len_utf8())
        })
        .unwrap_or(0);
    let token_end = line
        .get(end..)
        .and_then(|s| s.find(is_js_space).map(|at| end + at))
        .unwrap_or(line.len());
    line.get(token_start..token_end).unwrap_or("")
}

/// Slash commands and arrows are not prose.
pub fn is_command_line(line: &str) -> bool {
    let line = line.trim_start_matches(is_js_space);
    line.starts_with('/') || line.starts_with("->") || line.starts_with("=>")
}

/// The word survives the mask, stands in a prose token, and its line is prose.
struct ProseWordInput<'a> {
    line: &'a str,
    masked_line: &'a str,
    start: usize,
    end: usize,
}

fn is_prose_word(input: ProseWordInput<'_>) -> bool {
    let ProseWordInput {
        line,
        masked_line,
        start,
        end,
    } = input;
    !masked_line.get(start..end).map_or(true, is_blank)
        && may_precede_word(line, start)
        && is_prose_token(token_around(line, start, end))
        && !is_command_line(line)
}

/// Every word of `prompt` the editor would offer completion for: line-level
/// prose gates, the whole-buffer prose mask, and the buffer/line caps.
pub fn prose_words(prompt: &str) -> Vec<ProseWord> {
    let mut out = Vec::new();
    if utf16_len(prompt) > MAX_BUFFER {
        return out;
    }
    let full_mask = mask_non_prose(prompt);
    let mut line_start = 0usize;
    for line in prompt.split('\n') {
        if utf16_len(line) <= MAX_LINE {
            let masked_line = mask_non_prose(line);
            for (start, end) in word_spans(line) {
                if !is_prose_word(ProseWordInput {
                    line,
                    masked_line: &masked_line,
                    start,
                    end,
                }) {
                    continue;
                }
                if full_mask
                    .get(line_start + start..line_start + end)
                    .map_or(true, is_blank)
                {
                    continue;
                }
                out.push(ProseWord {
                    start: line_start + start,
                    end: line_start + end,
                });
            }
        }
        line_start += line.len() + 1;
    }
    out
}
