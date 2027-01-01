use std::sync::Arc;

use crate::{Predictor, SpellChecker, Suggestion, SuggestionKind};

/// Knows a few typos and dictionary words.
struct FakeSpellChecker;

impl SpellChecker for FakeSpellChecker {
    fn correction(&self, line: &str, word: &str) -> Option<String> {
        assert!(line.ends_with(word), "{word:?} does not end {line:?}");
        let corrected = match word {
            "recieve" => "receive",
            "Teh" => "The",
            "привіьт" => "привіт",
            "zorblequux" => "zorble",
            _ => return None,
        };
        Some(corrected.to_owned())
    }

    fn completions(&self, line: &str, prefix: &str) -> Vec<String> {
        assert!(line.ends_with(prefix), "{prefix:?} does not end {line:?}");
        let mut candidates = ["Xylographic", "xylophagous", "unrelated"]
            .map(str::to_owned)
            .to_vec();
        match prefix {
            "function" => candidates.push("functions".to_owned()),
            "end" => candidates.push("ends".to_owned()),
            "words" => candidates.push("wordsmith".to_owned()),
            "code" => candidates.push("codex".to_owned()),
            "base" => candidates.extend(["base".to_owned(), "based".to_owned()]),
            "advance" => candidates.extend(["advance".to_owned(), "advanced".to_owned()]),
            "commit" => candidates.extend(["commit".to_owned(), "committee".to_owned()]),
            "linter" => candidates.extend(["linter".to_owned(), "linters".to_owned()]),
            "popover" => candidates.extend(["popover".to_owned(), "popovers".to_owned()]),
            _ => {}
        }
        candidates
    }
}

fn predictor() -> Predictor {
    Predictor::open(None, Some(Arc::new(FakeSpellChecker))).expect("the built-in data decodes")
}

fn learned(prompts: &[&str]) -> Predictor {
    let mut predictor = predictor();
    for prompt in prompts {
        predictor.learn(prompt);
        predictor.learn(prompt);
    }
    predictor
}

fn inserts(predictor: &mut Predictor, before: &str) -> Vec<String> {
    predictor
        .suggest(before, "")
        .into_iter()
        .map(|suggestion| suggestion.insert)
        .collect()
}

fn first(predictor: &mut Predictor, before: &str) -> Option<String> {
    inserts(predictor, before).into_iter().next()
}

#[test]
fn completes_and_continues_what_was_learned_in_three_languages() {
    let mut predictor = learned(&[
        "please refactor the parser. Будь ласка перевірте модуль. Пожалуйста проверьте кнопку.",
    ]);
    for (before, expected) in [
        ("please refa", "ctor"),
        ("please refactor", " the parser"),
        ("please ", "refactor the parser"),
        ("Будь ласка переві", "рте"),
        ("Будь ласка ", "перевірте модуль"),
        ("будь ласка перевірте", " модуль"),
        ("Пожалуйста прове", "рьте"),
        ("Пожалуйста ", "проверьте кнопку"),
        ("please REFA", "CTOR"),
    ] {
        assert_eq!(
            first(&mut predictor, before).as_deref(),
            Some(expected),
            "{before:?}"
        );
    }
}

#[test]
fn accepting_word_by_word_and_kinds() {
    let mut predictor = learned(&["please refactor the parser"]);
    for (before, kind, first_word) in [
        ("please refa", SuggestionKind::Completion, "ctor"),
        ("please refactor", SuggestionKind::NextWords, " the"),
        ("please ", SuggestionKind::NextWords, "refactor"),
        ("please,", SuggestionKind::NextWords, " refactor"),
    ] {
        let suggestion = predictor.suggest(before, "").remove(0);
        assert_eq!(suggestion.kind, kind, "{before:?}");
        assert_eq!(suggestion.first_word(), first_word, "{before:?}");
        assert_eq!(suggestion.replace, 0, "{before:?}");
    }
    // Nothing is guessed at the start of a sentence, a line or the text.
    for before in ["", "Done. ", "please refactor\n"] {
        assert_eq!(predictor.suggest(before, ""), [], "{before:?}");
    }
}

