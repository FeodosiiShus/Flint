use crate::Workspace;
use crate::focus_follows_mouse::FocusFollowsMouse as _;
use crate::persistence::model::DockData;
use crate::tool_window_header::{TOOL_WINDOW_GROUP, render_tool_window_header};
use crate::{DraggedDock, Event, FocusFollowsMouse, ModalLayer, Pane, WorkspaceSettings};
use anyhow::Context as _;
use client::proto;
use db::kvp::KeyValueStore;

use gpui::{
    Action, AnyView, App, Axis, Context, Entity, EntityId, EventEmitter, FocusHandle, Focusable,
    Hsla, IntoElement, KeyContext, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement,
    Render, StyleRefinement, Styled, Subscription, WeakEntity, Window, deferred, div, px,
};
use serde::{Deserialize, Serialize};
use settings::{
    Settings, SettingsContent, SettingsStore, TerminalDockPosition, update_settings_file,
};
use std::sync::Arc;
use ui::{
    BackgroundImageArea, BackgroundImageTarget, ContextMenu, StyledSurface as _, SurfaceMotion,
    background_image_layer, prelude::*, tool_window_is_glass,
};
use util::ResultExt as _;

pub(crate) const RESIZE_HANDLE_SIZE: Pixels = px(6.);
const ISLAND_TOOL_WINDOW_INSET: Pixels = px(3.);
pub(crate) const DOCK_DIVIDER_WIDTH: Pixels = px(2.);
const DOCK_DIVIDER_HALF_WIDTH: Pixels = px(1.);
const DOCK_DIVIDER_END_INSET: Pixels = px(12.);

pub(crate) fn dock_divider_color(cx: &App) -> Hsla {
    cx.theme().colors().border
}

pub(crate) fn dock_divider_hover_color(cx: &App) -> Hsla {
    cx.theme().colors().border_focused
}

pub(crate) fn dock_divider_active_color(cx: &App) -> Hsla {
    cx.theme().colors().text_accent
}

fn dock_divider_edge_offset(centered_in_gutter: bool) -> Pixels {
    if centered_in_gutter {
        -DOCK_DIVIDER_HALF_WIDTH
    } else {
        px(0.)
    }
}

fn dock_divider_handle_inset(position: DockPosition, centered_in_gutter: bool) -> Pixels {
    match position {
        DockPosition::Left if !centered_in_gutter => RESIZE_HANDLE_SIZE / 2. - DOCK_DIVIDER_WIDTH,
        DockPosition::Right | DockPosition::Bottom if !centered_in_gutter => {
            RESIZE_HANDLE_SIZE / 2.
        }
        DockPosition::Left | DockPosition::Right | DockPosition::Bottom => {
            RESIZE_HANDLE_SIZE / 2. - DOCK_DIVIDER_HALF_WIDTH
        }
    }
}

pub enum PanelEvent {
    ZoomIn,
    ZoomOut,
    Activate,
    Close,
}

pub use proto::PanelId;

pub struct PanelHeaderAction {
    pub id: &'static str,
    pub icon: ui::IconName,
    pub tooltip: &'static str,
    pub action: Box<dyn Action>,
}

impl PanelHeaderAction {
    pub fn new(
        id: &'static str,
        icon: ui::IconName,
        tooltip: &'static str,
        action: Box<dyn Action>,
    ) -> Self {
        Self {
            id,
            icon,
            tooltip,
            action,
        }
    }
}

impl Clone for PanelHeaderAction {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            icon: self.icon,
            tooltip: self.tooltip,
            action: self.action.boxed_clone(),
        }
    }
}

