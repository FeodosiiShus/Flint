use gpui::{
    Action as _, KeyBinding, KeyBindingContextPredicate, KeybindingKeystroke, Keystroke, Modifiers,
    SharedString, Unbind,
};

use crate::{
    binding_is_unbound_by_unbind, disabled_binding_matches_context, keystroke_matches_partially,
    keystrokes_match_exactly, normalized_ctx_eq, row_group_id,
};

gpui::actions!(keymap_editor_extra_tests, [FirstAction, SecondAction]);

fn parse_keystroke(source: &str) -> KeybindingKeystroke {
    KeybindingKeystroke::from_keystroke(Keystroke::parse(source).expect("valid keystroke"))
}

fn parse_sequence(source: &str) -> Vec<KeybindingKeystroke> {
    source.split_whitespace().map(parse_keystroke).collect()
}

fn raw_keystroke(modifiers: Modifiers, key: &str, key_char: Option<&str>) -> KeybindingKeystroke {
    KeybindingKeystroke::from_keystroke(Keystroke {
        modifiers,
        key: key.to_string(),
        key_char: key_char.map(ToString::to_string),
    })
}

macro_rules! exact_case {
    ($name:ident, $left:expr, $right:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let left = parse_sequence($left);
            let right = parse_sequence($right);
            assert_eq!(keystrokes_match_exactly(&left, &right), $expected);
        }
    };
}

exact_case!(exact_single_key_same, "a", "a", true);
exact_case!(exact_single_key_different, "a", "b", false);
exact_case!(exact_modifier_same, "ctrl-a", "ctrl-a", true);
exact_case!(exact_modifier_different, "ctrl-a", "alt-a", false);
exact_case!(exact_extra_modifier_left, "ctrl-a", "ctrl-shift-a", false);
exact_case!(exact_extra_modifier_right, "ctrl-shift-a", "ctrl-a", false);
exact_case!(exact_chord_same, "cmd-k cmd-s", "cmd-k cmd-s", true);
exact_case!(exact_chord_swapped, "cmd-k cmd-s", "cmd-s cmd-k", false);
exact_case!(exact_chord_prefix_only, "cmd-k", "cmd-k cmd-s", false);
exact_case!(exact_chord_shorter_left, "cmd-k cmd-s", "cmd-k", false);
exact_case!(exact_empty_same, "", "", true);
exact_case!(exact_empty_vs_nonempty, "", "a", false);
exact_case!(exact_function_key_same, "f12", "f12", true);
exact_case!(exact_function_key_different, "f12", "f11", false);
exact_case!(
    exact_shifted_symbol_same,
    "ctrl-shift-4",
    "ctrl-shift-4",
    true
);
exact_case!(
    exact_shifted_symbol_vs_dollar,
    "ctrl-shift-4",
    "ctrl-$",
    false
);

#[test]
fn exact_keystrokes_ignores_key_char() {
    let left = raw_keystroke(Modifiers::none(), "a", Some("a"));
    let right = raw_keystroke(Modifiers::none(), "a", Some("b"));
    assert!(keystrokes_match_exactly(
        std::slice::from_ref(&left),
        std::slice::from_ref(&right)
    ));
}

macro_rules! partial_case {
    ($name:ident, $query:expr, $candidate:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let query = parse_keystroke($query);
            let candidate = parse_keystroke($candidate);
            assert_eq!(
                keystroke_matches_partially(&query, &candidate),
                $expected,
                "query {:?}, candidate {:?}",
                query,
                candidate
            );
        }
    };
}

