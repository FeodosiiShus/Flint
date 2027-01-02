use std::io::{self, Read};

use aho_corasick::AhoCorasick;
use anyhow::Result;
use smol::future::yield_now;

use super::MatchPositionHint;

const DETECT_BLOCK_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub struct DetectBuffers {
    block: Vec<u8>,
    window: Vec<u8>,
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// How many blocks of [`DETECT_BLOCK_BYTES`] were allocated and cleared.
    pub static CLEARED_BLOCKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) async fn detect_single_line(
    search: &AhoCorasick,
    reader: &mut (dyn Read + Send),
    buffers: &mut DetectBuffers,
) -> Result<Option<MatchPositionHint>> {
    SingleLineRun::new(search, reader, buffers).run().await
}

struct SingleLineRun<'a> {
    search: &'a AhoCorasick,
    reader: &'a mut (dyn Read + Send),
    block: &'a mut Vec<u8>,
    window: TextSearchWindow<'a>,
    batch_size: usize,
    carry_len: usize,
}

enum SingleLineStep {
    Continue,
    Finished(Option<MatchPositionHint>),
}

impl<'a> SingleLineRun<'a> {
    fn new(
        search: &'a AhoCorasick,
        reader: &'a mut (dyn Read + Send),
        buffers: &'a mut DetectBuffers,
    ) -> Self {
        const BLOCK_BYTES: usize = DETECT_BLOCK_BYTES;
        let batch_size = search.max_pattern_len().max(BLOCK_BYTES);
        let carry_len = search.max_pattern_len().saturating_sub(1).max(3);
        let DetectBuffers {
            block,
            window: window_bytes,
        } = buffers;
        #[cfg(any(test, feature = "test-support"))]
        if block.is_empty() {
            CLEARED_BLOCKS.with(|count| count.set(count.get() + 1));
        }
        block.resize(BLOCK_BYTES, 0);
        window_bytes.clear();
        Self {
            search,
            reader,
            block,
            window: TextSearchWindow::new(window_bytes),
            batch_size,
            carry_len,
        }
    }

    async fn run(mut self) -> Result<Option<MatchPositionHint>> {
        loop {
            match self.step().await? {
                SingleLineStep::Continue => yield_now().await,
                SingleLineStep::Finished(result) => return Ok(result),
            }
        }
    }

    async fn step(&mut self) -> Result<SingleLineStep> {
        let Some(read_result) = self.read_into_window().await? else {
            return Ok(SingleLineStep::Continue);
        };
        self.process_read(read_result)
    }

    async fn read_into_window(&mut self) -> Result<Option<io::Result<usize>>> {
        let batch_end = self.batch_end();
        let limit = (batch_end - self.window.bytes.len()).min(DETECT_BLOCK_BYTES);
        let read_result = read_block(self.block, limit, self.reader)?;
        let read = match read_result {
            Ok(read) => read,
            Err(error) => return Ok(Some(Err(error))),
        };
        let Some(chunk) = self.block.get(..read) else {
            return Err(invalid_data());
        };
        self.window
            .extend(chunk, self.batch_size + self.carry_len)?;
        if self.read_short_of_batch(read, batch_end) {
            return Ok(None);
        }
        Ok(Some(Ok(read)))
    }

    fn process_read(&mut self, read_result: io::Result<usize>) -> Result<SingleLineStep> {
        let line_end = self.window.find_matching_line_end(self.search);
        self.window
            .validate_prefix(line_end, read_result.is_err())?;
        if line_end.is_some() {
            return Ok(SingleLineStep::Finished(self.window.first_match));
        }
        if read_result? == 0 {
            return self.finish_at_end_of_input();
        }
        self.window.retain_suffix(self.retained_suffix());
        Ok(SingleLineStep::Continue)
    }

    fn batch_end(&self) -> usize {
        self.window.batch_start
            + if self.window.first_match.is_some() {
                DETECT_BLOCK_BYTES
            } else {
                self.batch_size
            }
    }

    fn read_short_of_batch(&self, read: usize, batch_end: usize) -> bool {
        read > 0 && self.window.bytes.len() < batch_end
    }

    fn retained_suffix(&self) -> usize {
        if self.window.first_match.is_some() {
            3
        } else {
            self.carry_len
        }
    }

