use crate::{LanguageId, LanguageLoader, LanguageMatcher, LanguageName, ManifestName};
use std::sync::Arc;

#[derive(Clone)]
pub struct AvailableLanguage {
    pub(crate) id: LanguageId,
    pub(crate) name: LanguageName,
    pub(crate) grammar: Option<Arc<str>>,
    pub(crate) matcher: Arc<LanguageMatcher>,
    pub(crate) hidden: bool,
    pub(crate) load: LanguageLoader,
    pub(crate) loaded: bool,
    pub(crate) manifest_name: Option<ManifestName>,
    pub(crate) origin: LanguageOrigin,
    /// The replaceable language an extension took the place of, restored once the extension is
    /// removed.
    pub(crate) replaced: Option<Box<AvailableLanguage>>,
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

    /// The grammar that highlights this language; without one its code stays plain.
    pub fn grammar(&self) -> Option<&str> {
        self.grammar.as_deref()
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }
}
