//! The one thread that talks to `NSSpellChecker`, ported from omp.
//!
//! `AppKit`'s shared spell checker must keep a stable thread identity, so every
//! request is a job for a dedicated thread. `NSSpellChecker` talks to the
//! spelling service over XPC and needs no `NSApplication`.

use std::{
    cell::LazyCell,
    sync::{Arc, mpsc},
    time::Duration,
};

use objc2::rc::Retained;
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSOrthography, NSRange, NSString, NSTextCheckingType, ns_string};

use crate::SpellChecker;

/// A request that takes longer is dropped rather than keeping the caller.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(500);
const NOT_FOUND: usize = isize::MAX as usize;

type Job = Box<dyn FnOnce(&Checker) + Send + 'static>;

struct SystemSpellChecker {
    jobs: mpsc::Sender<Job>,
}

pub fn system() -> Option<Arc<dyn SpellChecker>> {
    let (jobs, receiver) = mpsc::channel::<Job>();
    let spawned = std::thread::Builder::new()
        .name("predictive-text-spelling".into())
        .spawn(move || {
            // Made for the first question, so that starting the app asks nothing of AppKit.
            let checker = LazyCell::new(|| objc2::rc::autoreleasepool(|_| Checker::new()));
            while let Ok(job) = receiver.recv() {
                // A spawned thread has no autorelease pool: without one per job,
                // every autoreleased AppKit/XPC object lives until exit.
                objc2::rc::autoreleasepool(|_| job(&checker));
            }
        });
    match spawned {
        Ok(_) => Some(Arc::new(SystemSpellChecker { jobs })),
        Err(error) => {
            log::warn!("no spell checking: {error}");
            None
        }
    }
}

impl SystemSpellChecker {
    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Checker) -> T + Send + 'static,
    ) -> Option<T> {
        let (reply, answer) = mpsc::sync_channel(1);
        let job: Job = Box::new(move |checker| {
            if reply.send(work(checker)).is_err() {
                log::debug!("the spelling answer came too late");
            }
        });
        if self.jobs.send(job).is_err() {
            log::warn!("the spelling thread stopped");
            return None;
        }
        answer.recv_timeout(ANSWER_TIMEOUT).ok()
    }
}

impl SpellChecker for SystemSpellChecker {
    fn correction(&self, line: &str, word: &str) -> Option<String> {
        let (line, word) = (line.to_owned(), word.to_owned());
        self.run(move |checker| checker.correction(&line, &word))
            .flatten()
    }

    fn completions(&self, line: &str, prefix: &str) -> Vec<String> {
        let (line, prefix) = (line.to_owned(), prefix.to_owned());
        self.run(move |checker| checker.completions(&line, &prefix))
            .unwrap_or_default()
    }
}

/// The range of `word`, which ends `line`, in the UTF-16 units `NSString`
/// indexes by.
fn last_word(line: &str, word: &str) -> NSRange {
    let length = word.encode_utf16().count();
    NSRange {
        location: line.encode_utf16().count().saturating_sub(length),
        length,
    }
}

struct Checker {
    checker: Retained<NSSpellChecker>,
    regional: Option<Retained<NSString>>,
}

impl Checker {
    /// Snapshots the preference before enabling automatic language detection,
    /// which the shared checker keeps for its lifetime.
    fn new() -> Self {
        let checker = NSSpellChecker::sharedSpellChecker();
        let regional = regional_english(&checker);
        checker.setAutomaticallyIdentifiesLanguages(true);
        Self { checker, regional }
    }

    /// The autocorrection macOS would apply, only for a word the spelling pass
    /// flags: the fallback language alone might otherwise change `artifacts` to
    /// `artefacts`.
    fn correction(&self, line: &str, word: &str) -> Option<String> {
        let text = NSString::from_str(line);
        let range = last_word(line, word);
        if !self.is_misspelled(&text, range) {
            return None;
        }
        let language = self.word_language(&text, range);
        let value = self
            .checker
            .correctionForWordRange_inString_language_inSpellDocumentWithTag(
                range, &text, &language, 0,
            );
        value.map(|value| value.to_string())
    }

    fn completions(&self, line: &str, prefix: &str) -> Vec<String> {
        let text = NSString::from_str(line);
        let range = last_word(line, prefix);
        let language = self.word_language(&text, range);
        let values = self
            .checker
            .completionsForPartialWordRange_inString_language_inSpellDocumentWithTag(
                range,
                &text,
                Some(&*language),
                0,
            );
        values.map_or_else(Vec::new, |values| {
            values.iter().map(|value| value.to_string()).collect()
        })
    }

