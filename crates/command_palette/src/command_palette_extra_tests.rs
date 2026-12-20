use std::cmp::Reverse;
use std::collections::VecDeque;

use gpui::App;

use crate::{CommandUsage, QueryHistory, humanize_action_name, normalize_action_query};

macro_rules! humanize_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(humanize_action_name($input), $expected);
        }
    };
}

humanize_case!(humanize_single_name, "toggle", "toggle");
humanize_case!(
    humanize_namespace_and_action,
    "editor::Save",
    "editor: save"
);
humanize_case!(
    humanize_namespace_underscores,
    "project_panel::ToggleFocus",
    "project panel: toggle focus"
);
humanize_case!(
    humanize_multiple_underscores,
    "workspace_new::Open",
    "workspace new: open"
);
humanize_case!(
    humanize_action_with_multiple_words,
    "editor::ToggleSoftWrap",
    "editor: toggle soft wrap"
);
humanize_case!(humanize_acronym_url, "editor::OpenURL", "editor: open URL");
humanize_case!(
    humanize_acronym_then_word,
    "editor::OpenURLParser",
    "editor: open URL parser"
);
humanize_case!(
    humanize_acronym_at_start_preserves_acronym,
    "JSON::Format",
    " JSON: format"
);
humanize_case!(
    humanize_acronym_with_localized_name,
    "language_selector::SelectLocalizedLayout",
    "language selector: select localized layout"
);
humanize_case!(
    humanize_uppercase_run_then_lower,
    "editor::CtrlA",
    "editor: ctrl a"
);
humanize_case!(humanize_four_colons_interleave_spaces, "a::::b", "a: : b");
humanize_case!(humanize_triple_colon, "a:::b", "a: :b");
humanize_case!(humanize_leading_colons, "::Action", ": action");
humanize_case!(humanize_empty_string, "", "");
humanize_case!(humanize_underscore_only, "_", " ");
humanize_case!(humanize_colon_only, ":", ":");
humanize_case!(humanize_lowercase_unchanged, "abcdef", "abcdef");
humanize_case!(humanize_digits_unchanged, "action2", "action2");
humanize_case!(humanize_hyphen_unchanged, "open-file", "open-file");
humanize_case!(humanize_consecutive_underscores, "a__b", "a  b");
humanize_case!(humanize_leading_underscore, "_a", " a");
humanize_case!(humanize_trailing_underscore, "a_", "a ");
humanize_case!(
    humanize_camel_case_two_words,
    "editor::GoToLine",
    "editor: go to line"
);
humanize_case!(
    humanize_camel_case_long,
    "workspace::ToggleBottomDock",
    "workspace: toggle bottom dock"
);
humanize_case!(
    humanize_acronym_before_lowercase,
    "editor::HTMLPreview",
    "editor: HTML preview"
);
humanize_case!(humanize_two_acronyms, "a::URLAPI", "a: URLAPI");
humanize_case!(humanize_single_upper_after_lower, "abcDef", "abc def");
humanize_case!(humanize_single_upper_at_start_prepends_space, "Abc", " abc");
humanize_case!(
    humanize_namespace_with_underscore_only,
    "my_panel::Close",
    "my panel: close"
);
humanize_case!(
    humanize_unicode_letters_preserved,
    "editor::ExecuteSignal",
    "editor: execute signal"
);
humanize_case!(
    humanize_dash_prefix,
    "a::OpenInNewWindow",
    "a: open in new window"
);
humanize_case!(
    humanize_action_with_number,
    "editor::GotoLine2",
    "editor: goto line2"
);
humanize_case!(
    humanize_uppercase_run_then_digit,
    "editor::F12",
    "editor: f12"
);
humanize_case!(humanize_colon_after_space, "a: :b", "a: :b");
humanize_case!(humanize_single_letter_namespace, "a::b", "a: b");
humanize_case!(
    humanize_uppercase_letter_then_lower,
    "editor::OpenT",
    "editor: open t"
);

macro_rules! normalize_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(normalize_action_query($input), $expected);
        }
    };
}