#[test]
fn common_words_complete_before_anything_was_learned() {
    let mut predictor = predictor();
    assert!(predictor.is_empty());
    for (before, expected) in [
        ("I did it becau", "se"),
        ("будь лас", "ка"),
        ("большое спаси", "бо"),
    ] {
        assert_eq!(
            first(&mut predictor, before).as_deref(),
            Some(expected),
            "{before:?}"
        );
    }
}

#[test]
fn completions_respect_the_language_of_the_line() {
    let mut predictor = predictor();
    for (before, expected) in [
        ("эта функц", "ии"),
        ("добавь новую функц", "ии"),
        ("не работает кнопк", "у"),
        ("пожалуй", "ста"),
        ("цій функц", "ії"),
        ("ця функц", "ії"),
        ("будь ласка функц", "ії"),
        ("функц", "ії"),
        ("будь функц", "ії"),
    ] {
        assert_eq!(
            first(&mut predictor, before).as_deref(),
            Some(expected),
            "{before:?}"
        );
    }
    let mut predictor = learned(&["эта функция не работает"]);
    assert_eq!(
        first(&mut predictor, "эта функц").as_deref(),
        Some("ия"),
        "a taught Russian word"
    );
    let mut predictor = learned(&["ця функції не працюють"]);
    assert_eq!(
        first(&mut predictor, "ця функц").as_deref(),
        Some("ії"),
        "a taught Ukrainian word"
    );
}

#[test]
fn finished_words_do_not_gain_an_ending_unless_it_is_much_more_likely() {
    let mut predictor = predictor();
    for before in [
        "please check the function",
        "function",
        "end",
        "the end",
        "words",
        "code",
    ] {
        assert_eq!(
            inserts(&mut predictor, before),
            Vec::<String>::new(),
            "{before:?}"
        );
    }
    for (before, expected) in [
        ("please check the functi", "on"),
        ("functi", "on"),
        ("impleme", "ntation"),
        ("funct", "ion"),
    ] {
        assert_eq!(
            first(&mut predictor, before).as_deref(),
            Some(expected),
            "{before:?}"
        );
    }
    let mut predictor = learned(&["please check the function works"]);
    assert_eq!(
        inserts(&mut predictor, "please check the function"),
        [" works"],
        "the next taught word, not an ending"
    );
}

#[test]
fn reviewed_lines_offer_a_line_language_ending_or_nothing() {
    let mut fresh = predictor();
    for (before, expected) in [
        ("я не бачу функц", Some("ії")),
        ("я не працю", Some("є")),
        ("не потр", Some("ібно")),
        ("я не потр", Some("ібно")),
        ("я не мож", Some("е")),
        ("мені каж", Some("у")),
        ("мені пот", Some("рібно")),
        ("ці настро", Some("ї")),
        (
            "переведи слово привіт на русский и добавь функц",
            Some("ии"),
        ),
        ("для нас функц", Some("ії")),
        ("просто так функц", Some("ії")),
        ("агент не потр", Some("ібно")),
        ("агент не мож", Some("е")),
        ("цей аге", Some("нт")),
        ("доктор не мож", Some("е")),
        ("він през", Some("идент")),
        ("він гене", Some("рал")),
        ("цей жур", Some("нал")),
        ("о так функц", Some("ії")),
        ("це просто", None),
        ("він там", None),
        ("він один", None),
        ("цей план", None),
        ("цей код", None),
        ("это буде", Some("т")),
        ("мне каже", Some("тся")),
        ("мій доктор", None),
        ("knowledge base", None),
        ("cash advance", None),
        ("cvs commit", None),
        ("run the linter", None),
        ("add a popover", None),
    ] {
        match expected {
            Some(suffix) => assert_eq!(
                first(&mut fresh, before).as_deref(),
                Some(suffix),
                "{before:?}"
            ),
            None => assert_eq!(
                inserts(&mut fresh, before),
                Vec::<String>::new(),
                "{before:?}"
            ),
        }
    }
    let mut taught = predictor();
    taught.learn("функції не працюють");
    assert_eq!(
        first(&mut taught, "эта функц").as_deref(),
        Some("ии"),
        "a Ukrainian word taught in an earlier prompt does not win in a Russian line"
    );
    let mut taught = predictor();
    taught.learn("функции не работает");
    assert_eq!(
        first(&mut taught, "ця функц").as_deref(),
        Some("ії"),
        "a Russian word taught in an earlier prompt does not win in a Ukrainian line"
    );
    let mut taught = predictor();
    for _ in 0..20 {
        taught.learn("файл");
    }
    assert_eq!(
        first(&mut taught, "цей фай").as_deref(),
        Some("л"),
        "a shared word learned often still completes"
    );
    let mut taught = predictor();
    taught.learn("функціонал не працює");
    taught.learn("функціонал не працює");
    assert_eq!(
        first(&mut taught, "эта функц").as_deref(),
        Some("ии"),
        "a learned Ukrainian-spelled word does not win in a Russian line"
    );
    let mut taught = learned(&["деплой реліз"]);
    assert_eq!(
        first(&mut taught, "це деп").as_deref(),
        Some("лой"),
        "a learned Ukrainian word outside the lists completes in a Ukrainian line"
    );
    assert_eq!(
        first(&mut taught, "це рел").as_deref(),
        Some("із"),
        "a learned Ukrainian word outside the lists completes in a Ukrainian line"
    );
}

