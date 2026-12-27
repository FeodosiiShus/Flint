//! Notices when a reload takes away what the user typed, as when an agent writes a version of
//! the file that it read before the last save.

use super::*;
use edit_history::History;
use gpui::{AsyncApp, WeakEntity};
use std::{path::Path, sync::Arc, time::SystemTime};

/// Merging runs on the main thread.
const LARGEST_MERGE: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct OwnEdits {
    /// The text of the last reload. Until the first one it is the text the buffer began with.
    loaded: Option<Rope>,
    saved: Vec<Saved>,
    /// Whether the file was read again since the last save, which starts a new pair.
    reloaded_since_save: bool,
    /// The write of the newest save to the history.
    writing: Option<Write>,
    replaced: Option<ReplacedEdits>,
}

/// What the user typed between a read of the file and their last save before the next one. Each
/// outlives the reloads that keep its edits, so that a later write of an older version is
/// noticed.
#[derive(Clone)]
struct Saved {
    before_edits: Rope,
    text: Rope,
    at: Instant,
}

/// The user's text as it was before a reload replaced it, and what replaced it. A reload only
/// shares the ropes: comparing them is left to whoever takes this, off the main thread.
pub struct ReplacedEdits {
    /// Oldest first, never empty.
    saved: Vec<Saved>,
    theirs: Rope,
    line_ending: LineEnding,
}

