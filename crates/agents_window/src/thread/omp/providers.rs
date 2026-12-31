//! The providers whose models Flint offers, by omp's ids for them
//! (`@oh-my-pi/pi-catalog`), and what the lists call them. `openai-codex` is
//! OpenAI too, signed in with a ChatGPT subscription.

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