    /// Whether `checkString:`, which honors automatic language identification,
    /// flags the word at `target`.
    fn is_misspelled(&self, text: &NSString, target: NSRange) -> bool {
        let mut line = None;
        let full = NSRange {
            location: 0,
            length: text.length(),
        };
        // SAFETY: `line` receives the checked text's orthography when needed.
        // Nil options and a null word count are permitted.
        let results = unsafe {
            self.checker
                .checkString_range_types_options_inSpellDocumentWithTag_orthography_wordCount(
                    text,
                    full,
                    NSTextCheckingType::Spelling.bits(),
                    None,
                    0,
                    self.regional.as_ref().map(|_| &mut line),
                    std::ptr::null_mut(),
                )
        };
        // Resolve the line's Latin language once, only if a relevant typo exists.
        let regional = LazyCell::new(|| {
            self.regional
                .as_deref()
                .filter(|_| line.as_deref().is_some_and(is_english))
        });
        results.iter().any(|result| {
            if result.resultType() != NSTextCheckingType::Spelling {
                return false;
            }
            let range = result.range();
            range.length > 0
                && range.end() <= full.length
                && range.location < target.end()
                && range.end() > target.location
                && !regional.is_some_and(|region| self.accepts(region, text, range))
        })
    }

    /// A dictionary can silently skip another script, so the regional one only
    /// overrules the base English one about a Latin word.
    fn accepts(&self, region: &NSString, text: &NSString, range: NSRange) -> bool {
        let word = text.substringWithRange(range);
        self.known_in(&word, region)
            && !self.known_in(&word, ns_string!("en"))
            && self
                .orthography(&word)
                .is_some_and(|found| &*found.dominantScript() == ns_string!("Latn"))
    }

    fn known_in(&self, word: &NSString, language: &NSString) -> bool {
        // SAFETY: `word_count` is null, which AppKit documents as valid; the
        // string and language are live retained objects for the whole call.
        let misspelled = unsafe {
            self.checker
                .checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                    word,
                    0,
                    Some(language),
                    false,
                    0,
                    std::ptr::null_mut(),
                )
        };
        misspelled.length == 0 || misspelled.location >= NOT_FOUND
    }

    fn orthography(&self, text: &NSString) -> Option<Retained<NSOrthography>> {
        let full = NSRange {
            location: 0,
            length: text.length(),
        };
        // SAFETY: the arguments match the documented nil options, tag, and
        // word-count usage.
        let results = unsafe {
            self.checker
                .checkString_range_types_options_inSpellDocumentWithTag_orthography_wordCount(
                    text,
                    full,
                    NSTextCheckingType::Orthography.bits(),
                    None,
                    0,
                    None,
                    std::ptr::null_mut(),
                )
        };
        results.iter().find_map(|result| {
            (result.resultType() == NSTextCheckingType::Orthography)
                .then(|| result.orthography())
                .flatten()
        })
    }

    /// The language macOS identifies for the word, read from the whole text's
    /// script-to-language map (`languageForWordRange:` does not consult it),
    /// else the checker's current one.
    fn word_language(&self, text: &NSString, range: NSRange) -> Retained<NSString> {
        let word = text.substringWithRange(range);
        let detected = self.orthography(&word).and_then(|found| {
            self.orthography(text)?
                .dominantLanguageForScript(&found.dominantScript())
        });
        detected
            .filter(|language| language.to_string() != "und")
            .unwrap_or_else(|| self.checker.language())
    }
}

/// `AppKit` uses `en` for the base dictionary and `en_AU`, `en_GB`, etc. for
/// regional English, which automatic identification would not apply.
fn regional_english(checker: &NSSpellChecker) -> Option<Retained<NSString>> {
    let region = checker.language();
    if checker.automaticallyIdentifiesLanguages() || !region.hasPrefix(ns_string!("en_")) {
        return None;
    }
    let available = checker.availableLanguages();
    (available.containsObject(ns_string!("en")) && available.containsObject(&region))
        .then_some(region)
}

fn is_english(line: &NSOrthography) -> bool {
    line.dominantLanguageForScript(ns_string!("Latn"))
        .is_some_and(|language| {
            &*language == ns_string!("en")
                || language.hasPrefix(ns_string!("en-"))
                || language.hasPrefix(ns_string!("en_"))
                || &*language == ns_string!("und")
        })
}
