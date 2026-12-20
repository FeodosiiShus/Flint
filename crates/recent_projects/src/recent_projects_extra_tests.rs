use std::path::{Path, PathBuf};

use chrono::Utc;
use gpui::App;
use picker::PickerDelegate;
use workspace::{PathList, SerializedWorkspaceLocation, WorkspaceId};

use super::{
    OpenFolderEntry, OpenProjectEntry, ProjectPickerEntry, RecentProjectsDelegate, RecentWorkspace,
    highlights_for_path, is_selectable_entry,
};

macro_rules! highlight_case {
    ($name:ident, $path:expr, $positions:expr, $offset:expr, $file_name:expr, $file_positions:expr, $path_positions:expr) => {
        #[test]
        fn $name() {
            let (file_match, path_match) =
                highlights_for_path(Path::new($path), $positions, $offset);
            let file_name: Option<&str> = $file_name;
            match file_name {
                Some(expected_name) => {
                    let file_match = file_match.expect("file name match");
                    assert_eq!(file_match.text, expected_name);
                    assert_eq!(file_match.highlight_positions, $file_positions);
                }
                None => assert!(file_match.is_none()),
            }
            assert_eq!(path_match.highlight_positions, $path_positions);
        }
    };
}

highlight_case!(
    highlight_no_positions,
    "/a/b/file.rs",
    &[],
    0,
    Some("file.rs"),
    Vec::<usize>::new(),
    Vec::<usize>::new()
);
highlight_case!(
    highlight_position_in_directory_only,
    "/a/b/file.rs",
    &[0],
    0,
    Some("file.rs"),
    Vec::<usize>::new(),
    vec![0]
);
highlight_case!(
    highlight_filename_start,
    "/a/b/file.rs",
    &[5],
    0,
    Some("file.rs"),
    vec![0],
    vec![5]
);
highlight_case!(
    highlight_several_filename_positions,
    "/a/b/file.rs",
    &[5, 7, 11],
    0,
    Some("file.rs"),
    vec![0, 2, 6],
    vec![5, 7, 11]
);
highlight_case!(
    highlight_mixed_directory_and_filename_positions,
    "/a/b/file.rs",
    &[0, 5, 8, 12, 20],
    0,
    Some("file.rs"),
    vec![0, 3],
    vec![0, 5, 8]
);
highlight_case!(
    highlight_offset_shifts_positions_into_path,
    "/a/b/file.rs",
    &[10, 12],
    5,
    Some("file.rs"),
    vec![0, 2],
    vec![5, 7]
);
highlight_case!(
    highlight_offset_skips_earlier_positions,
    "/a/b/file.rs",
    &[0, 4, 5, 10],
    5,
    Some("file.rs"),
    vec![0],
    vec![0, 5]
);
highlight_case!(
    highlight_offset_equal_to_path_length_excludes_all,
    "/a/b/file.rs",
    &[12, 13],
    12,
    Some("file.rs"),
    Vec::<usize>::new(),
    vec![0, 1]
);
highlight_case!(
    highlight_offset_beyond_path,
    "/a/b/file.rs",
    &[20, 21],
    20,
    Some("file.rs"),
    Vec::<usize>::new(),
    vec![0, 1]
);
highlight_case!(
    highlight_plain_filename,
    "file",
    &[0, 2, 4],
    0,
    Some("file"),
    vec![0, 2],
    vec![0, 2]
);
highlight_case!(
    highlight_plain_filename_out_of_range_position,
    "file",
    &[0, 4, 5],
    0,
    Some("file"),
    vec![0],
    vec![0]
);
highlight_case!(
    highlight_trailing_directory_slash,
    "/a/",
    &[1, 2],
    0,
    Some("a"),
    vec![0],
    vec![1, 2]
);
highlight_case!(
    highlight_root_path_has_no_file_name,
    "/",
    &[0],
    0,
    None,
    Vec::<usize>::new(),
    vec![0]
);
highlight_case!(
    highlight_empty_path_has_no_file_name,
    "",
    &[],
    0,
    None,
    Vec::<usize>::new(),
    Vec::<usize>::new()
);
highlight_case!(
    highlight_unicode_filename_positions,
    "/a/é.rs",
    &[3, 5, 7],
    0,
    Some("é.rs"),
    vec![0, 2, 4],
    vec![3, 5, 7]
);
highlight_case!(
    highlight_unicode_in_directory,
    "/é/a",
    &[0, 3, 4],
    0,
    Some("a"),
    vec![0],
    vec![0, 3, 4]
);
highlight_case!(
    highlight_deep_path_filename,
    "/usr/local/bin/cargo",
    &[0, 15, 19],
    0,
    Some("cargo"),
    vec![0, 4],
    vec![0, 15, 19]
);
highlight_case!(
    highlight_chained_paths_second_path,
    "/first/second",
    &[14, 15, 19],
    7,
    Some("second"),
    vec![0, 1, 5],
    vec![7, 8, 12]
);
highlight_case!(
    highlight_duplicate_positions_preserved,
    "/a/b/file.rs",
    &[5, 5, 7],
    0,
    Some("file.rs"),
    vec![0, 0, 2],
    vec![5, 5, 7]
);
highlight_case!(
    highlight_dotfile,
    "/root/.env",
    &[6, 9],
    0,
    Some(".env"),
    vec![0, 3],
    vec![6, 9]
);
highlight_case!(
    highlight_file_with_spaces,
    "/root/my file.txt",
    &[6, 10],
    0,
    Some("my file.txt"),
    vec![0, 4],
    vec![6, 10]
);
highlight_case!(
    highlight_relative_path,
    "src/main.rs",
    &[4, 7],
    0,
    Some("main.rs"),
    vec![0, 3],
    vec![4, 7]
);
highlight_case!(
    highlight_path_with_multiple_dots,
    "/a/b/archive.tar.gz",
    &[5, 13],
    0,
    Some("archive.tar.gz"),
    vec![0, 8],
    vec![5, 13]
);
highlight_case!(
    highlight_path_string_trims_nothing,
    "/a/b/file.rs",
    &[5],
    0,
    Some("file.rs"),
    vec![0],
    vec![5]
);
highlight_case!(
    highlight_last_byte_of_filename,
    "/a/b/file.rs",
    &[11],
    0,
    Some("file.rs"),
    vec![6],
    vec![11]
);

