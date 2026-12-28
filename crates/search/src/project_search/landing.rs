use super::{ProjectSearchView, SearchActivity, SearchCompletion, SearchState, ToggleFilters};
use crate::search_bar::landing_option;
use crate::{ToggleCaseSensitive, ToggleRegex, ToggleReplace, ToggleWholeWord};
use editor::EditorSettings;
use gpui::{AnyElement, App, IntoElement};
use settings::Settings as _;
use ui::{EmptyState, IconName, Label, prelude::*, waiting_color};

impl ProjectSearchView {
    pub(super) fn render_heading(&self, search_state: SearchState, cx: &App) -> AnyElement {
        let heading_text = match search_state {
            SearchState::Running { .. } if search_state.no_results_so_far() => "No Results",
            SearchState::Running { .. } if !self.loading.placeholder_visible() => "",
            SearchState::Running {
                activity: SearchActivity::WaitingForScan,
                ..
            } => "Loading project…",
            SearchState::Running {
                activity: SearchActivity::Searching,
                ..
            } => "Searching…",
            SearchState::Completed(SearchCompletion::NoResults) => "No Results",
            SearchState::Completed(SearchCompletion::Results {
                limit_reached: true,
            }) => "Search Limits Reached",
            _ => "Search All Files",
        };
        let is_loading = matches!(search_state, SearchState::Running { .. })
            && !search_state.no_results_so_far();
        let detail = match search_state {
            SearchState::Idle => Some(if EditorSettings::get_global(cx).search.search_on_type {
                "Start typing to search. For more options:"
            } else {
                "Hit enter to search. For more options:"
            }),
            _ if search_state.no_results_so_far() => {
                Some("No results found in this project for the provided query")
            }
            SearchState::Completed(SearchCompletion::Results {
                limit_reached: true,
            }) => Some("Matches can be missing. Try a simpler query"),
            _ => None,
        };

        if heading_text.is_empty() {
            return div()
                .debug_selector(|| "project-search-heading".into())
                .into_any_element();
        }
        if is_loading {
            return div()
                .debug_selector(|| "project-search-heading".into())
                .child(Label::new(heading_text).color(Color::Muted))
                .into_any_element();
        }
        let limit_reached = matches!(
            search_state,
            SearchState::Completed(SearchCompletion::Results {
                limit_reached: true
            })
        );
        let icon = if limit_reached {
            IconName::Warning
        } else {
            IconName::MagnifyingGlass
        };
        let mut empty_state = EmptyState::new(icon, heading_text);
        if limit_reached {
            empty_state = empty_state.icon_color(waiting_color(cx));
        }
        if let Some(detail) = detail {
            empty_state = empty_state.detail(detail);
        }
        div()
            .debug_selector(|| "project-search-heading".into())
            .child(empty_state)
            .into_any_element()
    }

    pub(super) fn landing_options(&self, cx: &App) -> Div {
        let focus_handle = self.focus_handle.clone();
        v_flex()
            .debug_selector(|| "project-search-options".into())
            .w(px(300.))
            .max_w_full()
            .flex_none()
            .child(landing_option(
                "filter-paths",
                IconName::Filter,
                "Include/exclude specific paths",
                &ToggleFilters,
                &focus_handle,
                cx,
            ))
            .child(landing_option(
                "find-replace",
                IconName::Replace,
                "Find and replace",
                &ToggleReplace,
                &focus_handle,
                cx,
            ))
            .child(landing_option(
                "regex",
                IconName::Regex,
                "Match with regex",
                &ToggleRegex,
                &focus_handle,
                cx,
            ))
            .child(landing_option(
                "match-case",
                IconName::CaseSensitive,
                "Match case",
                &ToggleCaseSensitive,
                &focus_handle,
                cx,
            ))
            .child(landing_option(
                "match-whole-words",
                IconName::WholeWord,
                "Match whole words",
                &ToggleWholeWord,
                &focus_handle,
                cx,
            ))
    }
}
