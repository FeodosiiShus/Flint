use crate::{SettingField, SettingItem, SettingsPageItem, USER};

pub(super) fn agents_window_section() -> [SettingsPageItem; 4] {
    [
        SettingsPageItem::SectionHeader("Agents Window"),
        SettingsPageItem::SettingItem(SettingItem {
            title: "Notifications",
            description: "Show a system notification when an agent you are not looking at finishes, fails or waits for an answer.",
            field: Box::new(SettingField {
                json_path: Some("agents_window_notifications"),
                pick: |settings_content| {
                    settings_content
                        .workspace
                        .agents_window_notifications
                        .as_ref()
                },
                write: |settings_content, value, _| {
                    settings_content.workspace.agents_window_notifications = value;
                },
            }),
            metadata: None,
            files: USER,
        }),
        SettingsPageItem::SettingItem(SettingItem {
            title: "Predictive Typing",
            description: "Offer the rest of a word and the next words in the prompt fields. Learned from the prompts you send and kept on this computer.",
            field: Box::new(SettingField {
                json_path: Some("agents_window_predictive_typing"),
                pick: |settings_content| {
                    settings_content
                        .workspace
                        .agents_window_predictive_typing
                        .as_ref()
                },
                write: |settings_content, value, _| {
                    settings_content.workspace.agents_window_predictive_typing = value;
                },
            }),
            metadata: None,
            files: USER,
        }),
        SettingsPageItem::SettingItem(SettingItem {
            title: "Link Preview",
            description: "Show where a web link of a conversation leads when you click it. The click fetches the page.",
            field: Box::new(SettingField {
                json_path: Some("agents_window_link_preview"),
                pick: |settings_content| {
                    settings_content
                        .workspace
                        .agents_window_link_preview
                        .as_ref()
                },
                write: |settings_content, value, _| {
                    settings_content.workspace.agents_window_link_preview = value;
                },
            }),
            metadata: None,
            files: USER,
        }),
    ]
}
