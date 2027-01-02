use super::*;
use futures::StreamExt;
use project::Search;
use std::ops::ControlFlow;

pub(super) struct StreamRequest {
    pub(super) cancel_flag: Arc<AtomicBool>,
    pub(super) text_finder_turning_into_project_search: Arc<AtomicBool>,
    pub(super) picker: WeakEntity<Picker<Delegate>>,
    pub(super) search_results: SearchResults<SearchResult>,
    pub(super) clear_existing: bool,
}

fn multibuffer_ranges_to_search_matches<'a>(
    match_ranges: &'a [Range<multi_buffer::Anchor>],
    multi_buffer: &'a editor::MultiBuffer,
    snapshot: MultiBufferSnapshot,
    cx: &'a App,
) -> impl Iterator<Item = SearchMatch> + 'a {
    match_ranges.iter().cloned().filter_map(move |mb_range| {
        let (buffer_snapshot, text_range) =
            snapshot.anchor_range_to_buffer_anchor_range(mb_range)?;

        let file = buffer_snapshot.file()?;
        let path = ProjectPath {
            worktree_id: file.worktree_id(cx),
            path: Arc::clone(file.path()),
        };
        let buffer = multi_buffer.buffer(buffer_snapshot.remote_id())?;

        let start_offset: usize = buffer_snapshot.summary_for_anchor(&text_range.start);
        let end_offset: usize = buffer_snapshot.summary_for_anchor(&text_range.end);
        let point = buffer_snapshot.offset_to_point(start_offset);

        Some(SearchMatch {
            path,
            buffer,
            anchor_range: text_range,
            range: start_offset..end_offset,
            match_start_byte_column: point.column,
            line_number: point.row + 1,
        })
    })
}

/// Stream the matches already sitting in the project search's multibuffer into
/// the picker, a chunk at a time. Inverse of [`matches_to_multibuffer`].
pub(super) async fn stream_plunder_to_picker(
    project_search_view: Entity<ProjectSearchView>,
    cancel_flag: Arc<AtomicBool>,
    picker: gpui::WeakEntity<Picker<Delegate>>,
    cx: &mut AsyncApp,
) {
    let chunk_size = 1000;
    let mut n_read = 0;

    loop {
        if cancel_flag.load(Ordering::SeqCst) {
            return; // user cancelled or changed the query
        }

        let res = picker.update(cx, |picker, cx| {
            let new_matches: Vec<SearchMatch> = {
                let ps = project_search_view.read(cx).entity.read(cx);
                let len = ps.match_ranges.len();
                if n_read >= len {
                    return ControlFlow::Break(());
                }
                let end = (n_read + chunk_size).min(len);
                let Some(chunk) = ps.match_ranges.get(n_read..end) else {
                    return ControlFlow::Break(());
                };
                let multi_buffer = ps.excerpts.read(cx);
                let snapshot = multi_buffer.snapshot(cx);
                let matches =
                    multibuffer_ranges_to_search_matches(chunk, multi_buffer, snapshot, cx)
                        .collect();
                n_read = end;
                matches
            };

            let delegate = &mut picker.delegate;
            delegate.append_matches(new_matches, false);
            cx.notify();
            ControlFlow::Continue(())
        });

        match res {
            Ok(ControlFlow::Continue(())) => {}
            Ok(ControlFlow::Break(())) | Err(_) => break,
        }

        // Critical or the search transformation will hold the background thread for too long
        yield_now().await;
    }
}

fn collect_matches(
    results: impl IntoIterator<Item = SearchResult>,
    cap: usize,
    total_matches: usize,
    cx: &AsyncApp,
) -> (Vec<SearchMatch>, bool) {
    let mut batch_matches = Vec::new();
    let mut limit_reached = false;

    for result in results {
        match result {
            SearchResult::Buffer { buffer, ranges } => {
                let remaining = cap.saturating_sub(total_matches + batch_matches.len());
                let capped = ranges.len().min(remaining);
                let Some(search_ranges) = ranges.get(..capped) else {
                    return (batch_matches, true);
                };
                batch_matches.extend(process_search_result(&buffer, search_ranges, cx));
                if capped < ranges.len() {
                    return (batch_matches, true);
                }
            }
            SearchResult::LimitReached => limit_reached = true,
            SearchResult::WaitingForScan | SearchResult::Searching => {}
        }
    }

    (batch_matches, limit_reached)
}

pub(super) async fn stream_results_to_picker(
    request: StreamRequest,
    cx: &mut AsyncApp,
) -> Option<SearchResults<SearchResult>> {
    let StreamRequest {
        cancel_flag,
        text_finder_turning_into_project_search,
        picker,
        search_results,
        mut clear_existing,
    } = request;
    let results_rx = search_results.rx.clone();
    let mut results_stream = std::pin::pin!(results_rx.ready_chunks(SEARCH_RESULTS_BATCH_SIZE));

    // Project search enforces its ranges cap per file,
    // so one minified line slips through uncapped; cap it here.
    let cap = Search::MAX_SEARCH_RESULT_RANGES;
    let mut total_matches = 0;

    while let Some(results) = results_stream.next().await {
        if cancel_flag.load(Ordering::SeqCst) {
            break;
        }

        let (batch_matches, limit_reached) = collect_matches(results, cap, total_matches, cx);
        total_matches += batch_matches.len();

        picker
            .update(cx, |picker, cx| {
                let delegate = &mut picker.delegate;

                if clear_existing {
                    delegate.reset_results();
                    clear_existing = false;
                }

                delegate.append_matches(batch_matches, true);
                cx.notify();
            })
            .log_err();

        if limit_reached {
            break;
        }

        // Note the difference with the cancel flag. We need the results to be
        // processed before taking out the search result stream. The cancel flag
        // just needs to stop the search.
        if text_finder_turning_into_project_search.load(Ordering::Relaxed) {
            return Some(search_results);
        }

        yield_now().await;
    }
    None
}
