use super::*;

pub(super) fn auto_save_section() -> [SettingsPageItem; 5] {
    [
        SettingsPageItem::SectionHeader("Auto Save"),
        auto_save_mode(),
        SettingsPageItem::SettingItem(SettingItem {
            title: "Save When Idle",
            description: "Save edited buffers once nothing has been typed or clicked for the idle delay, whatever the auto save mode.",
            field: Box::new(SettingField {
                json_path: Some("autosave_when_idle.enabled"),
                pick: |settings_content| {
                    settings_content
                        .workspace
                        .autosave_when_idle
                        .as_ref()
                        .and_then(|idle| idle.enabled.as_ref())
                },
                write: |settings_content, value, _| {
                    settings_content
                        .workspace
                        .autosave_when_idle
                        .get_or_insert_default()
                        .enabled = value;
                },
            }),
            metadata: None,
            files: USER,
        }),
        SettingsPageItem::SettingItem(SettingItem {
            title: "Idle Delay (seconds)",
            description: "How many seconds without input count as idle, from 1 to 300.",
            field: Box::new(SettingField {
                json_path: Some("autosave_when_idle.seconds"),
                pick: |settings_content| {
                    settings_content
                        .workspace
                        .autosave_when_idle
                        .as_ref()
                        .and_then(|idle| idle.seconds.as_ref())
                },
                write: |settings_content, value, _| {
                    settings_content
                        .workspace
                        .autosave_when_idle
                        .get_or_insert_default()
                        .seconds = value;
                },
            }),
            metadata: None,
            files: USER,
        }),
        SettingsPageItem::SettingItem(SettingItem {
            title: "Keep File History",
            description: "Keep copies of what you save for 5 days, and the newest one of each file for longer. Switching this off removes the copies.",
            field: Box::new(SettingField {
                json_path: Some("keep_file_history"),
                pick: |settings_content| settings_content.keep_file_history.as_ref(),
                write: |settings_content, value, _| {
                    settings_content.keep_file_history = value;
                },
            }),
            metadata: None,
            files: USER,
        }),
    ]
}

fn auto_save_mode() -> SettingsPageItem {
    SettingsPageItem::DynamicItem(DynamicItem {
        discriminant: SettingItem {
            files: USER,
            title: "Auto Save Mode",
            description: "When to auto save buffer changes.",
            field: Box::new(SettingField {
                json_path: Some("autosave$"),
                pick: |settings_content| {
                    Some(
                        &dynamic_variants::<settings::AutosaveSetting>()
                            [settings_content.workspace.autosave.as_ref()?.discriminant() as usize],
                    )
                },
                write: |settings_content, value, _| {
                    let Some(value) = value else {
                        settings_content.workspace.autosave = None;
                        return;
                    };
                    let settings_value = settings_content
                        .workspace
                        .autosave
                        .get_or_insert_with(|| settings::AutosaveSetting::Off);
                    *settings_value = match value {
                        settings::AutosaveSettingDiscriminants::Off => {
                            settings::AutosaveSetting::Off
                        }
                        settings::AutosaveSettingDiscriminants::AfterDelay => {
                            let milliseconds = match settings_value {
                                settings::AutosaveSetting::AfterDelay { milliseconds } => {
                                    *milliseconds
                                }
                                _ => settings::DelayMs(1000),
                            };
                            settings::AutosaveSetting::AfterDelay { milliseconds }
                        }
                        settings::AutosaveSettingDiscriminants::OnFocusChange => {
                            settings::AutosaveSetting::OnFocusChange
                        }
                        settings::AutosaveSettingDiscriminants::OnWindowChange => {
                            settings::AutosaveSetting::OnWindowChange
                        }
                    };
                },
            }),
            metadata: None,
        },
        pick_discriminant: |settings_content| {
            Some(settings_content.workspace.autosave.as_ref()?.discriminant() as usize)
        },
        fields: dynamic_variants::<settings::AutosaveSetting>()
            .into_iter()
            .map(|variant| match variant {
                settings::AutosaveSettingDiscriminants::Off => vec![],
                settings::AutosaveSettingDiscriminants::AfterDelay => vec![SettingItem {
                    files: USER,
                    title: "Delay (milliseconds)",
                    description: "Save after inactivity period (in milliseconds).",
                    field: Box::new(SettingField {
                        json_path: Some("autosave.after_delay.milliseconds"),
                        pick: |settings_content| match settings_content.workspace.autosave.as_ref()
                        {
                            Some(settings::AutosaveSetting::AfterDelay { milliseconds }) => {
                                Some(milliseconds)
                            }
                            _ => None,
                        },
                        write: |settings_content, value, _| {
                            let Some(value) = value else {
                                settings_content.workspace.autosave = None;
                                return;
                            };
                            match settings_content.workspace.autosave.as_mut() {
                                Some(settings::AutosaveSetting::AfterDelay { milliseconds }) => {
                                    *milliseconds = value
                                }
                                _ => return,
                            }
                        },
                    }),
                    metadata: None,
                }],
                settings::AutosaveSettingDiscriminants::OnFocusChange => vec![],
                settings::AutosaveSettingDiscriminants::OnWindowChange => vec![],
            })
            .collect(),
    })
}
