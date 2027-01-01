use std::rc::Rc;

use gpui::{Context, ScrollStrategy, UniformListScrollHandle};

use super::*;

pub(crate) struct TreeDisplay {
    rows: Option<Rc<[TreeRow]>>,
    scroll: UniformListScrollHandle,
    pending_reveal: Option<PathBuf>,
    requested: bool,
    opened_by_browse_files: bool,
}

impl TreeDisplay {
    pub(in crate::inspector) fn new() -> Self {
        Self {
            rows: None,
            scroll: UniformListScrollHandle::new(),
            pending_reveal: None,
            requested: false,
            opened_by_browse_files: false,
        }
    }

    pub(in crate::inspector) fn cached_rows(&self) -> Option<Rc<[TreeRow]>> {
        self.rows.clone()
    }

    pub(in crate::inspector) fn store_rows(&mut self, rows: Rc<[TreeRow]>) {
        self.rows = Some(rows);
    }

    pub(in crate::inspector) fn invalidate_rows(&mut self) {
        self.rows = None;
    }

    pub(in crate::inspector) fn scroll_handle(&self) -> &UniformListScrollHandle {
        &self.scroll
    }

    pub(in crate::inspector) fn scroll_to_top(&self) {
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    pub(in crate::inspector) fn scroll_to_item(&self, index: usize, strategy: ScrollStrategy) {
        self.scroll.scroll_to_item(index, strategy);
    }

    pub(in crate::inspector) fn set_pending_reveal(&mut self, path: &Path) {
        self.pending_reveal = Some(path.to_path_buf());
    }

    pub(in crate::inspector) fn pending_reveal(&self) -> Option<PathBuf> {
        self.pending_reveal.clone()
    }

    pub(in crate::inspector) fn clear_pending_reveal(&mut self) {
        self.pending_reveal = None;
    }

    pub(crate) fn request(&mut self, cx: &mut Context<Inspector>) {
        self.requested = true;
        cx.notify();
    }

    pub(crate) fn request_from_browse_files(&mut self, cx: &mut Context<Inspector>) {
        self.requested = true;
        self.opened_by_browse_files = true;
        cx.notify();
    }

    pub(crate) fn forget_browse_open(&mut self) {
        self.opened_by_browse_files = false;
    }

    pub(crate) fn opened_by_browse_files(&self) -> bool {
        self.opened_by_browse_files
    }

    pub(crate) fn shows_tree(&self) -> bool {
        self.requested
    }

    pub(in crate::inspector) fn forget_request(&mut self) {
        self.requested = false;
    }

    pub(in crate::inspector) fn scroll_to_path(&self, rows: &[TreeRow], path: &Path) {
        if let Some(index) = rows
            .iter()
            .position(|row| row.path() == Some(path) && !row.is_name_edit())
        {
            self.scroll_to_item(index, gpui::ScrollStrategy::Nearest);
        }
    }

    pub(in crate::inspector) fn finish_pending_reveal(&mut self, rows: &[TreeRow]) {
        let Some(target) = self.pending_reveal() else {
            return;
        };
        if let Some(index) = rows
            .iter()
            .position(|row| row.path() == Some(target.as_path()))
        {
            self.scroll_to_item(index, gpui::ScrollStrategy::Nearest);
            self.clear_pending_reveal();
        }
    }
}

impl TreeDisplay {
    pub(in crate::inspector) fn move_focus(
        &self,
        selection: &mut crate::inspector::file_tree::TreeSelection,
        rows: &[TreeRow],
        choose: impl FnOnce(Option<usize>, usize) -> usize,
    ) {
        let paths = super::selection::selectable_paths_indexed(rows);
        if paths.is_empty() {
            return;
        }
        let selected = paths
            .iter()
            .position(|(_, path)| Some(path.as_path()) == selection.focused());
        if let Some((index, path)) = paths.get(choose(selected, paths.len())) {
            selection.focus(path);
            self.scroll_to_item(*index, gpui::ScrollStrategy::Nearest);
        }
    }
}
