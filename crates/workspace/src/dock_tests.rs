use super::test::TestPanel;
use super::*;
use crate::persistence::model::DockData;
use crate::tests::init_test;
use fs::FakeFs;
use gpui::{AppContext, TestAppContext, VisualTestContext};
use project::Project;
use std::sync::Arc;

async fn workspace_window(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let project = Project::test(fs, [], cx).await;
    cx.add_window_view(|window, cx| Workspace::test_new(project, window, cx))
}

fn add_test_panel(
    workspace: &Entity<Workspace>,
    position: DockPosition,
    priority: u32,
    cx: &mut VisualTestContext,
) -> Entity<TestPanel> {
    let panel = cx.new(|cx| TestPanel::new(position, priority, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx);
    });
    cx.run_until_parked();
    panel
}

fn panel_handle<C: AppContext>(dock: &Entity<Dock>, cx: &C) -> Arc<dyn PanelHandle> {
    dock.read_with(cx, |dock, _| {
        dock.panel_handles()
            .next()
            .cloned()
            .expect("dock has a panel handle")
    })
}

macro_rules! dock_position_conversion_tests {
    ($($name:ident: $settings:expr, $terminal:expr, $label:expr, $key:expr, $axis:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let position = DockPosition::from($settings);
                assert_eq!(position, DockPosition::from($terminal));
                assert_eq!(position.label(), $label);
                assert_eq!(position.key(), $key);
                assert_eq!(position.axis(), $axis);
                let round_trip: settings::DockPosition = position.into();
                assert_eq!(round_trip, $settings);
            }
        )*
    };
}

dock_position_conversion_tests! {
    left_dock_position_maps_label_key_axis_and_round_trips: settings::DockPosition::Left, TerminalDockPosition::Left, "Left", "left", Axis::Horizontal;
    bottom_dock_position_maps_label_key_axis_and_round_trips: settings::DockPosition::Bottom, TerminalDockPosition::Bottom, "Bottom", "bottom", Axis::Vertical;
    right_dock_position_maps_label_key_axis_and_round_trips: settings::DockPosition::Right, TerminalDockPosition::Right, "Right", "right", Axis::Horizontal;
}

macro_rules! dock_position_label_tests {
    ($($name:ident: $position:expr, $label:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($position.label(), $label);
            }
        )*
    };
}

dock_position_label_tests! {
    left_dock_position_label_is_left: DockPosition::Left, "Left";
    bottom_dock_position_label_is_bottom: DockPosition::Bottom, "Bottom";
    right_dock_position_label_is_right: DockPosition::Right, "Right";
}

macro_rules! dock_position_key_tests {
    ($($name:ident: $position:expr, $key:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($position.key(), $key);
            }
        )*
    };
}

dock_position_key_tests! {
    left_dock_position_key_is_lowercase_left: DockPosition::Left, "left";
    bottom_dock_position_key_is_lowercase_bottom: DockPosition::Bottom, "bottom";
    right_dock_position_key_is_lowercase_right: DockPosition::Right, "right";
}

macro_rules! dock_position_axis_tests {
    ($($name:ident: $position:expr, $axis:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!($position.axis(), $axis);
            }
        )*
    };
}

dock_position_axis_tests! {
    left_dock_position_axis_is_horizontal: DockPosition::Left, Axis::Horizontal;
    bottom_dock_position_axis_is_vertical: DockPosition::Bottom, Axis::Vertical;
    right_dock_position_axis_is_horizontal: DockPosition::Right, Axis::Horizontal;
}

macro_rules! terminal_dock_position_conversion_tests {
    ($($name:ident: $terminal:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(DockPosition::from($terminal), $expected);
            }
        )*
    };
}

terminal_dock_position_conversion_tests! {
    terminal_left_position_converts_to_left_dock: TerminalDockPosition::Left, DockPosition::Left;
    terminal_bottom_position_converts_to_bottom_dock: TerminalDockPosition::Bottom, DockPosition::Bottom;
    terminal_right_position_converts_to_right_dock: TerminalDockPosition::Right, DockPosition::Right;
}

macro_rules! settings_dock_position_conversion_tests {
    ($($name:ident: $position:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(DockPosition::from($position), $expected);
                let settings_position: settings::DockPosition = $expected.into();
                assert_eq!(settings_position, $position);
            }
        )*
    };
}

settings_dock_position_conversion_tests! {
    settings_left_position_maps_to_left_dock: settings::DockPosition::Left, DockPosition::Left;
    settings_bottom_position_maps_to_bottom_dock: settings::DockPosition::Bottom, DockPosition::Bottom;
    settings_right_position_maps_to_right_dock: settings::DockPosition::Right, DockPosition::Right;
}