    fn finish_at_end_of_input(&self) -> Result<SingleLineStep> {
        if self.window.validated_len < self.window.bytes.len() {
            return Err(invalid_data());
        }
        Ok(SingleLineStep::Finished(self.window.first_match))
    }
}

fn read_block(
    block: &mut [u8],
    limit: usize,
    reader: &mut (dyn Read + Send),
) -> Result<io::Result<usize>> {
    let Some(read_buf) = block.get_mut(..limit) else {
        return Err(invalid_data());
    };
    loop {
        match reader.read(&mut *read_buf) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return Ok(result),
        }
    }
}

struct TextSearchWindow<'a> {
    bytes: &'a mut Vec<u8>,
    batch_start: usize,
    validated_len: usize,
    lines_before_window: usize,
    first_match: Option<MatchPositionHint>,
}

impl<'a> TextSearchWindow<'a> {
    fn new(bytes: &'a mut Vec<u8>) -> Self {
        Self {
            bytes,
            batch_start: 0,
            validated_len: 0,
            lines_before_window: 0,
            first_match: None,
        }
    }

    fn extend(&mut self, bytes: &[u8], max_capacity: usize) -> Result<()> {
        if self.bytes.len() + bytes.len() > self.bytes.capacity() {
            let capacity = self
                .bytes
                .capacity()
                .saturating_mul(2)
                .max(self.bytes.len() + bytes.len())
                .min(max_capacity);
            self.bytes.try_reserve_exact(capacity - self.bytes.len())?;
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn find_matching_line_end(&mut self, search: &AhoCorasick) -> Option<usize> {
        let start = if self.first_match.is_some() {
            self.batch_start
        } else {
            let found = search.find(self.bytes.as_slice())?;
            let prefix = self.bytes.get(..found.start()).unwrap_or(&[]);
            let line = self.lines_before_window + count_newlines(prefix);
            self.first_match = Some(MatchPositionHint::Line(
                u32::try_from(line).unwrap_or(u32::MAX),
            ));
            found.end()
        };
        self.bytes
            .get(start..)
            .unwrap_or(&[])
            .iter()
            .position(|&byte| byte == b'\n')
            .map(|offset| start + offset + 1)
    }

    fn validate_prefix(&mut self, line_end: Option<usize>, read_failed: bool) -> Result<()> {
        let validation_end = line_end.unwrap_or_else(|| {
            if read_failed {
                self.bytes
                    .iter()
                    .rposition(|&byte| byte == b'\n')
                    .map_or(self.validated_len, |offset| {
                        (offset + 1).max(self.validated_len)
                    })
            } else {
                self.bytes.len()
            }
        });
        let Some(validation_slice) = self.bytes.get(self.validated_len..validation_end) else {
            return Err(invalid_data());
        };
        self.validated_len += match std::str::from_utf8(validation_slice) {
            Err(error) if error.error_len().is_some() => return Err(invalid_data()),
            Err(error) => error.valid_up_to(),
            _ => validation_end - self.validated_len,
        };
        Ok(())
    }

    fn retain_suffix(&mut self, length: usize) {
        let consumed = self.bytes.len().saturating_sub(length);
        let prefix = self.bytes.get(..consumed).unwrap_or(&[]);
        self.lines_before_window += count_newlines(prefix);
        self.bytes.drain(..consumed);
        self.batch_start = self.bytes.len();
        self.validated_len -= consumed;
    }
}

pub(crate) async fn read_to_string(reader: &mut (dyn Read + Send)) -> Result<String> {
    const BLOCK_BYTES: usize = 64 * 1024;
    let mut bytes = Vec::new();
    loop {
        let bytes_read = (&mut *reader)
            .take(BLOCK_BYTES as u64)
            .read_to_end(&mut bytes)?;
        if bytes_read < BLOCK_BYTES {
            return String::from_utf8(bytes).map_err(|_| invalid_data());
        }
        yield_now().await;
    }
}

fn count_newlines(bytes: &[u8]) -> usize {
    // A block whose count fits into one byte is counted many bytes at a time.
    bytes
        .chunks(u8::MAX as usize)
        .map(|block| {
            let count: u8 = block.iter().map(|&byte| u8::from(byte == b'\n')).sum();
            usize::from(count)
        })
        .sum()
}

fn invalid_data() -> anyhow::Error {
    anyhow::Error::from(io::Error::from(io::ErrorKind::InvalidData))
}
