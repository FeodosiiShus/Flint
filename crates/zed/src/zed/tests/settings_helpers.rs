use super::*;

pub(super) fn enable_project_panel_auto_reveal(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .project_panel
                    .get_or_insert_default()
                    .auto_reveal_entries = Some(true);
            });
        });
    });
}

// Flint's default `autosave` saves a dirty item when it is closed instead of asking, so the
// tests of the save prompt turn it off.
pub(super) fn disable_autosave(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.workspace.autosave = Some(settings::AutosaveSetting::Off);
            });
        });
    });
}
