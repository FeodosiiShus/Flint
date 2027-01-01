//! A bogus word id must never close the editor: a restored snapshot can
//! carry ids that don't fit this vocabulary, and every table lookup in the
//! model has to survive them. Written against the public API as it was
//! before the panic-removal change, so it also runs on that code: a panic
//! on the old code becomes a failed assertion here, not a compile error.

use crate::ngram::{
    model::{Model, NONE, Params},
    web,
};

fn model() -> Model {
    let web = web::web_prior().expect("the built-in data decodes");
    let mut model = Model::new(Params::default(), web);
    model.learn("please refactor the parser", "please refactor the parser");
    model
}

/// Run `f`, reporting a panic as `None`: a panic here is exactly the bug,
/// and the caller asserts on the `Some` it expected instead.
fn survived<T>(f: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

#[test]
fn unknown_ids_are_inert_everywhere() {
    let model = model();
    let ghost = NONE;
    assert_eq!(
        survived(|| model.trusted(ghost)),
        Some(false),
        "trusted(NONE) panicked"
    );
    assert_eq!(
        survived(|| model.eligible(ghost)),
        Some(false),
        "eligible(NONE) panicked"
    );
    assert_eq!(survived(|| model.p0(ghost)), Some(0.0), "p0(NONE) panicked");
    // A known id still answers through the same paths.
    let known = model.vocab.find("refactor").expect("learned word");
    assert_eq!(model.suffix(known, "refa", "refa"), "ctor");
    assert_eq!(
        survived(|| model.suffix(ghost, "x", "x")),
        Some(String::new())
    );
}

#[test]
fn restored_session_with_foreign_ids_is_dropped() {
    let mut model = model();
    let known = model.vocab.find("please").expect("learned word");
    model.learn("Будь ласка 🚀 перевірте", "Будь ласка 🚀 перевірте");
    let restored = survived(|| {
        model.restore_session(vec![vec![known, 999_999]]);
        model.session.prompts.len()
    });
    assert_eq!(restored, Some(1), "restore_session panicked");
    let stored: Vec<u32> = model
        .session
        .prompts
        .iter()
        .flat_map(|prompt| prompt.iter().copied())
        .collect();
    assert!(
        stored.contains(&known),
        "known id lost on restore: {stored:?}"
    );
    assert!(
        !stored.contains(&999_999),
        "foreign id kept on restore: {stored:?}"
    );
}

#[test]
fn session_range_survives_restored_foreign_ids() {
    let mut model = model();
    let known = model.vocab.find("parser").expect("learned word");
    model.learn(
        "Будь ласка 🚀 перевірте parser",
        "Будь ласка 🚀 перевірте parser",
    );
    let hits = survived(|| {
        model.restore_session(vec![vec![known, 424_242]]);
        model
            .session
            .range("par", &model.vocab)
            .iter()
            .copied()
            .collect::<Vec<(u32, u32)>>()
    });
    assert_eq!(
        hits,
        Some(vec![(known, 1)]),
        "session range panicked on a foreign id or kept it"
    );
}

#[test]
fn remapped_session_drops_unmapped_ids() {
    let mut model = model();
    let known = model.vocab.find("parser").expect("learned word");
    model.learn(
        "Будь ласка 🚀 перевірте parser",
        "Будь ласка 🚀 перевірте parser",
    );
    // Bypass `Session::push`, which already filters ids that don't fit the
    // vocabulary: put an id with no remap entry straight into `prompts`, so
    // `remap` itself has to drop it. Start from an empty session so the
    // learned prompt above does not add ids of its own to the assertion.
    model.session.prompts.clear();
    model.session.prompts.push_back(vec![known, 999_999]);
    // A remap shorter than the session ids: the foreign id has no entry and
    // must be dropped from `prompts`, not kept as `NONE` next to the counts
    // that drop it. A surviving `NONE` would be written into the next
    // snapshot and make its decode reject the whole file.
    let remap = vec![0u32; known as usize + 1];
    let survived_remap = survived(|| {
        model.session.remap(&remap, &model.vocab);
        model
            .session
            .prompts
            .iter()
            .flat_map(|prompt| prompt.iter().copied())
            .collect::<Vec<u32>>()
    });
    assert_eq!(
        survived_remap,
        Some(vec![0]),
        "remap panicked or kept the unmapped id as a bogus entry"
    );
}
