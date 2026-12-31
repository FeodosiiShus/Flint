//! A provider saying a model is not part of what was sold, as OpenCode Go
//! does for a model its subscription does not include. omp lists such models
//! all the same, so the turn is the first to know.

use gpui::Context;

use super::{AgentThread, OptionCategory};

/// The rejected model in `error`, as the provider names it before saying it
/// isn't included: the bare id, such as `deepseek-v4-flash`.
pub(crate) fn rejected_model(error: &str) -> Option<String> {
    let marker = "Model ";
    let start = error.find(marker)? + marker.len();
    let rest = error.get(start..)?;
    let end = rest
        .char_indices()
        .find(|(_, character)| character.is_whitespace())?
        .0;
    let model = rest.get(..end)?;
    let after = rest.get(end + 1..end + 1 + "isn't included".len())?;
    (!model.is_empty() && after == "isn't included").then(|| model.to_string())
}

/// Drops `rejected` from the choices of every model option, moving `current`
/// to a remaining choice when it was one of them.
pub(crate) fn drop_rejected(options: &mut [super::ThreadOption], rejected: &[gpui::SharedString]) {
    for option in options.iter_mut() {
        if option.category != OptionCategory::Model {
            continue;
        }
        option
            .choices
            .retain(|choice| !rejected.contains(&choice.value));
        if rejected.contains(&option.current)
            && let Some(choice) = option.choices.first()
        {
            option.current = choice.value.clone();
        }
    }
}

impl AgentThread {
    /// Drops the model `error` says the provider does not include from this
    /// session's list and tells the user to choose another. The session goes
    /// on with the model it reports, which the next turn will test again.
    pub(crate) fn forget_rejected_model(&mut self, error: &str, cx: &mut Context<Self>) {
        let Some(rejected) = rejected_model(error) else {
            return;
        };
        let Some(index) = self
            .options
            .iter()
            .position(|option| option.category == OptionCategory::Model)
        else {
            return;
        };
        let option = self.options.get_mut(index);
        let Some(option) = option else {
            return;
        };
        let removed = option
            .choices
            .iter()
            .position(|choice| {
                choice.value.as_ref() == rejected
                    || choice
                        .value
                        .rsplit_once('/')
                        .map(|(_, id)| id == rejected)
                        .unwrap_or(false)
            })
            .map(|position| option.choices.remove(position));
        let Some(removed) = removed else {
            return;
        };
        if option.current == removed.value
            && let Some(choice) = option.choices.first()
        {
            option.current = choice.value.clone();
        }
        if self.startup_model.as_ref() == Some(&removed.value) {
            self.startup_model = Some(option.current.clone());
        }
        if self.picked_model.as_ref() == Some(&removed.value) {
            self.picked_model = Some(option.current.clone());
        }
        if !self.rejected_models.contains(&removed.value) {
            self.rejected_models.push(removed.value.clone());
        }
        self.options_have_changed = true;
        self.push_notice(
            format!(
                "{} isn't included in its provider's plan, so it was taken out of the list. \
                 Choose another model.",
                removed.name
            ),
            false,
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
