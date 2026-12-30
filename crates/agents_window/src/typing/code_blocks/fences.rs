//! The fences of a prompt's text: where the cursor is among them, and what a key changes.

use std::ops::Range;

/// Edits of a text and the cursor after them.
#[derive(Debug, PartialEq)]
pub(super) struct Change {
    pub(super) edits: Vec<(Range<usize>, String)>,
    pub(super) cursor: usize,
}

#[derive(Clone, Copy)]
struct Fence<'a> {
    indent: usize,
    marker: u8,
    run: usize,
    info: &'a str,
}

impl<'a> Fence<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let trimmed = line.trim_start_matches(' ');
        let indent = line.len() - trimmed.len();
        let marker = *trimmed.as_bytes().first()?;
        if indent > 3 || !matches!(marker, b'`' | b'~') {
            return None;
        }
        let run = trimmed.bytes().take_while(|byte| *byte == marker).count();
        let info = trimmed.get(run..)?.trim();
        (run >= 3 && (marker == b'~' || !info.contains('`'))).then_some(Self {
            indent,
            marker,
            run,
            info,
        })
    }

    fn is_closed_by(&self, other: &Fence) -> bool {
        other.marker == self.marker && other.run >= self.run && other.info.is_empty()
    }

    fn repeated(&self, count: usize) -> String {
        std::iter::repeat_n(char::from(self.marker), count).collect()
    }
}

struct Lines<'a> {
    text: &'a str,
    ranges: Vec<Range<usize>>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut start = 0;
        let ranges = text
            .split('\n')
            .map(|line| {
                let range = start..start + line.len();
                start = range.end + 1;
                range
            })
            .collect();
        Self { text, ranges }
    }

    fn count(&self) -> usize {
        self.ranges.len()
    }

    fn range(&self, row: usize) -> Range<usize> {
        let end = self.text.len();
        self.ranges.get(row).cloned().unwrap_or(end..end)
    }

    fn line(&self, row: usize) -> &'a str {
        self.text.get(self.range(row)).unwrap_or_default()
    }

    fn row_at(&self, offset: usize) -> usize {
        self.ranges
            .partition_point(|range| range.start <= offset)
            .saturating_sub(1)
    }

    fn is_last(&self, row: usize) -> bool {
        row + 1 >= self.count()
    }
}

#[derive(Clone, Copy)]
struct Block<'a> {
    opening: usize,
    closing: Option<usize>,
    fence: Fence<'a>,
}

impl Block<'_> {
    fn is_code_row(&self, row: usize) -> bool {
        row > self.opening && self.closing != Some(row)
    }

    fn is_last_code_row(&self, lines: &Lines, row: usize) -> bool {
        match self.closing {
            Some(closing) => row + 1 == closing,
            None => lines.is_last(row),
        }
    }
}

/// The block that holds `row`, fences included.
fn block_at<'a>(lines: &Lines<'a>, row: usize) -> Option<Block<'a>> {
    let mut open: Option<Block> = None;
    for current in 0..lines.count() {
        let fence = Fence::parse(lines.line(current));
        match (&mut open, fence) {
            (Some(block), Some(fence)) if block.fence.is_closed_by(&fence) => {
                block.closing = Some(current);
                if current >= row {
                    break;
                }
                open = None;
            }
            (None, Some(fence)) if current <= row => {
                open = Some(Block {
                    opening: current,
                    closing: None,
                    fence,
                });
            }
            _ => {}
        }
    }
    open
}

/// Each block with code: the first word behind its fence, and where the code is.
pub(super) fn blocks(text: &str) -> Vec<(String, Range<usize>)> {
    let lines = Lines::new(text);
    let mut blocks = Vec::new();
    let mut open: Option<Block> = None;
    let mut take = |block: &Block, end: usize| {
        let language = block
            .fence
            .info
            .split_whitespace()
            .next()
            .unwrap_or_default();
        let start = lines.range(block.opening + 1).start;
        if start < end {
            blocks.push((language.to_string(), start..end));
        }
    };
    for row in 0..lines.count() {
        match (&open, Fence::parse(lines.line(row))) {
            (Some(block), Some(fence)) if block.fence.is_closed_by(&fence) => {
                take(block, lines.range(row).start);
                open = None;
            }
            (None, Some(fence)) => {
                open = Some(Block {
                    opening: row,
                    closing: None,
                    fence,
                });
            }
            _ => {}
        }
    }
    if let Some(block) = &open {
        take(block, text.len());
    }
    blocks
}

