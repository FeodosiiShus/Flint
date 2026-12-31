use super::{
    KeyBinding, Keymap, binding_is_unbound, disabled_binding_matches_context, is_no_action,
    is_unbind,
};

impl Keymap {
    /// Whether a later binding disables this one for every context it can appear in.
    pub(crate) fn binding_is_disabled_by_later_binding(
        &self,
        binding_index: usize,
        binding: &KeyBinding,
    ) -> bool {
        for disabled_ix in &self.disabled_binding_indices {
            if *disabled_ix <= binding_index {
                continue;
            }
            let Some(disabled_binding) = self.bindings.get(*disabled_ix) else {
                continue;
            };
            if disabled_binding.keystrokes != binding.keystrokes {
                continue;
            }
            if is_no_action(&*disabled_binding.action) {
                if disabled_binding_matches_context(disabled_binding, binding) {
                    return true;
                }
            } else if is_unbind(&*disabled_binding.action)
                && disabled_binding_matches_context(disabled_binding, binding)
                && binding_is_unbound(disabled_binding, binding)
            {
                return true;
            }
        }
        false
    }
}