macro_rules! panel_size_key_tests {
    ($($name:ident: $workspace:expr, $panel:expr, $position:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(panel_size_state_key($workspace, $panel, $position), $expected);
            }
        )*
    };
}

panel_size_key_tests! {
    left_panel_size_key_has_no_suffix: "workspace", "Terminal", DockPosition::Left, "workspace:Terminal";
    right_panel_size_key_has_no_suffix: "workspace", "Terminal", DockPosition::Right, "workspace:Terminal";
    bottom_panel_size_key_has_bottom_suffix: "workspace", "Terminal", DockPosition::Bottom, "workspace:Terminal:bottom";
    empty_workspace_left_panel_key_keeps_colon: "", "ProjectPanel", DockPosition::Left, ":ProjectPanel";
    colon_in_workspace_id_is_preserved_before_bottom_suffix: "a:b", "ProjectPanel", DockPosition::Bottom, "a:b:ProjectPanel:bottom";
    panel_key_with_colons_is_preserved: "ws", "a:b", DockPosition::Bottom, "ws:a:b:bottom";
}

#[test]
fn left_and_right_panel_size_keys_match() {
    assert_eq!(
        panel_size_state_key("ws", "Terminal", DockPosition::Left),
        panel_size_state_key("ws", "Terminal", DockPosition::Right)
    );
}

#[test]
fn bottom_panel_size_key_is_distinct_from_side_keys() {
    assert_ne!(
        panel_size_state_key("ws", "Terminal", DockPosition::Bottom),
        panel_size_state_key("ws", "Terminal", DockPosition::Left)
    );
}

#[test]
fn panel_size_keys_for_distinct_panels_differ() {
    assert_ne!(
        panel_size_state_key("ws", "Terminal", DockPosition::Left),
        panel_size_state_key("ws", "ProjectPanel", DockPosition::Left)
    );
}

#[test]
fn divider_edge_offset_is_zero_without_centered_gutter() {
    assert_eq!(dock_divider_edge_offset(false), px(0.));
}

#[test]
fn divider_edge_offset_pulls_left_by_half_divider_width_when_centered() {
    assert_eq!(dock_divider_edge_offset(true), -DOCK_DIVIDER_HALF_WIDTH);
    assert_eq!(dock_divider_edge_offset(true), px(-1.));
}

macro_rules! divider_inset_tests {
    ($($name:ident: $position:expr, $centered:expr, $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(dock_divider_handle_inset($position, $centered), $expected);
            }
        )*
    };
}

divider_inset_tests! {
    left_divider_inset_without_islands_is_one_pixel: DockPosition::Left, false, px(1.);
    right_divider_inset_without_islands_is_three_pixels: DockPosition::Right, false, px(3.);
    bottom_divider_inset_without_islands_is_three_pixels: DockPosition::Bottom, false, px(3.);
    left_divider_inset_with_islands_is_two_pixels: DockPosition::Left, true, px(2.);
    right_divider_inset_with_islands_is_two_pixels: DockPosition::Right, true, px(2.);
    bottom_divider_inset_with_islands_is_two_pixels: DockPosition::Bottom, true, px(2.);
}

#[test]
fn resize_handle_is_three_times_the_visible_divider_width() {
    assert_eq!(RESIZE_HANDLE_SIZE, DOCK_DIVIDER_WIDTH * 3.);
}

#[test]
fn divider_half_width_is_half_of_the_divider_width() {
    assert_eq!(DOCK_DIVIDER_HALF_WIDTH, DOCK_DIVIDER_WIDTH / 2.);
}

#[test]
fn divider_handle_inset_stays_within_the_dock_for_all_positions() {
    for position in [
        DockPosition::Left,
        DockPosition::Bottom,
        DockPosition::Right,
    ] {
        let inset = dock_divider_handle_inset(position, false);
        assert!(inset >= px(0.) && inset <= RESIZE_HANDLE_SIZE);
    }
}

#[test]
fn panel_size_state_default_has_no_size_or_flex() {
    let state = PanelSizeState::default();
    assert_eq!(state.size, None);
    assert_eq!(state.flex, None);
}

