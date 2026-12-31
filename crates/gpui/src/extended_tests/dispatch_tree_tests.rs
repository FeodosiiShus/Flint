use crate::{ActionRegistry, DispatchTree, KeyBinding, KeyContext, Keymap};
use std::{cell::RefCell, rc::Rc};

crate::actions!(
    dispatch_tree_tests,
    [ShownBindingAction, ShownBindingOtherAction]
);

fn shown_tree(bindings: Vec<KeyBinding>) -> DispatchTree {
    DispatchTree::new(
        Rc::new(RefCell::new(Keymap::new(bindings))),
        Rc::new(ActionRegistry::default()),
    )
}

#[test]
fn test_bindings_for_action_hides_chord_whose_first_key_runs_another_action() {
    // The chord is added first (the default keymap) and the single key
    // later (the JetBrains keymap's `cmd-k` for the commit window), so the
    // single key runs at once and the chord can never be reached.
    let contexts = vec![
        KeyContext::parse("Workspace").unwrap(),
        KeyContext::parse("Editor").unwrap(),
    ];

    let tree = shown_tree(vec![
        KeyBinding::new("ctrl-k ctrl-j", ShownBindingAction, Some("Editor")),
        KeyBinding::new("ctrl-k", ShownBindingOtherAction, Some("Workspace")),
    ]);
    assert!(
        tree.bindings_for_action(&ShownBindingAction, &contexts)
            .is_empty()
    );
    assert!(
        tree.highest_precedence_binding_for_action(&ShownBindingAction, &contexts)
            .is_none()
    );

    // The action still shows another binding that works.
    let tree = shown_tree(vec![
        KeyBinding::new("ctrl-k ctrl-j", ShownBindingAction, Some("Editor")),
        KeyBinding::new("ctrl-k", ShownBindingOtherAction, Some("Workspace")),
        KeyBinding::new("ctrl-shift-j", ShownBindingAction, Some("Editor")),
    ]);
    let bindings = tree.bindings_for_action(&ShownBindingAction, &contexts);
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].keystrokes()[0].unparse(), "ctrl-shift-j");
    let highest = tree.highest_precedence_binding_for_action(&ShownBindingAction, &contexts);
    assert!(highest.is_some_and(|binding| {
        binding
            .keystrokes()
            .first()
            .is_some_and(|keystroke| keystroke.unparse() == "ctrl-shift-j")
    }));

    // When the chord is added after the single key, the first key stays
    // pending, the chord is reachable, and it is shown.
    let tree = shown_tree(vec![
        KeyBinding::new("ctrl-k", ShownBindingOtherAction, Some("Workspace")),
        KeyBinding::new("ctrl-k ctrl-j", ShownBindingAction, Some("Editor")),
    ]);
    let bindings = tree.bindings_for_action(&ShownBindingAction, &contexts);
    assert_eq!(bindings.len(), 1);
    assert_eq!(
        bindings[0]
            .keystrokes()
            .iter()
            .map(|keystroke| keystroke.unparse())
            .collect::<Vec<_>>()
            .join(" "),
        "ctrl-k ctrl-j"
    );

    // The chord alone is shown as well.
    let tree = shown_tree(vec![KeyBinding::new(
        "ctrl-k ctrl-j",
        ShownBindingAction,
        Some("Editor"),
    )]);
    assert_eq!(
        tree.bindings_for_action(&ShownBindingAction, &contexts)
            .len(),
        1
    );
}