partial_case!(partial_identical_letter, "a", "a", true);
partial_case!(partial_different_letter, "a", "b", false);
partial_case!(
    partial_ctrl_subset_of_ctrl_shift,
    "ctrl-a",
    "ctrl-shift-a",
    true
);
partial_case!(
    partial_ctrl_shift_not_subset_of_ctrl,
    "ctrl-shift-a",
    "ctrl-a",
    false
);
partial_case!(partial_alt_matches_alt_combo, "alt-a", "alt-shift-a", true);
partial_case!(partial_alt_does_not_match_ctrl, "alt-a", "ctrl-a", false);
partial_case!(partial_cmd_subset, "cmd-a", "cmd-alt-a", true);
partial_case!(partial_fn_subset, "fn-a", "fn-shift-a", true);
partial_case!(partial_function_key_matches_exact, "f5", "f5", true);
partial_case!(partial_function_key_mismatch, "f5", "f6", false);
partial_case!(
    partial_chord_not_supported_in_single,
    "ctrl-k",
    "ctrl-k",
    true
);
partial_case!(
    partial_released_control_matches_control_modifier,
    "control",
    "ctrl-a",
    true
);
partial_case!(
    partial_released_alt_matches_alt_modifier,
    "alt",
    "alt-a",
    true
);
partial_case!(
    partial_released_shift_matches_shift_modifier,
    "shift",
    "shift-tab",
    true
);
partial_case!(
    partial_released_platform_matches_platform_modifier,
    "platform",
    "cmd-a",
    true
);
partial_case!(
    partial_released_function_matches_function_modifier,
    "function",
    "fn-a",
    true
);
partial_case!(
    partial_released_control_misses_plain_key,
    "control",
    "a",
    false
);
partial_case!(
    partial_released_shift_misses_ctrl_key,
    "shift",
    "ctrl-a",
    false
);
partial_case!(partial_punctuation_exact, "ctrl-]", "ctrl-]", true);
partial_case!(partial_punctuation_mismatch, "ctrl-]", "ctrl-[", false);
partial_case!(partial_digit_matches_with_modifier, "4", "ctrl-4", true);
partial_case!(partial_digit_mismatch, "4", "ctrl-5", false);

#[test]
fn partial_held_modifier_without_key_matches_any_key_with_modifier() {
    let query = raw_keystroke(Modifiers::control(), "", None);
    let candidate = parse_keystroke("ctrl-b");
    assert!(keystroke_matches_partially(&query, &candidate));
}

#[test]
fn partial_held_modifier_without_key_rejects_other_modifier() {
    let query = raw_keystroke(Modifiers::control(), "", None);
    let candidate = parse_keystroke("alt-b");
    assert!(!keystroke_matches_partially(&query, &candidate));
}

#[test]
fn partial_held_combined_modifiers_require_subset() {
    let query = raw_keystroke(Modifiers::control_shift(), "", None);
    assert!(keystroke_matches_partially(
        &query,
        &parse_keystroke("ctrl-shift-k")
    ));
    assert!(!keystroke_matches_partially(
        &query,
        &parse_keystroke("ctrl-k")
    ));
}

#[test]
fn partial_key_char_matching_character() {
    let query = raw_keystroke(Modifiers::none(), "a", Some("a"));
    let candidate = parse_keystroke("ctrl-a");
    assert!(keystroke_matches_partially(&query, &candidate));
}

#[test]
fn partial_key_char_mismatch_character() {
    let query = raw_keystroke(Modifiers::none(), "a", Some("å"));
    let candidate = parse_keystroke("ctrl-a");
    assert!(!keystroke_matches_partially(&query, &candidate));
}

#[test]
fn partial_key_char_with_empty_key_matches_candidate_key() {
    let query = raw_keystroke(Modifiers::control(), "", Some("x"));
    assert!(keystroke_matches_partially(
        &query,
        &parse_keystroke("ctrl-x")
    ));
    assert!(!keystroke_matches_partially(
        &query,
        &parse_keystroke("ctrl-y")
    ));
}

fn ctx(source: &str) -> KeyBindingContextPredicate {
    KeyBindingContextPredicate::parse(source).expect("valid context")
}

macro_rules! ctx_case {
    ($name:ident, $left:expr, $right:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(
                normalized_ctx_eq(&ctx($left), &ctx($right)),
                $expected,
                "{} vs {}",
                $left,
                $right
            );
        }
    };
}

