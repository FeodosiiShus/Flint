use serde::Deserialize;
use settings::{ModalWidthContent, RegisterSetting, Settings};

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, RegisterSetting)]
pub struct FileFinderSettings {
    pub file_icons: bool,
    pub modal_max_width: ModalWidthContent,
    pub skip_focus_for_active_in_search: bool,
    pub include_ignored: Option<bool>,
}

impl Settings for FileFinderSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let file_finder = content.file_finder.as_ref().expect("set in default.json");

        Self {
            file_icons: file_finder.file_icons.expect("set in default.json"),
            modal_max_width: file_finder.modal_max_width.expect("set in default.json"),
            skip_focus_for_active_in_search: file_finder
                .skip_focus_for_active_in_search
                .expect("set in default.json"),
            include_ignored: match file_finder.include_ignored.expect("set in default.json") {
                settings::IncludeIgnoredContent::All => Some(true),
                settings::IncludeIgnoredContent::Indexed => Some(false),
                settings::IncludeIgnoredContent::Smart => None,
            },
        }
    }
}
