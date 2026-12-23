use super::*;
use std::io::{self, Read};

macro_rules! analyze_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(analyze_byte_content($input), $expected);
            }
        )*
    };
}

macro_rules! decode_header_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(decode_byte_header($input), $expected);
            }
        )*
    };
}

macro_rules! encode_cases {
    ($($name:ident: $text:expr, $encoding:expr, $bom:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    encode_text(String::from($text), $encoding, $bom).unwrap(),
                    $expected
                );
            }
        )*
    };
}

analyze_cases!(
    analyze_empty_is_unknown: &[] => ByteContent::Unknown,
    analyze_single_nul_is_unknown: &[0] => ByteContent::Unknown,
    analyze_single_ascii_is_unknown: b"A" => ByteContent::Unknown,
    analyze_single_non_ascii_is_unknown: &[0xFF] => ByteContent::Unknown,
    analyze_ascii_is_unknown: b"hello world" => ByteContent::Unknown,
    analyze_utf8_is_unknown: "héllo wörld".as_bytes() => ByteContent::Unknown,
    analyze_control_free_punctuation_is_unknown: b"{}[]()<>!@#$%^&*" => ByteContent::Unknown,
    analyze_tabs_newlines_carriage_returns_are_text: b"a\tb\nc\rd\x0Ce" => ByteContent::Unknown,
    analyze_del_byte_is_non_text_but_below_threshold: b"a\x7Fbcdefghijklmnop" => ByteContent::Unknown,
    analyze_below_eight_percent_controls_is_unknown: b"abcdefghijklmnopqrstuvwxyz0123456789\x01" => ByteContent::Unknown,
    analyze_pdf_header_is_binary: b"%PDF-1.7 random bytes" => ByteContent::Binary,
    analyze_gif87_header_is_binary: b"GIF87a\x01\x00\x01\x00" => ByteContent::Binary,
    analyze_gif89_header_is_binary: b"GIF89a\x01\x00\x01\x00" => ByteContent::Binary,
    analyze_id3_header_is_binary: b"ID3\x04\x00\x00" => ByteContent::Binary,
    analyze_iwad_header_is_binary: b"IWAD\x00\x00" => ByteContent::Binary,
    analyze_pwad_header_is_binary: b"PWAD\x00\x00" => ByteContent::Binary,
    analyze_ogg_header_is_binary: b"OggS\x00\x02" => ByteContent::Binary,
    analyze_zip_local_header_is_binary: b"PK\x03\x04\x14\x00" => ByteContent::Binary,
    analyze_zip_empty_header_is_binary: b"PK\x05\x06\x00\x00" => ByteContent::Binary,
    analyze_zip_spanning_header_is_binary: b"PK\x07\x08\x00\x00" => ByteContent::Binary,
    analyze_riff_header_is_binary: b"RIFF\x00\x00\x00\x00WAVE" => ByteContent::Binary,
    analyze_flac_header_is_binary: b"fLaC\x00\x00\x00" => ByteContent::Binary,
    analyze_png_header_is_binary: b"\x89PNG\r\n\x1a\n\x00\x00" => ByteContent::Binary,
    analyze_jpeg_header_is_binary: b"\xFF\xD8\xFF\xE0" => ByteContent::Binary,
    analyze_mp3_ff_function_is_binary: &[0xFF, 0xF2, 0x00, 0x00] => ByteContent::Binary,
    analyze_mp3_ff_f3_is_binary: &[0xFF, 0xF3, 0x00, 0x00] => ByteContent::Binary,
    analyze_mp3_ff_fa_is_binary: &[0xFF, 0xFA, 0x00, 0x00] => ByteContent::Binary,
    analyze_mp3_ff_fb_is_binary: &[0xFF, 0xFB, 0x00, 0x00] => ByteContent::Binary,
    analyze_jxl_header_is_binary: b"\x00\x00\x00\x0CJXL \r\n\x87\n" => ByteContent::Binary,
    analyze_jp2_header_is_binary: b"\x00\x00\x00\x0CjP  \x0D\x0A" => ByteContent::Binary,
    analyze_ico_header_is_binary: b"\x00\x00\x01\x00\x01\x00" => ByteContent::Binary,
    analyze_cur_header_is_binary: b"\x00\x00\x02\x00\x01\x00" => ByteContent::Binary,
    analyze_ttf_header_is_binary: b"\x00\x01\x00\x00\x00\x10" => ByteContent::Binary,
    analyze_wasm_header_is_binary: b"\x00asm\x01\x00\x00\x00" => ByteContent::Binary,
    analyze_lz4_header_is_binary: b"\x04\x22\x4D\x18\x60\x70" => ByteContent::Binary,
    analyze_matroska_header_is_binary: b"\x1A\x45\xDF\xA3\x80" => ByteContent::Binary,
    analyze_gzip_header_is_binary: b"\x1F\x8B\x08\x00\x00\x00" => ByteContent::Binary,
    analyze_7zip_header_is_binary: b"7z\xBC\xAF\x27\x1C\x00\x04" => ByteContent::Binary,
    analyze_psd_header_is_binary: b"8BPS\x00\x01" => ByteContent::Binary,
    analyze_dds_header_is_binary: b"DDS |\x00\x00\x00\x7C" => ByteContent::Binary,
    analyze_tiff_le_header_is_binary: b"II*\x00\x08\x00" => ByteContent::Binary,
    analyze_tiff_be_header_is_binary: b"MM\x00*\x00\x08" => ByteContent::Binary,
    analyze_fbx_header_is_binary: b"Kaydara FBX Binary  \x00\x1A" => ByteContent::Binary,
    analyze_cab_header_is_binary: b"MSCF\x00\x00\x00\x00" => ByteContent::Binary,
    analyze_otf_header_is_binary: b"OTTO\x00\x00" => ByteContent::Binary,
    analyze_gltf1_header_is_binary: b"glTF\x01\x00\x00\x00" => ByteContent::Binary,
    analyze_gltf2_header_is_binary: b"glTF\x02\x00\x00\x00" => ByteContent::Binary,
    analyze_elf_header_is_binary: b"\x7FELF\x02\x01\x01\x00" => ByteContent::Binary,
    analyze_hdf5_header_is_binary: b"\x89HDF\r\n\x1a\n" => ByteContent::Binary,
    analyze_numpy1_header_is_binary: b"\x93NUMPY\x01\x00" => ByteContent::Binary,
    analyze_numpy2_header_is_binary: b"\x93NUMPY\x02\x00" => ByteContent::Binary,
    analyze_numpy3_header_is_binary: b"\x93NUMPY\x03\x00" => ByteContent::Binary,
    analyze_mo_be_header_is_binary: b"\x95\x04\x12\xDE" => ByteContent::Binary,
    analyze_mo_le_header_is_binary: b"\xDE\x12\x04\x95" => ByteContent::Binary,
    analyze_pcap_be_header_is_binary: b"\xA1\xB2\xC3\xD4\x00\x02\x00\x04" => ByteContent::Binary,
    analyze_pcap_le_header_is_binary: b"\xD4\xC3\xB2\xA1\x02\x00\x04\x00" => ByteContent::Binary,
    analyze_ktx1_header_is_binary: b"\xABKTX 11\xBB\r\n\x1A\n" => ByteContent::Binary,
    analyze_ktx2_header_is_binary: b"\xABKTX 20\xBB\r\n\x1A\n" => ByteContent::Binary,
    analyze_ole2_header_is_binary: b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1" => ByteContent::Binary,
    analyze_bitmap_header_is_binary: b"BM\x36\x10\x0E\x00\x00\x00\x00\x00" => ByteContent::Binary,
    analyze_gguf_header_is_binary: b"GGUF\x03\x00\x00\x00" => ByteContent::Binary,
    analyze_gguf_without_version_zeros_is_unknown: b"GGUF text file contents" => ByteContent::Unknown,
    analyze_safetensors_header_is_binary: b"abc\x00\x00\x00\x00\x00{\"a\"" => ByteContent::Binary,
    analyze_safetensors_without_brace_is_unknown: b"abc\x00\x00\x00\x00\x00x" => ByteContent::Binary,
    analyze_lz4_suffix_pattern_not_header_is_unknown: b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\x28\xB5\x2F\xFD" => ByteContent::Unknown,
    analyze_utf16le_hello_is_utf16le: &[b'H',0,b'e',0,b'l',0,b'l',0,b'o',0] => ByteContent::Utf16Le,
    analyze_utf16be_hello_is_utf16be: &[0,b'H',0,b'e',0,b'l',0,b'l',0,b'o'] => ByteContent::Utf16Be,
    analyze_utf16le_long_ascii_is_utf16le: b"H\0e\0l\0l\0o\0 \0w\0o\0r\0l\0d\0!\0" => ByteContent::Utf16Le,
    analyze_utf16be_long_ascii_is_utf16be: b"\0H\0e\0l\0l\0o\0 \0w\0o\0r\0l\0d\0!" => ByteContent::Utf16Be,
    analyze_utf16le_digits_is_utf16le: &[b'1',0,b'2',0,b'3',0,b'4',0,b'5',0,b'6',0,b'7',0,b'8',0] => ByteContent::Utf16Le,
    analyze_utf16be_digits_is_utf16be: &[0,b'1',0,b'2',0,b'3',0,b'4',0,b'5',0,b'6',0,b'7',0,b'8'] => ByteContent::Utf16Be,
    analyze_utf16le_with_surrogate_pair_is_utf16le: &[b'A',0,0x3D,0xD8,0x00,0xDE,b'B',0,b'C',0,b'D',0,b'E',0,b'F',0,b'G',0,b'H',0] => ByteContent::Utf16Le,
    analyze_utf16be_with_surrogate_pair_is_utf16be: &[0,b'A',0xD8,0x3D,0xDE,0x00,0,b'B',0,b'C',0,b'D',0,b'E',0,b'F',0,b'G',0,b'H'] => ByteContent::Utf16Be,
    analyze_utf16le_lone_high_surrogate_is_binary: &[0x00,0xD8,b'A',0,b'B',0,b'C',0,b'D',0,b'E',0,b'F',0,b'G',0,b'H',0] => ByteContent::Binary,
    analyze_utf16be_lone_low_surrogate_is_binary: &[0xDC,0x00,0,b'A',0,b'B',0,b'C',0,b'D',0,b'E',0,b'F',0,b'G',0,b'H'] => ByteContent::Binary,
    analyze_utf16le_control_heavy_is_binary: &[0x01,0,0x02,0,0x03,0,0x04,0,0x05,0,0x06,0,0x07,0,0x08,0] => ByteContent::Binary,
    analyze_utf16be_control_heavy_is_binary: &[0,0x01,0,0x02,0,0x03,0,0x04,0,0x05,0,0x06,0,0x07,0,0x08] => ByteContent::Binary,
    analyze_utf16le_punctuation_heavy_is_binary: &[b'!',0,b'@',0,b'#',0,b'$',0,b'%',0,b'^',0,b'&',0,b'*',0] => ByteContent::Binary,
    analyze_utf16be_punctuation_heavy_is_binary: &[0,b'!',0,b'@',0,b'#',0,b'$',0,b'%',0,b'^',0,b'&',0,b'*'] => ByteContent::Binary,
    analyze_even_nulls_with_words_is_utf16be: &[0,b'a',0,b'b',0,b'c',0,b'd',0,b'e',0,b'f',0,b'g',0,b'h'] => ByteContent::Utf16Be,
    analyze_odd_and_even_nulls_is_binary: &[0,0,b'a',0,0,0,b'b',0,0,0,b'c',0,0,0,b'd',0] => ByteContent::Binary,
    analyze_utf16le_cyrillic_without_nulls_is_unknown: &[0x1F,0x04,0x40,0x04,0x38,0x04,0x32,0x04,0x35,0x04,0x42,0x04,0x20,0x04,0x3C,0x04] => ByteContent::Unknown,
    analyze_utf16be_cyrillic_without_nulls_is_unknown: &[0x04,0x1F,0x04,0x40,0x04,0x38,0x04,0x32,0x04,0x35,0x04,0x42,0x04,0x20,0x04,0x3C] => ByteContent::Unknown,
    analyze_utf16le_tab_newline_is_utf16le: &[b'A',0,b'\t',0,b'B',0,b'\n',0,b'C',0,b'\r',0,b'D',0,b'E',0,b'F',0] => ByteContent::Utf16Le,
    analyze_utf16be_tab_newline_is_utf16be: &[0,b'A',0,b'\t',0,b'B',0,b'\n',0,b'C',0,b'\r',0,b'D',0,b'E',0,b'F'] => ByteContent::Utf16Be,
    analyze_utf16le_non_ascii_latin_is_utf16le: &[b'A',0,0xE9,0,b'B',0,0xE8,0,b'C',0,b'D',0,b'E',0,b'F',0,b'G',0] => ByteContent::Utf16Le,
    analyze_utf16be_non_ascii_latin_is_utf16be: &[0,b'A',0x00,0xE9,0,b'B',0x00,0xE8,0,b'C',0,b'D',0,b'E',0,b'F',0,b'G'] => ByteContent::Utf16Be,
);