#[test]
fn secrets_paths_code_and_logs_are_never_stored() {
    for prompt in [
        "my password is zorblequux so keep it",
        "the API key: zorblequux works for me",
        "мій пароль zorblequux для входу",
        "please use sk-zorblequux for the request",
        "please look into /home/zorblequux/notes for me",
        "call `zorblequux` twice in the code please",
        "look at this\n```\nzorblequux\n```\nthanks a lot",
        "2026-01-02 12:00:00 zorblequux failed to start",
        "ERROR zorblequux is broken in this build",
        "    at zorblequux (main.js:10:5)",
        "open zorblequux.config in the editor please",
        "set the value NAME=zorblequux before running",
        "the value of user.zorblequux is wrong here",
    ] {
        let predictor = learned(&[prompt]);
        assert_eq!(predictor.model.vocab.find("zorblequux"), None, "{prompt:?}");
    }
    let mut predictor = learned(&["please check the zorblequux value"]);
    assert_eq!(
        first(&mut predictor, "check the zorbl").as_deref(),
        Some("equux")
    );
}

#[test]
fn one_off_typos_are_never_offered() {
    let mut predictor = predictor();
    predictor.learn("please check the iterastion count and the zqorbit value");
    for before in ["check the iterast", "the zq"] {
        let offered = inserts(&mut predictor, before);
        assert!(
            !offered.iter().any(|insert| insert.starts_with("ion")),
            "{offered:?}"
        );
        assert!(!offered.contains(&"orbit".to_owned()), "{offered:?}");
    }
}

#[test]
fn forgotten_words_stay_away_until_cleared() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("model");
    let mut predictor = Predictor::open(Some(path.clone()), None)?;
    for _ in 0..3 {
        predictor.learn("please check the zorblequux value");
    }
    predictor.forget("Zorblequux");
    predictor.forget("because");
    predictor.save()?;
    predictor.learn("please check the zorblequux value");
    predictor.save()?;
    let mut predictor = Predictor::open(Some(path.clone()), None)?;
    for before in [
        "check the zorbl",
        "check the ",
        "I did it becau",
        "zorblequux and then zorbl",
    ] {
        let offered = inserts(&mut predictor, before);
        assert!(
            !offered
                .iter()
                .any(|insert| insert.contains("zorble") || insert == "equux" || insert == "se"),
            "{before:?}: {offered:?}"
        );
    }
    predictor.clear()?;
    assert!(!path.exists());
    assert!(predictor.is_empty());
    assert_eq!(
        first(&mut predictor, "I did it becau").as_deref(),
        Some("se")
    );
    Ok(())
}