pub trait Panel: Focusable + EventEmitter<PanelEvent> + Render + Sized {
    fn persistent_name() -> &'static str;
    fn panel_key() -> &'static str;
    /// The `Focusable::focus_handle` root identifies the panel's subtree for containment checks
    /// and must be tracked by the panel's root element. This method returns the handle that should
    /// receive focus when the panel is activated, such as a filter, commit, or message editor; it
    /// must be a focus-tree descendant of the root or containment checks such as Zen-mode auto-close
    /// and toggle-focus will misbehave.
    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle(cx)
    }
    fn position(&self, window: &Window, cx: &App) -> DockPosition;
    fn position_is_valid(&self, position: DockPosition) -> bool;
    fn set_position(&mut self, position: DockPosition, window: &mut Window, cx: &mut Context<Self>);
    fn default_size(&self, window: &Window, cx: &App) -> Pixels;
    fn min_size(&self, _window: &Window, _cx: &App) -> Option<Pixels> {
        None
    }
    fn initial_size_state(&self, _window: &Window, _cx: &App) -> PanelSizeState {
        PanelSizeState::default()
    }
    fn size_state_changed(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn supports_flexible_size(&self) -> bool {
        false
    }
    fn has_flexible_size(&self, _window: &Window, _cx: &App) -> bool {
        false
    }
    fn set_flexible_size(
        &mut self,
        _flexible: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }
    fn icon(&self, window: &Window, cx: &App) -> Option<ui::IconName>;
    fn icon_tooltip(&self, window: &Window, cx: &App) -> Option<&'static str>;
    fn toggle_action(&self) -> Box<dyn Action>;
    fn icon_label(&self, _window: &Window, _: &App) -> Option<String> {
        None
    }
    fn is_zoomed(&self, _window: &Window, _cx: &App) -> bool {
        false
    }
    fn starts_open(&self, _window: &Window, _cx: &App) -> bool {
        false
    }
    fn set_zoomed(&mut self, _zoomed: bool, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn set_active(&mut self, _active: bool, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn pane(&self) -> Option<Entity<Pane>> {
        None
    }
    fn remote_id() -> Option<proto::PanelId> {
        None
    }
    fn activation_priority(&self) -> u32;
    fn enabled(&self, _cx: &App) -> bool {
        true
    }
    /// Returns metadata describing how to hide this panel's button by writing
    /// to user settings. Implementors should return `None` if the panel
    /// button cannot be hidden through settings.
    fn hide_button_setting(&self, _: &App) -> Option<HideButtonSetting> {
        None
    }
    fn header_actions(&self, _window: &Window, _cx: &App) -> Vec<PanelHeaderAction> {
        Vec::new()
    }
    fn header_content(&self, _window: &Window, _cx: &App) -> Option<AnyView> {
        None
    }
    /// Whether the tool window's island is Liquid Glass that blurs the window background behind
    /// it. A panel that reads like the editor, such as the Project panel, stays opaque instead.
    fn glass_background(&self, _cx: &App) -> bool {
        true
    }
}

pub trait PanelHandle: Send + Sync {
    fn panel_id(&self) -> EntityId;
    fn persistent_name(&self) -> &'static str;
    fn panel_key(&self) -> &'static str;
    fn position(&self, window: &Window, cx: &App) -> DockPosition;
    fn position_is_valid(&self, position: DockPosition, cx: &App) -> bool;
    fn set_position(&self, position: DockPosition, window: &mut Window, cx: &mut App);
    fn is_zoomed(&self, window: &Window, cx: &App) -> bool;
    fn set_zoomed(&self, zoomed: bool, window: &mut Window, cx: &mut App);
    fn set_active(&self, active: bool, window: &mut Window, cx: &mut App);
    fn remote_id(&self) -> Option<proto::PanelId>;
    fn pane(&self, cx: &App) -> Option<Entity<Pane>>;
    fn default_size(&self, window: &Window, cx: &App) -> Pixels;
    fn min_size(&self, window: &Window, cx: &App) -> Option<Pixels>;
    fn initial_size_state(&self, window: &Window, cx: &App) -> PanelSizeState;
    fn size_state_changed(&self, window: &mut Window, cx: &mut App);
    fn supports_flexible_size(&self, cx: &App) -> bool;
    fn has_flexible_size(&self, window: &Window, cx: &App) -> bool;
    fn set_flexible_size(&self, flexible: bool, window: &mut Window, cx: &mut App);
    fn icon(&self, window: &Window, cx: &App) -> Option<ui::IconName>;
    fn icon_tooltip(&self, window: &Window, cx: &App) -> Option<&'static str>;
    fn toggle_action(&self, window: &Window, cx: &App) -> Box<dyn Action>;
    fn icon_label(&self, window: &Window, cx: &App) -> Option<String>;
    fn panel_focus_handle(&self, cx: &App) -> FocusHandle;
    /// See `Panel::activation_focus_handle`.
    fn activation_focus_handle(&self, cx: &App) -> FocusHandle;
    fn to_any(&self) -> AnyView;
    fn activation_priority(&self, cx: &App) -> u32;
    fn enabled(&self, cx: &App) -> bool;
    fn hide_button_setting(&self, cx: &App) -> Option<HideButtonSetting>;
    fn header_actions(&self, window: &Window, cx: &App) -> Vec<PanelHeaderAction>;
    fn header_content(&self, window: &Window, cx: &App) -> Option<AnyView>;
    fn glass_background(&self, cx: &App) -> bool;
    fn move_to_next_position(&self, window: &mut Window, cx: &mut App) {
        let current_position = self.position(window, cx);
        let next_position = [
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ]
        .into_iter()
        .filter(|position| self.position_is_valid(*position, cx))
        .skip_while(|valid_position| *valid_position != current_position)
        .nth(1)
        .unwrap_or(DockPosition::Left);

        self.set_position(next_position, window, cx);
    }
}

impl<T> PanelHandle for Entity<T>
where
    T: Panel,
{
    fn panel_id(&self) -> EntityId {
        Entity::entity_id(self)
    }

    fn persistent_name(&self) -> &'static str {
        T::persistent_name()
    }

    fn panel_key(&self) -> &'static str {
        T::panel_key()
    }

    fn position(&self, window: &Window, cx: &App) -> DockPosition {
        self.read(cx).position(window, cx)
    }

    fn position_is_valid(&self, position: DockPosition, cx: &App) -> bool {
        self.read(cx).position_is_valid(position)
    }

    fn set_position(&self, position: DockPosition, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.set_position(position, window, cx))
    }

    fn is_zoomed(&self, window: &Window, cx: &App) -> bool {
        self.read(cx).is_zoomed(window, cx)
    }

    fn set_zoomed(&self, zoomed: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.set_zoomed(zoomed, window, cx))
    }

    fn set_active(&self, active: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.set_active(active, window, cx))
    }

    fn pane(&self, cx: &App) -> Option<Entity<Pane>> {
        self.read(cx).pane()
    }

    fn remote_id(&self) -> Option<PanelId> {
        T::remote_id()
    }

    fn default_size(&self, window: &Window, cx: &App) -> Pixels {
        self.read(cx).default_size(window, cx)
    }

    fn min_size(&self, window: &Window, cx: &App) -> Option<Pixels> {
        self.read(cx).min_size(window, cx)
    }

    fn initial_size_state(&self, window: &Window, cx: &App) -> PanelSizeState {
        self.read(cx).initial_size_state(window, cx)
    }

    fn size_state_changed(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.size_state_changed(window, cx))
    }

    fn supports_flexible_size(&self, cx: &App) -> bool {
        self.read(cx).supports_flexible_size()
    }

    fn has_flexible_size(&self, window: &Window, cx: &App) -> bool {
        self.read(cx).has_flexible_size(window, cx)
    }

    fn set_flexible_size(&self, flexible: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.set_flexible_size(flexible, window, cx))
    }

    fn icon(&self, window: &Window, cx: &App) -> Option<ui::IconName> {
        self.read(cx).icon(window, cx)
    }

    fn icon_tooltip(&self, window: &Window, cx: &App) -> Option<&'static str> {
        self.read(cx).icon_tooltip(window, cx)
    }

    fn toggle_action(&self, _: &Window, cx: &App) -> Box<dyn Action> {
        self.read(cx).toggle_action()
    }

    fn icon_label(&self, window: &Window, cx: &App) -> Option<String> {
        self.read(cx).icon_label(window, cx)
    }

    fn to_any(&self) -> AnyView {
        self.clone().into()
    }

    fn panel_focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }

    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).activation_focus_handle(cx)
    }

    fn activation_priority(&self, cx: &App) -> u32 {
        self.read(cx).activation_priority()
    }

    fn enabled(&self, cx: &App) -> bool {
        self.read(cx).enabled(cx)
    }

    fn hide_button_setting(&self, cx: &App) -> Option<HideButtonSetting> {
        self.read(cx).hide_button_setting(cx)
    }

    fn header_actions(&self, window: &Window, cx: &App) -> Vec<PanelHeaderAction> {
        self.read(cx).header_actions(window, cx)
    }

    fn header_content(&self, window: &Window, cx: &App) -> Option<AnyView> {
        self.read(cx).header_content(window, cx)
    }

    fn glass_background(&self, cx: &App) -> bool {
        self.read(cx).glass_background(cx)
    }
}

impl From<&dyn PanelHandle> for AnyView {
    fn from(val: &dyn PanelHandle) -> Self {
        val.to_any()
    }
}

/// A container with a fixed [`DockPosition`] adjacent to a certain widown edge.
/// Can contain multiple panels and show/hide itself with all contents.
pub struct Dock {
    position: DockPosition,
    panel_entries: Vec<PanelEntry>,
    workspace: WeakEntity<Workspace>,
    is_open: bool,
    active_panel_index: Option<usize>,
    focus_handle: FocusHandle,
    focus_follows_mouse: FocusFollowsMouse,
    restoration: DockRestoreState,
    zoom_layer_open: bool,
    modal_layer: Entity<ModalLayer>,
    /// How many times the user opened the dock, which tells each opening's motion from the last.
    /// A dock that a restored workspace opens has none and shows without motion.
    openings: usize,
    _subscriptions: [Subscription; 2],
}

enum DockRestoreState {
    Restoring { pending: Option<DockData> },
    Finished,
}

impl DockRestoreState {
    fn pending(&self) -> Option<&DockData> {
        match self {
            Self::Restoring { pending } => pending.as_ref(),
            Self::Finished => None,
        }
    }

    fn discard_pending(&mut self) {
        if let Self::Restoring { pending } = self {
            *pending = None;
        }
    }
}

impl Focusable for Dock {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DockPosition {
    Left,
    Bottom,
    Right,
}

impl From<settings::DockPosition> for DockPosition {
    fn from(value: settings::DockPosition) -> Self {
        match value {
            settings::DockPosition::Left => Self::Left,
            settings::DockPosition::Bottom => Self::Bottom,
            settings::DockPosition::Right => Self::Right,
        }
    }
}

impl Into<settings::DockPosition> for DockPosition {
    fn into(self) -> settings::DockPosition {
        match self {
            Self::Left => settings::DockPosition::Left,
            Self::Bottom => settings::DockPosition::Bottom,
            Self::Right => settings::DockPosition::Right,
        }
    }
}

impl From<TerminalDockPosition> for DockPosition {
    fn from(value: TerminalDockPosition) -> Self {
        match value {
            TerminalDockPosition::Left => DockPosition::Left,
            TerminalDockPosition::Bottom => DockPosition::Bottom,
            TerminalDockPosition::Right => DockPosition::Right,
        }
    }
}

impl DockPosition {
    fn label(&self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Bottom => "Bottom",
            Self::Right => "Right",
        }
    }