#[test]
fn analyze_long_utf16le_text_is_utf16le() {
    let mut bytes = Vec::new();
    while bytes.len() < FILE_ANALYSIS_BYTES {
        bytes.extend(
            "Hello UTF-16 world. "
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
    }
    bytes.truncate(FILE_ANALYSIS_BYTES);
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Utf16Le);
    assert_eq!(ByteContent::Utf16Le.encoding(), Some(UTF_16LE));
}

#[test]
fn analyze_long_utf16be_text_is_utf16be() {
    let mut bytes = Vec::new();
    while bytes.len() < FILE_ANALYSIS_BYTES {
        bytes.extend(
            "Hello UTF-16 world. "
                .encode_utf16()
                .flat_map(u16::to_be_bytes),
        );
    }
    bytes.truncate(FILE_ANALYSIS_BYTES);
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Utf16Be);
    assert_eq!(ByteContent::Utf16Be.encoding(), Some(UTF_16BE));
}

#[test]
fn analyze_binary_byte_content_has_no_encoding() {
    assert_eq!(ByteContent::Binary.encoding(), None);
    assert_eq!(ByteContent::Unknown.encoding(), None);
}

#[test]
fn analyze_only_first_analysis_block_is_considered() {
    let mut bytes = vec![b'a'; FILE_ANALYSIS_BYTES];
    bytes.extend_from_slice(b"\x00\x00\x00\x00\x00\x00\x00\x00");
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Unknown);
}

