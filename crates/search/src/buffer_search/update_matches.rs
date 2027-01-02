use super::BufferSearchBar;
use crate::SearchOptions;
use futures::channel::oneshot;
use gpui::{Context, Window};
use project::search::SearchQuery;
use std::sync::Arc;
use util::{ResultExt as _, paths::PathMatcher};
use workspace::searchable::{SearchableItemHandle, WeakSearchableItemHandle};

pub(super) fn run_update_matches(
    search_bar: &mut BufferSearchBar,
    reuse_existing_query: bool,
    add_to_history: bool,
    window: &mut Window,
    cx: &mut Context<BufferSearchBar>,
) -> oneshot::Receiver<()> {
    let (done_tx, done_rx) = oneshot::channel();
    let query = search_bar.query(cx);
    search_bar.matches_outdated = false;
    search_bar.pending_search.take();
    #[cfg(target_os = "macos")]
    search_bar.pending_external_query.take();

    if search_bar.active_searchable_item.is_none() {
        return done_rx;
    }
    search_bar.query_error = None;
    let Some(query) = build_search_query(search_bar, query, reuse_existing_query, cx) else {
        search_bar.clear_active_searchable_item_matches(window, cx);
        done_tx.send(()).ok();
        cx.notify();
        return done_rx;
    };
    search_bar.active_search = Some(query.clone());
    let query_text = query.as_str().to_string();
    let searched_query = query.clone();

    let Some(active_searchable_item) = search_bar.active_searchable_item.as_ref() else {
        return done_rx;
    };
    let matches_with_token = active_searchable_item.find_matches_with_token(query, window, cx);

    let active_searchable_item = active_searchable_item.downgrade();
    search_bar.pending_search = Some(cx.spawn_in(window, async move |this, cx| {
        let (matches, token) = matches_with_token.await;

        this.update_in(cx, |this, window, cx| {
            if searched_query.gave_up() {
                this.query_error = Some(
                    "The pattern is too complex for this text, matches can be missing".to_string(),
                );
            }
            if let Some(active_searchable_item) =
                WeakSearchableItemHandle::upgrade(active_searchable_item.as_ref(), cx)
            {
                this.searchable_items_with_matches
                    .insert(active_searchable_item.downgrade(), (matches, token));

                this.update_match_index(window, cx);

                if add_to_history {
                    this.search_history
                        .add(&mut this.search_history_cursor, query_text);
                }
                if !this.dismissed {
                    apply_visible_matches(this, &*active_searchable_item, window, cx);
                }
                done_tx.send(()).ok();
                cx.notify();
            }
        })
        .log_err();
    }));
    done_rx
}

fn build_search_query(
    search_bar: &mut BufferSearchBar,
    query: String,
    reuse_existing_query: bool,
    cx: &mut Context<BufferSearchBar>,
) -> Option<Arc<SearchQuery>> {
    (!query.is_empty()).then_some(())?;

    if let Some(search) = search_bar
        .active_search
        .take()
        .filter(|_| reuse_existing_query)
    {
        return Some(search);
    }
    // Value doesn't matter, we only construct empty matchers with it

    let options = search_bar.search_options;
    match if options.contains(SearchOptions::REGEX) {
        SearchQuery::regex(
            query,
            options.contains(SearchOptions::WHOLE_WORD),
            options.contains(SearchOptions::CASE_SENSITIVE),
            false,
            options.contains(SearchOptions::ONE_MATCH_PER_LINE),
            PathMatcher::default(),
            PathMatcher::default(),
            false,
            None,
        )
    } else {
        SearchQuery::text(
            query,
            options.contains(SearchOptions::WHOLE_WORD),
            options.contains(SearchOptions::CASE_SENSITIVE),
            false,
            PathMatcher::default(),
            PathMatcher::default(),
            false,
            None,
        )
    } {
        Ok(query) => Some(Arc::new(query.with_replacement(search_bar.replacement(cx)))),
        Err(error) => {
            search_bar.query_error = Some(error.to_string());
            None
        }
    }
}

fn apply_visible_matches(
    search_bar: &BufferSearchBar,
    active_searchable_item: &dyn SearchableItemHandle,
    window: &mut Window,
    cx: &mut Context<BufferSearchBar>,
) {
    let Some((matches, token)) = search_bar
        .searchable_items_with_matches
        .get(&active_searchable_item.downgrade())
    else {
        return;
    };
    if matches.is_empty() {
        active_searchable_item.clear_matches(window, cx);
    } else {
        active_searchable_item.update_matches(
            matches,
            search_bar.active_match_index,
            *token,
            window,
            cx,
        );
    }
}
