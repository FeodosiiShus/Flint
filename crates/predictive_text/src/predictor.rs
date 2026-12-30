//! The model, its file and the spell checker behind one handle.

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Context;

use crate::{
    SpellChecker, Suggestion, apostrophes,
    ngram::{
        model::{Model, Params},
        query::QueryState,
        snapshot, web,
    },
    secrets, suggest,
};

/// Suggests words for what is being typed and learns from sent prompts.
pub struct Predictor {
    pub(crate) model: Model,
    pub(crate) query: QueryState,
    pub(crate) spell: Option<Arc<dyn SpellChecker>>,
    path: Option<PathBuf>,
    changed: bool,
}

impl Predictor {
    /// `path` is the file the model is kept in; `None` keeps everything in
    /// memory. A missing file is an empty model, and so is a corrupt one, which
    /// is logged. Fails when the file cannot be read.
    pub fn open(
        path: Option<PathBuf>,
        spell: Option<Arc<dyn SpellChecker>>,
    ) -> anyhow::Result<Self> {
        let web = web::web_prior()?;
        let empty = || Model::new(Params::default(), web);
        let model = match path.as_deref().map(|path| (path, std::fs::read(path))) {
            None => empty(),
            Some((path, Ok(bytes))) => snapshot::decode(&bytes, Params::default(), web)
                .unwrap_or_else(|error| {
                    log::warn!("discarding the corrupt model {}: {error:#}", path.display());
                    empty()
                }),
            Some((_, Err(error))) if error.kind() == std::io::ErrorKind::NotFound => empty(),
            Some((path, Err(error))) => {
                return Err(error).with_context(|| format!("read {}", path.display()));
            }
        };
        Ok(Self {
            model,
            query: QueryState::default(),
            spell,
            path,
            changed: false,
        })
    }

    /// Nothing has been learned yet.
    pub fn is_empty(&self) -> bool {
        self.model.is_empty()
    }

    /// Learn from one sent prompt.
    pub fn learn(&mut self, prompt: &str) {
        let prompt = apostrophes::normalize(prompt);
        self.model.learn(&prompt, &secrets::redact(&prompt));
        self.changed = true;
    }

    /// At most 5 suggestions for the cursor between `before` and `after`, best
    /// first.
    pub fn suggest(&mut self, before: &str, after: &str) -> Vec<Suggestion> {
        suggest::suggest(self, before, after)
    }

    /// [`Self::suggest`] with `spell` as the spell checker for this once, so
    /// that a caller can ask a slow one without holding this predictor.
    pub fn suggest_asking(
        &mut self,
        before: &str,
        after: &str,
        spell: Option<Arc<dyn SpellChecker>>,
    ) -> Vec<Suggestion> {
        let own = std::mem::replace(&mut self.spell, spell);
        let suggestions = suggest::suggest(self, before, after);
        self.spell = own;
        suggestions
    }

    /// Remove `word` from what was learned and never offer it again.
    pub fn forget(&mut self, word: &str) {
        let word = apostrophes::normalize(word.trim()).to_lowercase();
        if !word.is_empty() {
            self.model.forget(&word);
            self.changed = true;
        }
    }

    /// Forget everything learned, forgotten words included, and delete the
    /// file.
    pub fn clear(&mut self) -> anyhow::Result<()> {
        self.model = Model::new(Params::default(), self.model.web);
        self.query = QueryState::default();
        self.changed = false;
        let Some(path) = &self.path else {
            return Ok(());
        };
        match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).with_context(|| format!("delete {}", path.display()))
            }
            Ok(()) | Err(_) => Ok(()),
        }
    }

    /// Write the model to its file, if there is one and it changed.
    pub fn save(&mut self) -> anyhow::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if !self.changed {
            return Ok(());
        }
        self.model.prune_trigrams();
        write_atomic(path, &snapshot::encode(&self.model)?)?;
        self.changed = false;
        Ok(())
    }
}

/// Write `bytes` to a temporary file next to `target`, then rename it over the
/// target.
fn write_atomic(target: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(directory) = target.parent() {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("create {}", directory.display()))?;
    }
    let mut temporary = target.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let written = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, target)
    })();
    if let Err(error) = written {
        if let Err(cleanup) = std::fs::remove_file(&temporary) {
            log::warn!("could not delete {}: {cleanup}", temporary.display());
        }
        return Err(error).with_context(|| format!("write {}", target.display()));
    }
    Ok(())
}

// The caller moves it to a background thread.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<Predictor>();
};