#[test]
fn panel_size_state_deserializes_missing_flex_as_none() {
    let state: PanelSizeState = serde_json::from_str(r#"{"size": 240.0}"#).expect("state parses");
    assert_eq!(state.size.map(f32::from), Some(240.));
    assert_eq!(state.flex, None);
}

#[test]
fn panel_size_state_round_trips_through_json() {
    let state = PanelSizeState {
        size: Some(px(320.)),
        flex: Some(0.45),
    };
    let json = serde_json::to_string(&state).expect("state serializes");
    let restored: PanelSizeState = serde_json::from_str(&json).expect("state deserializes");
    assert_eq!(restored.size, state.size);
    assert_eq!(restored.flex, state.flex);
}

#[test]
fn panel_size_state_equality_compares_size_and_flex() {
    let base = PanelSizeState {
        size: Some(px(200.)),
        flex: None,
    };
    assert_eq!(
        base,
        PanelSizeState {
            size: Some(px(200.)),
            flex: None
        }
    );
    assert_ne!(
        base,
        PanelSizeState {
            size: Some(px(201.)),
            flex: None
        }
    );
    assert_ne!(
        base,
        PanelSizeState {
            size: Some(px(200.)),
            flex: Some(0.5)
        }
    );
}

#[test]
fn restore_state_finished_has_no_pending_data() {
    let state = DockRestoreState::Finished;
    assert!(state.pending().is_none());
}

#[test]
fn restore_state_restoring_returns_pending_data() {
    let data = DockData {
        visible: true,
        active_panel: Some("Terminal".into()),
        zoom: false,
    };
    let state = DockRestoreState::Restoring {
        pending: Some(data),
    };
    assert_eq!(
        state
            .pending()
            .and_then(|pending| pending.active_panel.clone()),
        Some("Terminal".to_string())
    );
    assert_eq!(state.pending().map(|pending| pending.visible), Some(true));
}

#[test]
fn restore_state_restoring_without_pending_returns_none() {
    let state = DockRestoreState::Restoring { pending: None };
    assert!(state.pending().is_none());
}

#[test]
fn restore_state_discard_pending_clears_restoring_data() {
    let mut state = DockRestoreState::Restoring {
        pending: Some(DockData {
            visible: true,
            active_panel: None,
            zoom: false,
        }),
    };
    state.discard_pending();
    assert!(state.pending().is_none());
    assert!(matches!(state, DockRestoreState::Restoring { .. }));
}

#[test]
fn restore_state_discard_pending_leaves_finished_state_alone() {
    let mut state = DockRestoreState::Finished;
    state.discard_pending();
    assert!(state.pending().is_none());
    assert!(matches!(state, DockRestoreState::Finished));
}

#[test]
fn panel_header_action_new_stores_fields() {
    let action = PanelHeaderAction::new(
        "expand-all",
        ui::IconName::ExpandAll,
        "Expand All",
        Box::new(crate::dock::test::ToggleTestPanel),
    );
    assert_eq!(action.id, "expand-all");
    assert_eq!(action.icon, ui::IconName::ExpandAll);
    assert_eq!(action.tooltip, "Expand All");
}

#[test]
fn panel_header_action_clone_keeps_metadata() {
    let action = PanelHeaderAction::new(
        "collapse-all",
        ui::IconName::CollapseAll,
        "Collapse All",
        Box::new(crate::dock::test::ToggleTestPanel),
    );
    let clone = action.clone();
    assert_eq!(clone.id, action.id);
    assert_eq!(clone.icon, action.icon);
    assert_eq!(clone.tooltip, action.tooltip);
}

#[test]
fn panel_header_action_clone_keeps_the_same_action() {
    let action = PanelHeaderAction::new(
        "toggle",
        ui::IconName::TerminalAlt,
        "Toggle",
        Box::new(crate::dock::test::ToggleTestPanel),
    );
    let clone = action.clone();
    assert!(clone.action.partial_eq(&crate::dock::test::ToggleTestPanel));
    assert!(
        action
            .action
            .partial_eq(&crate::dock::test::ToggleTestPanel)
    );
}

#[test]
fn panel_header_action_actions_do_not_match_other_actions() {
    let action = PanelHeaderAction::new(
        "toggle",
        ui::IconName::TerminalAlt,
        "Toggle",
        Box::new(crate::dock::test::ToggleTestPanel),
    );
    assert!(!action.action.partial_eq(&crate::ToggleLeftDock));
}

#[gpui::test]
async fn divider_colors_come_from_the_theme(cx: &mut TestAppContext) {
    let (_workspace, cx) = workspace_window(cx).await;
    cx.update(|_, cx| {
        let colors = cx.theme().colors();
        assert_eq!(dock_divider_color(cx), colors.border);
        assert_eq!(dock_divider_hover_color(cx), colors.border_focused);
        assert_eq!(dock_divider_active_color(cx), colors.text_accent);
    });
}

#[gpui::test]
async fn left_dock_starts_closed_and_empty(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        assert_eq!(dock.position(), DockPosition::Left);
        assert!(!dock.is_open());
        assert_eq!(dock.panels_len(), 0);
        assert_eq!(dock.active_panel_index(), None);
        assert!(dock.active_panel().is_none());
        assert!(dock.visible_panel().is_none());
        assert!(dock.active_panel_size().is_none());
    });
}

