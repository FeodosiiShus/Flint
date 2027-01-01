use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gpui::{Context, Entity, Subscription, Task, Window};
use menu::Cancel;

use super::search::{
    FILTER_MAX_RESULTS, FilterIndexArgs, SearchContext, filter_candidates, filter_match,
};
use super::*;

pub(in crate::inspector) struct FinishedSearch {
    pub(in crate::inspector) results: Vec<FilterMatch>,
    pub(in crate::inspector) index: Arc<mentions::FileIndex>,
    pub(in crate::inspector) candidates: Arc<[fuzzy_nucleo::StringMatchCandidate]>,
    pub(in crate::inspector) building: bool,
}

pub(crate) struct TreeFilter {
    pub(crate) editor: Entity<Editor>,
    pub(crate) query: String,
    pub(crate) results: Vec<FilterMatch>,
    candidates: Option<(
        Arc<mentions::FileIndex>,
        Arc<[fuzzy_nucleo::StringMatchCandidate]>,
    )>,
    pub(crate) searching: bool,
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

    pub(in crate::inspector) fn has_query(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub(in crate::inspector) fn begin_search(&mut self, query: String) {
        self.query = query;
        self.results.clear();
        self.searching = true;
    }

    /// Whether the filter field has the focus, and whether it is being
    /// searched in (focused with text).
    pub(in crate::inspector) fn focus_state(
        &self,
        window: &Window,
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

    pub(in crate::inspector) fn finish_empty_search(&mut self) {
        self.results.clear();
        self.searching = false;
        self.task = None;
    }

    fn take_outdated(&mut self) -> bool {
        let was_outdated = self.outdated;
        self.outdated = false;
        was_outdated
    }

    pub(in crate::inspector) fn rerun_query(&mut self) -> Option<String> {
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

    fn start_new_cancel(&mut self) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        let previous = std::mem::replace(&mut self.cancel, cancel.clone());
        previous.store(true, Ordering::Relaxed);
        self.outdated = false;
        cancel
    }

    fn index_and_candidates(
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

    fn finish_search(&mut self, finished: FinishedSearch) {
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

    pub(in crate::inspector) fn set_query(
        &mut self,
        query: String,
        context: SearchContext,
        cx: &mut Context<Inspector>,
    ) {
        let trimmed = query.trim().to_string();
        self.begin_search(query);
        if trimmed.is_empty() {
            self.cancel_running();
            self.finish_empty_search();
            cx.notify();
            return;
        }
        self.start_search(trimmed, false, context, cx);
        cx.notify();
    }

    pub(in crate::inspector) fn start_search(
        &mut self,
        query: String,
        keep_selection: bool,
        context: SearchContext,
        cx: &mut Context<Inspector>,
    ) {
        self.searching = true;
        let SearchContext { fs, root, composer } = context;
        let cancel = self.start_new_cancel();
        let shared = composer
            .as_ref()
            .and_then(|c| c.upgrade())
            .and_then(|c| c.read(cx).completion().mention_index.clone());
        let (index, cached_candidates) = self.index_and_candidates(shared);
        let executor = cx.background_executor().clone();
        let task = cx.spawn(async move |this, cx| {
            let (building, index, candidates) = filter_candidates(FilterIndexArgs {
                index,
                cached_candidates,
                fs,
                root: root.clone(),
                cancel: cancel.clone(),
                executor: executor.clone(),
            })
            .await;
            let mut found = fuzzy_nucleo::match_strings_async(
                &candidates[..],
                &query,
                fuzzy_nucleo::Case::Ignore,
                fuzzy_nucleo::LengthPenalty::On,
                FILTER_MAX_RESULTS,
                &cancel,
                executor,
            )
            .await;
            found.sort_by(|left, right| {
                right
                    .score
                    .total_cmp(&left.score)
                    .then(left.candidate_id.cmp(&right.candidate_id))
            });
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let mut results = found
                .into_iter()
                .filter_map(|found| filter_match(found, &root))
                .collect::<Vec<_>>();
            this.update(cx, |this, cx| {
                results.retain(|result| !this.file_tree.ignored.is_ignored(&result.path));
                if building && let Some(composer) = composer.as_ref().and_then(|c| c.upgrade()) {
                    let now = cx.background_executor().now();
                    composer.update(cx, |composer, _| {
                        composer
                            .completion_mut()
                            .set_mention_index(index.clone(), now);
                    });
                }
                let selected = keep_selection
                    .then(|| this.file_tree.selection.focused().map(Path::to_path_buf))
                    .flatten()
                    .filter(|selected| results.iter().any(|result| &result.path == selected))
                    .or_else(|| results.first().map(|result| result.path.clone()));
                match selected {
                    Some(path) => this.file_tree.selection.focus(&path),
                    None => this.file_tree.selection.clear_focused(),
                }
                if !keep_selection {
                    this.file_tree.selection.clear_marks();
                    this.file_tree
                        .display
                        .scroll_to_item(0, gpui::ScrollStrategy::Top);
                }
                this.file_tree.filter.finish_search(FinishedSearch {
                    results,
                    index: index.clone(),
                    candidates: candidates.clone(),
                    building,
                });
                this.file_tree.display.invalidate_rows();
                if this.file_tree.filter.take_outdated() {
                    let context = SearchContext {
                        fs: this.disk_sync.fs.clone(),
                        root: this.directory.clone(),
                        composer: this.file_tree.composer.clone(),
                    };
                    let query = this.file_tree.filter.query.trim().to_string();
                    if !query.is_empty() {
                        this.file_tree.filter.start_search(query, true, context, cx);
                    }
                }
                cx.notify();
            })
            .log_err();
        });
        self.task = Some(task);
    }

    /// Re-runs the search when the index or ignored list changed.
    pub(in crate::inspector) fn rerun(
        &mut self,
        context: SearchContext,
        cx: &mut Context<Inspector>,
    ) -> bool {
        match self.rerun_query() {
            Some(query) => {
                self.start_search(query, true, context, cx);
                true
            }
            None => false,
        }
    }

    /// Clears the filter text and selection, and focuses the filter editor.
    pub(in crate::inspector) fn clear(
        &mut self,
        selection: &mut TreeSelection,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        selection.clear();
        self.clear_editor(window, cx);
        self.editor.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub(in crate::inspector) fn cancel_search(
        &mut self,
        selection: &mut TreeSelection,
        _: &Cancel,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        if self.query.is_empty() && selection.focused().is_none() {
            cx.propagate();
        } else {
            self.clear(selection, window, cx);
        }
    }

    /// The rows for the current results.
    pub(in crate::inspector) fn collect_rows(&self, tree: &FileTree, rows: &mut Vec<TreeRow>) {
        if self.results.is_empty() {
            rows.push(if self.searching {
                TreeRow::Loading {
                    text: "Searching…",
                    depth: 0,
                }
            } else {
                TreeRow::Message {
                    text: "No matching files".into(),
                    depth: 0,
                }
            });
            return;
        }
        rows.extend(self.results.iter().map(|found| {
            let (added, removed) = tree.change_stats.counts(&found.path);
            TreeRow::Match {
                path: found.path.clone(),
                parent: found.parent.clone(),
                status: tree.status_of(&found.path),
                ignored: tree.ignored.is_ignored(&found.path),
                name_highlights: found.name_highlights.clone(),
                parent_highlights: found.parent_highlights.clone(),
                added,
                removed,
            }
        }));
    }
}
