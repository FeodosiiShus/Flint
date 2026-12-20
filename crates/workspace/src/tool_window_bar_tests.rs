use super::*;
use crate::dock::{DockPosition, Panel, PanelEvent, test::TestPanel};
use crate::tests::init_test;
use crate::{MultiWorkspace, Workspace};
use fs::FakeFs;
use gpui::{EventEmitter, TestAppContext, UpdateGlobal, VisualTestContext, actions, div, point};
use project::Project;
use settings::SettingsStore;

macro_rules! side_key_tests {
    ($($name:ident: $side:expr, $key:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($side.key(), $key);
            }
        )*
    };
}

side_key_tests! {
    left_bar_side_key_is_left: ToolWindowBarSide::Left, "left";
    right_bar_side_key_is_right: ToolWindowBarSide::Right, "right";
}

macro_rules! side_menu_placement_tests {
    ($($name:ident: $side:expr, $anchor:expr, $attach:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let (anchor, attach) = $side.menu_placement();
                assert_eq!(anchor, $anchor);
                assert_eq!(attach, $attach);
            }
        )*
    };
}

side_menu_placement_tests! {
    left_bar_menu_anchors_to_top_left_and_attaches_top_right: ToolWindowBarSide::Left, Anchor::TopLeft, Anchor::TopRight;
    right_bar_menu_anchors_to_top_right_and_attaches_top_left: ToolWindowBarSide::Right, Anchor::TopRight, Anchor::TopLeft;
}

#[test]
fn bar_sides_are_distinct() {
    assert_ne!(ToolWindowBarSide::Left, ToolWindowBarSide::Right);
}

#[test]
fn bar_sides_use_distinct_keys_and_placements() {
    assert_ne!(
        ToolWindowBarSide::Left.key(),
        ToolWindowBarSide::Right.key()
    );
    assert_ne!(
        ToolWindowBarSide::Left.menu_placement(),
        ToolWindowBarSide::Right.menu_placement()
    );
}

macro_rules! button_state_tests {
    ($($name:ident: $visible:expr, $focused:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    ToolWindowButtonState::new($visible, $focused),
                    $expected
                );
            }
        )*
    };
}

button_state_tests! {
    button_state_hidden_unfocused_is_closed: false, false, ToolWindowButtonState::Closed;
    button_state_hidden_focused_is_closed: false, true, ToolWindowButtonState::Closed;
    button_state_visible_unfocused_is_open: true, false, ToolWindowButtonState::Open;
    button_state_visible_focused_is_focused: true, true, ToolWindowButtonState::Focused;
}

macro_rules! contrasting_color_tests {
    ($($name:ident: $background:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(contrasting_foreground($background), $expected);
            }
        )*
    };
}

contrasting_color_tests! {
    contrasting_foreground_uses_white_on_very_dark_gray: hsla(0., 0., 0.1, 1.), gpui::white();
    contrasting_foreground_uses_white_on_dark_gray: hsla(0., 0., 0.3, 1.), gpui::white();
    contrasting_foreground_uses_white_below_luminance_threshold: hsla(0., 0., 0.54, 1.), gpui::white();
    contrasting_foreground_uses_black_above_luminance_threshold: hsla(0., 0., 0.56, 1.), gpui::black();
    contrasting_foreground_uses_black_on_light_gray: hsla(0., 0., 0.8, 1.), gpui::black();
    contrasting_foreground_uses_black_on_white: hsla(0., 0., 1., 1.), gpui::black();
    contrasting_foreground_uses_white_on_red: hsla(0., 1., 0.5, 1.), gpui::white();
    contrasting_foreground_uses_black_on_green: hsla(0.333, 1., 0.5, 1.), gpui::black();
    contrasting_foreground_uses_white_on_blue: hsla(0.667, 1., 0.5, 1.), gpui::white();
    contrasting_foreground_uses_white_on_deep_violet: hsla(0.75, 0.9, 0.35, 1.), gpui::white();
}

macro_rules! separator_color_tests {
    ($($name:ident: $is_light:expr, $hue:expr, $saturation:expr, $lightness:expr, $alpha:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let color = stripe_separator_color($is_light);
                assert_eq!(color.h, $hue);
                assert_eq!(color.s, $saturation);
                assert_eq!(color.l, $lightness);
                assert_eq!(color.a, $alpha);
            }
        )*
    };
}

separator_color_tests! {
    stripe_separator_dark_is_transparent_white: false, 0., 0., 1., 33. / 255.;
    stripe_separator_light_is_transparent_black: true, 0., 0., 0., 32. / 255.;
}

#[test]
fn stripe_separator_differs_between_light_and_dark() {
    assert_ne!(stripe_separator_color(true), stripe_separator_color(false));
}

#[test]
fn stripe_separator_is_translucent() {
    assert!(stripe_separator_color(true).a > 0. && stripe_separator_color(true).a < 1.);
    assert!(stripe_separator_color(false).a > 0. && stripe_separator_color(false).a < 1.);
}

macro_rules! stripe_label_tests {
    ($($name:ident: $input:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(stripe_label_lines($input), $expected);
            }
        )*
    };
}

stripe_label_tests! {
    stripe_label_single_word_stays_one_line: "Project", vec!["Project"];
    stripe_label_two_words_split_into_two_lines: "Project Diagnostics", vec!["Project", "Diagnostics"];
    stripe_label_language_services_splits_into_two_lines: "Language Services", vec!["Language", "Services"];
    stripe_label_find_in_files_keeps_rest_on_second_line: "Find in Files", vec!["Find", "in Files"];
    stripe_label_trims_surrounding_spaces: " Terminal ", vec!["Terminal"];
    stripe_label_preserves_space_after_first_separator: "Two  spaces", vec!["Two", " spaces"];
    stripe_label_empty_string_yields_empty_line: "", vec![""];
    stripe_label_trims_leading_space_before_split: " a", vec!["a"];
    stripe_label_tab_does_not_split_the_title: "A\tB", vec!["A\tB"];
    stripe_label_one_word_title: "One", vec!["One"];
    stripe_label_version_control_splits_into_two_lines: "Version Control", vec!["Version", "Control"];
    stripe_label_tool_window_splits_into_two_lines: "Tool Window", vec!["Tool", "Window"];
}

fn non_named_settings(icon_size: f32) -> ToolWindowBarsSettings {
    ToolWindowBarsSettings {
        show: true,
        icon_size: px(icon_size),
        show_names: false,
        icon_style: ToolWindowIconStyle::Jetbrains,
    }
}

fn named_settings(icon_size: f32) -> ToolWindowBarsSettings {
    ToolWindowBarsSettings {
        show_names: true,
        ..non_named_settings(icon_size)
    }
}