#[test]
fn analyze_nulls_after_analysis_block_do_not_make_binary() {
    let mut bytes = vec![b'a'; FILE_ANALYSIS_BYTES];
    bytes.extend((0..200).map(|_| 0u8));
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Unknown);
}

decode_header_cases!(
    decode_header_empty_is_unknown: &[] => (None, ByteContent::Unknown),
    decode_header_utf8_bom: b"\xEF\xBB\xBFhello" => (Some(UTF_8), ByteContent::Unknown),
    decode_header_utf16le_bom: b"\xFF\xFEh\x00" => (Some(UTF_16LE), ByteContent::Unknown),
    decode_header_utf16be_bom: b"\xFE\xFF\x00h" => (Some(UTF_16BE), ByteContent::Unknown),
    decode_header_utf8_bom_only: b"\xEF\xBB\xBF" => (Some(UTF_8), ByteContent::Unknown),
    decode_header_utf16le_bom_only: b"\xFF\xFE" => (Some(UTF_16LE), ByteContent::Unknown),
    decode_header_utf16be_bom_only: b"\xFE\xFF" => (Some(UTF_16BE), ByteContent::Unknown),
    decode_header_utf8_bom_before_binary: b"\xEF\xBB\xBF%PDF-" => (Some(UTF_8), ByteContent::Unknown),
    decode_header_utf16le_bom_before_binary: b"\xFF\xFE%PDF-" => (Some(UTF_16LE), ByteContent::Unknown),
    decode_header_pdf_is_binary: b"%PDF-1.4" => (None, ByteContent::Binary),
    decode_header_ascii_is_unknown: b"plain text" => (None, ByteContent::Unknown),
    decode_header_utf16le_no_bom: b"H\x00i\x00" => (None, ByteContent::Utf16Le),
    decode_header_utf16be_no_bom: b"\x00H\x00i" => (None, ByteContent::Utf16Be),
    decode_header_partial_bom_is_unknown: b"\xEF\xBB" => (None, ByteContent::Unknown),
);

