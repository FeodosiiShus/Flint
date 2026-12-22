use super::*;
use crate::dock::{DockPosition, Panel, PanelEvent, test::TestPanel};
use crate::tests::init_test;
use crate::{MultiWorkspace, Workspace};
use fs::FakeFs;
use gpui::{EventEmitter, Modifiers, TestAppContext, VisualTestContext, div, point};
use project::Project;
use settings::{SettingsStore, UiDensity};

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
        icon_size: px(icon_size),
        show_names: false,
    }
}

fn named_settings(icon_size: f32) -> ToolWindowBarsSettings {
    ToolWindowBarsSettings {
        show_names: true,
        ..non_named_settings(icon_size)
    }
}

macro_rules! stripe_metrics_tests {
    ($($name:ident: $settings:expr, $bw:expr, $bh:expr, $fw:expr, $fh:expr, $radius:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let metrics = ToolWindowButtonMetrics::new(&$settings);
                assert_eq!(metrics.box_width, px($bw));
                assert_eq!(metrics.box_height, px($bh));
                assert_eq!(metrics.fill_width, px($fw));
                assert_eq!(metrics.fill_height, px($fh));
                assert_eq!(metrics.fill_insets, Edges::all(px(4.)));
                assert_eq!(metrics.radius, px($radius));
            }
        )*
    };
}

stripe_metrics_tests! {
    stripe_metrics_at_16px_icon: non_named_settings(16.), 32., 32., 24., 24., 4.;
    stripe_metrics_at_20px_icon: non_named_settings(20.), 38., 38., 30., 30., 6.;
    named_stripe_metrics_at_16px_icon: named_settings(16.), 60., 48., 52., 40., 4.;
    named_stripe_metrics_at_20px_icon: named_settings(20.), 60., 54., 52., 46., 6.;
}

#[test]
fn stripe_metrics_match_bar_width_for_every_icon_size() {
    for icon_size in [16., 20.] {
        let settings = non_named_settings(icon_size);
        let metrics = ToolWindowButtonMetrics::new(&settings);
        assert_eq!(metrics.box_width, settings.bar_width());
    }
}