macro_rules! stripe_metrics_tests {
    ($($name:ident: $side:expr, $settings:expr, $bw:expr, $bh:expr, $fw:expr, $fh:expr, $top:expr, $bottom:expr, $left:expr, $right:expr, $radius:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let metrics = ToolWindowButtonMetrics::new($side, &$settings);
                assert_eq!(metrics.box_width, px($bw));
                assert_eq!(metrics.box_height, px($bh));
                assert_eq!(metrics.fill_width, px($fw));
                assert_eq!(metrics.fill_height, px($fh));
                assert_eq!(
                    metrics.fill_insets,
                    Edges {
                        top: px($top),
                        bottom: px($bottom),
                        left: px($left),
                        right: px($right),
                    }
                );
                assert_eq!(metrics.radius, px($radius));
            }
        )*
    };
}

stripe_metrics_tests! {
    left_stripe_metrics_at_12px_icon: ToolWindowBarSide::Left, non_named_settings(12.), 28., 28., 20., 20., 4., 4., 5., 3., 4.;
    left_stripe_metrics_at_16px_icon: ToolWindowBarSide::Left, non_named_settings(16.), 32., 32., 24., 24., 4., 4., 5., 3., 4.;
    left_stripe_metrics_at_17px_icon: ToolWindowBarSide::Left, non_named_settings(17.), 33., 33., 25., 25., 4., 4., 5., 3., 4.;
    left_stripe_metrics_at_18px_icon: ToolWindowBarSide::Left, non_named_settings(18.), 35., 38., 28., 28., 5., 5., 5., 2., 6.;
    left_stripe_metrics_at_20px_icon: ToolWindowBarSide::Left, non_named_settings(20.), 37., 40., 30., 30., 5., 5., 5., 2., 6.;
    left_stripe_metrics_at_24px_icon: ToolWindowBarSide::Left, non_named_settings(24.), 41., 44., 34., 34., 5., 5., 5., 2., 6.;
    left_stripe_metrics_at_32px_icon: ToolWindowBarSide::Left, non_named_settings(32.), 49., 52., 42., 42., 5., 5., 5., 2., 6.;
    right_stripe_metrics_at_12px_icon: ToolWindowBarSide::Right, non_named_settings(12.), 28., 28., 20., 20., 4., 4., 3., 5., 4.;
    right_stripe_metrics_at_16px_icon: ToolWindowBarSide::Right, non_named_settings(16.), 32., 32., 24., 24., 4., 4., 3., 5., 4.;
    right_stripe_metrics_at_17px_icon: ToolWindowBarSide::Right, non_named_settings(17.), 33., 33., 25., 25., 4., 4., 3., 5., 4.;
    right_stripe_metrics_at_18px_icon: ToolWindowBarSide::Right, non_named_settings(18.), 35., 38., 28., 28., 5., 5., 2., 5., 6.;
    right_stripe_metrics_at_20px_icon: ToolWindowBarSide::Right, non_named_settings(20.), 37., 40., 30., 30., 5., 5., 2., 5., 6.;
    right_stripe_metrics_at_24px_icon: ToolWindowBarSide::Right, non_named_settings(24.), 41., 44., 34., 34., 5., 5., 2., 5., 6.;
    right_stripe_metrics_at_32px_icon: ToolWindowBarSide::Right, non_named_settings(32.), 49., 52., 42., 42., 5., 5., 2., 5., 6.;
    left_named_stripe_metrics_at_12px_icon: ToolWindowBarSide::Left, named_settings(12.), 58., 44., 52., 38., 3., 3., 4., 2., 4.;
    left_named_stripe_metrics_at_16px_icon: ToolWindowBarSide::Left, named_settings(16.), 58., 48., 52., 42., 3., 3., 4., 2., 4.;
    left_named_stripe_metrics_at_17px_icon: ToolWindowBarSide::Left, named_settings(17.), 58., 49., 52., 43., 3., 3., 4., 2., 4.;
    left_named_stripe_metrics_at_18px_icon: ToolWindowBarSide::Left, named_settings(18.), 58., 54., 50., 46., 4., 4., 6., 2., 6.;
    left_named_stripe_metrics_at_20px_icon: ToolWindowBarSide::Left, named_settings(20.), 58., 56., 50., 48., 4., 4., 6., 2., 6.;
    left_named_stripe_metrics_at_24px_icon: ToolWindowBarSide::Left, named_settings(24.), 58., 60., 50., 52., 4., 4., 6., 2., 6.;
    left_named_stripe_metrics_at_32px_icon: ToolWindowBarSide::Left, named_settings(32.), 58., 68., 50., 60., 4., 4., 6., 2., 6.;
    right_named_stripe_metrics_at_12px_icon: ToolWindowBarSide::Right, named_settings(12.), 58., 44., 52., 38., 3., 3., 2., 4., 4.;
    right_named_stripe_metrics_at_16px_icon: ToolWindowBarSide::Right, named_settings(16.), 58., 48., 52., 42., 3., 3., 2., 4., 4.;
    right_named_stripe_metrics_at_17px_icon: ToolWindowBarSide::Right, named_settings(17.), 58., 49., 52., 43., 3., 3., 2., 4., 4.;
    right_named_stripe_metrics_at_18px_icon: ToolWindowBarSide::Right, named_settings(18.), 58., 54., 50., 46., 4., 4., 2., 6., 6.;
    right_named_stripe_metrics_at_20px_icon: ToolWindowBarSide::Right, named_settings(20.), 58., 56., 50., 48., 4., 4., 2., 6., 6.;
    right_named_stripe_metrics_at_24px_icon: ToolWindowBarSide::Right, named_settings(24.), 58., 60., 50., 52., 4., 4., 2., 6., 6.;
    right_named_stripe_metrics_at_32px_icon: ToolWindowBarSide::Right, named_settings(32.), 58., 68., 50., 60., 4., 4., 2., 6., 6.;
}

#[test]
fn stripe_metrics_match_bar_width_for_every_icon_size() {
    for icon_size in [12., 16., 17., 18., 20., 24., 32.] {
        let settings = non_named_settings(icon_size);
        let metrics = ToolWindowButtonMetrics::new(ToolWindowBarSide::Left, &settings);
        assert_eq!(metrics.box_width, settings.bar_width());
    }
}

#[test]
fn stripe_metrics_fill_fits_inside_the_box() {
    for icon_size in [12., 16., 17., 18., 20., 24., 32.] {
        for show_names in [false, true] {
            let settings = ToolWindowBarsSettings {
                show_names,
                ..non_named_settings(icon_size)
            };
            for side in [ToolWindowBarSide::Left, ToolWindowBarSide::Right] {
                let metrics = ToolWindowButtonMetrics::new(side, &settings);
                assert!(
                    metrics.fill_width < metrics.box_width,
                    "fill leaves horizontal padding at {icon_size}px"
                );
                assert!(
                    metrics.fill_height < metrics.box_height,
                    "fill leaves vertical padding at {icon_size}px"
                );
                assert_eq!(
                    metrics.fill_width,
                    metrics.box_width - metrics.fill_insets.left - metrics.fill_insets.right
                );
                assert_eq!(
                    metrics.fill_height,
                    metrics.box_height - metrics.fill_insets.top - metrics.fill_insets.bottom
                );
            }
        }
    }
}