#[test]
fn saved_model_suggests_the_same_after_reopening() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("nested").join("model");
    let mut predictor = Predictor::open(Some(path.clone()), None)?;
    predictor.save()?;
    assert!(!path.exists(), "nothing changed, nothing to write");
    for _ in 0..3 {
        predictor.learn("please refactor the parser. Будь ласка перевірте модуль.");
    }
    let queries = ["please refa", "please ", "Будь ласка ", "the pars"];
    let before_saving = queries.map(|before| inserts(&mut predictor, before));
    predictor.save()?;
    let mut reopened = Predictor::open(Some(path.clone()), None)?;
    assert!(!reopened.is_empty());
    assert_eq!(
        queries.map(|before| inserts(&mut reopened, before)),
        before_saving
    );

    let bytes = std::fs::read(&path)?;
    for corrupt in [
        b"not a model".to_vec(),
        bytes[..bytes.len() - 7].to_vec(),
        Vec::new(),
    ] {
        std::fs::write(&path, corrupt)?;
        assert!(Predictor::open(Some(path.clone()), None)?.is_empty());
    }
    Ok(())
}

#[test]
fn misspelled_words_get_a_correction() {
    let mut predictor = predictor();
    for (before, replace, insert) in [
        ("I will recieve ", "recieve ".len(), "receive "),
        ("I will recieve, ", "recieve, ".len(), "receive, "),
        ("Teh.", "Teh.".len(), "The."),
        ("ну привіьт ", "привіьт ".len(), "привіт "),
    ] {
        assert_eq!(
            predictor.suggest(before, "").first(),
            Some(&Suggestion {
                replace,
                insert: insert.to_owned(),
                kind: SuggestionKind::Correction
            }),
            "{before:?}"
        );
    }
    for before in ["I will recieve\n", "I will receive ", "`recieve` "] {
        let corrections = predictor.suggest(before, "");
        assert!(
            corrections
                .iter()
                .all(|found| found.kind != SuggestionKind::Correction),
            "{before:?}"
        );
    }
    // A word the user keeps typing is theirs, not a typo.
    predictor.learn("please check the zorblequux value");
    predictor.learn("please check the zorblequux value");
    assert_eq!(predictor.suggest("the zorblequux ", "").len(), 1);
    assert_eq!(
        predictor.suggest("the zorblequux ", "")[0].kind,
        SuggestionKind::NextWords
    );
}

#[test]
fn the_dictionary_completes_what_the_model_cannot() {
    let mut predictor = predictor();
    assert_eq!(
        inserts(&mut predictor, "a xylogra"),
        ["phic"],
        "a candidate with another beginning is dropped"
    );
    assert!(!inserts(&mut predictor, "a xy").contains(&"lographic".to_owned()));
}

#[test]
fn typographic_apostrophes_are_part_of_the_word() {
    let mut predictor = learned(&["мій комп’ютер не працює"]);
    assert_eq!(first(&mut predictor, "мій комп’ю").as_deref(), Some("тер"));
    assert_eq!(
        first(&mut predictor, "це мій ’ ні, мій ").as_deref(),
        Some("комп’ютер не працює")
    );
}

#[test]
fn nothing_is_suggested_in_code_paths_commands_or_inside_words() {
    let mut predictor = learned(&["please refactor the parser"]);
    assert!(!predictor.suggest("please refa", "  \nand more").is_empty());
    for (before, after) in [
        ("please refa", "ctor"),
        ("please refa", " the old one"),
        ("please refa", "2"),
        ("call `please refa", ""),
        ("call `please refa", "` now"),
        ("```\nplease refa", ""),
        ("```\nplease refa", "\n```"),
        ("<code>please refa", "</code>"),
        ("/please refa", ""),
        ("see src/refa", ""),
        ("see user.refa", ""),
        ("see user@refa", ""),
        ("see my_refa", ""),
        ("see NAME=refa", ""),
        ("see $refa", ""),
        ("see a,refa", ""),
        ("see v2refa", ""),
        ("see theRefa", ""),
        ("see theRefa ", ""),
        ("see src/refactor ", ""),
    ] {
        assert_eq!(predictor.suggest(before, after), [], "{before:?} {after:?}");
    }
}