    pub(crate) fn key(&self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Bottom => "bottom",
            Self::Right => "right",
        }
    }

    pub fn axis(&self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Bottom => Axis::Vertical,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PanelSizeState {
    pub size: Option<Pixels>,
    #[serde(default)]
    pub flex: Option<f32>,
}

struct PanelEntry {
    panel: Arc<dyn PanelHandle>,
    size_state: PanelSizeState,
    _subscriptions: [Subscription; 4],
}

pub(crate) const PANEL_SIZE_STATE_KEY: &str = "dock_panel_size";
const BOTTOM_DOCK_PANEL_SIZE_STATE_KEY_SUFFIX: &str = ":bottom";

pub(crate) fn panel_size_state_key(
    workspace_id: &str,
    panel_key: &str,
    position: DockPosition,
) -> String {
    match position {
        DockPosition::Left | DockPosition::Right => format!("{workspace_id}:{panel_key}"),
        DockPosition::Bottom => {
            format!("{workspace_id}:{panel_key}{BOTTOM_DOCK_PANEL_SIZE_STATE_KEY_SUFFIX}")
        }
    }
}

fn panel_uses_flexible_width(
    position: DockPosition,
    panel: &dyn PanelHandle,
    window: &Window,
    cx: &App,
) -> bool {
    position.axis() == Axis::Horizontal && panel.has_flexible_size(window, cx)
}

fn resize_panel_entry(
    position: DockPosition,
    entry: &mut PanelEntry,
    size: Option<Pixels>,
    flex: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> (&'static str, PanelSizeState) {
    let size = size.map(|size| size.max(RESIZE_HANDLE_SIZE).round());
    let uses_flexible_width = panel_uses_flexible_width(position, entry.panel.as_ref(), window, cx);
    if uses_flexible_width {
        entry.size_state.flex = flex;
    } else {
        entry.size_state.size = size;
    }
    entry.panel.size_state_changed(window, cx);
    (entry.panel.panel_key(), entry.size_state)
}

impl Dock {
    pub fn new(
        position: DockPosition,
        modal_layer: Entity<ModalLayer>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let focus_handle = cx.focus_handle();
        let workspace = cx.entity();
        let dock = cx.new(|cx| {
            let focus_subscription =
                cx.on_focus(&focus_handle, window, |dock: &mut Dock, window, cx| {
                    if let Some(active_entry) = dock.active_panel_entry() {
                        active_entry
                            .panel
                            .activation_focus_handle(cx)
                            .focus(window, cx)
                    }
                });
            let zoom_subscription = cx.subscribe(&workspace, |dock, workspace, e: &Event, cx| {
                if matches!(e, Event::ZoomChanged) {
                    let is_zoomed = workspace.read(cx).zoomed.is_some();
                    dock.zoom_layer_open = is_zoomed;
                }
            });
            Self {
                position,
                workspace: workspace.downgrade(),
                panel_entries: Default::default(),
                active_panel_index: None,
                is_open: false,
                focus_handle: focus_handle.clone(),
                focus_follows_mouse: WorkspaceSettings::get_global(cx).focus_follows_mouse,
                _subscriptions: [focus_subscription, zoom_subscription],
                restoration: DockRestoreState::Restoring { pending: None },
                zoom_layer_open: false,
                modal_layer,
                openings: 0,
            }
        });

        cx.on_focus_in(&focus_handle, window, {
            let dock = dock.downgrade();
            move |workspace, window, cx| {
                let Some(dock) = dock.upgrade() else {
                    return;
                };
                let Some(panel) = dock.read(cx).active_panel() else {
                    return;
                };
                if panel.is_zoomed(window, cx) {
                    workspace.zoomed = Some(panel.to_any().downgrade());
                    workspace.zoomed_position = Some(position);
                } else {
                    workspace.zoomed = None;
                    workspace.zoomed_position = None;
                }
                cx.emit(Event::ZoomChanged);
                workspace.dismiss_zoomed_items_to_reveal(Some(position), window, cx);
            }
        })
        .detach();

        cx.observe_in(&dock, window, move |workspace, dock, window, cx| {
            if dock.read(cx).is_open()
                && let Some(panel) = dock.read(cx).active_panel()
                && panel.is_zoomed(window, cx)
            {
                workspace.zoomed = Some(panel.to_any().downgrade());
                workspace.zoomed_position = Some(position);
                cx.emit(Event::ZoomChanged);
                return;
            }
            if workspace.zoomed_position == Some(position) {
                workspace.zoomed = None;
                workspace.zoomed_position = None;
                cx.emit(Event::ZoomChanged);
            }
        })
        .detach();

        dock
    }

    pub fn position(&self) -> DockPosition {
        self.position
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    fn resizable(&self, cx: &App) -> bool {
        !(self.zoom_layer_open || self.modal_layer.read(cx).has_active_modal())
    }

    pub fn panel<T: Panel>(&self) -> Option<Entity<T>> {
        self.panel_entries
            .iter()
            .find_map(|entry| entry.panel.to_any().downcast().ok())
    }

    pub fn panel_index_for_type<T: Panel>(&self) -> Option<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.panel.to_any().downcast::<T>().is_ok())
    }

    pub fn panel_index_for_persistent_name(&self, ui_name: &str, _cx: &App) -> Option<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.panel.persistent_name() == ui_name)
    }

    pub fn panel_index_for_proto_id(&self, panel_id: PanelId) -> Option<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.panel.remote_id() == Some(panel_id))
    }

    pub fn panel_for_id(&self, panel_id: EntityId) -> Option<&Arc<dyn PanelHandle>> {
        self.panel_entries
            .iter()
            .find(|entry| entry.panel.panel_id() == panel_id)
            .map(|entry| &entry.panel)
    }

    pub fn first_enabled_panel_idx(&mut self, cx: &mut Context<Self>) -> anyhow::Result<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.panel.enabled(cx))
            .with_context(|| {
                format!(
                    "Couldn't find any enabled panel for the {} dock.",
                    self.position.label()
                )
            })
    }

    fn active_panel_entry(&self) -> Option<&PanelEntry> {
        self.active_panel_index
            .and_then(|index| self.panel_entries.get(index))
    }

    fn active_panel_entry_mut(&mut self) -> Option<&mut PanelEntry> {
        self.active_panel_index
            .and_then(|index| self.panel_entries.get_mut(index))
    }

    pub fn active_panel_index(&self) -> Option<usize> {
        self.active_panel_index
    }

    /// The island of the open tool window, sliding in from the dock's edge when the user just
    /// opened it.
    fn present_tool_window(&self, island: impl IntoElement, cx: &App) -> AnyElement {
        if self.openings == 0 {
            return island.into_any_element();
        }
        let from = match self.position {
            DockPosition::Left => AnimationDirection::FromLeft,
            DockPosition::Right => AnimationDirection::FromRight,
            DockPosition::Bottom => AnimationDirection::FromBottom,
        };
        SurfaceMotion::tool_window(from).present(("tool-window-opening", self.openings), island, cx)
    }

    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open != self.is_open {
            self.restoration.discard_pending();
            if open {
                self.openings += 1;
            }
        }
        self.set_open_internal(open, window, cx);
    }

    fn set_open_internal(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open != self.is_open {
            self.is_open = open;
            if let Some(active_panel) = self.active_panel_entry() {
                active_panel.panel.set_active(open, window, cx);
            }

            cx.notify();
        }
    }

    pub fn set_panel_zoomed(
        &mut self,
        panel: &AnyView,
        zoomed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for entry in &mut self.panel_entries {
            if entry.panel.panel_id() == panel.entity_id() {
                if zoomed != entry.panel.is_zoomed(window, cx) {
                    entry.panel.set_zoomed(zoomed, window, cx);
                }
            } else if entry.panel.is_zoomed(window, cx) {
                entry.panel.set_zoomed(false, window, cx);
            }
        }

        self.workspace
            .update(cx, |workspace, cx| {
                workspace.serialize_workspace(window, cx);
            })
            .ok();
        cx.notify();
    }

    pub fn zoom_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for entry in &mut self.panel_entries {
            if entry.panel.is_zoomed(window, cx) {
                entry.panel.set_zoomed(false, window, cx);
            }
        }
    }

    pub(crate) fn add_panel<T: Panel>(
        &mut self,
        panel: Entity<T>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let subscriptions = [
            cx.observe(&panel, |_, _, cx| cx.notify()),
            cx.observe_global_in::<SettingsStore>(window, {
                let workspace = workspace.clone();
                let panel = panel.clone();

                move |this, window, cx| {
                    let new_position = panel.read(cx).position(window, cx);
                    if new_position == this.position {
                        return;
                    }

                    let axis_changes = this.position.axis() != new_position.axis();
                    let Ok((new_dock, persisted_size_state)) =
                        workspace.update(cx, |workspace, cx| {
                            if panel.is_zoomed(window, cx) {
                                workspace.zoomed_position = Some(new_position);
                            }
                            let new_dock = match new_position {
                                DockPosition::Left => &workspace.left_dock,
                                DockPosition::Bottom => &workspace.bottom_dock,
                                DockPosition::Right => &workspace.right_dock,
                            }
                            .clone();
                            let persisted_size_state = axis_changes
                                .then(|| {
                                    workspace.persisted_panel_size_state(
                                        T::panel_key(),
                                        new_position,
                                        cx,
                                    )
                                })
                                .flatten();
                            (new_dock, persisted_size_state)
                        })
                    else {
                        return;
                    };

                    let panel_id = Entity::entity_id(&panel);
                    let was_visible = this.is_open()
                        && this
                            .visible_panel()
                            .is_some_and(|active_panel| active_panel.panel_id() == panel_id);
                    let size_state = if axis_changes {
                        persisted_size_state.unwrap_or_default()
                    } else {
                        this.panel_entries
                            .iter()
                            .find(|entry| entry.panel.panel_id() == panel_id)
                            .map(|entry| entry.size_state)
                            .unwrap_or_default()
                    };

                    if !this.remove_panel(&panel, window, cx) {
                        // Panel was already moved from this dock
                        return;
                    }

                    new_dock.update(cx, |new_dock, cx| {
                        let index =
                            new_dock.add_panel(panel.clone(), workspace.clone(), window, cx);
                        if let Some(added_panel) = new_dock.panel_for_id(panel_id).cloned() {
                            new_dock.set_panel_size_state(added_panel.as_ref(), size_state, cx);
                        }
                        if was_visible {
                            new_dock.set_open(true, window, cx);
                            new_dock.activate_panel(index, window, cx);
                        }
                    });

                    workspace
                        .update(cx, |workspace, cx| {
                            workspace.serialize_workspace(window, cx);
                        })
                        .ok();
                }
            }),
            {
                let panel = panel.clone();
                let mut last_default_size = panel.read(cx).default_size(window, cx);

                cx.observe_global_in::<SettingsStore>(window, move |this, window, cx| {
                    let default_size = panel.read(cx).default_size(window, cx);
                    if default_size == last_default_size {
                        return;
                    }
                    last_default_size = default_size;

                    let panel_id = Entity::entity_id(&panel);
                    if let Some(entry) = this
                        .panel_entries
                        .iter_mut()
                        .find(|entry| entry.panel.panel_id() == panel_id)
                    {
                        entry.size_state.size = None;
                        entry.panel.size_state_changed(window, cx);
                        cx.notify();
                    }
                })
            },
            cx.subscribe_in(
                &panel,
                window,
                move |this, panel, event, window, cx| match event {
                    PanelEvent::ZoomIn => {
                        this.set_panel_zoomed(&panel.to_any(), true, window, cx);
                        if !PanelHandle::panel_focus_handle(panel, cx).contains_focused(window, cx)
                        {
                            window.focus(&panel.read(cx).activation_focus_handle(cx), cx);
                        }
                        workspace
                            .update(cx, |workspace, cx| {
                                workspace.zoomed = Some(panel.downgrade().into());
                                workspace.zoomed_position =
                                    Some(panel.read(cx).position(window, cx));
                                cx.emit(Event::ZoomChanged);
                            })
                            .ok();
                    }
                    PanelEvent::ZoomOut => {
                        this.set_panel_zoomed(&panel.to_any(), false, window, cx);
                        workspace
                            .update(cx, |workspace, cx| {
                                if workspace.zoomed_position == Some(this.position) {
                                    workspace.zoomed = None;
                                    workspace.zoomed_position = None;
                                    cx.emit(Event::ZoomChanged);
                                }
                                cx.notify();
                            })
                            .ok();
                    }
                    PanelEvent::Activate => {
                        if let Some(ix) = this
                            .panel_entries
                            .iter()
                            .position(|entry| entry.panel.panel_id() == Entity::entity_id(panel))
                        {
                            this.set_open(true, window, cx);
                            this.activate_panel(ix, window, cx);
                            window.focus(&panel.read(cx).activation_focus_handle(cx), cx);
                        }
                    }
                    PanelEvent::Close => {
                        if this
                            .visible_panel()
                            .is_some_and(|p| p.panel_id() == Entity::entity_id(panel))
                        {
                            this.set_open(false, window, cx);
                        }
                    }
                },
            ),
        ];

        let index = match self
            .panel_entries
            .binary_search_by_key(&panel.read(cx).activation_priority(), |entry| {
                entry.panel.activation_priority(cx)
            }) {
            Ok(ix) => {
                if cfg!(debug_assertions) {
                    panic!(
                        "Panels `{}` and `{}` have the same activation priority. Each panel must have a unique priority so the panel button order is deterministic.",
                        T::panel_key(),
                        self.panel_entries[ix].panel.panel_key()
                    );
                }
                ix
            }
            Err(ix) => ix,
        };
        if let Some(active_index) = self.active_panel_index.as_mut()
            && *active_index >= index
        {
            *active_index += 1;
        }
        let size_state = panel.read(cx).initial_size_state(window, cx);

        self.panel_entries.insert(
            index,
            PanelEntry {
                panel: Arc::new(panel.clone()),
                size_state,
                _subscriptions: subscriptions,
            },
        );

        self.replay_pending_serialized_state(window, cx);

        if panel.read(cx).starts_open(window, cx) {
            self.activate_panel_internal(index, window, cx);
            self.set_open_internal(true, window, cx);
        }

        cx.notify();
        index
    }

    pub(crate) fn restore_serialized_state(
        &mut self,
        serialized: DockData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &mut self.restoration {
            DockRestoreState::Restoring { pending } => {
                *pending = Some(serialized);
                self.replay_pending_serialized_state(window, cx);
            }
            DockRestoreState::Finished => {
                let active_panel_missing = serialized
                    .active_panel
                    .as_deref()
                    .filter(|_| serialized.visible)
                    .is_some_and(|name| self.panel_index_for_persistent_name(name, cx).is_none());
                if !active_panel_missing {
                    self.apply_serialized_state(&serialized, window, cx);
                }
            }
        }
    }

    fn replay_pending_serialized_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serialized) = self.restoration.pending().cloned() else {
            return;
        };
        let waiting_for_active_panel = serialized
            .active_panel
            .as_deref()
            .filter(|_| serialized.visible)
            .is_some_and(|name| self.panel_index_for_persistent_name(name, cx).is_none());
        if waiting_for_active_panel {
            self.set_open_internal(serialized.visible, window, cx);
        } else {
            self.apply_serialized_state(&serialized, window, cx);
            self.restoration.discard_pending();
        }
    }

    fn apply_serialized_state(
        &mut self,
        serialized: &DockData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(active_panel) = serialized
            .active_panel
            .as_deref()
            .filter(|_| serialized.visible)
            && let Some(idx) = self.panel_index_for_persistent_name(active_panel, cx)
        {
            self.activate_panel_internal(idx, window, cx);
        }
        if serialized.zoom
            && let Some(panel) = self.active_panel()
        {
            panel.set_zoomed(true, window, cx)
        }
        self.set_open_internal(serialized.visible, window, cx);
    }

    pub(crate) fn finish_restoration(&mut self) {
        self.restoration = DockRestoreState::Finished;
    }

    pub fn remove_panel<T: Panel>(
        &mut self,
        panel: &Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(panel_ix) = self
            .panel_entries
            .iter()
            .position(|entry| entry.panel.panel_id() == Entity::entity_id(panel))
        {
            if let Some(active_panel_index) = self.active_panel_index.as_mut() {
                match panel_ix.cmp(active_panel_index) {
                    std::cmp::Ordering::Less => {
                        *active_panel_index -= 1;
                    }
                    std::cmp::Ordering::Equal => {
                        self.active_panel_index = None;
                        self.set_open(false, window, cx);
                    }
                    std::cmp::Ordering::Greater => {}
                }
            }

            self.panel_entries.remove(panel_ix);
            cx.notify();

            true
        } else {
            false
        }
    }

    pub fn panels_len(&self) -> usize {
        self.panel_entries.len()
    }

    pub(crate) fn panel_handles(&self) -> impl Iterator<Item = &Arc<dyn PanelHandle>> {
        self.panel_entries.iter().map(|entry| &entry.panel)
    }

    pub fn activate_panel(&mut self, panel_ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if Some(panel_ix) != self.active_panel_index {
            self.restoration.discard_pending();
        }
        self.activate_panel_internal(panel_ix, window, cx);
    }

    fn activate_panel_internal(
        &mut self,
        panel_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if Some(panel_ix) != self.active_panel_index {
            if let Some(active_panel) = self.active_panel_entry() {
                active_panel.panel.set_active(false, window, cx);
            }

            self.active_panel_index = Some(panel_ix);
            if let Some(active_panel) = self.active_panel_entry() {
                active_panel.panel.set_active(true, window, cx);
            }

            cx.notify();
        }
    }

    pub fn visible_panel(&self) -> Option<&Arc<dyn PanelHandle>> {
        let entry = self.visible_entry()?;
        Some(&entry.panel)
    }

    pub fn active_panel(&self) -> Option<&Arc<dyn PanelHandle>> {
        let panel_entry = self.active_panel_entry()?;
        Some(&panel_entry.panel)
    }

    fn visible_entry(&self) -> Option<&PanelEntry> {
        if self.is_open {
            self.active_panel_entry()
        } else {
            None
        }
    }

    pub fn zoomed_panel(&self, window: &Window, cx: &App) -> Option<Arc<dyn PanelHandle>> {
        let entry = self.visible_entry()?;
        if entry.panel.is_zoomed(window, cx) {
            Some(entry.panel.clone())
        } else {
            None
        }
    }

    pub fn active_panel_size(&self) -> Option<PanelSizeState> {
        if self.is_open {
            self.active_panel_entry().map(|entry| entry.size_state)
        } else {
            None
        }
    }

    pub fn stored_panel_size(
        &self,
        panel: &dyn PanelHandle,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        self.panel_entries
            .iter()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
            .map(|entry| {
                entry
                    .size_state
                    .size
                    .unwrap_or_else(|| entry.panel.default_size(window, cx))
            })
    }

    pub fn stored_panel_size_state(&self, panel: &dyn PanelHandle) -> Option<PanelSizeState> {
        self.panel_entries
            .iter()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
            .map(|entry| entry.size_state)
    }

    pub fn stored_active_panel_size(&self, window: &Window, cx: &App) -> Option<Pixels> {
        if self.is_open {
            self.active_panel_entry().map(|entry| {
                entry
                    .size_state
                    .size
                    .unwrap_or_else(|| entry.panel.default_size(window, cx))
            })
        } else {
            None
        }
    }

    pub fn set_panel_size_state(
        &mut self,
        panel: &dyn PanelHandle,
        size_state: PanelSizeState,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(entry) = self
            .panel_entries
            .iter_mut()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
        {
            entry.size_state = size_state;
            cx.notify();
            true
        } else {
            false
        }
    }

    pub fn toggle_panel_flexible_size(
        &mut self,
        panel: &dyn PanelHandle,
        current_size: Option<Pixels>,
        current_flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self
            .panel_entries
            .iter_mut()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
        else {
            return;
        };
        let currently_flexible = entry.panel.has_flexible_size(window, cx);
        if currently_flexible {
            entry.size_state.size = current_size;
        } else {
            entry.size_state.flex = current_flex;
        }
        let panel_key = entry.panel.panel_key();
        let size_state = entry.size_state;
        let position = self.position;
        let workspace = self.workspace.clone();
        entry
            .panel
            .set_flexible_size(!currently_flexible, window, cx);
        entry.panel.size_state_changed(window, cx);
        cx.defer(move |cx| {
            if let Some(workspace) = workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    workspace.persist_panel_size_state(panel_key, position, size_state, cx);
                });
            }
        });
        cx.notify();
    }

    fn resize_active_panel(
        &mut self,
        size: Option<Pixels>,
        flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = self.position;
        if let Some(entry) = self.active_panel_entry_mut() {
            let (panel_key, size_state) =
                resize_panel_entry(position, entry, size, flex, window, cx);

            let workspace = self.workspace.clone();
            cx.defer(move |cx| {
                if let Some(workspace) = workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        workspace.persist_panel_size_state(panel_key, position, size_state, cx);
                    });
                }
            });
            cx.notify();
        }
    }

    /// Resizes the active panel and, when this dock is included in
    /// `resize_all_panels_in_dock`, all panels using the same sizing mode.
    pub fn resize_panel_sizes(
        &mut self,
        size: Option<Pixels>,
        flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.should_resize_all_panels(cx) {
            self.resize_all_panels(size, flex, window, cx);
        } else {
            self.resize_active_panel(size, flex, window, cx);
        }
    }

    /// Resets the active panel and, when this dock is included in
    /// `resize_all_panels_in_dock`, all panels using the same sizing mode.
    pub fn reset_panel_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.should_resize_all_panels(cx) {
            self.reset_all_panel_sizes(window, cx);
        } else {
            self.reset_active_panel_size(window, cx);
        }
    }

    fn reset_active_panel_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = PanelSizeState::default();
        self.resize_active_panel(state.size, state.flex, window, cx);
    }

    fn reset_all_panel_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active_entry) = self.active_panel_entry() else {
            return;
        };
        let size =
            (!panel_uses_flexible_width(self.position, active_entry.panel.as_ref(), window, cx))
                .then(|| active_entry.panel.default_size(window, cx));
        self.resize_all_panels(size, None, window, cx);
    }

    fn should_resize_all_panels(&self, cx: &App) -> bool {
        WorkspaceSettings::get_global(cx)
            .resize_all_panels_in_dock
            .contains(&self.position)
    }

    fn resize_all_panels(
        &mut self,
        size: Option<Pixels>,
        flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active_panel_index) = self.active_panel_index else {
            return;
        };

        let active_panel_uses_flexible_width = {
            let Some(active_entry) = self.panel_entries.get(active_panel_index) else {
                return;
            };
            panel_uses_flexible_width(self.position, active_entry.panel.as_ref(), window, cx)
        };
        let mut size_states_to_persist = Vec::new();
        for entry in &mut self.panel_entries {
            if panel_uses_flexible_width(self.position, entry.panel.as_ref(), window, cx)
                == active_panel_uses_flexible_width
            {
                size_states_to_persist.push(resize_panel_entry(
                    self.position,
                    entry,
                    size,
                    flex,
                    window,
                    cx,
                ));
            }
        }

        let position = self.position;
        let workspace = self.workspace.clone();
        cx.defer(move |cx| {
            if let Some(workspace) = workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    for (panel_key, size_state) in size_states_to_persist {
                        workspace.persist_panel_size_state(panel_key, position, size_state, cx);
                    }
                });
            }
        });

        cx.notify();
    }

    pub fn toggle_action(&self) -> Box<dyn Action> {
        match self.position {
            DockPosition::Left => crate::ToggleLeftDock.boxed_clone(),
            DockPosition::Bottom => crate::ToggleBottomDock.boxed_clone(),
            DockPosition::Right => crate::ToggleRightDock.boxed_clone(),
        }
    }

    fn dispatch_context() -> KeyContext {
        let mut dispatch_context = KeyContext::new_with_defaults();
        dispatch_context.add("Dock");

        dispatch_context
    }

    pub fn clamp_panel_size(&mut self, max_size: Pixels, window: &Window, cx: &mut Context<Self>) {
        let max_size = (max_size - RESIZE_HANDLE_SIZE).abs();
        let mut clamped = false;
        for entry in &mut self.panel_entries {
            let uses_flexible_width =
                panel_uses_flexible_width(self.position, entry.panel.as_ref(), window, cx);
            if uses_flexible_width {
                continue;
            }

            let size = entry
                .size_state
                .size
                .unwrap_or_else(|| entry.panel.default_size(window, cx));
            if size > max_size {
                entry.size_state.size = Some(max_size.max(RESIZE_HANDLE_SIZE));
                clamped = true;
            }
        }
        if clamped {
            cx.notify();
        }
    }

    pub(crate) fn load_persisted_size_state(
        workspace: &Workspace,
        panel_key: &'static str,
        position: DockPosition,
        cx: &App,
    ) -> Option<PanelSizeState> {
        let workspace_id = workspace
            .database_id()
            .map(|id| i64::from(id).to_string())
            .or(workspace.session_id())?;
        let kvp = KeyValueStore::global(cx);
        let scope = kvp.scoped(PANEL_SIZE_STATE_KEY);
        scope
            .read(&panel_size_state_key(&workspace_id, panel_key, position))
            .log_err()
            .flatten()
            .and_then(|json| serde_json::from_str::<PanelSizeState>(&json).log_err())
    }
}

