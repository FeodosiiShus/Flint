use settings::{RegisterSetting, Settings, SettingsContent, WhichKeySettingsContent};

#[derive(Debug, Clone, Copy, RegisterSetting)]
pub struct WhichKeySettings {
    pub enabled: bool,
    pub delay_ms: u64,
}

impl Settings for WhichKeySettings {
    fn from_settings(content: &SettingsContent) -> Self {
        let which_key: &WhichKeySettingsContent =
            content.which_key.as_ref().expect("set in default.json");

        Self {
            enabled: which_key.enabled.expect("set in default.json"),
            delay_ms: which_key.delay_ms.expect("set in default.json"),
        }
    }
}
