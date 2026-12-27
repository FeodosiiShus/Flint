use std::cell::RefCell;

use git::console::{GitConsoleChunk, GitConsoleContentType, GitConsoleLine};
use gpui::{SharedString, px, rgb};

use super::console::{self, ConsoleDocument};
use super::content_tabs::{
    self, ContentTabKey, ContentTabs, TabSlot, TabStripLayout, layout_tab_strip,
    order_weight_for_tab_name,
};
use super::header::{
    TabMenuCommand, TabMenuItem, pill_vertical_geometry, tab_menu_items, tab_width,
};
use super::persistence::{self, PersistedLogTab, PersistedTabs, restore_plan, uuid_from_random};
use super::{CloseActiveTab, SelectNextTab, SelectPreviousTab, ShowListOfTabs, TabMenuState};

fn log(id: &str) -> ContentTabKey {
    ContentTabKey::Log(SharedString::from(id.to_string()))
}

fn line(text: &str, content_type: GitConsoleContentType) -> GitConsoleLine {
    GitConsoleLine::new(vec![GitConsoleChunk {
        text: SharedString::from(text.to_string()),
        content_type,
    }])
    .expect("non-blank line")
}

fn chunk(text: &str, content_type: GitConsoleContentType) -> GitConsoleChunk {
    GitConsoleChunk {
        text: SharedString::from(text.to_string()),
        content_type,
    }
}

fn log_tab(id: &str, has_filters: bool) -> PersistedLogTab {
    PersistedLogTab {
        id: id.to_string(),
        has_filters,
    }
}

#[test]
fn content_tabs_default_is_empty() {
    let tabs = ContentTabs::default();
    assert_eq!(tabs.len(), 0);
    assert_eq!(tabs.keys().count(), 0);
    assert_eq!(tabs.selected(), None);
    assert_eq!(tabs.selected_index(), None);
    assert!(tabs.selection_history().is_empty());
}

#[test]
fn append_adds_new_tab_and_ignores_duplicates() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 10);
    tabs.append(log("a"), 20);
    assert_eq!(tabs.len(), 1);
    assert!(tabs.contains(&log("a")));
    assert_eq!(tabs.index_of(&log("a")), Some(0));
}

#[test]
fn append_preserves_insertion_order_regardless_of_weight() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("high"), 100);
    tabs.append(log("low"), 1);
    assert_eq!(
        tabs.keys().cloned().collect::<Vec<_>>(),
        vec![log("high"), log("low")]
    );
}

#[test]
fn insert_by_weight_places_before_first_higher_weight() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    tabs.append(log("b"), 100);
    tabs.insert_by_weight(ContentTabKey::Console, 60);
    assert_eq!(
        tabs.keys().cloned().collect::<Vec<_>>(),
        vec![log("a"), ContentTabKey::Console, log("b")]
    );
}

#[test]
fn insert_by_weight_at_end_when_all_weights_lower_or_equal() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    tabs.append(log("b"), 50);
    tabs.insert_by_weight(ContentTabKey::Console, 60);
    assert_eq!(
        tabs.keys().cloned().collect::<Vec<_>>(),
        vec![log("a"), log("b"), ContentTabKey::Console]
    );
}

#[test]
fn insert_by_weight_ignores_duplicate_key() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 100);
    tabs.insert_by_weight(log("a"), 1);
    assert_eq!(tabs.len(), 1);
}

#[test]
fn order_weight_for_tab_name_maps_known_and_other_names() {
    assert_eq!(order_weight_for_tab_name("Log"), 50);
    assert_eq!(order_weight_for_tab_name("Console"), 60);
    assert_eq!(order_weight_for_tab_name("Log: HEAD"), 100);
    assert_eq!(order_weight_for_tab_name(""), 100);
    assert_eq!(order_weight_for_tab_name("log"), 100);
}

#[test]
fn content_tabs_console_tab_name_constant_matches_console_key() {
    assert_eq!(content_tabs::CONSOLE_TAB_NAME, "Console");
    assert_eq!(content_tabs::LOG_TAB_NAME, "Log");
}

#[test]
fn select_unknown_tab_returns_false_and_leaves_selection() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    assert!(!tabs.select(&log("missing")));
    assert_eq!(tabs.selected(), None);
    assert!(tabs.selection_history().is_empty());
}

