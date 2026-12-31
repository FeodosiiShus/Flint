//! Streaming UTF-8 decoding of a file into a rope, with line endings normalized.

use anyhow::{Context as _, Result, anyhow};
use futures_lite::future::yield_now;
use std::{io::Read, path::Path};
use text::{LineEnding, Rope};

const STREAM_BLOCK_BYTES: usize = 1024 * 1024;

/// Streams a presumed-UTF-8 file into a [`Rope`], normalizing line endings as it
/// goes.
///
/// Returns `None` if the file turns out not to be plain UTF-8, in which case the
/// caller re-reads it and decodes it the slow way. `prefix` is the portion of
/// the file already consumed from `file` for encoding detection.
pub(super) async fn stream_utf8_into_rope(
    file: &mut (dyn Read + Send),
    prefix: Vec<u8>,
    reached_eof: bool,
    abs_path: &Path,
    reject_escape_sequences: bool,
) -> Result<Option<(Rope, LineEnding)>> {
    let mut rope = Rope::new();
    let mut line_ending = None;
    let mut scratch = String::new();
    let mut pending = prefix;
    let mut buf = vec![0u8; STREAM_BLOCK_BYTES];
    let mut eof = reached_eof;

    loop {
        // Fill a whole block before decoding, so that each `Rope::push` gets a
        // slice large enough to build its chunks in parallel.
        while !eof && pending.len() < STREAM_BLOCK_BYTES {
            let n = file
                .read(&mut buf)
                .with_context(|| format!("reading bytes of the file {abs_path:?}"))?;
            if n == 0 {
                eof = true;
            } else if let Some(chunk) = buf.get(..n) {
                pending.extend_from_slice(chunk);
            } else {
                return Err(anyhow!(
                    "reading {abs_path:?} returned {n} bytes for a {}-byte buffer",
                    buf.len()
                ));
            }
        }

        // Decode as much of `pending` as forms complete UTF-8.
        let valid_len = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            // A multi-byte character straddling the block boundary; the rest of
            // it arrives with the next block.
            Err(e) if e.error_len().is_none() && !eof => e.valid_up_to(),
            // Genuinely not UTF-8, or truncated at EOF: fall back.
            Err(_) => return Ok(None),
        };

        // Hold back a trailing carriage return until we know what follows it.
        let emit_len = if !eof && valid_len > 0 && pending.get(valid_len - 1) == Some(&b'\r') {
            valid_len - 1
        } else {
            valid_len
        };

        let Some(emit_bytes) = pending.get(..emit_len) else {
            return Ok(None);
        };
        let Ok(text) = std::str::from_utf8(emit_bytes) else {
            return Ok(None);
        };

        // ISO-2022-JP and friends are valid UTF-8 but carry escape sequences, so
        // they need the full-file encoding detector rather than this fast path.
        if reject_escape_sequences && text.contains('\x1b') {
            return Ok(None);
        }

        // `LineEnding::detect` looks at the first line only, which can span several blocks.
        if line_ending.is_none() && text.contains('\n') {
            line_ending = Some(LineEnding::detect(text));
        }

        push_normalized(&mut rope, text, &mut scratch);
        pending.drain(..emit_len);

        if eof {
            break;
        }

        yield_now().await;
    }

    // At EOF everything should have been consumed. Anything left over is a
    // truncated multi-byte sequence, which means this is not valid UTF-8.
    if !pending.is_empty() {
        return Ok(None);
    }

    Ok(Some((rope, line_ending.unwrap_or_default())))
}

/// Appends `text` to `rope`, rewriting CRLF and lone CR as LF, matching
/// [`LineEnding::normalize`]. `scratch` is reused across calls.
fn push_normalized(rope: &mut Rope, text: &str, scratch: &mut String) {
    if !text.contains('\r') {
        rope.push(text);
        return;
    }

    scratch.clear();
    scratch.reserve(text.len());
    // `split` yields the segments between carriage returns already sliced on
    // character boundaries; a `\n` right after a `\r` is part of the same
    // line ending, so it is dropped rather than written.
    let mut segments = text.split('\r');
    if let Some(first) = segments.next() {
        scratch.push_str(first);
    }
    for segment in segments {
        scratch.push('\n');
        if let Some(stripped) = segment.strip_prefix('\n') {
            scratch.push_str(stripped);
        } else {
            scratch.push_str(segment);
        }
    }
    rope.push(scratch);
}