encode_cases!(
    encode_utf8_empty_without_bom: "", UTF_8, false => Vec::<u8>::new(),
    encode_utf8_empty_with_bom: "", UTF_8, true => vec![0xEF, 0xBB, 0xBF],
    encode_utf8_ascii_without_bom: "abc", UTF_8, false => b"abc".to_vec(),
    encode_utf8_unicode_without_bom: "héllo", UTF_8, false => "héllo".as_bytes().to_vec(),
    encode_utf8_ascii_with_bom: "abc", UTF_8, true => vec![0xEF, 0xBB, 0xBF, b'a', b'b', b'c'],
    encode_utf8_unicode_with_bom: "é", UTF_8, true => vec![0xEF, 0xBB, 0xBF, 0xC3, 0xA9],
    encode_utf16le_empty_without_bom: "", UTF_16LE, false => Vec::<u8>::new(),
    encode_utf16le_empty_with_bom: "", UTF_16LE, true => vec![0xFF, 0xFE],
    encode_utf16le_ascii: "AB", UTF_16LE, false => vec![b'A', 0, b'B', 0],
    encode_utf16le_ascii_with_bom: "AB", UTF_16LE, true => vec![0xFF, 0xFE, b'A', 0, b'B', 0],
    encode_utf16le_accented: "é", UTF_16LE, false => vec![0xE9, 0x00],
    encode_utf16le_emoji_surrogate: "😀", UTF_16LE, false => vec![0x3D, 0xD8, 0x00, 0xDE],
    encode_utf16le_emoji_with_bom: "😀", UTF_16LE, true => vec![0xFF, 0xFE, 0x3D, 0xD8, 0x00, 0xDE],
    encode_utf16be_empty_without_bom: "", UTF_16BE, false => Vec::<u8>::new(),
    encode_utf16be_empty_with_bom: "", UTF_16BE, true => vec![0xFE, 0xFF],
    encode_utf16be_ascii: "AB", UTF_16BE, false => vec![0, b'A', 0, b'B'],
    encode_utf16be_ascii_with_bom: "AB", UTF_16BE, true => vec![0xFE, 0xFF, 0, b'A', 0, b'B'],
    encode_utf16be_accented: "é", UTF_16BE, false => vec![0x00, 0xE9],
    encode_utf16be_emoji_surrogate: "😀", UTF_16BE, false => vec![0xD8, 0x3D, 0xDE, 0x00],
    encode_utf16be_emoji_with_bom: "😀", UTF_16BE, true => vec![0xFE, 0xFF, 0xD8, 0x3D, 0xDE, 0x00],
    encode_windows1252_accented: "café", encoding_rs::WINDOWS_1252, false => vec![b'c', b'a', b'f', 0xE9],
    encode_windows1252_bom_flag_ignored: "café", encoding_rs::WINDOWS_1252, true => vec![b'c', b'a', b'f', 0xE9],
    encode_windows1251_cyrillic: "Привет", encoding_rs::WINDOWS_1251, false => vec![0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2],
    encode_gbk_chinese: "中文", encoding_rs::GBK, false => vec![0xD6, 0xD0, 0xCE, 0xC4],
    encode_shift_jis_japanese: "日本語", encoding_rs::SHIFT_JIS, false => vec![0x93, 0xFA, 0x96, 0x7B, 0x8C, 0xEA],
    encode_utf8_bom_flag_false_does_not_add_bom: "hello", UTF_8, false => b"hello".to_vec(),
);

