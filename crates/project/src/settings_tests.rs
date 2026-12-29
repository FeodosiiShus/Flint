use std::time::Duration;

use gpui::{TestAppContext, UpdateGlobal as _};
use settings::{DelayMs, Settings as _, SettingsStore};

use crate::project_settings::ProjectSettings;

#[gpui::test]
fn disabling_git_wins_over_the_status_and_diff_switches(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
    });
    for (disable_git, enable_status, enable_diff, status, diff) in [
        (Some(true), Some(true), Some(true), false, false),
        (Some(false), Some(false), None, false, true),
        (None, None, Some(false), true, false),
    ] {
        cx.update(|cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.git.get_or_insert_default().enabled =
                        Some(settings::GitEnabledSettings {
                            disable_git,
                            enable_status,
                            enable_diff,
                        });
                });
            });
            let enabled = &ProjectSettings::get_global(cx).git.enabled;
            assert_eq!(
                (enabled.status, enabled.diff),
                (status, diff),
                "disable_git: {disable_git:?}"
            );
        });
    }
}

#[gpui::test]
fn a_zero_inline_blame_delay_means_no_delay(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
    });
    for (delay, expected) in [(0, None), (250, Some(Duration::from_millis(250)))] {
        cx.update(|cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings
                        .git
                        .get_or_insert_default()
                        .inline_blame
                        .get_or_insert_default()
                        .delay_ms = Some(DelayMs(delay));
                });
            });
            let git = &ProjectSettings::get_global(cx).git;
            assert_eq!(git.inline_blame_delay(), expected);
        });
    }
}