/// The folders noted by [`note_user_restore`].
#[cfg(any(test, feature = "test-support"))]
pub fn noted_user_restores(cx: &App) -> Vec<PathBuf> {
    cx.try_global::<UserRestores>()
        .map(|restores| {
            restores
                .0
                .iter()
                .map(|(folder, _)| folder.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// The folders whose files the user just had put back, outside of any buffer.
#[derive(Default)]
struct UserRestores(Vec<(PathBuf, Instant)>);

impl gpui::Global for UserRestores {}

/// For a restore that the user asked for, such as of a checkpoint: it takes edits out of files
/// without a surprise.
pub fn note_user_restore(folder: PathBuf, cx: &mut App) {
    let now = cx.background_executor().now();
    cx.default_global::<UserRestores>().0.push((folder, now));
}

impl ReplacedEdits {
    /// `current` with the edits that it lost. Changes of the same or of neighbouring lines
    /// overlap: then the user's version of the whole file is the `Err`, and nothing is mixed.
    pub fn restored_into(&self, current: &str) -> Result<String, String> {
        let latest = self.users_version();
        // Merging runs on the main thread.
        if current.len() > LARGEST_MERGE || latest.len() > LARGEST_MERGE {
            return Err(latest);
        }
        let mut restored = current.to_string();
        for (base, ours) in self.pairs() {
            if !has_edits(&restored, &base, &ours, &latest) {
                restored = diffy::merge(&base, &ours, &restored).map_err(|_| latest.clone())?;
            }
        }
        Ok(restored)
    }

    /// The whole file as the user saved it last.
    pub fn users_version(&self) -> String {
        self.saved
            .last()
            .map_or_else(String::new, |saved| saved.text.to_string())
    }

    fn pairs(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.saved
            .iter()
            .map(|saved| (saved.before_edits.to_string(), saved.text.to_string()))
    }

    /// The line breaks that the user's version is saved with.
    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Whether `text` has the user's edits, apart from how it is laid out.
    pub fn are_kept_by(&self, text: &str) -> bool {
        let latest = self.users_version();
        self.pairs()
            .all(|(base, ours)| has_edits(text, &base, &ours, &latest))
    }
}

/// Every line that the edits from `base` to `ours` added is in `text`, and none that they
/// removed came back, as far as the user's `latest` version still says so: what they changed
/// back themselves is not missed. A merge would call a line that another program added next
/// to theirs a conflict.
fn has_edits(text: &str, base: &str, ours: &str, latest: &str) -> bool {
    let base = line_counts(base);
    let ours = line_counts(ours);
    let latest = line_counts(latest);
    let now = line_counts(text);
    let count = |lines: &HashMap<String, usize>, line| lines.get(line).copied().unwrap_or(0);
    ours.iter().all(|(line, &added)| {
        let still = added.min(count(&latest, line));
        still <= count(&base, line) || count(&now, line) >= still
    }) && base.iter().all(|(line, &before)| {
        let kept = count(&ours, line).max(count(&latest, line));
        kept >= before || count(&now, line) <= kept
    })
}

fn line_counts(text: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::default();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<String>();
        if !line.is_empty() {
            *counts.entry(line).or_insert(0) += 1;
        }
    }
    counts
}

impl ReplacedEdits {
    /// Whether the reload took the user's edits away.
    pub fn are_lost(&self) -> bool {
        !self.are_kept_by(&self.theirs.to_string())
    }
}

#[derive(Clone)]
struct Recorded(Arc<History>);

impl gpui::Global for Recorded {}

/// Keeps what is saved on disk from now on, so that it is still there after a restart.
pub fn set_edit_history(history: Arc<History>, cx: &mut App) {
    cx.set_global(Recorded(history));
}

pub fn edit_history(cx: &App) -> Option<Arc<History>> {
    cx.try_global::<Recorded>()
        .map(|recorded| recorded.0.clone())
}

type Write = Shared<Task<Result<(), String>>>;

/// The writes of the history that may still be running, of closed buffers too.
#[derive(Default)]
struct PendingWrites(Vec<Write>);

impl gpui::Global for PendingWrites {}

/// Ends when every save is in the history. Quitting waits for it.
pub fn edit_history_written(cx: &App) -> impl Future<Output = ()> + use<> {
    let pending = cx
        .try_global::<PendingWrites>()
        .map(|pending| pending.0.clone())
        .unwrap_or_default();
    async move {
        futures::future::join_all(pending).await;
    }
}

/// Why the last save could not be written to the history.
pub struct EditHistoryFailure(pub String);

impl gpui::Global for EditHistoryFailure {}

/// After a command of Flint's own that writes files: what it took out of a file under `folder`
/// is not offered back, also after a restart. Blocks.
pub fn forget_removed_versions(history: &History, folder: &Path) -> Result<()> {
    for path in history.paths()? {
        if !path.starts_with(folder) {
            continue;
        }
        let Ok(current) = std::fs::read_to_string(&path) else {
            continue;
        };
        let versions = history.versions(&path)?;
        let texts = versions
            .iter()
            .map(|version| version.texts())
            .collect::<Result<Vec<_>>>()?;
        if ReplacedEdits::from_versions(&texts, &current).is_some() {
            for version in versions {
                version.remove()?;
            }
        }
    }
    Ok(())
}

impl ReplacedEdits {
    /// What `current`, the file as it is on disk, lost of the versions that were saved.
    pub fn from_versions(versions: &[edit_history::Texts], current: &str) -> Option<Self> {
        let now = Instant::now();
        let mut current = current.to_string();
        let line_ending = LineEnding::detect(&current);
        LineEnding::normalize(&mut current);
        let replaced = Self {
            saved: versions
                .iter()
                .map(|texts| Saved {
                    before_edits: Rope::from(texts.before.as_str()),
                    text: Rope::from(texts.saved.as_str()),
                    at: now,
                })
                .collect(),
            theirs: Rope::from(current.as_str()),
            line_ending,
        };
        (!replaced.saved.is_empty() && replaced.are_lost()).then_some(replaced)
    }
}

impl Buffer {
    /// Writes the newest pair to the history, off the main thread. A private file stays in memory.
    fn record_newest_save(&mut self, cx: &mut App) {
        let Some(history) = edit_history(cx) else {
            return;
        };
        let Some(file) = self.file().and_then(|file| file.as_local()) else {
            return;
        };
        let Some(saved) = self.own_edits.saved.last().cloned() else {
            return;
        };
        if file.is_private() {
            return;
        }
        let path = file.abs_path(cx);
        let previous = self.own_edits.writing.take();
        let written = cx
            .background_executor()
            .spawn(async move {
                // In order, so that an older save never ends up as the newest version.
                if let Some(previous) = previous {
                    let _finished: Result<(), String> = previous.await;
                }
                let texts = edit_history::Texts {
                    before: saved.before_edits.to_string(),
                    saved: saved.text.to_string(),
                };
                if texts.before == texts.saved {
                    return Ok(());
                }
                history
                    .record(&path, &texts, SystemTime::now())
                    .map_err(|error| format!("{error:#}"))
            })
            .shared();
        self.own_edits.writing = Some(written.clone());
        let pending = &mut cx.default_global::<PendingWrites>().0;
        pending.retain(|write| write.peek().is_none());
        pending.push(written.clone());
        cx.spawn(async move |cx| {
            if let Err(error) = written.await {
                log::error!("writing the edit history: {error}");
                cx.update(|cx| cx.set_global(EditHistoryFailure(error)));
            }
        })
        .detach();
    }

    /// A reload waits for this, so that the version it replaces is in the history by then. A
    /// write that fails is reported and holds nothing up.
    pub(super) async fn save_written(this: &WeakEntity<Self>, cx: &mut AsyncApp) {
        let writing = this
            .read_with(cx, |this, _| this.own_edits.writing.clone())
            .ok()
            .flatten();
        if let Some(writing) = writing {
            let _reported_by_the_writer = writing.await;
        }
    }

    pub fn take_replaced_edits(&mut self) -> Option<ReplacedEdits> {
        self.own_edits.replaced.take()
    }

    /// For a change of the file that the user asked for, such as a checkout.
    pub fn forget_recent_edits(&mut self) {
        self.own_edits.saved.clear();
    }

    pub(super) fn note_save(&mut self, cx: &mut App) {
        let now = cx.background_executor().now();
        let text = self.as_rope().clone();
        let before_edits = self
            .own_edits
            .loaded
            .as_ref()
            .unwrap_or_else(|| self.text.base_text())
            .clone();
        let own = &mut self.own_edits;
        let reloaded = std::mem::take(&mut own.reloaded_since_save);
        match own.saved.last_mut() {
            Some(saved) if !reloaded => {
                saved.text = text;
                saved.at = now;
            }
            _ => own.saved.push(Saved {
                before_edits,
                text,
                at: now,
            }),
        }
        self.record_newest_save(cx);
    }

    pub(super) fn edits_at_risk(&self, cx: &App) -> Option<ReplacedEdits> {
        let saved = self
            .own_edits
            .saved
            .iter()
            .filter(|saved| !self.was_restored_since(saved.at, cx))
            .cloned()
            .collect::<Vec<_>>();
        (!saved.is_empty()).then(|| ReplacedEdits {
            saved,
            theirs: Rope::new(),
            line_ending: self.line_ending(),
        })
    }

    fn was_restored_since(&self, saved_at: Instant, cx: &App) -> bool {
        let Some(path) = self
            .file()
            .and_then(|file| file.as_local())
            .map(|file| file.abs_path(cx))
        else {
            return false;
        };
        cx.try_global::<UserRestores>().is_some_and(|restores| {
            restores
                .0
                .iter()
                .any(|(folder, at)| *at >= saved_at && path.starts_with(folder))
        })
    }

    /// Called once a reload has put the text of the disk into the buffer. With
    /// `has_typed_text` the buffer also has what was typed meanwhile, which is not on the disk.
    pub(super) fn finish_reload(&mut self, at_risk: Option<ReplacedEdits>, has_typed_text: bool) {
        if !has_typed_text {
            self.own_edits.loaded = Some(self.as_rope().clone());
        }
        self.own_edits.reloaded_since_save = true;
        if let Some(edits) = at_risk {
            self.own_edits.replaced = Some(ReplacedEdits {
                theirs: self.as_rope().clone(),
                ..edits
            });
        }
    }

    /// This method is called to signal that the buffer has been reloaded.
    pub fn did_reload(
        &mut self,
        version: clock::Global,
        line_ending: LineEnding,
        mtime: Option<MTime>,
        cx: &mut Context<Self>,
    ) {
        self.saved_version = version;
        self.has_unsaved_edits
            .set((self.saved_version.clone(), false));
        self.text.set_line_ending(line_ending);
        self.saved_mtime = mtime;
        cx.emit(BufferEvent::Reloaded);
        cx.notify();
    }
}
