#![forbid(clippy::excessive_nesting, clippy::mod_module_files)]
use bitflags::bitflags;
pub use buffer_search::BufferSearchBar;
pub use editor::HighlightKey;
use editor::SearchSettings;
use gpui::{Action, App, ClickEvent, Entity, FocusHandle, IntoElement, actions};
use project::search::SearchQuery;
pub use project_search::ProjectSearchView;
use ui::{IconButtonShape, Tooltip, prelude::*};
use util::paths::PathMatcher;
use workspace::notifications::NotificationId;
use workspace::{Toast, Workspace};
pub use zed_actions::search::{
    FocusSearch, SelectNextMatch, SelectPreviousMatch, ToggleCaseSensitive, ToggleIncludeIgnored,
};

pub const SEARCH_ICON: IconName = IconName::MagnifyingGlass;

use crate::project_search::ProjectSearchBar;

pub mod buffer_search;
pub mod project_search;
pub(crate) mod search_bar;
pub mod text_finder;

pub fn init(cx: &mut App) {
    menu::init();
    buffer_search::init(cx);
    project_search::init(cx);
    text_finder::init(cx);
}

actions!(
    search,
    [
        /// Toggles whole word matching.
        ToggleWholeWord,
        /// Toggles regular expression mode.
        ToggleRegex,
        /// Toggles the replace interface.
        ToggleReplace,
        /// Toggles searching within selection only.
        ToggleSelection,
        /// Selects all search matches.
        SelectAllMatches,
        /// Cycles through search modes.
        CycleMode,
        /// Navigates to the next query in search history.
        NextHistoryQuery,
        /// Navigates to the previous query in search history.
        PreviousHistoryQuery,
        /// Replaces all matches.
        ReplaceAll,
        /// Replaces the next match.
        ReplaceNext,
    ]
);

bitflags! {
    #[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
    pub struct SearchOptions: u8 {
        const NONE = 0;
        const WHOLE_WORD = 1 << SearchOption::WholeWord as u8;
        const CASE_SENSITIVE = 1 << SearchOption::CaseSensitive as u8;
        const INCLUDE_IGNORED = 1 << SearchOption::IncludeIgnored as u8;
        const REGEX = 1 << SearchOption::Regex as u8;
        const ONE_MATCH_PER_LINE = 1 << SearchOption::OneMatchPerLine as u8;
        /// If set, reverse direction when finding the active match
        const BACKWARDS = 1 << SearchOption::Backwards as u8;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SearchOption {
    WholeWord = 0,
    CaseSensitive,
    IncludeIgnored,
    Regex,
    OneMatchPerLine,
    Backwards,
}

const REPLACE_PLACEHOLDER: &str = "Replace in project…";
const INCLUDE_PLACEHOLDER: &str = "Include: e.g. src/**/*.rs";
const EXCLUDE_PLACEHOLDER: &str = "Exclude: e.g. vendor/*, *.lock";

pub enum SearchSource<'a, 'b> {
    Buffer,
    Project(&'a Context<'b, ProjectSearchBar>),
}

impl SearchOption {
    pub fn as_options(&self) -> SearchOptions {
        SearchOptions::from_bits_truncate(1 << *self as u8)
    }

    pub fn label(&self) -> &'static str {
        match self {
            SearchOption::WholeWord => "Match Whole Words",
            SearchOption::CaseSensitive => "Match Case Sensitivity",
            SearchOption::IncludeIgnored => "Also search files ignored by configuration",
            SearchOption::Regex => "Use Regular Expressions",
            SearchOption::OneMatchPerLine => "One Match Per Line",
            SearchOption::Backwards => "Search Backwards",
        }
    }

    pub fn icon(&self) -> Option<ui::IconName> {
        match self {
            SearchOption::WholeWord => Some(IconName::WholeWord),
            SearchOption::CaseSensitive => Some(IconName::CaseSensitive),
            SearchOption::IncludeIgnored => Some(IconName::FileIgnored),
            SearchOption::Regex => Some(IconName::Regex),
            SearchOption::OneMatchPerLine | SearchOption::Backwards => None,
        }
    }

    pub fn to_toggle_action(self) -> Option<&'static dyn Action> {
        match self {
            SearchOption::WholeWord => Some(&ToggleWholeWord),
            SearchOption::CaseSensitive => Some(&ToggleCaseSensitive),
            SearchOption::IncludeIgnored => Some(&ToggleIncludeIgnored),
            SearchOption::Regex => Some(&ToggleRegex),
            SearchOption::OneMatchPerLine | SearchOption::Backwards => None,
        }
    }

    pub fn as_button(
        &self,
        active: SearchOptions,
        search_source: SearchSource,
        focus_handle: FocusHandle,
    ) -> impl IntoElement {
        let Some((action, icon)) = self.to_toggle_action().zip(self.icon()) else {
            return gpui::Empty.into_any_element();
        };
        let label = self.label();

        IconButton::new(
            (label, matches!(search_source, SearchSource::Buffer) as u32),
            icon,
        )
        .map(|button| match search_source {
            SearchSource::Buffer => {
                let focus_handle = focus_handle.clone();
                button.on_click(move |_: &ClickEvent, window, cx| {
                    if !focus_handle.is_focused(window) {
                        window.focus(&focus_handle, cx);
                    }
                    window.dispatch_action(action.boxed_clone(), cx);
                })
            }
            SearchSource::Project(cx) => {
                let options = self.as_options();
                button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.toggle_search_option(options, window, cx);
                }))
            }
        })
        .shape(IconButtonShape::Square)
        .chrome_region(ui::ChromeRegion::Toolbar)
        .toggle_state(active.contains(self.as_options()))
        .tooltip(move |_window, cx| Tooltip::for_action_in(label, action, &focus_handle, cx))
        .into_any_element()
    }
}

