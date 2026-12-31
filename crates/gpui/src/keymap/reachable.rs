use super::{KeyBinding, KeyContext, Keymap};

impl Keymap {
    /// Whether these keystrokes reach this binding when typed: the full input must resolve
    /// to it, and every proper prefix must either keep dispatch waiting for the next key
    /// or already resolve to the same action. A prefix that runs another action and does
    /// not wait ends the sequence, so the binding can never be reached and a shortcut
    /// shown for it would not work.
    pub(crate) fn binding_is_reachable(
        &self,
        binding_index: usize,
        binding: &KeyBinding,
        context_stack: &[KeyContext],
    ) -> bool {
        let mut prefix_len = binding.keystrokes.len();
        loop {
            if prefix_len == 0 {
                return false;
            }
            let Some(prefix) = binding.keystrokes.get(..prefix_len) else {
                return false;
            };
            let (bindings, pending) = self.resolve_bindings_for_input(
                prefix,
                context_stack,
                self.bindings().enumerate().rev(),
            );
            if prefix_len == binding.keystrokes.len() {
                if !bindings
                    .first()
                    .is_some_and(|(ix, _)| ix.0 == binding_index)
                {
                    return false;
                }
            } else if !pending
                && !bindings
                    .first()
                    .is_some_and(|(_, found)| found.action.partial_eq(binding.action.as_ref()))
            {
                return false;
            }
            if prefix_len == 1 {
                return true;
            }
            prefix_len -= 1;
        }
    }
}