normalize_case!(normalize_empty, "", "");
normalize_case!(normalize_whitespace_only, "   \t  ", "");
normalize_case!(normalize_trims_leading, "  editor", "editor");
normalize_case!(normalize_trims_trailing, "editor  ", "editor");
normalize_case!(
    normalize_collapses_internal_spaces,
    "editor   backspace",
    "editor backspace"
);
normalize_case!(
    normalize_collapses_tabs_and_spaces,
    "editor \t backspace",
    "editor backspace"
);
normalize_case!(
    normalize_double_colon,
    "editor::backspace",
    "editor:backspace"
);
normalize_case!(
    normalize_many_colons,
    "editor::::backspace",
    "editor:backspace"
);
normalize_case!(
    normalize_space_between_colons_kept,
    "editor: :backspace",
    "editor: :backspace"
);
normalize_case!(
    normalize_underscore_to_space,
    "toggle_focus",
    "toggle focus"
);
normalize_case!(
    normalize_multiple_underscores,
    "toggle__focus",
    "toggle focus"
);
normalize_case!(
    normalize_underscore_namespace,
    "terminal_panel::Toggle",
    "terminal panel:Toggle"
);
normalize_case!(normalize_underscore_and_colon_space, "a_b:  c", "a b: c");
normalize_case!(normalize_underscore_before_space_collapses, "_ a", " a");
normalize_case!(normalize_colon_only, ":", ":");
normalize_case!(normalize_colons_only, "::::", ":");
normalize_case!(
    normalize_preserves_case,
    "Editor::Backspace",
    "Editor:Backspace"
);
normalize_case!(normalize_slash_preserved, "a/b::c", "a/b:c");
normalize_case!(normalize_hyphen_preserved, "ctrl-a", "ctrl-a");
normalize_case!(normalize_digits_preserved, "action 123", "action 123");
normalize_case!(normalize_mixed_operator_order, "  a_b  ::  c  ", "a b : c");
normalize_case!(normalize_single_char, "x", "x");
normalize_case!(normalize_single_colon_in_middle, "a:b", "a:b");
normalize_case!(normalize_trailing_colon_after_space, "a :", "a :");
normalize_case!(normalize_newlines_collapsed, "a\n\nb", "a\nb");
normalize_case!(
    normalize_unicode_preserved,
    "éclair::Toggle",
    "éclair:Toggle"
);

fn seeded_history(entries: &[&str]) -> QueryHistory {
    QueryHistory {
        history: Some(entries.iter().map(|entry| entry.to_string()).collect()),
        cursor: None,
        prefix: None,
    }
}

macro_rules! history_previous_fresh_case {
    ($name:ident, $entries:expr, $query:expr, $expected:expr) => {
        #[gpui::test]
        fn $name(cx: &mut App) {
            let mut history = seeded_history($entries);
            let result = history.previous($query, cx).map(ToString::to_string);
            assert_eq!(result.as_deref(), $expected);
        }
    };
}

history_previous_fresh_case!(
    history_previous_empty_history_returns_none,
    &[] as &[&str],
    "",
    None
);
history_previous_fresh_case!(history_previous_single_entry, &["alpha"], "", Some("alpha"));
history_previous_fresh_case!(
    history_previous_empty_query_returns_most_recent,
    &["alpha", "beta", "gamma"],
    "",
    Some("gamma")
);
history_previous_fresh_case!(
    history_previous_prefix_selects_matching_recent,
    &["open file", "select all", "select line", "backspace"],
    "sel",
    Some("select line")
);
history_previous_fresh_case!(
    history_previous_prefix_no_match_returns_none,
    &["alpha", "beta"],
    "zzz",
    None
);
history_previous_fresh_case!(
    history_previous_prefix_exact_matches,
    &["select", "select all"],
    "select",
    Some("select all")
);
history_previous_fresh_case!(
    history_previous_prefix_case_sensitive,
    &["Select all", "select line"],
    "select",
    Some("select line")
);
history_previous_fresh_case!(
    history_previous_prefix_matches_middle_entry,
    &["alpha", "beta", "alphabet"],
    "alp",
    Some("alphabet")
);
history_previous_fresh_case!(
    history_previous_space_prefix,
    &["a b", "ab"],
    "a ",
    Some("a b")
);
history_previous_fresh_case!(
    history_previous_unicode_prefix,
    &["éclair", "eclair"],
    "é",
    Some("éclair")
);

macro_rules! history_sequence_case {
    ($name:ident, $entries:expr, $steps:expr, $expected:expr) => {
        #[gpui::test]
        fn $name(cx: &mut App) {
            let mut history = seeded_history($entries);
            let mut current = String::new();
            let mut results = Vec::new();
            for step in $steps {
                let next = if *step == "up" {
                    history.previous(&current, cx)
                } else {
                    history.next(&current, cx)
                };
                if let Some(value) = next {
                    current = value.to_string();
                }
                results.push(current.clone());
            }
            let expected: Vec<String> = $expected.into_iter().map(ToString::to_string).collect();
            assert_eq!(results, expected);
        }
    };
}

history_sequence_case!(
    history_walk_up_twice,
    &["alpha", "beta", "gamma"],
    &["up", "up"],
    vec!["gamma", "beta"]
);
history_sequence_case!(
    history_walk_up_then_down,
    &["alpha", "beta", "gamma"],
    &["up", "down"],
    vec!["gamma", "gamma"]
);
history_sequence_case!(
    history_walk_up_three_times,
    &["alpha", "beta", "gamma"],
    &["up", "up", "up"],
    vec!["gamma", "beta", "alpha"]
);

#[gpui::test]
fn history_prefix_up_twice(cx: &mut App) {
    let mut history = seeded_history(&["open file", "select all", "select line", "backspace"]);
    assert_eq!(history.previous("sel", cx), Some("select line"));
    assert_eq!(history.previous("select line", cx), Some("select all"));
    assert_eq!(history.next("select all", cx), Some("select line"));
    assert_eq!(history.next("select line", cx), None);
}

