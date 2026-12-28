use gpui::App;

use super::{Editor, MAX_TAB_TITLE_LEN, path_for_buffer};

impl Editor {
    /// The folder a tab shows beside its title, to tell files of one name apart.
    pub(super) fn tab_description(
        &self,
        detail: usize,
        max_title_len: Option<usize>,
        cx: &App,
    ) -> Option<String> {
        let path = path_for_buffer(&self.buffer, detail, false, cx)?;
        let description = path.trim();
        if description.is_empty() {
            return None;
        }
        Some(util::truncate_and_trailoff(
            description,
            max_title_len.unwrap_or(MAX_TAB_TITLE_LEN),
        ))
    }
}
