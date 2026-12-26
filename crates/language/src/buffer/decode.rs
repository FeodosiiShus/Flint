use anyhow::Result;
use encoding_rs::Encoding;
use file_content::{ByteContent, DecodedText, decode_byte_header, decode_text};
use std::time::Duration;
use text::LineEnding;

use crate::Rope;

/// How long an open file has to stay empty before the editor shows it as empty. A command like
/// `format > file` empties the file first and writes to it later. Showing that would lose the
/// cursor, the scroll position and the folds.
const EMPTY_FILE_DELAY: Duration = Duration::from_secs(1);
/// The same for a file that ends in the middle of a line, because the program that writes it isn't
/// done yet.
const SHORTENED_FILE_DELAY: Duration = Duration::from_millis(250);

/// How long to wait for the rest of a file, if `new_text` is only the beginning of `old_text`.
/// Whole lines that are missing at the end were most likely removed on purpose.
pub(super) fn unfinished_write_delay(old_text: &Rope, new_text: &str) -> Option<Duration> {
    if old_text.is_empty() {
        return None;
    }
    if new_text.is_empty() {
        return Some(EMPTY_FILE_DELAY);
    }
    if new_text.ends_with(['\n', '\r']) {
        return None;
    }
    let mut new_text = new_text.to_owned();
    LineEnding::normalize(&mut new_text);
    let mut rest = new_text.as_str();
    for chunk in old_text.chunks() {
        if rest.len() < chunk.len() {
            return chunk.starts_with(rest).then_some(SHORTENED_FILE_DELAY);
        }
        rest = rest.strip_prefix(chunk)?;
    }
    None
}

pub(super) struct CurrentText {
    pub(super) rope: Rope,
    pub(super) encoding: &'static Encoding,
    pub(super) has_bom: bool,
}

/// Decodes a file that is reloaded: in `forced_encoding`, else in the current encoding, unless the
/// program that changed the file wrote it in another one.
pub(super) fn decode_changed_file(
    bytes: Vec<u8>,
    current: &CurrentText,
    forced_encoding: Option<&'static Encoding>,
) -> Result<DecodedText> {
    let (bom_encoding, byte_content) = decode_byte_header(&bytes);
    anyhow::ensure!(
        byte_content != ByteContent::Binary,
        "Binary files are not supported"
    );

    let is_utf_16 =
        |encoding| encoding == encoding_rs::UTF_16LE || encoding == encoding_rs::UTF_16BE;
    if let Some(encoding) = forced_encoding
        && encoding != encoding_rs::UTF_8
        && !is_utf_16(encoding)
    {
        let (text, _) = encoding.decode_without_bom_handling(&bytes);
        return Ok(DecodedText {
            text: text.into_owned(),
            encoding,
            has_bom: false,
        });
    }

    let target_encoding = forced_encoding.unwrap_or(current.encoding);
    let (text, encoding, had_errors) = target_encoding.decode(&bytes);
    let has_bom = bom_encoding == Some(encoding);
    if forced_encoding.is_none() && !has_bom && !bytes.is_empty() {
        let is_probably_utf_8 = || {
            std::str::from_utf8(&bytes).is_ok_and(|text| {
                if is_utf_16(encoding) {
                    !text.contains(|character: char| {
                        character.is_control() && !character.is_ascii_whitespace()
                    })
                } else {
                    encoding != encoding_rs::UTF_8 && !text.is_ascii()
                }
            })
        };
        let could_read_before = || {
            !current
                .rope
                .chars()
                .any(|character| character == char::REPLACEMENT_CHARACTER)
        };
        if current.has_bom || is_probably_utf_8() || (had_errors && could_read_before()) {
            return decode_text(bytes);
        }
    }
    Ok(DecodedText {
        text: text.into_owned(),
        encoding,
        has_bom,
    })
}
