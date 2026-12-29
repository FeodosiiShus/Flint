use editor::DiffStyleControls;
use gpui::{App, Context};

use super::BufferSearchBar;

impl BufferSearchBar {
    pub fn set_host_provides_diff_controls(&mut self, provides: bool, cx: &mut Context<Self>) {
        self.host_provides_diff_controls = provides;
        cx.notify();
    }

    pub(super) fn has_splittable_editor(&self) -> bool {
        !self.host_provides_diff_controls && self.splittable_editor.is_some()
    }

    pub(super) fn search_split_buttons(&self) -> Option<DiffStyleControls> {
        if !self.has_splittable_editor() {
            return None;
        }
        self.splittable_editor
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .map(DiffStyleControls::new)
    }

    pub(super) fn shows_collapse_expand_button(&self, cx: &App) -> bool {
        !self.host_provides_diff_controls && self.needs_expand_collapse_option(cx)
    }
}
