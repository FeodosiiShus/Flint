//! Notices when a reload takes away what the user typed, as when an agent writes a version of
//! the file that it read before the last save.

use super::*;
use edit_history::History;
use gpui::{AsyncApp, TaskExt as _, WeakEntity};
use std::{path::Path, sync::Arc, time::SystemTime};
use util::{
    paths::{PathMatcher, PathStyle},
    rel_path::RelPath,
};

/// Edits older than this count as settled: a later write of the file may change them freely.
const RECENT: Duration = Duration::from_secs(10 * 60);
/// Merging runs on the main thread.
const LARGEST_FILE: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct OwnEdits {
    /// The text of the last reload. Until the first one it is the text the buffer began with.
    loaded: Option<Rope>,
    saved: Vec<Saved>,
    /// Whether the file was read again since the last save, which starts a new pair.
    reloaded_since_save: bool,
    /// The newest write of the history.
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

/// Comparing more of them would cost more than the oldest is worth.
const MOST_PAIRS: usize = 8;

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
    /// All that `buffer` has and the file, as it was read last, does not.
    pub fn unsaved(buffer: &Buffer, now: Instant) -> Self {
        let before_edits = buffer
            .own_edits
            .loaded
            .as_ref()
            .unwrap_or_else(|| buffer.text.base_text())
            .clone();
        Self {
            saved: vec![Saved {
                before_edits,
                text: buffer.as_rope().clone(),
                at: now,
            }],
            theirs: Rope::new(),
            line_ending: buffer.line_ending(),
        }
    }

    /// `current` with the edits that it lost. Changes of the same or of neighbouring lines
    /// overlap: then the user's version of the whole file is the `Err`, and nothing is mixed.
    pub fn restored_into(&self, current: &str) -> Result<String, String> {
        let latest = self.users_version();
        let mut restored = current.to_string();
        for (base, ours) in self.still_wanted(&latest) {
            if !has_edits(&restored, &base, &ours) {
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

    /// The pairs whose edits the user's last version still has: what they took back themselves
    /// is not missed.
    fn still_wanted<'a>(&'a self, latest: &'a str) -> impl Iterator<Item = (String, String)> + 'a {
        self.saved.iter().filter_map(move |saved| {
            let base = saved.before_edits.to_string();
            let ours = saved.text.to_string();
            has_edits(latest, &base, &ours).then_some((base, ours))
        })
    }

    /// The line breaks that the user's version is saved with.
    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Whether `text` has the user's edits, apart from how it is laid out.
    pub fn are_kept_by(&self, text: &str) -> bool {
        self.still_wanted(&self.users_version())
            .all(|(base, ours)| has_edits(text, &base, &ours))
    }
}

/// Every line that the edits from `base` to `ours` added is in `text`, and none that they
/// removed came back. A merge would call a line that another program added next to theirs a
/// conflict.
fn has_edits(text: &str, base: &str, ours: &str) -> bool {
    let base = line_counts(base);
    let ours = line_counts(ours);
    let now = line_counts(text);
    let count = |lines: &HashMap<String, usize>, line| lines.get(line).copied().unwrap_or(0);
    ours.iter()
        .all(|(line, &added)| added <= count(&base, line) || count(&now, line) >= added)
        && base.iter().all(|(line, &before)| {
            let kept = count(&ours, line);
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

/// Changes whenever a history starts, for its settings to be applied to it.
pub struct HistoryStarted;

impl gpui::Global for HistoryStarted {}

#[derive(Clone)]
struct Recorded(Arc<History>);

impl gpui::Global for Recorded {}

/// Keeps what is saved on disk from now on, so that it is still there after a restart.
pub fn set_edit_history(history: Arc<History>, cx: &mut App) {
    cx.set_global(Recorded(history.clone()));
    cx.set_global(HistoryStarted);
    // What grew too old while Flint was closed goes now, not at the next save.
    cx.background_spawn(async move { history.prune(SystemTime::now()) })
        .detach_and_log_err(cx);
}

pub fn edit_history(cx: &App) -> Option<Arc<History>> {
    cx.try_global::<Recorded>()
        .map(|recorded| recorded.0.clone())
}

/// The `private_files` of the user. A worktree of a single file doesn't match them itself.
struct NeverRecorded(PathMatcher);

impl gpui::Global for NeverRecorded {}

pub fn never_record_in_history(private_files: PathMatcher, cx: &mut App) {
    cx.set_global(NeverRecorded(private_files));
}

fn is_matched(matcher: &PathMatcher, path: &Path) -> bool {
    path.ancestors().any(|ancestor| {
        let relative = ancestor
            .components()
            .filter(|component| matches!(component, std::path::Component::Normal(_)))
            .collect::<std::path::PathBuf>();
        RelPath::new(&relative, PathStyle::local()).is_ok_and(|path| matcher.is_match(&*path))
    })
}

/// Ends with why it failed, if it did.
type Write = Shared<Task<Option<String>>>;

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

/// What to tell the user when the history could not be written or removed.
pub struct EditHistoryFailure(pub String);

impl gpui::Global for EditHistoryFailure {}

impl Buffer {
    /// Writes the newest pair to the history. A private file stays in memory.
    fn record_newest_save(&mut self, cx: &mut App) {
        let Some(saved) = self.own_edits.saved.last().cloned() else {
            return;
        };
        self.write_history(cx, move |history, path| {
            let texts = edit_history::Texts {
                before: saved.before_edits.to_string(),
                saved: saved.text.to_string(),
            };
            history.record(path, &texts, SystemTime::now())
        });
    }

    /// What another program wrote over stays in the history when it runs out of room.
    fn keep_overwritten_version(&mut self, cx: &mut App) {
        let Some(saved_at) = self.own_edits.saved.last().map(|saved| saved.at) else {
            return;
        };
        if self.was_restored_since(saved_at, cx) {
            return;
        }
        let now = self.as_rope().clone();
        self.write_history(cx, move |history, path| {
            history.mark_newest_overwritten(path, |texts| {
                !has_edits(&now.to_string(), &texts.before, &texts.saved)
            })
        });
    }

    /// Runs `write` off the main thread, after the writes that were started before it.
    fn write_history(
        &mut self,
        cx: &mut App,
        write: impl FnOnce(&History, &Path) -> Result<()> + Send + 'static,
    ) {
        let Some(history) = edit_history(cx) else {
            return;
        };
        let Some(file) = self.file().and_then(|file| file.as_local()) else {
            return;
        };
        if file.is_private() {
            return;
        }
        let path = file.abs_path(cx);
        let never = cx
            .try_global::<NeverRecorded>()
            .map(|never| never.0.clone());
        let previous = self.own_edits.writing.take();
        let written = cx
            .background_executor()
            .spawn(async move {
                // In order, so that an older save never ends up as the newest version.
                if let Some(previous) = previous {
                    previous.await;
                }
                // A link may lead to a private file.
                let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if never.is_some_and(|never| is_matched(&never, &path) || is_matched(&never, &real))
                {
                    return None;
                }
                write(&history, &path)
                    .err()
                    .map(|error| format!("{error:#}"))
            })
            .shared();
        self.own_edits.writing = Some(written.clone());
        let pending = &mut cx.default_global::<PendingWrites>().0;
        pending.retain(|write| write.peek().is_none());
        pending.push(written.clone());
        cx.spawn(async move |cx| {
            if let Some(error) = written.await {
                log::error!("writing the edit history: {error}");
                cx.update(|cx| {
                    let message =
                        format!("The file is saved, but its edit history is not: {error}");
                    cx.set_global(EditHistoryFailure(message));
                });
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
            writing.await;
        }
    }

    pub fn take_replaced_edits(&mut self) -> Option<ReplacedEdits> {
        self.own_edits.replaced.take()
    }

    /// For a change of the file that the user asked for, such as a checkout.
    pub fn forget_recent_edits(&mut self) {
        self.own_edits.saved.clear();
    }

    pub fn accept_unchanged_text(&mut self, digest: ContentDigest, cx: &mut Context<Self>) {
        let was_dirty = self.is_dirty();
        let mtime = self
            .file
            .as_ref()
            .and_then(|file| file.disk_state().mtime());
        let text = self.as_rope().clone();
        self.own_edits.loaded = Some(text);
        self.own_edits.reloaded_since_save = true;
        self.has_conflict = false;
        let version = self.version();
        self.saved_version = version;
        self.has_unsaved_edits
            .set((self.saved_version.clone(), false));
        self.saved_digest = Some(digest);
        self.saved_mtime = mtime;
        self.was_changed();
        self.non_text_state_update_count += 1;
        if was_dirty != self.is_dirty() {
            cx.emit(BufferEvent::DirtyChanged);
        }
        cx.notify();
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
        own.saved.retain(|saved| now - saved.at < RECENT);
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
        if own.saved.len() > MOST_PAIRS {
            own.saved.remove(0);
        }
        self.record_newest_save(cx);
    }

    pub(super) fn edits_at_risk(&self, cx: &App) -> Option<ReplacedEdits> {
        let now = cx.background_executor().now();
        let saved = self
            .own_edits
            .saved
            .iter()
            .filter(|saved| {
                now - saved.at < RECENT
                    && saved.before_edits.len() <= LARGEST_FILE
                    && saved.text.len() <= LARGEST_FILE
                    && !self.was_restored_since(saved.at, cx)
            })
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
    pub(super) fn finish_reload(
        &mut self,
        at_risk: Option<ReplacedEdits>,
        has_typed_text: bool,
        cx: &mut App,
    ) {
        self.keep_overwritten_version(cx);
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