#[test]
fn stripe_metrics_fill_fits_inside_the_box() {
    for icon_size in [16., 20.] {
        for show_names in [false, true] {
            let settings = ToolWindowBarsSettings {
                show_names,
                ..non_named_settings(icon_size)
            };
            let metrics = ToolWindowButtonMetrics::new(&settings);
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

#[test]
fn compact_mode_shrinks_the_corner_radius() {
    let compact = ToolWindowButtonMetrics::new(&non_named_settings(16.));
    let standard = ToolWindowButtonMetrics::new(&non_named_settings(20.));
    assert_eq!(compact.radius, px(4.));
    assert_eq!(standard.radius, px(6.));
}

macro_rules! label_lines_metrics_tests {
    ($($name:ident: $settings:expr, $lines:expr, $extra:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let base = ToolWindowButtonMetrics::new(&$settings);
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
    zero_label_lines_do_not_grow_the_button: named_settings(20.), 0, 0.;
    one_label_line_does_not_grow_the_button: named_settings(20.), 1, 0.;
    two_label_lines_add_one_label_height: named_settings(20.), 2, 13.;
    three_label_lines_add_two_label_heights: named_settings(20.), 3, 26.;
    four_label_lines_add_three_label_heights: named_settings(20.), 4, 39.;
    compact_button_grows_by_one_label_height_for_two_lines: named_settings(16.), 2, 13.;
    compact_button_grows_by_two_label_heights_for_three_lines: named_settings(16.), 3, 26.;
}

macro_rules! icon_mapping_tests {
    ($($name:ident: $zed_icon:expr, $standard:expr, $compact:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(
                    tool_window_icon($zed_icon, &non_named_settings(20.)),
                    $standard
                );
                assert_eq!(
                    tool_window_icon($zed_icon, &non_named_settings(16.)),
                    $compact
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
fn unmapped_icons_stay_unchanged_in_both_densities() {
    for icon_size in [16., 20.] {
        let settings = non_named_settings(icon_size);
        for icon in [IconName::Plus, IconName::Settings, IconName::Bell] {
            assert_eq!(tool_window_icon(icon, &settings), icon);
        }
    }
}

fn test_fills() -> StripeFills {
    let colors = ThemeColors::dark();
    StripeFills {
        hover: colors.ghost_element_hover,
        pressed: colors.ghost_element_active,
    }
}

fn more_trigger(settings: &ToolWindowBarsSettings) -> MoreToolWindowsTrigger {
    MoreToolWindowsTrigger::new(
        ToolWindowButtonMetrics::new(settings),
        IconName::Ellipsis,
        IconSize::Small,
        test_fills(),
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
fn more_trigger_uses_theme_icon_colors_and_the_given_fills() {
    let colors = ThemeColors::light();
    let fills = test_fills();
    let trigger = MoreToolWindowsTrigger::new(
        ToolWindowButtonMetrics::new(&non_named_settings(20.)),
        IconName::Ellipsis,
        IconSize::Small,
        fills,
        &colors,
    );
    assert_eq!(trigger.icon_color, colors.icon);
    assert_eq!(trigger.disabled_icon_color, colors.icon_disabled);
    assert_eq!(trigger.hover_background, fills.hover);
    assert_eq!(trigger.pressed_background, fills.pressed);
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

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = tool_window_bar_test_only, no_json)]
struct ToggleNumberedPanel(u32);

fn toggle_numbered_panel(
    workspace: &mut Workspace,
    action: &ToggleNumberedPanel,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    for dock in workspace.all_docks().map(Clone::clone) {
        let target = dock
            .read(cx)
            .panel_handles()
            .enumerate()
            .find(|(_, panel)| panel.activation_priority(cx) == action.0)
            .map(|(index, panel)| (index, panel.activation_focus_handle(cx)));
        let Some((index, focus_handle)) = target else {
            continue;
        };
        dock.update(cx, |dock, cx| {
            dock.activate_panel(index, window, cx);
            dock.set_open(true, window, cx);
        });
        window.focus(&focus_handle, cx);
    }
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
        Box::new(ToggleNumberedPanel(self.priority))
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

const IMAGE_OPACITY: f32 = 0.2;

fn blurred_background_image() -> std::sync::Arc<gpui::RenderImage> {
    let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba([0x40, 0x50, 0x60, 0xff]));
    std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)]))
}

fn set_editor_and_tools_background_image(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let editor_and_tools = ui::BackgroundImagePaintLayer {
            image: test_background_image(),
            blurred: blurred_background_image(),
            opacity: IMAGE_OPACITY,
            mode: ui::BackgroundImageMode::Scale,
            alignment: ui::BackgroundImageAlignment::Center,
        };
        ui::BackgroundImageLayers::set_window(
            window.window_handle().window_id(),
            ui::WindowBackgroundImages {
                editor_and_tools: Some(editor_and_tools),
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

struct PaintedBar {
    bounds: gpui::Bounds<gpui::ScaledPixels>,
    corner_radius: f32,
    scale: f32,
    viewport: gpui::Size<Pixels>,
    backdrops: Vec<gpui::Backdrop>,
    quads: Vec<gpui::Quad>,
    sprites: Vec<gpui::PolychromeSprite>,
}

impl PaintedBar {
    fn capture(selector: &'static str, cx: &mut VisualTestContext) -> Self {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"));
        cx.update(|window, cx| {
            let scale = window.scale_factor();
            Self {
                bounds: bounds.scale(scale),
                corner_radius: ui::IslandMetrics::current(cx).corner_radius.as_f32() * scale,
                scale,
                viewport: window.viewport_size(),
                backdrops: window.painted_backdrops(),
                quads: window.painted_quads(),
                sprites: window.painted_polychrome_sprites(),
            }
        })
    }

    fn fill(&self, color: Hsla) -> Option<&gpui::Quad> {
        self.quads.iter().find(|quad| {
            quad.bounds == self.bounds && quad.background == gpui::Background::from(color)
        })
    }

    fn picture(&self) -> Option<&gpui::PolychromeSprite> {
        self.sprites
            .iter()
            .find(|sprite| sprite.content_mask.bounds == self.bounds)
    }

    fn has_backdrop(&self) -> bool {
        self.backdrops
            .iter()
            .any(|backdrop| backdrop.bounds.intersects(&self.bounds))
    }

    fn assert_rounded(&self, corners: gpui::Corners<gpui::ScaledPixels>) {
        for corner in [
            corners.top_left,
            corners.top_right,
            corners.bottom_left,
            corners.bottom_right,
        ] {
            assert!(
                (corner.0 - self.corner_radius).abs() <= 1.,
                "rounded to {}: {corners:?}",
                self.corner_radius
            );
        }
    }
}

fn theme_colors(cx: &mut VisualTestContext) -> (Hsla, Hsla) {
    cx.update(|_, cx| {
        let colors = cx.theme().colors();
        (colors.background, colors.editor_background)
    })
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
    assert_eq!((buttons[0].position_key, buttons[0].index), ("left", 0));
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
async fn dock_buttons_keep_the_panel_icon_before_artwork_mapping(cx: &mut TestAppContext) {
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

fn click_action(button: &ToolWindowButton, cx: &mut VisualTestContext) -> Box<dyn Action> {
    cx.update(|window, cx| {
        stripe_click_action(
            button.panel.as_ref(),
            &button.dock,
            button.state,
            window,
            cx,
        )
    })
}

#[gpui::test]
async fn hidden_panel_button_uses_panel_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert!(click_action(&buttons[0], cx).partial_eq(&ToggleNumberedPanel(100)));
}

#[gpui::test]
async fn visible_panel_button_uses_dock_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Left, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Left, cx);
    assert!(click_action(&buttons[0], cx).partial_eq(&crate::ToggleLeftDock));
}

#[gpui::test]
async fn bottom_dock_visible_panel_uses_bottom_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Bottom, 100);
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Bottom, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Bottom, cx);
    assert!(click_action(&buttons[0], cx).partial_eq(&crate::ToggleBottomDock));
}

#[gpui::test]
async fn right_dock_visible_panel_uses_right_toggle_action(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    open_dock(&workspace, DockPosition::Right, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Right, cx);
    assert!(click_action(&buttons[0], cx).partial_eq(&crate::ToggleRightDock));
}

#[gpui::test]
async fn dock_buttons_of_the_bottom_dock_are_keyed_to_it(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Bottom, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Bottom, cx);
    assert_eq!((buttons[0].position_key, buttons[0].index), ("bottom", 0));
}

#[gpui::test]
async fn dock_buttons_of_the_right_dock_are_keyed_to_it(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Right, 100);
    add_panel(&workspace, panel, cx);
    let buttons = dock_buttons_for(&workspace, DockPosition::Right, cx);
    assert_eq!((buttons[0].position_key, buttons[0].index), ("right", 0));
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
    assert_eq!((buttons[0].position_key, buttons[0].index), ("left", 0));
    assert_eq!((buttons[1].position_key, buttons[1].index), ("left", 1));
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
async fn tool_window_bars_are_static_glass_over_the_frame_picture(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let left_panel = badge_panel(cx, DockPosition::Left, 100);
    let right_panel = badge_panel(cx, DockPosition::Right, 200);
    add_panel(&workspace, left_panel, cx);
    add_panel(&workspace, right_panel, cx);
    set_editor_and_tools_background_image(cx);
    let (background, editor_background) = theme_colors(cx);

    for selector in ["tool_window_bar_left", "tool_window_bar_right"] {
        let bar = PaintedBar::capture(selector, cx);
        assert!(!bar.has_backdrop(), "{selector} blurs nothing at run time");
        let base = bar
            .fill(background)
            .unwrap_or_else(|| panic!("{selector} starts from the opaque frame colour"));
        let picture = bar
            .picture()
            .unwrap_or_else(|| panic!("{selector} repaints the frame picture"));
        let tint = bar
            .fill(editor_background.opacity(ui::GLASS_TINT))
            .unwrap_or_else(|| panic!("{selector} tints the picture"));
        assert!(base.order < picture.order, "{selector}");
        assert!(picture.order < tint.order, "{selector}");
        bar.assert_rounded(base.corner_radii);
        bar.assert_rounded(picture.content_mask.corner_radii);
        bar.assert_rounded(tint.corner_radii);
        assert_eq!(
            picture.bounds,
            expected_background_image_bounds(bar.viewport, bar.scale),
            "{selector} lines its picture up with the frame behind it"
        );
        assert_eq!(
            picture.tile.bounds.size,
            gpui::size(gpui::DevicePixels(1), gpui::DevicePixels(1)),
            "{selector} paints the blurred copy of the picture"
        );
        assert!(
            (picture.opacity - ui::frame_image_opacity(IMAGE_OPACITY)).abs() < 0.001,
            "{selector} paints the picture as strongly as the frame does"
        );
    }
}

#[gpui::test]
async fn bar_without_background_image_is_tinted_frame_colour(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    let (background, editor_background) = theme_colors(cx);

    let bar = PaintedBar::capture("tool_window_bar_left", cx);
    assert!(!bar.has_backdrop());
    let base = bar.fill(background).expect("the opaque frame colour");
    let tint = bar
        .fill(editor_background.opacity(ui::GLASS_TINT))
        .expect("the glass tint");
    assert!(base.order < tint.order);
    assert!(bar.picture().is_none());
}

#[gpui::test]
async fn reduced_transparency_paints_the_bar_opaque(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let panel = badge_panel(cx, DockPosition::Left, 100);
    add_panel(&workspace, panel, cx);
    set_editor_and_tools_background_image(cx);
    cx.set_reduce_transparency(true);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (_, editor_background) = theme_colors(cx);

    let bar = PaintedBar::capture("tool_window_bar_left", cx);
    assert!(!bar.has_backdrop());
    let fill = bar.fill(editor_background).expect("an opaque bar");
    bar.assert_rounded(fill.corner_radii);
    assert!(
        bar.fill(editor_background.opacity(ui::GLASS_TINT))
            .is_none()
    );
    assert!(bar.picture().is_none());
}

#[gpui::test]
async fn tool_window_bars_have_a_hairline_edge_and_no_divider(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    let left_panel = badge_panel(cx, DockPosition::Left, 100);
    let right_panel = badge_panel(cx, DockPosition::Right, 200);
    add_panel(&workspace, left_panel, cx);
    add_panel(&workspace, right_panel, cx);
    let hairline = cx.update(|_, cx| ui::ToolbarWidgetColors::on_frame(cx).hairline);

    assert!(
        cx.debug_bounds_with_prefix("tool_window_bar_divider")
            .is_empty()
    );
    for (bar_selector, button_selector) in [
        ("tool_window_bar_left", "tool_window_button_left_0"),
        ("tool_window_bar_right", "tool_window_button_right_0"),
    ] {
        let button = cx
            .debug_bounds(button_selector)
            .unwrap_or_else(|| panic!("{button_selector} is painted"));
        let bounds = cx
            .debug_bounds(bar_selector)
            .unwrap_or_else(|| panic!("{bar_selector} is painted"));
        assert_eq!(button.left(), bounds.left(), "{bar_selector}");
        assert_eq!(button.right(), bounds.right(), "{bar_selector}");

        let bar = PaintedBar::capture(bar_selector, cx);
        let edge = bar
            .quads
            .iter()
            .find(|quad| quad.bounds == bar.bounds && quad.border_color == hairline)
            .unwrap_or_else(|| panic!("{bar_selector} has a hairline edge"));
        for width in [
            edge.border_widths.top,
            edge.border_widths.right,
            edge.border_widths.bottom,
            edge.border_widths.left,
        ] {
            assert_eq!(width.0, bar.scale, "{bar_selector} is edged on every side");
        }
    }
}

fn shown_panel(
    workspace: &Entity<Workspace>,
    position: DockPosition,
    cx: &mut VisualTestContext,
) -> Option<usize> {
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.dock_at_position(position).read(cx);
        dock.active_panel_index().filter(|_| dock.is_open())
    })
}

#[gpui::test]
async fn every_bar_button_toggles_its_panel_in_each_density_and_scale(cx: &mut TestAppContext) {
    let (workspace, cx) = bars_workspace(cx).await;
    workspace.update(cx, |workspace, cx| {
        workspace.register_action(toggle_numbered_panel);
        cx.notify();
    });
    let buttons = [
        ("tool_window_button_left_0", DockPosition::Left, 0, 100),
        ("tool_window_button_left_1", DockPosition::Left, 1, 200),
        ("tool_window_button_bottom_0", DockPosition::Bottom, 0, 300),
        ("tool_window_button_right_0", DockPosition::Right, 0, 400),
    ];
    for (_, position, _, priority) in buttons {
        let panel = badge_panel(cx, position, priority);
        add_panel(&workspace, panel, cx);
    }

    for density in [UiDensity::Compact, UiDensity::Default] {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.ui_density = Some(density);
            });
        });
        for scale in [1., 1.5, 2.] {
            cx.simulate_scale_factor_change(scale);
            cx.run_until_parked();
            for (selector, position, index, _) in buttons {
                for expected in [Some(index), None] {
                    let button = cx
                        .debug_bounds(selector)
                        .unwrap_or_else(|| panic!("{selector} is painted"));
                    cx.simulate_click(button.center(), Modifiers::none());
                    cx.run_until_parked();
                    assert_eq!(
                        shown_panel(&workspace, position, cx),
                        expected,
                        "{selector} in {density:?} at {scale}x"
                    );
                }
            }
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