#[gpui::test]
fn history_previous_then_next_returns_newer_entry(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta", "gamma"]);
    assert_eq!(history.previous("", cx), Some("gamma"));
    assert_eq!(history.previous("gamma", cx), Some("beta"));
    assert_eq!(history.next("beta", cx), Some("gamma"));
    assert_eq!(history.next("gamma", cx), None);
}

#[gpui::test]
fn history_next_without_navigation_returns_none(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta"]);
    assert_eq!(history.next("", cx), None);
    assert!(!history.is_navigating());
}

#[gpui::test]
fn history_previous_enters_navigation_state(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta"]);
    assert!(history.previous("", cx).is_some());
    assert!(history.is_navigating());
}

#[gpui::test]
fn history_reset_cursor_clears_navigation(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta"]);
    history.previous("", cx);
    assert!(history.is_navigating());
    history.reset_cursor();
    assert!(!history.is_navigating());
    assert_eq!(history.prefix, None);
}

#[gpui::test]
fn history_prefix_search_skips_non_matching_entries(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta", "alphabet", "alpine"]);
    assert_eq!(history.previous("alp", cx), Some("alpine"));
    assert_eq!(history.previous("alpine", cx), Some("alphabet"));
    assert_eq!(history.next("alphabet", cx), Some("alpine"));
}

#[gpui::test]
fn history_validate_cursor_clears_when_query_changes(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta"]);
    assert_eq!(history.previous("", cx), Some("beta"));
    let cursor = history.validate_cursor("edited", cx);
    assert_eq!(cursor, None);
    assert_eq!(history.prefix, None);
}

#[gpui::test]
fn history_validate_cursor_keeps_matching_query(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta"]);
    assert_eq!(history.previous("", cx), Some("beta"));
    let cursor = history.validate_cursor("beta", cx);
    assert_eq!(cursor, Some(1));
}

#[gpui::test]
fn history_add_pushes_new_entry(cx: &mut App) {
    let mut history = seeded_history(&["alpha"]);
    history.add("beta".to_string(), cx);
    let entries: Vec<String> = history
        .history
        .as_ref()
        .expect("history")
        .iter()
        .cloned()
        .collect();
    assert_eq!(entries, vec!["alpha".to_string(), "beta".to_string()]);
}

#[gpui::test]
fn history_add_moves_existing_entry_to_back(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta", "gamma"]);
    history.add("alpha".to_string(), cx);
    let entries: Vec<String> = history
        .history
        .as_ref()
        .expect("history")
        .iter()
        .cloned()
        .collect();
    assert_eq!(
        entries,
        vec!["beta".to_string(), "gamma".to_string(), "alpha".to_string()]
    );
}

#[gpui::test]
fn history_add_resets_navigation_cursor(cx: &mut App) {
    let mut history = seeded_history(&["alpha", "beta"]);
    history.previous("", cx);
    history.add("gamma".to_string(), cx);
    assert!(!history.is_navigating());
    assert_eq!(history.prefix, None);
}

#[test]
fn command_usage_orders_by_last_invoked_then_invocations() {
    let older_many = CommandUsage {
        last_invoked: 100,
        invocations: 50,
    };
    let newer_less = CommandUsage {
        last_invoked: 200,
        invocations: 1,
    };
    assert!(older_many < newer_less);
    assert_eq!(older_many.cmp(&newer_less), std::cmp::Ordering::Less);
}

#[test]
fn command_usage_same_timestamp_orders_by_invocations() {
    let fewer = CommandUsage {
        last_invoked: 100,
        invocations: 2,
    };
    let more = CommandUsage {
        last_invoked: 100,
        invocations: 5,
    };
    assert!(fewer < more);
}

#[test]
fn command_usage_reverse_sorts_recent_first() {
    let mut usages = vec![
        CommandUsage {
            last_invoked: 10,
            invocations: 1,
        },
        CommandUsage {
            last_invoked: 30,
            invocations: 3,
        },
        CommandUsage {
            last_invoked: 20,
            invocations: 2,
        },
    ];
    usages.sort_by_key(|usage| Reverse(*usage));
    let timestamps: Vec<_> = usages.iter().map(|usage| usage.last_invoked).collect();
    assert_eq!(timestamps, vec![30, 20, 10]);
}

#[test]
fn command_usage_equality_checks_both_fields() {
    let base = CommandUsage {
        last_invoked: 5,
        invocations: 2,
    };
    assert!(
        base == CommandUsage {
            last_invoked: 5,
            invocations: 2,
        }
    );
    assert!(
        base != CommandUsage {
            last_invoked: 5,
            invocations: 3,
        }
    );
    assert!(
        base != CommandUsage {
            last_invoked: 6,
            invocations: 2,
        }
    );
}

#[test]
fn seeded_history_forwards_equality() {
    let history = seeded_history(&["a", "b"]);
    assert_eq!(
        history.history.as_ref().expect("seeded"),
        &VecDeque::from(vec!["a".to_string(), "b".to_string()])
    );
}
