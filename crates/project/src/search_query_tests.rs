use std::{
    io::{Cursor, ErrorKind},
    ops::Range,
};

use client::proto;
use fs::FakeFs;
use gpui::TestAppContext;
use language::Buffer;
use serde_json::json;
use settings::SettingsStore;
use text::Rope;
use util::{
    path,
    paths::{PathMatcher, PathStyle},
    rel_path::RelPath,
};

use crate::{
    Project,
    search::{CLEARED_BLOCKS, DetectBuffers, MatchPositionHint, SearchQuery, SearchResult},
    search_history::{QueryInsertionBehavior, SearchHistory, SearchHistoryCursor},
};

fn empty_matcher() -> PathMatcher {
    PathMatcher::default()
}

fn text(
    pattern: &str,
    whole_word: bool,
    case_sensitive: bool,
    include_ignored: bool,
) -> SearchQuery {
    SearchQuery::text(
        pattern,
        whole_word,
        case_sensitive,
        include_ignored,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    )
    .unwrap()
}

fn regex(
    pattern: &str,
    whole_word: bool,
    case_sensitive: bool,
    include_ignored: bool,
    one_match_per_line: bool,
) -> SearchQuery {
    SearchQuery::regex(
        pattern,
        whole_word,
        case_sensitive,
        include_ignored,
        one_match_per_line,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    )
    .unwrap()
}

fn escaped(pattern: &str, whole_word: bool, case_sensitive: bool) -> SearchQuery {
    SearchQuery::escaped_regex(
        pattern,
        whole_word,
        case_sensitive,
        false,
        empty_matcher(),
        empty_matcher(),
        false,
        None,
    )
    .unwrap()
}

fn matcher(sources: &[&str]) -> PathMatcher {
    if sources.is_empty() {
        PathMatcher::default()
    } else {
        PathMatcher::new(sources.to_vec(), PathStyle::Unix).unwrap()
    }
}

fn match_query(include: &[&str], exclude: &[&str], match_full_paths: bool) -> SearchQuery {
    SearchQuery::text(
        "query",
        false,
        false,
        false,
        matcher(include),
        matcher(exclude),
        match_full_paths,
        None,
    )
    .unwrap()
}

fn proto_query(
    query: &str,
    is_regex: bool,
    whole_word: bool,
    case_sensitive: bool,
    include_ignored: bool,
) -> proto::SearchQuery {
    proto::SearchQuery {
        query: query.to_string(),
        regex: is_regex,
        whole_word,
        case_sensitive,
        include_ignored,
        files_to_include: Vec::new(),
        files_to_exclude: Vec::new(),
        match_full_paths: false,
        files_to_include_legacy: String::new(),
        files_to_exclude_legacy: String::new(),
    }
}

async fn search_in_buffer(
    cx: &mut TestAppContext,
    text: &str,
    query: &SearchQuery,
    subrange: Option<Range<usize>>,
) -> Vec<Range<usize>> {
    let snapshot = cx
        .update(|app| Buffer::build_snapshot(Rope::from(text), None, None, None, app))
        .await;
    query.search(&snapshot, subrange).await
}

fn detect(query: &SearchQuery, input: &[u8]) -> anyhow::Result<Option<MatchPositionHint>> {
    let mut reader = Cursor::new(input);
    smol::block_on(query.detect(&mut reader))
}

#[gpui::test]
async fn regex_with_context_finds_matches_in_large_files(cx: &mut TestAppContext) {
    let filler = "lorem ipsum dolor sit amet\n".repeat(60_000);
    let content = format!("{filler}xfoo foo\n");
    let end = filler.len();

    for (query, expected) in [
        (regex("foo", true, true, false, false), end + 5..end + 8),
        (escaped("foo", true, false), end + 5..end + 8),
        (
            regex("(?<=x)foo", false, true, false, false),
            end + 1..end + 4,
        ),
    ] {
        assert_eq!(
            query.detect(&mut Cursor::new(&content)).await.unwrap(),
            Some(MatchPositionHint::ByteOffset(expected.start))
        );
        assert_eq!(
            search_in_buffer(cx, &content, &query, None).await,
            vec![expected]
        );
    }
}