/// A fence typed behind other words of a line, which a block moves to a line of its own. Also
/// where it starts in the line.
fn fence_after_text(line: &str) -> Option<(usize, Fence<'_>)> {
    let word = line.rsplit([' ', '\t']).next()?;
    let start = line.len() - word.len();
    let before = line.get(..start)?.trim_end();
    let fence = Fence::parse(word)?;
    let is_language = fence
        .info
        .chars()
        .all(|character| character.is_alphanumeric() || "_+-.#".contains(character));
    let is_alone = !before.contains("```") && !before.contains("~~~");
    (!before.is_empty() && is_language && is_alone).then_some((start, fence))
}

/// What is written of a language: where, and the letters.
pub(super) type Language<'a> = Option<(Range<usize>, &'a str)>;

pub(super) enum Place<'a> {
    Outside,
    Code,
    ClosingFence,
    /// With the language when the cursor is at the end of the fence's line.
    OpeningFence(Language<'a>),
}

fn language_at<'a>(end: usize, line: &str, cursor: usize, fence: &Fence<'a>) -> Language<'a> {
    let is_one_word = !fence.info.contains(char::is_whitespace) && line.ends_with(fence.info);
    (cursor == end && is_one_word).then(|| (cursor - fence.info.len()..cursor, fence.info))
}

pub(super) fn place(text: &str, cursor: usize) -> Place<'_> {
    let lines = Lines::new(text);
    let row = lines.row_at(cursor);
    let line = lines.line(row);
    let end = lines.range(row).end;
    match block_at(&lines, row) {
        Some(block) if block.opening == row => {
            Place::OpeningFence(language_at(end, line, cursor, &block.fence))
        }
        Some(block) if block.closing == Some(row) => Place::ClosingFence,
        Some(_) => Place::Code,
        None => match fence_after_text(line) {
            Some((_, fence)) if cursor == end => {
                Place::OpeningFence(language_at(end, line, cursor, &fence))
            }
            _ => Place::Outside,
        },
    }
}

/// Whether a later line closes `fence`, opened in `row`. A fence with a language opens another
/// block, so it closes nothing and what follows it is not looked at.
fn is_closed_below(lines: &Lines, row: usize, fence: &Fence) -> bool {
    (row + 1..lines.count())
        .filter_map(|row| Fence::parse(lines.line(row)))
        .find(|other| other.marker == fence.marker && other.run >= fence.run)
        .is_some_and(|other| other.info.is_empty())
}

/// Where the words before a fence end and where the fence starts.
struct Behind {
    words_end: usize,
    fence_start: usize,
}

/// Puts the cursor into the empty line under the opening fence, and closes the block if
/// nothing does.
fn open_block(lines: &Lines, row: usize, fence: &Fence, behind: Option<Behind>) -> Change {
    let range = lines.range(row);
    let end = range.end;
    let indent = " ".repeat(fence.indent);
    let mut edits = Vec::new();
    let mut fence_end = end;
    if let Some(behind) = behind {
        let line_break = if behind.words_end == range.start {
            ""
        } else {
            "\n"
        };
        fence_end = end - (behind.fence_start - behind.words_end) + line_break.len();
        edits.push((behind.words_end..behind.fence_start, line_break.to_string()));
    }
    let cursor = fence_end + 1 + indent.len();
    if !is_closed_below(lines, row, fence) {
        let closing = fence.repeated(fence.run);
        edits.push((end..end, format!("\n{indent}\n{indent}{closing}")));
    } else if edits.is_empty() && lines.line(row + 1).trim().is_empty() {
        return Change {
            edits,
            cursor: lines.range(row + 1).end,
        };
    } else {
        edits.push((end..end, format!("\n{indent}")));
    }
    Change { edits, cursor }
}

/// Goes to the line under the block, which is made if it is not there.
fn leave(lines: &Lines, block: &Block) -> Change {
    let mut edits = Vec::new();
    let cursor = match block.closing {
        Some(closing) => {
            let end = lines.range(closing).end;
            if lines.is_last(closing) || !lines.line(closing + 1).is_empty() {
                edits.push((end..end, "\n".to_string()));
            }
            end + 1
        }
        None => {
            let end = lines.text.len();
            let closing = format!("\n{}\n", block.fence.repeated(block.fence.run));
            let cursor = end + closing.len();
            edits.push((end..end, closing));
            cursor
        }
    };
    Change { edits, cursor }
}

