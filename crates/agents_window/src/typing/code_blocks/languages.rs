//! The languages offered after an opening fence: those Flint can highlight.

use gpui::{App, Global, SharedString};
use language::AvailableLanguage;
use workspace::AppState;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FenceLanguage {
    pub(crate) name: SharedString,
    /// What is written after the fence.
    pub(crate) word: SharedString,
    /// What is typed is already a name of this language, so Enter keeps it.
    pub(crate) is_typed: bool,
}

/// The words taken from the list, the latest first.
#[derive(Default)]
struct Recent(Vec<SharedString>);

impl Global for Recent {}

pub(crate) fn remember(word: SharedString, cx: &mut App) {
    let recent = &mut cx.default_global::<Recent>().0;
    recent.retain(|other| *other != word);
    recent.insert(0, word);
}

/// The word after a fence by which the sent message is highlighted too.
fn fence_word(language: &AvailableLanguage, grammar: &str) -> Option<SharedString> {
    let name = language.name().as_ref().to_lowercase();
    if !name.contains(char::is_whitespace) {
        return Some(name.into());
    }
    let suffixes = &language.matcher().path_suffixes;
    let word = suffixes
        .iter()
        .find(|suffix| *suffix == grammar)
        .or_else(|| suffixes.first())?;
    Some(word.clone().into())
}

/// The languages whose name, short name or file extension starts with `query`, those named
/// exactly so first, then the recently used ones; then those with `query` inside their name.
pub(crate) fn matching(query: &str, cx: &App) -> Vec<FenceLanguage> {
    let Some(registry) = AppState::try_global(cx).map(|state| state.languages.clone()) else {
        return Vec::new();
    };
    let query = query.to_lowercase();
    let recent = cx
        .try_global::<Recent>()
        .map_or(&[][..], |recent| &recent.0);
    let mut found: Vec<_> = registry
        .language_names()
        .into_iter()
        .filter_map(|name| registry.available_language_for_name(name.as_ref()))
        .filter(|language| !language.hidden())
        .filter_map(|language| {
            let word = fence_word(&language, language.grammar()?)?;
            let name = language.name();
            let lowercase = name.as_ref().to_lowercase();
            let matcher = language.matcher();
            let other_names = || {
                matcher
                    .path_suffixes
                    .iter()
                    .chain(matcher.modeline_aliases.iter())
                    .map(|other| other.to_lowercase())
            };
            let is_typed = lowercase == query || other_names().any(|other| other == query);
            let starts = lowercase.starts_with(&query)
                || other_names().any(|other| other.starts_with(&query));
            if !starts && !lowercase.contains(&query) {
                return None;
            }
            let used = recent
                .iter()
                .position(|other| *other == word)
                .unwrap_or(usize::MAX);
            let language = FenceLanguage {
                name: name.as_ref().to_string().into(),
                word,
                is_typed,
            };
            Some(((!is_typed, !starts, used), language))
        })
        .collect();
    // Stable: the registry's names are sorted already.
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, language)| language).collect()
}
