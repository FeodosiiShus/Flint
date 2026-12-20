use super::*;
use gpui::SharedString;
use zed_actions::search_everywhere::Tab;

const ALL_TABS: [Tab; 6] = [
    Tab::All,
    Tab::Classes,
    Tab::Files,
    Tab::Symbols,
    Tab::Actions,
    Tab::Text,
];

#[test]
fn tabs_constant_matches_all_tabs_order() {
    assert_eq!(TABS, ALL_TABS);
}

macro_rules! tab_label_cases {
    ($($name:ident: $tab:expr => $label:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(tab_label($tab), $label);
            }
        )*
    };
}

tab_label_cases!(
    tab_label_all: Tab::All => "All",
    tab_label_classes: Tab::Classes => "Classes",
    tab_label_files: Tab::Files => "Files",
    tab_label_symbols: Tab::Symbols => "Symbols",
    tab_label_actions: Tab::Actions => "Actions",
    tab_label_text: Tab::Text => "Text",
);

macro_rules! adjacent_forward_cases {
    ($($name:ident: $from:expr => $to:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(adjacent_tab($from, true), $to);
            }
        )*
    };
}

adjacent_forward_cases!(
    next_from_all_is_classes: Tab::All => Tab::Classes,
    next_from_classes_is_files: Tab::Classes => Tab::Files,
    next_from_files_is_symbols: Tab::Files => Tab::Symbols,
    next_from_symbols_is_actions: Tab::Symbols => Tab::Actions,
    next_from_actions_is_text: Tab::Actions => Tab::Text,
    next_from_text_wraps_to_all: Tab::Text => Tab::All,
);

macro_rules! adjacent_backward_cases {
    ($($name:ident: $from:expr => $to:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(adjacent_tab($from, false), $to);
            }
        )*
    };
}

adjacent_backward_cases!(
    previous_from_all_wraps_to_text: Tab::All => Tab::Text,
    previous_from_classes_is_all: Tab::Classes => Tab::All,
    previous_from_files_is_classes: Tab::Files => Tab::Classes,
    previous_from_symbols_is_files: Tab::Symbols => Tab::Files,
    previous_from_actions_is_symbols: Tab::Actions => Tab::Symbols,
    previous_from_text_is_actions: Tab::Text => Tab::Actions,
);

#[test]
fn forward_and_backward_tab_walks_return_to_origin() {
    for tab in ALL_TABS {
        assert_eq!(adjacent_tab(adjacent_tab(tab, true), false), tab);
        assert_eq!(adjacent_tab(adjacent_tab(tab, false), true), tab);
    }
}

#[test]
fn six_forward_tab_steps_return_to_origin() {
    for tab in ALL_TABS {
        let mut current = tab;
        for _ in 0..TABS.len() {
            current = adjacent_tab(current, true);
        }
        assert_eq!(current, tab);
    }
}

#[test]
fn six_backward_tab_steps_return_to_origin() {
    for tab in ALL_TABS {
        let mut current = tab;
        for _ in 0..TABS.len() {
            current = adjacent_tab(current, false);
        }
        assert_eq!(current, tab);
    }
}

macro_rules! section_title_cases {
    ($($name:ident: $section:expr => $title:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($section.title(), $title);
            }
        )*
    };
}

section_title_cases!(
    section_title_recent: Section::RecentFiles => "Recent Files",
    section_title_classes: Section::Classes => "Classes",
    section_title_files: Section::Files => "Files",
    section_title_symbols: Section::Symbols => "Symbols",
    section_title_actions: Section::Actions => "Actions",
    section_title_text: Section::Text => "Text",
);

macro_rules! section_tab_cases {
    ($($name:ident: $section:expr => $tab:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($section.tab(), $tab);
            }
        )*
    };
}

section_tab_cases!(
    section_tab_recent_is_files: Section::RecentFiles => Tab::Files,
    section_tab_classes_is_classes: Section::Classes => Tab::Classes,
    section_tab_files_is_files: Section::Files => Tab::Files,
    section_tab_symbols_is_symbols: Section::Symbols => Tab::Symbols,
    section_tab_actions_is_actions: Section::Actions => Tab::Actions,
    section_tab_text_is_text: Section::Text => Tab::Text,
);

macro_rules! section_limit_cases {
    ($($name:ident: $section:expr => $limit:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($section.all_tab_limit(), $limit);
            }
        )*
    };
}

section_limit_cases!(
    section_limit_recent_unlimited: Section::RecentFiles => usize::MAX,
    section_limit_classes_four: Section::Classes => 4,
    section_limit_files_six: Section::Files => 6,
    section_limit_symbols_six: Section::Symbols => 6,
    section_limit_actions_six: Section::Actions => 6,
    section_limit_text_six: Section::Text => 6,
);

macro_rules! entry_section_cases {
    ($($name:ident: $entry:expr => $section:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($entry.section(), $section);
            }
        )*
    };
}

entry_section_cases!(
    entry_header_section_recent: Entry::Header(Section::RecentFiles) => Section::RecentFiles,
    entry_header_section_classes: Entry::Header(Section::Classes) => Section::Classes,
    entry_header_section_files: Entry::Header(Section::Files) => Section::Files,
    entry_header_section_symbols: Entry::Header(Section::Symbols) => Section::Symbols,
    entry_header_section_actions: Entry::Header(Section::Actions) => Section::Actions,
    entry_header_section_text: Entry::Header(Section::Text) => Section::Text,
    entry_item_section_classes: Entry::Item(Section::Classes, 3) => Section::Classes,
    entry_item_section_symbols: Entry::Item(Section::Symbols, 9) => Section::Symbols,
    entry_item_section_actions: Entry::Item(Section::Actions, 0) => Section::Actions,
    entry_item_section_text: Entry::Item(Section::Text, 2) => Section::Text,
    entry_more_section_files: Entry::More(Section::Files) => Section::Files,
    entry_more_section_actions: Entry::More(Section::Actions) => Section::Actions,
    entry_open_in_text_finder_is_text_section: Entry::OpenInTextFinder => Section::Text,
);