fn is_list_marker(words: &str) -> bool {
    let words = words.trim_start();
    matches!(words, "-" | "*" | "+")
        || words
            .strip_suffix(['.', ')'])
            .is_some_and(|number| number.parse::<u32>().is_ok())
}

/// The block that a new line at the cursor opens: after its opening fence, also one typed
/// behind other words.
pub(super) fn open_at(text: &str, selection: Range<usize>) -> Option<Change> {
    let cursor = selection.end;
    let lines = Lines::new(text);
    let row = lines.row_at(cursor);
    let line = lines.line(row);
    let range = lines.range(row);
    if !selection.is_empty() || cursor != range.end {
        return None;
    }
    if let Some(block) = block_at(&lines, row) {
        return (block.opening == row).then(|| open_block(&lines, row, &block.fence, None));
    }
    let (start, fence) = fence_after_text(line)?;
    let words = line.get(..start)?.trim_end();
    let words_end = if is_list_marker(words) {
        range.start
    } else {
        range.start + words.len()
    };
    let behind = Behind {
        words_end,
        fence_start: range.start + start,
    };
    Some(open_block(&lines, row, &fence, Some(behind)))
}

/// The closing fence that was added below, when the user has just typed one above it: the line
/// to remove, with the break before it.
pub(super) fn typed_over(text: &str, cursor: usize) -> Option<Range<usize>> {
    let lines = Lines::new(text);
    let row = lines.row_at(cursor);
    let range = lines.range(row);
    if cursor != range.end || !lines.is_last(row + 1) || lines.is_last(row) {
        return None;
    }
    // The typed fence may still have the indentation of the code above it.
    let typed = lines.line(row).trim_start();
    let unindented = format!(
        "{}{typed}{}",
        text.get(..range.start)?,
        text.get(range.end..)?
    );
    let block = block_at(&Lines::new(&unindented), row)?;
    let added = Fence::parse(lines.line(row + 1))?;
    let is_same =
        added.marker == block.fence.marker && added.run == block.fence.run && added.info.is_empty();
    (block.closing == Some(row) && is_same).then(|| range.end..lines.range(row + 1).end)
}

/// What Down does in the last line of a block with nothing under it.
pub(super) fn leave_downwards(text: &str, cursor: usize) -> Option<Change> {
    let lines = Lines::new(text);
    let row = lines.row_at(cursor);
    let block = block_at(&lines, row)?;
    let has_nothing_below = block.closing.is_none_or(|closing| lines.is_last(closing));
    (block.is_code_row(row) && block.is_last_code_row(&lines, row) && has_nothing_below)
        .then(|| leave(&lines, &block))
}

/// The fences of the block a paste goes into, which have to stay longer than any pasted one.
pub(super) struct OuterFences {
    opening: usize,
    closing: Option<usize>,
    more: String,
}

impl OuterFences {
    /// The edits that lengthen them in `text`, in which `added` lines were pasted between
    /// them, and where the cursor goes.
    pub(super) fn lengthen(&self, text: &str, added: usize, cursor: usize) -> Option<Change> {
        if self.more.is_empty() {
            return None;
        }
        let lines = Lines::new(text);
        let at = |row: usize| {
            let line = lines.line(row);
            let offset = lines.range(row).start + line.len() - line.trim_start_matches(' ').len();
            (offset..offset, self.more.clone())
        };
        let mut edits = vec![at(self.opening)];
        if let Some(closing) = self.closing {
            edits.push(at(closing + added));
        }
        Some(Change {
            edits,
            cursor: cursor + self.more.len(),
        })
    }
}

/// `None` when the cursor is in no block's code.
pub(super) fn paste(text: &str, selection: Range<usize>, pasted: &str) -> Option<OuterFences> {
    let lines = Lines::new(text);
    let row = lines.row_at(selection.end);
    let block = block_at(&lines, row).filter(|block| block.is_code_row(row))?;
    let longest = pasted
        .lines()
        .filter_map(Fence::parse)
        .filter(|fence| fence.marker == block.fence.marker && fence.run >= block.fence.run)
        .map(|fence| fence.run)
        .max();
    let more = longest.map_or(0, |longest| longest + 1 - block.fence.run);
    Some(OuterFences {
        opening: block.opening,
        closing: block.closing,
        more: block.fence.repeated(more),
    })
}
