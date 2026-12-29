use std::path::{Path, PathBuf};

use chrono::Utc;
use gpui::App;
use workspace::{PathList, SerializedWorkspaceLocation, WorkspaceId};

use super::{
    OpenFolderEntry, OpenProjectEntry, ProjectPickerEntry, RecentProjectsDelegate, RecentWorkspace,
    highlights_for_path,
};

fn entry(kind: char) -> ProjectPickerEntry {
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
    spec.chars().map(entry).collect()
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

#[test]
fn matched_characters_are_highlighted_in_the_path_and_in_the_file_name() {
    // path, matched positions, where the path starts in the matched text,
    // then the positions in the file name and in the path
    type Case = (
        &'static str,
        &'static [usize],
        usize,
        Option<&'static [usize]>,
        &'static [usize],
    );
    let cases: [Case; 4] = [
        (
            "/a/b/file.rs",
            &[0, 5, 8, 12, 20],
            0,
            Some(&[0, 3]),
            &[0, 5, 8],
        ),
        ("/a/b/file.rs", &[0, 4, 5, 10], 5, Some(&[0]), &[0, 5]),
        ("/é/a", &[0, 3, 4], 0, Some(&[0]), &[0, 3, 4]),
        ("/", &[0], 0, None, &[0]),
    ];
    for (path, matched, start, in_file_name, in_path) in cases {
        let (file_name, full_path) = highlights_for_path(Path::new(path), matched, start);
        assert_eq!(
            file_name.map(|file_name| file_name.highlight_positions),
            in_file_name.map(<[usize]>::to_vec),
            "{path} {matched:?}"
        );
        assert_eq!(full_path.highlight_positions, in_path, "{path} {matched:?}");
        assert_eq!(full_path.text, path);
    }
}

#[gpui::test]
fn after_a_deletion_the_selection_stays_in_the_recent_projects(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    // Header, open Folder, Open project, Recent project.
    let cases = [
        ("HRRRH", 2, false, Some(2)),
        ("HRRRH", 2, true, Some(1)),
        ("HRRRH", 4, false, Some(3)),
        ("HRFR", 2, false, Some(3)),
        ("HRFR", 2, true, Some(1)),
        ("HFHO", 2, false, Some(3)),
        ("HHH", 1, false, None),
    ];
    for (entries, deleted, prefer_previous, expected) in cases {
        delegate.filtered_entries = layout(entries);
        let replacement =
            delegate.replacement_index_after_deletion(deleted, prefer_previous, |entry| {
                matches!(entry, ProjectPickerEntry::RecentProject(_))
            });
        assert_eq!(
            replacement, expected,
            "{entries} {deleted} {prefer_previous}"
        );
    }
}

#[gpui::test]
fn a_recent_workspace_that_is_already_open_is_recognized(cx: &mut App) {
    let mut delegate = empty_delegate(cx);
    delegate.open_folders = vec![open_folder(0, "/folder")];
    delegate.open_projects = vec![open_project(&["/a", "/b"])];

    assert!(delegate.is_open_folder(&recent_workspace(1, &["/x", "/folder"])));
    assert!(!delegate.is_open_folder(&recent_workspace(1, &["/a"])));
    assert!(delegate.is_open_in_this_window(&recent_workspace(1, &["/a", "/b"])));
    assert!(!delegate.is_open_in_this_window(&recent_workspace(1, &["/a"])));
}