/// `cargo test --release -p predictive_text measures -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn measures_latency_and_heap() {
    let words: Vec<&str> = "please refactor the parser module and check why that build fails \
        then add a test for every function which reads the file before we write it again \
        будь ласка перевірте модуль який читає файл перед записом пожалуйста проверьте кнопку \
        и добавьте тест для каждой функции"
        .split_whitespace()
        .collect();
    let mut state = 1_u64;
    let mut random = move |limit: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) as usize % limit
    };
    let mut sentence = |length: usize| {
        let mut sentence = String::new();
        for _ in 0..length {
            // Squaring skews towards the first words, like real text.
            let at = random(words.len()) * random(words.len()) / words.len();
            sentence.push_str(words[at]);
            sentence.push(' ');
        }
        sentence
    };
    let started = std::time::Instant::now();
    let mut predictor = predictor();
    println!("open: {:?}", started.elapsed());
    let started = std::time::Instant::now();
    for _ in 0..5_000 {
        predictor.learn(&sentence(12));
    }
    println!("learned 5000 sentences: {:?}", started.elapsed());
    let mut times = Vec::new();
    for round in 0..2_000 {
        let text = sentence(20);
        let mut at = text.len() * (round % 10 + 1) / 11;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let started = std::time::Instant::now();
        std::hint::black_box(predictor.suggest(&text[..at], ""));
        times.push(started.elapsed());
    }
    times.sort_unstable();
    println!(
        "suggest p50 {:?} p99 {:?} max {:?}",
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
    let heap = predictor.model.heap_bytes()
        + predictor.query.heap_bytes()
        + predictor.model.web.heap_bytes();
    println!("heap: {:.1} MB", heap as f64 / 1e6);
}

#[test]
fn corrupt_tables_do_not_panic() {
    let mut predictor = predictor();
    predictor.learn("please check the function works 🚀");
    predictor.learn("please check the function works 🚀");
    let model = &mut predictor.model;
    // Pair indexes past the totals, as a corrupt snapshot could carry.
    model.trigrams.pair_total.clear();
    model.trigrams.pair_types.clear();
    model.prune_trigrams();
    model.forget("привіт");
    // Overflow words fold into the sorted base on compaction.
    for i in 0..5000 {
        predictor.learn(&format!("zqx{i} wobble please"));
    }
    predictor.learn("будь ласка перевірте модуль 🚀");
    predictor.learn("будь ласка перевірте модуль 🚀");
    let inserts = inserts(&mut predictor, "будь ласка переві");
    assert_eq!(
        inserts.first().map(String::as_str),
        Some("рте"),
        "{inserts:?}"
    );
}

#[test]
fn corrupt_web_indices_do_not_panic() {
    let web = crate::ngram::web::web_prior().expect("the built-in data decodes");
    for id in [usize::MAX, 1 << 40] {
        assert!(!web.in_dict(id));
        assert!(!web.trusted("anything", Some(id)));
        assert!(!web.is_ukrainian_only(id));
        assert!(!web.is_russian_only(id));
        assert_eq!(web.slot(id), crate::ngram::web::NO_SLOT);
        assert_eq!(web.rows(u32::MAX), web.rows(crate::ngram::web::NO_SLOT));
        assert_eq!(web.prob_of(u32::MAX, 7), 0.0);
        assert_eq!(web.words.get(id), "");
    }
    assert_eq!(
        web.blocked_p0(
            usize::MAX,
            usize::MAX,
            crate::ngram::web::LineLanguage::Russian
        ),
        0.0
    );
    assert_eq!(
        web.blocked_p0(0, usize::MAX, crate::ngram::web::LineLanguage::Ukrainian),
        web.blocked_p0(0, web.len(), crate::ngram::web::LineLanguage::Ukrainian)
    );
    // An id greater than every follower of a slot must not borrow the next
    // slot's first row.
    let next_slot = (0..web.len()).find_map(|ctx| {
        let slot = web.slot(ctx);
        if slot == crate::ngram::web::NO_SLOT {
            return None;
        }
        let (_, hi) = web.rows(slot);
        let next_hi = web.rows(slot + 1).1;
        let last = web.follower.get(hi.wrapping_sub(1)).copied();
        let first_next = web.follower.get(hi).copied();
        match (last, first_next) {
            (Some(last), Some(first)) if first > last && hi < next_hi => Some((slot, first)),
            _ => None,
        }
    });
    let Some((slot, first_next)) = next_slot else {
        panic!("no slot with a following slot starting above its last follower");
    };
    assert_eq!(web.prob_of(slot, first_next), 0.0);
    assert_ne!(web.prob_of(slot + 1, first_next), 0.0);
}

