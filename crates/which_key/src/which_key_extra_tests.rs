use std::cell::Cell;

use collections::HashMap;
use gpui::{App, DummyKeyboardMapper, KeybindingKeystroke, Keystroke, PlatformKeyboardMapper};

use crate::pending_bindings::{PendingBindingRow, group_bindings, prepare_pending_bindings};
use crate::{FILTERED_KEYSTROKES, PendingBinding, map_pending_keystrokes};

fn parse_keystrokes(keystrokes: &str) -> Vec<KeybindingKeystroke> {
    keystrokes
        .split_whitespace()
        .map(|source| {
            KeybindingKeystroke::from_keystroke(
                Keystroke::parse(source).expect("valid test keystroke"),
            )
        })
        .collect()
}

fn canonical_keys(keys: &str) -> String {
    parse_keystrokes(keys)
        .iter()
        .map(|keystroke| keystroke.inner().unparse())
        .collect::<Vec<_>>()
        .join(" ")
}

fn binding(keystrokes: &str, action_name: &str) -> PendingBinding {
    PendingBinding {
        remaining_keystrokes: parse_keystrokes(keystrokes),
        action_name: action_name.into(),
    }
}

fn row_key(row: &PendingBindingRow) -> String {
    row.keystrokes
        .iter()
        .map(|keystroke| keystroke.inner().unparse())
        .collect::<Vec<_>>()
        .join(" ")
}

macro_rules! group_single_case {
    ($name:ident, $bindings:expr, $expected_count:expr, $expected_key:expr, $expected_action:expr, $expected_group:expr) => {
        #[test]
        fn $name() {
            let rows = group_bindings($bindings);
            assert_eq!(rows.len(), $expected_count);
            let row = rows.first().expect("row exists");
            assert_eq!(row_key(row), canonical_keys($expected_key));
            assert_eq!(row.action_name.as_ref(), $expected_action);
            assert_eq!(row.is_group, $expected_group);
        }
    };
}

group_single_case!(
    group_single_binding_stays_individual,
    vec![binding("g h", "go to definition")],
    1,
    "g h",
    "go to definition",
    false
);
group_single_case!(
    group_single_keystroke_binding_stays_individual,
    vec![binding("g", "go to line")],
    1,
    "g",
    "go to line",
    false
);
group_single_case!(
    group_two_bindings_same_first_keystroke,
    vec![
        binding("g h", "go to definition"),
        binding("g l", "go to line")
    ],
    1,
    "g",
    "+2 keybinds",
    true
);
group_single_case!(
    group_three_bindings_same_first_keystroke,
    vec![
        binding("g h", "go to definition"),
        binding("g l", "go to line"),
        binding("g d", "go to declaration")
    ],
    1,
    "g",
    "+3 keybinds",
    true
);
group_single_case!(
    group_adjacent_duplicates_collapse_to_individual,
    vec![binding("g h", "first"), binding("g h", "second")],
    1,
    "g h",
    "first",
    false
);
group_single_case!(
    group_adjacent_duplicate_with_distinct_continuation_groups,
    vec![
        binding("g h", "first"),
        binding("g h", "second"),
        binding("g l", "third")
    ],
    1,
    "g",
    "+2 keybinds",
    true
);
group_single_case!(
    group_non_adjacent_duplicates_are_not_collapsed,
    vec![
        binding("g h", "first"),
        binding("g l", "second"),
        binding("g h", "first")
    ],
    1,
    "g",
    "+3 keybinds",
    true
);
group_single_case!(
    group_single_full_chord_with_continuation_collapses,
    vec![
        binding("cmd-s", "save"),
        binding("cmd-s cmd-,", "save settings")
    ],
    1,
    "cmd-s",
    "+2 keybinds",
    true
);
group_single_case!(
    group_empty_remaining_keystrokes_stays_individual,
    vec![binding("", "empty binding")],
    1,
    "",
    "empty binding",
    false
);
group_single_case!(
    group_two_empty_remaining_keystrokes_collapse_to_first,
    vec![binding("", "first"), binding("", "second")],
    1,
    "",
    "first",
    false
);
group_single_case!(
    group_identical_chords_with_different_actions_collapse,
    vec![binding("g h", "first"), binding("g h", "second")],
    1,
    "g h",
    "first",
    false
);
group_single_case!(
    group_bound_chord_stays_individual_when_unique,
    vec![binding("ctrl-k ctrl-s", "save all")],
    1,
    "ctrl-k ctrl-s",
    "save all",
    false
);

