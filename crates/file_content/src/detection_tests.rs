use super::*;
use futures_lite::future::block_on;
use std::io::{self, Read};

#[test]
fn files_with_a_known_magic_number_are_binary() {
    let headers: &[&[u8]] = &[
        b"%PDF-1.7 random bytes",
        b"GIF87a\x01\x00\x01\x00",
        b"GIF89a\x01\x00\x01\x00",
        b"IWAD\x00\x00",
        b"PWAD\x00\x00",
        b"PK\x03\x04\x14\x00",
        b"PK\x05\x06\x00\x00",
        b"PK\x07\x08\x00\x00",
        b"\x89PNG\r\n\x1a\n\x00\x00",
        b"\xFF\xD8\xFF\xE0",
        b"\xFF\xF2\x00\x00",
        b"\xFF\xFA\x00\x00",
        b"\x00\x00\x00\x0CJXL \r\n\x87\n",
        b"\x00\x00\x00\x0CjP  \x0D\x0A",
        b"\x00\x00\x01\x00\x01\x00",
        b"\x00\x00\x02\x00\x01\x00",
        b"\x00\x01\x00\x00\x00\x10",
        b"\x00asm\x01\x00\x00\x00",
        b"\x04\x22\x4D\x18\x60\x70",
        b"\x1A\x45\xDF\xA3\x80",
        b"7z\xBC\xAF\x27\x1C\x00\x04",
        b"8BPS\x00\x01",
        b"DDS |\x00\x00\x00\x7C",
        b"Kaydara FBX Binary  \x00\x1A",
        b"MSCF\x00\x00\x00\x00",
        b"OTTO\x00\x00",
        b"glTF\x01\x00\x00\x00",
        b"\x89HDF\r\n\x1a\n",
        b"\x95\x04\x12\xDE",
        b"\xDE\x12\x04\x95",
        b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
        b"Rar!\x1A\x07\x00",
        b"\xFD7zXZ\x00",
    ];
    for header in headers {
        // A whole analysis block, so that the NULs of a header alone don't make it binary.
        let mut bytes = header.to_vec();
        bytes.resize(FILE_ANALYSIS_BYTES, b'A');
        assert_eq!(
            analyze_byte_content(&bytes),
            ByteContent::Binary,
            "{header:?}"
        );
    }
}

