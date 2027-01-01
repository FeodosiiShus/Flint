//! Whether saving over a file on disk would lose nothing unseen, and
//! reading a file into a rope.

use std::{io::Seek as _, path::Path};

use anyhow::{Context as _, Result};
use encoding_rs::Encoding;
use file_content::{
    ByteContent, DecodingReader, decode_byte_header, detect_encoding, read_byte_header,
};
use fs::{ContentDigest, DigestingReader, Fs};
use text::{LineEnding, Rope};

use crate::streaming::stream_utf8_into_rope;

use crate::ExpectedFile;

/// Whether overwriting `abs_path` loses nothing that Flint has not seen.
pub(super) async fn can_overwrite(
    fs: &dyn Fs,
    abs_path: &Path,
    expected: Option<ExpectedFile>,
) -> Result<bool> {
    let Some(expected) = expected else {
        return Ok(true);
    };
    loop {
        let Some(metadata) = fs.metadata(abs_path).await? else {
            return Ok(expected.can_be_missing);
        };
        // Reading a pipe would wait for a writer.
        if metadata.is_fifo || expected.metadata == Some((metadata.mtime, metadata.len)) {
            return Ok(true);
        }
        let digest = match fs.open_sync(abs_path).await {
            Ok(mut file) => ContentDigest::of_reader(&mut *file)
                .with_context(|| format!("reading the file {abs_path:?} before saving it"))?,
            // The target of a symlink can be missing.
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(expected.can_be_missing);
            }
            Err(error) => {
                return Err(
                    error.context(format!("opening the file {abs_path:?} before saving it"))
                );
            }
        };
        if expected.digest != Some(digest) {
            return Ok(false);
        }
        // Reading a large file takes long enough for another program to write it meanwhile.
        let is_unchanged = fs.metadata(abs_path).await?.is_some_and(|current| {
            (current.inode, current.mtime, current.len)
                == (metadata.inode, metadata.mtime, metadata.len)
        });
        if is_unchanged {
            return Ok(true);
        }
    }
}

/// Reads and decodes a file straight into a [`Rope`].
/// The returned rope has already had its line endings normalized, the
/// [`LineEnding`] detected before normalizing is returned alongside it.
pub async fn decode_file_text_to_rope(
    fs: &dyn Fs,
    abs_path: &Path,
) -> Result<(Rope, LineEnding, &'static Encoding, bool, ContentDigest)> {
    let mut file = DigestingReader::new(
        fs.open_sync(abs_path)
            .await
            .with_context(|| format!("opening file {abs_path:?}"))?,
    );

    let (prefix, reached_eof) = read_byte_header(&mut file)
        .with_context(|| format!("reading bytes of the file {abs_path:?}"))?;
    let (bom_encoding, byte_content) = decode_byte_header(&prefix);
    anyhow::ensure!(
        byte_content != ByteContent::Binary,
        "Binary files are not supported"
    );

    if bom_encoding.is_none()
        && byte_content == ByteContent::Unknown
        && let Some((rope, line_ending)) =
            stream_utf8_into_rope(&mut file, prefix, reached_eof, abs_path, true).await?
    {
        return Ok((rope, line_ending, encoding_rs::UTF_8, false, file.digest()));
    }

    file.rewind()?;
    let encoding = match bom_encoding.or(byte_content.encoding()) {
        Some(encoding) => encoding,
        None => {
            let encoding = detect_encoding(&mut file).await?;
            file.rewind()?;
            encoding
        }
    };
    let mut reader = DecodingReader::new(&mut file, encoding);
    let (rope, line_ending) =
        stream_utf8_into_rope(&mut reader, Vec::new(), false, abs_path, false)
            .await?
            .with_context(|| format!("decoding the file {abs_path:?}"))?;
    let encoding = reader.encoding();
    Ok((
        rope,
        line_ending,
        encoding,
        bom_encoding.is_some(),
        file.digest(),
    ))
}