#[test]
fn left_and_right_stripe_metrics_mirror_their_insets() {
    for icon_size in [12., 16., 17., 18., 20., 24., 32.] {
        for show_names in [false, true] {
            let settings = ToolWindowBarsSettings {
                show_names,
                ..non_named_settings(icon_size)
            };
            let left = ToolWindowButtonMetrics::new(ToolWindowBarSide::Left, &settings);
            let right = ToolWindowButtonMetrics::new(ToolWindowBarSide::Right, &settings);
            assert_eq!(left.box_width, right.box_width);
            assert_eq!(left.box_height, right.box_height);
            assert_eq!(left.fill_width, right.fill_width);
            assert_eq!(left.fill_height, right.fill_height);
            assert_eq!(left.fill_insets.left, right.fill_insets.right);
            assert_eq!(left.fill_insets.right, right.fill_insets.left);
            assert_eq!(left.fill_insets.top, right.fill_insets.top);
            assert_eq!(left.fill_insets.bottom, right.fill_insets.bottom);
            assert_eq!(left.radius, right.radius);
        }
    }
}

#[test]
fn compact_mode_switches_at_the_18px_boundary() {
    let compact = ToolWindowButtonMetrics::new(ToolWindowBarSide::Left, &non_named_settings(17.));
    let standard = ToolWindowButtonMetrics::new(ToolWindowBarSide::Left, &non_named_settings(18.));
    assert_eq!(compact.radius, px(4.));
    assert_eq!(standard.radius, px(6.));
    assert_eq!(compact.fill_insets.left, px(5.));
    assert_eq!(compact.fill_insets.right, px(3.));
    assert_eq!(standard.fill_insets.left, px(5.));
    assert_eq!(standard.fill_insets.right, px(2.));
}

macro_rules! label_lines_metrics_tests {
    ($($name:ident: $side:expr, $settings:expr, $lines:expr, $extra:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let base = ToolWindowButtonMetrics::new($side, &$settings);
                let grown = base.with_label_lines($lines);
                assert_eq!(grown.box_width, base.box_width);
                assert_eq!(grown.fill_width, base.fill_width);
                assert_eq!(grown.fill_insets, base.fill_insets);
                assert_eq!(grown.radius, base.radius);
                assert_eq!(grown.box_height, base.box_height + px($extra));
                assert_eq!(grown.fill_height, base.fill_height + px($extra));
            }
        )*
    };
}

label_lines_metrics_tests! {
    zero_label_lines_do_not_grow_the_button: ToolWindowBarSide::Left, named_settings(20.), 0, 0.;
    one_label_line_does_not_grow_the_button: ToolWindowBarSide::Left, named_settings(20.), 1, 0.;
    two_label_lines_add_one_label_height: ToolWindowBarSide::Left, named_settings(20.), 2, 13.;
    three_label_lines_add_two_label_heights: ToolWindowBarSide::Left, named_settings(20.), 3, 26.;
    four_label_lines_add_three_label_heights: ToolWindowBarSide::Left, named_settings(20.), 4, 39.;
    right_button_grows_by_one_label_height_for_two_lines: ToolWindowBarSide::Right, named_settings(20.), 2, 13.;
    compact_button_grows_by_one_label_height_for_two_lines: ToolWindowBarSide::Left, named_settings(16.), 2, 13.;
    compact_right_button_grows_by_two_label_heights_for_three_lines: ToolWindowBarSide::Right, named_settings(16.), 3, 26.;
    standard_18px_button_grows_by_one_label_height: ToolWindowBarSide::Left, named_settings(18.), 2, 13.;
    standard_24px_button_grows_by_one_label_height: ToolWindowBarSide::Right, named_settings(24.), 2, 13.;
}

macro_rules! icon_mapping_tests {
    ($($name:ident: $zed_icon:expr, $standard:expr, $compact:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let standard_settings = non_named_settings(20.);
                let compact_settings = non_named_settings(16.);
                let zed_settings = ToolWindowBarsSettings {
                    icon_style: ToolWindowIconStyle::Zed,
                    ..standard_settings
                };
                assert_eq!(
                    tool_window_icon($zed_icon, &standard_settings),
                    $standard
                );
                assert_eq!(
                    tool_window_icon($zed_icon, &compact_settings),
                    $compact
                );
                assert_eq!(
                    tool_window_icon($zed_icon, &zed_settings),
                    $zed_icon
                );
            }
        )*
    };
}

icon_mapping_tests! {
    file_tree_icon_maps_to_project_artwork: IconName::FileTree, IconName::ToolWindowProject, IconName::ToolWindowProjectCompact;
    git_branch_icon_maps_to_vcs_artwork: IconName::GitBranch, IconName::ToolWindowVcs, IconName::ToolWindowVcsCompact;
    terminal_icon_maps_to_terminal_artwork: IconName::TerminalAlt, IconName::ToolWindowTerminal, IconName::ToolWindowTerminalCompact;
    search_icon_maps_to_search_artwork: IconName::MagnifyingGlass, IconName::ToolWindowSearch, IconName::ToolWindowSearchCompact;
    warning_icon_maps_to_problems_artwork: IconName::Warning, IconName::ToolWindowProblems, IconName::ToolWindowProblemsCompact;
    bolt_icon_maps_to_services_artwork: IconName::BoltOutlined, IconName::ToolWindowServices, IconName::ToolWindowServicesCompact;
    ellipsis_icon_maps_to_more_artwork: IconName::Ellipsis, IconName::ToolWindowMore, IconName::ToolWindowMoreCompact;
}

#[test]
fn unmapped_plus_icon_stays_plus_in_both_styles() {
    for style in [ToolWindowIconStyle::Jetbrains, ToolWindowIconStyle::Zed] {
        for icon_size in [16., 20.] {
            let settings = ToolWindowBarsSettings {
                icon_style: style,
                ..non_named_settings(icon_size)
            };
            assert_eq!(tool_window_icon(IconName::Plus, &settings), IconName::Plus);
        }
    }
}

#[test]
fn unmapped_settings_icon_stays_settings_in_both_styles() {
    for style in [ToolWindowIconStyle::Jetbrains, ToolWindowIconStyle::Zed] {
        for icon_size in [12., 17., 18., 32.] {
            let settings = ToolWindowBarsSettings {
                icon_style: style,
                ..non_named_settings(icon_size)
            };
            assert_eq!(
                tool_window_icon(IconName::Settings, &settings),
                IconName::Settings
            );
        }
    }
}

#[test]
fn unmapped_bell_icon_stays_bell_in_both_styles() {
    for style in [ToolWindowIconStyle::Jetbrains, ToolWindowIconStyle::Zed] {
        for icon_size in [16., 20.] {
            let settings = ToolWindowBarsSettings {
                icon_style: style,
                ..non_named_settings(icon_size)
            };
            assert_eq!(tool_window_icon(IconName::Bell, &settings), IconName::Bell);
        }
    }
}

fn more_trigger(settings: &ToolWindowBarsSettings) -> MoreToolWindowsTrigger {
    MoreToolWindowsTrigger::new(
        ToolWindowButtonMetrics::new(ToolWindowBarSide::Left, settings),
        IconName::Ellipsis,
        IconSize::Small,
        &ThemeColors::dark(),
    )
}

