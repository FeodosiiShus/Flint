//! Models a provider refused in this run of Flint, so that every omp
//! session's picker can show them after the models that work instead of
//! offering them again. Nothing is written to disk.

use std::collections::HashMap;

use agent_client_protocol_schema::v1 as schema;
use gpui::{App, Context, Global, SharedString};

use super::super::{AgentThread, OptionCategory};
use super::providers::offered_provider;
use crate::harness::Harness;

/// What the provider said about a model this run: `Model X isn't included
/// in …`, kept with its full selector.
#[derive(Debug, Default)]
pub(crate) struct UnavailableModels {
    refused: HashMap<SharedString, SharedString>,
}

impl Global for UnavailableModels {}

/// The selector a refusal names: the provider in the message picks the
/// offered provider whose name or id it writes, and the model id after it.
/// Providers write their name (`OpenCode Go`), their id
/// (`opencode-go`) or a slug of the name (`opencode-go` for the pair above),
/// so all three are matched against the session's choices.
pub(crate) fn refused_selector<'a>(
    message: &str,
    selectors: impl Iterator<Item = &'a str>,
) -> Option<SharedString> {
    let start = message.rfind("Model ")?;
    let rest = message.get(start + "Model ".len()..)?;
    let (named, after) = rest.split_once(" isn't included in ")?;
    // The provider is what follows, up to the wrapper's trailing code or
    // punctuation. Providers write their name, id or a slug of the name;
    // comparing slugs covers all three without stripping words the name
    // itself needs ("OpenCode Go" has a space in it).
    let provider_text = after.trim();
    let provider_text = provider_text
        .split(['(', ':', '\n'])
        .next()
        .unwrap_or(provider_text)
        .trim()
        .trim_end_matches(['.', ',', ')', ' ']);
    let candidates: Vec<String> = selectors.map(ToOwned::to_owned).collect();
    for selector in &candidates {
        let Some((provider_id, id)) = selector.split_once('/') else {
            continue;
        };
        if id != named {
            continue;
        }
        let provider_name = offered_provider(selector).unwrap_or(provider_id);
        if provider_name == provider_text
            || provider_id == provider_text
            || slug(provider_name) == slug(provider_text)
            || slug(provider_id) == slug(provider_text)
        {
            return Some(selector.clone().into());
        }
    }
    // The provider Flint does not list, or a reworded message: fall back
    // to the id alone, among the providers Flint offers.
    candidates
        .iter()
        .find(|selector| {
            selector
                .split_once('/')
                .map_or(selector.as_str(), |(_, id)| id)
                == named
                && offered_provider(selector).is_some()
        })
        .map(|selector| SharedString::from(selector.clone()))
}

fn slug(text: &str) -> String {
    text.to_lowercase().replace(' ', "-")
}

/// Whether any model is refused, so a picker can skip the work when none is.
pub(crate) fn any_refused(cx: &App) -> bool {
    cx.try_global::<UnavailableModels>()
        .is_some_and(|models| !models.refused.is_empty())
}

/// The reason `selector` is not offered, if a provider refused it this run.
pub(crate) fn refused_reason(selector: &str, cx: &App) -> Option<SharedString> {
    cx.try_global::<UnavailableModels>()?
        .refused
        .get(selector)
        .cloned()
}

/// Whether `selector` is refused and is not `current`, the one place the
/// "after the models that work" ordering is decided.
pub(crate) fn is_refused_except(selector: &str, current: Option<&str>, cx: &App) -> bool {
    current != Some(selector) && refused_reason(selector, cx).is_some()
}

/// Every refused selector among `choices` except `current`, for ordering.
pub(crate) fn refused_models<'a>(
    choices: impl Iterator<Item = &'a str>,
    current: Option<&str>,
    cx: &App,
) -> Vec<SharedString> {
    if !any_refused(cx) {
        return Vec::new();
    }
    choices
        .filter(|value| is_refused_except(value, current, cx))
        .map(|value| value.to_string().into())
        .collect()
}

/// Remembers that the provider refused `selector` for `reason`. Nothing
/// is touched, and no observer is told, when the entry is already there.
pub(crate) fn refuse(selector: SharedString, reason: SharedString, cx: &mut App) {
    if refused_reason(&selector, cx).as_ref() == Some(&reason) {
        return;
    }
    cx.default_global::<UnavailableModels>()
        .refused
        .insert(selector, reason);
}

/// A turn with `selector` answered, so it is offered again. Nothing is
/// touched, and no observer is told, when it was not refused.
pub(crate) fn works(selector: &str, cx: &mut App) {
    if refused_reason(selector, cx).is_none() {
        return;
    }
    if cx.has_global::<UnavailableModels>() {
        cx.default_global::<UnavailableModels>()
            .refused
            .remove(selector);
    }
}

impl AgentThread {
    /// A failed omp turn whose error names the model it was sent with as
    /// not included by its provider marks that model for this run.
    /// `sent` is the model snapshotted in the turn when the prompt was
    /// sent, so a model picked since does not take its place.
    pub(crate) fn note_refused_model(
        &self,
        sent: Option<&SharedString>,
        error: &anyhow::Error,
        cx: &mut App,
    ) {
        if self.harness != Harness::Omp {
            return;
        }
        let Some(option) = self.option(OptionCategory::Model) else {
            return;
        };
        let Some(sent) = sent else {
            return;
        };
        let shown = format!("{error:#}");
        let selectors = option.choices.iter().map(|choice| choice.value.as_ref());
        if refused_selector(&shown, selectors).as_ref() == Some(sent) {
            refuse(sent.clone(), shown.into(), cx);
        }
    }

    /// An omp turn the provider answered (any stop reason but a cancel)
    /// makes the model it was sent with offered again.
    pub(crate) fn note_model_answered(
        &self,
        sent: Option<&SharedString>,
        stop_reason: schema::StopReason,
        cx: &mut Context<Self>,
    ) {
        if stop_reason == schema::StopReason::Cancelled {
            return;
        }
        if self.harness != Harness::Omp {
            return;
        }
        if let Some(model) = sent {
            works(model, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusals() -> Vec<&'static str> {
        vec![
            "anthropic/claude-haiku-5-5",
            "opencode-go/claude-haiku-5-5",
            "opencode-go/deepseek-v4-flash",
        ]
    }

    #[test]
    fn a_refusal_names_the_provider_and_model_it_says() {
        // The refused one is second: an id-only first match would pick the
        // other provider's selector and never mark the refused model.
        let message =
            "session/prompt failed: Model claude-haiku-5-5 isn't included in OpenCode Go (-32000)";
        assert_eq!(
            refused_selector(message, refusals().into_iter()).as_deref(),
            Some("opencode-go/claude-haiku-5-5")
        );
        let message = "Model deepseek-v4-flash isn't included in OpenCode Go";
        assert_eq!(
            refused_selector(message, refusals().into_iter()).as_deref(),
            Some("opencode-go/deepseek-v4-flash")
        );
        let message = "HTTP 400: Model claude-haiku-5-5 isn't included in anthropic";
        assert_eq!(
            refused_selector(message, refusals().into_iter()).as_deref(),
            Some("anthropic/claude-haiku-5-5")
        );
    }

    #[test]
    fn a_other_error_names_no_selector() {
        assert_eq!(
            refused_selector("connection reset by peer", refusals().into_iter()),
            None
        );
        assert_eq!(
            refused_selector(
                "Model something-else isn't included in OpenCode Go",
                refusals().into_iter()
            ),
            None
        );
    }
}