fn roundtrip(text: &str, encoding: &'static Encoding, bom: bool) {
    let bytes = encode_text(text.to_string(), encoding, bom).unwrap();
    let decoded = decode_text(bytes.clone()).expect("encoded text decodes");
    assert_eq!(decoded.text, text);
    assert_eq!(decoded.has_bom, bom);
    assert_eq!(decoded.encoding, encoding);
    assert_eq!(
        encode_text(decoded.text, decoded.encoding, decoded.has_bom).unwrap(),
        bytes
    );
}

#[test]
fn roundtrip_utf8_ascii() {
    roundtrip("hello world", UTF_8, false);
}

#[test]
fn roundtrip_utf8_unicode() {
    roundtrip("héllo 世界 😀", UTF_8, false);
}

#[test]
fn roundtrip_utf8_with_bom() {
    roundtrip("hello world", UTF_8, true);
}

#[test]
fn roundtrip_utf8_unicode_with_bom() {
    roundtrip("héllo 世界 😀", UTF_8, true);
}

#[test]
fn roundtrip_utf16le_with_bom() {
    roundtrip("hello world", UTF_16LE, true);
}

#[test]
fn roundtrip_utf16be_with_bom() {
    roundtrip("hello world", UTF_16BE, true);
}

#[test]
fn roundtrip_utf16le_unicode_with_bom() {
    roundtrip("héllo 世界 😀", UTF_16LE, true);
}

#[test]
fn roundtrip_utf16be_unicode_with_bom() {
    roundtrip("héllo 世界 😀", UTF_16BE, true);
}

#[test]
fn roundtrip_utf16le_without_bom_long_ascii() {
    roundtrip(
        "hello world, this is a long enough utf-16 string.",
        UTF_16LE,
        false,
    );
}

#[test]
fn roundtrip_utf16be_without_bom_long_ascii() {
    roundtrip(
        "hello world, this is a long enough utf-16 string.",
        UTF_16BE,
        false,
    );
}

#[test]
fn decode_text_empty_is_utf8() {
    let decoded = decode_text(Vec::new()).expect("empty decodes");
    assert_eq!(decoded.text, "");
    assert_eq!(decoded.encoding, UTF_8);
    assert!(!decoded.has_bom);
}

#[test]
fn decode_text_plain_ascii_is_utf8() {
    let decoded = decode_text(b"plain ascii\n".to_vec()).expect("ascii decodes");
    assert_eq!(decoded.text, "plain ascii\n");
    assert_eq!(decoded.encoding, UTF_8);
    assert!(!decoded.has_bom);
}

#[test]
fn decode_text_utf8_multilingual_is_utf8() {
    let text = "héllo 世界 😀";
    let decoded = decode_text(text.as_bytes().to_vec()).expect("utf8 decodes");
    assert_eq!(decoded.text, text);
    assert_eq!(decoded.encoding, UTF_8);
    assert!(!decoded.has_bom);
}

#[test]
fn decode_text_utf8_bom_strips_bom() {
    let decoded = decode_text(b"\xEF\xBB\xBFhello".to_vec()).expect("bom decodes");
    assert_eq!(decoded.text, "hello");
    assert_eq!(decoded.encoding, UTF_8);
    assert!(decoded.has_bom);
}

#[test]
fn decode_text_utf16le_bom_decodes() {
    let bytes = encode_text("hello".to_string(), UTF_16LE, true).unwrap();
    let decoded = decode_text(bytes).expect("utf16le decodes");
    assert_eq!(decoded.text, "hello");
    assert_eq!(decoded.encoding, UTF_16LE);
    assert!(decoded.has_bom);
}

#[test]
fn decode_text_utf16be_bom_decodes() {
    let bytes = encode_text("hello".to_string(), UTF_16BE, true).unwrap();
    let decoded = decode_text(bytes).expect("utf16be decodes");
    assert_eq!(decoded.text, "hello");
    assert_eq!(decoded.encoding, UTF_16BE);
    assert!(decoded.has_bom);
}

#[test]
fn decode_text_utf16le_without_bom_detected() {
    let bytes = encode_text(
        "this is a long enough utf-16 string for detection".to_string(),
        UTF_16LE,
        false,
    )
    .unwrap();
    let decoded = decode_text(bytes).expect("utf16le decodes");
    assert_eq!(
        decoded.text,
        "this is a long enough utf-16 string for detection"
    );
    assert_eq!(decoded.encoding, UTF_16LE);
    assert!(!decoded.has_bom);
}

#[test]
fn decode_text_utf16be_without_bom_detected() {
    let bytes = encode_text(
        "this is a long enough utf-16 string for detection".to_string(),
        UTF_16BE,
        false,
    )
    .unwrap();
    let decoded = decode_text(bytes).expect("utf16be decodes");
    assert_eq!(
        decoded.text,
        "this is a long enough utf-16 string for detection"
    );
    assert_eq!(decoded.encoding, UTF_16BE);
    assert!(!decoded.has_bom);
}

