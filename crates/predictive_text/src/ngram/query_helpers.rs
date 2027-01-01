//! Free scoring helpers of the query engine: the probability chain and
//! language blocking. Split out of `query.rs`, which the length limit would
//! otherwise overflow.

use super::{
    model::{Model, NONE},
    query::{Candidate, ChainMass, Ctx, is_word_code},
    text::lowercase_into,
    web::{LineLanguage, NO_SLOT, is_russian_only_letter, is_ukrainian_only_letter},
};

/// `P_web(id | slot)` for vocabulary id `id`.
pub(super) fn web_prob(model: &Model, slot: u32, id: u32) -> f32 {
    let wid = model
        .counts
        .web_id
        .get(id as usize)
        .copied()
        .unwrap_or(NONE);
    if wid == NONE {
        0.0
    } else {
        model.web.prob_of(slot, wid)
    }
}

/// The chain, fed either one word's counts or prefix sums of them.
pub(super) fn interp(model: &Model, ctx: &Ctx<'_>, mass: &ChainMass) -> f64 {
    let (c1, p0, pw, disc2, disc3) = (mass.c1, mass.p0, mass.pw, mass.disc2, mass.disc3);
    let p = &model.params;
    let p1 = (c1 + p.mu1 * p0) / (model.counts.total + p.mu1);
    let q2 = if ctx.web_slot == NO_SLOT {
        p1
    } else {
        p.web_bigram * pw + (1.0 - ctx.web_s) * p1
    };
    let p2 = if ctx.cv > 0.0 {
        (disc2 + (p.d2 * ctx.tv + p.mu2) * q2) / (ctx.cv + p.mu2)
    } else {
        q2
    };
    if ctx.cuv > 0.0 {
        (disc3 + (p.d3 * ctx.tuv + p.mu3) * p2) / (ctx.cuv + p.mu3)
    } else {
        p2
    }
}

pub(super) fn detect_language(
    model: &Model,
    line: &str,
    token: &mut String,
) -> Option<LineLanguage> {
    let (mut russian, mut ukrainian) = (0usize, 0usize);
    let mut state = TokenState {
        start: None,
        russian: false,
        ukrainian: false,
    };
    for (at, letter) in line
        .char_indices()
        .chain(std::iter::once((line.len(), ' ')))
    {
        if is_word_code(letter) {
            state.note(letter, at);
            continue;
        }
        let Some(word_start) = state.start.take() else {
            continue;
        };
        let word = line.get(word_start..at).unwrap_or("").trim_matches('\'');
        if word.is_empty() {
            continue;
        }
        let (dr, du) = word_score(
            model,
            token,
            &TokenLetters {
                word,
                russian: state.russian,
                ukrainian: state.ukrainian,
            },
        );
        russian += dr;
        ukrainian += du;
    }
    if russian > ukrainian {
        Some(LineLanguage::Russian)
    } else if ukrainian > russian {
        Some(LineLanguage::Ukrainian)
    } else {
        None
    }
}

/// Exclusive letters seen in one word.
struct TokenLetters<'a> {
    word: &'a str,
    russian: bool,
    ukrainian: bool,
}

/// One token being scanned for its exclusive letters.
struct TokenState {
    start: Option<usize>,
    russian: bool,
    ukrainian: bool,
}

impl TokenState {
    fn note(&mut self, letter: char, at: usize) {
        if self.start.is_none() {
            self.start = Some(at);
            self.russian = false;
            self.ukrainian = false;
        }
        if is_russian_only_letter(letter) {
            self.russian = true;
        } else if is_ukrainian_only_letter(letter) {
            self.ukrainian = true;
        }
    }
}

/// Language points of one word: its exclusive letters, else its web entry.
fn word_score(model: &Model, token: &mut String, letters: &TokenLetters<'_>) -> (usize, usize) {
    let word = letters.word;
    match (letters.russian, letters.ukrainian) {
        (true, false) => (2, 0),
        (false, true) => (0, 2),
        (true, true) => (0, 0),
        (false, false) => web_word_score(model, word, token),
    }
}

