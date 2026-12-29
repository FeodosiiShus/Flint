use std::sync::Arc;

use settings::{
    IconThemeName, IconThemeSelection as SettingsIconThemeSelection, SettingsContent,
    ThemeAppearanceMode, ThemeName, ThemeSelection as SettingsThemeSelection,
};
use theme::Appearance;

use crate::{
    IconThemeSelection, ThemeSelection, appearance_to_mode, default_theme, set_icon_theme,
    set_mode, set_theme,
};

fn dynamic_selection(mode: ThemeAppearanceMode) -> ThemeSelection {
    ThemeSelection::Dynamic {
        mode,
        light: ThemeName(Arc::from("Light Theme")),
        dark: ThemeName(Arc::from("Dark Theme")),
    }
}

fn dynamic_icon_selection(mode: ThemeAppearanceMode) -> IconThemeSelection {
    IconThemeSelection::Dynamic {
        mode,
        light: IconThemeName(Arc::from("Light Icons")),
        dark: IconThemeName(Arc::from("Dark Icons")),
    }
}

fn dynamic_theme(mode: ThemeAppearanceMode) -> SettingsThemeSelection {
    SettingsThemeSelection::Dynamic {
        mode,
        light: ThemeName(Arc::from("Light")),
        dark: ThemeName(Arc::from("Dark")),
    }
}

#[test]
fn a_selection_resolves_to_the_theme_of_its_mode_or_of_the_system() {
    for (mode, for_light_system, for_dark_system) in [
        (ThemeAppearanceMode::Light, "Light", "Light"),
        (ThemeAppearanceMode::Dark, "Dark", "Dark"),
        (ThemeAppearanceMode::System, "Light", "Dark"),
    ] {
        assert_eq!(dynamic_selection(mode).mode(), Some(mode));
        assert_eq!(dynamic_icon_selection(mode).mode(), Some(mode));
        for (appearance, side) in [
            (Appearance::Light, for_light_system),
            (Appearance::Dark, for_dark_system),
        ] {
            assert_eq!(
                dynamic_selection(mode).name(appearance).0.as_ref(),
                format!("{side} Theme"),
                "{mode:?} on a {appearance:?} system"
            );
            assert_eq!(
                dynamic_icon_selection(mode).name(appearance).0.as_ref(),
                format!("{side} Icons"),
                "{mode:?} on a {appearance:?} system"
            );
        }
    }
}

#[test]
fn a_static_selection_is_the_same_for_every_appearance() {
    let theme = ThemeSelection::Static(ThemeName(Arc::from("Theme")));
    let icons = IconThemeSelection::Static(IconThemeName(Arc::from("Icons")));
    assert_eq!(theme.mode(), None);
    assert_eq!(icons.mode(), None);
    for appearance in [Appearance::Light, Appearance::Dark] {
        assert_eq!(theme.name(appearance).0.as_ref(), "Theme");
        assert_eq!(icons.name(appearance).0.as_ref(), "Icons");
    }
}

#[test]
fn each_appearance_has_its_own_mode_and_default_theme() {
    for (appearance, mode, theme) in [
        (
            Appearance::Light,
            ThemeAppearanceMode::Light,
            settings::DEFAULT_LIGHT_THEME,
        ),
        (
            Appearance::Dark,
            ThemeAppearanceMode::Dark,
            settings::DEFAULT_DARK_THEME,
        ),
    ] {
        assert_eq!(appearance_to_mode(appearance), mode);
        assert_eq!(default_theme(appearance), theme);
    }
}

#[test]
fn settings_theme_selection_converts_to_runtime_selection() {
    let static_selection = settings::ThemeSelection::Static(ThemeName(Arc::from("Static")));
    assert_eq!(
        ThemeSelection::from(static_selection),
        ThemeSelection::Static(ThemeName(Arc::from("Static")))
    );
    let dynamic = settings::ThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(Arc::from("Light")),
        dark: ThemeName(Arc::from("Dark")),
    };
    assert_eq!(
        ThemeSelection::from(dynamic),
        ThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: ThemeName(Arc::from("Light")),
            dark: ThemeName(Arc::from("Dark")),
        }
    );
}

#[test]
fn settings_icon_theme_selection_converts_to_runtime_selection() {
    let static_selection = settings::IconThemeSelection::Static(IconThemeName(Arc::from("Static")));
    assert_eq!(
        IconThemeSelection::from(static_selection),
        IconThemeSelection::Static(IconThemeName(Arc::from("Static")))
    );
    let dynamic = settings::IconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Light,
        light: IconThemeName(Arc::from("Light")),
        dark: IconThemeName(Arc::from("Dark")),
    };
    assert_eq!(
        IconThemeSelection::from(dynamic),
        IconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Light,
            light: IconThemeName(Arc::from("Light")),
            dark: IconThemeName(Arc::from("Dark")),
        }
    );
}

/// What choosing "New" in the theme picker writes into a dynamic selection:
/// the chosen appearance, the system appearance and the mode before, then the
/// mode and the changed side afterwards.
const CHOICES: [(
    Appearance,
    Appearance,
    ThemeAppearanceMode,
    ThemeAppearanceMode,
); 6] = {
    use Appearance::{Dark, Light};
    use ThemeAppearanceMode as Mode;
    [
        (Light, Light, Mode::Dark, Mode::Light),
        (Dark, Dark, Mode::Light, Mode::Dark),
        (Light, Light, Mode::System, Mode::System),
        (Dark, Dark, Mode::System, Mode::System),
        (Dark, Light, Mode::System, Mode::Dark),
        (Light, Dark, Mode::System, Mode::Light),
    ]
};