#[test]
fn decode_text_pdf_is_rejected() {
    let error = decode_text(b"%PDF-1.7".to_vec())
        .err()
        .expect("pdf rejected");
    assert_eq!(
        error.to_string(),
        "Binary files cannot be decoded into text"
    );
}

#[test]
fn decode_text_png_is_rejected() {
    let error = decode_text(b"\x89PNG\r\n\x1a\n".to_vec())
        .err()
        .expect("png rejected");
    assert_eq!(
        error.to_string(),
        "Binary files cannot be decoded into text"
    );
}

#[test]
fn decode_text_gzip_is_rejected() {
    let error = decode_text(b"\x1F\x8B\x08\x00".to_vec())
        .err()
        .expect("gzip rejected");
    assert_eq!(
        error.to_string(),
        "Binary files cannot be decoded into text"
    );
}

#[test]
fn read_header_empty_reader_marks_eof() {
    let mut reader = io::Cursor::new(Vec::<u8>::new());
    let (header, eof) = read_byte_header(&mut reader).unwrap();
    assert!(header.is_empty());
    assert!(eof);
}

#[test]
fn read_header_short_reader_marks_eof() {
    let mut reader = io::Cursor::new(b"abc".to_vec());
    let (header, eof) = read_byte_header(&mut reader).unwrap();
    assert_eq!(header, b"abc");
    assert!(eof);
}

#[test]
fn read_header_exact_block_does_not_mark_eof() {
    let mut reader = io::Cursor::new(vec![b'x'; FILE_ANALYSIS_BYTES]);
    let (header, eof) = read_byte_header(&mut reader).unwrap();
    assert_eq!(header.len(), FILE_ANALYSIS_BYTES);
    assert!(!eof);
}

#[test]
fn read_header_truncates_long_input() {
    let mut reader = io::Cursor::new(vec![b'y'; FILE_ANALYSIS_BYTES + 100]);
    let (header, eof) = read_byte_header(&mut reader).unwrap();
    assert_eq!(header.len(), FILE_ANALYSIS_BYTES);
    assert!(header.iter().all(|b| *b == b'y'));
    assert!(!eof);
    assert_eq!(reader.position(), FILE_ANALYSIS_BYTES as u64);
}

struct ShortReads<'a> {
    data: &'a [u8],
    chunk: usize,
}

impl Read for ShortReads<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.data.is_empty() {
            return Ok(0);
        }
        let count = self.data.len().min(buffer.len()).min(self.chunk);
        buffer[..count].copy_from_slice(&self.data[..count]);
        self.data = &self.data[count..];
        Ok(count)
    }
}

struct InterruptOnce<'a> {
    data: &'a [u8],
    interrupted: bool,
}

impl Read for InterruptOnce<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !self.interrupted {
            self.interrupted = true;
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        if self.data.is_empty() {
            return Ok(0);
        }
        let count = self.data.len().min(buffer.len());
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
fn read_header_handles_single_byte_chunks() {
    let data = b"hello world";
    let mut reader = ShortReads { data, chunk: 1 };
    let (header, eof) = read_byte_header(&mut reader).unwrap();
    assert_eq!(header, data);
    assert!(eof);
}

#[test]
fn read_header_handles_five_byte_chunks() {
    let data = vec![b'z'; 103];
    let mut reader = ShortReads {
        data: &data,
        chunk: 5,
    };
    let (header, eof) = read_byte_header(&mut reader).unwrap();
    assert_eq!(header, data);
    assert!(eof);
}

#[test]
fn read_header_retries_after_interrupt() {
    let data = b"after interrupt";
    let mut reader = InterruptOnce {
        data,
        interrupted: false,
    };
    let (header, eof) = read_byte_header(&mut reader).unwrap();
    assert_eq!(header, data);
    assert!(eof);
}

#[test]
fn read_header_propagates_error() {
    let error = read_byte_header(&mut FailingReader).unwrap_err();
    assert_eq!(error.to_string(), "boom");
}

#[test]
fn decoding_reader_preserves_encoding_accessor() {
    let mut data = io::Cursor::new(b"hello".to_vec());
    let reader = DecodingReader::new(&mut data, UTF_8);
    assert_eq!(reader.encoding(), UTF_8);
}

#[test]
fn decoding_reader_utf8_reads_text() {
    let mut data = io::Cursor::new("héllo 世界".as_bytes().to_vec());
    let mut reader = DecodingReader::new(&mut data, UTF_8);
    let mut output = String::new();
    reader.read_to_string(&mut output).unwrap();
    assert_eq!(output, "héllo 世界");
}

#[test]
fn decoding_reader_empty_input_returns_zero() {
    let mut data = io::Cursor::new(Vec::new());
    let mut reader = DecodingReader::new(&mut data, UTF_8);
    let mut buffer = [0u8; 8];
    assert_eq!(reader.read(&mut buffer).unwrap(), 0);
}

#[test]
fn decoding_reader_empty_output_buffer_returns_zero() {
    let mut data = io::Cursor::new(b"hello".to_vec());
    let mut reader = DecodingReader::new(&mut data, UTF_8);
    let mut buffer = [];
    assert_eq!(reader.read(&mut buffer).unwrap(), 0);
}

#[test]
fn decoding_reader_handles_one_byte_target_buffers() {
    let mut data = io::Cursor::new("héllo".as_bytes().to_vec());
    let mut reader = DecodingReader::new(&mut data, UTF_8);
    let mut output = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let read = reader.read(&mut byte).unwrap();
        if read == 0 {
            break;
        }
        output.extend_from_slice(&byte[..read]);
    }
    assert_eq!(String::from_utf8(output).unwrap(), "héllo");
}