#[test]
fn text_is_told_apart_from_binary_data() {
    use ByteContent::{Binary, Unknown, Utf16Be, Utf16Le};

    let mut many_del_bytes = vec![0x7F; 12];
    many_del_bytes.extend_from_slice(b"abcdef\0");
    many_del_bytes.extend_from_slice(&[b'A'; 40]);
    let mut many_control_bytes = many_del_bytes.clone();
    many_control_bytes[..12].fill(0x01);
    let mut nulls_after_the_analyzed_block = vec![b'a'; FILE_ANALYSIS_BYTES];
    nulls_after_the_analyzed_block.extend_from_slice(&[0; 200]);

    let cases: &[(&str, &[u8], ByteContent)] = &[
        ("empty", b"", Unknown),
        ("a single NUL", b"\0", Unknown),
        ("whitespace controls", b"a\tb\nc\rd\x0Ce", Unknown),
        (
            "magic number not at the start",
            b"aaaaaaaaaaaaaaaa\x04\x22\x4D\x18",
            Unknown,
        ),
        (
            "GGUF without version zeros",
            b"GGUF text file contents",
            Unknown,
        ),
        (
            "NULs after the analyzed block",
            &nulls_after_the_analyzed_block,
            Unknown,
        ),
        ("many DEL bytes", &many_del_bytes, Binary),
        ("many control bytes", &many_control_bytes, Binary),
        (
            "NULs without a length prefix brace",
            b"abc\0\0\0\0\0x",
            Binary,
        ),
        (
            "NULs at odd and even positions",
            b"\0\0a\0\0\0b\0\0\0c\0\0\0d\0",
            Binary,
        ),
        ("short UTF-16LE", b"H\0e\0l\0l\0o\0", Utf16Le),
        ("short UTF-16BE", b"\0H\0e\0l\0l\0o", Utf16Be),
        (
            "UTF-16LE with tabs and newlines",
            b"A\0\t\0B\0\n\0C\0\r\0D\0E\0F\0",
            Utf16Le,
        ),
        (
            "UTF-16BE with tabs and newlines",
            b"\0A\0\t\0B\0\n\0C\0\r\0D\0E\0F",
            Utf16Be,
        ),
        (
            "UTF-16LE accented letters",
            b"A\0\xE9\0B\0\xE8\0C\0D\0E\0F\0G\0",
            Utf16Le,
        ),
        (
            "UTF-16BE accented letters",
            b"\0A\0\xE9\0B\0\xE8\0C\0D\0E\0F\0G",
            Utf16Be,
        ),
        (
            "UTF-16LE surrogate pair",
            b"A\0\x3D\xD8\x00\xDEB\0C\0D\0E\0F\0G\0H\0",
            Utf16Le,
        ),
        (
            "UTF-16BE surrogate pair",
            b"\0A\xD8\x3D\xDE\x00\0B\0C\0D\0E\0F\0G\0H",
            Utf16Be,
        ),
        (
            "lone high surrogate",
            b"\x00\xD8A\0B\0C\0D\0E\0F\0G\0H\0",
            Binary,
        ),
        (
            "lone low surrogate",
            b"\xDC\x00\0A\0B\0C\0D\0E\0F\0G\0H",
            Binary,
        ),
        (
            "UTF-16LE control heavy",
            b"\x01\0\x02\0\x03\0\x04\0\x05\0\x06\0\x07\0\x08\0",
            Binary,
        ),
        (
            "UTF-16BE control heavy",
            b"\0\x01\0\x02\0\x03\0\x04\0\x05\0\x06\0\x07\0\x08",
            Binary,
        ),
        (
            "UTF-16LE punctuation heavy",
            b"!\0@\0#\0$\0%\0^\0&\0*\0",
            Binary,
        ),
        (
            "UTF-16BE punctuation heavy",
            b"\0!\0@\0#\0$\0%\0^\0&\0*",
            Binary,
        ),
    ];
    for (label, bytes, expected) in cases {
        assert_eq!(&analyze_byte_content(bytes), expected, "{label}");
    }
}

#[test]
fn a_magic_number_needs_the_bytes_that_follow_it() {
    assert!(!is_bitmap_header(b"BM\x00\x00\x00\x00\x01\x00\x00\x00"));
    assert!(is_bitmap_header(b"BM\x00\x00\x00\x00\x00\x00\x00\x00"));
    assert!(!is_gguf_header(b"GGUF\x00\x01\x00\x00"));
    assert!(is_gguf_header(b"GGUF\x00\x00\x00\x00"));
    assert!(!is_safetensors_header(b"abc\x00\x00\x00\x00\x00x"));
    assert!(is_safetensors_header(b"abc\x00\x00\x00\x00\x00{"));
}

