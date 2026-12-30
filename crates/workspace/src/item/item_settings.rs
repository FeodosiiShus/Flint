use settings::{
    ActivateOnClose, ClosePosition, RegisterSetting, Settings, ShowCloseButton, ShowDiagnostics,
};

#[derive(RegisterSetting)]
pub struct ItemSettings {
    pub git_status: bool,
    pub close_position: ClosePosition,
    pub activate_on_close: ActivateOnClose,
    pub file_icons: bool,
    pub file_colors: bool,
    pub show_diagnostics: ShowDiagnostics,
    pub show_close_button: ShowCloseButton,
}

#[derive(RegisterSetting)]
pub struct PreviewTabsSettings {
    pub enabled: bool,
    pub enable_preview_from_project_panel: bool,
    pub enable_preview_from_file_finder: bool,
    pub enable_preview_from_multibuffer: bool,
    pub enable_preview_multibuffer_from_code_navigation: bool,
    pub enable_preview_file_from_code_navigation: bool,
    pub enable_keep_preview_on_code_navigation: bool,
}

impl Settings for ItemSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let tabs = content.tabs.as_ref().expect("set in default.json");
        Self {
            git_status: tabs.git_status.expect("set in default.json")
                && content
                    .git
                    .as_ref()
                    .expect("set in default.json")
                    .enabled
                    .expect("set in default.json")
                    .is_git_status_enabled(),
            close_position: tabs.close_position.expect("set in default.json"),
            activate_on_close: tabs.activate_on_close.expect("set in default.json"),
            file_icons: tabs.file_icons.expect("set in default.json"),
            file_colors: tabs.file_colors.expect("set in default.json"),
            show_diagnostics: tabs.show_diagnostics.expect("set in default.json"),
            show_close_button: tabs.show_close_button.expect("set in default.json"),
        }
    }
}

impl Settings for PreviewTabsSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let preview_tabs = content.preview_tabs.as_ref().expect("set in default.json");
        Self {
            enabled: preview_tabs.enabled.expect("set in default.json"),
            enable_preview_from_project_panel: preview_tabs
                .enable_preview_from_project_panel
                .expect("set in default.json"),
            enable_preview_from_file_finder: preview_tabs
                .enable_preview_from_file_finder
                .expect("set in default.json"),
            enable_preview_from_multibuffer: preview_tabs
                .enable_preview_from_multibuffer
                .expect("set in default.json"),
            enable_preview_multibuffer_from_code_navigation: preview_tabs
                .enable_preview_multibuffer_from_code_navigation
                .expect("set in default.json"),
            enable_preview_file_from_code_navigation: preview_tabs
                .enable_preview_file_from_code_navigation
                .expect("set in default.json"),
            enable_keep_preview_on_code_navigation: preview_tabs
                .enable_keep_preview_on_code_navigation
                .expect("set in default.json"),
        }
    }
}
