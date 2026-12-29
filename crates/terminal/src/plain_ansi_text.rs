use vte::ansi::{Handler, Processor, StdSyncHandler};

pub fn strip_ansi_text(input: &[u8]) -> String {
    let mut handler = PlainAnsiTextHandler::default();
    let mut processor = Processor::<StdSyncHandler>::default();
    processor.advance(&mut handler, input);
    handler.text
}

#[derive(Default)]
struct PlainAnsiTextHandler {
    text: String,
    line_start: usize,
    pending_carriage_return: bool,
}

impl PlainAnsiTextHandler {
    fn apply_pending_carriage_return(&mut self) {
        if self.pending_carriage_return {
            self.text.truncate(self.line_start);
            self.pending_carriage_return = false;
        }
    }
}

impl Handler for PlainAnsiTextHandler {
    fn input(&mut self, c: char) {
        self.apply_pending_carriage_return();
        self.text.push(c);
    }

    fn linefeed(&mut self) {
        self.pending_carriage_return = false;
        self.text.push('\n');
        self.line_start = self.text.len();
    }

    fn carriage_return(&mut self) {
        self.pending_carriage_return = true;
    }

    fn put_tab(&mut self, count: u16) {
        self.apply_pending_carriage_return();
        self.text.extend(std::iter::repeat_n('\t', count as usize));
    }
}