impl Render for Dock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dispatch_context = Self::dispatch_context();
        if let Some(entry) = self.visible_entry() {
            let position = self.position;
            let pane = entry.panel.pane(cx);
            let header_tab_bar = pane
                .as_ref()
                .filter(|pane| pane.read(cx).shows_tab_bar_in_tool_window_header(cx))
                .map(|pane| {
                    pane.update(cx, |pane, cx| {
                        pane.render_tool_window_header_tab_bar(window, cx)
                    })
                });
            let panel_background = cx.theme().colors().panel_background;
            let workspace_settings = WorkspaceSettings::get_global(cx);
            let islands = workspace_settings.islands;
            let header_settings = workspace_settings.tool_window_headers;
            let position_key = position.key();
            let resizable = self.resizable(cx);
            let centered_in_gutter = islands.enabled;
            let divider_color = if islands.enabled {
                cx.theme().colors().border_variant
            } else {
                dock_divider_color(cx)
            };
            let divider_hover_color = dock_divider_hover_color(cx);
            let divider_active_color = dock_divider_active_color(cx);
            let divider_group: SharedString = format!("dock-resize-handle-{position_key}").into();

            let create_resize_handle = || {
                let divider = div()
                    .debug_selector(move || format!("dock_divider_{position_key}"))
                    .debug_selector(move || format!("tool_window_separator_{position_key}"))
                    .bg(divider_color)
                    .rounded_full()
                    .id(SharedString::from(format!("dock-divider-{position_key}")))
                    .group_hover(divider_group.clone(), move |style| {
                        style.bg(divider_hover_color)
                    })
                    .group_active(divider_group.clone(), move |style| {
                        style.bg(divider_active_color)
                    })
                    .map(|div| match position {
                        DockPosition::Left | DockPosition::Right => div
                            .absolute()
                            .top(DOCK_DIVIDER_END_INSET)
                            .bottom(DOCK_DIVIDER_END_INSET)
                            .left(dock_divider_handle_inset(position, centered_in_gutter))
                            .w(DOCK_DIVIDER_WIDTH),
                        DockPosition::Bottom => div
                            .absolute()
                            .left(DOCK_DIVIDER_END_INSET)
                            .right(DOCK_DIVIDER_END_INSET)
                            .top(dock_divider_handle_inset(position, centered_in_gutter))
                            .h(DOCK_DIVIDER_WIDTH),
                    });
                let handle = div()
                    .id("resize-handle")
                    .debug_selector(move || format!("dock_resize_handle_{position_key}"))
                    .group(divider_group.clone())
                    .on_drag(DraggedDock(position), |dock, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| dock.clone())
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|dock, e: &MouseUpEvent, window, cx| {
                            if e.click_count == 2 {
                                dock.reset_panel_sizes(window, cx);
                                dock.workspace
                                    .update(cx, |workspace, cx| {
                                        workspace.serialize_workspace(window, cx);
                                    })
                                    .ok();
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .occlude()
                    .child(divider)
                    .map(|handle| match position {
                        DockPosition::Left => handle
                            .absolute()
                            .right(-RESIZE_HANDLE_SIZE / 2.)
                            .top(px(0.))
                            .h_full()
                            .w(RESIZE_HANDLE_SIZE)
                            .cursor_col_resize(),
                        DockPosition::Bottom => handle
                            .absolute()
                            .top(-RESIZE_HANDLE_SIZE / 2.)
                            .left(px(0.))
                            .w_full()
                            .h(RESIZE_HANDLE_SIZE)
                            .cursor_row_resize(),
                        DockPosition::Right => handle
                            .absolute()
                            .top(px(0.))
                            .left(-RESIZE_HANDLE_SIZE / 2.)
                            .h_full()
                            .w(RESIZE_HANDLE_SIZE)
                            .cursor_col_resize(),
                    });
                deferred(handle)
            };
            let create_static_divider = || {
                let divider = div()
                    .debug_selector(move || format!("dock_divider_{position_key}"))
                    .debug_selector(move || format!("tool_window_separator_{position_key}"))
                    .bg(divider_color)
                    .rounded_full()
                    .map(|div| match position {
                        DockPosition::Left => div
                            .absolute()
                            .top(DOCK_DIVIDER_END_INSET)
                            .bottom(DOCK_DIVIDER_END_INSET)
                            .right(dock_divider_edge_offset(centered_in_gutter))
                            .w(DOCK_DIVIDER_WIDTH),
                        DockPosition::Right => div
                            .absolute()
                            .top(DOCK_DIVIDER_END_INSET)
                            .bottom(DOCK_DIVIDER_END_INSET)
                            .left(dock_divider_edge_offset(centered_in_gutter))
                            .w(DOCK_DIVIDER_WIDTH),
                        DockPosition::Bottom => div
                            .absolute()
                            .left(DOCK_DIVIDER_END_INSET)
                            .right(DOCK_DIVIDER_END_INSET)
                            .top(dock_divider_edge_offset(centered_in_gutter))
                            .h(DOCK_DIVIDER_WIDTH),
                    });
                deferred(divider)
            };
            // A pane that keeps its tab bar shows its tabs and their buttons where the header
            // would be.
            let header_shown = header_settings.show && (pane.is_none() || header_tab_bar.is_some());
            let header = header_shown.then(|| {
                let header_content = header_tab_bar.or_else(|| {
                    entry
                        .panel
                        .header_content(window, cx)
                        .map(|content| content.into_any_element())
                });
                render_tool_window_header(
                    position,
                    entry.panel.clone(),
                    cx.entity(),
                    self.focus_handle.clone(),
                    self.toggle_action(),
                    header_settings.always_show_actions
                        || self.focus_handle.contains_focused(window, cx),
                    header_content,
                    window,
                    cx,
                )
            });
            let panel_content = div()
                .debug_selector(move || format!("tool_window_content_{position_key}"))
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    entry
                        .panel
                        .to_any()
                        .cached(StyleRefinement::default().v_flex().size_full()),
                );
            let dock_panel = div()
                .id("dock-panel")
                .key_context(dispatch_context)
                .track_focus(&self.focus_handle(cx))
                .focus_follows_mouse(self.focus_follows_mouse, cx)
                .relative()
                .flex()
                .flex_col()
                .size_full();

            if islands.enabled {
                let content_inset =
                    (ISLAND_TOOL_WINDOW_INSET - islands.half_gap()).max(Pixels::ZERO);
                let glass = tool_window_is_glass(entry.panel.glass_background(cx), cx);
                let island = div()
                    .debug_selector(move || format!("tool_window_{position_key}"))
                    .group(TOOL_WINDOW_GROUP)
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .rounded(islands.corner_radius)
                    .overflow_hidden()
                    // Glass samples what the window has already painted under the
                    // island, which the frame's own background and image are. A fill
                    // or image here would put flat colour under the glass and flatten
                    // the material.
                    .when(!glass, |this| {
                        this.bg(panel_background).child(background_image_layer(
                            BackgroundImageTarget::EditorAndTools,
                            BackgroundImageArea::Window,
                            panel_background,
                            true,
                            gpui::Corners::all(islands.corner_radius),
                        ))
                    })
                    .when(glass, |this| {
                        this.child(background_image_layer(
                            BackgroundImageTarget::EditorAndTools,
                            BackgroundImageArea::Window,
                            panel_background,
                            false,
                            gpui::Corners::all(islands.corner_radius),
                        ))
                    })
                    .child({
                        let surface = div().flex().flex_col().size_full();
                        let surface = if glass {
                            surface.tool_window_surface(islands.corner_radius, cx)
                        } else {
                            surface.rounded(islands.corner_radius)
                        };
                        surface.child(
                            div()
                                .flex()
                                .flex_col()
                                .size_full()
                                .p(content_inset)
                                .children(header)
                                .child(panel_content),
                        )
                    });
                return dock_panel
                    .child(
                        div()
                            .size_full()
                            .p(islands.half_gap())
                            .child(self.present_tool_window(island, cx)),
                    )
                    .when(resizable, |this| this.child(create_resize_handle()))
                    .when(!resizable, |this| this.child(create_static_divider()));
            }

            dock_panel
                .debug_selector(move || format!("tool_window_{position_key}"))
                .group(TOOL_WINDOW_GROUP)
                .bg(panel_background)
                .overflow_hidden()
                .child(background_image_layer(
                    BackgroundImageTarget::EditorAndTools,
                    BackgroundImageArea::Window,
                    panel_background,
                    true,
                    gpui::Corners::default(),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .size_full()
                        .map(|this| match position {
                            DockPosition::Left => this.pr(DOCK_DIVIDER_WIDTH),
                            DockPosition::Right => this.pl(DOCK_DIVIDER_WIDTH),
                            DockPosition::Bottom => this.pt(DOCK_DIVIDER_WIDTH),
                        })
                        .children(header)
                        .child(panel_content),
                )
                .when(resizable, |this| this.child(create_resize_handle()))
                .when(!resizable, |this| this.child(create_static_divider()))
        } else {
            div()
                .id("dock-panel")
                .key_context(dispatch_context)
                .track_focus(&self.focus_handle(cx))
        }
    }
}