#[test]
fn more_trigger_defaults_to_enabled_untoggled_pointer() {
    let trigger = more_trigger(&non_named_settings(20.));
    assert!(!trigger.disabled);
    assert!(!trigger.toggled);
    assert_eq!(trigger.cursor_style, CursorStyle::PointingHand);
    assert!(trigger.on_click.is_none());
}

#[test]
fn more_trigger_uses_theme_icon_and_ghost_colors() {
    let colors = ThemeColors::light();
    let trigger = MoreToolWindowsTrigger::new(
        ToolWindowButtonMetrics::new(ToolWindowBarSide::Left, &non_named_settings(20.)),
        IconName::Ellipsis,
        IconSize::Small,
        &colors,
    );
    assert_eq!(trigger.icon_color, colors.icon);
    assert_eq!(trigger.disabled_icon_color, colors.icon_disabled);
    assert_eq!(trigger.hover_background, colors.ghost_element_hover);
    assert_eq!(trigger.pressed_background, colors.ghost_element_active);
}

#[test]
fn more_trigger_builder_sets_disabled_and_toggled_state() {
    let trigger = more_trigger(&non_named_settings(20.))
        .disabled(true)
        .toggle_state(true);
    assert!(trigger.disabled);
    assert!(trigger.toggled);
}

#[test]
fn more_trigger_builder_sets_cursor_style() {
    let trigger = more_trigger(&non_named_settings(20.)).cursor_style(CursorStyle::Arrow);
    assert_eq!(trigger.cursor_style, CursorStyle::Arrow);
}

#[test]
fn more_trigger_builder_stores_click_handler() {
    let trigger = more_trigger(&non_named_settings(20.)).on_click(|_, _, _| {});
    assert!(trigger.on_click.is_some());
}

#[derive(Clone)]
struct BadgePanel {
    focus_handle: FocusHandle,
    position: DockPosition,
    priority: u32,
    icon: Option<IconName>,
    icon_tooltip: &'static str,
    icon_label: Option<String>,
    enabled: bool,
    active: bool,
    zoomed: bool,
    flexible: bool,
    starts_open: bool,
}

actions!(tool_window_bar_test_only, [ToggleBadgePanel]);

impl BadgePanel {
    fn new(position: DockPosition, priority: u32, cx: &mut App) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            position,
            priority,
            icon: Some(IconName::FileTree),
            icon_tooltip: "Badge Panel",
            icon_label: None,
            enabled: true,
            active: false,
            zoomed: false,
            flexible: false,
            starts_open: false,
        }
    }
}

impl EventEmitter<PanelEvent> for BadgePanel {}

impl Focusable for BadgePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BadgePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("badge_panel").track_focus(&self.focus_handle(cx))
    }
}

impl Panel for BadgePanel {
    fn persistent_name() -> &'static str {
        "BadgePanel"
    }

    fn panel_key() -> &'static str {
        "BadgePanel"
    }

    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        self.position
    }

    fn position_is_valid(&self, _position: DockPosition) -> bool {
        true
    }

    fn set_position(
        &mut self,
        position: DockPosition,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.position = position;
    }

    fn default_size(&self, _window: &Window, _cx: &App) -> Pixels {
        px(300.)
    }

    fn icon(&self, _window: &Window, _cx: &App) -> Option<IconName> {
        self.icon
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some(self.icon_tooltip)
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        ToggleBadgePanel.boxed_clone()
    }

    fn icon_label(&self, _window: &Window, _cx: &App) -> Option<String> {
        self.icon_label.clone()
    }

    fn activation_priority(&self) -> u32 {
        self.priority
    }

    fn enabled(&self, _cx: &App) -> bool {
        self.enabled
    }

    fn starts_open(&self, _window: &Window, _cx: &App) -> bool {
        self.starts_open
    }

    fn is_zoomed(&self, _window: &Window, _cx: &App) -> bool {
        self.zoomed
    }

    fn set_zoomed(&mut self, zoomed: bool, _window: &mut Window, _cx: &mut Context<Self>) {
        self.zoomed = zoomed;
    }

    fn set_active(&mut self, active: bool, _window: &mut Window, _cx: &mut Context<Self>) {
        self.active = active;
    }

    fn supports_flexible_size(&self) -> bool {
        self.flexible
    }

    fn has_flexible_size(&self, _window: &Window, _cx: &App) -> bool {
        self.flexible
    }

    fn set_flexible_size(&mut self, flexible: bool, _window: &mut Window, _cx: &mut Context<Self>) {
        self.flexible = flexible;
    }
}

async fn bars_workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, [], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    (workspace, cx)
}

fn badge_panel(
    cx: &mut VisualTestContext,
    position: DockPosition,
    priority: u32,
) -> Entity<BadgePanel> {
    cx.new(|cx| BadgePanel::new(position, priority, cx))
}

fn add_panel<T: Panel>(
    workspace: &Entity<Workspace>,
    panel: Entity<T>,
    cx: &mut VisualTestContext,
) {
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx);
    });
    cx.run_until_parked();
}

fn make_bar(
    workspace: &Entity<Workspace>,
    side: ToolWindowBarSide,
    cx: &mut VisualTestContext,
) -> Entity<ToolWindowBar> {
    let (left, bottom, right) = workspace.read_with(cx, |workspace, _| {
        (
            workspace.left_dock().clone(),
            workspace.bottom_dock().clone(),
            workspace.right_dock().clone(),
        )
    });
    cx.new(|cx| ToolWindowBar::new(side, left, bottom, right, cx))
}

fn test_background_image() -> std::sync::Arc<gpui::RenderImage> {
    let mut pixels = image::RgbaImage::new(4, 4);
    for y in 0..4 {
        for x in 0..4 {
            pixels.put_pixel(
                x,
                y,
                image::Rgba([
                    0x20 + x as u8 * 0x30,
                    0x30 + y as u8 * 0x30,
                    0xf0 - x as u8 * 0x20 - y as u8 * 0x10,
                    0xff,
                ]),
            );
        }
    }
    std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)]))
}

fn set_editor_and_tools_background_image(cx: &mut VisualTestContext, enabled: bool) {
    cx.update(|window, cx| {
        let editor_and_tools = enabled.then(|| ui::BackgroundImagePaintLayer {
            image: test_background_image(),
            mode: ui::BackgroundImageMode::Scale,
            alignment: ui::BackgroundImageAlignment::Center,
        });
        ui::BackgroundImageLayers::set_window(
            window.window_handle().window_id(),
            ui::WindowBackgroundImages {
                editor_and_tools,
                empty_frame: None,
            },
            cx,
        );
        window.refresh();
    });
    cx.run_until_parked();
}

