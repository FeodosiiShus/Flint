use std::path::PathBuf;

use project::DirectoryItem;
use settings::ProjectPanelSortMode;

use crate::path_candidates;

#[test]
fn entries_are_listed_in_the_order_of_the_project_panel_sort_mode() {
    let children = [("c", false), ("b", true), ("a", false), ("d", true)].map(|(path, is_dir)| {
        DirectoryItem {
            path: PathBuf::from(path),
            is_dir,
        }
    });
    // The empty name is the entry for the root itself.
    let cases = [
        (ProjectPanelSortMode::DirectoriesFirst, false, "b d a c"),
        (ProjectPanelSortMode::FilesFirst, false, "a c b d"),
        (ProjectPanelSortMode::Mixed, false, "a b c d"),
        (ProjectPanelSortMode::FilesFirst, true, " a c b d"),
    ];
    for (sort_mode, is_root, expected) in cases {
        let candidates = path_candidates(is_root, children.to_vec(), sort_mode);
        let names: Vec<_> = candidates
            .iter()
            .map(|candidate| candidate.path.string.as_str())
            .collect();
        assert_eq!(names.join(" "), expected, "{sort_mode:?}, root {is_root}");
        assert!(
            candidates
                .iter()
                .enumerate()
                .all(|(index, candidate)| candidate.path.id == index)
        );
    }
}