/// `show_names_entry` adds IntelliJ's "Show Tool Window Names", which only the stripe button menu
/// offers, not the tool window header's.
pub(crate) fn panel_context_menu(
    panel: Arc<dyn PanelHandle>,
    dock: Entity<Dock>,
    show_names_entry: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    const POSITIONS: [DockPosition; 3] = [
        DockPosition::Left,
        DockPosition::Right,
        DockPosition::Bottom,
    ];

    let dock_position = dock.read(cx).position;
    let workspace = dock.read(cx).workspace.clone();
    let supports_flexible = panel.supports_flexible_size(cx);
    let currently_flexible = panel.has_flexible_size(window, cx);
    let panel_hide = panel.hide_button_setting(cx);
    let show_names = WorkspaceSettings::get_global(cx)
        .tool_window_bars
        .show_names;
    ContextMenu::build(window, cx, |mut menu, _, cx| {
        let mut has_position_entries = false;
        for position in POSITIONS {
            if panel.position_is_valid(position, cx) {
                let is_current = position == dock_position;
                let panel = panel.clone();
                menu = menu.toggleable_entry(
                    format!("Dock {}", position.label()),
                    is_current,
                    IconPosition::Start,
                    None,
                    move |window, cx| {
                        if !is_current {
                            panel.set_position(position, window, cx);
                        }
                    },
                );
                has_position_entries = true;
            }
        }
        if supports_flexible {
            if has_position_entries {
                menu = menu.separator();
            }
            let panel_for_flex = panel.clone();
            let dock_for_flex = dock.clone();
            let workspace_for_flex = workspace.clone();
            menu = menu.toggleable_entry(
                "Flex Width",
                currently_flexible,
                IconPosition::Start,
                None,
                move |window, cx| {
                    if !currently_flexible {
                        if let Some(workspace_entity) = workspace_for_flex.upgrade() {
                            workspace_entity.update(cx, |workspace, cx| {
                                workspace.toggle_dock_panel_flexible_size(
                                    &dock_for_flex,
                                    panel_for_flex.as_ref(),
                                    window,
                                    cx,
                                );
                            });
                        }
                    }
                },
            );
            let panel_for_fixed = panel.clone();
            let dock_for_fixed = dock.clone();
            let workspace_for_fixed = workspace.clone();
            menu = menu.toggleable_entry(
                "Fixed Width",
                !currently_flexible,
                IconPosition::Start,
                None,
                move |window, cx| {
                    if currently_flexible {
                        if let Some(workspace_entity) = workspace_for_fixed.upgrade() {
                            workspace_entity.update(cx, |workspace, cx| {
                                workspace.toggle_dock_panel_flexible_size(
                                    &dock_for_fixed,
                                    panel_for_fixed.as_ref(),
                                    window,
                                    cx,
                                );
                            });
                        }
                    }
                },
            );
        }
        if let Some(hide) = panel_hide {
            menu = add_hide_button_entry(menu.separator(), hide);
        }
        if show_names_entry {
            menu = add_show_tool_window_names_entry(menu.separator(), show_names);
        }
        menu
    })
}