#[cfg(test)]
mod tests {
    use super::{STREAM_BLOCK_BYTES, stream_utf8_into_rope};
    use futures::FutureExt as _;
    use std::path::Path;
    use text::LineEnding;

    /// Streams `bytes` the way `decode_file_text_to_rope` would, returning the
    /// decoded text and detected line ending, or `None` if the fast path bailed.
    async fn stream(bytes: &[u8]) -> Option<(String, LineEnding)> {
        let mut reader = std::io::Cursor::new(bytes.to_vec());
        stream_utf8_into_rope(&mut reader, Vec::new(), false, Path::new("test"), true)
            .await
            .unwrap()
            .map(|(rope, line_ending)| (rope.to_string(), line_ending))
    }

    #[test]
    fn test_stream_utf8_yields_between_blocks() {
        let mut reader = std::io::Cursor::new(vec![b'a'; STREAM_BLOCK_BYTES * 2]);

        assert!(
            stream_utf8_into_rope(&mut reader, Vec::new(), false, Path::new("test"), true)
                .now_or_never()
                .is_none()
        );
        assert_eq!(reader.position(), STREAM_BLOCK_BYTES as u64);
    }

    #[gpui::test]
    async fn test_stream_utf8_normalizes_line_endings() {
        let crlf = "one\r\ntwo\r\nthree\r\n".repeat(40);
        let (text, line_ending) = stream(crlf.as_bytes()).await.unwrap();
        assert_eq!(text, crlf.replace("\r\n", "\n"));
        assert_eq!(line_ending, LineEnding::Windows);

        let cr = "one\rtwo\rthree\r".repeat(40);
        assert_eq!(
            stream(cr.as_bytes()).await.unwrap().0,
            cr.replace('\r', "\n")
        );
    }

    #[gpui::test]
    async fn test_stream_utf8_block_boundaries() {
        // A carriage return landing on the last byte of a block, with and
        // without its newline arriving in the next one.
        for (suffix, expected) in [("\r\ntail\n", "\ntail\n"), ("\rtail", "\ntail")] {
            let filler = "a".repeat(STREAM_BLOCK_BYTES - 1);
            let source = format!("{filler}{suffix}");
            assert_eq!(
                stream(source.as_bytes()).await.unwrap().0,
                format!("{filler}{expected}"),
                "suffix = {suffix:?}"
            );
        }

        // Multi-byte characters straddling the boundary at every split point.
        for ch in ['\u{20ac}', '\u{1f600}'] {
            for split in 1..=ch.len_utf8() {
                let filler = "a".repeat(STREAM_BLOCK_BYTES - split);
                let source = format!("{filler}{ch}tail");
                assert_eq!(
                    stream(source.as_bytes()).await.unwrap().0,
                    source,
                    "ch = {ch:?}, split = {split}"
                );
            }
        }
    }

    #[gpui::test]
    async fn test_stream_utf8_handles_cyrillic_and_emoji_at_block_boundaries() {
        // Cyrillic and emoji at every split point around a block boundary, a
        // CRLF after them and a lone CR at the end of the file.
        for ch in ['\u{444}', '\u{1f600}'] {
            for split in 0..=ch.len_utf8() {
                let filler = "a".repeat(STREAM_BLOCK_BYTES - split);
                let source = format!("{filler}{ch}\r\n\u{444}\u{1f600}tail\r");
                let expected = format!("{filler}{ch}\n\u{444}\u{1f600}tail\n");
                assert_eq!(
                    stream(source.as_bytes()).await.unwrap().0,
                    expected,
                    "ch = {ch:?}, split = {split}"
                );
            }
        }
    }

    #[gpui::test]
    async fn test_stream_utf8_falls_back_on_non_utf8() {
        // Each of these must bail so the caller re-reads and decodes the slow
        // way, rather than silently mangling the file.
        assert_eq!(stream(b"hello \xff\xfeA").await, None, "invalid utf-8");
        assert_eq!(stream(b"hello \xe2\x82").await, None, "truncated at eof");
        assert_eq!(stream(b"plain \x1b$B text").await, None, "iso-2022 escape");
    }
}
