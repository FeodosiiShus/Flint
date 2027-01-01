//! Small helpers about the file a buffer is bound to.

use std::io;

use gpui::Context;
use language::{
    Buffer, DiskState, LineEnding,
    language_settings::{AllLanguageSettings, LineEndingSetting},
};
use settings::Settings as _;
use worktree::ExpectedFile;

/// What the file of the buffer has to look like on disk for a save to overwrite nothing unknown.
pub(crate) fn expected_file(buffer: &Buffer) -> Option<ExpectedFile> {
    let disk_state = buffer.file()?.disk_state();
    let has_conflict = buffer.has_conflict();
    let digest = buffer.saved_digest();
    match disk_state {
        DiskState::New | DiskState::Deleted => Some(ExpectedFile {
            digest,
            metadata: None,
            can_be_missing: true,
        }),
        // Saving a buffer that is known to conflict means that the user chose to overwrite the
        // version of the file that caused the conflict.
        DiskState::Present { mtime, size } => Some(ExpectedFile {
            digest,
            metadata: (has_conflict || digest.is_none()).then_some((mtime, size)),
            can_be_missing: has_conflict,
        }),
        DiskState::Historic { .. } => None,
    }
}

pub(crate) fn is_not_found_error(error: &anyhow::Error) -> bool {
    error
        .root_cause()
        .downcast_ref::<io::Error>()
        .is_some_and(|err| err.kind() == io::ErrorKind::NotFound)
}

pub(crate) fn apply_initial_line_ending(buffer: &mut Buffer, cx: &mut Context<Buffer>) {
    // Only applies for empty rope or a single line with no trailing newline.
    if buffer.max_point().row > 0 {
        return;
    }
    let location = buffer.file().map(|file| settings::SettingsLocation {
        worktree_id: file.worktree_id(cx),
        path: file.path().as_ref(),
    });
    let language = buffer.language().map(|l| l.name());
    let settings = AllLanguageSettings::get(location, cx).language(location, language.as_ref(), cx);
    let desired = match settings.line_ending {
        LineEndingSetting::Detect => return,
        LineEndingSetting::PreferLf | LineEndingSetting::EnforceLf => LineEnding::Unix,
        LineEndingSetting::PreferCrlf | LineEndingSetting::EnforceCrlf => LineEnding::Windows,
    };
    if buffer.line_ending() != desired {
        buffer.set_line_ending(desired, cx);
    }
}