#[test]
fn select_changed_tab_updates_history_most_recent_first() {
    let mut tabs = ContentTabs::default();
    for name in ["a", "b", "c"] {
        tabs.append(log(name), 50);
    }
    assert!(tabs.select(&log("a")));
    assert!(tabs.select(&log("b")));
    assert_eq!(tabs.selection_history().to_vec(), vec![log("b"), log("a")]);
    assert!(tabs.select(&log("a")));
    assert_eq!(tabs.selection_history().to_vec(), vec![log("a"), log("b")]);
}

#[test]
fn select_same_tab_returns_false_without_duplicating_history() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    assert!(tabs.select(&log("a")));
    assert!(!tabs.select(&log("a")));
    assert_eq!(tabs.selection_history().to_vec(), vec![log("a")]);
}

#[test]
fn selected_index_follows_selected_key() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    tabs.append(log("b"), 50);
    tabs.select(&log("b"));
    assert_eq!(tabs.selected_index(), Some(1));
}

#[test]
fn remove_unknown_tab_returns_false() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    assert!(!tabs.remove(&log("missing")));
    assert_eq!(tabs.len(), 1);
}

#[test]
fn remove_non_selected_tab_keeps_selection_on_same_key() {
    let mut tabs = ContentTabs::default();
    for name in ["a", "b", "c"] {
        tabs.append(log(name), 50);
    }
    tabs.select(&log("c"));
    assert!(tabs.remove(&log("a")));
    assert_eq!(tabs.selected(), Some(&log("c")));
    assert_eq!(tabs.selected_index(), Some(1));
}

#[test]
fn remove_non_selected_before_selection_shifts_selected_index() {
    let mut tabs = ContentTabs::default();
    for name in ["a", "b", "c"] {
        tabs.append(log(name), 50);
    }
    tabs.select(&log("b"));
    assert!(tabs.remove(&log("c")));
    assert_eq!(tabs.selected(), Some(&log("b")));
    assert_eq!(tabs.selected_index(), Some(1));
}

#[test]
fn remove_selected_first_tab_selects_next_or_previous_by_history() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    tabs.append(log("b"), 50);
    tabs.select(&log("a"));
    assert!(tabs.remove(&log("a")));
    assert_eq!(tabs.selected(), Some(&log("b")));
}

#[test]
fn remove_selected_middle_tab_selects_previous_tab() {
    let mut tabs = ContentTabs::default();
    for name in ["a", "b", "c"] {
        tabs.append(log(name), 50);
    }
    tabs.select(&log("b"));
    assert!(tabs.remove(&log("b")));
    assert_eq!(tabs.selected(), Some(&log("a")));
}

#[test]
fn remove_selected_uses_selection_history_head_before_index() {
    let mut tabs = ContentTabs::default();
    for name in ["a", "b", "c"] {
        tabs.append(log(name), 50);
    }
    tabs.select(&log("c"));
    tabs.select(&log("a"));
    tabs.select(&log("b"));
    assert!(tabs.remove(&log("b")));
    assert_eq!(tabs.selected(), Some(&log("a")));
}

#[test]
fn remove_selected_only_tab_leaves_no_selection() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    tabs.select(&log("a"));
    assert!(tabs.remove(&log("a")));
    assert_eq!(tabs.len(), 0);
    assert_eq!(tabs.selected(), None);
}

#[test]
fn remove_last_remaining_unselected_tab_works() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    assert!(tabs.remove(&log("a")));
    assert_eq!(tabs.len(), 0);
    assert_eq!(tabs.selected(), None);
}

#[test]
fn next_and_previous_without_selection_start_at_edges() {
    let mut tabs = ContentTabs::default();
    tabs.append(log("a"), 50);
    tabs.append(log("b"), 50);
    tabs.append(log("c"), 50);
    assert_eq!(tabs.next_key(), Some(log("a")));
    assert_eq!(tabs.previous_key(), Some(log("c")));
}

#[test]
fn next_and_previous_from_middle_wrap() {
    let mut tabs = ContentTabs::default();
    for name in ["a", "b", "c"] {
        tabs.append(log(name), 50);
    }
    tabs.select(&log("b"));
    assert_eq!(tabs.next_key(), Some(log("c")));
    assert_eq!(tabs.previous_key(), Some(log("a")));
    tabs.select(&log("c"));
    assert_eq!(tabs.next_key(), Some(log("a")));
    tabs.select(&log("a"));
    assert_eq!(tabs.previous_key(), Some(log("c")));
}

