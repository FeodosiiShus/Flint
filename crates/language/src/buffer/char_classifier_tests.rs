use std::collections::BTreeSet;

use gpui::{App, AppContext as _};
use settings::SettingsStore;

use crate::{CharScopeContext, WordsQuery};

use super::{Buffer, CharClassifier, CharKind};

#[gpui::test]
fn test_surrounding_word_includes_combining_marks(cx: &mut App) {
    let settings_store = SettingsStore::test(cx);
    cx.set_global(settings_store);

    // `alphaé` with é decomposed as e + U+0301, Cyrillic й decomposed as
    // и + U+0306, and ї decomposed as і + U+0308. Double-click selection
    // (and every other consumer of `surrounding_word`) must keep the marks.
    // ❤️ is U+2764 + variation selector U+FE0F: the selector selects the
    // emoji presentation of a punctuation base, so the pair stays one
    // punctuation run and must be selected whole as before.
    // ≪̸ is U+226A + combining long solidus overlay U+0338: the mark
    // belongs to its symbol base, so the pair is punctuation and must be
    // selected whole instead of dropping the negation slash on copy.
    let decomposed_e = "alphae\u{301} beta\n";
    let decomposed_cyrillic = "\u{438}\u{306} \u{456}\u{308}\n";
    let heart = "\u{2764}\u{fe0f}\n";
    let not_less_than = "\u{226a}\u{338}\n";
    let contents = format!("{decomposed_e}{decomposed_cyrillic}{heart}{not_less_than}");

    let buffer = cx.new(|cx| Buffer::local(&contents, cx));
    buffer.update(cx, |buffer, _| {
        let snapshot = buffer.snapshot();

        let classifier = CharClassifier::new(None);
        // `kind` alone has no base to go on, so a bare mark is punctuation;
        // the base-aware classification below gives it the base's kind.
        assert_eq!(classifier.kind('\u{301}'), CharKind::Punctuation);
        assert_eq!(classifier.kind('\u{306}'), CharKind::Punctuation);
        assert_eq!(classifier.kind('\u{308}'), CharKind::Punctuation);
        assert_eq!(
            classifier.kind_with_base('\u{301}', Some('e')),
            CharKind::Word
        );
        assert_eq!(
            classifier.kind_with_base('\u{306}', Some('\u{438}')),
            CharKind::Word
        );
        assert_eq!(
            classifier.kind_with_base('\u{301}', None),
            CharKind::Punctuation
        );
        assert_eq!(
            classifier.kind_with_base('\u{338}', Some('\u{226a}')),
            CharKind::Punctuation
        );
        assert_eq!(classifier.kind('e'), CharKind::Word);
        assert_eq!(classifier.kind(' '), CharKind::Whitespace);
        assert_eq!(classifier.kind('.'), CharKind::Punctuation);
        // Variation selectors stay punctuation, like their symbol base.
        assert_eq!(classifier.kind('\u{fe0f}'), CharKind::Punctuation);
        assert_eq!(classifier.kind('\u{2764}'), CharKind::Punctuation);
        assert!(!CharClassifier::is_combining_mark('\u{fe0f}'));
        assert!(!CharClassifier::is_combining_mark('\u{e0100}'));

        // Placing the cursor on the base letter, on the combining mark
        // itself, and between them must all select the whole word.
        let mark_byte = decomposed_e
            .find('\u{301}')
            .expect("fixture contains U+0301");
        for offset in [mark_byte - 1, mark_byte, mark_byte + '\u{301}'.len_utf8()] {
            let (range, kind) = snapshot.surrounding_word(offset, None);
            assert_eq!(kind, Some(CharKind::Word), "offset {offset}");
            assert_eq!(
                snapshot.text_for_range(range.clone()).collect::<String>(),
                "alphae\u{301}",
                "offset {offset}"
            );
            assert_eq!(range, 0.."alphae\u{301}".len(), "offset {offset}");
        }

        let cyrillic_start = decomposed_e.len();
        // Cyrillic words from the report: й (и + U+0306) and ї (і + U+0308).
        // The offset is the combining mark's byte: и (U+0438) is two bytes long.
        let (range, kind) = snapshot.surrounding_word(cyrillic_start + "\u{438}".len(), None);
        assert_eq!(kind, Some(CharKind::Word));
        assert_eq!(
            snapshot.text_for_range(range).collect::<String>(),
            "\u{438}\u{306}"
        );

        let second_word_start = cyrillic_start + "\u{438}\u{306} ".len();
        let (range, kind) = snapshot.surrounding_word(second_word_start + "\u{456}".len(), None);
        assert_eq!(kind, Some(CharKind::Word));
        assert_eq!(
            snapshot.text_for_range(range).collect::<String>(),
            "\u{456}\u{308}"
        );

        // The emoji heart with its variation selector is selected whole
        // from the base, from the selector, and between them.
        let heart_start = cyrillic_start + decomposed_cyrillic.len();
        for offset in [
            heart_start,
            heart_start + "\u{2764}".len(),
            heart_start + "\u{2764}\u{fe0f}".len(),
        ] {
            let (range, kind) = snapshot.surrounding_word(offset, None);
            assert_eq!(kind, Some(CharKind::Punctuation), "offset {offset}");
            assert_eq!(
                range,
                heart_start..heart_start + "\u{2764}\u{fe0f}".len(),
                "offset {offset}"
            );
            assert_eq!(
                snapshot.text_for_range(range).collect::<String>(),
                "\u{2764}\u{fe0f}",
                "offset {offset}"
            );
        }

        // The math symbol with its overlay slash is selected whole from
        // the base, from the mark, and between them.
        let symbol_start = heart_start + heart.len();
        for offset in [
            symbol_start,
            symbol_start + "\u{226a}".len(),
            symbol_start + "\u{226a}\u{338}".len(),
        ] {
            let (range, kind) = snapshot.surrounding_word(offset, None);
            assert_eq!(kind, Some(CharKind::Punctuation), "offset {offset}");
            assert_eq!(
                range,
                symbol_start..symbol_start + "\u{226a}\u{338}".len(),
                "offset {offset}"
            );
            assert_eq!(
                snapshot.text_for_range(range).collect::<String>(),
                "\u{226a}\u{338}",
                "offset {offset}"
            );
        }

        // Completion-flavoured classification keeps the marks as well.
        let completion_classifier =
            CharClassifier::new(None).scope_context(Some(CharScopeContext::Completion));
        assert_eq!(
            completion_classifier.kind_with_base('\u{301}', Some('e')),
            CharKind::Word
        );

        // `words_in_range` shares the classifier, so decomposed words are
        // offered whole to completions rather than split at the mark.
        let words = snapshot.words_in_range(WordsQuery {
            fuzzy_contents: None,
            skip_digits: false,
            range: 0..snapshot.len(),
        });
        let keys: BTreeSet<String> = words.into_keys().collect();
        assert!(keys.contains("alphae\u{301}"), "words: {keys:?}");
        assert!(keys.contains("\u{438}\u{306}"), "words: {keys:?}");
        assert!(keys.contains("\u{456}\u{308}"), "words: {keys:?}");
    });
}