#[gpui::test]
async fn bottom_dock_starts_closed_and_empty(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.bottom_dock().read(cx);
        assert_eq!(dock.position(), DockPosition::Bottom);
        assert!(!dock.is_open());
        assert_eq!(dock.panels_len(), 0);
        assert_eq!(dock.active_panel_index(), None);
    });
}

#[gpui::test]
async fn right_dock_starts_closed_and_empty(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.right_dock().read(cx);
        assert_eq!(dock.position(), DockPosition::Right);
        assert!(!dock.is_open());
        assert_eq!(dock.panels_len(), 0);
        assert_eq!(dock.active_panel_index(), None);
    });
}

#[gpui::test]
async fn set_open_true_marks_active_panel_active(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
        assert!(dock.is_open());
    });
    assert!(panel.read_with(cx, |panel, _| panel.active));
}

#[gpui::test]
async fn set_open_false_marks_active_panel_inactive(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
    });
    assert!(panel.read_with(cx, |panel, _| panel.active));
    dock.update_in(cx, |dock, window, cx| {
        dock.set_open(false, window, cx);
        assert!(!dock.is_open());
    });
    assert!(!panel.read_with(cx, |panel, _| panel.active));
}

#[gpui::test]
async fn set_open_without_state_change_keeps_openings_stable(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.set_open(true, window, cx);
        assert_eq!(dock.openings, 1);
        dock.set_open(true, window, cx);
        assert_eq!(dock.openings, 1);
        dock.set_open(false, window, cx);
        assert_eq!(dock.openings, 1);
        dock.set_open(false, window, cx);
        assert_eq!(dock.openings, 1);
    });
}

#[gpui::test]
async fn reopening_dock_increments_openings(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.set_open(true, window, cx);
        dock.set_open(false, window, cx);
        dock.set_open(true, window, cx);
        assert_eq!(dock.openings, 2);
    });
}

#[gpui::test]
async fn changing_open_state_discards_pending_restoration(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.restoration = DockRestoreState::Restoring {
            pending: Some(DockData {
                visible: true,
                active_panel: Some("Missing".into()),
                zoom: false,
            }),
        };
        dock.set_open(true, window, cx);
        assert!(dock.restoration.pending().is_none());
    });
}

#[gpui::test]
async fn activate_panel_switches_active_flags_between_panels(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let first = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let second = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        assert_eq!(dock.active_panel_index(), Some(0));
        assert!(first.read(cx).active);
        assert!(!second.read(cx).active);
        dock.activate_panel(1, window, cx);
        assert_eq!(dock.active_panel_index(), Some(1));
        assert!(!first.read(cx).active);
        assert!(second.read(cx).active);
    });
}

#[gpui::test]
async fn activate_panel_with_same_index_does_not_toggle_active_flag(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        panel.update(cx, |panel, _| panel.active = false);
        dock.activate_panel(0, window, cx);
        assert_eq!(dock.active_panel_index(), Some(0));
    });
    assert!(!panel.read_with(cx, |panel, _| panel.active));
}

#[gpui::test]
async fn active_panel_returns_activated_panel_handle(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
    });
    let active_id = dock.read_with(cx, |dock, _| {
        dock.active_panel().map(|panel| panel.panel_id())
    });
    assert_eq!(active_id, Some(panel.entity_id()));
}

#[gpui::test]
async fn visible_panel_is_none_until_dock_opens(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        assert!(dock.visible_panel().is_none());
        dock.set_open(true, window, cx);
        assert!(dock.visible_panel().is_some());
    });
}

#[gpui::test]
async fn add_panel_sorts_entries_by_activation_priority(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _high = add_test_panel(&workspace, DockPosition::Left, 300, cx);
    let _low = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let _middle = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.read_with(cx, |dock, cx| {
        let priorities = dock
            .panel_handles()
            .map(|panel| panel.activation_priority(cx))
            .collect::<Vec<_>>();
        assert_eq!(priorities, vec![100, 200, 300]);
    });
}

#[gpui::test]
async fn add_panel_before_active_shifts_active_index(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let active = add_test_panel(&workspace, DockPosition::Left, 300, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
    });
    let _middle = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    dock.read_with(cx, |dock, _| {
        assert_eq!(dock.active_panel_index(), Some(1));
        assert_eq!(
            dock.active_panel().map(|panel| panel.panel_id()),
            Some(active.entity_id())
        );
    });
}

