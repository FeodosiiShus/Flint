use super::DispatchTree;
use crate::{Action, KeyBinding, KeyContext, Keymap};

impl DispatchTree {
    pub(super) fn shown_bindings<'a>(
        keymap: &'a Keymap,
        action: &dyn Action,
        context_stack: &[KeyContext],
        highest_only: bool,
    ) -> Vec<&'a KeyBinding> {
        let mut shown = Vec::new();
        for index in keymap.binding_indices_for_action(action).iter().rev() {
            let Some(binding) = keymap.bindings().nth(*index) else {
                continue;
            };
            if !binding.action().partial_eq(action) {
                continue;
            }
            if keymap.binding_is_disabled_by_later_binding(*index, binding) {
                continue;
            }
            if keymap.binding_is_reachable(*index, binding, context_stack) {
                if highest_only {
                    return vec![binding];
                }
                shown.push(binding);
            }
        }
        shown.reverse();
        shown
    }
}