#[gpui::test]
fn test_surrounding_word_stray_combining_marks(cx: &mut App) {
    let settings_store = SettingsStore::test(cx);
    cx.set_global(settings_store);

    // A combining mark with no letter to accent — after a space, after a
    // newline, or at the start of the text — is punctuation on its own
    // and must never join the whitespace run before it. And a mark that
    // accents a letter must never be stolen by punctuation after it.
    let stray_after_space = "x \u{301} y\n";
    let stray_after_newline = "a\n\u{301}b\n";
    let stray_at_start = "\u{301}z\n";
    // Punctuation right after a decomposed word letter: the letter's
    // mark completes the word and must not be stolen by the dots.
    let punct_after_word = "e\u{301}.. \n";
    let contents =
        format!("{stray_after_space}{stray_after_newline}{stray_at_start}{punct_after_word}");

    let buffer = cx.new(|cx| Buffer::local(&contents, cx));
    buffer.update(cx, |buffer, _| {
        let snapshot = buffer.snapshot();

        let space_mark_byte = stray_after_space.find('\u{301}').expect("fixture");
        for offset in [space_mark_byte, space_mark_byte + '\u{301}'.len_utf8()] {
            let (range, kind) = snapshot.surrounding_word(offset, None);
            assert_eq!(
                kind,
                Some(CharKind::Punctuation),
                "stray-after-space offset {offset}"
            );
            assert_eq!(
                range,
                space_mark_byte..space_mark_byte + '\u{301}'.len_utf8(),
                "stray-after-space offset {offset}"
            );
        }

        let newline_stray_start = stray_after_space.len();
        let newline_mark_byte = newline_stray_start + 2; // after "a\n"
        // On the mark (just after the newline) it is punctuation alone;
        // just after the mark the neighbouring word wins, as it does at
        // any punctuation/word boundary.
        let (range, kind) = snapshot.surrounding_word(newline_mark_byte, None);
        assert_eq!(
            kind,
            Some(CharKind::Punctuation),
            "stray-after-newline offset {newline_mark_byte}"
        );
        assert_eq!(
            range,
            newline_mark_byte..newline_mark_byte + '\u{301}'.len_utf8(),
            "stray-after-newline offset {newline_mark_byte}"
        );
        let (range, kind) =
            snapshot.surrounding_word(newline_mark_byte + '\u{301}'.len_utf8(), None);
        assert_eq!(kind, Some(CharKind::Word), "stray-after-newline after-mark");
        assert_eq!(
            range,
            newline_mark_byte + '\u{301}'.len_utf8()..newline_mark_byte + '\u{301}'.len_utf8() + 1,
            "stray-after-newline after-mark"
        );

        let start_stray_start = newline_stray_start + stray_after_newline.len();
        // On the mark it is punctuation; just after it the neighbouring
        // word wins, as at any punctuation/word boundary.
        let (range, kind) = snapshot.surrounding_word(start_stray_start, None);
        assert_eq!(
            kind,
            Some(CharKind::Punctuation),
            "stray-at-start offset {start_stray_start}"
        );
        assert_eq!(
            range,
            start_stray_start..start_stray_start + '\u{301}'.len_utf8(),
            "stray-at-start offset {start_stray_start}"
        );

        let punct_start = start_stray_start + stray_at_start.len() + "e\u{301}".len();
        // The cursor sits on the first dot: the mark is still to its
        // left, so the neighbouring word wins the run decision and the
        // selection is the word whole — the acute is not stolen either
        // way. Between and just after the dots the selection is the
        // dots alone.
        let (range, kind) = snapshot.surrounding_word(punct_start, None);
        assert_eq!(kind, Some(CharKind::Word), "punct-after-word on-dot");
        assert_eq!(
            snapshot.text_for_range(range).collect::<String>(),
            "e\u{301}",
            "punct-after-word on-dot"
        );
        for offset in [punct_start + 1, punct_start + 2] {
            let (range, kind) = snapshot.surrounding_word(offset, None);
            assert_eq!(
                kind,
                Some(CharKind::Punctuation),
                "punct-after-word offset {offset}"
            );
            assert_eq!(range, punct_start..punct_start + 2, "offset {offset}");
            assert_eq!(
                snapshot.text_for_range(range).collect::<String>(),
                "..",
                "offset {offset}"
            );
        }
        // The word itself still selects whole from the mark.
        let (range, kind) = snapshot.surrounding_word(punct_start - '\u{301}'.len_utf8(), None);
        assert_eq!(kind, Some(CharKind::Word), "punct-after-word word");
        assert_eq!(
            snapshot.text_for_range(range).collect::<String>(),
            "e\u{301}",
            "punct-after-word word"
        );
    });
}
