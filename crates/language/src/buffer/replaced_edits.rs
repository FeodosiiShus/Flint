//! Notices when a reload takes away what the user typed, as when an agent writes a version of
//! the file that it read before the last save.

use super::*;

/// Edits older than this count as settled: a later write of the file may change them freely.
const RECENT: Duration = Duration::from_secs(10 * 60);
/// Merging runs on the main thread.
const LARGEST_FILE: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct OwnEdits {
    /// The text of the last reload. Until the first one it is the text the buffer began with.
    loaded: Option<Rope>,
    saved: Option<Saved>,
    replaced: Option<ReplacedEdits>,
}

/// What the user last saved. It outlives a reload that keeps their edits, so that a later write
/// of an older version is still noticed.
struct Saved {
    before_edits: Rope,
    text: Rope,
    at: Instant,
}

/// The user's text as it was before a reload replaced it, and what replaced it. A reload only
/// shares the ropes: comparing them is left to whoever takes this, off the main thread.
pub struct ReplacedEdits {
    base: Rope,
    ours: Rope,
    theirs: Rope,
}

impl ReplacedEdits {
    /// `current` with the edits that it lost. It is an `Err` where both changed the same lines,
    /// with both versions between conflict markers.
    pub fn restored_into(&self, current: &str) -> Result<String, String> {
        // Changes of neighbouring lines conflict line by line, and often not word by word.
        let (base, ours) = (self.base.to_string(), self.ours.to_string());
        diffy::merge(&base, &ours, current).or_else(|conflicted| {
            diffy::merge(
                &one_token_a_line(&base),
                &one_token_a_line(&ours),
                &one_token_a_line(current),
            )
            .map(|merged| from_token_lines(&merged))
            .map_err(|_| conflicted)
        })
    }

    /// Whether `text` has the user's edits, apart from how it is laid out: every line that they
    /// added is there, and none that they removed came back. A merge would call a line that
    /// another program added next to theirs a conflict.
    pub fn are_kept_by(&self, text: &str) -> bool {
        let base = line_counts(&self.base.to_string());
        let ours = line_counts(&self.ours.to_string());
        let now = line_counts(text);
        let count = |lines: &HashMap<String, usize>, line| lines.get(line).copied().unwrap_or(0);
        ours.iter()
            .all(|(line, &added)| added <= count(&base, line) || count(&now, line) >= added)
            && base.iter().all(|(line, &before)| {
                let kept = count(&ours, line);
                kept >= before || count(&now, line) <= kept
            })
    }
}

/// Words and single other characters, each on a line of its own. A line break is written as an
/// empty line, which keeps it apart from the end of a line.
fn one_token_a_line(text: &str) -> String {
    let mut lines = String::new();
    let mut in_word = false;
    for character in text.chars() {
        let is_word = character.is_alphanumeric() || character == '_';
        if !(in_word && is_word) && !lines.is_empty() {
            lines.push('\n');
        }
        if character != '\n' {
            lines.push(character);
        }
        in_word = is_word;
    }
    lines.push('\n');
    lines
}

fn from_token_lines(lines: &str) -> String {
    lines
        .split_terminator('\n')
        .map(|token| if token.is_empty() { "\n" } else { token })
        .collect()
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

impl Buffer {
    pub fn take_replaced_edits(&mut self) -> Option<ReplacedEdits> {
        self.own_edits.replaced.take()
    }

    /// For a change of the file that the user asked for, such as a checkout.
    pub fn forget_recent_edits(&mut self) {
        self.own_edits.saved = None;
    }

    pub(super) fn note_save(&mut self, cx: &App) {
        let before_edits = self
            .own_edits
            .loaded
            .as_ref()
            .unwrap_or_else(|| self.text.base_text())
            .clone();
        self.own_edits.saved = Some(Saved {
            before_edits,
            text: self.as_rope().clone(),
            at: cx.background_executor().now(),
        });
    }

    pub(super) fn edits_at_risk(&self, cx: &App) -> Option<ReplacedEdits> {
        let saved = self.own_edits.saved.as_ref()?;
        let is_recent = cx.background_executor().now() - saved.at < RECENT;
        let is_small = saved.before_edits.len() <= LARGEST_FILE && saved.text.len() <= LARGEST_FILE;
        (is_recent && is_small).then(|| ReplacedEdits {
            base: saved.before_edits.clone(),
            ours: saved.text.clone(),
            theirs: Rope::new(),
        })
    }

    /// Called once a reload has put the text of the disk into the buffer.
    pub(super) fn finish_reload(&mut self, at_risk: Option<ReplacedEdits>) {
        self.own_edits.loaded = Some(self.as_rope().clone());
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

/// Temporary: the old logic knew of no such restore.
pub fn note_user_restore(_folder: std::path::PathBuf, _cx: &mut App) {}

/// Temporary.
#[cfg(any(test, feature = "test-support"))]
pub fn noted_user_restores(_cx: &App) -> Vec<std::path::PathBuf> {
    Vec::new()
}