#[gpui::test]
async fn regex_with_endless_backtracking_gives_up(cx: &mut TestAppContext) {
    let query = regex("(?:a|a)+(?=b)c", false, true, false, false);
    let content = "a".repeat(64);
    assert!(query.detect(&mut Cursor::new(&content)).await.is_err());
    assert!(
        search_in_buffer(cx, &content, &query, None)
            .await
            .is_empty()
    );
}

#[test]
fn replacement_for_skips_text_that_is_not_a_match() {
    for query in [
        text("foo", false, true, false),
        escaped("foo", false, true),
        regex("foo", false, true, false, false),
    ] {
        let query = query.with_replacement("X".to_string());
        assert_eq!(query.replacement_for("a foo", 2..5).as_deref(), Some("X"));
        assert_eq!(query.replacement_for("hello world", 6..11), None);
        assert_eq!(query.replacement_for("a food", 2..6), None);
        assert_eq!(query.replacement_for("a foo", 2..2), None);
    }
}

#[test]
fn a_text_query_matches_by_case_and_whole_words() {
    for (pattern, haystack, case_sensitive, whole_word, expected) in [
        ("foo", "FOO foo", false, false, vec![0..3, 4..7]),
        ("Foo", "foo Foo", true, false, vec![4..7]),
        ("aa", "aaaa", false, false, vec![0..2, 2..4]),
        ("aa", "aaaa", false, true, vec![]),
        ("foo", "_foo foo_bar foobar barfoo", false, true, vec![]),
        ("foo", "foo-bar (foo)", false, true, vec![0..3, 9..12]),
        ("a.b", "a.b axb", true, false, vec![0..3]),
        ("a\r\nb", "x a\nb", true, false, vec![2..5]),
        ("", "abc", false, false, vec![]),
        ("CafE", "cafe CAFE", false, false, vec![0..4, 5..9]),
        ("café", "CAFÉ café", false, false, vec![0..5, 6..11]),
        ("café", "CAFÉ café", true, false, vec![6..11]),
        ("café", "café café", true, true, vec![0..5, 6..11]),
    ] {
        let query = text(pattern, whole_word, case_sensitive, false);
        assert_eq!(query.is_empty(), pattern.is_empty());
        assert_eq!(
            query.search_str(haystack),
            expected,
            "{pattern:?} in {haystack:?}"
        );
    }
}

#[test]
fn a_regex_query_matches_lines_and_backreferences() {
    for (pattern, haystack, whole_word, expected) in [
        ("^foo", "foo\nfoo\nbar", false, vec![0..3, 4..7]),
        ("foo$", "foo\nfoo\nbar", false, vec![0..3, 4..7]),
        ("a.c", "abc a\nc axc", false, vec![0..3, 8..11]),
        (
            "(\\w+)\\s+\\1",
            "hello hello world world",
            false,
            vec![0..11, 12..23],
        ),
        ("foo", "foo foobar barfoo (foo)", true, vec![0..3, 19..22]),
    ] {
        let query = regex(pattern, whole_word, true, false, false);
        assert_eq!(query.search_str(haystack), expected, "{pattern:?}");
    }
    let literal = escaped("a.b*", false, true);
    assert_eq!(literal.search_str("a.b* axb"), vec![0..4]);
    for pattern in ["(", "[abc", "a\\"] {
        let query = SearchQuery::regex(
            pattern,
            false,
            false,
            false,
            false,
            matcher(&[]),
            matcher(&[]),
            false,
            None,
        );
        assert!(query.is_err(), "{pattern}");
    }
}

#[test]
fn the_last_case_marker_in_a_regex_decides_about_case() {
    for (pattern, case_setting, case_sensitive) in [
        ("test\\C", false, true),
        ("test\\c", true, false),
        ("test\\c\\C", false, true),
        ("test\\C\\c", true, false),
        ("te\\Cst", false, true),
        ("tests\\\\C", false, false),
    ] {
        let query = regex(pattern, false, case_setting, false, false);
        assert_eq!(query.case_sensitive(), case_sensitive, "{pattern}");
        assert_eq!(query.as_str(), pattern);
    }
}