ctx_case!(ctx_identical_identifier, "Editor", "Editor", true);
ctx_case!(ctx_different_identifier, "Editor", "Workspace", false);
ctx_case!(
    ctx_and_commutative,
    "Editor && file_extension == rs",
    "file_extension == rs && Editor",
    true
);
ctx_case!(
    ctx_or_commutative,
    "Editor || Workspace",
    "Workspace || Editor",
    true
);
ctx_case!(
    ctx_and_flattened_left,
    "(Editor && Workspace) && Pane",
    "Editor && Workspace && Pane",
    true
);
ctx_case!(
    ctx_and_flattened_right,
    "Editor && (Workspace && Pane)",
    "Pane && (Workspace && Editor)",
    true
);
ctx_case!(
    ctx_or_flattened,
    "(Editor || Workspace) || Pane",
    "Pane || Workspace || Editor",
    true
);
ctx_case!(
    ctx_nested_and_or_commuted,
    "(a && b) || (c && d)",
    "(d && c) || (b && a)",
    true
);
ctx_case!(
    ctx_nested_or_and_commuted,
    "(a || b) && (c || d)",
    "(d || c) && (b || a)",
    true
);
ctx_case!(
    ctx_deep_flatten_and,
    "a && b && c && d && e",
    "e && c && a && d && b",
    true
);
ctx_case!(
    ctx_deep_flatten_or,
    "a || b || c || d || e",
    "e || c || a || d || b",
    true
);
ctx_case!(ctx_and_different_lengths, "a && b && c", "a && b", false);
ctx_case!(
    ctx_or_different_lengths,
    "a || b || c || d",
    "a || b || c",
    false
);
ctx_case!(
    ctx_duplicate_operand_matches_multiset,
    "a && a && b",
    "b && a && a",
    true
);
ctx_case!(
    ctx_duplicate_operand_missing_match,
    "a && a",
    "a && b",
    false
);
ctx_case!(
    ctx_not_equal_commutative,
    "language != rust",
    "rust != language",
    true
);
ctx_case!(ctx_equal_commutative_values, "a == b", "b == a", true);
ctx_case!(ctx_equal_vs_identifier, "a == b", "a", false);
ctx_case!(ctx_equal_vs_not_equal, "a == b", "a != b", false);
ctx_case!(ctx_double_negation_identifier, "!(!a)", "a", true);
ctx_case!(ctx_triple_negation_identifier, "!(!(!a))", "!a", true);
ctx_case!(ctx_double_negation_and, "!(!(a && b))", "b && a", true);
ctx_case!(ctx_double_negation_or, "!(!(a || b))", "b || a", true);
ctx_case!(ctx_double_negation_descendant, "!(!(a > b))", "a > b", true);
ctx_case!(ctx_descendant_direction_matters, "a > b", "b > a", false);
ctx_case!(ctx_descendant_nested, "a > (b && c)", "a > (c && b)", true);
ctx_case!(
    ctx_descendant_not_commuted_with_and,
    "a > b && c",
    "(a > b) && c",
    false
);
ctx_case!(
    ctx_negation_does_not_distribute_and,
    "!(a && b)",
    "!a || !b",
    false
);
ctx_case!(ctx_negation_wrapped_double, "!(!(a) && b)", "a && b", false);
ctx_case!(ctx_different_and_operands, "a && b", "a && c", false);
ctx_case!(ctx_different_or_operands, "a || b", "a || c", false);
ctx_case!(
    ctx_mixed_operator_nesting,
    "(a && b) || c",
    "a && (b || c)",
    false
);
ctx_case!(
    ctx_identifier_whitespace_insensitive,
    "Editor",
    "  Editor  ",
    true
);
ctx_case!(ctx_and_vs_or, "a && b", "a || b", false);
ctx_case!(ctx_and_vs_descendant, "a > b", "a && b", false);
ctx_case!(ctx_negated_identifier_mismatch, "!a", "!b", false);
ctx_case!(ctx_double_not_parentheses, "!(!(a))", "a", true);
ctx_case!(
    ctx_double_not_complex_left,
    "!(!(a || b)) && c",
    "c && (b || a)",
    true
);
ctx_case!(
    ctx_double_not_complex_right,
    "c && !(!(a || b))",
    "(b || a) && c",
    true
);
ctx_case!(
    ctx_commuted_equal_with_identifier_operands,
    "file_extension == rust",
    "rust == file_extension",
    true
);

#[test]
fn disabled_context_none_matches_any_binding_context() {
    let disabled = KeyBinding::new("tab", FirstAction, None);
    let binding_with = KeyBinding::new("tab", SecondAction, Some("Editor"));
    let binding_without = KeyBinding::new("tab", SecondAction, None);
    assert!(disabled_binding_matches_context(&disabled, &binding_with));
    assert!(disabled_binding_matches_context(
        &disabled,
        &binding_without
    ));
}

#[test]
fn disabled_context_some_does_not_match_unscoped_binding() {
    let disabled = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let binding = KeyBinding::new("tab", SecondAction, None);
    assert!(!disabled_binding_matches_context(&disabled, &binding));
}

#[test]
fn disabled_context_identical_matches() {
    let disabled = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let binding = KeyBinding::new("tab", SecondAction, Some("Editor"));
    assert!(disabled_binding_matches_context(&disabled, &binding));
}

#[test]
fn disabled_context_or_is_superset_of_identifier() {
    let disabled = KeyBinding::new("tab", FirstAction, Some("Editor || Workspace"));
    let binding = KeyBinding::new("tab", SecondAction, Some("Editor"));
    assert!(disabled_binding_matches_context(&disabled, &binding));
}

