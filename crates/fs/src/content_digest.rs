use std::io::{self, Read, Seek, SeekFrom};

use anyhow::Context as _;
use rope::Rope;
use text::LineEnding;
use xxhash_rust::xxh3::Xxh3Default;

/// Identifies the bytes of a file, to find out later whether another program changed them.
///
/// A modification time can't answer that: it changes when the content doesn't (`touch`,
/// switching branches back and forth) and stays the same for two quick writes on a file system
/// with coarse timestamps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentDigest {
    len: u64,
    hash: u128,
}

/// The form that is stored in the database.
impl std::fmt::Display for ContentDigest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{:032x}", self.len, self.hash)
    }
}

impl std::str::FromStr for ContentDigest {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> anyhow::Result<Self> {
        let (len, hash) = text
            .split_once(':')
            .with_context(|| format!("{text:?} is not a digest"))?;
        Ok(Self {
            len: len.parse()?,
            hash: u128::from_str_radix(hash, 16)?,
        })
    }
}

impl ContentDigest {
    pub fn of_bytes(bytes: &[u8]) -> Self {
        let mut hasher = ContentHasher::default();
        hasher.update(bytes);
        hasher.finish()
    }

    /// The digest of the bytes that [`crate::Fs::save`] writes for the same arguments.
    pub fn of_saved_text(text: &Rope, line_ending: LineEnding) -> Self {
        let mut hasher = ContentHasher::default();
        for chunk in text::chunks_with_line_ending(text, line_ending) {
            hasher.update(chunk.as_bytes());
        }
        hasher.finish()
    }

    pub fn of_reader(reader: &mut dyn Read) -> io::Result<Self> {
        let mut hasher = ContentHasher::default();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => return Ok(hasher.finish()),
                Ok(count) => hasher.update(&buffer[..count]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}

#[derive(Default)]
struct ContentHasher {
    len: u64,
    hasher: Xxh3Default,
}

impl ContentHasher {
    fn update(&mut self, bytes: &[u8]) {
        self.len += bytes.len() as u64;
        self.hasher.update(bytes);
    }

    fn finish(&self) -> ContentDigest {
        ContentDigest {
            len: self.len,
            hash: self.hasher.digest128(),
        }
    }
}

/// Computes the digest of a file while it is read, so that loading it doesn't read it twice.
pub struct DigestingReader<R> {
    reader: R,
    hasher: ContentHasher,
}

impl<R: Read + Seek> DigestingReader<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            hasher: ContentHasher::default(),
        }
    }

    /// The digest of everything read since the start of the file.
    pub fn digest(&self) -> ContentDigest {
        self.hasher.finish()
    }
}

impl<R: Read> Read for DigestingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(buffer)?;
        self.hasher.update(&buffer[..count]);
        Ok(count)
    }
}

impl<R: Seek> Seek for DigestingReader<R> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        if position != SeekFrom::Start(0) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "a file can only be read again from its start while its digest is computed",
            ));
        }
        let position = self.reader.seek(position)?;
        self.hasher = ContentHasher::default();
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_digest_does_not_depend_on_how_the_bytes_arrive() {
        let line = "a line that spans several chunks of a rope\n";
        let text = line.repeat(5_000);
        let digest = ContentDigest::of_bytes(text.as_bytes());
        assert_eq!(
            ContentDigest::of_saved_text(&Rope::from(text.as_str()), LineEnding::Unix),
            digest
        );
        assert_eq!(
            ContentDigest::of_reader(&mut text.as_bytes()).unwrap(),
            digest
        );
        assert_eq!(
            ContentDigest::of_saved_text(&Rope::from(text.as_str()), LineEnding::Windows),
            ContentDigest::of_bytes(text.replace('\n', "\r\n").as_bytes())
        );
        assert_ne!(
            ContentDigest::of_bytes(text.replace("several", "various").as_bytes()),
            digest
        );
    }

    #[test]
    fn test_reading_again_from_the_start_restarts_the_digest() {
        let mut reader = DigestingReader::new(io::Cursor::new(b"some content".to_vec()));
        reader.read_exact(&mut [0; 4]).unwrap();
        reader.rewind().unwrap();
        io::copy(&mut reader, &mut io::sink()).unwrap();
        assert_eq!(reader.digest(), ContentDigest::of_bytes(b"some content"));
        assert!(reader.seek(SeekFrom::Start(3)).is_err());
    }
}