#[test]
fn highlight_path_match_text_is_full_path() {
    let (_, path_match) = highlights_for_path(Path::new("/a/b/file.rs"), &[0, 5], 0);
    assert_eq!(path_match.text, "/a/b/file.rs");
}

#[test]
fn highlight_file_match_is_present_when_path_has_file_name() {
    let (file_match, _) = highlights_for_path(Path::new("/a/b/file.rs"), &[], 0);
    assert_eq!(file_match.expect("file").text, "file.rs");
}

fn note(kind: char) -> ProjectPickerEntry {
    match kind {
        'H' => ProjectPickerEntry::Header("Header".into()),
        'F' => ProjectPickerEntry::OpenFolder {
            index: 0,
            positions: Vec::new(),
        },
        'O' => ProjectPickerEntry::OpenProject(fuzzy_nucleo::StringMatch {
            candidate_id: 0,
            score: 0.0,
            positions: Vec::new(),
            string: Default::default(),
        }),
        'R' => ProjectPickerEntry::RecentProject(fuzzy_nucleo::StringMatch {
            candidate_id: 0,
            score: 0.0,
            positions: Vec::new(),
            string: Default::default(),
        }),
        _ => panic!("unknown layout kind"),
    }
}

fn layout(spec: &str) -> Vec<ProjectPickerEntry> {
    spec.chars().map(note).collect()
}

#[test]
fn selectable_entry_header_is_not_selectable() {
    assert!(!is_selectable_entry(&note('H')));
}

#[test]
fn selectable_entry_open_folder_is_selectable() {
    assert!(is_selectable_entry(&note('F')));
}

#[test]
fn selectable_entry_open_project_is_selectable() {
    assert!(is_selectable_entry(&note('O')));
}

#[test]
fn selectable_entry_recent_project_is_selectable() {
    assert!(is_selectable_entry(&note('R')));
}

fn empty_delegate(cx: &mut App) -> RecentProjectsDelegate {
    RecentProjectsDelegate::new(
        gpui::WeakEntity::new_invalid(),
        false,
        cx.focus_handle(),
        Vec::new(),
        Vec::new(),
    )
}

macro_rules! replacement_case {
    ($name:ident, $layout:expr, $deleted:expr, $prefer_previous:expr, $expected:expr) => {
        #[gpui::test]
        fn $name(cx: &mut App) {
            let mut delegate = empty_delegate(cx);
            delegate.filtered_entries = layout($layout);
            let actual =
                delegate.replacement_index_after_deletion($deleted, $prefer_previous, |entry| {
                    matches!(entry, ProjectPickerEntry::RecentProject(_))
                });
            assert_eq!(actual, $expected);
        }
    };
}

