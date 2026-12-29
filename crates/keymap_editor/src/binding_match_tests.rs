use gpui::{
    Action as _, KeyBinding, KeyBindingContextPredicate, KeybindingKeystroke, Keystroke, Unbind,
};

use crate::{binding_is_unbound_by_unbind, keystrokes_match_exactly, normalized_ctx_eq};

gpui::actions!(binding_match_tests, [FirstAction, SecondAction]);

#[test]
fn a_chord_is_only_equal_to_the_same_chord() {
    let chord = |source: &str| {
        source
            .split_whitespace()
            .map(|keystroke| {
                KeybindingKeystroke::from_keystroke(
                    Keystroke::parse(keystroke).expect("valid keystroke"),
                )
            })
            .collect::<Vec<_>>()
    };
    let cases = [
        ("cmd-k cmd-s", "cmd-k cmd-s", true),
        ("cmd-k cmd-s", "cmd-s cmd-k", false),
        ("cmd-k", "cmd-k cmd-s", false),
        ("cmd-k cmd-s", "cmd-k", false),
        ("ctrl-a", "ctrl-shift-a", false),
        ("ctrl-shift-4", "ctrl-$", false),
        // The typed character does not tell bindings apart.
        ("a->a", "a->b", true),
    ];
    for (left, right, equal) in cases {
        assert_eq!(
            keystrokes_match_exactly(&chord(left), &chord(right)),
            equal,
            "{left} and {right}"
        );
    }
}

#[test]
fn contexts_with_different_operators_or_operands_are_not_equal() {
    let cases = [
        ("a && a && b", "b && a && a", true),
        ("a && a", "a && b", false),
        ("a && b", "a || b", false),
        ("a > b", "b > a", false),
        ("a > b", "a && b", false),
        ("a == b", "a != b", false),
        ("!(a && b)", "!a || !b", false),
    ];
    for (left, right, equal) in cases {
        let parse = |source| KeyBindingContextPredicate::parse(source).expect("valid context");
        assert_eq!(
            normalized_ctx_eq(&parse(left), &parse(right)),
            equal,
            "{left} and {right}"
        );
    }
}

#[test]
fn an_unbind_removes_the_bindings_that_its_keys_action_and_context_cover() {
    let editor = Some("Editor");
    let narrow = Some("Editor && mode == full");
    // binding context, then the keys, action and context of the unbind
    let cases = [
        (editor, "tab", FirstAction.name(), None, true),
        (editor, "tab", FirstAction.name(), editor, true),
        (
            editor,
            "tab",
            FirstAction.name(),
            Some("Editor || Pane"),
            true,
        ),
        (narrow, "tab", FirstAction.name(), editor, true),
        (
            Some("Pane > Editor"),
            "tab",
            FirstAction.name(),
            editor,
            true,
        ),
        (None, "tab", FirstAction.name(), editor, false),
        (editor, "tab", FirstAction.name(), narrow, false),
        (editor, "enter", FirstAction.name(), None, false),
        (editor, "tab", SecondAction.name(), None, false),
    ];
    for (context, keys, action, unbind_context, unbound) in cases {
        let binding = KeyBinding::new("tab", FirstAction, context);
        let unbind = KeyBinding::new(keys, Unbind(action.into()), unbind_context);
        assert_eq!(
            binding_is_unbound_by_unbind(&binding, 0, &[&binding, &unbind]),
            unbound,
            "{context:?} unbound by {keys} {action} in {unbind_context:?}"
        );
    }
}