#[test]
fn next_and_previous_need_at_least_two_tabs() {
    let mut tabs = ContentTabs::default();
    assert_eq!(tabs.next_key(), None);
    assert_eq!(tabs.previous_key(), None);
    tabs.append(log("a"), 50);
    tabs.select(&log("a"));
    assert_eq!(tabs.next_key(), None);
    assert_eq!(tabs.previous_key(), None);
}

#[test]
fn layout_without_available_width_keeps_every_tab_full() {
    let layout = layout_tab_strip(&[px(50.), px(60.)], Some(1), None, px(20.));
    assert_eq!(layout.slots, vec![TabSlot::Full, TabSlot::Full]);
    assert!(!layout.has_dropped_tabs);
    assert!(layout.hidden_indices().is_empty());
}

#[test]
fn layout_with_empty_widths_has_no_slots() {
    let layout = layout_tab_strip(&[], None, Some(px(100.)), px(20.));
    assert!(layout.slots.is_empty());
    assert!(!layout.has_dropped_tabs);
    assert!(layout.hidden_indices().is_empty());
}

#[test]
fn layout_all_tabs_fit_fully_when_widths_fit() {
    let layout = layout_tab_strip(&[px(100.), px(100.)], Some(0), Some(px(221.)), px(20.));
    assert_eq!(layout.slots, vec![TabSlot::Full, TabSlot::Full]);
    assert!(!layout.has_dropped_tabs);
}

#[test]
fn layout_squeezes_the_tab_touching_the_boundary() {
    let layout = layout_tab_strip(&[px(100.), px(50.)], Some(0), Some(px(150.)), px(0.));
    assert_eq!(
        layout.slots,
        vec![TabSlot::Full, TabSlot::Squeezed(px(50.))]
    );
    assert!(!layout.has_dropped_tabs);
}

#[test]
fn layout_exact_fit_width_is_squeezed_by_strict_comparison() {
    let layout = layout_tab_strip(&[px(100.)], Some(0), Some(px(100.)), px(0.));
    assert_eq!(layout.slots, vec![TabSlot::Squeezed(px(100.))]);
}

#[test]
fn layout_wide_width_after_toolbar_is_clamped_to_zero() {
    let layout = layout_tab_strip(&[px(200.)], Some(0), Some(px(100.)), px(50.));
    assert_eq!(layout.slots, vec![TabSlot::Squeezed(px(50.))]);
}

#[test]
fn layout_with_toolbar_larger_than_available_squeezes_to_zero() {
    let layout = layout_tab_strip(&[px(200.)], Some(0), Some(px(30.)), px(50.));
    assert_eq!(layout.slots, vec![TabSlot::Squeezed(px(0.))]);
}

#[test]
fn layout_drops_from_the_end_when_selected_is_first() {
    let layout = layout_tab_strip(
        &[px(100.), px(50.), px(60.)],
        Some(0),
        Some(px(130.)),
        px(10.),
    );
    assert_eq!(
        layout.slots,
        vec![TabSlot::Full, TabSlot::Hidden, TabSlot::Hidden]
    );
    assert!(layout.has_dropped_tabs);
    assert_eq!(layout.hidden_indices(), vec![1, 2]);
}

#[test]
fn layout_drops_from_the_front_when_earlier_tab_is_unselected() {
    let layout = layout_tab_strip(
        &[px(50.), px(50.), px(50.)],
        Some(1),
        Some(px(105.)),
        px(0.),
    );
    assert_eq!(
        layout.slots,
        vec![TabSlot::Hidden, TabSlot::Full, TabSlot::Full]
    );
    assert!(layout.has_dropped_tabs);
}

#[test]
fn layout_keeps_selected_tab_while_dropping_edges() {
    let layout = layout_tab_strip(
        &[px(100.), px(100.), px(100.), px(100.)],
        Some(2),
        Some(px(250.)),
        px(10.),
    );
    assert!(matches!(layout.slots[0], TabSlot::Hidden | TabSlot::Full));
    assert!(matches!(layout.slots[1], TabSlot::Hidden | TabSlot::Full));
    assert_ne!(layout.slots[2], TabSlot::Hidden);
    assert!(layout.has_dropped_tabs);
}