#[test]
fn decoding_reader_windows1252_decodes() {
    let bytes = encode_text("café déjà".to_string(), encoding_rs::WINDOWS_1252, false).unwrap();
    let mut data = io::Cursor::new(bytes);
    let mut reader = DecodingReader::new(&mut data, encoding_rs::WINDOWS_1252);
    let mut output = String::new();
    reader.read_to_string(&mut output).unwrap();
    assert_eq!(output, "café déjà");
    assert_eq!(reader.encoding(), encoding_rs::WINDOWS_1252);
}

#[test]
fn decoding_reader_utf16le_decodes() {
    let bytes = encode_text("hello".to_string(), UTF_16LE, false).unwrap();
    let mut data = io::Cursor::new(bytes);
    let mut reader = DecodingReader::new(&mut data, UTF_16LE);
    let mut output = String::new();
    reader.read_to_string(&mut output).unwrap();
    assert_eq!(output, "hello");
}

#[test]
fn decoding_reader_retries_after_interrupt() {
    struct InterruptingCursor {
        cursor: io::Cursor<Vec<u8>>,
        interrupted: bool,
    }
    impl Read for InterruptingCursor {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            self.cursor.read(buffer)
        }
    }
    let mut data = InterruptingCursor {
        cursor: io::Cursor::new(b"hello".to_vec()),
        interrupted: false,
    };
    let mut reader = DecodingReader::new(&mut data, UTF_8);
    let mut output = String::new();
    reader.read_to_string(&mut output).unwrap();
    assert_eq!(output, "hello");
}

#[test]
fn decoding_reader_propagates_io_error() {
    let mut data = FailingReader;
    let mut reader = DecodingReader::new(&mut data, UTF_8);
    let mut output = String::new();
    let error = reader.read_to_string(&mut output).unwrap_err();
    assert_eq!(error.to_string(), "boom");
}

#[test]
fn detect_encoding_ascii_decodes_to_original_text() {
    let input = b"hello world\n".repeat(20);
    let mut data = io::Cursor::new(input.clone());
    let encoding = futures_lite::future::block_on(detect_encoding(&mut data)).unwrap();
    let decoded = encoding.decode(&input).0.into_owned();
    assert_eq!(decoded, String::from_utf8(input).unwrap());
}

#[test]
fn detect_encoding_long_utf8_is_utf8() {
    let input = "éééééééééééééééééééé".as_bytes().repeat(100);
    let mut data = io::Cursor::new(input);
    let encoding = futures_lite::future::block_on(detect_encoding(&mut data)).unwrap();
    assert_eq!(encoding, UTF_8);
}

#[test]
fn detect_encoding_utf8_multilingual_is_utf8() {
    let mut data = io::Cursor::new("héllo 世界 это тест ".repeat(20).into_bytes());
    let encoding = futures_lite::future::block_on(detect_encoding(&mut data)).unwrap();
    assert_eq!(encoding, UTF_8);
}

#[test]
fn detect_encoding_windows1252_sample() {
    let text = "“NUMPY is useful for array processing.”\n".repeat(5);
    let (bytes, _, _) = encoding_rs::WINDOWS_1252.encode(&text);
    let mut data = io::Cursor::new(bytes.into_owned());
    let encoding = futures_lite::future::block_on(detect_encoding(&mut data)).unwrap();
    assert_eq!(encoding, encoding_rs::WINDOWS_1252);
}

#[test]
fn detect_encoding_propagates_error() {
    let mut data = FailingReader;
    let error = futures_lite::future::block_on(detect_encoding(&mut data)).unwrap_err();
    assert_eq!(error.to_string(), "boom");
}

#[test]
fn decode_block_replaces_invalid_utf8_with_replacement_character() {
    let mut decoder = UTF_8.new_decoder();
    let mut output = Vec::new();
    decode_block(&mut decoder, &[0xFF, b'a'], true, &mut output).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "\u{FFFD}a");
}

#[test]
fn analyze_many_del_bytes_become_binary() {
    let mut bytes = vec![0x7F; 12];
    bytes.extend_from_slice(b"abcdef");
    bytes.push(0);
    bytes.extend_from_slice(&[b'A'; 40]);
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Binary);
}