replacement_case!(replacement_recent_next_index, "HRRRH", 1, false, Some(1));
replacement_case!(
    replacement_recent_prefer_previous_with_none_before,
    "HRRRH",
    1,
    true,
    Some(1)
);
replacement_case!(replacement_recent_middle_next, "HRRRH", 2, false, Some(2));
replacement_case!(
    replacement_recent_middle_previous,
    "HRRRH",
    2,
    true,
    Some(1)
);
replacement_case!(replacement_recent_later_next, "HRRRH", 3, false, Some(3));
replacement_case!(replacement_recent_later_previous, "HRRRH", 3, true, Some(2));
replacement_case!(
    replacement_recent_header_tail_falls_back_to_previous,
    "HRRRH",
    4,
    false,
    Some(3)
);
replacement_case!(
    replacement_recent_header_tail_prefers_previous,
    "HRRRH",
    4,
    true,
    Some(3)
);
replacement_case!(
    replacement_no_recent_falls_back_to_folder_next,
    "HFOH",
    1,
    false,
    Some(1)
);
replacement_case!(
    replacement_no_recent_falls_back_to_folder_previous,
    "HFOH",
    1,
    true,
    Some(1)
);
replacement_case!(
    replacement_no_recent_falls_back_to_open_project_next,
    "HFOH",
    2,
    false,
    Some(2)
);
replacement_case!(
    replacement_no_recent_falls_back_to_folder_previous_from_project,
    "HFOH",
    2,
    true,
    Some(1)
);
replacement_case!(
    replacement_no_recent_falls_back_before_header,
    "HFOH",
    3,
    false,
    Some(2)
);
replacement_case!(
    replacement_no_recent_falls_back_before_header_previous,
    "HFOH",
    3,
    true,
    Some(2)
);
replacement_case!(
    replacement_only_headers_has_no_replacement,
    "HHH",
    1,
    false,
    None
);
replacement_case!(
    replacement_only_headers_previous_has_no_replacement,
    "HHH",
    1,
    true,
    None
);
replacement_case!(
    replacement_prefers_section_over_earlier_selectable,
    "HRFR",
    2,
    false,
    Some(3)
);
replacement_case!(
    replacement_prefers_previous_section_over_earlier_selectable,
    "HRFR",
    2,
    true,
    Some(1)
);
replacement_case!(
    replacement_fallback_skips_headers,
    "HFHO",
    2,
    false,
    Some(3)
);
replacement_case!(
    replacement_fallback_previous_skips_headers,
    "HFHO",
    2,
    true,
    Some(1)
);

fn recent_workspace(id: i64, paths: &[&str]) -> RecentWorkspace {
    let path_bufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let list = PathList::new(&path_bufs);
    RecentWorkspace {
        workspace_id: WorkspaceId::from_i64(id),
        location: SerializedWorkspaceLocation::Local,
        paths: list.clone(),
        identity_paths: list,
        timestamp: Utc::now(),
    }
}

fn open_folder(index: usize, path: &str) -> OpenFolderEntry {
    OpenFolderEntry {
        worktree_id: settings::WorktreeId::from_usize(index),
        name: format!("folder-{index}").into(),
        path: PathBuf::from(path),
        branch: None,
        is_active: false,
    }
}

fn open_project(paths: &[&str]) -> OpenProjectEntry {
    let path_bufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    OpenProjectEntry {
        workspace: gpui::WeakEntity::new_invalid(),
        paths: PathList::new(&path_bufs),
    }
}

#[gpui::test]
fn delegate_is_open_folder_matches_exact_path(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.open_folders = vec![open_folder(0, "/a"), open_folder(1, "/b")];
    assert!(delegate.is_open_folder(&recent_workspace(1, &["/a"])));
}

#[gpui::test]
fn delegate_is_open_folder_matches_any_workspace_path(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.open_folders = vec![open_folder(0, "/a"), open_folder(1, "/b")];
    assert!(delegate.is_open_folder(&recent_workspace(1, &["/x", "/b"])));
}

#[gpui::test]
fn delegate_is_open_folder_rejects_unrelated_path(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.open_folders = vec![open_folder(0, "/a")];
    assert!(!delegate.is_open_folder(&recent_workspace(1, &["/c"])));
}

#[gpui::test]
fn delegate_is_open_folder_false_without_open_folders(cx: &mut App) {
    let delegate = empty_delegate(cx);
    assert!(!delegate.is_open_folder(&recent_workspace(1, &["/a"])));
}

#[gpui::test]
fn delegate_is_open_in_this_window_matches_paths(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.open_projects = vec![open_project(&["/a", "/b"])];
    assert!(delegate.is_open_in_this_window(&recent_workspace(1, &["/a", "/b"])));
}

#[gpui::test]
fn delegate_is_open_in_this_window_rejects_subset(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.open_projects = vec![open_project(&["/a", "/b"])];
    assert!(!delegate.is_open_in_this_window(&recent_workspace(1, &["/a"])));
}

#[gpui::test]
fn delegate_is_open_in_this_window_rejects_different_paths(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.open_projects = vec![open_project(&["/a"])];
    assert!(!delegate.is_open_in_this_window(&recent_workspace(1, &["/z"])));
}

#[gpui::test]
fn delegate_is_open_in_this_window_false_without_projects(cx: &mut App) {
    let delegate = empty_delegate(cx);
    assert!(!delegate.is_open_in_this_window(&recent_workspace(1, &["/a"])));
}

#[gpui::test]
fn delegate_match_count_reflects_filtered_entries(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.filtered_entries = layout("HRR");
    assert_eq!(delegate.match_count(), 3);
}

#[gpui::test]
fn delegate_selected_index_defaults_to_zero(cx: &mut App) {
    let delegate = empty_delegate(cx);
    assert_eq!(delegate.selected_index(), 0);
}

#[gpui::test]
fn delegate_set_workspaces_replaces_existing_workspaces(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.set_workspaces(vec![recent_workspace(1, &["/a"])]);
    assert_eq!(delegate.workspaces.len(), 1);
    delegate.set_workspaces(vec![
        recent_workspace(1, &["/a"]),
        recent_workspace(2, &["/b"]),
    ]);
    assert_eq!(delegate.workspaces.len(), 2);
}