#[test]
fn disabled_context_and_is_not_superset_of_identifier() {
    let disabled = KeyBinding::new("tab", FirstAction, Some("Editor && file_extension == rs"));
    let binding = KeyBinding::new("tab", SecondAction, Some("Editor"));
    assert!(!disabled_binding_matches_context(&disabled, &binding));
}

#[test]
fn disabled_context_superset_of_and_component() {
    let disabled = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let binding = KeyBinding::new("tab", SecondAction, Some("Editor && file_extension == rs"));
    assert!(disabled_binding_matches_context(&disabled, &binding));
}

#[test]
fn disabled_context_matches_descendant_child() {
    let disabled = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let binding = KeyBinding::new("tab", SecondAction, Some("Workspace > Editor"));
    assert!(disabled_binding_matches_context(&disabled, &binding));
}

fn unbind_binding(keystrokes: &str, action: &str, context: Option<&'static str>) -> KeyBinding {
    KeyBinding::new(keystrokes, Unbind(action.into()), context)
}

#[test]
fn unbind_after_binding_unbinds_matching_action() {
    let binding = KeyBinding::new("tab", FirstAction, None);
    let unbind = unbind_binding("tab", FirstAction.name(), None);
    let all = [&binding, &unbind];
    assert!(binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn unbind_before_binding_does_not_unbind() {
    let binding = KeyBinding::new("tab", FirstAction, None);
    let unbind = unbind_binding("tab", FirstAction.name(), None);
    let all = [&unbind, &binding];
    assert!(!binding_is_unbound_by_unbind(&binding, 1, &all));
}

#[test]
fn unbind_different_keystroke_does_not_unbind() {
    let binding = KeyBinding::new("tab", FirstAction, None);
    let unbind = unbind_binding("shift-tab", FirstAction.name(), None);
    let all = [&binding, &unbind];
    assert!(!binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn unbind_different_action_does_not_unbind() {
    let binding = KeyBinding::new("tab", FirstAction, None);
    let unbind = unbind_binding("tab", SecondAction.name(), None);
    let all = [&binding, &unbind];
    assert!(!binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn unbind_without_context_applies_to_scoped_binding() {
    let binding = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let unbind = unbind_binding("tab", FirstAction.name(), None);
    let all = [&binding, &unbind];
    assert!(binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn unbind_with_context_does_not_apply_to_unscoped_binding() {
    let binding = KeyBinding::new("tab", FirstAction, None);
    let unbind = unbind_binding("tab", FirstAction.name(), Some("Editor"));
    let all = [&binding, &unbind];
    assert!(!binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn unbind_with_matching_context_applies() {
    let binding = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let unbind = unbind_binding("tab", FirstAction.name(), Some("Editor"));
    let all = [&binding, &unbind];
    assert!(binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn unbind_with_or_context_applies_to_scoped_binding() {
    let binding = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let unbind = unbind_binding("tab", FirstAction.name(), Some("Editor || Workspace"));
    let all = [&binding, &unbind];
    assert!(binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn unbind_with_compound_context_does_not_apply_to_identifier_binding() {
    let binding = KeyBinding::new("tab", FirstAction, Some("Editor"));
    let unbind = unbind_binding(
        "tab",
        FirstAction.name(),
        Some("Editor && file_extension == rs"),
    );
    let all = [&binding, &unbind];
    assert!(!binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn later_matching_unbind_among_multiple_unbinds_applies() {
    let binding = KeyBinding::new("tab", FirstAction, None);
    let wrong_action = unbind_binding("tab", SecondAction.name(), None);
    let wrong_key = unbind_binding("enter", FirstAction.name(), None);
    let matching = unbind_binding("tab", FirstAction.name(), None);
    let all = [&binding, &wrong_action, &wrong_key, &matching];
    assert!(binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn trailing_binding_without_unbind_remains_bound() {
    let binding = KeyBinding::new("tab", FirstAction, None);
    let other = KeyBinding::new("tab", SecondAction, None);
    let all = [&binding, &other];
    assert!(!binding_is_unbound_by_unbind(&binding, 0, &all));
}

#[test]
fn row_group_id_formats_index() {
    assert_eq!(
        row_group_id(0),
        SharedString::new_static("keymap-table-row-0")
    );
}

#[test]
fn row_group_id_formats_large_index() {
    assert_eq!(
        row_group_id(42),
        SharedString::new_static("keymap-table-row-42")
    );
}

#[test]
fn row_group_id_differs_between_rows() {
    assert_ne!(row_group_id(1), row_group_id(2));
}
