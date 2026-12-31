use editor::{EditorSettings, ui_scrollbar_settings_from_raw};
use gpui::Pixels;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use settings::{
    DockSide, FolderIndicator, IntoGpui, ProjectPanelEntrySpacing, ProjectPanelSortMode,
    ProjectPanelSortOrder, ProjectPanelTitleTooltipDelay, RegisterSetting, Settings,
    ShowDiagnostics, ShowIndentGuides,
};
use ui::scrollbars::{ScrollbarVisibility, ShowScrollbar};

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, RegisterSetting)]
pub struct ProjectPanelSettings {
    pub button: bool,
    pub hide_gitignore: bool,
    pub default_width: Pixels,
    pub title_tooltip_delay: ProjectPanelTitleTooltipDelay,
    pub dock: DockSide,
    pub entry_spacing: ProjectPanelEntrySpacing,
    pub file_icons: bool,
    pub folder_indicator: FolderIndicator,
    pub git_status: bool,
    pub indent_size: f32,
    pub indent_guides: IndentGuidesSettings,
    pub sticky_scroll: bool,
    pub auto_reveal_entries: bool,
    pub auto_fold_dirs: bool,
    pub bold_folder_labels: bool,
    pub starts_open: bool,
    pub scrollbar: ScrollbarSettings,
    pub show_diagnostics: ShowDiagnostics,
    pub hide_root: bool,
    pub hide_hidden: bool,
    pub drag_and_drop: bool,
    pub auto_open: AutoOpenSettings,
    pub sort_mode: ProjectPanelSortMode,
    pub sort_order: ProjectPanelSortOrder,
    pub diagnostic_badges: bool,
    pub folder_diagnostics: bool,
    pub git_status_indicator: bool,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct IndentGuidesSettings {
    pub show: ShowIndentGuides,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ScrollbarSettings {
    /// When to show the scrollbar in the project panel.
    ///
    /// Default: inherits editor scrollbar settings
    pub show: Option<ShowScrollbar>,
    /// Whether to allow horizontal scrolling in the project panel.
    /// When false, the view is locked to the leftmost position and long file names are clipped.
    ///
    /// Default: false
    pub horizontal_scroll: bool,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct AutoOpenSettings {
    pub on_create: bool,
    pub on_paste: bool,
    pub on_drop: bool,
}

impl AutoOpenSettings {
    #[inline]
    pub fn should_open_on_create(self) -> bool {
        self.on_create
    }

    #[inline]
    pub fn should_open_on_paste(self) -> bool {
        self.on_paste
    }

    #[inline]
    pub fn should_open_on_drop(self) -> bool {
        self.on_drop
    }
}

#[derive(Default)]
pub(crate) struct ProjectPanelScrollbarProxy;

impl ScrollbarVisibility for ProjectPanelScrollbarProxy {
    fn visibility(&self, cx: &ui::App) -> ShowScrollbar {
        ProjectPanelSettings::get_global(cx)
            .scrollbar
            .show
            .unwrap_or_else(|| EditorSettings::get_global(cx).scrollbar.show)
    }
}

impl Settings for ProjectPanelSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let project_panel = content.project_panel.clone().expect("set in default.json");
        Self {
            button: project_panel.button.expect("set in default.json"),
            hide_gitignore: project_panel.hide_gitignore.expect("set in default.json"),
            default_width: project_panel
                .default_width
                .expect("set in default.json")
                .into_gpui(),
            dock: project_panel.dock.expect("set in default.json"),
            title_tooltip_delay: project_panel
                .title_tooltip_delay
                .expect("set in default.json"),
            entry_spacing: project_panel.entry_spacing.expect("set in default.json"),
            file_icons: project_panel.file_icons.expect("set in default.json"),
            folder_indicator: project_panel.folder_indicator.expect("set in default.json"),
            git_status: project_panel.git_status.expect("set in default.json")
                && content
                    .git
                    .as_ref()
                    .expect("set in default.json")
                    .enabled
                    .expect("set in default.json")
                    .is_git_status_enabled(),
            indent_size: *project_panel.indent_size.expect("set in default.json"),
            indent_guides: IndentGuidesSettings {
                show: project_panel
                    .indent_guides
                    .expect("set in default.json")
                    .show
                    .expect("set in default.json"),
            },
            sticky_scroll: project_panel.sticky_scroll.expect("set in default.json"),
            auto_reveal_entries: project_panel
                .auto_reveal_entries
                .expect("set in default.json"),
            auto_fold_dirs: project_panel.auto_fold_dirs.expect("set in default.json"),
            bold_folder_labels: project_panel
                .bold_folder_labels
                .expect("set in default.json"),
            starts_open: project_panel.starts_open.expect("set in default.json"),
            scrollbar: {
                let scrollbar = project_panel.scrollbar.expect("set in default.json");
                ScrollbarSettings {
                    show: scrollbar.show.map(ui_scrollbar_settings_from_raw),
                    horizontal_scroll: scrollbar.horizontal_scroll.expect("set in default.json"),
                }
            },
            show_diagnostics: project_panel.show_diagnostics.expect("set in default.json"),
            hide_root: project_panel.hide_root.expect("set in default.json"),
            hide_hidden: project_panel.hide_hidden.expect("set in default.json"),
            drag_and_drop: project_panel.drag_and_drop.expect("set in default.json"),
            auto_open: {
                let auto_open = project_panel.auto_open.expect("set in default.json");
                AutoOpenSettings {
                    on_create: auto_open.on_create.expect("set in default.json"),
                    on_paste: auto_open.on_paste.expect("set in default.json"),
                    on_drop: auto_open.on_drop.expect("set in default.json"),
                }
            },
            sort_mode: project_panel.sort_mode.expect("set in default.json"),
            sort_order: project_panel.sort_order.expect("set in default.json"),
            diagnostic_badges: project_panel
                .diagnostic_badges
                .expect("set in default.json"),
            folder_diagnostics: project_panel
                .folder_diagnostics
                .expect("set in default.json"),
            git_status_indicator: project_panel
                .git_status_indicator
                .expect("set in default.json"),
        }
    }
}
