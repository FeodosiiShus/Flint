//! Tests for spelling-edit enumeration on outlandish inputs.

use super::hygiene::{Edits, for_each_neighbour, for_each_slip};

fn neighbours(word: &str) -> Vec<String> {
    let mut chars = Vec::new();
    let mut buf = String::new();
    let mut out = Vec::new();
    for_each_neighbour(
        Edits {
            word,
            chars: &mut chars,
            buf: &mut buf,
        },
        |candidate| out.push(candidate.to_owned()),
    );
    out
}

fn slips(word: &str) -> Vec<String> {
    let mut chars = Vec::new();
    let mut buf = String::new();
    let mut out = Vec::new();
    for_each_slip(
        Edits {
            word,
            chars: &mut chars,
            buf: &mut buf,
        },
        |candidate| out.push(candidate.to_owned()),
    );
    out
}

#[test]
fn hygiene_enumeration_handles_outlandish_words() {
    for word in ["", "a", "🚀", "don't", "ab", "привіт", "ком'п'тер"] {
        let _ = neighbours(word);
        let _ = slips(word);
    }
    let found = neighbours("привіт");
    assert!(!found.is_empty(), "{found:?}");
    assert!(found.iter().all(|c| c.chars().count() >= 5), "{found:?}");
    let slip = slips("cannonical");
    assert!(slip.contains(&"canonical".to_owned()), "{slip:?}");
}