#[gpui::test]
async fn add_panel_after_active_keeps_active_index(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let active = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
    });
    let _later = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    dock.read_with(cx, |dock, _| {
        assert_eq!(dock.active_panel_index(), Some(0));
        assert_eq!(
            dock.active_panel().map(|panel| panel.panel_id()),
            Some(active.entity_id())
        );
    });
}

#[gpui::test]
async fn panel_for_id_finds_added_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.read_with(cx, |dock, _| {
        let found = dock
            .panel_for_id(panel.entity_id())
            .expect("panel is found");
        assert_eq!(found.panel_id(), panel.entity_id());
        assert!(dock.panel_for_id(EntityId::from(u64::MAX)).is_none());
    });
}

#[gpui::test]
async fn panel_lookup_helpers_find_the_test_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.read_with(cx, |dock, cx| {
        assert_eq!(
            dock.panel_index_for_persistent_name("TestPanel", cx),
            Some(0)
        );
        assert_eq!(dock.panel_index_for_persistent_name("Missing", cx), None);
        assert_eq!(dock.panel_index_for_proto_id(PanelId::AssistantPanel), None);
        assert!(dock.panel::<TestPanel>().is_some());
        assert_eq!(dock.panel_index_for_type::<TestPanel>(), Some(0));
        assert_eq!(
            dock.panel::<TestPanel>().map(|panel| panel.entity_id()),
            Some(dock.panel_handles().next().unwrap().panel_id())
        );
    });
}

#[gpui::test]
async fn first_enabled_panel_index_is_zero_for_enabled_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update(cx, |dock, cx| {
        assert_eq!(dock.first_enabled_panel_idx(cx).unwrap(), 0);
    });
}

#[gpui::test]
async fn first_enabled_panel_index_errors_for_empty_left_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update(cx, |dock, cx| {
        let error = dock.first_enabled_panel_idx(cx).unwrap_err();
        assert!(format!("{error}").contains("Left dock"));
    });
}

#[gpui::test]
async fn first_enabled_panel_index_errors_for_empty_bottom_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update(cx, |dock, cx| {
        let error = dock.first_enabled_panel_idx(cx).unwrap_err();
        assert!(format!("{error}").contains("Bottom dock"));
    });
}

#[gpui::test]
async fn first_enabled_panel_index_errors_for_empty_right_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let dock = workspace.read_with(cx, |workspace, _| workspace.right_dock().clone());
    dock.update(cx, |dock, cx| {
        let error = dock.first_enabled_panel_idx(cx).unwrap_err();
        assert!(format!("{error}").contains("Right dock"));
    });
}

#[gpui::test]
async fn remove_panel_returns_false_for_absent_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| TestPanel::new(DockPosition::Left, 100, cx));
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        assert!(!dock.remove_panel(&panel, window, cx));
        assert_eq!(dock.panels_len(), 0);
    });
}

#[gpui::test]
async fn remove_panel_before_active_shifts_active_index_down(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let first = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let second = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(1, window, cx);
        assert!(dock.remove_panel(&first, window, cx));
        assert_eq!(dock.active_panel_index(), Some(0));
        assert_eq!(
            dock.active_panel().map(|panel| panel.panel_id()),
            Some(second.entity_id())
        );
    });
}

#[gpui::test]
async fn remove_panel_after_active_keeps_active_index(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let first = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let second = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        assert!(dock.remove_panel(&second, window, cx));
        assert_eq!(dock.active_panel_index(), Some(0));
        assert_eq!(
            dock.active_panel().map(|panel| panel.panel_id()),
            Some(first.entity_id())
        );
    });
}

#[gpui::test]
async fn remove_active_panel_clears_selection_and_closes_dock(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
        assert!(dock.remove_panel(&panel, window, cx));
        assert_eq!(dock.active_panel_index(), None);
        assert!(dock.active_panel().is_none());
        assert!(!dock.is_open());
        assert_eq!(dock.panels_len(), 0);
    });
}

#[gpui::test]
async fn stored_panel_size_falls_back_to_panel_default_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        assert_eq!(
            dock.stored_panel_size(handle.as_ref(), window, cx),
            Some(px(300.))
        );
    });
}

#[gpui::test]
async fn set_panel_size_state_updates_stored_state(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update(cx, |dock, cx| {
        assert!(dock.set_panel_size_state(
            handle.as_ref(),
            PanelSizeState {
                size: Some(px(410.)),
                flex: None,
            },
            cx
        ));
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref()),
            Some(PanelSizeState {
                size: Some(px(410.)),
                flex: None
            })
        );
    });
}

