use language::{Buffer, DiskState};

#[derive(Clone, Copy, Debug)]
pub struct SaveOptions {
    pub format: bool,
    pub force_format: bool,
    pub autosave: bool,
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self {
            format: true,
            force_format: false,
            autosave: false,
        }
    }
}

impl SaveOptions {
    /// Whether a save of several buffers writes this one. It needs a file, and an autosave
    /// must not create a file again that was deleted on disk.
    pub fn may_write(&self, buffer: &Buffer) -> bool {
        buffer
            .file()
            .is_some_and(|file| !self.autosave || file.disk_state() != DiskState::Deleted)
    }
}
