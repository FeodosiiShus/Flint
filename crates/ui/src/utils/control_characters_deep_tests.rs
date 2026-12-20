use super::*;
use std::borrow::Cow;

macro_rules! control_picture_case {
    ($name:ident, $code:expr) => {
        #[test]
        fn $name() {
            let character = char::from_u32($code).unwrap();
            let expected = char::from_u32(0x2400 + $code).unwrap();
            assert_eq!(printable_substitute(character), Some(expected));
        }
    };
}

control_picture_case!(control_nul_maps_to_picture, 0x00);
control_picture_case!(control_soh_maps_to_picture, 0x01);
control_picture_case!(control_stx_maps_to_picture, 0x02);
control_picture_case!(control_etx_maps_to_picture, 0x03);
control_picture_case!(control_eot_maps_to_picture, 0x04);
control_picture_case!(control_enq_maps_to_picture, 0x05);
control_picture_case!(control_ack_maps_to_picture, 0x06);
control_picture_case!(control_bel_maps_to_picture, 0x07);
control_picture_case!(control_bs_maps_to_picture, 0x08);
control_picture_case!(control_ht_maps_to_picture, 0x09);
control_picture_case!(control_vt_maps_to_picture, 0x0B);
control_picture_case!(control_ff_maps_to_picture, 0x0C);
control_picture_case!(control_cr_maps_to_picture, 0x0D);
control_picture_case!(control_so_maps_to_picture, 0x0E);
control_picture_case!(control_si_maps_to_picture, 0x0F);
control_picture_case!(control_dle_maps_to_picture, 0x10);
control_picture_case!(control_dc1_maps_to_picture, 0x11);
control_picture_case!(control_dc2_maps_to_picture, 0x12);
control_picture_case!(control_dc3_maps_to_picture, 0x13);
control_picture_case!(control_dc4_maps_to_picture, 0x14);
control_picture_case!(control_nak_maps_to_picture, 0x15);
control_picture_case!(control_syn_maps_to_picture, 0x16);
control_picture_case!(control_etb_maps_to_picture, 0x17);
control_picture_case!(control_can_maps_to_picture, 0x18);
control_picture_case!(control_em_maps_to_picture, 0x19);
control_picture_case!(control_sub_maps_to_picture, 0x1A);
control_picture_case!(control_esc_maps_to_picture, 0x1B);
control_picture_case!(control_fs_maps_to_picture, 0x1C);
control_picture_case!(control_gs_maps_to_picture, 0x1D);
control_picture_case!(control_rs_maps_to_picture, 0x1E);
control_picture_case!(control_us_maps_to_picture, 0x1F);

#[test]
fn line_feed_has_its_own_symbol() {
    assert_eq!(printable_substitute('\n'), Some('⏎'));
    assert_eq!(printable_substitute('\n'), Some(LINE_FEED_SYMBOL));
}

#[test]
fn delete_has_its_own_symbol() {
    assert_eq!(printable_substitute('\x7f'), Some('␡'));
    assert_eq!(printable_substitute('\x7f'), Some(DELETE_SYMBOL));
}

#[test]
fn space_is_printable() {
    assert_eq!(printable_substitute(' '), None);
}

#[test]
fn ascii_digits_are_printable() {
    for character in ['0', '5', '9'] {
        assert_eq!(printable_substitute(character), None);
    }
}

#[test]
fn ascii_letters_are_printable() {
    for character in ['a', 'Z'] {
        assert_eq!(printable_substitute(character), None);
    }
}

#[test]
fn ascii_punctuation_is_printable() {
    for character in ['/', ':', '~'] {
        assert_eq!(printable_substitute(character), None);
    }
}

#[test]
fn c1_controls_are_left_alone() {
    for code in [0x80, 0x85, 0x90, 0x9f] {
        let character = char::from_u32(code).unwrap();
        assert_eq!(printable_substitute(character), None);
    }
}

#[test]
fn non_ascii_printable_characters_are_left_alone() {
    for character in ['é', 'ü', '中', '🚀'] {
        assert_eq!(printable_substitute(character), None);
    }
}

#[test]
fn control_pictures_cover_every_c0_code_except_newline() {
    for code in 0x00..=0x1F {
        let character = char::from_u32(code).unwrap();
        let expected = if code == 0x0A {
            Some('⏎')
        } else {
            char::from_u32(0x2400 + code)
        };
        assert_eq!(printable_substitute(character), expected, "code {code:#x}");
    }
}

