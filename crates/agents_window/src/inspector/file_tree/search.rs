use std::sync::{Arc, atomic::AtomicBool};

use fuzzy_nucleo::{StringMatch, StringMatchCandidate};
use gpui::{SharedString, WeakEntity};

use crate::thread_view::ComposerArea;

use crate::thread::mentions::{self, FileIndex};

use super::*;

const MAX_FILTER_RESULTS: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FilterMatch {
    pub(crate) path: PathBuf,
    pub(crate) parent: SharedString,
    pub(crate) name_highlights: Vec<usize>,
    pub(crate) parent_highlights: Vec<usize>,
}

pub(super) struct FilterIndexArgs {
    pub(super) index: Option<Arc<FileIndex>>,
    pub(super) cached_candidates: Option<Arc<[StringMatchCandidate]>>,
    pub(super) fs: Arc<dyn fs::Fs>,
    pub(super) root: PathBuf,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) executor: gpui::BackgroundExecutor,
}

pub(super) async fn filter_candidates(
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

pub(super) fn filter_match(found: StringMatch, root: &Path) -> Option<FilterMatch> {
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

pub(super) const FILTER_MAX_RESULTS: usize = MAX_FILTER_RESULTS;

/// What a filter search needs from the panel: the folder, its file system,
/// and the composer that shares the mention index.
pub(crate) struct SearchContext {
    pub(crate) fs: Arc<dyn Fs>,
    pub(crate) root: PathBuf,
    pub(crate) composer: Option<WeakEntity<ComposerArea>>,
}
