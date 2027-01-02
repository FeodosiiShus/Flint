//! What a command's output reads like once a terminal has printed it: without colors, and with
//! every line as its last redraw left it.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use vte::{Params, Parser, Perform};

/// How far one movement of the cursor can go, which bounds the spaces it can add to a line.
const MAX_COLUMNS: usize = 256;

/// Text that arrives in pieces. An escape or a line may go on in the next piece.
#[derive(Default)]
pub struct PrintedText {
    text: String,
    /// Where the line that is printed now starts in `text`. The lines before it are done.
    line_start: usize,
    cursor: usize,
    /// Set from the first control character of a line to the line's end.
    parser: Option<Parser>,
}

impl PrintedText {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    pub fn current_line_len(&self) -> usize {
        self.text.len() - self.line_start
    }

    pub fn is_empty_state(&self) -> bool {
        self.text.is_empty() && self.parser.is_none()
    }

    /// The last `max_bytes` characters of the text, starting at a character boundary.
    pub fn last(&self, max_bytes: usize) -> &str {
        if self.text.len() <= max_bytes {
            return &self.text;
        }
        let mut start = self.text.len() - max_bytes;
        while !self.text.is_char_boundary(start) {
            start += 1;
        }
        &self.text[start..]
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.line_start = 0;
        self.cursor = 0;
        self.parser = None;
    }

    pub fn push(&mut self, piece: &str) {
        for line in piece.split_inclusive('\n') {
            let (line, ends) = match line.strip_suffix('\n') {
                Some(line) => (line, true),
                None => (line, false),
            };
            if self.parser.is_none() && self.cursor == self.text.len() && !has_controls(line) {
                self.text.push_str(line);
                self.cursor = self.text.len();
            } else {
                let mut parser = self.parser.take().unwrap_or_default();
                parser.advance(self, line.as_bytes());
                self.parser = Some(parser);
            }
            if ends {
                self.text.push('\n');
                self.line_start = self.text.len();
                self.cursor = self.text.len();
                // An escape that was cut off must not swallow the lines after it.
                self.parser = None;
            }
        }
    }

    /// Drops the start of a text that is longer than `max_bytes`.
    pub fn keep_last(&mut self, max_bytes: usize) {
        if self.text.len() <= max_bytes {
            return;
        }
        let mut start = self.text.len() - max_bytes;
        while !self.text.is_char_boundary(start) {
            start += 1;
        }
        self.text.drain(..start);
        self.line_start = self.line_start.saturating_sub(start);
        self.cursor = self.cursor.saturating_sub(start);
    }

    fn move_back(&mut self, columns: usize) {
        self.cursor = self.text[self.line_start..self.cursor]
            .char_indices()
            .rev()
            .take(columns)
            .last()
            .map_or(self.cursor, |(offset, _)| self.line_start + offset);
    }

    fn move_forward(&mut self, columns: usize) {
        for _ in 0..columns.min(MAX_COLUMNS) {
            match self.text[self.cursor..].chars().next() {
                Some(character) => self.cursor += character.len_utf8(),
                None => {
                    self.text.push(' ');
                    self.cursor = self.text.len();
                }
            }
        }
    }

    fn erase_line(&mut self, part: u16) {
        match part {
            0 => self.text.truncate(self.cursor),
            1 => {
                let erased = self.text[self.line_start..self.cursor].chars().count();
                self.text
                    .replace_range(self.line_start..self.cursor, &" ".repeat(erased));
                self.cursor = self.line_start + erased;
            }
            2 => {
                self.text.truncate(self.line_start);
                self.cursor = self.line_start;
            }
            _ => {}
        }
    }
}

impl Perform for PrintedText {
    fn print(&mut self, character: char) {
        if character == '\u{7f}' {
            return;
        }
        match self.text[self.cursor..].chars().next() {
            Some(printed_over) => self.text.replace_range(
                self.cursor..self.cursor + printed_over.len_utf8(),
                character.encode_utf8(&mut [0; 4]),
            ),
            None => self.text.push(character),
        }
        self.cursor += character.len_utf8();
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\r' => self.cursor = self.line_start,
            b'\x08' => self.move_back(1),
            b'\t' => self.print('\t'),
            // The parser takes these letters for 8-bit controls, which UTF-8 output doesn't use.
            0x80.. => self.print(char::from(byte)),
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _: bool, action: char) {
        if !intermediates.is_empty() {
            return;
        }
        let parameter = params
            .iter()
            .next()
            .and_then(|values| values.first())
            .copied()
            .unwrap_or_default();
        let columns = usize::from(parameter.max(1));
        match action {
            'C' => self.move_forward(columns),
            'D' => self.move_back(columns),
            'G' => {
                self.cursor = self.line_start;
                self.move_forward(columns - 1);
            }
            'K' => self.erase_line(parameter),
            'J' if parameter == 0 => self.erase_line(0),
            _ => {}
        }
    }
}

fn has_controls(text: &str) -> bool {
    text.bytes()
        .any(|byte| byte.is_ascii_control() && !matches!(byte, b'\n' | b'\t'))
}

/// `text` as a terminal leaves it, or `None` if it already reads that way.
pub fn printed(text: &str) -> Option<String> {
    has_controls(text).then(|| {
        let mut printed = PrintedText::default();
        printed.push(text);
        printed.text
    })
}
