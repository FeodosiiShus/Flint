use super::*;
use crate::prompts::{RemovalKind, RemovalPrompt};

fn prompt_message(kind: RemovalKind, names: &[&str], dirty: usize) -> RemovalPrompt {
    ProjectPanel::build_removal_prompt(kind, names, dirty)
}

#[test]
fn removal_prompt_single_trash_message_and_metadata() {
    let prompt = prompt_message(RemovalKind::Trash, &["notes.txt"], 0);
    assert_eq!(prompt.message, "Do you want to trash “notes.txt”?");
    assert_eq!(prompt.detail, None);
    assert_eq!(prompt.confirmation_label, "Trash");
}

#[test]
fn removal_prompt_single_delete_message_and_metadata() {
    let prompt = prompt_message(RemovalKind::Delete, &["notes.txt"], 0);
    assert_eq!(
        prompt.message,
        "Are you sure you want to permanently delete “notes.txt”?"
    );
    assert_eq!(prompt.detail.as_deref(), Some("This cannot be undone."));
    assert_eq!(prompt.confirmation_label, "Delete");
}

#[test]
fn removal_prompt_two_files_lists_both() {
    let prompt = prompt_message(RemovalKind::Delete, &["a.txt", "b.txt"], 0);
    assert_eq!(
        prompt.message,
        "Are you sure you want to permanently delete the following 2 files?"
    );
    assert_eq!(
        prompt.detail.as_deref(),
        Some("a.txt\nb.txt\n\nThis cannot be undone.")
    );
    assert_eq!(prompt.confirmation_label, "Delete");
}

#[test]
fn removal_prompt_ten_files_does_not_truncate() {
    let names = [
        "f1.txt", "f2.txt", "f3.txt", "f4.txt", "f5.txt", "f6.txt", "f7.txt", "f8.txt", "f9.txt",
        "f10.txt",
    ];
    let prompt = prompt_message(RemovalKind::Trash, &names, 0);
    let detail = prompt.detail.as_deref().expect("the names show");
    assert!(detail.contains("f10.txt"));
    assert!(!detail.contains("file not shown"));
    assert!(!detail.contains("files not shown"));
}

#[test]
fn removal_prompt_eleven_files_truncates_one() {
    let names = [
        "f1.txt", "f2.txt", "f3.txt", "f4.txt", "f5.txt", "f6.txt", "f7.txt", "f8.txt", "f9.txt",
        "f10.txt", "f11.txt",
    ];
    let prompt = prompt_message(RemovalKind::Trash, &names, 0);
    let detail = prompt.detail.as_deref().expect("the names show");
    assert!(detail.contains(".. 1 file not shown"));
    assert!(!detail.contains("f11.txt"));
}

#[test]
fn removal_prompt_twelve_files_truncates_multiple() {
    let names = [
        "f1.txt", "f2.txt", "f3.txt", "f4.txt", "f5.txt", "f6.txt", "f7.txt", "f8.txt", "f9.txt",
        "f10.txt", "f11.txt", "f12.txt",
    ];
    let prompt = prompt_message(RemovalKind::Delete, &names, 0);
    assert_eq!(
        prompt.message,
        "Are you sure you want to permanently delete the following 12 files?"
    );
    let detail = prompt.detail.as_deref().expect("the names show");
    assert!(detail.contains(".. 2 files not shown"));
}

#[test]
fn removal_prompt_single_dirty_file_explains_lost_changes() {
    let prompt = prompt_message(RemovalKind::Trash, &["dirty.rs"], 1);
    assert_eq!(prompt.message, "Do you want to trash “dirty.rs”?");
    assert_eq!(
        prompt.detail.as_deref(),
        Some("It has unsaved changes, which will be lost.")
    );
}

#[test]
fn removal_prompt_multiple_files_one_dirty_uses_plural_wording() {
    let prompt = prompt_message(RemovalKind::Trash, &["a.rs", "b.rs"], 1);
    assert_eq!(
        prompt.detail.as_deref(),
        Some("a.rs\nb.rs\n\n1 of these has unsaved changes, which will be lost.")
    );
}

#[test]
fn removal_prompt_multiple_files_many_dirty_counts_them() {
    let prompt = prompt_message(RemovalKind::Trash, &["a.rs", "b.rs", "c.rs"], 3);
    assert_eq!(
        prompt.detail.as_deref(),
        Some("a.rs\nb.rs\nc.rs\n\n3 of these have unsaved changes, which will be lost.")
    );
}

#[test]
fn removal_prompt_single_file_with_two_dirty_count_uses_generic_wording() {
    let prompt = prompt_message(RemovalKind::Trash, &["a.rs"], 2);
    assert_eq!(
        prompt.detail.as_deref(),
        Some("2 of these have unsaved changes, which will be lost.")
    );
}

#[test]
fn removal_prompt_single_name_preserves_multiple_spaces() {
    let prompt = prompt_message(RemovalKind::Trash, &["two  words.txt"], 0);
    assert_eq!(prompt.message, "Do you want to trash “two  words.txt”?");
}

#[test]
fn removal_prompt_delete_keeps_detail_even_with_multiple_files() {
    let prompt = prompt_message(RemovalKind::Delete, &["a", "b", "c"], 2);
    assert_eq!(
        prompt.detail.as_deref(),
        Some(
            "a\nb\nc\n\nThis cannot be undone.\n\n2 of these have unsaved changes, which will be lost."
        )
    );
    assert_eq!(prompt.confirmation_label, "Delete");
}

#[test]
fn removal_prompt_trash_lists_many_files_on_a_card() {
    let prompt = prompt_message(RemovalKind::Trash, &["a", "b", "c", "d"], 0);
    assert_eq!(prompt.detail.as_deref(), Some("a\nb\nc\nd"));
    assert_eq!(prompt.confirmation_label, "Trash");
}

#[gpui::test]
async fn removal_prompt_detail_follows_prompt_style(cx: &mut TestAppContext) {
    init_test(cx);
    let prompt = prompt_message(RemovalKind::Delete, &["a.txt", "b.txt"], 0);
    let markdown = cx.update(|cx| prompt.shown_detail(cx));
    let expected =
        util::markdown::markdown_detail("```text\na.txt\nb.txt\n```\n\nThis cannot be undone.");
    assert_eq!(markdown.as_deref(), Some(expected.as_str()));

    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.workspace.use_system_prompts = Some(true);
        });
    });
    let plain = cx.update(|cx| prompt.shown_detail(cx));
    assert_eq!(
        plain.as_deref(),
        Some("a.txt\nb.txt\n\nThis cannot be undone.")
    );
}

#[test]
fn removal_prompt_zero_names_lists_empty_group() {
    let prompt = prompt_message(RemovalKind::Trash, &[] as &[&str], 0);
    assert_eq!(
        prompt.message,
        "Do you want to trash the following 0 files?"
    );
    assert_eq!(prompt.detail, None);
}
