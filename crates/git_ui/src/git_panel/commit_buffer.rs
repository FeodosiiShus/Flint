//! The commit message buffer the panel shows, also while a repository's own is loading.

use super::*;

/// The message after the repository's buffer takes over from the one shown while it loaded.
/// `typed` stays first, so that the cursor stays behind it. A draft that typing started from was
/// in view while it was edited, so what was made of it replaces it.
pub(super) fn merge_draft(typed: String, draft: String, started_with: &str) -> String {
    if typed.trim().is_empty() {
        draft
    } else if draft.trim().is_empty() || draft == typed || draft == started_with {
        typed
    } else {
        format!("{typed}\n\n{draft}")
    }
}
