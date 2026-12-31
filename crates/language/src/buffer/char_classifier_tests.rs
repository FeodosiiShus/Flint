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
    let decomposed_e = "alphae\u{301} beta\n";
    let decomposed_cyrillic = "\u{438}\u{306} \u{456}\u{308}\n";
    let heart = "\u{2764}\u{fe0f}\n";
    let contents = format!("{decomposed_e}{decomposed_cyrillic}{heart}");

    let buffer = cx.new(|cx| Buffer::local(&contents, cx));
    buffer.update(cx, |buffer, _| {
        let snapshot = buffer.snapshot();

        let classifier = CharClassifier::new(None);
        assert_eq!(classifier.kind('\u{301}'), CharKind::Word);
        assert_eq!(classifier.kind('\u{306}'), CharKind::Word);
        assert_eq!(classifier.kind('\u{308}'), CharKind::Word);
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

        // Cyrillic words from the report: й (и + U+0306) and ї (і + U+0308).
        let cyrillic_start = decomposed_e.len();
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

        // Completion-flavoured classification keeps the marks as well.
        let completion_classifier =
            CharClassifier::new(None).scope_context(Some(CharScopeContext::Completion));
        assert_eq!(completion_classifier.kind('\u{301}'), CharKind::Word);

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
