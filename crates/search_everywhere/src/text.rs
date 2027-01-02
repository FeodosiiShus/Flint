use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gpui::{App, Context, Entity, IntoElement, Task, Window, relative};
use picker::Picker;
use project::Project;
use search::{
    SearchOptions,
    text_finder::{SearchMatch, process_search_result},
};
use search_query::SearchResult;
use ui::prelude::*;
use util::{ResultExt, paths::PathMatcher, rel_path::RelPath};

use crate::delegate::{SearchEverywhereDelegate, Source};

const MAX_TEXT_MATCHES: usize = 100;

/// The path of the match in the project and its line. With several folders open it starts
/// with the name of its own.
pub(crate) fn location(project: &Project, search_match: &SearchMatch, cx: &App) -> String {
    let root_name = (project.visible_worktrees(cx).count() > 1)
        .then(|| project.worktree_for_id(search_match.path.worktree_id, cx))
        .flatten()
        .map(|worktree| worktree.read(cx).root_name().to_owned());
    let path: &RelPath = &search_match.path.path;
    let full_path = match root_name {
        Some(root_name) => root_name.join(path),
        None => path.to_owned(),
    };
    format!(
        "{}:{}",
        full_path.display(project.path_style(cx)),
        search_match.current_line_number(cx)
    )
}

pub(crate) fn render_location(location: String) -> impl IntoElement {
    let selector = location.clone();
    div()
        .min_w_0()
        .max_w(relative(0.6))
        .debug_selector(move || format!("text-location:{selector}"))
        .child(
            Label::new(location)
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .single_line()
                .truncate_start(),
        )
}

pub(crate) fn search(
    project: Entity<Project>,
    query: &str,
    scope: Option<PathMatcher>,
    include_non_project_items: bool,
    search_id: usize,
    cancel_flag: Arc<AtomicBool>,
    window: &mut Window,
    cx: &mut Context<Picker<SearchEverywhereDelegate>>,
) -> Task<()> {
    let mut options = SearchOptions::NONE;
    options.set(SearchOptions::INCLUDE_IGNORED, include_non_project_items);
    let match_full_paths = project.read(cx).visible_worktrees(cx).count() > 1;
    let Some(search_query) = options
        .build_query(
            query,
            scope.unwrap_or_default(),
            PathMatcher::default(),
            match_full_paths,
            None,
        )
        .log_err()
    else {
        return Task::ready(());
    };
    let search = project.update(cx, |project, cx| project.search(search_query, cx));
    cx.spawn_in(window, async move |picker, cx| {
        let mut found = 0;
        let mut replace_previous = true;
        while found < MAX_TEXT_MATCHES {
            let Ok(result) = search.rx.recv().await else {
                break;
            };
            if cancel_flag.load(Ordering::Acquire) {
                return;
            }
            match result {
                SearchResult::Buffer { buffer, ranges } => {
                    let take = ranges.len().min(MAX_TEXT_MATCHES - found);
                    let matches =
                        process_search_result(&buffer, ranges.get(..take).unwrap_or(&[]), cx);
                    found += matches.len();
                    let replace = std::mem::replace(&mut replace_previous, false);
                    let found_nothing = matches.is_empty();
                    picker
                        .update(cx, |picker, cx| {
                            picker.delegate.apply_results(
                                search_id,
                                Source::Text,
                                found_nothing,
                                cx,
                                move |results| {
                                    if replace {
                                        results.text = matches;
                                    } else {
                                        results.text.extend(matches);
                                    }
                                },
                            );
                        })
                        .ok();
                }
                SearchResult::LimitReached => break,
                SearchResult::WaitingForScan | SearchResult::Searching => {}
            }
        }
        drop(search);
        if replace_previous {
            picker
                .update(cx, |picker, cx| {
                    picker
                        .delegate
                        .apply_results(search_id, Source::Text, true, cx, |results| {
                            results.text.clear()
                        });
                })
                .ok();
        }
    })
}