/// Appends IntelliJ's `ToolWindowShowNamesAction` toggle, which flips `tool_window_bars.show_names`
/// in the user settings file.
pub(crate) fn add_show_tool_window_names_entry(menu: ContextMenu, show_names: bool) -> ContextMenu {
    menu.toggleable_entry(
        "Show Tool Window Names",
        show_names,
        IconPosition::Start,
        None,
        move |_window, cx| {
            update_settings_file(<dyn fs::Fs>::global(cx), cx, move |settings, _cx| {
                settings
                    .workspace
                    .tool_window_bars
                    .get_or_insert_default()
                    .show_names = Some(!show_names);
            });
        },
    )
}

/// Describes how a panel button can be hidden by the user, so that its
/// right-click menu can offer a "Hide Button" entry.
#[derive(Clone)]
pub struct HideButtonSetting {
    hide: Arc<dyn Fn(&mut SettingsContent) + Send + Sync>,
}

impl HideButtonSetting {
    pub fn new(hide: impl Fn(&mut SettingsContent) + Send + Sync + 'static) -> Self {
        Self {
            hide: Arc::new(hide),
        }
    }

    /// Persists the hide by updating the user settings file.
    pub fn apply(&self, cx: &App) {
        let hide = self.hide.clone();
        let fs = <dyn fs::Fs>::global(cx);
        update_settings_file(fs, cx, move |settings, _cx| (hide)(settings));
    }
}

