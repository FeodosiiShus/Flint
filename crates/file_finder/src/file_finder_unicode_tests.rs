use super::*;
use fuzzy_nucleo::PathMatch;
use std::path::PathBuf;
use util::{paths::PathStyle, rel_path::rel_path};

fn path_match(prefix: &str, path: &str, positions: &[usize]) -> PathMatch {
    PathMatch {
        score: 1.0,
        positions: positions.to_vec(),
        worktree_id: 7,
        path: rel_path(path).into(),
        path_prefix: rel_path(prefix).into(),
        distance_to_relative_ancestor: 0,
        is_dir: false,
    }
}

#[test]
fn test_unicode_search_query_and_path_labels() {
    let query = parse_file_search_query("папка/файл😀.rs:12:3");
    assert_eq!(query.raw_query, "папка/файл😀.rs:12:3");
    assert_eq!(query.path_query(), "папка/файл😀.rs");
    assert_eq!(query.path_position.path, PathBuf::from("папка/файл😀.rs"));
    assert_eq!(query.path_position.row, Some(12));
    assert_eq!(query.path_position.column, Some(3));

    let path_match = path_match("", "папка/файл😀.rs", &[0, 11, 13, 19, 23]);
    let (file_name, file_name_positions, full_path, path_positions) =
        path_match_labels(&path_match, PathStyle::Unix);
    assert_eq!(file_name, "файл😀.rs");
    assert_eq!(file_name_positions, vec![0, 2, 8, 12]);
    assert_eq!(full_path, "папка/");
    assert_eq!(path_positions, vec![0]);
}
