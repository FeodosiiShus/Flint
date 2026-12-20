use std::sync::Arc;

use settings::{SettingsFile, WorktreeId};
use util::rel_path::RelPath;

use super::{ActionLink, PROJECT, SettingsPageItem, SettingsUiFile, USER};

#[test]
fn file_mask_user_constants_are_distinct() {
    assert_ne!(USER, PROJECT);
}

#[test]
fn file_mask_user_contains_user() {
    assert!(USER.contains(USER));
}

#[test]
fn file_mask_user_does_not_contain_project() {
    assert!(!USER.contains(PROJECT));
}

#[test]
fn file_mask_project_contains_project() {
    assert!(PROJECT.contains(PROJECT));
}

#[test]
fn file_mask_project_does_not_contain_user() {
    assert!(!PROJECT.contains(USER));
}

#[test]
fn file_mask_or_contains_both() {
    let combined = USER | PROJECT;
    assert!(combined.contains(USER));
    assert!(combined.contains(PROJECT));
}

#[test]
fn file_mask_and_of_disjoint_masks_is_empty() {
    let empty = USER & PROJECT;
    assert!(!empty.contains(USER));
    assert!(!empty.contains(PROJECT));
}

#[test]
fn file_mask_and_of_same_mask_preserves_bits() {
    let intersected = (USER | PROJECT) & PROJECT;
    assert!(!intersected.contains(USER));
    assert!(intersected.contains(PROJECT));
}

#[test]
fn file_mask_debug_lists_user() {
    assert_eq!(format!("{:?}", USER), "FileMask(USER)");
}

#[test]
fn file_mask_debug_lists_local() {
    assert_eq!(format!("{:?}", PROJECT), "FileMask(LOCAL)");
}

#[test]
fn file_mask_debug_lists_both() {
    assert_eq!(format!("{:?}", USER | PROJECT), "FileMask(USER | LOCAL)");
}

#[test]
fn file_mask_debug_lists_empty() {
    assert_eq!(format!("{:?}", USER & PROJECT), "FileMask()");
}

#[test]
fn settings_ui_file_user_setting_type() {
    assert_eq!(SettingsUiFile::User.setting_type(), "User");
}

#[test]
fn settings_ui_file_project_setting_type() {
    let file = SettingsUiFile::Project((WorktreeId::from_usize(1), rel_path()));
    assert_eq!(file.setting_type(), "Project");
}

#[test]
fn settings_ui_file_user_worktree_id_is_none() {
    assert_eq!(SettingsUiFile::User.worktree_id(), None);
}

#[test]
fn settings_ui_file_project_worktree_id_is_some() {
    let file = SettingsUiFile::Project((WorktreeId::from_usize(7), rel_path()));
    assert_eq!(file.worktree_id(), Some(WorktreeId::from_usize(7)));
}

#[test]
fn settings_ui_file_user_converts_to_settings_file() {
    assert_eq!(SettingsUiFile::User.to_settings(), SettingsFile::User);
}

#[test]
fn settings_ui_file_project_converts_to_settings_file() {
    let location = (WorktreeId::from_usize(2), rel_path());
    let file = SettingsUiFile::Project(location.clone());
    assert_eq!(file.to_settings(), SettingsFile::Project(location));
}

#[test]
fn settings_ui_file_user_roundtrips_from_settings_file() {
    assert_eq!(
        SettingsUiFile::from_settings(SettingsFile::User),
        Some(SettingsUiFile::User)
    );
}

#[test]
fn settings_ui_file_project_roundtrips_from_settings_file() {
    let location = (WorktreeId::from_usize(4), rel_path());
    assert_eq!(
        SettingsUiFile::from_settings(SettingsFile::Project(location.clone())),
        Some(SettingsUiFile::Project(location))
    );
}

#[test]
fn settings_ui_file_from_default_settings_file_is_none() {
    assert_eq!(SettingsUiFile::from_settings(SettingsFile::Default), None);
}

#[test]
fn settings_ui_file_from_global_settings_file_is_none() {
    assert_eq!(SettingsUiFile::from_settings(SettingsFile::Global), None);
}

#[test]
fn settings_ui_file_user_mask_contains_user_only() {
    let mask = SettingsUiFile::User.mask();
    assert!(mask.contains(USER));
    assert!(!mask.contains(PROJECT));
}

#[test]
fn settings_ui_file_project_mask_contains_project_only() {
    let mask = SettingsUiFile::Project((WorktreeId::from_usize(1), rel_path())).mask();
    assert!(mask.contains(PROJECT));
    assert!(!mask.contains(USER));
}

#[test]
fn section_header_item_reports_header_text() {
    let item = SettingsPageItem::SectionHeader("General Settings");
    assert_eq!(item.header_text(), Some("General Settings"));
}

#[test]
fn section_header_item_debug_includes_text() {
    let item = SettingsPageItem::SectionHeader("General Settings");
    assert_eq!(format!("{item:?}"), "SectionHeader(General Settings)");
}

#[test]
fn action_link_item_has_no_header_text() {
    let item = SettingsPageItem::ActionLink(ActionLink {
        title: "Clear Background Images".into(),
        description: None,
        button_text: "Clear".into(),
        on_click: Arc::new(|_, _, _| {}),
        files: USER | PROJECT,
    });
    assert_eq!(item.header_text(), None);
}

#[test]
fn action_link_item_debug_includes_title() {
    let item = SettingsPageItem::ActionLink(ActionLink {
        title: "Clear Background Images".into(),
        description: None,
        button_text: "Clear".into(),
        on_click: Arc::new(|_, _, _| {}),
        files: USER,
    });
    assert_eq!(format!("{item:?}"), "ActionLink(Clear Background Images)");
}

fn rel_path() -> Arc<RelPath> {
    Arc::from(RelPath::from_unix_str("project").expect("valid relative path"))
}
