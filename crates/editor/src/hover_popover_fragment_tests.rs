use super::line_number_from_fragment;

#[test]
fn a_link_fragment_names_the_first_line_it_contains() {
    let cases = [
        ("L1", Some(1)),
        ("L0012", Some(12)),
        ("#line42", Some(42)),
        ("12:7", Some(12)),
        ("L12,1-4,4", Some(12)),
        ("L4294967295", Some(u32::MAX)),
        ("L4294967296", None),
        ("L0", None),
        ("L", None),
        ("", None),
        ("section-name", None),
    ];

    for (fragment, line) in cases {
        assert_eq!(line_number_from_fragment(fragment), line, "{fragment:?}");
    }
}