#[test]
fn analyze_many_control_bytes_become_binary() {
    let mut bytes = vec![0x01; 12];
    bytes.extend_from_slice(b"abcdef");
    bytes.push(0);
    bytes.extend_from_slice(&[b'A'; 40]);
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Binary);
}

#[test]
fn analyze_rar_header_is_binary() {
    let mut bytes = b"Rar!\x1A\x07\x00".to_vec();
    bytes.resize(64, b'A');
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Binary);
}

#[test]
fn analyze_sqlite_header_is_binary() {
    let mut bytes = b"SQLite format 3\x00".to_vec();
    bytes.resize(64, b'A');
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Binary);
}

#[test]
fn analyze_xz_header_is_binary() {
    let mut bytes = b"\xFD7zXZ\x00".to_vec();
    bytes.resize(64, b'A');
    assert_eq!(analyze_byte_content(&bytes), ByteContent::Binary);
}

#[test]
fn decoded_block_utf8_content_is_exact() {
    let mut decoder = UTF_8.new_decoder();
    let mut output = Vec::new();
    decode_block(&mut decoder, "abc".as_bytes(), true, &mut output).unwrap();
    assert_eq!(output, b"abc");
}

#[test]
fn read_byte_header_and_decode_byte_header_agree_on_pdf() {
    let mut reader = io::Cursor::new(b"%PDF-1.7".to_vec());
    let (header, _) = read_byte_header(&mut reader).unwrap();
    assert_eq!(decode_byte_header(&header), (None, ByteContent::Binary));
}

#[test]
fn read_byte_header_and_decode_byte_header_agree_on_utf8_bom() {
    let mut reader = io::Cursor::new(b"\xEF\xBB\xBFhello".to_vec());
    let (header, _) = read_byte_header(&mut reader).unwrap();
    assert_eq!(
        decode_byte_header(&header),
        (Some(UTF_8), ByteContent::Unknown)
    );
}

#[test]
fn encode_text_utf8_without_bom_returns_original_bytes() {
    let text = "αβγ".to_string();
    let expected = text.as_bytes().to_vec();
    assert_eq!(encode_text(text, UTF_8, false).unwrap(), expected);
}

#[test]
fn encode_text_utf16le_roundtrips_all_bmp_ranges() {
    let text = "\u{0000}\u{007F}\u{0080}\u{07FF}\u{0800}\u{FFFF}";
    let bytes = encode_text(text.to_string(), UTF_16LE, false).unwrap();
    assert_eq!(bytes.len(), text.encode_utf16().count() * 2);
    let (decoded, _, _) = UTF_16LE.decode(&bytes);
    assert_eq!(decoded, text);
}

#[test]
fn encode_text_utf16be_roundtrips_all_bmp_ranges() {
    let text = "\u{0000}\u{007F}\u{0080}\u{07FF}\u{0800}\u{FFFF}";
    let bytes = encode_text(text.to_string(), UTF_16BE, false).unwrap();
    assert_eq!(bytes.len(), text.encode_utf16().count() * 2);
    let (decoded, _, _) = UTF_16BE.decode(&bytes);
    assert_eq!(decoded, text);
}

#[test]
fn encode_text_utf16_surrogate_pair_is_four_bytes() {
    let bytes = encode_text("😀".to_string(), UTF_16LE, false).unwrap();
    assert_eq!(bytes.len(), 4);
}

#[test]
fn has_binary_header_empty_slice_is_false() {
    assert!(!has_binary_header(&[], KNOWN_BINARY_HEADERS));
    assert!(!has_binary_header(&[], ADDITIONAL_BINARY_HEADERS));
}

#[test]
fn has_binary_header_partial_pdf_is_false() {
    assert!(!has_binary_header(b"%PD", KNOWN_BINARY_HEADERS));
}

#[test]
fn bitmap_header_requires_zero_bytes() {
    assert!(!is_bitmap_header(b"BM\x00\x00\x00\x00\x01\x00\x00\x00"));
    assert!(is_bitmap_header(b"BM\x00\x00\x00\x00\x00\x00\x00\x00"));
}

#[test]
fn gguf_header_requires_version_zeros() {
    assert!(!is_gguf_header(b"GGUF\x00\x01\x00\x00"));
    assert!(is_gguf_header(b"GGUF\x00\x00\x00\x00"));
}

#[test]
fn safetensors_header_requires_brace() {
    assert!(!is_safetensors_header(b"abc\x00\x00\x00\x00\x00x"));
    assert!(is_safetensors_header(b"abc\x00\x00\x00\x00\x00{"));
}

#[test]
fn read_u16_le_and_be_helpers() {
    assert_eq!(read_u16(&[0x34, 0x12], 0, true), Some(0x1234));
    assert_eq!(read_u16(&[0x12, 0x34], 0, false), Some(0x1234));
    assert_eq!(read_u16(&[0x12], 0, false), None);
    assert_eq!(read_u16(&[], 0, true), None);
}

#[test]
fn plausible_utf16_empty_is_false() {
    assert!(!is_plausible_utf16_text(&[], true));
    assert!(!is_plausible_utf16_text(&[], false));
}