#[test]
fn include_and_exclude_globs_select_the_searched_files() {
    for (include, exclude, path, expected) in [
        (&[][..], &[][..], "src/main.rs", true),
        (&["src", "tests"][..], &[][..], "tests/unit.rs", true),
        (&["src"][..], &[][..], "srcfoo/main.rs", false),
        (&[][..], &["target"][..], "src/target/debug/app", false),
        (&["*.rs"][..], &["target"][..], "src/target/app.rs", false),
        (&[][..], &["target"][..], "src/targeted/app", true),
        (
            &["src"][..],
            &["src/generated"][..],
            "src/generated/code.rs",
            false,
        ),
        (
            &["src"][..],
            &["src/generated"][..],
            "src/main/generated.rs",
            true,
        ),
    ] {
        let query = match_query(include, exclude, false);
        assert!(!query.match_full_paths());
        assert!(match_query(include, exclude, true).match_full_paths());
        assert_eq!(
            query.match_path(RelPath::from_unix_str(path).unwrap()),
            expected,
            "{include:?} {exclude:?} {path}"
        );
        assert_eq!(
            query.filters_path(),
            !include.is_empty() || !exclude.is_empty()
        );
    }
}

#[test]
fn a_query_survives_the_trip_to_a_remote_host() {
    for query in [
        SearchQuery::text(
            "hello",
            true,
            true,
            true,
            matcher(&["src"]),
            matcher(&["dist"]),
            false,
            None,
        ),
        SearchQuery::regex(
            "foo\\d+",
            false,
            false,
            true,
            true,
            matcher(&["src"]),
            matcher(&[]),
            true,
            None,
        ),
    ] {
        let message = query.unwrap().to_proto();
        let restored = SearchQuery::from_proto(message.clone(), PathStyle::Unix).unwrap();
        assert_eq!(restored.to_proto(), message);
    }
}

#[test]
fn a_query_from_an_older_client_is_understood() {
    let mut message = proto_query("a\r\nb", false, false, false, false);
    message.files_to_include_legacy = "a, b,, c ".to_string();
    message.files_to_exclude = vec!["modern".to_string()];
    message.files_to_exclude_legacy = "legacy".to_string();
    let query = SearchQuery::from_proto(message.clone(), PathStyle::Unix).unwrap();
    assert_eq!(query.as_str(), "a\nb");
    assert_eq!(
        query.files_to_include().sources().collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
    assert_eq!(
        query.files_to_exclude().sources().collect::<Vec<_>>(),
        ["modern"]
    );
    message.files_to_include = vec!["[".to_string()];
    assert!(SearchQuery::from_proto(message, PathStyle::Unix).is_err());
}

#[test]
fn a_replacement_expands_captures_only_for_a_regex() {
    for (query, haystack, range, expected) in [
        (
            regex("(foo)(bar)", false, true, false, false).with_replacement("$2-$1".into()),
            "xxfoobar",
            2..8,
            "bar-foo",
        ),
        (
            regex("(a)(b)", false, true, false, false).with_replacement("$1\\n$2\\t".into()),
            "ab",
            0..2,
            "a\nb\t",
        ),
        (
            escaped("a.b", false, true).with_replacement("$1".into()),
            "a.b",
            0..3,
            "$1",
        ),
        // A replacement starting with a multi-byte character exercises the
        // first-character handling with Cyrillic letters and an emoji.
        (
            regex("(Ка)(😀)", false, true, false, false).with_replacement("Київ-😀-$2$1".into()),
            "xxКа😀",
            2..10,
            "Київ-😀-😀Ка",
        ),
    ] {
        assert_eq!(
            query.replacement_for(haystack, range).as_deref(),
            Some(expected)
        );
    }
    let without_replacement = regex("foo", false, true, false, false);
    assert_eq!(without_replacement.replacement_for("foo", 0..3), None);
}

#[test]
fn detecting_a_file_reports_where_the_first_match_is() {
    use MatchPositionHint::{ByteOffset, Line};
    for (query, content, expected) in [
        (text("", false, true, false), &b"needle\n"[..], None),
        (
            text("needle", false, true, false),
            b"a\r\nb\r\nneedle\r\n",
            Some(Line(2)),
        ),
        (
            text("NEEDLE", false, false, false),
            b"first\nneedle\n",
            Some(Line(1)),
        ),
        (text("a\nb", false, true, false), b"xxa\nbyy", Some(Line(0))),
        (text("a\nb", false, true, false), b"xxa\ncyy", None),
        (text("needle", false, true, false), b"", None),
        (
            regex("\\d+", false, true, false, false),
            b"abc123",
            Some(ByteOffset(3)),
        ),
        (
            regex("^bar$", false, true, false, false),
            b"foo\r\nbar",
            Some(ByteOffset(4)),
        ),
        (regex("foo", false, true, false, false), b"", None),
    ] {
        assert_eq!(
            detect(&query, content).unwrap(),
            expected,
            "{:?} in {content:?}",
            query.as_str()
        );
    }
    for query in [
        text("needle", false, true, false),
        regex("foo", false, true, false, false),
    ] {
        let error = detect(&query, b"abc\xff").unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<std::io::Error>()
                .map(|error| error.kind()),
            Some(ErrorKind::InvalidData)
        );
    }
}

