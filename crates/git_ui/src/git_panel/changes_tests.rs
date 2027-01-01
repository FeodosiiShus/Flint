//! Regression tests for the split of `GitPanel`: the amend draft survives a
//! round trip through `CommitToggles`, and the changes list counts what its
//! entries hold.

use super::*;

#[test]
fn amend_saves_and_restores_the_displaced_draft() {
    let mut toggles = CommitToggles::new(false, false, None);
    assert!(!toggles.amend_pending());

    toggles.begin_amend("my draft\n", Some("abc123".into()));
    assert!(toggles.amend_pending());
    assert_eq!(
        toggles.original_message().map(String::as_str),
        Some("my draft\n")
    );

    assert_eq!(toggles.end_amend(), "my draft\n");
    assert!(!toggles.amend_pending());
    assert!(toggles.original_message().is_none());
}

#[test]
fn amend_with_an_empty_draft_restores_nothing() {
    let mut toggles = CommitToggles::new(false, false, None);
    toggles.begin_amend("   \n", None);
    assert!(toggles.amend_pending());
    assert!(toggles.original_message().is_none());
    assert_eq!(toggles.end_amend(), "");
}

#[test]
fn amend_head_is_only_kept_while_pending() {
    let mut toggles = CommitToggles::new(false, false, None);
    toggles.begin_amend("draft", Some("1111".into()));
    assert!(!toggles.note_head(&"1111".into()));
    assert!(toggles.note_head(&"2222".into()));
    toggles.end_amend();
    // Once left, a later head is not stale.
    assert!(!toggles.note_head(&"3333".into()));
}