macro_rules! replacement_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let replaced = replace_control_characters($input);
            assert_eq!(&*replaced, $expected);
        }
    };
}

replacement_case!(replace_empty, "", "");
replacement_case!(replace_plain_ascii, "main.rs", "main.rs");
replacement_case!(replace_plain_unicode, "café/日本語.rs", "café/日本語.rs");
replacement_case!(replace_trailing_newline, "main.rs\n", "main.rs⏎");
replacement_case!(replace_leading_newline, "\nmain.rs", "⏎main.rs");
replacement_case!(replace_newline, "a\nb", "a⏎b");
replacement_case!(replace_carriage_return, "a\rb", "a␍b");
replacement_case!(replace_crlf, "\r\n", "␍⏎");
replacement_case!(replace_tab, "a\tb", "a␉b");
replacement_case!(replace_nul, "a\0b", "a␀b");
replacement_case!(replace_escape, "a\x1bb", "a␛b");
replacement_case!(replace_delete, "a\x7fb", "a␡b");
replacement_case!(replace_multiple_newlines, "a\nb\nc\nd", "a⏎b⏎c⏎d");
replacement_case!(replace_unicode_around_tab, "é\tü", "é␉ü");
replacement_case!(replace_emoji_between_controls, "🚀\t🚀\n", "🚀␉🚀⏎");
replacement_case!(replace_c1_passthrough, "a\u{0085}b", "a\u{0085}b");
replacement_case!(replace_only_newline, "\n", "⏎");
replacement_case!(replace_only_tab, "\t", "␉");
replacement_case!(replace_only_nul, "\0", "␀");
replacement_case!(replace_alternating, "a\nb\tc\rd", "a⏎b␉c␍d");

#[test]
fn plain_text_borrows_without_allocation() {
    assert!(matches!(
        replace_control_characters("main.rs"),
        Cow::Borrowed(_)
    ));
    assert!(matches!(
        replace_control_characters("日本語"),
        Cow::Borrowed(_)
    ));
    assert!(matches!(replace_control_characters(""), Cow::Borrowed(_)));
}

#[test]
fn controlled_text_is_owned() {
    assert!(matches!(replace_control_characters("a\nb"), Cow::Owned(_)));
    assert!(matches!(replace_control_characters("\x7f"), Cow::Owned(_)));
}

#[test]
fn replacement_preserves_character_count() {
    for text in ["a\nb", "\r\n\t", "a\x7fb", "é\nü", "🚀\t🚀", "\0\x01\x02"] {
        assert_eq!(
            replace_control_characters(text).chars().count(),
            text.chars().count()
        );
    }
}

#[test]
fn replacement_removes_all_ascii_control_characters() {
    for text in [
        "a\nb",
        "\r\n\t",
        "a\x7fb",
        "é\nü",
        "🚀\t🚀",
        "\0\x01\x02",
        "café\t日本\n語",
    ] {
        let replaced = replace_control_characters(text).into_owned();
        assert!(
            !replaced
                .chars()
                .any(|character| character.is_ascii_control()),
            "{text:?}"
        );
    }
}

#[test]
fn replacement_keeps_non_control_characters() {
    for text in ["main.rs", "a\nb", "é\tü", "🚀\r\n🚀"] {
        let replaced = replace_control_characters(text);
        for ch in text.chars().filter(|c| !c.is_ascii_control()) {
            assert!(
                replaced.contains(ch),
                "{text:?} lost {ch:?} in {replaced:?}"
            );
        }
    }
}

macro_rules! remap_case {
    ($name:ident, $text:expr, $offsets:expr, $expected_text:expr, $expected_offsets:expr) => {
        #[test]
        fn $name() {
            let mut offsets: Vec<usize> = $offsets.into_iter().collect();
            let expected_offsets: Vec<usize> = $expected_offsets.into_iter().collect();
            let replaced = replace_control_characters_remapping_offsets($text, &mut offsets);
            assert_eq!(replaced.as_deref(), Some($expected_text));
            assert_eq!(offsets, expected_offsets);
        }
    };
}

#[test]
fn remap_empty_text_returns_none() {
    let mut offsets: Vec<usize> = Vec::new();
    assert_eq!(
        replace_control_characters_remapping_offsets("", &mut offsets),
        None
    );
    assert!(offsets.is_empty());
}

#[test]
fn remap_plain_text_returns_none() {
    let mut offsets = vec![0, 4, 7];
    assert_eq!(
        replace_control_characters_remapping_offsets("main.rs", &mut offsets),
        None
    );
    assert_eq!(offsets, vec![0, 4, 7]);
}

