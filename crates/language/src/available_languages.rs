#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1212 lines")
)]
use crate::{LanguageId, LanguageLoader, LanguageMatcher, LanguageName, ManifestName};
use collections::FxHashMap;
use globset::GlobSet;
use smallvec::SmallVec;
use std::{cell::LazyCell, path::Path, sync::Arc};
use sum_tree::Bias;
use text::{Point, Rope};
use unicase::UniCase;

#[derive(Clone)]
pub struct AvailableLanguage {
    pub(super) id: LanguageId,
    pub(super) name: LanguageName,
    pub(super) grammar: Option<Arc<str>>,
    pub(super) matcher: Arc<LanguageMatcher>,
    pub(super) hidden: bool,
    pub(super) load: LanguageLoader,
    pub(super) loaded: bool,
    pub(super) manifest_name: Option<ManifestName>,
    pub(super) origin: LanguageOrigin,
    /// The replaceable language an extension took the place of, restored once the extension is
    /// removed.
    pub(super) replaced: Option<Box<AvailableLanguage>>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LanguageOrigin {
    Native,
    /// Built in, but an extension providing a language with the same name takes its place.
    Replaceable,
    Extension,
}

impl AvailableLanguage {
    pub fn id(&self) -> LanguageId {
        self.id
    }

    pub fn name(&self) -> LanguageName {
        self.name.clone()
    }

    pub fn matcher(&self) -> &LanguageMatcher {
        &self.matcher
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }
}

#[derive(Default)]
pub(super) struct AvailableLanguages(Vec<AvailableLanguage>);

#[derive(Copy, Clone, Default)]
enum LanguageMatchPrecedence {
    #[default]
    Undetermined,
    PathOrContent(usize),
    UserConfigured(usize),
}

impl AvailableLanguages {
    pub(super) fn register(
        &mut self,
        name: LanguageName,
        grammar: Option<Arc<str>>,
        matcher: Arc<LanguageMatcher>,
        hidden: bool,
        manifest_name: Option<ManifestName>,
        load: LanguageLoader,
        origin: LanguageOrigin,
    ) -> Option<bool> {
        if let Some(existing_language) = self
            .0
            .iter_mut()
            .find(|existing_language| existing_language.name == name)
        {
            let replaced = match (origin, existing_language.origin) {
                (LanguageOrigin::Extension, LanguageOrigin::Native) => return None,
                (LanguageOrigin::Extension, LanguageOrigin::Replaceable) => {
                    Some(Box::new(existing_language.clone()))
                }
                (LanguageOrigin::Extension, LanguageOrigin::Extension) => {
                    existing_language.replaced.take()
                }
                (LanguageOrigin::Native | LanguageOrigin::Replaceable, _) => None,
            };
            existing_language.id = LanguageId::new();
            existing_language.grammar = grammar;
            existing_language.matcher = matcher;
            existing_language.hidden = hidden;
            existing_language.load = load;
            existing_language.manifest_name = manifest_name;
            existing_language.origin = origin;
            existing_language.replaced = replaced;
            let was_loaded = existing_language.loaded;
            existing_language.loaded = false;
            Some(was_loaded)
        } else {
            self.add(AvailableLanguage {
                id: LanguageId::new(),
                name,
                grammar,
                matcher,
                hidden,
                load,
                loaded: false,
                manifest_name,
                origin,
                replaced: None,
            });
            Some(false)
        }
    }

    pub(super) fn add(&mut self, language: AvailableLanguage) {
        self.0.push(language);
    }