/// Language points of a word known only by its web entry.
fn web_word_score(model: &Model, word: &str, token: &mut String) -> (usize, usize) {
    lowercase_into(word, token);
    let Some(id) = model.vocab.find(token) else {
        return (0, 0);
    };
    let Some(&web_id) = model.counts.web_id.get(id as usize) else {
        return (0, 0);
    };
    if web_id == NONE {
        return (0, 0);
    }
    if model.web.is_ukrainian_only(web_id as usize) {
        (0, 2)
    } else if model.web.is_russian_only(web_id as usize) {
        (1, 0)
    } else {
        (0, 0)
    }
}

pub fn opposite_exclusive_word(model: &Model, id: u32, language: Option<LineLanguage>) -> bool {
    let Some(language) = language else {
        return false;
    };
    let web_id = model
        .counts
        .web_id
        .get(id as usize)
        .copied()
        .unwrap_or(NONE);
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

/// Everything a language-blocking check needs.
pub(super) struct BlockedQuery {
    pub(super) id: u32,
    pub(super) cache: f64,
    pub(super) exact_id: Option<u32>,
    pub(super) language: Option<LineLanguage>,
}

pub(super) fn blocked_word(model: &Model, query: &BlockedQuery) -> bool {
    if query.id == NONE || query.cache > 0.0 || Some(query.id) == query.exact_id {
        return false;
    }
    opposite_exclusive_word(model, query.id, query.language)
}

/// Everything a per-candidate blocking check needs.
pub(super) struct BlockedBy<'a> {
    pub(super) cand: &'a Candidate,
    pub(super) exact_id: Option<u32>,
    pub(super) language: Option<LineLanguage>,
}

pub(super) fn blocked_by_language(model: &Model, query: &BlockedBy<'_>) -> bool {
    blocked_word(
        model,
        &BlockedQuery {
            id: query.cand.id,
            cache: query.cand.cache,
            exact_id: query.exact_id,
            language: query.language,
        },
    )
}

/// Prefix masses a language-blocked word takes out of the sums.
pub(super) struct MassWork {
    pub(super) language: Option<LineLanguage>,
    pub(super) exact_id: Option<u32>,
    pub(super) sum_c1: f64,
    pub(super) disc2: f64,
    pub(super) disc3: f64,
    pub(super) sum_pw: f64,
}

pub(super) fn subtract_blocked_mass(model: &Model, cands: &[Candidate], work: &mut MassWork) {
    if work.language.is_none() {
        return;
    }
    for cand in cands {
        if blocked_by_language(
            model,
            &BlockedBy {
                cand,
                exact_id: work.exact_id,
                language: work.language,
            },
        ) {
            let count = model
                .counts
                .count
                .get(cand.id as usize)
                .copied()
                .unwrap_or(0.0);
            work.sum_c1 -= f64::from(count);
            work.disc2 -= (f64::from(cand.c2) - model.params.d2).max(0.0);
            work.disc3 -= (f64::from(cand.c3) - model.params.d3).max(0.0);
            work.sum_pw -= f64::from(cand.pw);
        }
    }
    work.sum_c1 = work.sum_c1.max(0.0);
    work.disc2 = work.disc2.max(0.0);
    work.disc3 = work.disc3.max(0.0);
    work.sum_pw = work.sum_pw.max(0.0);
}

pub(super) fn chain_score(model: &Model, ctx: &Ctx<'_>, cand: &Candidate) -> f64 {
    let p = &model.params;
    interp(
        model,
        ctx,
        &ChainMass {
            c1: model
                .counts
                .count
                .get(cand.id as usize)
                .copied()
                .map_or(0.0, f64::from),
            p0: model.p0(cand.id),
            pw: f64::from(cand.pw),
            disc2: (f64::from(cand.c2) - p.d2).max(0.0),
            disc3: (f64::from(cand.c3) - p.d3).max(0.0),
        },
    )
}