remap_case!(remap_single_tab, "a\tb", [0, 1, 2, 3], "a␉b", [0, 1, 4, 5]);
remap_case!(remap_single_tab_start, "\tb", [0, 1], "␉b", [0, 3]);
remap_case!(remap_single_newline_end, "a\n", [0, 1, 2], "a⏎", [0, 1, 4]);
remap_case!(remap_single_cr, "\r", [0, 1], "␍", [0, 3]);
remap_case!(remap_single_nul, "\0", [0, 1], "␀", [0, 3]);
remap_case!(remap_single_delete, "\x7f", [0, 1], "␡", [0, 3]);
remap_case!(
    remap_two_tabs,
    "a\tb\tc",
    [0, 1, 2, 4],
    "a␉b␉c",
    [0, 1, 4, 8]
);
remap_case!(remap_crlf, "\r\n", [0, 1, 2], "␍⏎", [0, 3, 6]);
remap_case!(
    remap_unicode_before_tab,
    "é\tü",
    [0, 2, 3, 5],
    "é␉ü",
    [0, 2, 5, 7]
);
remap_case!(remap_emoji_before_tab, "🚀\t", [0, 4, 5], "🚀␉", [0, 4, 7]);
remap_case!(
    remap_emoji_around_newline,
    "🚀\n🚀",
    [0, 4, 5, 9],
    "🚀⏎🚀",
    [0, 4, 7, 11]
);
remap_case!(remap_end_offset, "a\tb", [3], "a␉b", [5]);
remap_case!(remap_offset_past_end_clamps, "a\tb", [99], "a␉b", [5]);
remap_case!(remap_empty_offsets, "a\tb", [], "a␉b", []);
remap_case!(remap_zero_offset_only, "a\tb", [0], "a␉b", [0]);
#[test]
fn remap_c1_only_returns_none() {
    let mut offsets = vec![0, 1, 2];
    assert_eq!(
        replace_control_characters_remapping_offsets("a\u{0085}b", &mut offsets),
        None
    );
    assert_eq!(offsets, vec![0, 1, 2]);
}

#[test]
fn remapping_moves_every_character_boundary_to_a_boundary() {
    for text in [
        "a\nb",
        "\r\n\t",
        "é\nü",
        "🚀\t🚀",
        "a\x7fb",
        "café\t日本\n語",
    ] {
        let mut offsets: Vec<usize> = text.char_indices().map(|(ix, _)| ix).collect();
        offsets.push(text.len());
        let replaced = replace_control_characters_remapping_offsets(text, &mut offsets)
            .expect("text contains a control character");
        for offset in offsets {
            assert!(
                replaced.is_char_boundary(offset),
                "{offset} in {replaced:?}"
            );
        }
    }
}

#[test]
fn remapping_agrees_with_the_borrowing_replacement() {
    for text in ["main.rs", "a\nb", "\r\n\t", "é\nü", "🚀\t🚀", "a\x7fb", ""] {
        let mut offsets = Vec::new();
        let remapped = replace_control_characters_remapping_offsets(text, &mut offsets);
        let replaced = replace_control_characters(text);
        match remapped {
            Some(text) => assert_eq!(text, replaced.as_ref()),
            None => assert!(matches!(replaced, Cow::Borrowed(_))),
        }
    }
}

#[test]
fn remapping_preserves_duplicate_offsets() {
    let mut offsets = vec![2, 2, 2];
    let replaced = replace_control_characters_remapping_offsets("a\tb", &mut offsets).unwrap();
    assert_eq!(replaced, "a␉b");
    assert_eq!(offsets, vec![4, 4, 4]);
}

#[test]
fn remapping_handles_offsets_at_every_byte_boundary_of_ascii() {
    let mut offsets: Vec<usize> = (0..=5).collect();
    let replaced = replace_control_characters_remapping_offsets("a\tb\tc", &mut offsets).unwrap();
    assert_eq!(replaced, "a␉b␉c");
    assert_eq!(offsets, vec![0, 1, 4, 5, 8, 9]);
}

#[test]
fn remapping_does_not_mutate_offsets_when_there_are_no_controls() {
    let mut offsets = vec![0, 2, 5, 999];
    assert_eq!(
        replace_control_characters_remapping_offsets("main.rs", &mut offsets),
        None
    );
    assert_eq!(offsets, vec![0, 2, 5, 999]);
}