fn expected_background_image_bounds(
    viewport: gpui::Size<Pixels>,
    scale: f32,
) -> gpui::Bounds<gpui::ScaledPixels> {
    let area = gpui::Bounds::new(gpui::point(px(0.), px(0.)), viewport);
    let rects = ui::background_image_rects(
        area,
        area,
        gpui::size(gpui::DevicePixels(4), gpui::DevicePixels(4)),
        scale,
        ui::BackgroundImageMode::Scale,
        ui::BackgroundImageAlignment::Center,
    );
    rects[0].scale(scale)
}

fn open_dock(workspace: &Entity<Workspace>, position: DockPosition, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |workspace, window, cx| {
        let dock = workspace.dock_at_position(position).clone();
        dock.update(cx, |dock, cx| {
            dock.activate_panel(0, window, cx);
            dock.set_open(true, window, cx);
        });
    });
    cx.run_until_parked();
}

fn dock_buttons_for(
    workspace: &Entity<Workspace>,
    position: DockPosition,
    cx: &mut VisualTestContext,
) -> Vec<ToolWindowButton> {
    let dock = workspace.read_with(cx, |workspace, _| {
        workspace.dock_at_position(position).clone()
    });
    let mut buttons = None;
    workspace.update_in(cx, |_workspace, window, cx| {
        buttons = Some(ToolWindowBar::dock_buttons(&dock, window, cx));
    });
    buttons.expect("inputs collected")
}

#[gpui::test]
async fn left_bar_top_dock_is_the_left_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let bar = make_bar(&workspace, ToolWindowBarSide::Left, cx);
    let left_id = workspace.read_with(cx, |workspace, _| workspace.left_dock().entity_id());
    bar.read_with(cx, |bar, _| {
        assert_eq!(bar.top_dock().entity_id(), left_id);
        assert_eq!(bar.side, ToolWindowBarSide::Left);
    });
}

#[gpui::test]
async fn right_bar_top_dock_is_the_right_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let bar = make_bar(&workspace, ToolWindowBarSide::Right, cx);
    let right_id = workspace.read_with(cx, |workspace, _| workspace.right_dock().entity_id());
    bar.read_with(cx, |bar, _| {
        assert_eq!(bar.top_dock().entity_id(), right_id);
        assert_eq!(bar.side, ToolWindowBarSide::Right);
    });
}

#[gpui::test]
async fn left_bar_bottom_group_is_the_bottom_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let bar = make_bar(&workspace, ToolWindowBarSide::Left, cx);
    let bottom_id = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().entity_id());
    bar.read_with(cx, |bar, _| {
        assert_eq!(
            bar.bottom_group_dock().map(|dock| dock.entity_id()),
            Some(bottom_id)
        );
    });
}

#[gpui::test]
async fn right_bar_has_no_bottom_group(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let bar = make_bar(&workspace, ToolWindowBarSide::Right, cx);
    bar.read_with(cx, |bar, _| {
        assert!(bar.bottom_group_dock().is_none());
    });
}

#[gpui::test]
async fn new_bar_starts_without_context_menu(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let bar = make_bar(&workspace, ToolWindowBarSide::Left, cx);
    bar.read_with(cx, |bar, _| {
        assert!(bar.context_menu.is_none());
    });
}

#[gpui::test]
async fn bar_deploy_context_menu_sets_menu_state(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let bar = make_bar(&workspace, ToolWindowBarSide::Left, cx);
    bar.update_in(cx, |bar, window, cx| {
        bar.deploy_bar_context_menu(point(px(12.), px(24.)), window, cx);
        let (_, position, _) = bar.context_menu.as_ref().expect("menu is deployed");
        assert_eq!(position, &point(px(12.), px(24.)));
    });
}

#[gpui::test]
async fn dock_buttons_include_panel_with_icon(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel.clone(), cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons.len(), 1);
    assert_eq!(buttons[0].panel.panel_id(), panel.entity_id());
    assert_eq!(buttons[0].selector, "tool_window_button_left_0");
    assert_eq!(buttons[0].name, "Badge");
}

#[gpui::test]
async fn dock_buttons_skip_panels_without_an_icon(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon = None);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert!(buttons.is_empty());
}

#[gpui::test]
async fn dock_buttons_keep_the_panel_icon_before_style_mapping(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].icon, IconName::FileTree);
}

#[gpui::test]
async fn hidden_panel_button_is_closed(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].state, ToolWindowButtonState::Closed);
}

#[gpui::test]
async fn visible_unfocused_panel_button_is_open(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Left, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].state, ToolWindowButtonState::Open);
}

#[gpui::test]
async fn visible_focused_panel_button_is_focused(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel.clone(), cx);
    open_dock(&workspace, DockPosition::Left, cx);
    workspace.update_in(cx, |_workspace, window, cx| {
        let focus_handle = panel.read(cx).focus_handle.clone();
        window.focus(&focus_handle, cx);
    });
    cx.run_until_parked();
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].state, ToolWindowButtonState::Focused);
}

#[gpui::test]
async fn hidden_panel_with_numeric_label_shows_badge(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_label = Some("3".into()));
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].badge, Some(3));
}

#[gpui::test]
async fn visible_panel_hides_its_badge(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_label = Some("3".into()));
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Left, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].badge, None);
}

#[gpui::test]
async fn hidden_panel_with_zero_label_shows_zero_badge(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_label = Some("0".into()));
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].badge, Some(0));
}

#[gpui::test]
async fn hidden_panel_with_non_numeric_label_has_no_badge(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_label = Some("many".into()));
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].badge, None);
}

#[gpui::test]
async fn hidden_panel_with_negative_label_has_no_badge(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_label = Some("-1".into()));
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].badge, None);
}

#[gpui::test]
async fn hidden_panel_button_uses_panel_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert!(buttons[0].click_action.partial_eq(&ToggleBadgePanel));
    assert!(buttons[0].toggle_action.partial_eq(&ToggleBadgePanel));
}

#[gpui::test]
async fn visible_panel_button_uses_dock_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Left, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert!(buttons[0].click_action.partial_eq(&crate::ToggleLeftDock));
    assert!(buttons[0].toggle_action.partial_eq(&ToggleBadgePanel));
}

#[gpui::test]
async fn bottom_dock_visible_panel_uses_bottom_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Bottom, 100);
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Bottom, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Bottom, cx);
    assert!(buttons[0].click_action.partial_eq(&crate::ToggleBottomDock));
}

#[gpui::test]
async fn right_dock_visible_panel_uses_right_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Right, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Right, cx);
    assert!(buttons[0].click_action.partial_eq(&crate::ToggleRightDock));
}

#[gpui::test]
async fn dock_buttons_use_bottom_selector_prefix(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Bottom, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Bottom, cx);
    assert_eq!(buttons[0].selector, "tool_window_button_bottom_0");
}

#[gpui::test]
async fn dock_buttons_use_right_selector_prefix(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Right, cx);
    assert_eq!(buttons[0].selector, "tool_window_button_right_0");
}

#[gpui::test]
async fn dock_buttons_use_panel_tooltip_title_without_the_panel_suffix(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_tooltip = "Version Control");
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].name, "Version Control");
}