    pub(super) fn unloaded_language_names(&self) -> Vec<LanguageName> {
        self.0
            .iter()
            .filter_map(|language| (!language.loaded).then_some(language.name.clone()))
            .collect()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn name_for_id(&self, id: LanguageId) -> Option<LanguageName> {
        self.0
            .iter()
            .find(|language| language.id == id)
            .map(|language| language.name.clone())
    }

    pub(super) fn get_language(&self, id: LanguageId) -> Option<&AvailableLanguage> {
        self.0.iter().find(|language| language.id == id)
    }

    pub(super) fn find_name_by_extension(&self, extension: &str) -> Option<LanguageName> {
        self.0
            .iter()
            .find(|language| {
                language
                    .matcher
                    .path_suffixes
                    .iter()
                    .any(|suffix| suffix == extension)
            })
            .map(|language| language.name.clone())
    }

    pub(super) fn origin(&self, name: &LanguageName) -> Option<LanguageOrigin> {
        self.0
            .iter()
            .find(|language| &language.name == name)
            .map(|language| language.origin)
    }

    pub(super) fn find_by_exact_name(&self, name: &str) -> Option<AvailableLanguage> {
        self.0
            .iter()
            .find(|language| language.name.0.as_ref() == name)
            .cloned()
    }

    pub(super) fn find_by_modeline_name(&self, modeline_name: &str) -> Option<AvailableLanguage> {
        let modeline_name = modeline_name.to_lowercase();
        self.0
            .iter()
            .find(|language| {
                language
                    .matcher
                    .modeline_aliases
                    .iter()
                    .any(|alias| alias.to_lowercase() == modeline_name)
            })
            .or_else(|| {
                self.0.iter().find(|language| {
                    language
                        .grammar
                        .as_ref()
                        .is_some_and(|grammar| grammar.to_lowercase() == modeline_name)
                })
            })
            .or_else(|| {
                self.0
                    .iter()
                    .find(|language| language.name.0.to_lowercase() == modeline_name)
            })
            .cloned()
    }

    pub(super) fn mark_all_unloaded(&mut self) {
        for language in &mut self.0 {
            language.loaded = false;
        }
    }

    pub(super) fn remove_extension_languages(
        &mut self,
        names: &[LanguageName],
    ) -> Vec<LanguageName> {
        let mut removed = Vec::new();
        self.0.retain_mut(|language| {
            if language.origin != LanguageOrigin::Extension || !names.contains(&language.name) {
                return true;
            }
            removed.push(language.name.clone());
            let Some(replaced) = language.replaced.take() else {
                return false;
            };
            *language = AvailableLanguage {
                id: LanguageId::new(),
                loaded: false,
                ..*replaced
            };
            true
        });
        removed
    }

    pub(super) fn mark_loaded(&mut self, id: LanguageId) {
        if let Some(language) = self.0.iter_mut().find(|language| language.id == id) {
            language.loaded = true;
        }
    }

    pub(super) fn find_by_name(&self, name: &str) -> Option<LanguageId> {
        let name = UniCase::new(name);
        self.find_best_match(
            |language_name, _, current_best_match| match current_best_match {
                LanguageMatchPrecedence::Undetermined if UniCase::new(&language_name.0) == name => {
                    Some(LanguageMatchPrecedence::PathOrContent(name.len()))
                }
                LanguageMatchPrecedence::Undetermined
                | LanguageMatchPrecedence::UserConfigured(_)
                | LanguageMatchPrecedence::PathOrContent(_) => None,
            },
        )
    }

    pub(super) fn find_by_name_or_extension(&self, string: &str) -> Option<LanguageId> {
        let string = UniCase::new(string);
        self.find_best_match(|name, matcher, current_best_match| {
            let name_matches = || {
                UniCase::new(&name.0) == string
                    || matcher
                        .path_suffixes
                        .iter()
                        .any(|suffix| UniCase::new(suffix) == string)
            };

            match current_best_match {
                LanguageMatchPrecedence::Undetermined => {
                    name_matches().then_some(LanguageMatchPrecedence::PathOrContent(string.len()))
                }
                LanguageMatchPrecedence::PathOrContent(len) => (string.len() > len
                    && name_matches())
                .then_some(LanguageMatchPrecedence::PathOrContent(string.len())),
                LanguageMatchPrecedence::UserConfigured(_) => None,
            }
        })
        .or_else(|| {
            self.0
                .iter()
                .find(|language| {
                    language
                        .matcher
                        .modeline_aliases
                        .iter()
                        .any(|alias| UniCase::new(alias) == string)
                })
                .map(|language| language.id)
        })
    }

    pub(super) fn find_for_file(
        &self,
        path: &Path,
        content: Option<&Rope>,
        user_file_types: Option<&FxHashMap<Arc<str>, (GlobSet, Vec<String>)>>,
    ) -> Option<LanguageId> {
        let filename = path.file_name().and_then(|filename| filename.to_str());
        // `Path.extension()` returns None for files with a leading '.'
        // and no other extension which is not the desired behavior here,
        // as we want `.zshrc` to result in extension being `Some("zshrc")`
        let extension = filename.and_then(|filename| filename.split('.').next_back());
        let path_suffixes = [extension, filename, path.to_str()]
            .iter()
            .filter_map(|suffix| suffix.map(|suffix| (suffix, globset::Candidate::new(suffix))))
            .collect::<SmallVec<[_; 3]>>();
        let content = LazyCell::new(|| {
            content.map(|content| {
                let end = content.clip_point(Point::new(0, 256), Bias::Left);
                let end = content.point_to_offset(end);
                content.chunks_in_range(0..end).collect::<String>()
            })
        });

        self.find_best_match(move |language_name, matcher, current_best_match| {
            let path_matches_default_suffix = || {
                let len =
                    matcher
                        .path_suffixes
                        .iter()
                        .fold(0, |acc: usize, path_suffix: &String| {
                            let ext = ".".to_string() + path_suffix;
                            let matched_suffix_len = path_suffixes
                                .iter()
                                .find(|(suffix, _)| suffix.ends_with(&ext) || suffix == path_suffix)
                                .map(|(suffix, _)| suffix.len());

                            matched_suffix_len.map_or(acc, |len| acc.max(len))
                        });
                (len > 0).then_some(len)
            };

            let path_matches_custom_suffix = || {
                user_file_types
                    .and_then(|types| types.get(language_name.as_ref()))
                    .and_then(|(custom_suffixes, _)| {
                        path_suffixes
                            .iter()
                            .find(|(_, candidate)| custom_suffixes.is_match_candidate(candidate))
                            .map(|(suffix, _)| suffix.len())
                    })
            };

            let content_matches = || {
                matcher.first_line_pattern.as_ref().is_some_and(|pattern| {
                    content
                        .as_ref()
                        .is_some_and(|content| pattern.is_match(content))
                })
            };

            // Only return a match for the given file if we have a better match than
            // the current one.
            match current_best_match {
                LanguageMatchPrecedence::PathOrContent(current_len) => {
                    if let Some(len) = path_matches_custom_suffix() {
                        // >= because user config should win tie with system ext len
                        (len >= current_len).then_some(LanguageMatchPrecedence::UserConfigured(len))
                    } else if let Some(len) = path_matches_default_suffix() {
                        // >= because user config should win tie with system ext len
                        (len >= current_len).then_some(LanguageMatchPrecedence::PathOrContent(len))
                    } else {
                        None
                    }
                }
                LanguageMatchPrecedence::Undetermined => {
                    if let Some(len) = path_matches_custom_suffix() {
                        Some(LanguageMatchPrecedence::UserConfigured(len))
                    } else if let Some(len) = path_matches_default_suffix() {
                        Some(LanguageMatchPrecedence::PathOrContent(len))
                    } else if content_matches() {
                        Some(LanguageMatchPrecedence::PathOrContent(1))
                    } else {
                        None
                    }
                }
                LanguageMatchPrecedence::UserConfigured(_) => None,
            }
        })
    }

    fn find_best_match(
        &self,
        callback: impl Fn(
            &LanguageName,
            &LanguageMatcher,
            LanguageMatchPrecedence,
        ) -> Option<LanguageMatchPrecedence>,
    ) -> Option<LanguageId> {
        self.0
            .iter()
            .rev()
            .fold(None, |best_language_match, language| {
                let current_match_type = best_language_match
                    .as_ref()
                    .map_or(LanguageMatchPrecedence::default(), |(_, score)| *score);
                let language_score =
                    callback(&language.name, &language.matcher, current_match_type);

                match (language_score, current_match_type) {
                    // no current best, so our candidate is better
                    (
                        Some(
                            LanguageMatchPrecedence::PathOrContent(_)
                            | LanguageMatchPrecedence::UserConfigured(_),
                        ),
                        LanguageMatchPrecedence::Undetermined,
                    ) => language_score.map(|new_score| (language, new_score)),

                    // our candidate is better only if the name is longer
                    (
                        Some(LanguageMatchPrecedence::PathOrContent(new_len)),
                        LanguageMatchPrecedence::PathOrContent(current_len),
                    )
                    | (
                        Some(LanguageMatchPrecedence::UserConfigured(new_len)),
                        LanguageMatchPrecedence::UserConfigured(current_len),
                    )
                    | (
                        Some(LanguageMatchPrecedence::PathOrContent(new_len)),
                        LanguageMatchPrecedence::UserConfigured(current_len),
                    ) => {
                        if new_len > current_len {
                            language_score.map(|new_score| (language, new_score))
                        } else {
                            best_language_match
                        }
                    }

                    // our candidate is better if the name is longer or equal to
                    (
                        Some(LanguageMatchPrecedence::UserConfigured(new_len)),
                        LanguageMatchPrecedence::PathOrContent(current_len),
                    ) => {
                        if new_len >= current_len {
                            language_score.map(|new_score| (language, new_score))
                        } else {
                            best_language_match
                        }
                    }
                    // no candidate, use current best
                    (None, _) | (Some(LanguageMatchPrecedence::Undetermined), _) => {
                        best_language_match
                    }
                }
            })
            .map(|(available_language, _)| available_language.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LanguageConfig, LoadedLanguage};
    use collections::FxHashMap;
    use futures::FutureExt as _;
    use globset::{Glob, GlobSet, GlobSetBuilder};
    use regex::Regex;

    fn loader() -> LanguageLoader {
        Arc::new(|| {
            futures::future::ready(Ok(LoadedLanguage {
                config: LanguageConfig {
                    name: LanguageName::new("Test"),
                    ..Default::default()
                },
                queries: Default::default(),
                toolchain_provider: None,
                manifest_name: None,
            }))
            .boxed()
        })
    }

    fn matcher(
        suffixes: &[&str],
        aliases: &[&str],
        first_line: Option<&str>,
    ) -> Arc<LanguageMatcher> {
        Arc::new(LanguageMatcher {
            path_suffixes: suffixes.iter().map(|suffix| suffix.to_string()).collect(),
            first_line_pattern: first_line.map(|pattern| Regex::new(pattern).unwrap()),
            modeline_aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        })
    }

    fn language(
        name: &str,
        suffixes: &[&str],
        aliases: &[&str],
        first_line: Option<&str>,
        origin: LanguageOrigin,
    ) -> AvailableLanguage {
        AvailableLanguage {
            id: LanguageId::new(),
            name: LanguageName::new(name),
            grammar: None,
            matcher: matcher(suffixes, aliases, first_line),
            hidden: false,
            load: loader(),
            loaded: false,
            manifest_name: None,
            origin,
            replaced: None,
        }
    }

    fn register(
        languages: &mut AvailableLanguages,
        name: &str,
        suffixes: &[&str],
        origin: LanguageOrigin,
    ) -> Option<bool> {
        languages.register(
            LanguageName::new(name),
            None,
            matcher(suffixes, &[], None),
            false,
            None,
            loader(),
            origin,
        )
    }

    fn custom_types(entries: &[(&str, &[&str])]) -> FxHashMap<Arc<str>, (GlobSet, Vec<String>)> {
        let mut map = FxHashMap::default();
        for (language, patterns) in entries {
            let mut builder = GlobSetBuilder::new();
            for pattern in *patterns {
                builder.add(Glob::new(pattern).unwrap());
            }
            map.insert(
                Arc::from(*language),
                (
                    builder.build().unwrap(),
                    patterns.iter().map(|pattern| pattern.to_string()).collect(),
                ),
            );
        }
        map
    }

    #[test]
    fn register_new_language_reports_not_previously_loaded() {
        let mut languages = AvailableLanguages::default();
        assert_eq!(
            register(&mut languages, "Rust", &["rs"], LanguageOrigin::Native),
            Some(false)
        );
        assert_eq!(languages.0.len(), 1);
        assert_eq!(languages.0[0].name, LanguageName::new("Rust"));
        assert!(!languages.0[0].loaded);
        assert_eq!(languages.0[0].origin, LanguageOrigin::Native);
    }

    #[test]
    fn register_existing_language_updates_fields_and_reports_loaded_flag() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Rust",
            &["rs"],
            &[],
            None,
            LanguageOrigin::Extension,
        ));
        let old_id = languages.0[0].id;
        languages.0[0].hidden = true;
        languages.mark_loaded(old_id);

