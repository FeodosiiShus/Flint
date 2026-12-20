use gpui::WindowButtonLayout;
use settings::{RegisterSetting, Settings, SettingsContent};

#[derive(Copy, Clone, Debug, RegisterSetting)]
pub struct TitleBarSettings {
    pub show_branch_status_icon: bool,
    pub show_branch_name: bool,
    pub show_worktree_name: bool,
    pub show_menus: bool,
    pub open_menus_on_hover: bool,
    pub button_layout: Option<WindowButtonLayout>,
    pub show_search_button: bool,
    pub show_project_gradient: bool,
}

impl Settings for TitleBarSettings {
    fn from_settings(s: &SettingsContent) -> Self {
        let content = s.title_bar.clone().unwrap();
        TitleBarSettings {
            show_branch_status_icon: content.show_branch_status_icon.unwrap(),
            show_branch_name: content.show_branch_name.unwrap(),
            show_worktree_name: content.show_worktree_name.unwrap(),
            show_menus: content.show_menus.unwrap(),
            open_menus_on_hover: content.open_menus_on_hover.unwrap(),
            button_layout: content.button_layout.unwrap_or_default().into_layout(),
            show_search_button: content.show_search_button.unwrap_or(true),
            show_project_gradient: content.show_project_gradient.unwrap_or(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::{TitleBarSettingsContent, WindowButtonLayoutContent};

    fn content(title_bar: TitleBarSettingsContent) -> SettingsContent {
        SettingsContent {
            title_bar: Some(title_bar),
            ..SettingsContent::default()
        }
    }

    fn every_flag(value: bool) -> TitleBarSettingsContent {
        TitleBarSettingsContent {
            show_branch_status_icon: Some(value),
            show_branch_name: Some(value),
            show_worktree_name: Some(value),
            show_menus: Some(value),
            open_menus_on_hover: Some(value),
            button_layout: Some(WindowButtonLayoutContent::PlatformDefault),
            show_search_button: Some(value),
            show_project_gradient: Some(value),
            ..TitleBarSettingsContent::default()
        }
    }

    #[test]
    fn every_flag_is_read_from_the_settings() {
        for value in [true, false] {
            let settings = TitleBarSettings::from_settings(&content(every_flag(value)));
            assert_eq!(
                [
                    settings.show_branch_status_icon,
                    settings.show_branch_name,
                    settings.show_worktree_name,
                    settings.show_menus,
                    settings.open_menus_on_hover,
                    settings.show_search_button,
                    settings.show_project_gradient,
                ],
                [value; 7]
            );
            assert_eq!(settings.button_layout, None);
        }
    }

    #[test]
    fn the_search_button_shows_and_the_gradient_hides_when_unset() {
        let settings = TitleBarSettings::from_settings(&content(TitleBarSettingsContent {
            show_search_button: None,
            show_project_gradient: None,
            button_layout: None,
            ..every_flag(false)
        }));
        assert!(settings.show_search_button);
        assert!(!settings.show_project_gradient);
        assert_eq!(settings.button_layout, None);
    }

    #[test]
    fn the_default_settings_hide_the_menus_and_show_the_branch() {
        let defaults: SettingsContent =
            settings::parse_json_with_comments(&settings::default_settings())
                .expect("the default settings parse");
        let settings = TitleBarSettings::from_settings(&defaults);
        assert!(settings.show_branch_name);
        assert!(!settings.show_worktree_name);
        assert!(!settings.show_menus);
        assert!(!settings.open_menus_on_hover);
    }
}
