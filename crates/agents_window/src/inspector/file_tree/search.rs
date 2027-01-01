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
        self.file_tree.filter.invalidate_index();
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
        let trimmed = query.trim().to_string();
        self.file_tree.filter.begin_search(query);
        self.file_tree.display.invalidate_rows();
        if trimmed.is_empty() {
            self.file_tree.filter.cancel_running();
            self.file_tree.filter.finish_empty_search();
            self.file_tree.selection.clear();
            cx.notify();
            return;
        }
        self.start_filter_search(trimmed, false, cx);
        cx.notify();
    }

    fn start_filter_search(&mut self, query: String, keep_selection: bool, cx: &mut Context<Self>) {
        let cancel = self.file_tree.filter.start_new_cancel();
        let shared = self
            .file_tree
            .composer
            .as_ref()
            .and_then(|composer| composer.upgrade())
            .and_then(|composer| composer.read(cx).completion().mention_index.clone());
        let (index, cached_candidates) = self.file_tree.filter.index_and_candidates(shared);
        let fs = self.fs.clone();
        let root = self.directory.clone();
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
                    this.file_tree.display.scroll_to_top();
                }
                this.file_tree.filter.finish_search(FinishedSearch {
                    results,
                    index: index.clone(),
                    candidates: candidates.clone(),
                    building,
                });
                this.file_tree.display.invalidate_rows();
                if this.file_tree.filter.take_outdated() {
                    this.rerun_filter(cx);
                }
                cx.notify();
            })
            .log_err();
        });
        self.file_tree.filter.store_task(task);
    }

    pub(crate) fn rerun_filter(&mut self, cx: &mut Context<Self>) {
        if let Some(query) = self.file_tree.filter.rerun() {
            self.file_tree.display.invalidate_rows();
            self.start_filter_search(query, true, cx);
        }
    }

    pub(crate) fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_tree.selection.clear_focused();
        self.file_tree.selection.clear_marks();
        self.file_tree.filter.clear_editor(window, cx);
        self.file_tree
            .filter
            .editor()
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
        if self.file_tree.filter.query().is_empty() && self.file_tree.selection.focused().is_none()
        {
            cx.propagate();
        } else {
            self.clear_filter(window, cx);
        }
    }

    pub(crate) fn collect_matches(&self, rows: &mut Vec<TreeRow>) {
        if self.file_tree.filter.results().is_empty() {
            rows.push(if self.file_tree.filter.is_searching() {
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
        rows.extend(self.file_tree.filter.results().iter().map(|found| {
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

struct FilterIndexArgs {
    index: Option<Arc<FileIndex>>,
    cached_candidates: Option<Arc<[StringMatchCandidate]>>,
    fs: Arc<dyn fs::Fs>,
    root: PathBuf,
    cancel: Arc<AtomicBool>,
    executor: gpui::BackgroundExecutor,
}

async fn filter_candidates(
    args: FilterIndexArgs,
) -> (bool, Arc<FileIndex>, Arc<[StringMatchCandidate]>) {
    let FilterIndexArgs {
        index,
        cached_candidates,
        fs,
        root,
        cancel,
        executor,
    } = args;
    let building = index.is_none();
    let index = match index {
        Some(index) => index,
        None => Arc::new(FileIndex::build(fs, root, mentions::MAX_INDEXED_FILES).await),
    };
    let candidates = match cached_candidates {
        Some(candidates) => candidates,
        None => {
            let all = index
                .search("", mentions::MAX_INDEXED_FILES, &cancel, executor)
                .await;
            Arc::from(
                all.into_iter()
                    .map(|found| StringMatchCandidate::new(found.candidate_id, found.string))
                    .collect::<Vec<_>>(),
            )
        }
    };
    (building, index, candidates)
}