impl SearchOptions {
    pub fn none() -> SearchOptions {
        SearchOptions::NONE
    }

    pub fn from_query(query: &SearchQuery) -> SearchOptions {
        let mut options = SearchOptions::NONE;
        options.set(SearchOptions::WHOLE_WORD, query.whole_word());
        options.set(SearchOptions::CASE_SENSITIVE, query.case_sensitive());
        options.set(SearchOptions::INCLUDE_IGNORED, query.include_ignored());
        options.set(SearchOptions::REGEX, query.is_regex());
        options
    }

    pub fn from_settings(settings: &SearchSettings) -> SearchOptions {
        let mut options = SearchOptions::NONE;
        options.set(SearchOptions::WHOLE_WORD, settings.whole_word);
        options.set(SearchOptions::CASE_SENSITIVE, settings.case_sensitive);
        options.set(SearchOptions::INCLUDE_IGNORED, settings.include_ignored);
        options.set(SearchOptions::REGEX, settings.regex);
        options
    }

    /// Build a [`SearchQuery`] from these options, selecting the regex or text
    /// constructor based on [`SearchOptions::REGEX`]. Inverse of
    /// [`SearchOptions::from_query`].
    pub fn build_query(
        &self,
        query: impl ToString,
        files_to_include: PathMatcher,
        files_to_exclude: PathMatcher,
        match_full_paths: bool,
        buffers: Option<Vec<Entity<language::Buffer>>>,
    ) -> anyhow::Result<SearchQuery> {
        if self.contains(SearchOptions::REGEX) {
            SearchQuery::regex(
                query,
                self.contains(SearchOptions::WHOLE_WORD),
                self.contains(SearchOptions::CASE_SENSITIVE),
                self.contains(SearchOptions::INCLUDE_IGNORED),
                self.contains(SearchOptions::ONE_MATCH_PER_LINE),
                files_to_include,
                files_to_exclude,
                match_full_paths,
                buffers,
            )
        } else {
            SearchQuery::text(
                query,
                self.contains(SearchOptions::WHOLE_WORD),
                self.contains(SearchOptions::CASE_SENSITIVE),
                self.contains(SearchOptions::INCLUDE_IGNORED),
                files_to_include,
                files_to_exclude,
                match_full_paths,
                buffers,
            )
        }
    }
}

