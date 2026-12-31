use std::io::{self, Read};

use aho_corasick::AhoCorasick;
use anyhow::Result;
use smol::future::yield_now;

use super::MatchPositionHint;

const DETECT_BLOCK_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct DetectBuffers {
    block: Vec<u8>,
    window: Vec<u8>,
}

#[cfg(test)]
thread_local! {
    /// How many blocks of [`DETECT_BLOCK_BYTES`] were allocated and cleared.
    pub(crate) static CLEARED_BLOCKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) async fn detect_single_line(
    search: &AhoCorasick,
    reader: &mut (dyn Read + Send),
    buffers: &mut DetectBuffers,
) -> Result<Option<MatchPositionHint>> {
    const BLOCK_BYTES: usize = DETECT_BLOCK_BYTES;
    let batch_size = search.max_pattern_len().max(BLOCK_BYTES);
    let carry_len = search.max_pattern_len().saturating_sub(1).max(3);
    let DetectBuffers {
        block,
        window: window_bytes,
    } = buffers;
    #[cfg(test)]
    if block.is_empty() {
        CLEARED_BLOCKS.with(|count| count.set(count.get() + 1));
    }
    block.resize(BLOCK_BYTES, 0);
    window_bytes.clear();
    let mut window = TextSearchWindow::new(window_bytes);
    loop {
        let batch_end = window.batch_start
            + if window.first_match.is_some() {
                BLOCK_BYTES
            } else {
                batch_size
            };
        let limit = (batch_end - window.bytes.len()).min(BLOCK_BYTES);
        let Some(mut read_buf) = block.get_mut(..limit) else {
            return Err(invalid_data());
        };
        let read_result = match reader.read(&mut read_buf) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result,
        };
        if let std::result::Result::Ok(read) = read_result {
            let Some(chunk) = read_buf.get(..read) else {
                return Err(invalid_data());
            };
            window.extend(chunk, batch_size + carry_len)?;
            if read > 0 && window.bytes.len() < batch_end {
                yield_now().await;
                continue;
            }
        }
        let line_end = window.find_matching_line_end(search);
        window.validate_prefix(line_end, read_result.is_err())?;
        if line_end.is_some() {
            return Ok(window.first_match);
        }
        if read_result? == 0 {
            if window.validated_len < window.bytes.len() {
                return Err(invalid_data());
            }
            return Ok(window.first_match);
        }
        window.retain_suffix(if window.first_match.is_some() {
            3
        } else {
            carry_len
        });
        yield_now().await;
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