#[gpui::test]
async fn set_panel_size_state_returns_false_for_unknown_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| TestPanel::new(DockPosition::Left, 100, cx));
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update(cx, |dock, cx| {
        assert!(!dock.set_panel_size_state(
            &panel,
            PanelSizeState {
                size: Some(px(200.)),
                flex: None
            },
            cx
        ));
    });
}

#[gpui::test]
async fn stored_active_panel_size_is_none_while_closed(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        assert_eq!(dock.stored_active_panel_size(window, cx), None);
        assert_eq!(dock.active_panel_size(), None);
    });
}

#[gpui::test]
async fn stored_active_panel_size_uses_stored_size_when_open(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
        dock.set_panel_size_state(
            handle.as_ref(),
            PanelSizeState {
                size: Some(px(260.)),
                flex: None,
            },
            cx,
        );
        assert_eq!(dock.stored_active_panel_size(window, cx), Some(px(260.)));
        assert_eq!(
            dock.active_panel_size(),
            Some(PanelSizeState {
                size: Some(px(260.)),
                flex: None
            })
        );
    });
}

#[gpui::test]
async fn resize_panel_sizes_updates_active_panel_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.resize_panel_sizes(Some(px(180.)), None, window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(px(180.))
        );
    });
}

#[gpui::test]
async fn resize_panel_sizes_clamps_to_resize_handle_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.resize_panel_sizes(Some(px(1.)), None, window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(RESIZE_HANDLE_SIZE)
        );
    });
}

#[gpui::test]
async fn resize_panel_sizes_rounds_fractional_pixels(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.resize_panel_sizes(Some(px(180.4)), None, window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(px(180.))
        );
    });
}

#[gpui::test]
async fn reset_panel_sizes_resets_dock_panels_to_default_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.resize_panel_sizes(Some(px(180.)), None, window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(px(180.))
        );
        dock.reset_panel_sizes(window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(px(300.))
        );
        assert_eq!(
            dock.stored_panel_size(handle.as_ref(), window, cx),
            Some(px(300.))
        );
    });
}

#[gpui::test]
async fn reset_panel_sizes_clears_size_when_dock_resizes_individually(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.workspace.resize_all_panels_in_dock = Some(Vec::new());
        });
    });
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.resize_panel_sizes(Some(px(180.)), None, window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(px(180.))
        );
        dock.reset_panel_sizes(window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            None
        );
        assert_eq!(
            dock.stored_panel_size(handle.as_ref(), window, cx),
            Some(px(300.))
        );
    });
}

#[gpui::test]
async fn resize_all_panels_in_dock_resizes_fixed_panels_together(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let first = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let second = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.workspace.resize_all_panels_in_dock = Some(vec![settings::DockPosition::Left]);
        });
    });
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.resize_panel_sizes(Some(px(240.)), None, window, cx);
        for panel in [&first, &second] {
            assert_eq!(
                dock.stored_panel_size_state(panel)
                    .and_then(|state| state.size),
                Some(px(240.))
            );
        }
    });
}

#[gpui::test]
async fn toggle_panel_flexible_size_switches_to_flex_state(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    panel.update(cx, |panel, _| panel.flexible = false);
    dock.update_in(cx, |dock, window, cx| {
        assert!(!panel.read(cx).flexible);
        dock.toggle_panel_flexible_size(&panel, None, Some(0.625), window, cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.flex),
            Some(0.625)
        );
    });
    assert!(panel.read_with(cx, |panel, _| panel.flexible));
}

#[gpui::test]
async fn toggle_panel_flexible_size_switches_back_to_size_state(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    panel.update(cx, |panel, _| panel.flexible = true);
    dock.update_in(cx, |dock, window, cx| {
        dock.toggle_panel_flexible_size(&panel, Some(px(220.)), None, window, cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(220.))
        );
    });
    assert!(!panel.read_with(cx, |panel, _| panel.flexible));
}

#[gpui::test]
async fn clamp_panel_size_clamps_stored_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.set_panel_size_state(
            handle.as_ref(),
            PanelSizeState {
                size: Some(px(500.)),
                flex: None,
            },
            cx,
        );
        dock.clamp_panel_size(px(400.), window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(px(394.))
        );
    });
}

#[gpui::test]
async fn clamp_panel_size_clamps_default_size_when_unset(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.clamp_panel_size(px(200.), window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(px(194.))
        );
    });
}