#[gpui::test]
async fn dock_buttons_keep_titles_without_a_panel_suffix(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_tooltip = "Problems");
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].name, "Problems");
}

#[gpui::test]
async fn dock_buttons_capture_dock_focus_handle(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    let dock_handle = workspace.read_with(cx, |workspace, cx| {
        workspace.left_dock().read(cx).focus_handle(cx)
    });
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].dock_focus_handle, dock_handle);
}

#[gpui::test]
async fn dock_buttons_prepare_right_click_menu_for_each_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let first = badge_panel(cx, DockPosition::Left, 100);
    let second = badge_panel(cx, DockPosition::Left, 200);
    add_panel(&workspace, first, cx);
    add_panel(&workspace, second, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons.len(), 2);
    assert_eq!(buttons[0].selector, "tool_window_button_left_0");
    assert_eq!(buttons[1].selector, "tool_window_button_left_1");
    assert!(buttons[0].panel.panel_id() != buttons[1].panel.panel_id());
}

#[gpui::test]
async fn empty_workspace_shows_left_bar_for_more_button(cx: &mut TestAppContext) {
    let (_workspace, cx) = bars_workspace(cx).await;
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool_window_bar_left").is_some());
    assert!(cx.debug_bounds("tool_window_more_button").is_some());
}

#[gpui::test]
async fn empty_workspace_hides_right_bar(cx: &mut TestAppContext) {
    let (_workspace, cx) = bars_workspace(cx).await;
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool_window_bar_right").is_none());
}

#[gpui::test]
async fn left_bar_renders_panel_button_and_more_button(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    assert!(cx.debug_bounds("tool_window_button_left_0").is_some());
    assert!(cx.debug_bounds("tool_window_button_left_0_icon").is_some());
    assert!(cx.debug_bounds("tool_window_more_button").is_some());
    assert!(cx.debug_bounds("tool_window_bar_separator").is_some());
}

#[gpui::test]
async fn right_bar_renders_only_right_dock_panel_button(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool_window_bar_right").is_some());
    assert!(cx.debug_bounds("tool_window_button_right_0").is_some());
    assert!(cx.debug_bounds("tool_window_button_left_0").is_none());
}

#[gpui::test]
async fn bottom_dock_panel_renders_in_left_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Bottom, 100);
    add_panel(&workspace, panel, cx);
    assert!(cx.debug_bounds("tool_window_button_bottom_0").is_some());
    assert!(cx.debug_bounds("tool_window_bar_left").is_some());
}

#[gpui::test]
async fn right_bar_has_no_more_button_separator(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    cx.run_until_parked();
    let right_bar = cx
        .debug_bounds("tool_window_bar_right")
        .expect("right bar is rendered");
    let separators = cx.debug_bounds_with_prefix("tool_window_bar_separator");
    assert!(
        separators
            .into_iter()
            .all(|(_, bounds)| !right_bar.contains(&bounds.center()))
    );
}

#[gpui::test]
async fn show_names_setting_renders_button_label(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    assert!(cx.debug_bounds("tool_window_button_left_0_label").is_none());
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings
                .workspace
                .tool_window_bars
                .get_or_insert_default()
                .show_names = Some(true);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool_window_button_left_0_label").is_some());
}

#[gpui::test]
async fn show_names_setting_widens_the_tool_window_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    let narrow = cx
        .debug_bounds("tool_window_bar_left")
        .expect("left bar is rendered")
        .size
        .width;
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings
                .workspace
                .tool_window_bars
                .get_or_insert_default()
                .show_names = Some(true);
        });
    });
    cx.run_until_parked();
    let wide = cx
        .debug_bounds("tool_window_bar_left")
        .expect("left bar is rendered")
        .size
        .width;
    assert!(wide > narrow);
}

#[gpui::test]
async fn show_names_setting_renders_two_labels_for_multiword_title(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_tooltip = "Language Services");
    add_panel(&workspace, panel.clone(), cx);
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings
                .workspace
                .tool_window_bars
                .get_or_insert_default()
                .show_names = Some(true);
        });
    });
    cx.run_until_parked();
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].name, "Language Services");
    assert!(cx.debug_bounds("tool_window_button_left_0_label").is_some());
}

#[gpui::test]
async fn hidden_panel_with_badge_renders_count_badge(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_label = Some("7".into()));
    add_panel(&workspace, panel, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool_window_button_left_0").is_some());
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].badge, Some(7));
}

#[gpui::test]
async fn bar_renders_surface_selectors_for_tool_window_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool_window_bar_left").is_some());
    assert!(cx.debug_bounds("tool_window_bar_empty_area_left").is_some());
}

