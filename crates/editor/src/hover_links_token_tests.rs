use super::{surrounding_filename_in_text, url_token_bounds};

fn url(text: &str, offset: usize) -> Option<&str> {
    url_token_bounds(offset, text[..offset].chars().rev(), text[offset..].chars())
        .map(|(start, end)| &text[start..end])
}

fn filename(text: &str, offset: usize) -> Option<(&str, String)> {
    surrounding_filename_in_text(offset, text[..offset].chars().rev(), text[offset..].chars())
        .map(|(start, end, filename)| (&text[start..end], filename))
}

#[test]
fn the_url_token_around_an_offset_ends_at_any_whitespace() {
    let cases = [
        ("see https://a.test/path next", "inside the token", 8),
        ("https://a.test/path", "the whole buffer", 0),
        ("see https://a.test/path", "the end of the token", 23),
        ("x\u{2003}https://a.test/path", "after a wide space", 9),
    ];

    for (text, name, offset) in cases {
        let expected = text
            .split_whitespace()
            .find(|word| word.starts_with("https"));
        assert_eq!(url(text, offset), expected, "{name}");
    }
}

#[test]
fn tokens_from_2048_bytes_on_are_not_searched_for_links() {
    let longest = "a".repeat(2047);
    let too_long = "a".repeat(2048);
    let multibyte = "é".repeat(2048);

    assert_eq!(url(&longest, longest.len()), Some(longest.as_str()));
    assert_eq!(url(&too_long, too_long.len()), None);
    assert_eq!(url(&multibyte, multibyte.len()), None);
    assert_eq!(
        filename(&longest, longest.len()),
        Some((longest.as_str(), longest.clone()))
    );
    assert_eq!(filename(&too_long, too_long.len()), None);
    assert_eq!(filename(&multibyte, multibyte.len()), None);
}

#[test]
fn an_apostrophe_inside_a_file_name_stays_part_of_it() {
    for (text, offset) in [
        ("don't.rs", 8),
        ("don't.rs", 3),
        ("open don't.rs now", 8),
        ("\"don't.rs\"", 5),
    ] {
        assert_eq!(
            filename(text, offset),
            Some(("don't.rs", "don't.rs".to_string())),
            "{text:?} at {offset}"
        );
    }
}

#[test]
fn single_quotes_are_stripped_but_backticks_and_parentheses_are_kept() {
    let cases = [
        ("'file.txt'", Some("file.txt")),
        ("`file.txt`", Some("`file.txt`")),
        ("(file.txt)", Some("(file.txt)")),
        ("\"\"", None),
        ("   ", None),
    ];

    for (text, expected) in cases {
        assert_eq!(
            filename(text, 1).map(|(_, filename)| filename).as_deref(),
            expected,
            "{text:?}"
        );
    }
}
