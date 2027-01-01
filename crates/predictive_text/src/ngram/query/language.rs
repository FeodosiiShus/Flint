//! Line-language detection and the words it blocks.

use super::super::{
    model::{Model, NONE},
    text::lowercase_into,
    web::{LineLanguage, is_russian_only_letter, is_ukrainian_only_letter},
};
use crate::prose::is_letter;

/// Whether `c` is a word character for language scanning.
fn is_word_code(c: char) -> bool {
    c == '\'' || is_letter(c)
}

/// Language evidence of one word of the line.
struct WordEvidence {
    russian: usize,
    ukrainian: usize,
}

/// What one word of the line tells about its language.
#[derive(Clone, Copy)]
struct WordLetters {
    russian: bool,
    ukrainian: bool,
}

/// One word of the line being scanned, with its exclusive letters.
struct Scanning {
    start: Option<usize>,
    letters: WordLetters,
}

/// Language of the line: Russian-only and Ukrainian-only letters, else the
/// web list membership of its words.
pub(super) fn detect_language(
    model: &Model,
    line: &str,
    token: &mut String,
) -> Option<LineLanguage> {
    let totals = line_evidence(model, line, token);
    if totals.russian > totals.ukrainian {
        Some(LineLanguage::Russian)
    } else if totals.ukrainian > totals.russian {
        Some(LineLanguage::Ukrainian)
    } else {
        None
    }
}

fn line_evidence(model: &Model, line: &str, token: &mut String) -> WordEvidence {
    let mut totals = WordEvidence {
        russian: 0,
        ukrainian: 0,
    };
    let mut scan = Scanning {
        start: None,
        letters: WordLetters {
            russian: false,
            ukrainian: false,
        },
    };
    for (at, letter) in line
        .char_indices()
        .chain(std::iter::once((line.len(), ' ')))
    {
        if is_word_code(letter) {
            note_letter(&mut scan, at, letter);
            continue;
        }
        let evidence = finish_word(
            model,
            token,
            FinishWord {
                line,
                scan: &mut scan,
                at,
            },
        );
        totals.russian += evidence.russian;
        totals.ukrainian += evidence.ukrainian;
    }
    totals
}

fn note_letter(scan: &mut Scanning, at: usize, letter: char) {
    if scan.start.is_none() {
        scan.start = Some(at);
        scan.letters = WordLetters {
            russian: false,
            ukrainian: false,
        };
    }
    if is_russian_only_letter(letter) {
        scan.letters.russian = true;
    } else if is_ukrainian_only_letter(letter) {
        scan.letters.ukrainian = true;
    }
}

struct FinishWord<'l> {
    line: &'l str,
    scan: &'l mut Scanning,
    at: usize,
}

fn finish_word(model: &Model, token: &mut String, finish: FinishWord<'_>) -> WordEvidence {
    let FinishWord { line, scan, at } = finish;
    let empty = WordEvidence {
        russian: 0,
        ukrainian: 0,
    };
    let Some(word_start) = scan.start.take() else {
        return empty;
    };
    let Some(word) = line.get(word_start..at).map(|word| word.trim_matches('\'')) else {
        return empty;
    };
    if word.is_empty() {
        return empty;
    }
    word_evidence(
        model,
        WordEvidenceRequest {
            word,
            letters: scan.letters,
        },
        token,
    )
}

struct WordEvidenceRequest<'w> {
    word: &'w str,
    letters: WordLetters,
}

fn word_evidence(
    model: &Model,
    request: WordEvidenceRequest<'_>,
    token: &mut String,
) -> WordEvidence {
    let WordEvidenceRequest { word, letters } = request;
    match (letters.russian, letters.ukrainian) {
        (true, false) => WordEvidence {
            russian: 2,
            ukrainian: 0,
        },
        (false, true) => WordEvidence {
            russian: 0,
            ukrainian: 2,
        },
        (true, true) => WordEvidence {
            russian: 0,
            ukrainian: 0,
        },
        (false, false) => listed_evidence(model, word, token),
    }
}

fn listed_evidence(model: &Model, word: &str, token: &mut String) -> WordEvidence {
    lowercase_into(word, token);
    let Some(id) = model.vocab.find(token) else {
        return WordEvidence {
            russian: 0,
            ukrainian: 0,
        };
    };
    let web_id = usize::try_from(id)
        .ok()
        .and_then(|at| model.web_id.get(at))
        .copied()
        .unwrap_or(NONE);
    if web_id != NONE && model.web.is_ukrainian_only(web_id as usize) {
        WordEvidence {
            russian: 0,
            ukrainian: 2,
        }
    } else if web_id != NONE && model.web.is_russian_only(web_id as usize) {
        WordEvidence {
            russian: 1,
            ukrainian: 0,
        }
    } else {
        WordEvidence {
            russian: 0,
            ukrainian: 0,
        }
    }
}

/// Whether `id` is a word only the other language uses.
pub fn opposite_exclusive_word(model: &Model, id: u32, language: Option<LineLanguage>) -> bool {
    let Some(language) = language else {
        return false;
    };
    let Some(web_id) = usize::try_from(id)
        .ok()
        .and_then(|at| model.web_id.get(at))
        .copied()
    else {
        return false;
    };
    if web_id != NONE {
        return match language {
            LineLanguage::Russian => model.web.is_ukrainian_only(web_id as usize),
            LineLanguage::Ukrainian => model.web.is_russian_only(web_id as usize),
        };
    }
    let word = model.vocab.word(id);
    match language {
        LineLanguage::Russian => word.chars().any(is_ukrainian_only_letter),
        LineLanguage::Ukrainian => word.chars().any(is_russian_only_letter),
    }
}