#[test]
fn a_byte_order_mark_decides_the_encoding_before_the_content() {
    let cases: &[(&[u8], Option<&'static Encoding>)] = &[
        (b"\xEF\xBB\xBF", Some(UTF_8)),
        (b"\xFF\xFE", Some(UTF_16LE)),
        (b"\xFE\xFF", Some(UTF_16BE)),
        (b"\xEF\xBB\xBF%PDF-", Some(UTF_8)),
        (b"\xFF\xFE%PDF-", Some(UTF_16LE)),
        (b"\xEF\xBB", None),
    ];
    for (bytes, encoding) in cases {
        assert_eq!(
            decode_byte_header(bytes),
            (*encoding, ByteContent::Unknown),
            "{bytes:?}"
        );
    }
}

#[test]
fn encoding_writes_the_bytes_of_the_chosen_encoding() {
    let cases: &[(&str, &'static Encoding, bool, &[u8])] = &[
        ("", UTF_8, true, b"\xEF\xBB\xBF"),
        ("", UTF_16LE, true, b"\xFF\xFE"),
        ("", UTF_16BE, true, b"\xFE\xFF"),
        ("é😀", UTF_16LE, false, b"\xE9\x00\x3D\xD8\x00\xDE"),
        ("é😀", UTF_16BE, false, b"\x00\xE9\xD8\x3D\xDE\x00"),
        ("café", encoding_rs::WINDOWS_1252, true, b"caf\xE9"),
    ];
    for (text, encoding, has_bom, expected) in cases {
        assert_eq!(
            encode_text((*text).to_owned(), encoding, *has_bom).as_deref(),
            Ok(*expected),
            "{text:?} in {}, BOM: {has_bom}",
            encoding.name()
        );
    }
}

#[test]
fn decoding_text_without_a_byte_order_mark_finds_its_encoding() {
    let long_text = "this is a long enough utf-16 string for detection";
    for (text, encoding) in [
        ("", UTF_8),
        ("héllo 世界 😀", UTF_8),
        (long_text, UTF_16LE),
        (long_text, UTF_16BE),
    ] {
        let bytes = encode_text(text.to_owned(), encoding, false).unwrap();
        let decoded = decode_text(bytes).unwrap();
        assert_eq!(decoded.text, text, "{}", encoding.name());
        assert_eq!(decoded.encoding, encoding, "{text:?}");
        assert!(!decoded.has_bom, "{text:?}");
    }
}

/// Returns at most `chunk` bytes per call, after one interrupted call.
struct InterruptedReader<'a> {
    data: &'a [u8],
    chunk: usize,
    interrupted: bool,
}

impl<'a> InterruptedReader<'a> {
    fn new(data: &'a [u8], chunk: usize) -> Self {
        Self {
            data,
            chunk,
            interrupted: false,
        }
    }
}

impl Read for InterruptedReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !self.interrupted {
            self.interrupted = true;
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let count = self.data.len().min(buffer.len()).min(self.chunk);
        buffer[..count].copy_from_slice(&self.data[..count]);
        self.data = &self.data[count..];
        Ok(count)
    }
}

struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("boom"))
    }
}

#[test]
fn the_header_is_one_analysis_block_and_tells_whether_the_file_ended() {
    for (length, chunk, ended) in [
        (0, usize::MAX, true),
        (103, 5, true),
        (FILE_ANALYSIS_BYTES, usize::MAX, false),
        (FILE_ANALYSIS_BYTES + 100, usize::MAX, false),
    ] {
        let data = vec![b'y'; length];
        let mut reader = InterruptedReader::new(&data, chunk);
        let (header, eof) = read_byte_header(&mut reader).unwrap();
        assert_eq!(header, &data[..length.min(FILE_ANALYSIS_BYTES)], "{length}");
        assert_eq!(eof, ended, "{length}");
        assert_eq!(reader.data.len(), length - header.len(), "{length}");
    }
}

#[test]
fn the_streaming_decoder_fills_buffers_of_any_size() {
    let mut data = InterruptedReader::new("héllo".as_bytes(), usize::MAX);
    let mut reader = DecodingReader::new(&mut data, UTF_8);
    assert_eq!(reader.read(&mut []).unwrap(), 0);

    let mut output = Vec::new();
    let mut byte = [0];
    while reader.read(&mut byte).unwrap() == 1 {
        output.push(byte[0]);
    }
    assert_eq!(String::from_utf8(output).unwrap(), "héllo");
}

#[test]
fn read_errors_reach_the_caller() {
    let header = read_byte_header(&mut FailingReader).unwrap_err();
    assert_eq!(header.to_string(), "boom");

    let detection = block_on(detect_encoding(&mut FailingReader)).unwrap_err();
    assert_eq!(detection.to_string(), "boom");

    let decoding = DecodingReader::new(&mut FailingReader, UTF_8)
        .read_to_string(&mut String::new())
        .unwrap_err();
    assert_eq!(decoding.to_string(), "boom");
}

#[test]
fn long_utf8_text_is_detected_as_utf8() {
    let text = "héllo 世界 это тест ".repeat(20);
    let encoding = block_on(detect_encoding(&mut text.as_bytes())).unwrap();
    assert_eq!(encoding, UTF_8);
}