/// Appends a "Hide Button" entry aligned with surrounding toggleable entries.
fn add_hide_button_entry(menu: ContextMenu, hide: HideButtonSetting) -> ContextMenu {
    menu.toggleable_entry(
        "Hide Button",
        false,
        IconPosition::Start,
        None,
        move |_window, cx| hide.apply(cx),
    )
}

#[cfg(any(test, feature = "test-support"))]
pub mod test {
    use super::*;
    use gpui::{App, Context, Window, actions, div};

    pub struct TestPanel {
        pub position: DockPosition,
        pub zoomed: bool,
        pub active: bool,
        pub focus_handle: FocusHandle,
        pub activation_focus_handle: Option<FocusHandle>,
        pub default_size: Pixels,
        pub flexible: bool,
        pub activation_priority: u32,
        pub icon: Option<ui::IconName>,
        pub pane: Option<Entity<Pane>>,
        pub header_actions: Vec<PanelHeaderAction>,
        pub header_content: Option<AnyView>,
        pub icon_tooltip: &'static str,
        pub glass_background: bool,
        /// Whether the panel last rendered on a glass surface.
        pub rendered_on_glass: Option<bool>,
    }
    actions!(test_only, [ToggleTestPanel]);

    impl EventEmitter<PanelEvent> for TestPanel {}

