use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use fuzzy_nucleo::{Case, LengthPenalty, StringMatch, StringMatchCandidate};
use gpui::SharedString;
use menu::Cancel;

use crate::thread::mentions::{self, FileIndex};
use crate::thread_view::Completes as _;

use super::*;

const MAX_FILTER_RESULTS: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FilterMatch {
    pub(crate) path: PathBuf,
    pub(crate) parent: SharedString,
    pub(crate) name_highlights: Vec<usize>,
    pub(crate) parent_highlights: Vec<usize>,
}

impl Inspector {
    pub(crate) fn share_composer(
        &mut self,
        composer: gpui::WeakEntity<crate::thread_view::ComposerArea>,
    ) {
        self.file_tree.composer = Some(composer);
    }

    pub(crate) fn invalidate_filter_index(&mut self, cx: &mut Context<Self>) {
        self.file_tree.file_index = None;
        self.file_tree.filter_candidates = None;
        if let Some(composer) = self
            .file_tree
            .composer
            .as_ref()
            .and_then(|composer| composer.upgrade())
        {
            composer.update(cx, |composer, _| {
                composer.completion_mut().clear_mention_index();
            });
        }
    }

    pub(crate) fn set_filter(&mut self, query: String, cx: &mut Context<Self>) {
        self.file_tree.filter_query = query;
        self.file_tree.tree_rows = None;
        let query = self.file_tree.filter_query.trim().to_string();
        if query.is_empty() {
            self.cancel_running_filter();
            self.file_tree.filter_results.clear();
            self.file_tree.filter_searching = false;
            self.file_tree.filter_task = None;
            self.file_tree.selection.focused = None;
            self.file_tree.selection.marked.clear();
            cx.notify();
            return;
        }
        self.file_tree.filter_results.clear();
        self.file_tree.filter_searching = true;
        self.start_filter_search(query, false, cx);
        cx.notify();
    }

    fn cancel_running_filter(&mut self) {
        let cancel = Arc::new(AtomicBool::new(false));
        let previous = std::mem::replace(&mut self.file_tree.filter_cancel, cancel);
        previous.store(true, Ordering::Relaxed);
    }

