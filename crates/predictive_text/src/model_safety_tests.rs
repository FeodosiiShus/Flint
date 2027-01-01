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
    // Keep the whole session inside the capacity so nothing is evicted, and
    // compare the raw range, foreign id included: the fix drops that id on
    // restore, so before it the range carries it (word "" sorts before any
    // prefix and the hit leaks into ranges it should not be in).
    let hits = survived(|| {
        model.restore_session(vec![vec![known, 424_242]]);
        model
            .session
            .range("", &model.vocab)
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
