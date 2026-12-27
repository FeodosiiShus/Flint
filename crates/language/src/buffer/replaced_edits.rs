//! Notices when a reload takes away what the user typed, as when an agent writes a version of
//! the file that it read before the last save.

use super::*;

/// Edits older than this count as settled: a later write of the file may change them freely.
const RECENT: Duration = Duration::from_secs(10 * 60);
/// Merging runs on the main thread.
const LARGEST_FILE: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct OwnEdits {
    /// The version that was last read from the disk. What came after it was typed here.
    loaded: clock::Global,
    saved_at: Option<Instant>,
    replaced: Option<ReplacedEdits>,
}

/// The user's text as it was before a reload replaced it.
pub struct ReplacedEdits {
    base: String,
    ours: String,
}

impl ReplacedEdits {
    /// `current` with the edits that it lost. It is an `Err` where both changed the same lines,
    /// with both versions between conflict markers.
    pub fn restored_into(&self, current: &str) -> Result<String, String> {
        diffy::merge(&self.base, &self.ours, current)
    }

    /// Whether `text` has the user's edits, apart from how it is laid out.
    pub fn are_kept_by(&self, text: &str) -> bool {
        let without_whitespace = |text: &str| text.split_whitespace().collect::<String>();
        self.restored_into(text)
            .is_ok_and(|restored| without_whitespace(&restored) == without_whitespace(text))
    }
}

impl Buffer {
    pub fn take_replaced_edits(&mut self) -> Option<ReplacedEdits> {
        self.own_edits.replaced.take()
    }

    /// For a change of the file that the user asked for, such as a checkout.
    pub fn forget_recent_edits(&mut self) {
        self.own_edits.saved_at = None;
    }

    pub(super) fn note_save(&mut self, cx: &App) {
        self.own_edits.saved_at = Some(cx.background_executor().now());
    }

    pub(super) fn edits_at_risk(&self, cx: &App) -> Option<ReplacedEdits> {
        let saved_at = self.own_edits.saved_at?;
        let is_recent = cx.background_executor().now() - saved_at < RECENT;
        if !is_recent || self.len() > LARGEST_FILE {
            return None;
        }
        let base = self.text.rope_for_version(&self.own_edits.loaded);
        let ours = self.as_rope();
        (base.len() <= LARGEST_FILE).then(|| ReplacedEdits {
            base: base.to_string(),
            ours: ours.to_string(),
        })
    }

    /// Called once a reload has put the text of the disk into the buffer.
    pub(super) fn finish_reload(&mut self, at_risk: Option<ReplacedEdits>) {
        self.own_edits.loaded = self.version();
        if let Some(edits) = at_risk
            && edits.ours != edits.base
            && !edits.are_kept_by(&self.text())
        {
            self.own_edits.replaced = Some(edits);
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