#[test]
fn out_of_range_vocabulary_ids_do_not_panic() {
    // A vocabulary id outside the interning table (as a corrupt snapshot or a
    // stale session id can supply) must yield no word, not slice the text.
    let vocab = crate::ngram::model::Model::new(
        crate::ngram::model::Params::default(),
        crate::ngram::web::web_prior().expect("the built-in data decodes"),
    )
    .vocab;
    for id in [u32::MAX, vocab.len() as u32, vocab.len() as u32 + 17] {
        assert_eq!(vocab.word(id), "", "id {id} is out of range");
    }
    let known = vocab
        .find("привіт")
        .or_else(|| vocab.find("because"))
        .expect("a common word is interned");
    assert!(!vocab.word(known).is_empty());
    assert_eq!(vocab.find("🚀привіт"), None);
}

#[test]
fn corrupt_snapshot_decode_does_not_panic() {
    let web = crate::ngram::web::web_prior().expect("the built-in data decodes");
    let mut model = crate::ngram::model::Model::new(crate::ngram::model::Params::default(), web);
    model.learn(
        "будь ласка перевірте модуль 🚀",
        "будь ласка перевірте модуль 🚀",
    );
    model.learn("please check parser 🙂", "please check parser 🙂");
    let bytes = crate::ngram::snapshot::encode(&model).expect("encode");
    let decoded =
        crate::ngram::snapshot::decode(&bytes, crate::ngram::model::Params::default(), web);
    assert!(decoded.is_ok());

    for cut in [0, 1, 7, 8, 11, 12, bytes.len().saturating_sub(1)] {
        let _ = crate::ngram::snapshot::decode(
            &bytes[..cut],
            crate::ngram::model::Params::default(),
            web,
        );
    }

    let mut bad_magic = bytes.clone();
    if let Some(b) = bad_magic.get_mut(0) {
        *b ^= 0xff;
    }
    let _ = crate::ngram::snapshot::decode(&bad_magic, crate::ngram::model::Params::default(), web);

    let mut bad_version = bytes.clone();
    for i in 8..12 {
        if let Some(b) = bad_version.get_mut(i) {
            *b = 0xff;
        }
    }
    let _ =
        crate::ngram::snapshot::decode(&bad_version, crate::ngram::model::Params::default(), web);

    let mut bad_payload = bytes.clone();
    if let Some(b) = bad_payload.last_mut() {
        *b ^= 0xff;
    }
    let _ =
        crate::ngram::snapshot::decode(&bad_payload, crate::ngram::model::Params::default(), web);
}

#[test]
fn word_boundary_helpers_tolerate_bad_byte_indexes() {
    // A byte index inside a multi-byte letter, or past the end of the line,
    // used to panic in `line[..start]` / `line[end..]`. `при` is two bytes per
    // letter and `🚀` is four, so 1, 3 and 2 below fall inside a character.
    for (line, start, expected) in [
        ("привіт", 0, true),
        ("привіт", 1, true),
        ("🚀привіт", 2, true),
        ("привіт", 100, true),
        ("a/b", 2, false),
        ("a привіт", 4, false),
        ("🚀 word", 5, true),
        ("", 0, true),
        ("", 3, true),
    ] {
        assert_eq!(
            crate::prose::may_precede_word(line, start),
            expected,
            "{line:?} at {start}"
        );
    }
    for (line, start, end, expected) in [
        ("a привіт b", 2, 14, "привіт"),
        ("a привіт b", 3, 14, "a привіт"),
        ("a привіт b", 2, 13, "привіт b"),
        ("a привіт b", 100, 200, "a привіт b"),
        ("🚀 привіт", 5, 17, "привіт"),
        ("a 🚀b c", 6, 7, "🚀b"),
        ("", 0, 0, ""),
        ("привіт", 0, 12, "привіт"),
    ] {
        assert_eq!(
            crate::prose::token_around(line, start, end),
            expected,
            "{line:?} {start}..{end}"
        );
    }
}

