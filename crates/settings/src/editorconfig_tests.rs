use std::path::PathBuf;
use std::sync::Arc;

use ec4rs::property::IndentSize;
use util::rel_path::{RelPath, rel_path};

use crate::{EditorconfigStore, InvalidSettingsError, LocalSettingsPath, WorktreeId};

fn arc_path(path: &str) -> Arc<RelPath> {
    Arc::from(RelPath::from_unix_str(path).expect("valid relative path"))
}

#[test]
fn editorconfig_invalid_ancestor_config_does_not_block_parent_config() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            Some("root = true\n\n[*]\nindent_size = 4\n"),
        )
        .unwrap();
    assert!(
        store
            .set_configs(
                worktree,
                LocalSettingsPath::InWorktree(arc_path("src")),
                Some("[unterminated\nindent_size = 4\n"),
            )
            .is_err()
    );
    let properties = store.properties(worktree, rel_path("src/main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(4))
    );
}

#[test]
fn editorconfig_internal_root_config_blocks_external_config() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/external").into()),
            Some("[*]\nindent_size = 2\n"),
        )
        .unwrap();
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            Some("root = true\n\n[*]\nindent_size = 6\n"),
        )
        .unwrap();
    let properties = store.properties(worktree, rel_path("main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(6))
    );
}

#[test]
fn editorconfig_external_root_config_resets_previous_external_properties() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/a").into()),
            Some("[*]\nindent_size = 4\nmax_line_length = 100\n"),
        )
        .unwrap();
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/a/b").into()),
            Some("root = true\n\n[*]\nindent_size = 8\n"),
        )
        .unwrap();
    let properties = store.properties(worktree, rel_path("main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(8))
    );
    assert!(
        properties
            .get_raw_for_key("max_line_length")
            .into_option()
            .is_none()
    );
}

#[test]
fn editorconfig_shared_external_config_survives_one_worktree_removal() {
    let mut store = EditorconfigStore::default();
    let first = WorktreeId::from_usize(1);
    let second = WorktreeId::from_usize(2);
    let external = LocalSettingsPath::OutsideWorktree(PathBuf::from("/external").into());
    for worktree in [first, second] {
        store
            .set_configs(worktree, external.clone(), Some("[*]\nindent_size = 3\n"))
            .unwrap();
    }
    store.remove_for_worktree(first);
    assert!(store.properties(first, rel_path("main.rs")).is_none());
    let properties = store.properties(second, rel_path("main.rs")).unwrap();
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(3))
    );
    store.remove_for_worktree(second);
    let (worktrees, external_paths, _) = store.test_state();
    assert!(worktrees.is_empty());
    assert!(external_paths.is_empty());
}

#[test]
fn editorconfig_local_editorconfig_settings_lists_external_and_internal() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/ext").into()),
            Some("[*]\nindent_size = 2\n"),
        )
        .unwrap();
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(arc_path("project")),
            Some("[*]\nindent_size = 4\n"),
        )
        .unwrap();
    let entries = store
        .local_editorconfig_settings(worktree)
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .any(|(path, _, _)| path.is_outside_worktree())
    );
    assert!(
        entries
            .iter()
            .any(|(path, _, _)| !path.is_outside_worktree())
    );
}

#[test]
fn editorconfig_remove_missing_config_is_noop() {
    let mut store = EditorconfigStore::default();
    let worktree = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree,
            LocalSettingsPath::InWorktree(arc_path("project")),
            None,
        )
        .unwrap();
    assert!(store.properties(worktree, rel_path("main.rs")).is_none());
}

#[test]
fn editorconfig_invalid_external_config_returns_error_with_path() {
    let mut store = EditorconfigStore::default();
    let error = store
        .set_configs(
            WorktreeId::from_usize(1),
            LocalSettingsPath::OutsideWorktree(PathBuf::from("/ext").into()),
            Some("[unterminated\nindent_size = 4\n"),
        )
        .unwrap_err();
    match error {
        InvalidSettingsError::Editorconfig { path, .. } => assert!(path.is_outside_worktree()),
        other => panic!("unexpected error: {other}"),
    }
}