#[gpui::test]
async fn clamp_panel_size_never_goes_below_resize_handle(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    let handle = panel_handle(&dock, cx);
    dock.update_in(cx, |dock, window, cx| {
        dock.set_panel_size_state(
            handle.as_ref(),
            PanelSizeState {
                size: Some(px(300.)),
                flex: None,
            },
            cx,
        );
        dock.clamp_panel_size(px(2.), window, cx);
        assert_eq!(
            dock.stored_panel_size_state(handle.as_ref())
                .and_then(|state| state.size),
            Some(RESIZE_HANDLE_SIZE)
        );
    });
}

#[gpui::test]
async fn clamp_panel_size_skips_flexible_horizontal_panels(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    panel.update(cx, |panel, _| panel.flexible = true);
    dock.update_in(cx, |dock, window, cx| {
        dock.set_panel_size_state(
            &panel,
            PanelSizeState {
                size: Some(px(500.)),
                flex: None,
            },
            cx,
        );
        dock.clamp_panel_size(px(100.), window, cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel)
                .and_then(|state| state.size),
            Some(px(500.))
        );
    });
}

#[gpui::test]
async fn bottom_dock_flexible_panel_resizes_by_stored_size(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| TestPanel::new_flexible(DockPosition::Bottom, 100, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(panel.clone(), window, cx);
    });
    cx.run_until_parked();
    let dock = workspace.read_with(cx, |workspace, _| workspace.bottom_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.resize_panel_sizes(Some(px(150.)), Some(0.5), window, cx);
        assert_eq!(
            dock.stored_panel_size_state(&panel),
            Some(PanelSizeState {
                size: Some(px(150.)),
                flex: None
            })
        );
    });
}

#[gpui::test]
async fn set_panel_zoomed_zooms_target_and_unzooms_others(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let first = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let second = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    second.update(cx, |panel, _| panel.zoomed = true);
    let view = first.to_any();
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_panel_zoomed(&view, true, window, cx);
    });
    assert!(first.read_with(cx, |panel, _| panel.zoomed));
    assert!(!second.read_with(cx, |panel, _| panel.zoomed));
}

#[gpui::test]
async fn zoom_out_clears_zoomed_state_for_all_panels(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let first = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let second = add_test_panel(&workspace, DockPosition::Left, 200, cx);
    first.update(cx, |panel, _| panel.zoomed = true);
    second.update(cx, |panel, _| panel.zoomed = true);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.zoom_out(window, cx);
    });
    assert!(!first.read_with(cx, |panel, _| panel.zoomed));
    assert!(!second.read_with(cx, |panel, _| panel.zoomed));
}

#[gpui::test]
async fn zoomed_panel_is_none_when_dock_is_closed(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    panel.update(cx, |panel, _| panel.zoomed = true);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        assert!(dock.zoomed_panel(window, cx).is_none());
    });
}

#[gpui::test]
async fn zoomed_panel_returns_active_zoomed_panel_when_open(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    panel.update(cx, |panel, _| panel.zoomed = true);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.activate_panel(0, window, cx);
        dock.set_open(true, window, cx);
        assert_eq!(
            dock.zoomed_panel(window, cx).map(|panel| panel.panel_id()),
            Some(panel.entity_id())
        );
    });
}

#[gpui::test]
async fn restore_serialized_state_applies_visible_active_and_zoom(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.restore_serialized_state(
            DockData {
                visible: true,
                active_panel: Some("TestPanel".into()),
                zoom: true,
            },
            window,
            cx,
        );
        assert!(dock.is_open());
        assert_eq!(dock.active_panel_index(), Some(0));
        assert!(dock.restoration.pending().is_none());
    });
    assert!(panel.read_with(cx, |panel, _| panel.zoomed));
}

#[gpui::test]
async fn restore_serialized_state_waits_for_missing_active_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.restore_serialized_state(
            DockData {
                visible: true,
                active_panel: Some("Missing".into()),
                zoom: false,
            },
            window,
            cx,
        );
        assert!(dock.is_open());
        assert!(dock.restoration.pending().is_some());
        assert_eq!(dock.active_panel_index(), None);
    });
}

#[gpui::test]
async fn restore_serialized_state_after_finish_skips_missing_active_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.finish_restoration();
        dock.restore_serialized_state(
            DockData {
                visible: true,
                active_panel: Some("Missing".into()),
                zoom: false,
            },
            window,
            cx,
        );
        assert!(!dock.is_open());
        assert_eq!(dock.active_panel_index(), None);
    });
}

#[gpui::test]
async fn restore_serialized_state_after_finish_applies_existing_panel(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.finish_restoration();
        dock.restore_serialized_state(
            DockData {
                visible: true,
                active_panel: Some("TestPanel".into()),
                zoom: false,
            },
            window,
            cx,
        );
        assert!(dock.is_open());
        assert_eq!(dock.active_panel_index(), Some(0));
    });
}