#[gpui::test]
async fn tool_window_bars_paint_the_background_image_on_rounded_opaque_surfaces(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = bars_workspace(cx).await;
    let left_panel = badge_panel(cx, DockPosition::Left, 100);
    let right_panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, left_panel, cx);
    add_panel(&workspace, right_panel, cx);
    set_editor_and_tools_background_image(cx, true);

    let (scale, viewport, backdrops, quads, sprites, radius, background) =
        cx.update(|window, cx| {
            let colors = cx.theme().colors();
            (
                window.scale_factor(),
                window.viewport_size(),
                window.painted_backdrops(),
                window.painted_quads(),
                window.painted_polychrome_sprites(),
                WorkspaceSettings::get_global(cx).islands.corner_radius,
                gpui::Background::from(colors.background),
            )
        });
    let radius = radius.as_f32() * scale;
    let expected_image_bounds = expected_background_image_bounds(viewport, scale);
    let mut image_key = None;
    let mut full_tile = None;
    for (side, bar_selector) in [
        ("left", "tool_window_bar_left"),
        ("right", "tool_window_bar_right"),
    ] {
        let bar = cx
            .debug_bounds(bar_selector)
            .unwrap_or_else(|| panic!("the {side} bar is painted"));
        for point in [bar.left_center(), bar.center(), bar.right_center()] {
            assert!(
                !backdrops
                    .iter()
                    .any(|backdrop| backdrop.bounds.contains(&point.scale(scale))),
                "the {side} bar is opaque, not glass"
            );
        }
        let bar = bar.scale(scale);
        let fill = quads
            .iter()
            .find(|quad| quad.bounds == bar && quad.background == background)
            .unwrap_or_else(|| panic!("the {side} bar paints the theme background"));
        assert!(
            fill.background
                .as_solid()
                .is_some_and(|color| color.a >= 0.9),
            "the {side} bar fill must be opaque"
        );
        for corner in [
            fill.corner_radii.top_left.0,
            fill.corner_radii.top_right.0,
            fill.corner_radii.bottom_left.0,
            fill.corner_radii.bottom_right.0,
        ] {
            assert!(
                (corner - radius).abs() <= 1.,
                "the {side} bar fill is rounded to {radius}: {:?}",
                fill.corner_radii
            );
        }
        let image = sprites
            .iter()
            .find(|sprite| sprite.content_mask.bounds == bar)
            .unwrap_or_else(|| panic!("the {side} bar repaints the background image"));
        assert_eq!(
            image.bounds, expected_image_bounds,
            "the {side} bar paints the whole scaled image under its clip"
        );
        assert!(
            expected_image_bounds.left() <= bar.left()
                && expected_image_bounds.top() <= bar.top()
                && expected_image_bounds.right() >= bar.right()
                && expected_image_bounds.bottom() >= bar.bottom(),
            "the scaled image covers the {side} bar: image {:?}, bar {bar:?}",
            expected_image_bounds
        );
        assert!(
            image.order > fill.order,
            "the {side} bar image is painted over its fill"
        );
        let bar_center = bar.center();
        let source_column = ((bar_center.x.0 - image.bounds.origin.x.0) / image.bounds.size.width.0
            * 4.)
            .floor() as i32;
        let expected_column = match side {
            "left" => 0,
            "right" => 3,
            _ => unreachable!(),
        };
        assert_eq!(
            source_column, expected_column,
            "the {side} bar samples the {expected_column} column of the multicolor 4x4 image"
        );
        for corner in [
            image.content_mask.corner_radii.top_left.0,
            image.content_mask.corner_radii.top_right.0,
            image.content_mask.corner_radii.bottom_left.0,
            image.content_mask.corner_radii.bottom_right.0,
        ] {
            assert!(
                (corner - radius).abs() <= 1.,
                "the {side} bar image is clipped to its rounded bounds: {:?}",
                image.content_mask.corner_radii
            );
        }
        let tile = image.tile.bounds;
        assert_eq!(
            tile.size,
            gpui::size(gpui::DevicePixels(4), gpui::DevicePixels(4)),
            "the {side} bar samples all 4x4 opaque source pixels for Scale"
        );
        if let Some(expected) = full_tile {
            assert_eq!(
                tile, expected,
                "the {side} bar samples the same full source tile as the other layers"
            );
        } else {
            full_tile = Some(tile);
        }
        let key = (image.tile.texture_id, image.tile.tile_id);
        if let Some(expected) = image_key {
            assert_eq!(key, expected, "both bars paint the same background image");
        } else {
            image_key = Some(key);
        }
    }
    let full_tile = full_tile.expect("the bars paint the background image");
    let (texture_id, tile_id) = image_key.expect("the bars paint the background image");
    let mut image_layers = 0;
    for sprite in sprites
        .iter()
        .filter(|sprite| sprite.tile.texture_id == texture_id && sprite.tile.tile_id == tile_id)
    {
        image_layers += 1;
        assert_eq!(
            sprite.bounds, expected_image_bounds,
            "Project, the editor and the bars paint one full Scale image rect"
        );
        assert_eq!(
            sprite.tile.bounds, full_tile,
            "Project, the editor and the bars sample the complete 4x4 source tile"
        );
        assert!(
            sprite
                .content_mask
                .bounds
                .intersects(&expected_image_bounds),
            "a background image layer stays clipped inside its element bounds"
        );
    }
    assert!(
        image_layers >= 2,
        "the background image is painted by more than one layer"
    );
}

#[gpui::test]
async fn bar_without_background_image_keeps_its_opaque_rounded_fill(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);

    let (scale, backdrops, quads, sprites, radius, background) = cx.update(|window, cx| {
        let colors = cx.theme().colors();
        (
            window.scale_factor(),
            window.painted_backdrops(),
            window.painted_quads(),
            window.painted_polychrome_sprites(),
            WorkspaceSettings::get_global(cx).islands.corner_radius,
            gpui::Background::from(colors.background),
        )
    });
    let bar = cx
        .debug_bounds("tool_window_bar_left")
        .expect("left bar is painted")
        .scale(scale);
    assert!(
        !backdrops
            .iter()
            .any(|backdrop| backdrop.bounds.contains(&bar.center())),
        "without a background image the bar is opaque, not glass"
    );
    let fill = quads
        .iter()
        .find(|quad| quad.bounds == bar && quad.background == background)
        .expect("without an image the bar paints the theme background");
    assert!(
        fill.background
            .as_solid()
            .is_some_and(|color| color.a >= 0.9),
        "the no-image bar fill must be opaque"
    );
    assert!(
        (fill.corner_radii.top_left.0 - radius.as_f32() * scale).abs() <= 1.,
        "the no-image bar keeps its rounded shape"
    );
    assert!(
        !sprites
            .iter()
            .any(|sprite| sprite.content_mask.bounds == bar),
        "without an image the bar paints no image over its fill"
    );
}

#[gpui::test]
async fn reduced_transparency_keeps_the_bar_background_image_on_its_opaque_surface(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    set_editor_and_tools_background_image(cx, true);
    cx.set_reduce_transparency(true);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let bar = cx
        .debug_bounds("tool_window_bar_left")
        .expect("left bar is painted");
    let (scale, viewport, backdrops, quads, sprites, radius, background) =
        cx.update(|window, cx| {
            let colors = cx.theme().colors();
            (
                window.scale_factor(),
                window.viewport_size(),
                window.painted_backdrops(),
                window.painted_quads(),
                window.painted_polychrome_sprites(),
                WorkspaceSettings::get_global(cx).islands.corner_radius,
                gpui::Background::from(colors.background),
            )
        });
    let expected_image_bounds = expected_background_image_bounds(viewport, scale);
    let bar = bar.scale(scale);
    assert!(
        !backdrops
            .iter()
            .any(|backdrop| backdrop.bounds.contains(&bar.center())),
        "reduce transparency must leave no glass over the left bar"
    );
    let fill = quads
        .iter()
        .find(|quad| quad.bounds == bar && quad.background == background)
        .expect("the bar paints its opaque theme background");
    assert!(
        fill.background
            .as_solid()
            .is_some_and(|color| color.a >= 0.9),
        "reduce transparency keeps the bar opaque"
    );
    assert!(
        (fill.corner_radii.top_left.0 - radius.as_f32() * scale).abs() <= 1.,
        "the reduced-transparency bar keeps its rounded shape"
    );
    let image = sprites
        .iter()
        .find(|sprite| sprite.content_mask.bounds == bar)
        .expect("reduce transparency still paints the background image on the bar");
    assert!(
        image.order > fill.order,
        "the background image sits over the opaque fill"
    );
    assert!(
        (image.content_mask.corner_radii.top_left.0 - radius.as_f32() * scale).abs() <= 1.,
        "the reduced-transparency bar image keeps the rounded mask"
    );
    assert_eq!(
        image.bounds, expected_image_bounds,
        "reduce transparency paints the full scaled image under the bar clip"
    );
    assert_eq!(
        image.tile.bounds.size,
        gpui::size(gpui::DevicePixels(4), gpui::DevicePixels(4)),
        "reduce transparency keeps all opaque source pixels visible for Scale"
    );
}