#[test]
fn choosing_a_theme_replaces_the_side_of_its_appearance() {
    for (chosen, system, before, after) in CHOICES {
        let mut content = SettingsContent::default();
        content.theme.theme = Some(dynamic_theme(before));
        content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
            mode: before,
            light: IconThemeName(Arc::from("Light")),
            dark: IconThemeName(Arc::from("Dark")),
        });

        set_theme(&mut content, "New", chosen, system);
        set_icon_theme(&mut content, IconThemeName(Arc::from("New")), system);

        let case = format!("{chosen:?} chosen on a {system:?} system in mode {before:?}");
        let (light, dark) = match chosen {
            Appearance::Light => ("New", "Dark"),
            Appearance::Dark => ("Light", "New"),
        };
        assert_eq!(
            content.theme.theme,
            Some(SettingsThemeSelection::Dynamic {
                mode: after,
                light: ThemeName(Arc::from(light)),
                dark: ThemeName(Arc::from(dark)),
            }),
            "{case}"
        );
        // Icons replace the side that is shown: that of the mode, or of the system.
        let (light_icons, dark_icons) =
            match (before, system) {
                (ThemeAppearanceMode::Light, _)
                | (ThemeAppearanceMode::System, Appearance::Light) => ("New", "Dark"),
                (ThemeAppearanceMode::Dark, _)
                | (ThemeAppearanceMode::System, Appearance::Dark) => ("Light", "New"),
            };
        assert_eq!(
            content.theme.icon_theme,
            Some(SettingsIconThemeSelection::Dynamic {
                mode: before,
                light: IconThemeName(Arc::from(light_icons)),
                dark: IconThemeName(Arc::from(dark_icons)),
            }),
            "{case}"
        );
    }
}

#[test]
fn choosing_a_theme_without_a_dynamic_selection_makes_it_static() {
    for before in [None, Some("Old")] {
        let mut content = SettingsContent::default();
        content.theme.theme =
            before.map(|name| SettingsThemeSelection::Static(ThemeName(Arc::from(name))));
        content.theme.icon_theme =
            before.map(|name| SettingsIconThemeSelection::Static(IconThemeName(Arc::from(name))));

        set_theme(&mut content, "New", Appearance::Dark, Appearance::Light);
        set_icon_theme(
            &mut content,
            IconThemeName(Arc::from("New")),
            Appearance::Dark,
        );

        assert_eq!(
            content.theme.theme,
            Some(SettingsThemeSelection::Static(ThemeName(Arc::from("New")))),
            "{before:?}"
        );
        assert_eq!(
            content.theme.icon_theme,
            Some(SettingsIconThemeSelection::Static(IconThemeName(
                Arc::from("New")
            ))),
            "{before:?}"
        );
    }
}

#[test]
fn set_mode_without_theme_creates_default_dynamic_selection() {
    let mut content = SettingsContent::default();
    set_mode(&mut content, ThemeAppearanceMode::Dark);
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Dark,
            light: ThemeName(Arc::from(settings::DEFAULT_LIGHT_THEME)),
            dark: ThemeName(Arc::from(settings::DEFAULT_DARK_THEME)),
        })
    );
}

#[test]
fn set_mode_converts_static_theme_to_dynamic_with_requested_mode() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(SettingsThemeSelection::Static(ThemeName(Arc::from("Nord"))));
    set_mode(&mut content, ThemeAppearanceMode::Light);
    assert_eq!(
        content.theme.theme,
        Some(SettingsThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Light,
            light: ThemeName(Arc::from(settings::DEFAULT_LIGHT_THEME)),
            dark: ThemeName(Arc::from(settings::DEFAULT_DARK_THEME)),
        })
    );
}

#[test]
fn set_mode_updates_dynamic_theme_mode() {
    let mut content = SettingsContent::default();
    content.theme.theme = Some(dynamic_theme(ThemeAppearanceMode::Light));
    set_mode(&mut content, ThemeAppearanceMode::Dark);
    assert_eq!(
        content.theme.theme,
        Some(dynamic_theme(ThemeAppearanceMode::Dark))
    );
}

#[test]
fn set_mode_without_icon_theme_creates_default_static_icon_theme() {
    let mut content = SettingsContent::default();
    set_mode(&mut content, ThemeAppearanceMode::Light);
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Static(IconThemeName(
            Arc::from(theme::DEFAULT_ICON_THEME_NAME)
        )))
    );
}

#[test]
fn set_mode_converts_static_icon_theme_to_dynamic_copying_both_sides() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Static(IconThemeName(
        Arc::from("Icons"),
    )));
    set_mode(&mut content, ThemeAppearanceMode::System);
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(Arc::from("Icons")),
            dark: IconThemeName(Arc::from("Icons")),
        })
    );
}

#[test]
fn set_mode_updates_dynamic_icon_theme_mode() {
    let mut content = SettingsContent::default();
    content.theme.icon_theme = Some(SettingsIconThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Light,
        light: IconThemeName(Arc::from("Light")),
        dark: IconThemeName(Arc::from("Dark")),
    });
    set_mode(&mut content, ThemeAppearanceMode::System);
    assert_eq!(
        content.theme.icon_theme,
        Some(SettingsIconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(Arc::from("Light")),
            dark: IconThemeName(Arc::from("Dark")),
        })
    );
}