#[gpui::test]
async fn finish_restoration_clears_pending_restoring_data(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    let dock = workspace.read_with(cx, |workspace, _| workspace.left_dock().clone());
    dock.update_in(cx, |dock, window, cx| {
        dock.restore_serialized_state(
            DockData {
                visible: true,
                active_panel: Some("Missing".into()),
                zoom: false,
            },
            window,
            cx,
        );
        assert!(dock.restoration.pending().is_some());
        dock.finish_restoration();
        assert!(dock.restoration.pending().is_none());
        assert!(dock.is_open());
    });
}

#[gpui::test]
async fn move_to_next_position_cycles_left_to_bottom_to_right(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| TestPanel::new(DockPosition::Left, 100, cx));
    workspace.update_in(cx, |_, window, cx| {
        PanelHandle::move_to_next_position(&panel, window, cx);
        assert_eq!(panel.read(cx).position, DockPosition::Bottom);
        PanelHandle::move_to_next_position(&panel, window, cx);
        assert_eq!(panel.read(cx).position, DockPosition::Right);
        PanelHandle::move_to_next_position(&panel, window, cx);
        assert_eq!(panel.read(cx).position, DockPosition::Left);
    });
}

#[gpui::test]
async fn move_to_next_position_from_bottom_goes_to_right(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let panel = cx.new(|cx| TestPanel::new(DockPosition::Bottom, 100, cx));
    workspace.update_in(cx, |_, window, cx| {
        PanelHandle::move_to_next_position(&panel, window, cx);
        assert_eq!(panel.read(cx).position, DockPosition::Right);
    });
}

#[gpui::test]
async fn toggle_action_matches_dock_position(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    workspace.read_with(cx, |workspace, cx| {
        assert!(
            workspace
                .left_dock()
                .read(cx)
                .toggle_action()
                .partial_eq(&crate::ToggleLeftDock)
        );
        assert!(
            workspace
                .bottom_dock()
                .read(cx)
                .toggle_action()
                .partial_eq(&crate::ToggleBottomDock)
        );
        assert!(
            workspace
                .right_dock()
                .read(cx)
                .toggle_action()
                .partial_eq(&crate::ToggleRightDock)
        );
    });
}

#[gpui::test]
async fn open_dock_renders_resize_handle_and_content_selectors(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.left_dock().update(cx, |dock, cx| {
            dock.activate_panel(0, window, cx);
            dock.set_open(true, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("dock_divider_left").is_some());
    assert!(cx.debug_bounds("dock_resize_handle_left").is_some());
    assert!(cx.debug_bounds("tool_window_left").is_some());
    assert!(cx.debug_bounds("tool_window_content_left").is_some());
}

#[gpui::test]
async fn closed_dock_renders_no_resize_handle(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let _panel = add_test_panel(&workspace, DockPosition::Left, 100, cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.left_dock().update(cx, |dock, cx| {
            dock.set_open(false, window, cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("dock_resize_handle_left").is_none());
    assert!(cx.debug_bounds("dock_divider_left").is_none());
}

#[gpui::test]
async fn openings_count_is_zero_before_first_open(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    workspace.read_with(cx, |workspace, cx| {
        assert_eq!(workspace.left_dock().read(cx).openings, 0);
        assert_eq!(workspace.bottom_dock().read(cx).openings, 0);
        assert_eq!(workspace.right_dock().read(cx).openings, 0);
    });
}

#[gpui::test]
async fn resizable_is_true_when_no_modal_or_zoom_layer(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    workspace.read_with(cx, |workspace, cx| {
        let dock = workspace.left_dock().read(cx);
        assert!(dock.resizable(cx));
    });
}

#[gpui::test]
async fn panel_uses_flexible_width_only_on_horizontal_docks(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_window(cx).await;
    let flexible_panel = cx.new(|cx| TestPanel::new_flexible(DockPosition::Left, 100, cx));
    let fixed_panel = cx.new(|cx| TestPanel::new(DockPosition::Left, 101, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_panel(flexible_panel.clone(), window, cx);
        workspace.add_panel(fixed_panel.clone(), window, cx);
        assert!(panel_uses_flexible_width(
            DockPosition::Left,
            &flexible_panel,
            window,
            cx
        ));
        assert!(panel_uses_flexible_width(
            DockPosition::Right,
            &flexible_panel,
            window,
            cx
        ));
        assert!(!panel_uses_flexible_width(
            DockPosition::Bottom,
            &flexible_panel,
            window,
            cx
        ));
        assert!(!panel_uses_flexible_width(
            DockPosition::Left,
            &fixed_panel,
            window,
            cx
        ));
    });
}