        let result = languages.register(
            LanguageName::new("Rust"),
            Some(Arc::from("rust_grammar")),
            matcher(&["rs", "rlib"], &["rust"], None),
            false,
            Some(ManifestName::from(gpui::SharedString::new_static(
                "Cargo.toml",
            ))),
            loader(),
            LanguageOrigin::Extension,
        );
        assert_eq!(result, Some(true));
        assert_eq!(languages.0.len(), 1);
        let updated = &languages.0[0];
        assert_ne!(updated.id, old_id);
        assert!(!updated.loaded);
        assert!(!updated.hidden);
        assert_eq!(updated.grammar.as_deref(), Some("rust_grammar"));
        assert_eq!(updated.matcher.path_suffixes, vec!["rs", "rlib"]);
        assert_eq!(updated.matcher.modeline_aliases, vec!["rust"]);
        assert_eq!(updated.origin, LanguageOrigin::Extension);
        assert!(updated.manifest_name.is_some());
    }

    #[test]
    fn register_extension_language_rejects_native_language() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Rust",
            &["rs"],
            &["rust"],
            None,
            LanguageOrigin::Native,
        ));
        let old_id = languages.0[0].id;
        languages.mark_loaded(old_id);
        let result = languages.register(
            LanguageName::new("Rust"),
            Some(Arc::from("other")),
            matcher(&["toml"], &[], None),
            true,
            None,
            loader(),
            LanguageOrigin::Extension,
        );
        assert_eq!(result, None);
        let unchanged = &languages.0[0];
        assert_eq!(unchanged.id, old_id);
        assert_eq!(unchanged.origin, LanguageOrigin::Native);
        assert_eq!(unchanged.matcher.path_suffixes, vec!["rs"]);
        assert!(unchanged.loaded);
    }

    #[test]
    fn extension_replaces_replaceable_language_until_removed() {
        let mut languages = AvailableLanguages::default();
        register(
            &mut languages,
            "Java",
            &["java"],
            LanguageOrigin::Replaceable,
        );
        let builtin_id = languages.0[0].id;
        languages.mark_loaded(builtin_id);

        for suffix in ["jav", "jsh"] {
            assert_eq!(
                register(&mut languages, "Java", &[suffix], LanguageOrigin::Extension),
                Some(suffix == "jav")
            );
            assert_eq!(languages.0.len(), 1);
            assert_eq!(languages.0[0].origin, LanguageOrigin::Extension);
            assert_eq!(languages.0[0].matcher.path_suffixes, vec![suffix]);
        }

        let name = LanguageName::new("Java");
        assert_eq!(
            languages.remove_extension_languages(std::slice::from_ref(&name)),
            vec![name.clone()]
        );
        assert_eq!(languages.0.len(), 1);
        let restored = &languages.0[0];
        assert_eq!(restored.origin, LanguageOrigin::Replaceable);
        assert_eq!(restored.matcher.path_suffixes, vec!["java"]);
        assert!(!restored.loaded);
        assert_ne!(restored.id, builtin_id);

        assert!(languages.remove_extension_languages(&[name]).is_empty());
        assert_eq!(languages.0.len(), 1);
    }

    #[test]
    fn register_extension_replaces_existing_extension_language() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Rust",
            &["rs"],
            &[],
            None,
            LanguageOrigin::Extension,
        ));
        let id = languages.0[0].id;
        languages.mark_loaded(id);
        assert_eq!(
            register(
                &mut languages,
                "Rust",
                &["rs", "mrs"],
                LanguageOrigin::Extension
            ),
            Some(true)
        );
        assert_eq!(languages.0[0].matcher.path_suffixes, vec!["rs", "mrs"]);
        assert!(!languages.0[0].loaded);
    }

    #[test]
    fn register_native_replaces_existing_extension_language() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Rust",
            &["rs"],
            &[],
            None,
            LanguageOrigin::Extension,
        ));
        let id = languages.0[0].id;
        languages.mark_loaded(id);
        assert_eq!(
            register(&mut languages, "Rust", &["rust"], LanguageOrigin::Native),
            Some(true)
        );
        assert_eq!(languages.0[0].origin, LanguageOrigin::Native);
        assert_eq!(languages.0[0].matcher.path_suffixes, vec!["rust"]);
    }

    #[test]
    fn unloaded_language_names_lists_only_unloaded_languages() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("A", &[], &[], None, LanguageOrigin::Native));
        languages.add(language("B", &[], &[], None, LanguageOrigin::Native));
        let id = languages.0[0].id;
        languages.mark_loaded(id);
        assert_eq!(
            languages.unloaded_language_names(),
            vec![LanguageName::new("B")]
        );
    }

    #[test]
    fn all_languages_unloaded_after_mark_all_unloaded() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("A", &[], &[], None, LanguageOrigin::Native));
        languages.add(language("B", &[], &[], None, LanguageOrigin::Native));
        for language in &mut languages.0 {
            language.loaded = true;
        }
        assert!(languages.unloaded_language_names().is_empty());
        languages.mark_all_unloaded();
        assert!(languages.0.iter().all(|language| !language.loaded));
        assert_eq!(languages.unloaded_language_names().len(), 2);
    }

    #[test]
    fn name_for_id_finds_registered_language() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        assert_eq!(languages.name_for_id(id), Some(LanguageName::new("Rust")));
        assert_eq!(languages.name_for_id(LanguageId::new()), None);
    }

    #[test]
    fn get_language_finds_by_id() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        assert_eq!(languages.get_language(id).unwrap().name.as_ref(), "Rust");
        assert!(languages.get_language(LanguageId::new()).is_none());
    }

    #[test]
    fn find_name_by_extension_matches_first_language_with_suffix() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "C",
            &["c", "h"],
            &[],
            None,
            LanguageOrigin::Native,
        ));
        languages.add(language(
            "C++",
            &["cc", "h"],
            &[],
            None,
            LanguageOrigin::Native,
        ));
        assert_eq!(
            languages.find_name_by_extension("cc"),
            Some(LanguageName::new("C++"))
        );
        assert_eq!(
            languages.find_name_by_extension("h"),
            Some(LanguageName::new("C"))
        );
        assert_eq!(languages.find_name_by_extension("rs"), None);
    }

    #[test]
    fn find_name_by_extension_is_case_sensitive() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("Rust", &["rs"], &[], None, LanguageOrigin::Native));
        assert!(languages.find_name_by_extension("RS").is_none());
    }

    #[test]
    fn find_by_exact_name_is_case_sensitive() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("Rust", &["rs"], &[], None, LanguageOrigin::Native));
        assert!(languages.find_by_exact_name("Rust").is_some());
        assert!(languages.find_by_exact_name("rust").is_none());
        assert!(languages.find_by_exact_name("Rust ").is_none());
    }

    #[test]
    fn find_by_modeline_name_matches_aliases_case_insensitively() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Rust",
            &["rs"],
            &["rust-mode"],
            None,
            LanguageOrigin::Native,
        ));
        assert_eq!(
            languages.find_by_modeline_name("RUST-MODE").unwrap().name,
            LanguageName::new("Rust")
        );
        assert_eq!(
            languages.find_by_modeline_name("Rust-Mode").unwrap().name,
            LanguageName::new("Rust")
        );
    }

    #[test]
    fn find_by_modeline_name_matches_grammar_name() {
        let mut languages = AvailableLanguages::default();
        let mut lang = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        lang.grammar = Some(Arc::from("rust_grammar"));
        languages.add(lang);
        assert_eq!(
            languages
                .find_by_modeline_name("RUST_GRAMMAR")
                .unwrap()
                .name,
            LanguageName::new("Rust")
        );
    }

    #[test]
    fn find_by_modeline_name_matches_language_name() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Python",
            &["py"],
            &[],
            None,
            LanguageOrigin::Native,
        ));
        assert_eq!(
            languages.find_by_modeline_name("python").unwrap().name,
            LanguageName::new("Python")
        );
    }

    #[test]
    fn modeline_alias_takes_precedence_over_grammar_and_name() {
        let mut languages = AvailableLanguages::default();
        let mut grammar_match = language("First", &[], &[], None, LanguageOrigin::Native);
        grammar_match.grammar = Some(Arc::from("shared"));
        languages.add(grammar_match);
        let mut named = language("Second", &[], &[], None, LanguageOrigin::Native);
        named.grammar = Some(Arc::from("other"));
        languages.add(named);
        languages.add(language(
            "Third",
            &[],
            &["shared"],
            None,
            LanguageOrigin::Native,
        ));
        assert_eq!(
            languages.find_by_modeline_name("shared").unwrap().name,
            LanguageName::new("Third")
        );
    }

    #[test]
    fn grammar_name_takes_precedence_over_language_name() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("Shared", &[], &[], None, LanguageOrigin::Native));
        let mut other = language("Other", &[], &[], None, LanguageOrigin::Native);
        other.grammar = Some(Arc::from("shared"));
        languages.add(other);
        assert_eq!(
            languages.find_by_modeline_name("shared").unwrap().name,
            LanguageName::new("Other")
        );
    }

    #[test]
    fn find_by_modeline_name_returns_none_for_unknown_name() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Rust",
            &["rs"],
            &["rust"],
            None,
            LanguageOrigin::Native,
        ));
        assert!(languages.find_by_modeline_name("python").is_none());
    }

    #[test]
    fn remove_extension_languages_only_removes_matching_extension_languages() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("Rust", &["rs"], &[], None, LanguageOrigin::Native));
        languages.add(language(
            "Svelte",
            &["svelte"],
            &[],
            None,
            LanguageOrigin::Extension,
        ));
        languages.add(language(
            "Vue",
            &["vue"],
            &[],
            None,
            LanguageOrigin::Extension,
        ));
        let removed = languages
            .remove_extension_languages(&[LanguageName::new("Rust"), LanguageName::new("Svelte")]);
        assert_eq!(removed, vec![LanguageName::new("Svelte")]);
        let names: Vec<_> = languages
            .0
            .iter()
            .map(|language| language.name.as_ref())
            .collect();
        assert_eq!(names, vec!["Rust", "Vue"]);
    }

    #[test]
    fn remove_extension_languages_with_empty_list_removes_nothing() {
        let mut languages = AvailableLanguages::default();
        languages.add(language(
            "Svelte",
            &["svelte"],
            &[],
            None,
            LanguageOrigin::Extension,
        ));
        assert!(languages.remove_extension_languages(&[]).is_empty());
        assert_eq!(languages.0.len(), 1);
    }

    #[test]
    fn mark_loaded_sets_only_the_matching_language() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("A", &[], &[], None, LanguageOrigin::Native));
        languages.add(language("B", &[], &[], None, LanguageOrigin::Native));
        let id = languages.0[1].id;
        languages.mark_loaded(id);
        assert!(!languages.0[0].loaded);
        assert!(languages.0[1].loaded);
        languages.mark_loaded(LanguageId::new());
        assert!(languages.0[1].loaded);
    }

    #[test]
    fn find_by_name_matches_language_name_case_insensitively() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        assert_eq!(languages.find_by_name("rust"), Some(id));
        assert_eq!(languages.find_by_name("RuSt"), Some(id));
        assert_eq!(languages.find_by_name("Ruby"), None);
    }

    #[test]
    fn find_by_name_does_not_match_file_suffixes() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("Rust", &["rs"], &[], None, LanguageOrigin::Native));
        assert!(languages.find_by_name("rs").is_none());
    }

    #[test]
    fn find_by_name_or_extension_matches_name_case_insensitively() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        assert_eq!(languages.find_by_name_or_extension("RUST"), Some(id));
    }

    #[test]
    fn find_by_name_or_extension_matches_extension_case_insensitively() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        assert_eq!(languages.find_by_name_or_extension("RS"), Some(id));
        assert_eq!(languages.find_by_name_or_extension(".rs"), None);
    }

    #[test]
    fn find_by_name_or_extension_prefers_longer_matching_suffix() {
        let mut languages = AvailableLanguages::default();
        let mut longer = language("Longer", &["xrs"], &[], None, LanguageOrigin::Native);
        longer.name = LanguageName::new("Lx");
        let mut shorter = language("Shorter", &["rs"], &[], None, LanguageOrigin::Native);
        shorter.name = LanguageName::new("Ls");
        languages.add(longer);
        languages.add(shorter);
        assert_eq!(
            languages.name_for_id(languages.find_by_name_or_extension("xrs").unwrap()),
            Some(LanguageName::new("Lx"))
        );
        assert_eq!(
            languages.name_for_id(languages.find_by_name_or_extension("rs").unwrap()),
            Some(LanguageName::new("Ls"))
        );
    }

    #[test]
    fn find_for_file_matches_default_extension() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        assert_eq!(
            languages.find_for_file(Path::new("/project/src/main.rs"), None, None),
            Some(id)
        );
    }

    #[test]
    fn find_for_file_matches_filename_without_extension() {
        let mut languages = AvailableLanguages::default();
        let makefile = language("Make", &["Makefile"], &[], None, LanguageOrigin::Native);
        let id = makefile.id;
        languages.add(makefile);
        assert_eq!(
            languages.find_for_file(Path::new("/project/Makefile"), None, None),
            Some(id)
        );
    }

    #[test]
    fn find_for_file_matches_dotfile_as_extension() {
        let mut languages = AvailableLanguages::default();
        let zsh = language("Zsh", &["zshrc"], &[], None, LanguageOrigin::Native);
        let id = zsh.id;
        languages.add(zsh);
        assert_eq!(
            languages.find_for_file(Path::new("/home/me/.zshrc"), None, None),
            Some(id)
        );
    }

    #[test]
    fn find_for_file_prefers_longer_extension_match() {
        let mut languages = AvailableLanguages::default();
        let js = language("JavaScript", &["js"], &[], None, LanguageOrigin::Native);
        let js_id = js.id;
        let mjs = language("ModuleJS", &["mjs"], &[], None, LanguageOrigin::Native);
        let mjs_id = mjs.id;
        languages.add(js);
        languages.add(mjs);
        assert_eq!(
            languages.find_for_file(Path::new("/app/index.mjs"), None, None),
            Some(mjs_id)
        );
        assert_eq!(
            languages.find_for_file(Path::new("/app/index.js"), None, None),
            Some(js_id)
        );
    }

    #[test]
    fn find_for_file_later_registration_wins_equal_suffix_length() {
        let mut languages = AvailableLanguages::default();
        let first = language("First", &["rs"], &[], None, LanguageOrigin::Native);
        let second = language("Second", &["rs"], &[], None, LanguageOrigin::Native);
        let second_id = second.id;
        languages.add(first);
        languages.add(second);
        assert_eq!(
            languages.find_for_file(Path::new("/app/main.rs"), None, None),
            Some(second_id)
        );
    }

    #[test]
    fn find_for_file_matches_first_line_pattern_content() {
        let mut languages = AvailableLanguages::default();
        let bash = language(
            "Bash",
            &["sh"],
            &[],
            Some(r"^#!.*\b(bash|sh)\b"),
            LanguageOrigin::Native,
        );
        let id = bash.id;
        languages.add(bash);
        let matching = Rope::from("#!/usr/bin/env bash\necho hi\n");
        assert_eq!(
            languages.find_for_file(Path::new("/tmp/script"), Some(&matching), None),
            Some(id)
        );
        let non_matching = Rope::from("python script\n");
        assert_eq!(
            languages.find_for_file(Path::new("/tmp/script"), Some(&non_matching), None),
            None
        );
    }

    #[test]
    fn find_for_file_does_not_match_first_line_pattern_without_content() {
        let mut languages = AvailableLanguages::default();
        let bash = language(
            "Bash",
            &["sh"],
            &[],
            Some(r"^#!.*bash"),
            LanguageOrigin::Native,
        );
        languages.add(bash);
        assert_eq!(
            languages.find_for_file(Path::new("/tmp/script"), None, None),
            None
        );
    }

    #[test]
    fn find_for_file_matches_custom_file_type_for_language() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        let types = custom_types(&[("Rust", &["*.myrs", "Cargo.*"])]);
        assert_eq!(
            languages.find_for_file(Path::new("/project/lib.myrs"), None, Some(&types)),
            Some(id)
        );
        assert_eq!(
            languages.find_for_file(Path::new("/project/Cargo.lock"), None, Some(&types)),
            Some(id)
        );
        assert_eq!(
            languages.find_for_file(Path::new("/project/lib.py"), None, Some(&types)),
            None
        );
    }

    #[test]
    fn find_for_file_custom_type_wins_over_default_suffix() {
        let mut languages = AvailableLanguages::default();
        let default_lang = language("Default", &["txt"], &[], None, LanguageOrigin::Native);
        let default_id = default_lang.id;
        let custom_lang = language("Custom", &["other"], &[], None, LanguageOrigin::Native);
        let custom_id = custom_lang.id;
        languages.add(default_lang);
        languages.add(custom_lang);
        let types = custom_types(&[("Custom", &["*.txt"])]);
        assert_eq!(
            languages.find_for_file(Path::new("/project/notes.txt"), None, Some(&types)),
            Some(custom_id)
        );
        assert_eq!(
            languages.find_for_file(Path::new("/project/notes.txt"), None, None),
            Some(default_id)
        );
    }

    #[test]
    fn find_for_file_custom_type_for_other_language_does_not_steal_default() {
        let mut languages = AvailableLanguages::default();
        let rust = language("Rust", &["rs"], &[], None, LanguageOrigin::Native);
        let id = rust.id;
        languages.add(rust);
        let types = custom_types(&[("Python", &["*.rs"])]);
        assert_eq!(
            languages.find_for_file(Path::new("/project/lib.rs"), None, Some(&types)),
            Some(id)
        );
    }

    #[test]
    fn find_for_file_returns_none_for_unknown_file() {
        let mut languages = AvailableLanguages::default();
        languages.add(language("Rust", &["rs"], &[], None, LanguageOrigin::Native));
        assert_eq!(
            languages.find_for_file(Path::new("/project/image.png"), None, None),
            None
        );
    }

    #[test]
    fn find_for_file_prefers_path_match_over_content_match() {
        let mut languages = AvailableLanguages::default();
        let path_match = language("PathLang", &["xyz"], &[], None, LanguageOrigin::Native);
        let path_id = path_match.id;
        let content_match = language(
            "ContentLang",
            &["other"],
            &[],
            Some(r"^magic"),
            LanguageOrigin::Native,
        );
        languages.add(content_match);
        languages.add(path_match);
        let content = Rope::from("magic header\n");
        assert_eq!(
            languages.find_for_file(Path::new("/project/data.xyz"), Some(&content), None),
            Some(path_id)
        );
    }

    #[test]
    fn find_for_file_matches_first_line_pattern_in_two_language_race() {
        let mut languages = AvailableLanguages::default();
        let shebang = language(
            "Shebang",
            &["script"],
            &[],
            Some(r"^#!/usr/bin/env ruby"),
            LanguageOrigin::Native,
        );
        let id = shebang.id;
        let other = language("Other", &["other"], &[], None, LanguageOrigin::Native);
        languages.add(other);
        languages.add(shebang);
        let content = Rope::from("#!/usr/bin/env ruby\nputs 1\n");
        assert_eq!(
            languages.find_for_file(Path::new("/tmp/task"), Some(&content), None),
            Some(id)
        );
    }

    #[test]
    fn available_language_accessors_return_stored_metadata() {
        let mut language = language("Rust", &["rs"], &["rust"], None, LanguageOrigin::Native);
        language.hidden = true;
        let id = language.id();
        assert_eq!(language.id(), id);
        assert_eq!(language.name(), LanguageName::new("Rust"));
        assert_eq!(language.matcher().path_suffixes, vec!["rs"]);
        assert!(language.hidden());
    }
}
