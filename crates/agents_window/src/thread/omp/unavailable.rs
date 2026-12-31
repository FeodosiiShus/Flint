//! Models the provider refused: omp offers them, but the provider does not
//! include them in the plan, so a turn on one fails before it starts. Flint
//! remembers such a model for as long as it runs, and the model picker shows
//! it as not available until the provider answers a turn on it.

use std::collections::HashMap;

use gpui::{App, Global, SharedString};

use crate::{
    thread::{OptionCategory, OptionChoice, ThreadOption},
    thread_view::model_picker::ModelEntry,
};

/// The models the provider refused, by their id, with what it said. In
/// memory only: forgetting everything is as simple as restarting Flint.
#[derive(Clone, Default)]
pub(crate) struct RejectedModels {
    rejected: HashMap<SharedString, SharedString>,
}

impl Global for RejectedModels {}

impl RejectedModels {
    /// Whether the provider refused `model`.
    pub(crate) fn is_rejected(&self, model: &str) -> bool {
        self.rejected.contains_key(model)
    }

    /// What the provider said about `model`.
    pub(crate) fn reason(&self, model: &str) -> Option<SharedString> {
        self.rejected.get(model).cloned()
    }

    /// Whether `model` is refused and is not the session's own model: such a
    /// row stays visible with its reason, but cannot be chosen. The model's
    /// own session keeps it, check mark and all.
    pub(crate) fn blocks_choice(&self, model: &str, current: &str) -> bool {
        model != current && self.is_rejected(model)
    }

    /// What a refused model's row shows: the provider's reason, cut at the
    /// em dash its transports add after it.
    pub(crate) fn refusal_detail(&self, model: &str) -> Option<SharedString> {
        self.reason(model).map(|reason| {
            let head = reason.split('—').next().unwrap_or(reason.as_ref());
            SharedString::from(format!("· not available — {head}"))
        })
    }
}

/// Whether `text`, a turn's error, is the provider saying that the model
/// isn't included in the plan. Other errors — a network failure, a limit, a
/// missing sign-in — say something else and mark nothing.
pub(crate) fn provider_says_model_is_not_included(text: &str) -> bool {
    text.contains("isn't included in")
}

/// Remembers `model` as refused by the provider, with what it said.
pub(crate) fn mark_rejected(cx: &mut App, model: SharedString, reason: SharedString) {
    cx.default_global::<RejectedModels>()
        .rejected
        .insert(model, reason);
}

/// Forgets that the provider refused `model`: the provider answered a turn
/// on it, so it includes the model in the plan again.
pub(crate) fn clear_accepted(cx: &mut App, model: &str) {
    cx.default_global::<RejectedModels>().rejected.remove(model);
}

/// The refused models of `choices` sorted after the ones that work, each
/// group keeping omp's order, and `current` — the session's own model —
/// staying where omp put it even when the provider refused it.
pub(crate) fn ordered_choices(
    choices: &[OptionChoice],
    rejected: &RejectedModels,
    current: &str,
) -> Vec<OptionChoice> {
    let (working, refused): (Vec<_>, Vec<_>) = choices
        .iter()
        .cloned()
        .partition(|choice| !rejected.blocks_choice(&choice.value, current));
    // The session's own model leads the refused ones, with its group, so the
    // picker still shows it in place.
    let mut ordered = working;
    ordered.extend(refused);
    ordered
}

/// The rows of `entries` with the refused models behind the ones that work,
/// each group keeping its order: a search ranks by fit, but a refused model
/// still stands last, for a picker whose own model is `current`.
pub(crate) fn refused_last(
    entries: Vec<ModelEntry>,
    choices: &[OptionChoice],
    rejected: &RejectedModels,
    current: &str,
) -> Vec<ModelEntry> {
    let (working, refused): (Vec<_>, Vec<_>) = entries.into_iter().partition(|entry| match entry {
        ModelEntry::Choice { index, .. } => choices
            .get(*index)
            .is_some_and(|choice| !rejected.blocks_choice(&choice.value, current)),
        ModelEntry::Header(_) => true,
    });
    let mut ordered = working;
    ordered.extend(refused);
    ordered
}

/// The first row of `entries` that can be chosen: a model the provider did
/// not refuse (or this picker's own `current`), never a header.
pub(crate) fn first_selectable_row(
    entries: &[ModelEntry],
    choices: &[OptionChoice],
    rejected: &RejectedModels,
    current: &str,
) -> Option<usize> {
    entries.iter().position(|entry| match entry {
        ModelEntry::Choice { index, .. } => choices
            .get(*index)
            .is_some_and(|choice| !rejected.blocks_choice(&choice.value, current)),
        ModelEntry::Header(_) => false,
    })
}

/// The row of `current` among `entries`, else the first row that can be
/// chosen.
pub(crate) fn selected_row(
    entries: &[ModelEntry],
    choices: &[OptionChoice],
    current: &str,
    rejected: &RejectedModels,
) -> usize {
    entries
        .iter()
        .position(|entry| {
            matches!(entry, ModelEntry::Choice { index, .. }
                if choices.get(*index).is_some_and(|choice| choice.value.as_ref() == current))
        })
        .or_else(|| first_selectable_row(entries, choices, rejected, current))
        .unwrap_or(0)
}