#[test]
fn layout_single_overwide_tab_is_squeezed_not_dropped() {
    let layout = layout_tab_strip(&[px(100.)], Some(0), Some(px(80.)), px(10.));
    assert_eq!(layout.slots, vec![TabSlot::Squeezed(px(70.))]);
    assert!(!layout.has_dropped_tabs);
}

#[test]
fn tab_strip_layout_hidden_indices_empty_when_none_hidden() {
    let layout = TabStripLayout {
        slots: vec![TabSlot::Full, TabSlot::Squeezed(px(10.))],
        has_dropped_tabs: false,
    };
    assert!(layout.hidden_indices().is_empty());
}

#[test]
fn tab_strip_layout_hidden_indices_lists_all_hidden_positions() {
    let layout = TabStripLayout {
        slots: vec![
            TabSlot::Hidden,
            TabSlot::Full,
            TabSlot::Hidden,
            TabSlot::Squeezed(px(5.)),
        ],
        has_dropped_tabs: true,
    };
    assert_eq!(layout.hidden_indices(), vec![0, 2]);
}

#[test]
fn restore_plan_with_no_tabs_is_empty() {
    let plan = restore_plan(&[]);
    assert!(plan.reopened.is_empty());
    assert!(plan.dropped.is_empty());
}

#[test]
fn restore_plan_keeps_single_filterless_tab_and_drops_others() {
    let plan = restore_plan(&[
        log_tab("a", false),
        log_tab("b", false),
        log_tab("c", false),
    ]);
    assert_eq!(plan.reopened, vec!["a"]);
    assert_eq!(plan.dropped, vec!["b", "c"]);
}

#[test]
fn restore_plan_reopens_every_filtered_tab() {
    let plan = restore_plan(&[log_tab("a", true), log_tab("b", true)]);
    assert_eq!(plan.reopened, vec!["a", "b"]);
    assert!(plan.dropped.is_empty());
}

#[test]
fn restore_plan_mixed_keeps_first_filterless_and_every_filtered() {
    let plan = restore_plan(&[
        log_tab("plain1", false),
        log_tab("filtered", true),
        log_tab("plain2", false),
        log_tab("plain3", false),
    ]);
    assert_eq!(plan.reopened, vec!["plain1", "filtered"]);
    assert_eq!(plan.dropped, vec!["plain2", "plain3"]);
}

#[test]
fn restore_plan_preserves_input_order_in_lists() {
    let plan = restore_plan(&[
        log_tab("z", true),
        log_tab("a", false),
        log_tab("m", true),
        log_tab("b", false),
    ]);
    assert_eq!(plan.reopened, vec!["z", "a", "m"]);
    assert_eq!(plan.dropped, vec!["b"]);
}

#[test]
fn restore_plan_keeps_one_filterless_even_after_filtered_tabs() {
    let plan = restore_plan(&[
        log_tab("f", true),
        log_tab("p", false),
        log_tab("p2", false),
    ]);
    assert_eq!(plan.reopened, vec!["f", "p"]);
    assert_eq!(plan.dropped, vec!["p2"]);
}

#[test]
fn uuid_from_zero_has_version_four_and_ietf_variant() {
    assert_eq!(uuid_from_random(0), "00000000-0000-4000-8000-000000000000");
}

#[test]
fn uuid_from_max_sets_version_and_variant_bits() {
    assert_eq!(
        uuid_from_random(u128::MAX),
        "ffffffff-ffff-4fff-bfff-ffffffffffff"
    );
}

#[test]
fn uuid_from_random_preserves_all_other_bits() {
    assert_eq!(
        uuid_from_random(0x0123_4567_89ab_cdef_0011_2233_4455_6677),
        "01234567-89ab-4def-8011-223344556677"
    );
}

#[test]
fn uuid_from_random_is_deterministic() {
    let value = 0xdead_beef_cafe_babe_1234_5678_9abc_def0;
    assert_eq!(uuid_from_random(value), uuid_from_random(value));
}

