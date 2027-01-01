use gpui::App;
use settings::{SettingsStore, ShowIndentGuides};

pub(in crate::inspector) struct TreeSettings {
    changed_only: bool,
    auto_fold_dirs: bool,
    auto_reveal_entries: bool,
    show_indent_guides: bool,
}

impl TreeSettings {
    pub(in crate::inspector) fn is_changed_only(&self) -> bool {
        self.changed_only
    }

    pub(in crate::inspector) fn auto_fold_dirs(&self) -> bool {
        self.auto_fold_dirs
    }

    pub(in crate::inspector) fn auto_reveal_entries(&self) -> bool {
        self.auto_reveal_entries
    }

    pub(in crate::inspector) fn show_indent_guides(&self) -> bool {
        self.show_indent_guides
    }

    pub(in crate::inspector) fn new() -> Self {
        Self {
            changed_only: false,
            auto_fold_dirs: true,
            auto_reveal_entries: false,
            show_indent_guides: false,
        }
    }

    pub(in crate::inspector) fn sync_settings(&mut self, cx: &App) -> bool {
        let Some(store) = cx.try_global::<SettingsStore>() else {
            return false;
        };
        let project_panel = store.merged_settings().project_panel.as_ref();
        let auto_fold_dirs = project_panel
            .and_then(|panel| panel.auto_fold_dirs)
            .unwrap_or(true);
        let auto_reveal_entries = project_panel
            .and_then(|panel| panel.auto_reveal_entries)
            .unwrap_or(false);
        let show_indent_guides = project_panel
            .and_then(|panel| panel.indent_guides.as_ref())
            .and_then(|guides| guides.show)
            .is_some_and(|show| show == ShowIndentGuides::Always);
        let changed = self.auto_fold_dirs != auto_fold_dirs
            || self.auto_reveal_entries != auto_reveal_entries
            || self.show_indent_guides != show_indent_guides;
        self.auto_fold_dirs = auto_fold_dirs;
        self.auto_reveal_entries = auto_reveal_entries;
        self.show_indent_guides = show_indent_guides;
        changed
    }

    pub(in crate::inspector) fn toggle_changed_only(&mut self) {
        self.changed_only = !self.changed_only;
    }

    pub(in crate::inspector) fn clear_changed_only_unless(&mut self, keep: bool) -> bool {
        if keep || !self.changed_only {
            return false;
        }
        self.changed_only = false;
        true
    }
}