#[gpui::test]
async fn tool_window_bars_use_the_project_editor_divider_on_both_sides_and_layouts(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = bars_workspace(cx).await;
    let left_panel = badge_panel(cx, DockPosition::Left, 100);
    let right_panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, left_panel, cx);
    add_panel(&workspace, right_panel, cx);

    for islands_enabled in [true, false] {
        cx.update(|window, cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.workspace.islands.get_or_insert_default().enabled =
                        Some(islands_enabled);
                });
            });
            window.refresh();
        });
        cx.run_until_parked();

        let (scale, quads, border_variant, border) = cx.update(|window, cx| {
            let colors = cx.theme().colors();
            (
                window.scale_factor(),
                window.painted_quads(),
                colors.border_variant,
                colors.border,
            )
        });
        let expected_color = if islands_enabled {
            border_variant
        } else {
            border
        };
        for (side, bar_selector, button_selector, divider_selector) in [
            (
                "left",
                "tool_window_bar_left",
                "tool_window_button_left_0",
                "tool_window_bar_divider_left",
            ),
            (
                "right",
                "tool_window_bar_right",
                "tool_window_button_right_0",
                "tool_window_bar_divider_right",
            ),
        ] {
            let bar = cx
                .debug_bounds(bar_selector)
                .unwrap_or_else(|| panic!("the {side} bar is painted"));
            let button = cx
                .debug_bounds(button_selector)
                .unwrap_or_else(|| panic!("the {side} bar button is painted"));
            let divider = cx
                .debug_bounds(divider_selector)
                .unwrap_or_else(|| panic!("the {side} bar divider is painted"));
            match side {
                "left" => {
                    assert_eq!(button.left(), bar.left());
                    assert_eq!(bar.right() - button.right(), px(1.));
                }
                "right" => {
                    assert_eq!(button.right(), bar.right());
                    assert_eq!(button.left() - bar.left(), px(1.));
                }
                _ => unreachable!(),
            }
            assert_eq!(divider.size.width, crate::dock::DOCK_DIVIDER_WIDTH);
            assert_eq!(divider.top() - bar.top(), px(12.));
            assert_eq!(bar.bottom() - divider.bottom(), px(12.));
            match side {
                "left" => assert_eq!(divider.right(), bar.right()),
                "right" => assert_eq!(divider.left(), bar.left()),
                _ => unreachable!(),
            }
            let divider = divider.scale(scale);
            let quad = quads
                .iter()
                .find(|quad| quad.bounds == divider)
                .unwrap_or_else(|| panic!("the {side} bar divider paints a quad"));
            assert_eq!(
                quad.background.as_solid(),
                Some(expected_color),
                "the {side} bar divider matches the project/editor divider colour"
            );
            assert!(
                quad.corner_radii.top_left.0 > 0.5 && quad.corner_radii.bottom_right.0 > 0.5,
                "the {side} bar divider is a rounded capsule"
            );
            let bar = bar.scale(scale);
            assert!(
                !quads.iter().any(|quad| {
                    quad.bounds == bar
                        && (quad.border_widths.right.0 > 0. || quad.border_widths.left.0 > 0.)
                }),
                "the {side} bar keeps no full-height hairline border"
            );
        }
    }
}

#[gpui::test]
async fn right_bar_empty_area_selector_exists_when_panel_exists(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("tool_window_bar_empty_area_right")
            .is_some()
    );
}

#[gpui::test]
async fn panel_starts_open_setting_marks_dock_open_and_button_open(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.starts_open = true);
    add_panel(&workspace, panel, cx);
    cx.run_until_parked();
    let open = workspace.read_with(cx, |workspace, cx| workspace.left_dock().read(cx).is_open());
    assert!(open);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].state, ToolWindowButtonState::Open);
}

#[gpui::test]
async fn test_panel_with_icon_exposes_icon_and_title_in_buttons(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel =
        cx.new(|cx| TestPanel::new_with_icon(DockPosition::Left, 100, IconName::GitBranch, cx));
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].icon, IconName::GitBranch);
    assert_eq!(buttons[0].name, "Test");
}

#[gpui::test]
async fn test_panel_without_icon_is_not_in_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = cx.new(|cx| TestPanel::new(DockPosition::Left, 100, cx));
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert!(buttons.is_empty());
}

#[gpui::test]
async fn zed_icon_style_is_used_for_rendered_buttons(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon = Some(IconName::GitBranch));
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    let settings = ToolWindowBarsSettings {
        icon_style: ToolWindowIconStyle::Zed,
        ..non_named_settings(20.)
    };
    assert_eq!(
        tool_window_icon(buttons[0].icon, &settings),
        IconName::GitBranch
    );
}

#[gpui::test]
async fn tool_window_bar_lists_each_dock_panel_in_its_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    for (position, priority) in [
        (DockPosition::Left, 100),
        (DockPosition::Bottom, 200),
        (DockPosition::Right, 300),
    ] {
        let panel = badge_panel(cx, position, priority);
        add_panel(&workspace, panel, cx);
    }
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool_window_button_left_0").is_some());
    assert!(cx.debug_bounds("tool_window_button_bottom_0").is_some());
    assert!(cx.debug_bounds("tool_window_button_right_0").is_some());
}

#[gpui::test]
async fn more_button_menu_describes_dock_panels_when_built(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    let docks = workspace.read_with(cx, |workspace, _| {
        vec![
            workspace.left_dock().clone(),
            workspace.bottom_dock().clone(),
            workspace.right_dock().clone(),
        ]
    });
    let mut menu = None;
    workspace.update_in(cx, |_workspace, window, cx| {
        menu = Some(ContextMenu::build(window, cx, move |menu, window, cx| {
            more_tool_windows_menu(menu, &docks, window, cx)
        }));
    });
    assert!(menu.is_some());
}

#[gpui::test]
async fn panel_handle_icon_label_is_exposed_to_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    panel.update(cx, |panel, _| panel.icon_label = Some("42".into()));
    add_panel(&workspace, panel.clone(), cx);
    workspace.update_in(cx, |_workspace, window, cx| {
        assert_eq!(
            panel.read(cx).icon_label(window, cx),
            Some("42".to_string())
        );
    });
}

#[gpui::test]
async fn bar_dock_buttons_use_bottom_dock_when_position_bottom(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Bottom, 100);
    add_panel(&workspace, panel, cx);
    let bar = make_bar(&workspace, ToolWindowBarSide::Left, cx);
    let bottom_id = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().entity_id());
    bar.read_with(cx, |bar, _| {
        assert_eq!(
            bar.bottom_group_dock().map(|dock| dock.entity_id()),
            Some(bottom_id)
        );
    });
    let buttons = dock_buttons_for(&workspace, DockPosition::Bottom, cx);
    assert_eq!(buttons.len(), 1);
}

#[gpui::test]
async fn buttons_for_multiple_priority_panels_follow_dock_order(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let high = badge_panel(cx, DockPosition::Left, 300);
    high.update(cx, |panel, _| panel.icon_tooltip = "High");
    let low = badge_panel(cx, DockPosition::Left, 100);
    low.update(cx, |panel, _| panel.icon_tooltip = "Low");
    add_panel(&workspace, low, cx);
    add_panel(&workspace, high, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert_eq!(buttons[0].name, "Low");
    assert_eq!(buttons[1].name, "High");
}