#[test]
fn group_different_first_keystrokes_produce_individual_rows() {
    let rows = group_bindings(vec![
        binding("g h", "first"),
        binding("z l", "second"),
        binding("x", "third"),
    ]);
    assert_eq!(rows.len(), 3);
    let mut keys: Vec<_> = rows.iter().map(row_key).collect();
    keys.sort();
    let expected: Vec<String> = vec!["g h", "x", "z l"]
        .into_iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(keys, expected);
    assert!(rows.iter().all(|row| !row.is_group));
}

#[test]
fn group_mixed_shared_and_unique_first_keystrokes() {
    let rows = group_bindings(vec![
        binding("g h", "first"),
        binding("g l", "second"),
        binding("z", "unique"),
    ]);
    assert_eq!(rows.len(), 2);
    let group = rows
        .iter()
        .find(|row| row_key(row) == "g")
        .expect("group row");
    assert!(group.is_group);
    assert_eq!(group.action_name.as_ref(), "+2 keybinds");
    let unique = rows
        .iter()
        .find(|row| row_key(row) == "z")
        .expect("unique row");
    assert!(!unique.is_group);
    assert_eq!(unique.action_name.as_ref(), "unique");
}

#[test]
fn group_empty_input_produces_no_rows() {
    assert!(group_bindings(Vec::new()).is_empty());
}

macro_rules! prepare_summary_case {
    ($name:ident, $bindings:expr, $expected:expr) => {
        #[gpui::test]
        fn $name(cx: &mut App) {
            let rows = prepare_pending_bindings($bindings, cx);
            let actual: Vec<(String, String, bool)> = rows
                .iter()
                .map(|row| (row_key(row), row.action_name.to_string(), row.is_group))
                .collect();
            let expected: Vec<(String, String, bool)> = $expected
                .into_iter()
                .map(|(keys, action, is_group)| {
                    (canonical_keys(keys), action.to_string(), is_group)
                })
                .collect();
            assert_eq!(actual, expected);
        }
    };
}

prepare_summary_case!(
    prepare_empty_input,
    Vec::new(),
    Vec::<(&str, &str, bool)>::new()
);
prepare_summary_case!(
    prepare_single_binding,
    vec![binding("h", "go left")],
    vec![("h", "go left", false)]
);
prepare_summary_case!(
    prepare_groups_shared_first_keystroke,
    vec![binding("g h", "first"), binding("g l", "second")],
    vec![("g", "+2 keybinds", true)]
);
prepare_summary_case!(
    prepare_non_group_sorts_before_group,
    vec![
        binding("g h", "first"),
        binding("g l", "second"),
        binding("z", "unique")
    ],
    vec![("z", "unique", false), ("g", "+2 keybinds", true)]
);
prepare_summary_case!(
    prepare_shorter_chord_sorts_first,
    vec![binding("z a", "longer"), binding("ctrl-shift-t", "shorter")],
    vec![("ctrl-shift-t", "shorter", false), ("z a", "longer", false)]
);
prepare_summary_case!(
    prepare_same_length_chords_keep_alphabetical_order,
    vec![binding("b", "second"), binding("a", "first")],
    vec![("a", "first", false), ("b", "second", false)]
);
prepare_summary_case!(
    prepare_sorts_language_before_encoding_after_cmd_k,
    vec![
        binding("n", "encoding selector: toggle"),
        binding("m", "language selector: toggle")
    ],
    vec![
        ("m", "language selector: toggle", false),
        ("n", "encoding selector: toggle", false)
    ]
);
prepare_summary_case!(
    prepare_sorts_by_formatted_label_length,
    vec![
        binding("ctrl-left", "long label"),
        binding("z", "short label")
    ],
    vec![
        ("z", "short label", false),
        ("ctrl-left", "long label", false)
    ]
);
prepare_summary_case!(
    prepare_dedups_identical_rows,
    vec![binding("h", "same"), binding("h", "same")],
    vec![("h", "same", false)]
);
prepare_summary_case!(
    prepare_groups_three_chords_sharing_first_key,
    vec![
        binding("h", "first"),
        binding("h x", "middle"),
        binding("h y", "third")
    ],
    vec![("h", "+3 keybinds", true)]
);
prepare_summary_case!(
    prepare_groups_complete_chord_with_continuation,
    vec![
        binding("cmd-s", "save"),
        binding("cmd-s cmd-,", "save settings"),
        binding("cmd-t", "theme selector: toggle")
    ],
    vec![
        ("cmd-t", "theme selector: toggle", false),
        ("cmd-s", "+2 keybinds", true)
    ]
);