#[gpui::test]
async fn searching_a_buffer_returns_ranges_within_the_searched_part(cx: &mut TestAppContext) {
    let digits = "a1 b2\nc3 d4";
    for (query, content, range, expected) in [
        (
            text("foo", true, true, false),
            "foo foobar foo",
            None,
            vec![0..3, 11..14],
        ),
        (
            text("foo", false, true, false),
            "xxfoo yyfoo",
            Some(6..11),
            vec![2..5],
        ),
        (text("", false, true, false), "anything", None, vec![]),
        (
            text("a\nb", false, true, false),
            "a\nb a\nb",
            None,
            vec![0..3, 4..7],
        ),
        (
            regex("\\d+", false, true, false, false),
            digits,
            None,
            vec![1..2, 4..5, 7..8, 10..11],
        ),
        (
            regex("\\d+", false, true, false, true),
            digits,
            None,
            vec![1..2, 7..8],
        ),
        (
            regex("^one$\\r?\\n", false, true, false, false),
            "one\r\ntwo\r\none\r\n",
            None,
            vec![0..5, 10..15],
        ),
    ] {
        let pattern = query.as_str().to_string();
        assert_eq!(
            search_in_buffer(cx, content, &query, range).await,
            expected,
            "{pattern:?}"
        );
    }
}

#[test]
fn the_search_history_keeps_the_newest_queries_up_to_its_limit() {
    use QueryInsertionBehavior::{AlwaysInsert, ReplacePreviousIfContains};
    for (limit, behavior, added, expected) in [
        (None, AlwaysInsert, &["a", "a", ""][..], &["", "a", "a"][..]),
        (Some(0), AlwaysInsert, &["a", "b"], &["b"]),
        (Some(2), AlwaysInsert, &["a", "b", "c"], &["c", "b"]),
        (
            None,
            ReplacePreviousIfContains,
            &["lang", "rust"],
            &["rust", "lang"],
        ),
        (
            None,
            ReplacePreviousIfContains,
            &["abc", "x", "abcx"],
            &["abcx", "abc"],
        ),
        (
            Some(2),
            ReplacePreviousIfContains,
            &["a", "ab", "c"],
            &["c", "ab"],
        ),
    ] {
        let mut history = SearchHistory::new(limit, behavior);
        let mut cursor = SearchHistoryCursor::default();
        for query in added {
            history.add(&mut cursor, query.to_string());
        }
        let mut entries = vec![history.current(&cursor).unwrap().to_string()];
        while let Some(entry) = history.previous(&mut cursor, &entries[entries.len() - 1]) {
            entries.push(entry.to_string());
        }
        assert_eq!(entries, expected, "{limit:?} {added:?}");
    }
}

#[test]
fn going_back_in_the_search_history_keeps_what_was_typed() {
    let mut history = SearchHistory::new(None, QueryInsertionBehavior::AlwaysInsert);
    let mut cursor = SearchHistoryCursor::default();
    assert_eq!(history.previous(&mut cursor, "draft"), None);
    assert_eq!(cursor.take_draft(), Some("draft".to_string()));
    assert_eq!(cursor.take_draft(), None);

    history.add(&mut cursor, "a".to_string());
    history.add(&mut cursor, "b".to_string());
    assert_eq!(history.previous(&mut cursor, "b"), Some("a"));
    assert_eq!(
        cursor.take_draft(),
        None,
        "the query is in the history already"
    );

    cursor.reset();
    assert_eq!(history.next(&mut cursor), None);
    assert_eq!(history.previous(&mut cursor, "b"), Some("b"));
    assert_eq!(history.previous(&mut cursor, "b"), Some("a"));
    assert_eq!(history.next(&mut cursor), Some("b"));
    assert_eq!(cursor.take_draft(), Some("b".to_string()));
}

