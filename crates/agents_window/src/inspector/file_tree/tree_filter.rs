use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gpui::{Entity, Subscription, Task, Window};

use super::*;

pub(in crate::inspector) struct FinishedSearch {
    pub(in crate::inspector) results: Vec<FilterMatch>,
    pub(in crate::inspector) index: Arc<mentions::FileIndex>,
    pub(in crate::inspector) candidates: Arc<[fuzzy_nucleo::StringMatchCandidate]>,
    pub(in crate::inspector) building: bool,
}

pub(crate) struct TreeFilter {
    editor: Entity<Editor>,
    query: String,
    results: Vec<FilterMatch>,
    candidates: Option<(
        Arc<mentions::FileIndex>,
        Arc<[fuzzy_nucleo::StringMatchCandidate]>,
    )>,
    searching: bool,
    task: Option<Task<()>>,
    outdated: bool,
    cancel: Arc<AtomicBool>,
    file_index: Option<Arc<mentions::FileIndex>>,
    _subscription: Subscription,
}

impl TreeFilter {
    pub(in crate::inspector) fn new(editor: Entity<Editor>, subscription: Subscription) -> Self {
        Self {
            editor,
            query: String::new(),
            results: Vec::new(),
            candidates: None,
            searching: false,
            task: None,
            outdated: false,
            cancel: Arc::new(AtomicBool::new(false)),
            file_index: None,
            _subscription: subscription,
        }
    }

    pub(in crate::inspector) fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    pub(in crate::inspector) fn query(&self) -> &str {
        &self.query
    }

    pub(in crate::inspector) fn is_searching(&self) -> bool {
        self.searching
    }

    pub(in crate::inspector) fn has_query(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub(in crate::inspector) fn begin_search(&mut self, query: String) {
        self.query = query;
        self.results.clear();
        self.searching = true;
    }

    pub(in crate::inspector) fn focus_editor(
        &self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<crate::inspector::Inspector>,
    ) {
        self.editor.focus_handle(cx).focus(window, cx);
    }

    /// Whether the filter field has the focus, and whether it is being
    /// searched in (focused with text).
    pub(in crate::inspector) fn focus_state(
        &self,
        window: &gpui::Window,
        cx: &gpui::App,
    ) -> (bool, bool) {
        let focused = self.editor.focus_handle(cx).is_focused(window);
        let searching = focused && !self.editor.read(cx).text(cx).trim().is_empty();
        (focused, searching)
    }

    pub(in crate::inspector) fn clear_editor(
        &self,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
    }

    pub(in crate::inspector) fn results(&self) -> &[FilterMatch] {
        &self.results
    }

    pub(in crate::inspector) fn finish_empty_search(&mut self) {
        self.results.clear();
        self.searching = false;
        self.task = None;
    }

    pub(in crate::inspector) fn take_outdated(&mut self) -> bool {
        let was_outdated = self.outdated;
        self.outdated = false;
        was_outdated
    }

    pub(in crate::inspector) fn rerun(&mut self) -> Option<String> {
        if self.task.is_some() {
            self.outdated = true;
            return None;
        }
        let query = self.query.trim().to_string();
        if query.is_empty() {
            return None;
        }
        self.searching = true;
        Some(query)
    }

    pub(in crate::inspector) fn start_new_cancel(&mut self) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        let previous = std::mem::replace(&mut self.cancel, cancel.clone());
        previous.store(true, Ordering::Relaxed);
        self.outdated = false;
        cancel
    }

    pub(in crate::inspector) fn store_task(&mut self, task: Task<()>) {
        self.task = Some(task);
    }

    pub(in crate::inspector) fn index_and_candidates(
        &self,
        shared: Option<Arc<mentions::FileIndex>>,
    ) -> (
        Option<Arc<mentions::FileIndex>>,
        Option<Arc<[fuzzy_nucleo::StringMatchCandidate]>>,
    ) {
        let index = self.file_index.clone().or(shared);
        let cached = index.as_ref().and_then(|index| {
            self.candidates
                .as_ref()
                .filter(|(cached, _)| Arc::ptr_eq(cached, index))
                .map(|(_, candidates)| candidates.clone())
        });
        (index, cached)
    }

    pub(in crate::inspector) fn finish_search(&mut self, finished: FinishedSearch) {
        let FinishedSearch {
            results,
            index,
            candidates,
            building,
        } = finished;
        self.results = results;
        self.searching = false;
        self.task = None;
        self.candidates = Some((index.clone(), candidates));
        if building && self.file_index.is_none() {
            self.file_index = Some(index);
        }
    }

    pub(in crate::inspector) fn cancel_running(&mut self) {
        let cancel = Arc::new(AtomicBool::new(false));
        let previous = std::mem::replace(&mut self.cancel, cancel);
        previous.store(true, Ordering::Relaxed);
    }

    pub(in crate::inspector) fn invalidate_index(&mut self) {
        self.file_index = None;
        self.candidates = None;
    }

    pub(in crate::inspector) fn remove_paths(&mut self, paths: &[PathBuf]) -> bool {
        let before = self.results.len();
        self.results.retain(|found| {
            !paths
                .iter()
                .any(|path| found.path.as_path() == path.as_path() || found.path.starts_with(path))
        });
        self.results.len() != before
    }
}