#[gpui::test]
fn prepare_grouped_rows_sorted_by_keystroke_text_after_individual(cx: &mut App) {
    let rows = prepare_pending_bindings(
        vec![
            binding("z b", "z action"),
            binding("m", "m action"),
            binding("g h", "group one"),
            binding("g l", "group two"),
        ],
        cx,
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].action_name.as_ref(), "m action");
    assert!(!rows[0].is_group);
    assert!(!rows[1].is_group);
    assert_eq!(row_key(&rows[1]), "z b");
    assert!(rows[2].is_group);
    assert_eq!(row_key(&rows[2]), "g");
    assert_eq!(rows[2].action_name.as_ref(), "+2 keybinds");
}

#[gpui::test]
fn prepare_dedupes_after_sorting_rows_with_same_key(cx: &mut App) {
    let rows = prepare_pending_bindings(
        vec![
            binding("a b", "same action"),
            binding("a c", "other action"),
            binding("a b", "same action"),
        ],
        cx,
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(row_key(&rows[0]), "a");
    assert!(rows[0].is_group);
    assert_eq!(rows[0].action_name.as_ref(), "+3 keybinds");
}

#[test]
fn filtered_keystrokes_all_parse() {
    for keystrokes in FILTERED_KEYSTROKES.iter() {
        assert!(!keystrokes.is_empty());
    }
}

#[test]
fn filtered_keystrokes_contains_gj() {
    let target = parse_keystrokes("g j");
    assert!(FILTERED_KEYSTROKES.iter().any(|entry| {
        entry.iter().map(|k| k.unparse()).collect::<Vec<_>>()
            == target
                .iter()
                .map(|k| k.inner().unparse())
                .collect::<Vec<_>>()
    }));
}

#[test]
fn filtered_keystrokes_contains_gk() {
    assert!(FILTERED_KEYSTROKES.iter().any(|entry| {
        let mut expected = "g k"
            .split_whitespace()
            .map(|s| Keystroke::parse(s).unwrap());
        entry.len() == 2
            && entry
                .iter()
                .all(|k| k.unparse() == expected.next().unwrap().unparse())
    }));
}

#[test]
fn filtered_keystrokes_does_not_contain_plain_ctrl_w_a() {
    assert!(!FILTERED_KEYSTROKES.iter().any(|entry| entry.len() == 2
        && entry[0].unparse() == "ctrl-w"
        && entry[1].unparse() == "a"));
}

#[test]
fn filtered_keystrokes_contains_ctrl_w_ctrl_a() {
    assert!(FILTERED_KEYSTROKES.iter().any(|entry| entry.len() == 2
        && entry[0].unparse() == "ctrl-w"
        && entry[1].unparse() == "ctrl-a"));
}

#[test]
fn filtered_keystrokes_contains_ctrl_g_t() {
    assert!(FILTERED_KEYSTROKES.iter().any(|entry| entry.len() == 3
        && entry[0].unparse() == "ctrl-w"
        && entry[1].unparse() == "ctrl-g"
        && entry[2].unparse() == "t"));
}

#[test]
fn filtered_keystrokes_widths_are_two_or_three() {
    assert!(
        FILTERED_KEYSTROKES
            .iter()
            .all(|entry| entry.len() == 2 || entry.len() == 3)
    );
}

#[test]
fn map_pending_keystrokes_empty_is_empty() {
    let mapped = map_pending_keystrokes(&[], &DummyKeyboardMapper);
    assert!(mapped.is_empty());
}

macro_rules! map_keystroke_case {
    ($name:ident, $source:expr) => {
        #[test]
        fn $name() {
            let keystroke = Keystroke::parse($source).expect("valid keystroke");
            let mapped =
                map_pending_keystrokes(std::slice::from_ref(&keystroke), &DummyKeyboardMapper);
            assert_eq!(mapped.len(), 1);
            assert_eq!(mapped[0].inner(), &keystroke);
        }
    };
}

map_keystroke_case!(map_pending_single_letter, "a");
map_keystroke_case!(map_pending_ctrl_letter, "ctrl-a");
map_keystroke_case!(map_pending_alt_letter, "alt-x");
map_keystroke_case!(map_pending_shift_key, "shift-f1");
map_keystroke_case!(map_pending_cmd_key, "cmd-s");
map_keystroke_case!(map_pending_fn_key, "fn-left");
map_keystroke_case!(map_pending_combo_modifiers, "ctrl-alt-shift-k");
map_keystroke_case!(map_pending_punctuation_key, "ctrl-]");
map_keystroke_case!(map_pending_function_key, "f12");

#[test]
fn map_pending_keystrokes_preserves_order_and_length() {
    let sources = ["ctrl-k", "ctrl-s", "g", "h"];
    let keystrokes: Vec<_> = sources
        .iter()
        .map(|source| Keystroke::parse(source).expect("valid keystroke"))
        .collect();
    let mapped = map_pending_keystrokes(&keystrokes, &DummyKeyboardMapper);
    assert_eq!(mapped.len(), sources.len());
    for (mapped_keystroke, source) in mapped.iter().zip(keystrokes.iter()) {
        assert_eq!(mapped_keystroke.inner(), source);
    }
}

struct CountingMapper {
    calls: Cell<usize>,
}

impl PlatformKeyboardMapper for CountingMapper {
    fn map_key_equivalent(
        &self,
        keystroke: Keystroke,
        use_key_equivalents: bool,
    ) -> KeybindingKeystroke {
        assert!(!use_key_equivalents);
        self.calls.set(self.calls.get() + 1);
        KeybindingKeystroke::from_keystroke(keystroke)
    }

    fn get_key_equivalents(&self) -> Option<&HashMap<char, char>> {
        None
    }
}

#[test]
fn map_pending_keystrokes_uses_mapper_for_every_keystroke() {
    let mapper = CountingMapper {
        calls: Cell::new(0),
    };
    let keystrokes = vec![
        Keystroke::parse("a").unwrap(),
        Keystroke::parse("b").unwrap(),
        Keystroke::parse("c").unwrap(),
    ];
    let mapped = map_pending_keystrokes(&keystrokes, &mapper);
    assert_eq!(mapper.calls.get(), 3);
    assert_eq!(mapped.len(), 3);
}

#[test]
fn pending_binding_row_equality_checks_all_fields() {
    let row_a = PendingBindingRow {
        keystrokes: parse_keystrokes("g h").into(),
        action_name: "go".into(),
        is_group: false,
    };
    let row_b = PendingBindingRow {
        keystrokes: parse_keystrokes("g h").into(),
        action_name: "go".into(),
        is_group: false,
    };
    let row_c = PendingBindingRow {
        keystrokes: parse_keystrokes("g h").into(),
        action_name: "go".into(),
        is_group: true,
    };
    assert_eq!(row_a, row_b);
    assert_ne!(row_a, row_c);
}