#[test]
fn source_is_fast_only_for_files_and_actions() {
    assert!(Source::Files.is_fast());
    assert!(Source::Actions.is_fast());
    assert!(!Source::Symbols.is_fast());
    assert!(!Source::Text.is_fast());
}

macro_rules! searches_cases {
    ($($name:ident: $tab:expr => $files:expr, $actions:expr, $text:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(searches_files($tab), $files);
                assert_eq!(searches_actions($tab), $actions);
                assert_eq!(searches_text($tab), $text);
            }
        )*
    };
}

searches_cases!(
    searches_all_runs_every_source: Tab::All => true, true, true,
    searches_classes_runs_no_source_search: Tab::Classes => false, false, false,
    searches_files_runs_only_files: Tab::Files => true, false, false,
    searches_symbols_runs_no_source_search: Tab::Symbols => false, false, false,
    searches_actions_runs_only_actions: Tab::Actions => false, true, false,
    searches_text_runs_only_text: Tab::Text => false, false, true,
);

macro_rules! symbol_scope_cases {
    ($($name:ident: $tab:expr => $scope:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(symbol_scope($tab), $scope);
            }
        )*
    };
}

symbol_scope_cases!(
    symbol_scope_all_classes_and_others: Tab::All => Some(SymbolScope::ClassesAndOthers),
    symbol_scope_classes_only: Tab::Classes => Some(SymbolScope::ClassesOnly),
    symbol_scope_files_none: Tab::Files => None,
    symbol_scope_symbols_everything: Tab::Symbols => Some(SymbolScope::Everything),
    symbol_scope_actions_none: Tab::Actions => None,
    symbol_scope_text_none: Tab::Text => None,
);

#[test]
fn results_default_is_empty() {
    let results = Results::default();
    assert!(results.files.is_empty());
    assert!(results.symbols.is_empty());
    assert!(results.classes.is_empty());
    assert!(results.other_symbols.is_empty());
    assert!(results.actions.is_empty());
    assert!(results.text.is_empty());
}

#[test]
fn search_debounce_is_one_hundred_millis() {
    assert_eq!(SEARCH_DEBOUNCE, Duration::from_millis(100));
}

#[test]
fn presentation_variants_are_distinct() {
    assert_ne!(Presentation::Modal, Presentation::Panel);
}

#[test]
fn entry_variants_with_same_section_are_not_equal() {
    assert_ne!(
        Entry::Header(Section::Files),
        Entry::Item(Section::Files, 0)
    );
    assert_ne!(Entry::Item(Section::Files, 0), Entry::More(Section::Files));
}

#[test]
fn section_limits_are_smaller_than_section_lengths_in_all_tab_rendering() {
    assert!(Section::Classes.all_tab_limit() < 5);
    assert_eq!(Section::Files.all_tab_limit(), 6);
}

fn command(name: &str) -> (SharedString, Box<dyn Action>) {
    (
        SharedString::from(name.to_string()),
        Box::new(zed_actions::ChangeKeybinding {
            action: name.to_string(),
        }),
    )
}

#[test]
fn build_commands_sorts_actions_by_name() {
    let (commands, candidates) = SearchEverywhereDelegate::build_commands(vec![
        command("Zebra"),
        command("Alpha"),
        command("Middle"),
    ]);
    let names: Vec<_> = commands
        .iter()
        .map(|command| command.name.as_ref())
        .collect();
    assert_eq!(names, vec!["Alpha", "Middle", "Zebra"]);
    let candidate_names: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.string.as_ref())
        .collect();
    assert_eq!(candidate_names, vec!["Alpha", "Middle", "Zebra"]);
}

#[test]
fn build_commands_assigns_candidate_ids_by_sorted_index() {
    let (commands, candidates) = SearchEverywhereDelegate::build_commands(vec![
        command("beta"),
        command("alpha"),
        command("gamma"),
    ]);
    for (index, candidate) in candidates.iter().enumerate() {
        assert_eq!(candidate.id, index);
        assert_eq!(candidate.string, commands[index].name);
    }
}

#[test]
fn build_commands_empty_input() {
    let (commands, candidates) = SearchEverywhereDelegate::build_commands(vec![]);
    assert!(commands.is_empty());
    assert!(candidates.is_empty());
}

#[test]
fn build_commands_keeps_duplicate_names_in_stable_order() {
    let (commands, candidates) = SearchEverywhereDelegate::build_commands(vec![
        command("same"),
        command("alpha"),
        command("same"),
    ]);
    assert_eq!(commands[0].name.as_ref(), "alpha");
    assert_eq!(commands[1].name.as_ref(), "same");
    assert_eq!(commands[2].name.as_ref(), "same");
    assert_eq!(candidates[1].id, 1);
    assert_eq!(candidates[2].id, 2);
}

#[test]
fn build_commands_is_case_sensitive_when_sorting() {
    let (commands, _) =
        SearchEverywhereDelegate::build_commands(vec![command("beta"), command("Alpha")]);
    assert_eq!(commands[0].name.as_ref(), "Alpha");
    assert_eq!(commands[1].name.as_ref(), "beta");
}

#[test]
fn build_commands_single_action() {
    let (commands, candidates) = SearchEverywhereDelegate::build_commands(vec![command("only")]);
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].name.as_ref(), "only");
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].id, 0);
    assert_eq!(candidates[0].string.as_ref(), "only");
}