pub(crate) fn show_no_more_matches(window: &mut Window, cx: &mut App) {
    window.defer(cx, |window, cx| {
        struct NotifType();
        let notification_id = NotificationId::unique::<NotifType>();

        let Some(workspace) = Workspace::for_window(window, cx) else {
            return;
        };
        workspace.update(cx, |workspace, cx| {
            workspace.show_toast(
                Toast::new(notification_id.clone(), "No more matches").autohide(),
                cx,
            );
        })
    });
}

#[cfg(test)]
mod deleted_text_search_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_turn_on_their_search_options() {
        let off = SearchSettings::default();
        let cases = [
            (off, SearchOptions::NONE),
            (
                SearchSettings {
                    whole_word: true,
                    ..off
                },
                SearchOptions::WHOLE_WORD,
            ),
            (
                SearchSettings {
                    case_sensitive: true,
                    ..off
                },
                SearchOptions::CASE_SENSITIVE,
            ),
            (
                SearchSettings {
                    include_ignored: true,
                    ..off
                },
                SearchOptions::INCLUDE_IGNORED,
            ),
            (SearchSettings { regex: true, ..off }, SearchOptions::REGEX),
        ];

        for (settings, options) in cases {
            assert_eq!(SearchOptions::from_settings(&settings), options);
        }
    }

    #[test]
    fn a_query_carries_the_options_it_was_built_with() {
        let flags = [
            SearchOptions::WHOLE_WORD,
            SearchOptions::CASE_SENSITIVE,
            SearchOptions::INCLUDE_IGNORED,
            SearchOptions::REGEX,
        ];
        let all = flags.into_iter().collect::<SearchOptions>();

        for options in flags.into_iter().chain([SearchOptions::NONE, all]) {
            let query = options
                .build_query(
                    "x",
                    PathMatcher::default(),
                    PathMatcher::default(),
                    false,
                    None,
                )
                .expect("the query is valid");
            assert_eq!(SearchOptions::from_query(&query), options);
        }
    }

    #[test]
    fn each_option_button_toggles_its_own_option() {
        let cases = [
            (SearchOption::WholeWord, "search::ToggleWholeWord"),
            (SearchOption::CaseSensitive, "search::ToggleCaseSensitive"),
            (SearchOption::IncludeIgnored, "search::ToggleIncludeIgnored"),
            (SearchOption::Regex, "search::ToggleRegex"),
        ];

        for (option, action) in cases {
            assert_eq!(option.to_toggle_action().map(Action::name), Some(action));
        }
    }

    #[test]
    fn each_search_option_maps_to_its_flag() {
        let cases = [
            (SearchOption::WholeWord, SearchOptions::WHOLE_WORD),
            (SearchOption::CaseSensitive, SearchOptions::CASE_SENSITIVE),
            (SearchOption::IncludeIgnored, SearchOptions::INCLUDE_IGNORED),
            (SearchOption::Regex, SearchOptions::REGEX),
            (
                SearchOption::OneMatchPerLine,
                SearchOptions::ONE_MATCH_PER_LINE,
            ),
            (SearchOption::Backwards, SearchOptions::BACKWARDS),
        ];

        for (option, flag) in cases {
            assert_eq!(option.as_options(), flag, "{option:?}");
        }

        assert!(SearchOption::OneMatchPerLine.icon().is_none());
        assert!(SearchOption::Backwards.icon().is_none());
        assert!(SearchOption::OneMatchPerLine.to_toggle_action().is_none());
        assert!(SearchOption::Backwards.to_toggle_action().is_none());
    }
}