    fn start_filter_search(&mut self, query: String, keep_selection: bool, cx: &mut Context<Self>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let previous = std::mem::replace(&mut self.file_tree.filter_cancel, cancel.clone());
        previous.store(true, Ordering::Relaxed);
        let shared = self
            .file_tree
            .composer
            .as_ref()
            .and_then(|composer| composer.upgrade())
            .and_then(|composer| composer.read(cx).completion().mention_index.clone());
        let index = self.file_tree.file_index.clone().or(shared);
        let cached_candidates = index.as_ref().and_then(|index| {
            self.file_tree
                .filter_candidates
                .as_ref()
                .filter(|(cached, _)| Arc::ptr_eq(cached, index))
                .map(|(_, candidates)| candidates.clone())
        });
        let fs = self.fs.clone();
        let root = self.directory.clone();
        let executor = cx.background_executor().clone();
        self.file_tree.filter_outdated = false;
        self.file_tree.filter_task = Some(cx.spawn(async move |this, cx| {
            let building = index.is_none();
            let index = match index {
                Some(index) => index,
                None => {
                    Arc::new(FileIndex::build(fs, root.clone(), mentions::MAX_INDEXED_FILES).await)
                }
            };
            let candidates = match cached_candidates {
                Some(candidates) => candidates,
                None => {
                    let all = index
                        .search("", mentions::MAX_INDEXED_FILES, &cancel, executor.clone())
                        .await;
                    Arc::from(
                        all.into_iter()
                            .map(|found| {
                                StringMatchCandidate::new(found.candidate_id, found.string)
                            })
                            .collect::<Vec<_>>(),
                    )
                }
            };
            let mut found = fuzzy_nucleo::match_strings_async(
                &candidates[..],
                &query,
                Case::Ignore,
                LengthPenalty::On,
                MAX_FILTER_RESULTS,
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
                results.retain(|result| !this.is_ignored(&result.path));
                this.file_tree.filter_candidates = Some((index.clone(), candidates.clone()));
                if building && this.file_tree.file_index.is_none() {
                    this.file_tree.file_index = Some(index.clone());
                }
                if building {
                    if let Some(composer) = this
                        .file_tree
                        .composer
                        .as_ref()
                        .and_then(|composer| composer.upgrade())
                    {
                        let now = cx.background_executor().now();
                        composer.update(cx, |composer, _| {
                            composer
                                .completion_mut()
                                .set_mention_index(index.clone(), now);
                        });
                    }
                }
                let selected = keep_selection
                    .then(|| this.file_tree.selection.focused.clone())
                    .flatten()
                    .filter(|selected| results.iter().any(|result| &result.path == selected))
                    .or_else(|| results.first().map(|result| result.path.clone()));
                this.file_tree.selection.focused = selected;
                if !keep_selection {
                    this.file_tree.selection.marked.clear();
                    this.file_tree
                        .tree_scroll
                        .scroll_to_item(0, gpui::ScrollStrategy::Top);
                }
                this.file_tree.filter_results = results;
                this.file_tree.filter_searching = false;
                this.file_tree.filter_task = None;
                this.file_tree.tree_rows = None;
                if this.file_tree.filter_outdated {
                    this.file_tree.filter_outdated = false;
                    this.rerun_filter(cx);
                }
                cx.notify();
            })
            .log_err();
        }));
    }

    pub(crate) fn rerun_filter(&mut self, cx: &mut Context<Self>) {
        if self.file_tree.filter_task.is_some() {
            self.file_tree.filter_outdated = true;
            return;
        }
        let query = self.file_tree.filter_query.trim().to_string();
        if !query.is_empty() {
            self.file_tree.filter_searching = true;
            self.file_tree.tree_rows = None;
            self.start_filter_search(query, true, cx);
        }
    }

    pub(crate) fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_tree.selection.focused = None;
        self.file_tree.selection.marked.clear();
        self.file_tree.filter_editor.update(cx, |editor, cx| {
            editor.set_text("", window, cx);
        });
        self.file_tree
            .filter_editor
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub(crate) fn cancel_search(
        &mut self,
        _: &Cancel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.file_tree.filter_query.is_empty() && self.file_tree.selection.focused.is_none() {
            cx.propagate();
        } else {
            self.clear_filter(window, cx);
        }
    }

    pub(crate) fn collect_matches(&self, rows: &mut Vec<TreeRow>) {
        if self.file_tree.filter_results.is_empty() {
            rows.push(if self.file_tree.filter_searching {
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
        rows.extend(self.file_tree.filter_results.iter().map(|found| {
            let status = self.change_status(&found.path);
            let ignored = self.is_ignored(&found.path);
            let (added, removed) = self.change_counts(&found.path);
            TreeRow::Match {
                path: found.path.clone(),
                parent: found.parent.clone(),
                status,
                ignored,
                name_highlights: found.name_highlights.clone(),
                parent_highlights: found.parent_highlights.clone(),
                added,
                removed,
            }
        }));
    }
}

fn filter_match(found: StringMatch, root: &Path) -> Option<FilterMatch> {
    let StringMatch {
        positions, string, ..
    } = found;
    let relative: &str = string.as_ref();
    if relative.ends_with('/') {
        return None;
    }
    let path = root.join(relative);
    let name_start = relative.rfind('/').map_or(0, |slash| slash + 1);
    let parent_end = name_start.saturating_sub(1);
    let parent = relative[..parent_end].to_string();
    let mut name_highlights = Vec::new();
    let mut parent_highlights = Vec::new();
    for position in positions {
        if position >= name_start {
            name_highlights.push(position - name_start);
        } else if position < parent_end {
            parent_highlights.push(position);
        }
    }
    Some(FilterMatch {
        path,
        parent: parent.into(),
        name_highlights,
        parent_highlights,
    })
}