#[test]
fn prose_masking_and_redaction_survive_multibyte_text() {
    // Masking replaces each byte of a span with a space, emoji included.
    assert_eq!(
        crate::prose::mask_non_prose("`🚀привіт` світе"),
        format!("{} світе", " ".repeat(18))
    );
    assert_eq!(crate::prose::mask_non_prose(""), "");
    assert_eq!(crate::prose::mask_non_prose("привіт 🚀"), "привіт 🚀");
    let spans: Vec<(usize, usize)> = crate::prose::prose_words("привіт 🚀 світе")
        .iter()
        .map(|word| (word.start, word.end))
        .collect();
    assert_eq!(spans, [(0, 12), (18, 28)]);
    assert!(crate::prose::prose_words("").is_empty());
    // Everything after a secret keyword on the line is hidden, byte for byte:
    // a space, the four-byte emoji, a space and ten ASCII letters.
    assert_eq!(
        crate::secrets::redact("мій пароль 🚀 zorblequux"),
        format!("мій пароль{}", "#".repeat(16))
    );
    assert_eq!(crate::secrets::redact(""), "");
    assert_eq!(crate::secrets::redact("привіт 🚀 світе"), "привіт 🚀 світе");
}

#[test]
fn suggestions_and_first_word_survive_empty_and_emoji_text() {
    let mut predictor = predictor();
    for before in ["", "🚀", "   ", "привіт 🚀"] {
        assert_eq!(predictor.suggest(before, ""), [], "{before:?}");
    }
    let mut predictor = learned(&["будь ласка 🚀 перевірте модуль"]);
    assert_eq!(
        first(&mut predictor, "будь ласка 🚀 переві").as_deref(),
        Some("рте")
    );
    for (insert, expected) in [
        ("🚀привіт світе", "🚀привіт"),
        ("  світе", "  світе"),
        ("🚀🚀", "🚀🚀"),
        ("", ""),
    ] {
        let suggestion = Suggestion {
            replace: 0,
            insert: insert.to_owned(),
            kind: SuggestionKind::Completion,
        };
        assert_eq!(suggestion.first_word(), expected, "{insert:?}");
    }
}

/// Goes through the real `NSSpellChecker`, whose first answer can take longer
/// than the checker waits.
#[cfg(target_os = "macos")]
#[test]
fn the_system_spell_checker_answers_from_several_threads() {
    use std::time::{Duration, Instant};

    let spell = crate::system_spell_checker().expect("macOS has a spelling service");
    let timed = |question: &dyn Fn() -> bool| {
        let start = Instant::now();
        let answered = question();
        let elapsed = start.elapsed();
        println!("answered {answered} after {elapsed:?}");
        assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
        answered
    };
    let eventually = |question: &dyn Fn() -> bool| {
        (0..50).any(|_| {
            let answered = timed(question);
            if !answered {
                std::thread::sleep(Duration::from_millis(100));
            }
            answered
        })
    };
    let corrects = || spell.correction("I will recieve", "recieve").as_deref() == Some("receive");

    assert!(eventually(&corrects), "no correction of a misspelled word");
    // The runner of CI has no completions in any language, so what a Mac in
    // use offers is not asserted: only that asking returns in time.
    timed(&|| !spell.completions("Please implem", "implem").is_empty());
    assert_eq!(spell.correction("I will receive", "receive"), None);
    // The word's range is counted in UTF-16 units, which the emoji takes two of.
    for (line, word) in [
        ("перевір 🚀 будь ласка recieve", "recieve"),
        ("🚀 перевір", "перевір"),
        ("recieve", "recieve"),
        ("", ""),
    ] {
        timed(&|| spell.correction(line, word).is_some());
        timed(&|| !spell.completions(line, word).is_empty());
    }
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                for _ in 0..10 {
                    let spell = &spell;
                    assert_eq!(spell.correction("I will receive", "receive"), None);
                    spell.completions("Please implem", "implem");
                }
            });
        }
    });
}