macro_rules! uuid_shape_cases {
    ($(($name:ident, $value:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let uuid = uuid_from_random($value);
                assert_eq!(uuid.len(), 36);
                assert_eq!(&uuid[8..9], "-");
                assert_eq!(&uuid[13..14], "-");
                assert_eq!(&uuid[18..19], "-");
                assert_eq!(&uuid[23..24], "-");
                assert_eq!(&uuid[14..15], "4");
                assert!(matches!(&uuid[19..20], "8" | "9" | "a" | "b"));
                assert!(uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
            }
        )*
    };
}

uuid_shape_cases![
    (uuid_shape_zero, 0u128),
    (uuid_shape_one, 1u128),
    (uuid_shape_small, 0x1234u128),
    (uuid_shape_mid, 0x1234_5678_9abc_def0u128),
    (
        uuid_shape_high,
        0xffff_eeee_dddd_cccc_bbbb_aaaa_9999_8888u128
    ),
    (uuid_shape_max, u128::MAX),
];

#[test]
fn new_log_tab_id_calls_predicate_and_returns_fresh_id() {
    let seen = RefCell::new(Vec::new());
    let id = persistence::new_log_tab_id(|candidate| {
        seen.borrow_mut().push(candidate.to_string());
        false
    });
    assert_eq!(seen.borrow().as_slice(), std::slice::from_ref(&id));
    assert_eq!(id.len(), 36);
}

#[test]
fn persisted_tabs_default_has_no_tabs_and_no_selection() {
    let tabs = PersistedTabs::default();
    assert!(tabs.log_tabs.is_empty());
    assert_eq!(tabs.selected_tab, None);
}

#[test]
fn persisted_tabs_deserialize_empty_object_to_default() {
    let tabs: PersistedTabs = serde_json::from_str("{}").expect("defaults");
    assert_eq!(tabs, PersistedTabs::default());
}

#[test]
fn persisted_tabs_round_trip_through_json() {
    let tabs = PersistedTabs {
        log_tabs: vec![log_tab("first", true), log_tab("second", false)],
        selected_tab: Some("second".to_string()),
    };
    let raw = serde_json::to_string(&tabs).expect("serializes");
    let read: PersistedTabs = serde_json::from_str(&raw).expect("deserializes");
    assert_eq!(read, tabs);
}

#[test]
fn persisted_tabs_ignore_unknown_fields() {
    let json = r#"{"log_tabs":[{"id":"x","has_filters":false}],"selected_tab":"x","future":true}"#;
    let tabs: PersistedTabs = serde_json::from_str(json).expect("deserializes");
    assert_eq!(tabs.log_tabs, vec![log_tab("x", false)]);
    assert_eq!(tabs.selected_tab.as_deref(), Some("x"));
}

#[test]
fn persisted_log_tab_requires_id_and_has_filters() {
    assert!(serde_json::from_str::<PersistedTabs>(r#"{"log_tabs":[{"id":"x"}]}"#).is_err());
    assert!(
        serde_json::from_str::<PersistedTabs>(r#"{"log_tabs":[{"has_filters":false}]}"#).is_err()
    );
}

#[test]
fn persisted_tabs_reject_wrong_types() {
    assert!(serde_json::from_str::<PersistedTabs>(r#"{"log_tabs":"x"}"#).is_err());
    assert!(serde_json::from_str::<PersistedTabs>(r#"{"selected_tab":3}"#).is_err());
}

#[test]
fn console_color_matches_intellij_palette() {
    use GitConsoleContentType::{ErrorOutput, NormalOutput, SystemOutput};
    let expected = |value: u32| -> gpui::Hsla { rgb(value).into() };
    assert_eq!(
        console::console_color(ErrorOutput, false),
        expected(0xF75464)
    );
    assert_eq!(
        console::console_color(NormalOutput, false),
        expected(0xBCBEC4)
    );
    assert_eq!(
        console::console_color(SystemOutput, false),
        expected(0xBCBEC4)
    );
    assert_eq!(
        console::console_color(ErrorOutput, true),
        expected(0x7F0000)
    );
    assert_eq!(
        console::console_color(NormalOutput, true),
        expected(0x000000)
    );
    assert_eq!(
        console::console_color(SystemOutput, true),
        expected(0x00007F)
    );
}

#[test]
fn line_length_counts_chunks_and_newline() {
    let single = line("hello", GitConsoleContentType::NormalOutput);
    assert_eq!(console::line_length(&single), 6);
}

#[test]
fn line_length_sums_all_chunks_and_newline() {
    let multi = GitConsoleLine::new(vec![
        chunk("ab", GitConsoleContentType::NormalOutput),
        chunk("cde", GitConsoleContentType::ErrorOutput),
    ])
    .expect("line");
    assert_eq!(console::line_length(&multi), 6);
}

#[test]
fn line_length_for_empty_line_is_one() {
    let empty = GitConsoleLine { chunks: Vec::new() };
    assert_eq!(console::line_length(&empty), 1);
}

#[test]
fn console_document_empty_lines_is_empty() {
    assert_eq!(console::console_document(&[]), ConsoleDocument::default());
}

#[test]
fn console_document_single_normal_line_merges_newline() {
    let document = console::console_document(&[line("abc", GitConsoleContentType::NormalOutput)]);
    assert_eq!(document.text, "abc\n");
    assert_eq!(document.ranges[0], vec![0..4]);
    assert!(document.ranges[1].is_empty());
    assert!(document.ranges[2].is_empty());
}

#[test]
fn console_document_newline_uses_last_chunk_type() {
    let line = GitConsoleLine::new(vec![
        chunk("ab", GitConsoleContentType::NormalOutput),
        chunk("cd", GitConsoleContentType::ErrorOutput),
    ])
    .expect("line");
    let document = console::console_document(&[line]);
    assert_eq!(document.text, "abcd\n");
    assert_eq!(document.ranges[0], vec![0..2]);
    assert_eq!(document.ranges[1], vec![2..5]);
}

#[test]
fn console_document_system_output_goes_to_third_range() {
    let document = console::console_document(&[line("warn", GitConsoleContentType::SystemOutput)]);
    assert_eq!(document.text, "warn\n");
    assert_eq!(document.ranges[2], vec![0..5]);
    assert!(document.ranges[0].is_empty());
}

#[test]
fn console_document_merges_adjacent_ranges_of_same_type() {
    let document = console::console_document(&[
        line("a", GitConsoleContentType::NormalOutput),
        line("b", GitConsoleContentType::NormalOutput),
    ]);
    assert_eq!(document.text, "a\nb\n");
    assert_eq!(document.ranges[0], vec![0..4]);
}

#[test]
fn console_document_splits_ranges_when_type_changes_between_lines() {
    let document = console::console_document(&[
        line("a", GitConsoleContentType::NormalOutput),
        line("b", GitConsoleContentType::ErrorOutput),
        line("c", GitConsoleContentType::NormalOutput),
    ]);
    assert_eq!(document.text, "a\nb\nc\n");
    assert_eq!(document.ranges[0], vec![0..2, 4..6]);
    assert_eq!(document.ranges[1], vec![2..4]);
}

#[test]
fn console_document_handles_multiple_chunks_same_type() {
    let line = GitConsoleLine::new(vec![
        chunk("ab", GitConsoleContentType::NormalOutput),
        chunk("cd", GitConsoleContentType::NormalOutput),
    ])
    .expect("line");
    let document = console::console_document(&[line]);
    assert_eq!(document.text, "abcd\n");
    assert_eq!(document.ranges[0], vec![0..5]);
}

#[test]
fn console_document_skips_empty_chunks_but_newline_takes_last_declared_type() {
    let line = GitConsoleLine {
        chunks: vec![
            chunk("", GitConsoleContentType::ErrorOutput),
            chunk("a", GitConsoleContentType::NormalOutput),
            chunk("", GitConsoleContentType::SystemOutput),
        ],
    };
    let document = console::console_document(&[line]);
    assert_eq!(document.text, "a\n");
    assert_eq!(document.ranges[0], vec![0..1]);
    assert!(document.ranges[1].is_empty());
    assert_eq!(document.ranges[2], vec![1..2]);
}

#[test]
fn console_document_alternating_chunks_produce_separate_ranges() {
    let line = GitConsoleLine {
        chunks: vec![
            chunk("a", GitConsoleContentType::NormalOutput),
            chunk("b", GitConsoleContentType::ErrorOutput),
            chunk("c", GitConsoleContentType::NormalOutput),
            chunk("d", GitConsoleContentType::ErrorOutput),
        ],
    };
    let document = console::console_document(&[line]);
    assert_eq!(document.text, "abcd\n");
    assert_eq!(document.ranges[0], vec![0..1, 2..3]);
    assert_eq!(document.ranges[1], vec![1..2, 3..5]);
}

#[test]
fn console_document_unicode_ranges_use_byte_offsets() {
    let document =
        console::console_document(&[line("привет", GitConsoleContentType::NormalOutput)]);
    let bytes = "привет".len();
    assert_eq!(document.text, "привет\n");
    assert_eq!(document.ranges[0], vec![0..bytes + 1]);
}

#[test]
fn kept_lines_start_for_identical_slices_is_zero() {
    let lines = vec![
        line("a", GitConsoleContentType::NormalOutput),
        line("b", GitConsoleContentType::NormalOutput),
    ];
    assert_eq!(console::kept_lines_start(&lines, &lines), 0);
}

#[test]
fn kept_lines_start_finds_overlap_suffix() {
    let shown = vec![
        line("a", GitConsoleContentType::NormalOutput),
        line("b", GitConsoleContentType::NormalOutput),
        line("c", GitConsoleContentType::NormalOutput),
    ];
    let lines = vec![
        line("b", GitConsoleContentType::NormalOutput),
        line("c", GitConsoleContentType::NormalOutput),
    ];
    assert_eq!(console::kept_lines_start(&shown, &lines), 1);
}

#[test]
fn kept_lines_start_returns_shown_length_without_overlap() {
    let shown = vec![
        line("a", GitConsoleContentType::NormalOutput),
        line("b", GitConsoleContentType::NormalOutput),
    ];
    let lines = vec![line("z", GitConsoleContentType::NormalOutput)];
    assert_eq!(console::kept_lines_start(&shown, &lines), 2);
}

#[test]
fn kept_lines_start_empty_shown_is_zero() {
    let lines = vec![line("a", GitConsoleContentType::NormalOutput)];
    assert_eq!(console::kept_lines_start(&[], &lines), 0);
}

#[test]
fn kept_lines_start_empty_lines_returns_shown_length() {
    let shown = vec![line("a", GitConsoleContentType::NormalOutput)];
    assert_eq!(console::kept_lines_start(&shown, &[]), 1);
}

#[test]
fn kept_lines_start_shown_shorter_than_lines_has_no_overlap() {
    let shown = vec![line("b", GitConsoleContentType::NormalOutput)];
    let lines = vec![
        line("a", GitConsoleContentType::NormalOutput),
        line("b", GitConsoleContentType::NormalOutput),
    ];
    assert_eq!(console::kept_lines_start(&shown, &lines), 1);
}

#[test]
fn kept_lines_start_requires_same_content_not_just_length() {
    let shown = vec![
        line("a", GitConsoleContentType::NormalOutput),
        line("b", GitConsoleContentType::NormalOutput),
    ];
    let lines = vec![
        line("a", GitConsoleContentType::ErrorOutput),
        line("b", GitConsoleContentType::NormalOutput),
    ];
    assert_eq!(console::kept_lines_start(&shown, &lines), 2);
}

#[test]
fn pill_vertical_geometry_for_standard_height() {
    assert_eq!(pill_vertical_geometry(px(28.)), (px(4.), px(20.)));
}

#[test]
fn pill_vertical_geometry_clamps_small_heights_to_minimum_offset() {
    assert_eq!(pill_vertical_geometry(px(20.)), (px(4.), px(12.)));
    assert_eq!(pill_vertical_geometry(px(0.)), (px(4.), px(0.)));
}

#[test]
fn pill_vertical_geometry_centers_on_tall_tabs() {
    assert_eq!(pill_vertical_geometry(px(40.)), (px(6.), px(28.)));
    assert_eq!(pill_vertical_geometry(px(48.)), (px(10.), px(28.)));
}

#[test]
fn tab_width_without_close_sums_insets_and_text() {
    assert_eq!(tab_width(px(10.), false), px(32.));
}

#[test]
fn tab_width_with_close_includes_icon_and_gap() {
    assert_eq!(tab_width(px(10.), true), px(51.));
}

#[test]
fn tab_width_caps_at_maximum() {
    assert_eq!(tab_width(px(1000.), false), px(400.));
    assert_eq!(tab_width(px(1000.), true), px(400.));
}

#[test]
fn tab_width_boundary_is_exact_before_cap() {
    assert_eq!(tab_width(px(377.), false), px(399.));
    assert_eq!(tab_width(px(378.), false), px(400.));
}

#[test]
fn tab_menu_items_with_closeable_tab_shows_close_tab() {
    let state = TabMenuState {
        closeable: true,
        can_close_all: false,
        can_close_others: false,
        can_navigate: false,
    };
    let items = tab_menu_items(&state);
    assert_eq!(
        items,
        vec![
            TabMenuItem::Command {
                command: TabMenuCommand::CloseTab,
                enabled: true
            },
            TabMenuItem::Command {
                command: TabMenuCommand::CloseAllTabs,
                enabled: false
            },
            TabMenuItem::Command {
                command: TabMenuCommand::CloseOtherTabs,
                enabled: false
            },
            TabMenuItem::Separator,
            TabMenuItem::Command {
                command: TabMenuCommand::SelectNextTab,
                enabled: false
            },
            TabMenuItem::Command {
                command: TabMenuCommand::SelectPreviousTab,
                enabled: false
            },
        ]
    );
}

#[test]
fn tab_menu_items_navigation_enables_next_previous_and_show_list() {
    let state = TabMenuState {
        closeable: false,
        can_close_all: false,
        can_close_others: false,
        can_navigate: true,
    };
    let items = tab_menu_items(&state);
    assert_eq!(
        items,
        vec![
            TabMenuItem::Command {
                command: TabMenuCommand::CloseAllTabs,
                enabled: false
            },
            TabMenuItem::Command {
                command: TabMenuCommand::CloseOtherTabs,
                enabled: false
            },
            TabMenuItem::Separator,
            TabMenuItem::Command {
                command: TabMenuCommand::SelectNextTab,
                enabled: true
            },
            TabMenuItem::Command {
                command: TabMenuCommand::SelectPreviousTab,
                enabled: true
            },
            TabMenuItem::Command {
                command: TabMenuCommand::ShowListOfTabs,
                enabled: true
            },
        ]
    );
}

#[test]
fn tab_menu_items_can_close_all_and_others_independently() {
    let state = TabMenuState {
        closeable: true,
        can_close_all: true,
        can_close_others: false,
        can_navigate: false,
    };
    let items = tab_menu_items(&state);
    assert!(items.contains(&TabMenuItem::Command {
        command: TabMenuCommand::CloseAllTabs,
        enabled: true
    }));
    assert!(items.contains(&TabMenuItem::Command {
        command: TabMenuCommand::CloseOtherTabs,
        enabled: false
    }));

    let state = TabMenuState {
        closeable: false,
        can_close_all: false,
        can_close_others: true,
        can_navigate: false,
    };
    let items = tab_menu_items(&state);
    assert!(items.contains(&TabMenuItem::Command {
        command: TabMenuCommand::CloseAllTabs,
        enabled: false
    }));
    assert!(items.contains(&TabMenuItem::Command {
        command: TabMenuCommand::CloseOtherTabs,
        enabled: true
    }));
}

macro_rules! tab_command_label_cases {
    ($(($name:ident, $command:expr, $label:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($command.label(), $label);
            }
        )*
    };
}

tab_command_label_cases![
    (
        tab_command_label_close,
        TabMenuCommand::CloseTab,
        "Close Tab"
    ),
    (
        tab_command_label_close_all,
        TabMenuCommand::CloseAllTabs,
        "Close All Tabs"
    ),
    (
        tab_command_label_close_others,
        TabMenuCommand::CloseOtherTabs,
        "Close Other Tabs"
    ),
    (
        tab_command_label_next,
        TabMenuCommand::SelectNextTab,
        "Select Next Tab"
    ),
    (
        tab_command_label_previous,
        TabMenuCommand::SelectPreviousTab,
        "Select Previous Tab"
    ),
    (
        tab_command_label_show_list,
        TabMenuCommand::ShowListOfTabs,
        "Show List of Tabs"
    ),
];

#[test]
fn tab_command_close_tab_has_close_active_tab_shortcut() {
    let shortcut = TabMenuCommand::CloseTab
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&CloseActiveTab));
}

#[test]
fn tab_command_select_next_has_next_shortcut() {
    let shortcut = TabMenuCommand::SelectNextTab
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&SelectNextTab));
}

#[test]
fn tab_command_select_previous_has_previous_shortcut() {
    let shortcut = TabMenuCommand::SelectPreviousTab
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&SelectPreviousTab));
}

#[test]
fn tab_command_show_list_has_show_list_shortcut() {
    let shortcut = TabMenuCommand::ShowListOfTabs
        .shortcut_action()
        .expect("shortcut");
    assert!(shortcut.partial_eq(&ShowListOfTabs));
}

#[test]
fn close_all_and_close_other_have_no_shortcut() {
    assert!(TabMenuCommand::CloseAllTabs.shortcut_action().is_none());
    assert!(TabMenuCommand::CloseOtherTabs.shortcut_action().is_none());
}