#[test]
fn whole_word_non_ascii_case_insensitive_rejects_partial_words() {
    let query = text("мир", true, false, false);
    assert_eq!(query.search_str("мирный эмир МИР"), vec![22..28]);
}

#[test]
fn whole_word_checks_multi_byte_characters_without_panicking() {
    let query = text("😀", true, true, false);
    assert_eq!(query.search_str("😀 мир😀"), vec![0..4]);
    let query = text("мир", true, true, false);
    assert_eq!(query.search_str("😀мир 😀 мир"), vec![4..10, 16..22]);
}

#[test]
fn whole_word_applies_to_every_regex_alternative() {
    let query = regex("foo|bar", true, true, false, false);
    assert_eq!(
        query.search_str("food crowbar foo bar"),
        vec![13..16, 17..20]
    );
}

#[test]
fn whole_word_checks_the_edges_of_each_match_rather_than_of_the_pattern() {
    let query = regex("foo|@bar", true, true, false, false);
    assert_eq!(query.search_str("foo @bar"), vec![0..3, 4..8]);

    let query = regex("foo|bar[0-9]", true, true, false, false);
    assert_eq!(query.search_str("food bar1x"), Vec::<Range<usize>>::new());
}

#[gpui::test]
async fn whole_word_text_search_in_selection_sees_surrounding_text(cx: &mut TestAppContext) {
    let query = text("foo", true, true, false);
    assert_eq!(
        search_in_buffer(cx, "barfoo foo foobar", &query, Some(3..14)).await,
        vec![4..7]
    );
}

#[gpui::test]
async fn regex_search_in_selection_sees_surrounding_text(cx: &mut TestAppContext) {
    let query = regex("^foo|foo$", false, true, false, false);
    assert_eq!(
        search_in_buffer(cx, "barfoo foobar", &query, Some(3..10)).await,
        Vec::<Range<usize>>::new()
    );
}

#[test]
fn detect_forgets_the_last_file() {
    let filler = "lorem ipsum\n".repeat(20_000);
    let inputs = [
        format!("{filler}needle\n").into_bytes(),
        b"nee".to_vec(),
        b"dle\n".to_vec(),
        b"\n\nneedle".to_vec(),
        Vec::new(),
        b"needle \xff\n".to_vec(),
        filler.into_bytes(),
        b"one\ntwo needle\n".to_vec(),
    ];
    let query = text("needle", false, true, false);
    let mut buffers = DetectBuffers::default();
    for (index, input) in inputs.iter().enumerate() {
        let reused =
            smol::block_on(query.detect_with_buffers(&mut Cursor::new(input), &mut buffers));
        assert_eq!(reused.ok(), detect(&query, input).ok(), "input {index}");
    }
}

#[gpui::test]
async fn project_search_clears_memory_once_for_each_worker(cx: &mut TestAppContext) {
    const FILES: usize = 100;
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
    });
    let fs = FakeFs::new(cx.executor());
    let files = (0..FILES)
        .map(|index| (format!("{index}.txt"), json!(format!("needle {index}\n"))))
        .collect::<serde_json::Map<_, _>>();
    fs.insert_tree(path!("/root"), files.into()).await;
    let project = Project::test(fs, [path!("/root").as_ref()], cx).await;

    CLEARED_BLOCKS.set(0);
    let search = project.update(cx, |project, cx| {
        project.search(text("needle", false, true, false), cx)
    });
    let mut found_files = 0;
    while let Ok(result) = search.rx.recv().await {
        if let SearchResult::Buffer { ranges, .. } = result {
            assert_eq!(ranges.len(), 1);
            found_files += 1;
        }
    }
    assert_eq!(found_files, FILES);

    let cleared = CLEARED_BLOCKS.get();
    assert!(
        (1..=cx.executor().num_cpus()).contains(&cleared),
        "cleared {cleared} blocks for {FILES} files"
    );
}
