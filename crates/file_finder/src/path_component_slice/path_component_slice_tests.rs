use super::PathComponentSlice;

#[test]
fn test_path_elision() {
    macro_rules! check {
        ($path:expr, $budget:expr, $matches:expr, $expected:expr $(,)?) => {{
            let mut path = $path.to_owned();
            let slice = PathComponentSlice::new(&path);
            let matches: Vec<usize> = Vec::from_iter($matches);
            if let Some(range) = slice.elision_range($budget - 1, &matches) {
                path.replace_range(range, "…");
            }
            assert_eq!(path, $expected);
        }};
    }

    // Simple cases, mostly to check that different path shapes are handled gracefully.
    check!("p/a/b/c/d/", 6, [], "p/…/d/");
    check!("p/a/b/c/d/", 1, [2, 4, 6], "p/a/b/c/d/");
    check!("p/a/b/c/d/", 10, [2, 6], "p/a/…/c/d/");
    check!("p/a/b/c/d/", 8, [6], "p/…/c/d/");

    check!("p/a/b/c/d", 5, [], "p/…/d");
    check!("p/a/b/c/d", 9, [2, 4, 6], "p/a/b/c/d");
    check!("p/a/b/c/d", 9, [2, 6], "p/a/…/c/d");
    check!("p/a/b/c/d", 7, [6], "p/…/c/d");

    check!("/p/a/b/c/d/", 7, [], "/p/…/d/");
    check!("/p/a/b/c/d/", 11, [3, 5, 7], "/p/a/b/c/d/");
    check!("/p/a/b/c/d/", 11, [3, 7], "/p/a/…/c/d/");
    check!("/p/a/b/c/d/", 9, [7], "/p/…/c/d/");

    // If the budget can't be met, no elision is done.
    check!(
        "project/dir/child/grandchild",
        5,
        [],
        "project/dir/child/grandchild",
    );

    // The longest unmatched segment is picked for elision.
    check!(
        "project/one/two/X/three/sub",
        21,
        [16],
        "project/…/X/three/sub",
    );

    // Elision stops when the budget is met, even though there are more components in the chosen segment.
    // It proceeds from the end of the unmatched segment that is closer to the midpoint of the path.
    check!(
        "project/one/two/three/X/sub",
        21,
        [22],
        "project/…/three/X/sub",
    );

    // Cyrillic letters and an emoji take several bytes per component.
    check!("src/файл😀/foo/bar.rs", 24, [], "src/файл😀/…/bar.rs");
    check!("src/файл😀/foo/bar.rs", 23, [], "src/…/bar.rs");
    check!("src/файл😀/foo/bar.rs", 11, [], "src/…/bar.rs");
    check!("src/файл😀/foo/bar.rs", 10, [], "src/файл😀/foo/bar.rs");
}