    impl TestPanel {
        pub fn new(position: DockPosition, activation_priority: u32, cx: &mut App) -> Self {
            Self {
                position,
                zoomed: false,
                active: false,
                focus_handle: cx.focus_handle(),
                activation_focus_handle: None,
                default_size: px(300.),
                flexible: false,
                activation_priority,
                icon: None,
                pane: None,
                header_actions: Vec::new(),
                header_content: None,
                icon_tooltip: "Test Panel",
                glass_background: true,
                rendered_on_glass: None,
            }
        }

        pub fn new_with_icon(
            position: DockPosition,
            activation_priority: u32,
            icon: ui::IconName,
            cx: &mut App,
        ) -> Self {
            Self {
                icon: Some(icon),
                ..Self::new(position, activation_priority, cx)
            }
        }

        pub fn new_with_header_actions(
            position: DockPosition,
            activation_priority: u32,
            header_actions: Vec<PanelHeaderAction>,
            cx: &mut App,
        ) -> Self {
            Self {
                header_actions,
                ..Self::new(position, activation_priority, cx)
            }
        }

        pub fn new_flexible(
            position: DockPosition,
            activation_priority: u32,
            cx: &mut App,
        ) -> Self {
            Self {
                flexible: true,
                ..Self::new(position, activation_priority, cx)
            }
        }

        pub fn new_with_activation_child(
            position: DockPosition,
            activation_priority: u32,
            cx: &mut App,
        ) -> Self {
            Self {
                activation_focus_handle: Some(cx.focus_handle()),
                ..Self::new(position, activation_priority, cx)
            }
        }
    }

    impl Render for TestPanel {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.rendered_on_glass = Some(window.on_glass_surface());
            div()
                .id("test")
                .track_focus(&self.focus_handle(cx))
                .children(self.activation_focus_handle.iter().map(|focus_handle| {
                    div().id("test-activation-child").track_focus(focus_handle)
                }))
        }
    }

    impl Panel for TestPanel {
        fn pane(&self) -> Option<Entity<Pane>> {
            self.pane.clone()
        }

        fn glass_background(&self, _: &App) -> bool {
            self.glass_background
        }

        fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
            self.activation_focus_handle
                .clone()
                .unwrap_or_else(|| self.focus_handle(cx))
        }

        fn persistent_name() -> &'static str {
            "TestPanel"
        }

        fn panel_key() -> &'static str {
            "TestPanel"
        }

        fn position(&self, _window: &Window, _: &App) -> super::DockPosition {
            self.position
        }

        fn position_is_valid(&self, _: super::DockPosition) -> bool {
            true
        }

        fn set_position(&mut self, position: DockPosition, _: &mut Window, cx: &mut Context<Self>) {
            self.position = position;
            cx.update_global::<SettingsStore, _>(|_, _| {});
        }

        fn default_size(&self, _window: &Window, _: &App) -> Pixels {
            self.default_size
        }

        fn initial_size_state(&self, _window: &Window, _: &App) -> PanelSizeState {
            PanelSizeState {
                size: None,
                flex: None,
            }
        }

        fn supports_flexible_size(&self) -> bool {
            self.flexible
        }

        fn has_flexible_size(&self, _window: &Window, _: &App) -> bool {
            self.flexible
        }

        fn set_flexible_size(
            &mut self,
            flexible: bool,
            _window: &mut Window,
            _cx: &mut Context<Self>,
        ) {
            self.flexible = flexible;
        }

        fn icon(&self, _window: &Window, _: &App) -> Option<ui::IconName> {
            self.icon
        }

        fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
            self.icon.map(|_| self.icon_tooltip)
        }

        fn toggle_action(&self) -> Box<dyn Action> {
            ToggleTestPanel.boxed_clone()
        }

        fn is_zoomed(&self, _window: &Window, _: &App) -> bool {
            self.zoomed
        }

        fn set_zoomed(&mut self, zoomed: bool, _window: &mut Window, _cx: &mut Context<Self>) {
            self.zoomed = zoomed;
        }

        fn set_active(&mut self, active: bool, _window: &mut Window, _cx: &mut Context<Self>) {
            self.active = active;
        }

        fn activation_priority(&self) -> u32 {
            self.activation_priority
        }

        fn header_actions(&self, _window: &Window, _cx: &App) -> Vec<PanelHeaderAction> {
            self.header_actions.clone()
        }

        fn header_content(&self, _window: &Window, _cx: &App) -> Option<AnyView> {
            self.header_content.clone()
        }
    }

    impl Focusable for TestPanel {
        fn focus_handle(&self, _cx: &App) -> FocusHandle {
            self.focus_handle.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_divider_is_a_visible_two_pixel_line() {
        assert_eq!(DOCK_DIVIDER_WIDTH, px(2.));
        assert_eq!(DOCK_DIVIDER_HALF_WIDTH, px(1.));
        assert!(DOCK_DIVIDER_WIDTH >= px(2.));
    }

    #[test]
    fn dock_divider_centers_between_islands() {
        assert_eq!(dock_divider_edge_offset(true), px(-1.));
        assert_eq!(dock_divider_handle_inset(DockPosition::Left, true), px(2.));
        assert_eq!(dock_divider_handle_inset(DockPosition::Right, true), px(2.));
        assert_eq!(
            dock_divider_handle_inset(DockPosition::Bottom, true),
            px(2.)
        );
    }

    #[test]
    fn dock_divider_stays_inside_the_dock_without_islands() {
        assert_eq!(dock_divider_edge_offset(false), px(0.));
        assert_eq!(dock_divider_handle_inset(DockPosition::Left, false), px(1.));
        assert_eq!(
            dock_divider_handle_inset(DockPosition::Right, false),
            px(3.)
        );
        assert_eq!(
            dock_divider_handle_inset(DockPosition::Bottom, false),
            px(3.)
        );
    }

    #[test]
    fn the_resize_handle_is_a_larger_hit_area_than_the_visible_divider() {
        assert_eq!(RESIZE_HANDLE_SIZE, px(6.));
        assert!(RESIZE_HANDLE_SIZE > DOCK_DIVIDER_WIDTH);
    }
}

#[cfg(test)]
#[path = "dock_tests.rs"]
mod dock_tests;
