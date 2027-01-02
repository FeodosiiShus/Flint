//! A bogus word id must never close the editor: a restored snapshot can
//! carry ids that don't fit this vocabulary, and every table lookup in the
//! model has to survive them. Written against the public API as it was
//! before the panic-removal change, so it also runs on that code: a panic
//! on the old code becomes a failed assertion here, not a compile error.

use crate::ngram::{
    model::{Model, NONE, Params},
    snapshot, web,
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
fn follower_with_missing_count_does_not_panic() {
    let mut model = model();
    model.learn(
        "Будь ласка 🚀 перевірте парсер",
        "Будь ласка 🚀 перевірте парсер",
    );
    let w = model.vocab.find("ласка").expect("learned word");
    // Corrupt the parallel counts row, as a snapshot that lost it could:
    // `count` and `add` used to index `counts[at]` unconditionally.
    let counted = survived(|| {
        let list = model
            .counts
            .followers
            .iter_mut()
            .find(|list| list.ids.contains(&w))
            .expect("follower list with the known word");
        list.counts.clear();
        (list.count(w), list.add(w, 1.0))
    });
    assert_eq!(
        counted,
        Some((0.0, false)),
        "follower count lookup panicked on a missing count row"
    );
    let readded = survived(|| {
        model.learn(
            "будь ласка 🚀 перевірте парсер",
            "будь ласка 🚀 перевірте парсер",
        )
    });
    assert_eq!(
        readded,
        Some(()),
        "learning into a follower list with a missing count panicked"
    );
    // A new follower after the desync, a forget, and a snapshot round-trip
    // must stay parallel: `add`/`remove` used to insert/remove `counts` at
    // the ids position unconditionally.
    let mutated = survived(|| -> anyhow::Result<bool> {
        for list in &mut model.counts.followers {
            if list.ids.contains(&w) {
                list.counts.clear();
            }
        }
        model.learn("будь 🚀 zzzqq", "будь 🚀 zzzqq test");
        model.forget("ласка");
        let bytes = snapshot::encode(&model)?;
        let restored = snapshot::decode(&bytes, Params::default(), model.web)?;
        Ok(restored
            .counts
            .followers
            .iter()
            .all(|list| list.ids.len() == list.counts.len()))
    });
    assert_eq!(
        mutated.and_then(Result::ok),
        Some(true),
        "new follower, forget, or snapshot round-trip panicked or desynced"
    );
}

#[test]
fn corrupt_snapshot_headers_are_rejected() {
    let web = web::web_prior().expect("the built-in data decodes");
    // A valid magic with a truncated or wrong version is corrupt snapshot
    // data from disk: it must be an error, never a version 0 fallback.
    let mut magic = b"FLNGRAM\0".to_vec();
    magic.extend_from_slice(&u32::MAX.to_le_bytes());
    for input in [
        Vec::new(),
        b"FLNGRAM\0".to_vec(),
        b"FLNGRAM\0\x01\x00".to_vec(),
        magic,
    ] {
        assert!(
            snapshot::decode(&input, Params::default(), web).is_err(),
            "{input:?} was accepted as a snapshot"
        );
    }
    let mut truncated = snapshot::encode(&model()).expect("the model encodes");
    truncated.truncate(12);
    assert!(
        snapshot::decode(&truncated, Params::default(), web).is_err(),
        "header-only snapshot was accepted"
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