/// Whether choosing `value` in a picker whose own model is `current` is
/// refused: the one decision every omp model picker shares.
pub(crate) fn blocks_choice_in(cx: &App, value: &str, current: &str) -> bool {
    cx.try_global::<RejectedModels>()
        .is_some_and(|rejected| rejected.blocks_choice(value, current))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejections(models: &[(&str, &str)]) -> RejectedModels {
        let mut rejected = RejectedModels::default();
        for (model, reason) in models {
            rejected.rejected.insert((*model).into(), (*reason).into());
        }
        rejected
    }

    fn choice(value: &str) -> OptionChoice {
        OptionChoice {
            value: value.into(),
            name: value.into(),
            description: None,
            group: None,
        }
    }

    fn values(choices: &[OptionChoice]) -> Vec<String> {
        choices
            .iter()
            .map(|choice| choice.value.to_string())
            .collect()
    }

    #[test]
    fn only_a_provider_refusal_marks_a_model() {
        let cases: &[(&str, bool)] = &[
            (
                "HTTP 400: Model deepseek-v4-flash isn't included in OpenCode Go",
                true,
            ),
            (
                "HTTP 400: Model beam-free isn't included in OpenCode Go",
                true,
            ),
            ("HTTP 429: rate limit exceeded, retry after 30s", false),
            (
                "HTTP 402: Insufficient credits. Please top up your account.",
                false,
            ),
            (
                "stream error: connection reset by peer while reading response",
                false,
            ),
            ("Not logged in · Please run /login", false),
            ("Опус 🚀: Model x isn't included in OpenCode Go", true),
            ("Модель недоступна 🚀", false),
            ("", false),
        ];
        for (text, expected) in cases {
            assert_eq!(
                provider_says_model_is_not_included(text),
                *expected,
                "{text:?}"
            );
        }
    }

    #[test]
    fn refused_models_sort_last_and_the_sessions_own_model_stays() {
        let rejected = rejections(&[("b/2", "not included"), ("a/1", "not included")]);
        let choices = vec![choice("a/1"), choice("x/9"), choice("b/2"), choice("y/8")];
        assert_eq!(
            values(&ordered_choices(&choices, &rejected, "x/9")),
            ["x/9", "y/8", "a/1", "b/2"],
            "the refused ones go last, in omp's order"
        );
        assert_eq!(
            values(&ordered_choices(&choices, &rejected, "b/2")),
            ["x/9", "b/2", "y/8", "a/1"],
            "the session's own model keeps its place among the working ones"
        );
        assert_eq!(
            values(&ordered_choices(
                &choices,
                &RejectedModels::default(),
                "a/1"
            )),
            ["a/1", "x/9", "b/2", "y/8"],
            "nothing refused keeps omp's order"
        );
        assert!(ordered_choices(&[], &rejected, "x/9").is_empty());
    }

    #[test]
    fn a_refused_model_only_blocks_choice_when_it_is_not_the_sessions_own() {
        let rejected = rejections(&[("opencode-go/fake-small", "not included")]);
        assert!(rejected.blocks_choice("opencode-go/fake-small", "opencode-go/fake-large"));
        assert!(!rejected.blocks_choice("opencode-go/fake-small", "opencode-go/fake-small"));
        assert!(!rejected.blocks_choice("opencode-go/fake-large", "opencode-go/fake-large"));
        assert!(!rejected.blocks_choice("opencode-go/fake-large", "opencode-go/fake-small"));
        assert!(rejected.is_rejected("opencode-go/fake-small"));
        assert_eq!(
            rejected.reason("opencode-go/fake-small"),
            Some("not included".into())
        );
        assert_eq!(rejected.reason("opencode-go/fake-large"), None);
    }
}

pub fn decorate_options(options: &mut [ThreadOption]) {
    for option in options {
        if option.category == OptionCategory::Model {
            option
                .choices
                .retain(|choice| is_offered_model(&choice.value));
            for choice in &mut option.choices {
                if let Some(provider) = offered_provider(&choice.value) {
                    choice.group = Some(provider.into());
                }
            }
        }
        if option.id == "mode" || option.category == OptionCategory::Mode {
            super::super::offer_yolo(
                option,
                "default",
                "Ask before commands",
                "Read and edit files, ask before running commands",
            );
        }
    }
}

/// The providers whose models Flint offers, by omp's ids for them (`@oh-my-pi/pi-catalog`), and
/// what the lists call them. `openai-codex` is OpenAI too, signed in with a ChatGPT subscription.
const OFFERED_PROVIDERS: [(&str, &str); 4] = [
    ("anthropic", "Anthropic"),
    ("openai", "OpenAI"),
    ("openai-codex", "OpenAI (ChatGPT)"),
    ("opencode-go", "OpenCode Go"),
];

pub(crate) fn offered_provider(model: &str) -> Option<&'static str> {
    let (provider, _) = model.split_once('/')?;
    OFFERED_PROVIDERS
        .iter()
        .find(|(id, _)| *id == provider)
        .map(|(_, name)| *name)
}

/// Whether `model`, a `provider/id`, is offered. A session that runs another one goes on with it.
pub(crate) fn is_offered_model(model: &str) -> bool {
    !model.contains('/') || offered_provider(model).is_some()
}

pub(crate) fn offered_provider_names() -> impl Iterator<Item = &'static str> {
    OFFERED_PROVIDERS.iter().map(|(_, name)| *name)
}
