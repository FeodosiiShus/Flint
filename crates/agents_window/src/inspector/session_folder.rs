//! The session this panel belongs to, and the folder it works in.

use super::*;

/// The session and the folder whose files the panel shows.
pub(super) struct SessionFolder {
    pub(crate) directory: PathBuf,
    pub(crate) thread: Entity<AgentThread>,
    pub(crate) fs: Arc<dyn Fs>,
    pub(crate) language_registry: Option<Arc<LanguageRegistry>>,
}

/// What a panel is opened for: its session and how to reach its files.
pub(crate) struct SessionSpec {
    pub(crate) directory: PathBuf,
    pub(crate) thread: Entity<AgentThread>,
    pub(crate) fs: Arc<dyn Fs>,
    pub(crate) language_registry: Option<Arc<LanguageRegistry>>,
}

impl SessionFolder {
    pub(crate) fn from_spec(spec: SessionSpec) -> Self {
        Self {
            directory: spec.directory,
            thread: spec.thread,
            fs: spec.fs,
            language_registry: spec.language_registry,
        }
    }
}
