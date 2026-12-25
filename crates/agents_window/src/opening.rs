//! What the agents window needs before it opens.

use gpui::App;

use crate::thread_store::ThreadStore;

/// Reads the stored sessions ahead of the window that lists them.
pub(crate) fn prepare(cx: &mut App) {
    ThreadStore::global(cx);
}
