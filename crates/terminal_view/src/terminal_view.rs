#![forbid(clippy::excessive_nesting, clippy::mod_module_files)]
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 4910 lines")
)]
mod persistence;
#[cfg(test)]
mod terminal_copy_tests;
pub mod terminal_element;
pub mod terminal_panel;
mod terminal_path_like_target;
pub mod terminal_scrollbar;

use editor::{
    Editor, EditorSettings, actions::SelectAll, blink_manager::BlinkManager,
    ui_scrollbar_settings_from_raw,
};
use futures::channel::oneshot;
use gpui::{
    Action, AnyElement, App, BorrowAppContext as _, ClipboardEntry, ClipboardItem, DismissEvent,
    Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable, Font, KeyContext, KeyDownEvent,
    Keystroke, MouseButton, MouseDownEvent, Pixels, Point as GpuiPoint, Render, ScrollWheelEvent,
    Styled, Subscription, Task, TaskExt, WeakEntity, anchored, deferred, div,
};
use menu;
use persistence::TerminalDb;
use project::{Project, ProjectEntryId, search::SearchQuery};
use schemars::JsonSchema;
use serde::Deserialize;
use settings::{
    SeedQuerySetting, Settings, SettingsStore, TerminalBell, TerminalBlink, WorkingDirectory,
};
use std::{
    any::Any,
    cmp,
    ops::Range as StdRange,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use terminal::{
    AgentState, Clear, Copy, Event, HoveredWord, MaybeNavigationTarget, Modes, MouseInputMode,
    Paste, PasteText, Point, Range, ScrollLineDown, ScrollLineUp, ScrollPageDown, ScrollPageUp,
    ScrollToBottom, ScrollToTop, Search, ShowCharacterPalette, Terminal, TerminalBounds,
    ToggleViMode,
    terminal_settings::{CursorShape, TerminalSettings},
};
use terminal_element::TerminalElement;
use terminal_panel::TerminalPanel;
use terminal_path_like_target::{hover_path_like_target, open_path_like_target};
use terminal_scrollbar::TerminalScrollHandle;
use ui::{
    ActivityIndicatorKind, ContextMenu, ScrollAxes, Scrollbars, Tooltip, WithScrollbar,
    prelude::*,
    scrollbars::{self, ScrollbarVisibility},
};
use util::ResultExt;
use workspace::{
    AgentActivity, AgentActivityId, AutosaveTrigger, CloseActiveItem, DraggedSelection, DraggedTab,
    NewCenterTerminal, NewTerminal, Pane, ToolbarItemLocation, Workspace, WorkspaceId,
    delete_unloaded_items,
    item::{
        HighlightedText, Item, ItemEvent, SerializableItem, TabContentParams, TabTooltipContent,
    },
    open_link, register_serializable_item,
    searchable::{
        Direction, SearchEvent, SearchOptions, SearchToken, SearchableItem, SearchableItemHandle,
    },
};

struct ImeState {
    marked_text: String,
}

fn viewport_line_for_point(point: Point, display_offset: usize) -> Option<usize> {
    let display_offset = i32::try_from(display_offset).unwrap_or(i32::MAX);
    let line = point.line.saturating_add(display_offset);
    if line < 0 {
        None
    } else {
        usize::try_from(line).ok()
    }
}

const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(500);
/// A search reads the whole scrollback and locks the terminal while it does.
const SEARCH_REFRESH_PAUSE: Duration = Duration::from_millis(200);

/// Event to transmit the scroll from the element to the view
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollTerminal(pub i32);

/// Sends the specified text directly to the terminal.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Action)]
#[action(namespace = terminal)]
pub struct SendText(String);

/// Sends a keystroke sequence to the terminal.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Action)]
#[action(namespace = terminal)]
pub struct SendKeystroke(String);

/// Renames the terminal tab.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Action)]
#[action(namespace = terminal)]
pub struct RenameTerminal;

pub fn init(cx: &mut App) {
    terminal_panel::init(cx);

    register_serializable_item::<TerminalView>(cx);

    cx.observe_new(|workspace: &mut Workspace, _window, _cx| {
        workspace.register_action(TerminalView::deploy);
    })
    .detach();
}

pub struct BlockProperties {
    pub height: u8,
    pub render: Box<dyn Send + Fn(&mut BlockContext) -> AnyElement>,
}

pub struct BlockContext<'a, 'b> {
    pub window: &'a mut Window,
    pub context: &'b mut App,
    pub dimensions: TerminalBounds,
}

///A terminal view, maintains the PTY's file handles and communicates with the terminal
pub struct TerminalView {
    terminal: Entity<Terminal>,
    workspace: WeakEntity<Workspace>,
    project: WeakEntity<Project>,
    focus_handle: FocusHandle,
    //Currently using iTerm bell, show bell emoji in tab until input is received
    has_bell: bool,
    context_menu: Option<(Entity<ContextMenu>, GpuiPoint<Pixels>, Subscription)>,
    cursor_shape: CursorShape,
    blink_manager: Entity<BlinkManager>,
    read_only: bool,
    blinking_terminal_enabled: bool,
    needs_serialize: bool,
    custom_title: Option<String>,
    hover: Option<HoverTarget>,
    hover_tooltip_update: Task<()>,
    workspace_id: Option<WorkspaceId>,
    show_breadcrumbs: bool,
    block_below_cursor: Option<Rc<BlockProperties>>,
    scroll_top: Pixels,
    scroll_handle: TerminalScrollHandle,
    ime_state: Option<ImeState>,
    self_handle: WeakEntity<Self>,
    rename_editor: Option<Entity<Editor>>,
    rename_editor_subscription: Option<Subscription>,
    agent_session: Option<AgentSession>,
    shown_tab_state: TabState,
    redraw_requested: bool,
    /// Runs from the moment the matches are invalidated until they may be invalidated again.
    search_refresh: Option<Task<()>>,
    matches_outdated: bool,
    running_search: Option<oneshot::Receiver<()>>,
    _subscriptions: Vec<Subscription>,
    _terminal_subscriptions: Vec<Subscription>,
}

#[derive(PartialEq)]
struct TabState {
    title: String,
    custom_title: Option<String>,
    has_bell: bool,
    harness: Option<&'static str>,
}

impl TabState {
    fn new(terminal: &Terminal, custom_title: Option<String>, has_bell: bool) -> Self {
        Self {
            title: terminal.title(false),
            custom_title,
            has_bell,
            harness: terminal.ai_harness().map(|harness| harness.command),
        }
    }
}

struct AgentSession {
    id: AgentActivityId,
    state: AgentState,
}

#[derive(Debug)]
#[cfg_attr(test, derive(Clone, Eq, PartialEq))]
struct HoverTarget {
    tooltip: String,
    hovered_word: HoveredWord,
}

impl EventEmitter<ItemEvent> for TerminalView {}
impl EventEmitter<SearchEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalView {
    ///Create a new Terminal in the current working directory or the user's home directory
    pub fn deploy(
        workspace: &mut Workspace,
        action: &NewCenterTerminal,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let local = action.local;
        let working_directory = default_working_directory(workspace, cx);
        if !TerminalPanel::built_in_terminal_is_focused(workspace, window, cx)
            && TerminalPanel::open_in_ghostty(workspace, working_directory.clone(), window, cx)
        {
            return;
        }
        TerminalPanel::add_center_terminal(workspace, window, cx, move |project, cx| {
            if local {
                project.create_local_terminal(cx)
            } else {
                project.create_terminal_shell(working_directory, cx)
            }
        })
        .detach_and_log_err(cx);
    }

    pub fn new(
        terminal: Entity<Terminal>,
        workspace: WeakEntity<Workspace>,
        workspace_id: Option<WorkspaceId>,
        project: WeakEntity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let workspace_handle = workspace.clone();
        let terminal_subscriptions =
            subscribe_for_terminal_events(&terminal, workspace, window, cx);

        let focus_handle = cx.focus_handle();
        let focus_in = cx.on_focus_in(&focus_handle, window, |terminal_view, window, cx| {
            terminal_view.focus_in(window, cx);
        });
        let focus_out = cx.on_focus_out(
            &focus_handle,
            window,
            |terminal_view, _event, window, cx| {
                terminal_view.focus_out(window, cx);
            },
        );
        let cursor_shape = TerminalSettings::get_global(cx).cursor_shape;

        let scroll_handle = TerminalScrollHandle::new(terminal.read(cx));
        let shown_tab_state = TabState::new(terminal.read(cx), None, false);

        let blink_manager = cx.new(|cx| {
            BlinkManager::new(
                CURSOR_BLINK_INTERVAL,
                |cx| {
                    !matches!(
                        TerminalSettings::get_global(cx).blinking,
                        TerminalBlink::Off
                    )
                },
                cx,
            )
        });

        let subscriptions = vec![
            focus_in,
            focus_out,
            cx.observe(&blink_manager, |_, _, cx| cx.notify()),
            cx.observe_global::<SettingsStore>(Self::settings_changed),
            cx.on_release(Self::remove_agent_session),
        ];

        let mut terminal_view = Self {
            terminal,
            workspace: workspace_handle,
            project,
            has_bell: false,
            focus_handle,
            context_menu: None,
            cursor_shape,
            blink_manager,
            blinking_terminal_enabled: false,
            hover: None,
            hover_tooltip_update: Task::ready(()),
            read_only: false,
            workspace_id,
            show_breadcrumbs: TerminalSettings::get_global(cx).toolbar.breadcrumbs,
            block_below_cursor: None,
            scroll_top: Pixels::ZERO,
            scroll_handle,
            needs_serialize: false,
            custom_title: None,
            ime_state: None,
            self_handle: cx.entity().downgrade(),
            rename_editor: None,
            rename_editor_subscription: None,
            agent_session: None,
            shown_tab_state,
            redraw_requested: false,
            search_refresh: None,
            matches_outdated: false,
            running_search: None,
            _subscriptions: subscriptions,
            _terminal_subscriptions: terminal_subscriptions,
        };
        terminal_view.update_agent_activity(window, cx);
        terminal_view
    }

    fn update_agent_activity(&mut self, window: &Window, cx: &mut Context<Self>) {
        let state = self.terminal.read(cx).agent_state();
        if state == self.agent_session.as_ref().map(|session| session.state) {
            return;
        }

        match state {
            None => self.remove_agent_session(cx),
            Some(state) => {
                let watched =
                    window.is_window_active() && self.focus_handle.contains_focused(window, cx);
                let workspace = self.workspace.entity_id();
                let registered = self.agent_session.as_ref().map(|session| session.id);
                let id = cx.update_default_global::<AgentActivity, _>(|activity, _| {
                    let id = registered
                        .unwrap_or_else(|| activity.register_workspace_session(workspace));
                    match state {
                        AgentState::Working => activity.session_working(id),
                        AgentState::NeedsAttention => activity.session_needs_approval(id),
                        AgentState::Idle => {
                            activity.session_idle(id);
                            if watched {
                                activity.visit_session(id);
                            }
                        }
                    }
                    id
                });
                self.agent_session = Some(AgentSession { id, state });
            }
        }

        cx.emit(ItemEvent::UpdateTab);
        cx.notify();
    }

    fn tab_state(&self, cx: &App) -> TabState {
        TabState::new(
            self.terminal.read(cx),
            self.custom_title.clone(),
            self.has_bell,
        )
    }

    fn update_tab(&mut self, cx: &mut Context<Self>) {
        let tab_state = self.tab_state(cx);
        if tab_state != self.shown_tab_state {
            self.shown_tab_state = tab_state;
            cx.emit(ItemEvent::UpdateTab);
        }
    }

    fn request_redraw(&mut self, cx: &mut Context<Self>) {
        if !self.redraw_requested {
            self.redraw_requested = true;
            cx.notify();
        }
    }

    /// Invalidating the matches starts a search, so doing it on every chunk of output would lock
    /// the terminal almost without a pause, and hold up both the output and the frames.
    fn invalidate_matches(&mut self, cx: &mut Context<Self>) {
        if self.search_refresh.is_some() {
            self.matches_outdated = true;
            return;
        }
        self.matches_outdated = false;
        cx.emit(SearchEvent::MatchesInvalidated);
        self.search_refresh = Some(cx.spawn(async move |this, cx| {
            let running_search = this
                .update(cx, |this, _| this.running_search.take())
                .ok()
                .flatten();
            if let Some(running_search) = running_search {
                match running_search.await {
                    Ok(()) | Err(oneshot::Canceled) => {}
                }
            }
            cx.background_executor().timer(SEARCH_REFRESH_PAUSE).await;
            this.update(cx, |this, cx| {
                this.search_refresh = None;
                if this.matches_outdated {
                    this.invalidate_matches(cx);
                }
            })
            .ok();
        }));
    }

    fn visit_agent_session(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.agent_session.as_ref().map(|session| session.id) else {
            return;
        };
        if self.tab_activity(cx) != Some(ActivityIndicatorKind::Completed) {
            return;
        }
        cx.update_default_global::<AgentActivity, _>(|activity, _| activity.visit_session(id));
        cx.emit(ItemEvent::UpdateTab);
    }

    fn remove_agent_session(&mut self, cx: &mut App) {
        if let Some(session) = self.agent_session.take() {
            cx.update_default_global::<AgentActivity, _>(|activity, _| {
                activity.remove_session(session.id)
            });
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Fixes the view's input policy at construction, without restricting producer output
    /// or local navigation.
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    fn mouse_input_mode(&self) -> MouseInputMode {
        if self.read_only {
            MouseInputMode::LocalSelection
        } else {
            MouseInputMode::ReportToTerminal
        }
    }

    /// Sets the marked (pre-edit) text from the IME.
    pub(crate) fn set_marked_text(&mut self, text: String, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if text.is_empty() {
            return self.clear_marked_text(cx);
        }
        self.ime_state = Some(ImeState { marked_text: text });
        cx.notify();
    }

    /// Gets the current marked range (UTF-16).
    pub(crate) fn marked_text_range(&self) -> Option<StdRange<usize>> {
        self.ime_state
            .as_ref()
            .map(|state| 0..state.marked_text.encode_utf16().count())
    }

    /// Clears the marked (pre-edit) text state.
    pub(crate) fn clear_marked_text(&mut self, cx: &mut Context<Self>) {
        if self.ime_state.is_some() {
            self.ime_state = None;
            cx.notify();
        }
    }

    /// Commits (sends) the given text to the PTY. Called by InputHandler::replace_text_in_range.
    pub(crate) fn commit_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.read_only && !text.is_empty() {
            self.terminal.update(cx, |term, _| {
                term.input(text.to_string().into_bytes());
            });
        }
    }

    pub(crate) fn terminal_bounds(&self, cx: &App) -> TerminalBounds {
        self.terminal.read(cx).last_content().terminal_bounds
    }

    pub fn entity(&self) -> &Entity<Terminal> {
        &self.terminal
    }

    pub fn has_bell(&self) -> bool {
        self.has_bell
    }

    pub fn custom_title(&self) -> Option<&str> {
        self.custom_title.as_deref()
    }

    pub fn set_custom_title(&mut self, label: Option<String>, cx: &mut Context<Self>) {
        let label = label.filter(|l| !l.trim().is_empty());
        if self.custom_title != label {
            self.custom_title = label;
            self.needs_serialize = true;
            self.update_tab(cx);
            cx.notify();
        }
    }

    pub(crate) fn mark_needs_serialize(&mut self, cx: &mut Context<Self>) {
        self.needs_serialize = true;
        self.shown_tab_state = self.tab_state(cx);
        cx.emit(ItemEvent::UpdateTab);
    }

    pub fn is_renaming(&self) -> bool {
        self.rename_editor.is_some()
    }

    pub fn rename_editor_is_focused(&self, window: &Window, cx: &App) -> bool {
        self.rename_editor
            .as_ref()
            .is_some_and(|editor| editor.focus_handle(cx).is_focused(window))
    }

    fn finish_renaming(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.rename_editor.take() else {
            return;
        };
        cx.emit(ItemEvent::UpdateTab);
        self.rename_editor_subscription = None;
        if save {
            let new_label = editor.read(cx).text(cx).trim().to_string();
            let label = if new_label.is_empty() {
                None
            } else {
                // Only set custom_title if the text differs from the terminal's dynamic title.
                // This prevents subtle layout changes when clicking away without making changes.
                let terminal_title = self.terminal.read(cx).title(true);
                if new_label == terminal_title {
                    None
                } else {
                    Some(new_label)
                }
            };
            self.set_custom_title(label, cx);
        }
        cx.notify();
        self.focus_handle.focus(window, cx);
    }

    pub fn rename_terminal(
        &mut self,
        _: &RenameTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_label = self
            .custom_title
            .clone()
            .unwrap_or_else(|| self.terminal.read(cx).title(true));

        let rename_editor = cx.new(|cx| Editor::single_line(window, cx));
        let rename_editor_subscription = cx.subscribe_in(&rename_editor, window, {
            let rename_editor = rename_editor.clone();
            move |_this, _, event, window, cx| {
                if let editor::EditorEvent::Blurred = event {
                    // Defer to let focus settle (avoids canceling during double-click).
                    let rename_editor = rename_editor.clone();
                    cx.defer_in(window, move |this, window, cx| {
                        let still_current = this
                            .rename_editor
                            .as_ref()
                            .is_some_and(|current| current == &rename_editor);
                        if still_current && !rename_editor.focus_handle(cx).is_focused(window) {
                            this.finish_renaming(false, window, cx);
                        }
                    });
                }
            }
        });

        self.rename_editor = Some(rename_editor.clone());
        self.rename_editor_subscription = Some(rename_editor_subscription);
        cx.emit(ItemEvent::UpdateTab);

        rename_editor.update(cx, |editor, cx| {
            editor.set_text(current_label, window, cx);
            editor.select_all(&SelectAll, window, cx);
            editor.focus_handle(cx).focus(window, cx);
        });
        cx.notify();
    }

    pub fn clear_bell(&mut self, cx: &mut Context<TerminalView>) {
        if self.has_bell {
            self.has_bell = false;
            self.update_tab(cx);
        }
    }

    pub fn deploy_context_menu(
        &mut self,
        position: GpuiPoint<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let link_position = GpuiPoint::new(position.x, position.y + self.scroll_top);
        let link = self
            .terminal
            .update(cx, |terminal, _| terminal.link_at_position(link_position));
        let context_menu = ContextMenu::build(window, cx, |menu, _, _| {
            menu.context(self.focus_handle.clone())
                .action("New Terminal", Box::new(NewTerminal::default()))
                .action(
                    "New Center Terminal",
                    Box::new(NewCenterTerminal::default()),
                )
                .separator()
                .action("Copy", Box::new(Copy))
                .when_some(link, |menu, link| {
                    menu.entry("Copy Link", None, move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(link.clone()))
                    })
                })
                .when(!self.read_only, |menu| {
                    menu.action("Paste", Box::new(Paste))
                        .action("Paste Text", Box::new(PasteText))
                })
                .action("Select All", Box::new(SelectAll))
                .when(!self.read_only, |menu| {
                    menu.action("Clear", Box::new(Clear))
                })
                .separator()
                .action(
                    "Close Terminal Tab",
                    Box::new(CloseActiveItem {
                        save_intent: None,
                        close_pinned: true,
                    }),
                )
        });

        window.focus(&context_menu.focus_handle(cx), cx);
        let subscription = cx.subscribe_in(
            &context_menu,
            window,
            |this, _, _: &DismissEvent, window, cx| {
                if this.context_menu.as_ref().is_some_and(|context_menu| {
                    context_menu.0.focus_handle(cx).contains_focused(window, cx)
                }) {
                    cx.focus_self(window);
                }
                this.context_menu.take();
                cx.notify();
            },
        );

        self.context_menu = Some((context_menu, position, subscription));
        cx.notify();
    }

    fn settings_changed(&mut self, cx: &mut Context<Self>) {
        let settings = TerminalSettings::get_global(cx);
        let breadcrumb_visibility_changed = self.show_breadcrumbs != settings.toolbar.breadcrumbs;
        self.show_breadcrumbs = settings.toolbar.breadcrumbs;

        let should_blink = match settings.blinking {
            TerminalBlink::Off => false,
            TerminalBlink::On => true,
            TerminalBlink::TerminalControlled => self.blinking_terminal_enabled,
        };
        let new_cursor_shape = settings.cursor_shape;
        let old_cursor_shape = self.cursor_shape;
        if old_cursor_shape != new_cursor_shape {
            self.cursor_shape = new_cursor_shape;
            self.terminal.update(cx, |term, _| {
                term.set_cursor_shape(self.cursor_shape);
            });
        }

        self.blink_manager.update(
            cx,
            if should_blink {
                BlinkManager::enable
            } else {
                BlinkManager::disable
            },
        );

        if breadcrumb_visibility_changed {
            cx.emit(ItemEvent::UpdateBreadcrumbs);
        }
        cx.notify();
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        if self
            .terminal
            .read(cx)
            .last_content
            .mode
            .contains(Modes::ALT_SCREEN)
        {
            self.terminal.update(cx, |term, cx| {
                term.try_keystroke(
                    &Keystroke::parse("ctrl-cmd-space").unwrap(),
                    TerminalSettings::get_global(cx).option_as_meta,
                )
            });
        } else {
            window.show_character_palette();
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.terminal.update(cx, |term, _| term.select_all());
        cx.notify();
    }

    fn clear(&mut self, _: &Clear, _: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        self.scroll_top = px(0.);
        self.terminal.update(cx, |term, _| term.clear());
        cx.notify();
    }

    fn max_scroll_top(&self, cx: &App) -> Pixels {
        let terminal = self.terminal.read(cx);

        let Some(block) = self.block_below_cursor.as_ref() else {
            return Pixels::ZERO;
        };

        let line_height = terminal.last_content().terminal_bounds.line_height;
        let viewport_lines = terminal.viewport_lines();
        let cursor_line = viewport_line_for_point(
            terminal.last_content.cursor.point,
            terminal.last_content.display_offset,
        )
        .unwrap_or_default();
        let max_scroll_top_in_lines =
            (block.height as usize).saturating_sub(viewport_lines.saturating_sub(cursor_line + 1));

        max_scroll_top_in_lines as f32 * line_height
    }

    fn scroll_wheel(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let terminal_content = self.terminal.read(cx).last_content();

        if self.block_below_cursor.is_some() && terminal_content.display_offset == 0 {
            let line_height = terminal_content.terminal_bounds.line_height;
            let y_delta = event.delta.pixel_delta(line_height).y;
            if y_delta < Pixels::ZERO || self.scroll_top > Pixels::ZERO {
                self.scroll_top = cmp::max(
                    Pixels::ZERO,
                    cmp::min(self.scroll_top - y_delta, self.max_scroll_top(cx)),
                );
                cx.notify();
                return;
            }
        }
        self.terminal.update(cx, |term, cx| {
            term.scroll_wheel(
                event,
                TerminalSettings::get_global(cx).scroll_multiplier.max(0.01),
                self.mouse_input_mode(),
            )
        });
    }

    fn is_alt_screen(&self, cx: &App) -> bool {
        self.terminal
            .read(cx)
            .last_content
            .mode
            .contains(Modes::ALT_SCREEN)
    }

    fn scroll_line_up(&mut self, _: &ScrollLineUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_alt_screen(cx) {
            cx.propagate();
            return;
        }

        let terminal_content = self.terminal.read(cx).last_content();
        if self.block_below_cursor.is_some()
            && terminal_content.display_offset == 0
            && self.scroll_top > Pixels::ZERO
        {
            let line_height = terminal_content.terminal_bounds.line_height;
            self.scroll_top = cmp::max(self.scroll_top - line_height, Pixels::ZERO);
            return;
        }

        self.terminal.update(cx, |term, _| term.scroll_line_up());
        cx.notify();
    }

    fn scroll_line_down(&mut self, _: &ScrollLineDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_alt_screen(cx) {
            cx.propagate();
            return;
        }

        let terminal_content = self.terminal.read(cx).last_content();
        if self.block_below_cursor.is_some() && terminal_content.display_offset == 0 {
            let max_scroll_top = self.max_scroll_top(cx);
            if self.scroll_top < max_scroll_top {
                let line_height = terminal_content.terminal_bounds.line_height;
                self.scroll_top = cmp::min(self.scroll_top + line_height, max_scroll_top);
            }
            return;
        }

        self.terminal.update(cx, |term, _| term.scroll_line_down());
        cx.notify();
    }

    fn scroll_page_up(&mut self, _: &ScrollPageUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_alt_screen(cx) {
            cx.propagate();
            return;
        }

        if self.scroll_top == Pixels::ZERO {
            self.terminal.update(cx, |term, _| term.scroll_page_up());
        } else {
            let line_height = self
                .terminal
                .read(cx)
                .last_content
                .terminal_bounds
                .line_height();
            let visible_block_lines = (self.scroll_top / line_height) as usize;
            let viewport_lines = self.terminal.read(cx).viewport_lines();
            let visible_content_lines = viewport_lines - visible_block_lines;

            if visible_block_lines >= viewport_lines {
                self.scroll_top = ((visible_block_lines - viewport_lines) as f32) * line_height;
            } else {
                self.scroll_top = px(0.);
                self.terminal
                    .update(cx, |term, _| term.scroll_up_by(visible_content_lines));
            }
        }
        cx.notify();
    }

    fn scroll_page_down(&mut self, _: &ScrollPageDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_alt_screen(cx) {
            cx.propagate();
            return;
        }

        self.terminal.update(cx, |term, _| term.scroll_page_down());
        let terminal = self.terminal.read(cx);
        if terminal.last_content().display_offset < terminal.viewport_lines() {
            self.scroll_top = self.max_scroll_top(cx);
        }
        cx.notify();
    }

    fn scroll_to_top(&mut self, _: &ScrollToTop, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_alt_screen(cx) {
            cx.propagate();
            return;
        }

        self.terminal.update(cx, |term, _| term.scroll_to_top());
        cx.notify();
    }

    fn scroll_to_bottom(&mut self, _: &ScrollToBottom, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_alt_screen(cx) {
            cx.propagate();
            return;
        }

        self.terminal.update(cx, |term, _| term.scroll_to_bottom());
        if self.block_below_cursor.is_some() {
            self.scroll_top = self.max_scroll_top(cx);
        }
        cx.notify();
    }

    fn toggle_vi_mode(&mut self, _: &ToggleViMode, _: &mut Window, cx: &mut Context<Self>) {
        self.terminal.update(cx, |term, _| term.toggle_vi_mode());
        cx.notify();
    }

    pub fn should_show_cursor(&self, focused: bool, cx: &mut Context<Self>) -> bool {
        // Always show cursor when not focused or in special modes
        if !focused
            || self
                .terminal
                .read(cx)
                .last_content
                .mode
                .contains(Modes::ALT_SCREEN)
        {
            return true;
        }

        // When focused, check blinking settings and blink manager state
        match TerminalSettings::get_global(cx).blinking {
            TerminalBlink::Off => true,
            TerminalBlink::TerminalControlled => {
                !self.blinking_terminal_enabled || self.blink_manager.read(cx).visible()
            }
            TerminalBlink::On => self.blink_manager.read(cx).visible(),
        }
    }

    pub fn pause_cursor_blinking(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.blink_manager.update(cx, BlinkManager::pause_blinking);
    }

    pub fn terminal(&self) -> &Entity<Terminal> {
        &self.terminal
    }

    pub fn set_block_below_cursor(
        &mut self,
        block: BlockProperties,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.block_below_cursor = Some(Rc::new(block));
        self.scroll_to_bottom(&ScrollToBottom, window, cx);
        cx.notify();
    }

    pub fn clear_block_below_cursor(&mut self, cx: &mut Context<Self>) {
        self.block_below_cursor = None;
        self.scroll_top = Pixels::ZERO;
        cx.notify();
    }

    ///Attempt to paste the clipboard into the terminal
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.terminal.update(cx, |term, _| term.copy(None));
        cx.notify();
    }

    /// Specific handler for the [`editor::actions::Copy`] action in order for
    /// the `Edit > Copy` menu item to not be disabled, as the app expects a
    /// handler for this action in order to enable/disable the menu item.
    fn editor_copy(
        &mut self,
        _: &editor::actions::Copy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy(&Copy, window, cx);
    }

    ///Attempt to paste the clipboard into the terminal
    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(clipboard) = cx.read_from_clipboard() else {
            return;
        };

        match clipboard.entries().first() {
            Some(ClipboardEntry::Image(image)) if !image.bytes.is_empty() => {
                self.forward_ctrl_v(cx);
            }
            Some(ClipboardEntry::ExternalPaths(paths)) => {
                self.add_paths_to_terminal(paths.paths(), window, cx);
            }
            _ => {
                if let Some(text) = clipboard.text() {
                    self.terminal
                        .update(cx, |terminal, _cx| terminal.paste(&text));
                }
            }
        }
    }

    /// Specific handler for the [`editor::actions::Paste`] action in order for
    /// the `Edit > Paste` menu item to not be disabled, as the app expects a
    /// handler for this action in order to enable/disable the menu item.
    fn editor_paste(
        &mut self,
        _: &editor::actions::Paste,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste(&Paste, window, cx);
    }

    ///Attempt to paste the clipboard text into the terminal
    fn paste_text(&mut self, _: &PasteText, _: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(clipboard) = cx.read_from_clipboard() else {
            return;
        };

        if let Some(text) = clipboard.text() {
            self.terminal
                .update(cx, |terminal, _cx| terminal.paste(&text));
        }
    }

    /// Emits a raw Ctrl+V so TUI agents can read the OS clipboard directly
    /// and attach images using their native workflows.
    fn forward_ctrl_v(&self, cx: &mut Context<Self>) {
        self.terminal.update(cx, |term, _| {
            term.input(vec![0x16]);
        });
    }

    pub fn add_paths_to_terminal(&self, paths: &[PathBuf], window: &mut Window, cx: &mut App) {
        if self.read_only {
            return;
        }
        let mut text = paths
            .iter()
            .filter_map(|path| Some(format!(" {}", shlex::try_quote(path.to_str()?).ok()?)))
            .collect::<String>();
        text.push(' ');
        window.focus(&self.focus_handle(cx), cx);
        self.terminal.update(cx, |terminal, _| {
            terminal.paste(&text);
        });
    }

    fn send_text(&mut self, text: &SendText, _: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        self.clear_bell(cx);
        self.blink_manager.update(cx, BlinkManager::pause_blinking);
        self.terminal.update(cx, |term, _| {
            term.input(text.0.to_string().into_bytes());
        });
    }

    fn send_keystroke(&mut self, text: &SendKeystroke, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(keystroke) = Keystroke::parse(&text.0).log_err() {
            self.clear_bell(cx);
            self.blink_manager.update(cx, BlinkManager::pause_blinking);
            self.process_keystroke(&keystroke, cx);
        }
    }

    fn dispatch_context(&self, cx: &App) -> KeyContext {
        let mut dispatch_context = KeyContext::new_with_defaults();
        dispatch_context.add("Terminal");

        if self.terminal.read(cx).vi_mode_enabled() {
            dispatch_context.add("vi_mode");
        }

        let mode = self.terminal.read(cx).last_content.mode;
        dispatch_context.set(
            "screen",
            if mode.contains(Modes::ALT_SCREEN) {
                "alt"
            } else {
                "normal"
            },
        );

        if mode.contains(Modes::APP_CURSOR) {
            dispatch_context.add("DECCKM");
        }
        if mode.contains(Modes::APP_KEYPAD) {
            dispatch_context.add("DECPAM");
        } else {
            dispatch_context.add("DECPNM");
        }
        if mode.contains(Modes::SHOW_CURSOR) {
            dispatch_context.add("DECTCEM");
        }
        if mode.contains(Modes::LINE_WRAP) {
            dispatch_context.add("DECAWM");
        }
        if mode.contains(Modes::ORIGIN) {
            dispatch_context.add("DECOM");
        }
        if mode.contains(Modes::INSERT) {
            dispatch_context.add("IRM");
        }
        //LNM is apparently the name for this. https://vt100.net/docs/vt510-rm/LNM.html
        if mode.contains(Modes::LINE_FEED_NEW_LINE) {
            dispatch_context.add("LNM");
        }
        if mode.contains(Modes::FOCUS_IN_OUT) {
            dispatch_context.add("report_focus");
        }
        if mode.contains(Modes::ALTERNATE_SCROLL) {
            dispatch_context.add("alternate_scroll");
        }
        if mode.contains(Modes::BRACKETED_PASTE) {
            dispatch_context.add("bracketed_paste");
        }
        if mode.intersects(Modes::MOUSE_MODE) {
            dispatch_context.add("any_mouse_reporting");
        }
        {
            let mouse_reporting = if mode.contains(Modes::MOUSE_REPORT_CLICK) {
                "click"
            } else if mode.contains(Modes::MOUSE_DRAG) {
                "drag"
            } else if mode.contains(Modes::MOUSE_MOTION) {
                "motion"
            } else {
                "off"
            };
            dispatch_context.set("mouse_reporting", mouse_reporting);
        }
        {
            let format = if mode.contains(Modes::SGR_MOUSE) {
                "sgr"
            } else if mode.contains(Modes::UTF8_MOUSE) {
                "utf8"
            } else {
                "normal"
            };
            dispatch_context.set("mouse_format", format);
        };

        if self.terminal.read(cx).last_content.selection.is_some() {
            dispatch_context.add("selection");
        }

        dispatch_context
    }
}

fn subscribe_for_terminal_events(
    terminal: &Entity<Terminal>,
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut Context<TerminalView>,
) -> Vec<Subscription> {
    let terminal_subscription = cx.observe(terminal, |terminal_view, _, cx| {
        terminal_view.request_redraw(cx)
    });
    let mut previous_cwd = None;
    let terminal_events_subscription = cx.subscribe_in(
        terminal,
        window,
        move |terminal_view, terminal, event, window, cx| {
            let current_cwd = terminal.read(cx).working_directory();
            if current_cwd != previous_cwd {
                previous_cwd = current_cwd;
                terminal_view.mark_needs_serialize(cx);
            }

            match event {
                Event::Wakeup => {
                    terminal_view.request_redraw(cx);
                    if terminal_view.focus_handle.is_focused(window) {
                        window.invalidate_character_coordinates();
                    }
                    terminal_view.update_tab(cx);
                    terminal_view.invalidate_matches(cx);
                }

                Event::OutputReplaced => {
                    terminal_view.hover = None;
                    terminal_view.hover_tooltip_update = Task::ready(());
                    terminal_view.scroll_top = Pixels::ZERO;
                    terminal_view.scroll_handle.future_display_offset.set(None);
                    terminal_view.scroll_handle.update(terminal.read(cx));
                    terminal_view.block_below_cursor = None;
                    if terminal_view.focus_handle.is_focused(window) {
                        window.invalidate_character_coordinates();
                    }
                    cx.emit(SearchEvent::MatchesInvalidated);
                    cx.emit(SearchEvent::ActiveMatchChanged);
                    terminal_view.update_tab(cx);
                    terminal_view.request_redraw(cx);
                }

                Event::Bell => {
                    terminal_view.has_bell = true;
                    if let TerminalBell::System = TerminalSettings::get_global(cx).bell {
                        window.play_system_bell();
                    }
                    terminal_view.update_tab(cx);
                }

                Event::BlinkChanged(blinking) => {
                    terminal_view.blinking_terminal_enabled = *blinking;

                    // If in terminal-controlled mode and focused, update blink manager
                    if matches!(
                        TerminalSettings::get_global(cx).blinking,
                        TerminalBlink::TerminalControlled
                    ) && terminal_view.focus_handle.is_focused(window)
                    {
                        terminal_view.blink_manager.update(cx, |manager, cx| {
                            if *blinking {
                                manager.enable(cx);
                            } else {
                                manager.disable(cx);
                            }
                        });
                    }
                }

                Event::TitleChanged => {
                    terminal_view.update_agent_activity(window, cx);
                    terminal_view.update_tab(cx);
                }

                Event::NewNavigationTarget(maybe_navigation_target) => {
                    match maybe_navigation_target
                        .as_ref()
                        .zip(terminal.read(cx).last_content.last_hovered_word.as_ref())
                    {
                        Some((MaybeNavigationTarget::Url(url), hovered_word)) => {
                            if Some(hovered_word)
                                != terminal_view
                                    .hover
                                    .as_ref()
                                    .map(|hover| &hover.hovered_word)
                            {
                                terminal_view.hover = Some(HoverTarget {
                                    tooltip: url.clone(),
                                    hovered_word: hovered_word.clone(),
                                });
                                terminal_view.hover_tooltip_update = Task::ready(());
                                cx.notify();
                            }
                        }
                        Some((MaybeNavigationTarget::PathLike(path_like_target), hovered_word)) => {
                            if Some(hovered_word)
                                != terminal_view
                                    .hover
                                    .as_ref()
                                    .map(|hover| &hover.hovered_word)
                            {
                                terminal_view.hover = None;
                                terminal_view.hover_tooltip_update = hover_path_like_target(
                                    &workspace,
                                    hovered_word.clone(),
                                    path_like_target,
                                    cx,
                                );
                                cx.notify();
                            }
                        }
                        None => {
                            terminal_view.hover = None;
                            terminal_view.hover_tooltip_update = Task::ready(());
                            cx.notify();
                        }
                    }
                }

                Event::Open(maybe_navigation_target) => match maybe_navigation_target {
                    MaybeNavigationTarget::Url(url) => open_link(url, window, cx),
                    MaybeNavigationTarget::PathLike(path_like_target) => open_path_like_target(
                        &workspace,
                        terminal_view,
                        path_like_target,
                        window,
                        cx,
                    ),
                },
                Event::BreadcrumbsChanged => {
                    terminal_view.update_agent_activity(window, cx);
                    terminal_view.update_tab(cx);
                    cx.emit(ItemEvent::UpdateBreadcrumbs);
                }
                Event::CloseTerminal => cx.emit(ItemEvent::CloseItem),
                Event::SelectionsChanged => {
                    window.invalidate_character_coordinates();
                    cx.emit(SearchEvent::ActiveMatchChanged)
                }
            }
        },
    );
    vec![terminal_subscription, terminal_events_subscription]
}

fn regex_search_for_query(query: &SearchQuery) -> Option<Search> {
    let str = query.as_str();
    if query.is_regex() {
        if str == "." {
            return None;
        }
        Search::new(str)
    } else {
        Search::new(&regex::escape(str))
    }
}

#[derive(Default)]
struct TerminalScrollbarSettingsWrapper;

impl ScrollbarVisibility for TerminalScrollbarSettingsWrapper {
    fn visibility(&self, cx: &App) -> scrollbars::ShowScrollbar {
        TerminalSettings::get_global(cx)
            .scrollbar
            .show
            .map(ui_scrollbar_settings_from_raw)
            .unwrap_or_else(|| EditorSettings::get_global(cx).scrollbar.show)
    }
}

impl TerminalView {
    /// Attempts to process a keystroke in the terminal. Returns true if handled.
    ///
    /// In vi mode, explicitly triggers a re-render because vi navigation (like j/k)
    /// updates the cursor locally without sending data to the shell, so there's no
    /// shell output to automatically trigger a re-render.
    fn process_keystroke(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if self.read_only && !self.terminal.read(cx).vi_mode_enabled() {
            return false;
        }
        let (handled, vi_mode_enabled) = self.terminal.update(cx, |term, cx| {
            (
                term.try_keystroke(keystroke, TerminalSettings::get_global(cx).option_as_meta),
                term.vi_mode_enabled(),
            )
        });

        if handled && vi_mode_enabled {
            cx.notify();
        }

        handled
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_bell(cx);
        self.pause_cursor_blinking(window, cx);

        if event.prefer_character_input
            && event.keystroke.key_char.is_some()
            && !self.terminal.read(cx).vi_mode_enabled()
        {
            return;
        }

        if self.process_keystroke(&event.keystroke, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn cursor_shape(&self) -> CursorShape {
        self.cursor_shape
    }

    fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal.update(cx, |terminal, _| {
            terminal.set_cursor_shape(self.cursor_shape);
            if !self.read_only {
                terminal.focus_in();
            }
        });

        let should_blink = match TerminalSettings::get_global(cx).blinking {
            TerminalBlink::Off => false,
            TerminalBlink::On => true,
            TerminalBlink::TerminalControlled => self.blinking_terminal_enabled,
        };

        if should_blink {
            self.blink_manager.update(cx, BlinkManager::enable);
        }

        self.visit_agent_session(cx);

        // Like IntelliJ, switching to the built-in terminal saves the modified files, so that
        // the commands run there see them. Deferred, because collecting the files reads every
        // item of the workspace, this terminal included, which is being updated right now.
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            if let Some(workspace) = workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    workspace
                        .autosave_dirty_items(AutosaveTrigger::SwitchAway, window, cx)
                        .detach();
                });
            }
        });

        window.invalidate_character_coordinates();
        cx.notify();
    }

    fn focus_out(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.blink_manager.update(cx, BlinkManager::disable);
        self.terminal.update(cx, |terminal, _| {
            if !self.read_only {
                terminal.focus_out();
            }
            terminal.set_cursor_shape(CursorShape::Hollow);
        });
        cx.notify();
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.redraw_requested = false;
        // TODO: this should be moved out of render
        self.scroll_handle.update(self.terminal.read(cx));
        let background = cx.theme().colors().editor_background;

        if let Some(new_display_offset) = self.scroll_handle.future_display_offset.take() {
            self.terminal.update(cx, |term, _| {
                let delta = new_display_offset as i32 - term.last_content.display_offset as i32;
                match delta.cmp(&0) {
                    cmp::Ordering::Greater => term.scroll_up_by(delta as usize),
                    cmp::Ordering::Less => term.scroll_down_by(-delta as usize),
                    cmp::Ordering::Equal => {}
                }
            });
        }

        let terminal_handle = self.terminal.clone();
        let terminal_view_handle = cx.entity();

        let focused = self.focus_handle.is_focused(window);

        div()
            .id("terminal-view")
            .size_full()
            .relative()
            .track_focus(&self.focus_handle(cx))
            .key_context(self.dispatch_context(cx))
            .on_action(cx.listener(TerminalView::send_text))
            .on_action(cx.listener(TerminalView::send_keystroke))
            .on_action(cx.listener(TerminalView::copy))
            .on_action(cx.listener(TerminalView::editor_copy))
            .on_action(cx.listener(TerminalView::paste))
            .on_action(cx.listener(TerminalView::editor_paste))
            .on_action(cx.listener(TerminalView::paste_text))
            .on_action(cx.listener(TerminalView::clear))
            .on_action(cx.listener(TerminalView::scroll_line_up))
            .on_action(cx.listener(TerminalView::scroll_line_down))
            .on_action(cx.listener(TerminalView::scroll_page_up))
            .on_action(cx.listener(TerminalView::scroll_page_down))
            .on_action(cx.listener(TerminalView::scroll_to_top))
            .on_action(cx.listener(TerminalView::scroll_to_bottom))
            .on_action(cx.listener(TerminalView::toggle_vi_mode))
            .on_action(cx.listener(TerminalView::show_character_palette))
            .on_action(cx.listener(TerminalView::select_all))
            .on_action(cx.listener(TerminalView::rename_terminal))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if !this
                        .terminal
                        .read(cx)
                        .mouse_mode(event.modifiers.shift, this.mouse_input_mode())
                    {
                        let has_selected_text = this
                            .terminal
                            .read(cx)
                            .selection_text()
                            .is_some_and(|text| !text.trim().is_empty());
                        if !has_selected_text {
                            this.terminal.update(cx, |terminal, _| {
                                terminal.select_word_at_event_position(event);
                            });
                        }
                        this.deploy_context_menu(event.position, window, cx);
                        cx.notify();
                    }
                }),
            )
            .child(
                // TODO: Oddly this wrapper div is needed for TerminalElement to not steal events from the context menu
                div()
                    .id("terminal-view-container")
                    .size_full()
                    .bg(background)
                    .child(ui::background_image_layer(
                        ui::BackgroundImageTarget::EditorAndTools,
                        ui::BackgroundImageArea::Window,
                        background,
                        true,
                        gpui::Corners::default(),
                    ))
                    .child(TerminalElement::new(
                        terminal_handle,
                        terminal_view_handle,
                        self.workspace.clone(),
                        self.focus_handle.clone(),
                        focused,
                        self.should_show_cursor(focused, cx),
                        self.block_below_cursor.clone(),
                    ))
                    .custom_scrollbars(
                        Scrollbars::for_settings::<TerminalScrollbarSettingsWrapper>()
                            .show_along(ScrollAxes::Vertical)
                            .with_stable_track_along(
                                ScrollAxes::Vertical,
                                cx.theme().colors().editor_background,
                            )
                            .tracked_scroll_handle(&self.scroll_handle),
                        window,
                        cx,
                    ),
            )
            .children(self.context_menu.as_ref().map(|(menu, position, _)| {
                deferred(
                    anchored()
                        .position(*position)
                        .anchor(gpui::Anchor::TopLeft)
                        .child(menu.clone()),
                )
                .with_priority(1)
            }))
    }
}

impl Item for TerminalView {
    type Event = ItemEvent;

    fn tab_tooltip_content(&self, cx: &App) -> Option<TabTooltipContent> {
        Some(TabTooltipContent::Custom(Box::new(Tooltip::element({
            let terminal = self.terminal().read(cx);
            let title = terminal.title(false);
            let pid = terminal.pid_getter()?.fallback_pid();

            move |_, _| {
                v_flex()
                    .gap(px(2.))
                    .child(Label::new(title.clone()))
                    .child(
                        Label::new(format!("Process ID (PID): {}", pid))
                            .color(Color::Placeholder)
                            .size(LabelSize::Small),
                    )
                    .into_any_element()
            }
        }))))
    }

    fn tab_content(&self, params: TabContentParams, _window: &Window, cx: &App) -> AnyElement {
        let terminal = self.terminal().read(cx);
        let title = self
            .custom_title
            .as_ref()
            .filter(|title| !title.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| terminal.title(true));
        let title = match params.max_title_len {
            Some(max_title_len) => util::truncate_and_trailoff(&title, max_title_len),
            None => title,
        };

        let self_handle = self.self_handle.clone();
        h_flex()
            .min_w_0()
            .when(!self.is_renaming(), |this| this.overflow_hidden())
            .when(!params.selected, |this| {
                this.track_focus(&self.focus_handle)
            })
            .on_action(move |action: &RenameTerminal, window, cx| {
                self_handle
                    .update(cx, |this, cx| this.rename_terminal(action, window, cx))
                    .ok();
            })
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .child(
                        Label::new(title)
                            .single_line()
                            .truncate()
                            .size(params.label_size.unwrap_or_default())
                            .color(params.text_color())
                            .when(self.is_renaming(), |this| this.alpha(0.)),
                    )
                    .when_some(self.rename_editor.clone(), |this, editor| {
                        let self_handle = self.self_handle.clone();
                        let self_handle_cancel = self.self_handle.clone();
                        this.child(
                            ui::field(cx)
                                .absolute()
                                .top(px(-4.))
                                .left(px(-10.))
                                .right(px(-10.))
                                .shadow(vec![ui::keyboard_focus_ring(
                                    cx.theme().colors().border_focused,
                                )])
                                .child(div().flex_1().min_w_0().child(editor))
                                .on_action(move |_: &menu::Confirm, window, cx| {
                                    self_handle
                                        .update(cx, |this, cx| {
                                            this.finish_renaming(true, window, cx)
                                        })
                                        .ok();
                                })
                                .on_action(move |_: &menu::Cancel, window, cx| {
                                    self_handle_cancel
                                        .update(cx, |this, cx| {
                                            this.finish_renaming(false, window, cx)
                                        })
                                        .ok();
                                }),
                        )
                    }),
            )
            .into_any()
    }

    fn tab_icon(&self, _window: &Window, cx: &App) -> Option<Icon> {
        Some(Icon::new(icon_for_ai_harness(
            self.terminal.read(cx).ai_harness(),
        )))
    }

    fn has_tab_editor(&self, _cx: &App) -> bool {
        self.rename_editor.is_some()
    }

    fn tab_activity(&self, cx: &App) -> Option<ActivityIndicatorKind> {
        let session = self.agent_session.as_ref()?;
        cx.try_global::<AgentActivity>()?
            .session_activity(session.id)
    }

    fn tab_content_text(&self, detail: usize, cx: &App) -> SharedString {
        if let Some(custom_title) = self.custom_title.as_ref().filter(|l| !l.trim().is_empty()) {
            return custom_title.clone().into();
        }
        let terminal = self.terminal().read(cx);
        terminal.title(detail == 0).into()
    }

    fn handle_drop(
        &self,
        active_pane: &Pane,
        dropped: &dyn Any,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let Some(project) = self.project.upgrade() else {
            return false;
        };

        if let Some(paths) = dropped.downcast_ref::<ExternalPaths>() {
            let is_local = project.read(cx).is_local();
            if is_local {
                self.add_paths_to_terminal(paths.paths(), window, cx);
                return true;
            }

            return false;
        } else if let Some(tab) = dropped.downcast_ref::<DraggedTab>() {
            let Some(self_handle) = self.self_handle.upgrade() else {
                return false;
            };

            let Some(workspace) = self.workspace.upgrade() else {
                return false;
            };

            let Some(this_pane) = workspace.read(cx).pane_for(&self_handle) else {
                return false;
            };

            let item = if tab.pane == this_pane {
                active_pane.item_for_index(tab.ix)
            } else {
                tab.pane.read(cx).item_for_index(tab.ix)
            };

            let Some(item) = item else {
                return false;
            };

            if item.downcast::<TerminalView>().is_some() {
                let Some(split_direction) = active_pane.drag_split_direction() else {
                    return false;
                };

                let Some(terminal_panel) = workspace.read(cx).panel::<TerminalPanel>(cx) else {
                    return false;
                };

                if !terminal_panel.read(cx).center.panes().contains(&&this_pane) {
                    return false;
                }

                let source = tab.pane.clone();
                let item_id_to_move = item.item_id();
                let is_zoomed = {
                    let terminal_panel = terminal_panel.read(cx);
                    if terminal_panel.active_pane == this_pane {
                        active_pane.is_zoomed()
                    } else {
                        terminal_panel.active_pane.read(cx).is_zoomed()
                    }
                };

                let workspace = workspace.downgrade();
                let terminal_panel = terminal_panel.downgrade();
                // Defer the split operation to avoid re-entrancy panic.
                // The pane may be the one currently being updated, so we cannot
                // call mark_positions (via split) synchronously.
                window
                    .spawn(cx, async move |cx| {
                        cx.update(|window, cx| {
                            let Ok(new_pane) = terminal_panel.update(cx, |terminal_panel, cx| {
                                let new_pane = terminal_panel::new_terminal_pane(
                                    workspace, project, is_zoomed, window, cx,
                                );
                                terminal_panel.apply_tab_bar_buttons(&new_pane, cx);
                                terminal_panel.center.split(
                                    &this_pane,
                                    &new_pane,
                                    split_direction,
                                    cx,
                                );
                                anyhow::Ok(new_pane)
                            }) else {
                                return;
                            };

                            let Some(new_pane) = new_pane.log_err() else {
                                return;
                            };

                            workspace::move_item(
                                &source,
                                &new_pane,
                                item_id_to_move,
                                new_pane.read(cx).active_item_index(),
                                true,
                                window,
                                cx,
                            );
                        })
                        .ok();
                    })
                    .detach();

                return true;
            } else {
                if let Some(project_path) = item.project_path(cx)
                    && let Some(path) = project.read(cx).absolute_path(&project_path, cx)
                {
                    self.add_paths_to_terminal(&[path], window, cx);
                    return true;
                }
            }

            return false;
        } else if let Some(selection) = dropped.downcast_ref::<DraggedSelection>() {
            let project = project.read(cx);
            let paths = selection
                .items()
                .map(|selected_entry| selected_entry.entry_id)
                .filter_map(|entry_id| project.path_for_entry(entry_id, cx))
                .filter_map(|project_path| project.absolute_path(&project_path, cx))
                .collect::<Vec<_>>();

            if !paths.is_empty() {
                self.add_paths_to_terminal(&paths, window, cx);
            }

            return true;
        } else if let Some(&entry_id) = dropped.downcast_ref::<ProjectEntryId>() {
            let project = project.read(cx);
            if let Some(path) = project
                .path_for_entry(entry_id, cx)
                .and_then(|project_path| project.absolute_path(&project_path, cx))
            {
                self.add_paths_to_terminal(&[path], window, cx);
            }

            return true;
        }

        false
    }

    fn tab_extra_context_menu_actions(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Vec<(SharedString, Box<dyn gpui::Action>)> {
        vec![("Rename".into(), Box::new(RenameTerminal))]
    }

    fn buffer_kind(&self, _: &App) -> workspace::item::ItemBufferKind {
        workspace::item::ItemBufferKind::Singleton
    }

    fn can_split(&self) -> bool {
        true
    }

    fn clone_on_split(
        &self,
        workspace_id: Option<WorkspaceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<Entity<Self>>> {
        let Ok(terminal) = self.project.update(cx, |project, cx| {
            let terminal_cwd = self.terminal.read(cx).working_directory();
            let project_cwd = project
                .active_project_directory(cx)
                .map(|it| it.to_path_buf());
            let cwd = preferred_split_cwd(terminal_cwd, project_cwd);
            project.clone_terminal(self.terminal(), cx, cwd)
        }) else {
            return Task::ready(None);
        };
        cx.spawn_in(window, async move |this, cx| {
            let terminal = terminal.await.log_err()?;
            this.update_in(cx, |this, window, cx| {
                cx.new(|cx| {
                    TerminalView::new(
                        terminal,
                        this.workspace.clone(),
                        workspace_id,
                        this.project.clone(),
                        window,
                        cx,
                    )
                })
            })
            .ok()
        })
    }

    fn is_dirty(&self, _cx: &App) -> bool {
        self.has_bell()
    }

    fn has_conflict(&self, _cx: &App) -> bool {
        false
    }

    fn can_save_as(&self, _cx: &App) -> bool {
        false
    }

    fn as_searchable(
        &self,
        handle: &Entity<Self>,
        _: &App,
    ) -> Option<Box<dyn SearchableItemHandle>> {
        Some(Box::new(handle.clone()))
    }

    fn breadcrumb_location(&self, cx: &App) -> ToolbarItemLocation {
        if self.show_breadcrumbs && !self.terminal().read(cx).breadcrumb_text.trim().is_empty() {
            ToolbarItemLocation::PrimaryLeft
        } else {
            ToolbarItemLocation::Hidden
        }
    }

    fn breadcrumbs(&self, cx: &App) -> Option<(Vec<HighlightedText>, Option<Font>)> {
        Some((
            vec![HighlightedText {
                text: self.terminal().read(cx).breadcrumb_text.clone().into(),
                highlights: vec![],
            }],
            None,
        ))
    }

    fn added_to_workspace(
        &mut self,
        workspace: &mut Workspace,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((new_id, old_id)) = workspace.database_id().zip(self.workspace_id) {
            log::debug!("Updating workspace id for the terminal, old: {old_id:?}, new: {new_id:?}",);
            let db = TerminalDb::global(cx);
            let entity_id = cx.entity_id().as_u64();
            cx.background_spawn(
                async move { db.update_workspace_id(new_id, old_id, entity_id).await },
            )
            .detach();
        }
        self.workspace_id = workspace.database_id();
    }

    fn to_item_events(event: &Self::Event, f: &mut dyn FnMut(ItemEvent)) {
        f(*event)
    }
}

impl SerializableItem for TerminalView {
    fn serialized_item_kind() -> &'static str {
        "Terminal"
    }

    fn cleanup(
        workspace_id: WorkspaceId,
        alive_items: Vec<workspace::ItemId>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<()>> {
        let db = TerminalDb::global(cx);
        delete_unloaded_items(alive_items, workspace_id, "terminals", &db, cx)
    }

    fn serialize(
        &mut self,
        _workspace: &mut Workspace,
        item_id: workspace::ItemId,
        _closing: bool,
        cx: &mut Context<Self>,
    ) -> Option<Task<anyhow::Result<()>>> {
        let terminal = self.terminal().read(cx);
        if !self.needs_serialize {
            return None;
        }

        let workspace_id = self.workspace_id?;
        let cwd = terminal.working_directory();
        let custom_title = self.custom_title.clone();
        self.needs_serialize = false;

        let db = TerminalDb::global(cx);
        Some(cx.background_spawn(async move {
            if let Some(cwd) = cwd {
                db.save_working_directory(item_id, workspace_id, cwd)
                    .await?;
            }
            db.save_custom_title(item_id, workspace_id, custom_title)
                .await?;
            Ok(())
        }))
    }

    fn should_serialize(&self, _: &Self::Event) -> bool {
        self.needs_serialize
    }

    fn deserialize(
        project: Entity<Project>,
        workspace: WeakEntity<Workspace>,
        workspace_id: WorkspaceId,
        item_id: workspace::ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Entity<Self>>> {
        window.spawn(cx, async move |cx| {
            let (cwd, custom_title) = cx
                .update(|_window, cx| {
                    let db = TerminalDb::global(cx);
                    let from_db = db
                        .get_working_directory(item_id, workspace_id)
                        .log_err()
                        .flatten();
                    let cwd = if from_db
                        .as_ref()
                        .is_some_and(|from_db| !from_db.as_os_str().is_empty())
                    {
                        from_db
                    } else {
                        workspace
                            .upgrade()
                            .and_then(|workspace| default_working_directory(workspace.read(cx), cx))
                    };
                    let custom_title = db
                        .get_custom_title(item_id, workspace_id)
                        .log_err()
                        .flatten()
                        .filter(|title| !title.trim().is_empty());
                    (cwd, custom_title)
                })
                .ok()
                .unwrap_or((None, None));

            let terminal = project
                .update(cx, |project, cx| project.create_terminal_shell(cwd, cx))
                .await?;
            cx.update(|window, cx| {
                cx.new(|cx| {
                    let mut view = TerminalView::new(
                        terminal,
                        workspace,
                        Some(workspace_id),
                        project.downgrade(),
                        window,
                        cx,
                    );
                    if custom_title.is_some() {
                        view.custom_title = custom_title;
                    }
                    view
                })
            })
        })
    }
}

impl SearchableItem for TerminalView {
    type Match = Range;

    fn supported_options(&self) -> SearchOptions {
        SearchOptions {
            case: false,
            word: false,
            regex: true,
            replacement: false,
            selection: false,
            select_all: false,
            find_in_results: false,
        }
    }

    /// Clear stored matches
    fn clear_matches(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.terminal().update(cx, |term, _| term.matches.clear())
    }

    /// Store matches returned from find_matches somewhere for rendering
    fn update_matches(
        &mut self,
        matches: &[Self::Match],
        _active_match_index: Option<usize>,
        _token: SearchToken,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminal()
            .update(cx, |term, _| term.matches = matches.to_vec())
    }

    /// Returns the selection content to pre-load into this search
    fn query_suggestion(
        &mut self,
        _seed_query_override: Option<SeedQuerySetting>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        self.terminal()
            .read(cx)
            .selection_text()
            .unwrap_or_default()
    }

    /// Focus match at given index into the Vec of matches
    fn activate_match(
        &mut self,
        index: usize,
        _: &[Self::Match],
        _token: SearchToken,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminal()
            .update(cx, |term, _| term.activate_match(index));
        cx.notify();
    }

    /// Add selections for all matches given.
    fn select_matches(
        &mut self,
        matches: &[Self::Match],
        _token: SearchToken,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminal()
            .update(cx, |term, _| term.select_matches(matches));
        cx.notify();
    }

    /// Get all of the matches for this query, should be done on the background
    fn find_matches(
        &mut self,
        query: Arc<SearchQuery>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Vec<Self::Match>> {
        if let Some(s) = regex_search_for_query(&query) {
            let matches = self
                .terminal()
                .update(cx, |term, cx| term.find_matches(s, cx));
            let (finished_tx, finished_rx) = oneshot::channel();
            self.running_search = Some(finished_rx);
            cx.background_spawn(async move {
                let matches = matches.await;
                drop(finished_tx);
                matches
            })
        } else {
            Task::ready(vec![])
        }
    }

    /// Reports back to the search toolbar what the active match should be (the selection)
    fn active_match_index(
        &mut self,
        direction: Direction,
        matches: &[Self::Match],
        _token: SearchToken,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        // Selection head might have a value if there's a selection that isn't
        // associated with a match. Therefore, if there are no matches, we should
        // report None, no matter the state of the terminal

        if !matches.is_empty() {
            if let Some(selection_head) = self.terminal().read(cx).selection_head {
                // If selection head is contained in a match. Return that match
                match direction {
                    Direction::Prev => {
                        // If no selection before selection head, return the first match
                        Some(
                            matches
                                .iter()
                                .enumerate()
                                .rev()
                                .find(|(_, search_match)| {
                                    search_match.contains(selection_head)
                                        || search_match.start() < selection_head
                                })
                                .map(|(ix, _)| ix)
                                .unwrap_or(0),
                        )
                    }
                    Direction::Next => {
                        // If no selection after selection head, return the last match
                        Some(
                            matches
                                .iter()
                                .enumerate()
                                .find(|(_, search_match)| {
                                    search_match.contains(selection_head)
                                        || search_match.start() > selection_head
                                })
                                .map(|(ix, _)| ix)
                                .unwrap_or(matches.len().saturating_sub(1)),
                        )
                    }
                }
            } else {
                // Matches found but no active selection, return the first last one (closest to cursor)
                Some(matches.len().saturating_sub(1))
            }
        } else {
            None
        }
    }
    fn replace(
        &mut self,
        _: &Self::Match,
        _: &SearchQuery,
        _token: SearchToken,
        _window: &mut Window,
        _: &mut Context<Self>,
    ) {
        // Replacement is not supported in terminal view, so this is a no-op.
    }
}

/// Gets the working directory for the given workspace, respecting the user's settings.
/// Falls back to home directory when no project directory is available.
pub fn default_working_directory(workspace: &Workspace, cx: &App) -> Option<PathBuf> {
    let directory = match &TerminalSettings::get_global(cx).working_directory {
        WorkingDirectory::CurrentFileDirectory => workspace
            .project()
            .read(cx)
            .active_entry_directory(cx)
            .or_else(|| current_project_directory(workspace, cx)),
        WorkingDirectory::CurrentProjectDirectory => current_project_directory(workspace, cx),
        WorkingDirectory::FirstProjectDirectory => first_project_directory(workspace, cx),
        WorkingDirectory::AlwaysHome => None,
        WorkingDirectory::Always { directory } => shellexpand::full(directory)
            .ok()
            .map(|dir| Path::new(&dir.to_string()).to_path_buf())
            .filter(|dir| dir.is_dir()),
    };

    directory.or_else(dirs::home_dir)
}

fn current_project_directory(workspace: &Workspace, cx: &App) -> Option<PathBuf> {
    workspace
        .project()
        .read(cx)
        .active_project_directory(cx)
        .as_deref()
        .map(Path::to_path_buf)
        .or_else(|| first_project_directory(workspace, cx))
}

///Gets the first project's home directory, or the home directory
fn first_project_directory(workspace: &Workspace, cx: &App) -> Option<PathBuf> {
    let worktree = workspace.worktrees(cx).next()?.read(cx);
    let worktree_path = worktree.abs_path();
    if worktree.root_entry()?.is_dir() {
        Some(worktree_path.to_path_buf())
    } else {
        // If worktree is a file, return its parent directory
        worktree_path.parent().map(|p| p.to_path_buf())
    }
}

fn icon_for_ai_harness(harness: Option<&terminal::AiHarness>) -> IconName {
    let Some(harness) = harness else {
        return IconName::Terminal;
    };
    match harness.command {
        "claude" => IconName::AiClaude,
        "gemini" => IconName::AiGemini,
        "codex" => IconName::AiOpenAi,
        "opencode" => IconName::AiOpenCode,
        "copilot" => IconName::Copilot,
        "kiro-cli" | "kiro-cli-chat" => IconName::AiKiro,
        _ => IconName::Sparkle,
    }
}

fn preferred_split_cwd(
    terminal_cwd: Option<PathBuf>,
    project_cwd: Option<PathBuf>,
) -> Option<PathBuf> {
    terminal_cwd.or(project_cwd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, UpdateGlobal, VisualTestContext};
    use project::{Entry, Project, ProjectPath, Worktree};
    use std::path::{Path, PathBuf};
    use util::paths::PathStyle;
    use util::rel_path::RelPath;
    use workspace::item::test::{TestItem, TestProjectItem};
    use workspace::{AppState, MultiWorkspace, SelectedEntry};

    fn expected_drop_text(paths: &[PathBuf]) -> String {
        let mut text = String::new();
        for path in paths {
            text.push(' ');
            text.push_str(&shlex::try_quote(path.to_str().unwrap()).unwrap());
        }
        text.push(' ');
        text
    }

    fn assert_drop_writes_to_terminal(
        pane: &Entity<Pane>,
        terminal_view_index: usize,
        terminal: &Entity<Terminal>,
        dropped: &dyn Any,
        expected_text: &str,
        window: &mut Window,
        cx: &mut Context<MultiWorkspace>,
    ) {
        let _ = terminal.update(cx, |terminal, _| terminal.take_input_log());

        let handled = pane.update(cx, |pane, cx| {
            pane.item_for_index(terminal_view_index)
                .unwrap()
                .handle_drop(pane, dropped, window, cx)
        });
        assert!(handled, "handle_drop should return true for {:?}", dropped);

        let mut input_log = terminal.update(cx, |terminal, _| terminal.take_input_log());
        assert_eq!(input_log.len(), 1, "expected exactly one write to terminal");
        let written =
            String::from_utf8(input_log.remove(0)).expect("terminal write should be valid UTF-8");
        assert_eq!(written, expected_text);
    }

    // DEC private mode 1049: a program writes this to enter the alternate screen buffer.
    const ENTER_ALT_SCREEN: &[u8] = b"\x1b[?1049h";

    // CSI `1;2A` = cursor-up with the xterm Shift modifier (`1 + 1` for Shift).
    const SHIFT_UP_ESCAPE: &[u8] = b"\x1b[1;2A";

    #[gpui::test]
    async fn replacing_output_resets_view_scrolling_hover_and_search(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, true, cx);
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        terminal.update(&mut cx, |terminal, cx| {
            terminal.write_raw_output(b"\x1b[1 q", cx);
        });
        cx.run_until_parked();
        assert!(terminal_view.read_with(&cx, |view, _| view.blinking_terminal_enabled));
        cx.update(|_, cx| {
            terminal_view.update(cx, |view, _| {
                view.scroll_top = px(25.);
                view.scroll_handle.future_display_offset.set(Some(3));
                view.hover = Some(HoverTarget {
                    tooltip: "stale".into(),
                    hovered_word: HoveredWord {
                        word: "stale".into(),
                        word_match: Range::new(
                            terminal::Point::new(0, 0),
                            terminal::Point::new(0, 5),
                        ),
                        id: 0,
                    },
                });
            });
            terminal.update(cx, |terminal, cx| {
                terminal.write_raw_output(b"old", cx);
                terminal.matches.push(Range::new(
                    terminal::Point::new(0, 0),
                    terminal::Point::new(0, 3),
                ));
                terminal
                    .replace_display_output(b"new", cx)
                    .expect("replace");
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let view = terminal_view.read(cx);
            assert_eq!(view.scroll_top, Pixels::ZERO);
            assert!(view.scroll_handle.future_display_offset.get().is_none());
            assert!(view.hover.is_none());
            assert!(view.is_read_only());
            assert!(!view.blinking_terminal_enabled);
            assert!(terminal.read(cx).matches.is_empty());
        });
    }

    #[gpui::test]
    async fn edit_menu_copy_and_paste_are_available_when_terminal_is_focused(
        cx: &mut TestAppContext,
    ) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
            assert!(window.is_action_available(&editor::actions::Copy, cx));
            assert!(window.is_action_available(&editor::actions::Paste, cx));

            cx.write_to_clipboard(gpui::ClipboardItem::new_string("foo".to_string()));
            terminal.update(cx, |terminal, _| terminal.take_input_log());
            window.dispatch_action(Box::new(editor::actions::Paste), cx);
        });
        cx.run_until_parked();

        cx.update(|_, cx| {
            let input_log = terminal.update(cx, |terminal, _| terminal.take_input_log());
            assert_eq!(input_log, vec![b"foo".to_vec()]);
        });
    }

    #[gpui::test]
    async fn read_only_blocks_input_actions_and_preserves_output(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        cx.update(load_default_keymap);
        let (pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, true, cx);
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);

        for output in [
            b"provider output".as_slice(),
            b"\x1b[?1049hprovider alternate-screen output".as_slice(),
        ] {
            let content = cx.update(|window, cx| {
                terminal.update(cx, |terminal, cx| {
                    terminal.write_output(output, cx);
                    terminal.sync(window, cx);
                    terminal.get_content()
                })
            });
            cx.simulate_keystrokes("a enter ctrl-v shift-up");
            cx.update(|_, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string("clipboard input".into()));
            });

            let actions: Vec<Box<dyn Action>> = vec![
                Box::new(SendText("direct input".into())),
                Box::new(SendKeystroke("enter".into())),
                Box::new(Paste),
                Box::new(editor::actions::Paste),
                Box::new(PasteText),
                Box::new(Clear),
                Box::new(ShowCharacterPalette),
            ];
            for action in actions {
                cx.update(|window, cx| window.dispatch_action(action, cx));
                cx.run_until_parked();
            }
            cx.update(|window, cx| {
                let paths = ExternalPaths(vec![PathBuf::from(util::path!("/root.txt"))].into());
                assert!(!pane.update(cx, |pane, cx| {
                    terminal_view.update(cx, |view, cx| view.handle_drop(pane, &paths, window, cx))
                }));
                terminal_view.update(cx, |view, cx| {
                    view.add_paths_to_terminal(paths.paths(), window, cx);
                });
                terminal.update(cx, |terminal, cx| {
                    terminal.sync(window, cx);
                    assert!(terminal.take_input_log().is_empty());
                    assert!(terminal.take_pty_write_log().is_empty());
                    assert_eq!(terminal.get_content(), content);
                });
            });
        }
    }

    #[gpui::test]
    async fn read_only_preserves_vi_navigation_without_enabling_input(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, true, cx);
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            terminal.update(cx, |terminal, cx| {
                terminal.write_output(b"first line\nsecond line\n", cx);
                terminal.sync(window, cx);
            });
            window.dispatch_action(Box::new(ToggleViMode), cx);
        });
        cx.run_until_parked();
        let cursor = terminal.read_with(&cx, |terminal, _| {
            assert!(terminal.vi_mode_enabled());
            terminal.last_content.cursor.point
        });
        cx.update(|window, cx| {
            window.dispatch_action(Box::new(SendKeystroke("k".into())), cx);
        });
        cx.run_until_parked();
        assert_eq!(
            terminal.read_with(&cx, |terminal, _| terminal.last_content.cursor.point.line),
            cursor.line - 1,
        );
        cx.simulate_keystrokes("v l");
        assert!(
            terminal
                .read_with(&cx, |terminal, _| terminal.selection_text())
                .is_some_and(|text| !text.is_empty()),
        );
        cx.simulate_keystrokes("y");
        assert!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
                .is_some_and(|text| !text.is_empty()),
        );
        cx.simulate_keystrokes("i");
        assert!(!terminal.read_with(&cx, |terminal, _| terminal.vi_mode_enabled()));
        cx.simulate_keystrokes("a enter");
        cx.update(|window, cx| {
            window.dispatch_action(Box::new(SendKeystroke("enter".into())), cx);
        });
        cx.run_until_parked();
        assert!(
            terminal
                .update(&mut cx, |terminal, _| terminal.take_input_log())
                .is_empty()
        );
    }

    #[gpui::test]
    async fn read_only_mouse_selection_and_focus_do_not_report_input(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, true, cx);
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            terminal.update(cx, |terminal, cx| {
                terminal.write_output(b"\x1b[?1003h\x1b[?1006h\x1b[?1004hhello world\n", cx);
                terminal.sync(window, cx);
                terminal.take_pty_write_log();
            });
            window.blur(cx);
        });
        cx.run_until_parked();
        let bounds = terminal.read_with(&cx, |terminal, _| terminal.last_content.terminal_bounds);
        let start =
            bounds.bounds.origin + gpui::point(bounds.cell_width * 0.1, bounds.line_height * 0.5);
        let end =
            bounds.bounds.origin + gpui::point(bounds.cell_width * 5.1, bounds.line_height * 0.5);
        cx.simulate_mouse_move(start, None, gpui::Modifiers::default());
        cx.simulate_mouse_down(start, MouseButton::Left, gpui::Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), gpui::Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, gpui::Modifiers::default());
        cx.update(|window, cx| window.dispatch_action(Box::new(Copy), cx));
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
            Some("hello".into()),
        );
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        assert!(
            terminal
                .update(&mut cx, |terminal, _| terminal.take_pty_write_log())
                .is_empty()
        );
    }

    #[gpui::test]
    async fn mouse_release_uses_the_same_scroll_offset_as_the_press(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        terminal.update(&mut cx, |terminal, cx| {
            terminal.write_output(b"\x1b[?1000h\x1b[?1006hhello world\n", cx);
        });
        cx.run_until_parked();
        let bounds = terminal.read_with(&cx, |terminal, _| terminal.last_content.terminal_bounds);
        terminal_view.update(&mut cx, |view, cx| {
            view.scroll_top = bounds.line_height * 2.0;
            cx.notify();
        });
        cx.run_until_parked();
        terminal.update(&mut cx, |terminal, _| terminal.take_pty_write_log());

        let position =
            bounds.bounds.origin + gpui::point(bounds.cell_width * 0.5, bounds.line_height * 1.5);
        cx.simulate_click(position, gpui::Modifiers::default());

        assert_eq!(
            terminal.update(&mut cx, |terminal, _| terminal.take_pty_write_log()),
            vec![b"\x1b[<0;1;4M".to_vec(), b"\x1b[<0;1;4m".to_vec()]
        );
    }

    fn set_autosave(autosave: settings::AutosaveSetting, cx: &mut TestAppContext) {
        cx.update(|cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.workspace.autosave = Some(autosave);
                });
            });
        });
    }

    fn add_modified_item(
        workspace: &Entity<Workspace>,
        window_handle: gpui::WindowHandle<MultiWorkspace>,
        cx: &mut TestAppContext,
    ) -> Entity<TestItem> {
        window_handle
            .update(cx, |_, window, cx| {
                let item = cx.new(|cx| {
                    TestItem::new(cx)
                        .with_dirty(true)
                        .with_project_items(&[TestProjectItem::new_dirty(1, "1.txt", cx)])
                });
                workspace.update(cx, |workspace, cx| {
                    workspace.add_item_to_active_pane(
                        Box::new(item.clone()),
                        None,
                        true,
                        window,
                        cx,
                    );
                });
                item
            })
            .unwrap()
    }

    #[gpui::test]
    async fn focusing_the_terminal_saves_modified_files(cx: &mut TestAppContext) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        set_autosave(settings::AutosaveSetting::OnWindowChange, cx);
        let item = add_modified_item(&workspace, window_handle, cx);
        cx.run_until_parked();
        item.read_with(cx, |item, _| assert_eq!(item.save_count, 0));

        add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();
        item.read_with(cx, |item, _| {
            assert_eq!(
                item.save_count, 1,
                "switching to the built-in terminal saves modified files, like IntelliJ"
            );
        });
    }

    #[gpui::test]
    async fn focusing_the_terminal_saves_modified_files_before_the_autosave_delay(
        cx: &mut TestAppContext,
    ) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        set_autosave(
            settings::AutosaveSetting::AfterDelay {
                milliseconds: 500.into(),
            },
            cx,
        );
        let item = add_modified_item(&workspace, window_handle, cx);
        cx.run_until_parked();
        item.read_with(cx, |item, _| assert_eq!(item.save_count, 0));

        add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();
        item.read_with(cx, |item, _| {
            assert_eq!(
                item.save_count, 1,
                "commands in the terminal see the last edit"
            );
        });
    }

    #[gpui::test]
    async fn focusing_the_terminal_formats_files_saved_while_typing(cx: &mut TestAppContext) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        set_autosave(
            settings::AutosaveSetting::AfterDelay {
                milliseconds: 500.into(),
            },
            cx,
        );
        let item = add_modified_item(&workspace, window_handle, cx);
        item.update(cx, |item, cx| {
            item.is_dirty = false;
            item.project_items[0].update(cx, |project_item, _| {
                project_item.is_dirty = false;
                project_item.needs_format_after_autosave = true;
            });
        });

        add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();
        item.read_with(cx, |item, _| {
            assert_eq!(item.formatted_save_count, 1);
            assert_eq!(item.save_count, 1);
        });
    }

    #[gpui::test]
    async fn focusing_the_terminal_keeps_modified_files_when_autosave_is_off(
        cx: &mut TestAppContext,
    ) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        set_autosave(settings::AutosaveSetting::Off, cx);
        let item = add_modified_item(&workspace, window_handle, cx);

        add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();
        item.read_with(cx, |item, _| assert_eq!(item.save_count, 0));
    }

    #[gpui::test]
    async fn shift_up_scrolls_history_in_normal_screen(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        cx.update(load_default_keymap);
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        let output = (0..200)
            .map(|line| format!("line {line}\n"))
            .collect::<String>();
        cx.update(|window, cx| {
            terminal.update(cx, |terminal, cx| {
                terminal.write_output(output.as_bytes(), cx);
                terminal.sync(window, cx);
            });
        });
        terminal.read_with(&cx, |terminal, _| {
            assert!(!terminal.last_content.mode.contains(Modes::ALT_SCREEN));
            assert_eq!(terminal.last_content.display_offset, 0);
        });

        cx.simulate_keystrokes("shift-up");
        cx.update(|window, cx| {
            terminal.update(cx, |terminal, cx| terminal.sync(window, cx));
        });

        assert_eq!(
            terminal.read_with(&cx, |terminal, _| terminal.last_content.display_offset),
            1,
            "shift-up should scroll terminal history in the normal screen",
        );
        assert!(
            terminal
                .update(&mut cx, |terminal, _| terminal.take_input_log())
                .is_empty(),
            "shift-up in the normal screen should not be forwarded to the shell",
        );
    }

    #[gpui::test]
    async fn shift_up_is_forwarded_to_program_in_alt_screen(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        cx.update(load_default_keymap);
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        cx.update(|window, cx| {
            terminal.update(cx, |terminal, cx| {
                terminal.write_output(ENTER_ALT_SCREEN, cx);
                terminal.sync(window, cx);
            });
        });
        terminal.read_with(&cx, |terminal, _| {
            assert!(terminal.last_content.mode.contains(Modes::ALT_SCREEN));
        });

        cx.simulate_keystrokes("shift-up");
        assert_eq!(
            terminal.update(&mut cx, |terminal, _| terminal.take_input_log()),
            vec![SHIFT_UP_ESCAPE.to_vec()],
            "shift-up should be forwarded to the program in the alternate screen",
        );
    }

    #[cfg(target_os = "linux")]
    #[gpui::test]
    async fn ctrl_q_is_forwarded_to_terminal_not_quit(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        cx.update(load_default_keymap);
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        cx.simulate_keystrokes("ctrl-q");
        assert_eq!(
            terminal.update(&mut cx, |terminal, _| terminal.take_input_log()),
            vec![vec![0x11]],
            "ctrl-q in a focused terminal should send 0x11 to the PTY, not trigger zed::Quit",
        );
    }

    #[gpui::test]
    async fn altgr_character_input_is_not_swallowed_as_meta_sequence(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        cx.update(|cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.terminal.get_or_insert_default().option_as_meta = Some(true);
                });
            });
        });
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);

        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        let mut altgr_a = Keystroke::parse("ctrl-alt-a").unwrap();
        altgr_a.key_char = Some("ą".to_string());

        let propagate = cx.update(|window, cx| {
            window
                .dispatch_event(
                    gpui::PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: altgr_a.clone(),
                        is_held: false,
                        prefer_character_input: true,
                    }),
                    cx,
                )
                .propagate
        });
        assert!(
            propagate,
            "a keystroke that produced a character must propagate so the platform can commit the text",
        );
        assert_eq!(
            terminal.update(&mut cx, |terminal, _| terminal.take_input_log()),
            Vec::<Vec<u8>>::new(),
            "AltGr-produced characters must not be sent as meta escape sequences",
        );

        let propagate = cx.update(|window, cx| {
            window
                .dispatch_event(
                    gpui::PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: altgr_a,
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                )
                .propagate
        });
        assert!(!propagate);
        assert_eq!(
            terminal.update(&mut cx, |terminal, _| terminal.take_input_log()),
            vec![b"\x1b\x01".to_vec()],
            "ctrl-alt-a without character input preference is still sent as meta ctrl-a",
        );
    }

    // Working directory calculation tests

    // No Worktrees in project -> home_dir()
    #[gpui::test]
    async fn no_worktree(cx: &mut TestAppContext) {
        let (project, workspace) = init_test(cx).await;
        cx.read(|cx| {
            let workspace = workspace.read(cx);
            let active_entry = project.read(cx).active_entry();

            //Make sure environment is as expected
            assert!(active_entry.is_none());
            assert!(workspace.worktrees(cx).next().is_none());

            let res = default_working_directory(workspace, cx);
            assert_eq!(res, dirs::home_dir());
            let res = first_project_directory(workspace, cx);
            assert_eq!(res, None);
        });
    }

    // No active entry, but a worktree, worktree is a file -> parent directory
    #[gpui::test]
    async fn no_active_entry_worktree_is_file(cx: &mut TestAppContext) {
        let (project, workspace) = init_test(cx).await;

        create_file_wt(project.clone(), "/root.txt", cx).await;
        cx.read(|cx| {
            let workspace = workspace.read(cx);
            let active_entry = project.read(cx).active_entry();

            //Make sure environment is as expected
            assert!(active_entry.is_none());
            assert!(workspace.worktrees(cx).next().is_some());

            let res = default_working_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/").to_path_buf()));
            let res = first_project_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/").to_path_buf()));
        });
    }

    // No active entry, but a worktree, worktree is a folder -> worktree_folder
    #[gpui::test]
    async fn no_active_entry_worktree_is_dir(cx: &mut TestAppContext) {
        let (project, workspace) = init_test(cx).await;

        let (_wt, _entry) = create_folder_wt(project.clone(), "/root/", cx).await;
        cx.update(|cx| {
            let workspace = workspace.read(cx);
            let active_entry = project.read(cx).active_entry();

            assert!(active_entry.is_none());
            assert!(workspace.worktrees(cx).next().is_some());

            let res = default_working_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/root/").to_path_buf()));
            let res = first_project_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/root/").to_path_buf()));
        });
    }

    // Active entry with a work tree, worktree is a file -> worktree_folder()
    #[gpui::test]
    async fn active_entry_worktree_is_file(cx: &mut TestAppContext) {
        let (project, workspace) = init_test(cx).await;

        let (_wt, _entry) = create_folder_wt(project.clone(), "/root1/", cx).await;
        let (wt2, entry2) = create_file_wt(project.clone(), "/root2.txt", cx).await;
        insert_active_entry_for(wt2, entry2, project.clone(), cx);

        cx.update(|cx| {
            let workspace = workspace.read(cx);
            let active_entry = project.read(cx).active_entry();

            assert!(active_entry.is_some());

            let res = default_working_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/root1/").to_path_buf()));
            let res = first_project_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/root1/").to_path_buf()));
        });
    }

    // Active entry, with a worktree, worktree is a folder -> worktree_folder
    #[gpui::test]
    async fn active_entry_worktree_is_dir(cx: &mut TestAppContext) {
        let (project, workspace) = init_test(cx).await;

        let (_wt, _entry) = create_folder_wt(project.clone(), "/root1/", cx).await;
        let (wt2, entry2) = create_folder_wt(project.clone(), "/root2/", cx).await;
        insert_active_entry_for(wt2, entry2, project.clone(), cx);

        cx.update(|cx| {
            let workspace = workspace.read(cx);
            let active_entry = project.read(cx).active_entry();

            assert!(active_entry.is_some());

            let res = default_working_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/root2/").to_path_buf()));
            let res = first_project_directory(workspace, cx);
            assert_eq!(res, Some(Path::new("/root1/").to_path_buf()));
        });
    }

    // active_entry_directory: No active entry -> returns None (used by CurrentFileDirectory)
    #[gpui::test]
    async fn active_entry_directory_no_active_entry(cx: &mut TestAppContext) {
        let (project, _workspace) = init_test(cx).await;

        let (_wt, _entry) = create_folder_wt(project.clone(), "/root/", cx).await;

        cx.update(|cx| {
            assert!(project.read(cx).active_entry().is_none());

            let res = project.read(cx).active_entry_directory(cx);
            assert_eq!(res, None);
        });
    }

    // active_entry_directory: Active entry is file -> returns parent directory (used by CurrentFileDirectory)
    #[gpui::test]
    async fn active_entry_directory_active_file(cx: &mut TestAppContext) {
        let (project, _workspace) = init_test(cx).await;

        let (wt, _entry) = create_folder_wt(project.clone(), "/root/", cx).await;
        let entry = create_file_in_worktree(wt.clone(), "src/main.rs", cx).await;
        insert_active_entry_for(wt, entry, project.clone(), cx);

        cx.update(|cx| {
            let res = project.read(cx).active_entry_directory(cx);
            assert_eq!(res, Some(Path::new("/root/src").to_path_buf()));
        });
    }

    // active_entry_directory: Active entry is directory -> returns that directory (used by CurrentFileDirectory)
    #[gpui::test]
    async fn active_entry_directory_active_dir(cx: &mut TestAppContext) {
        let (project, _workspace) = init_test(cx).await;

        let (wt, entry) = create_folder_wt(project.clone(), "/root/", cx).await;
        insert_active_entry_for(wt, entry, project.clone(), cx);

        cx.update(|cx| {
            let res = project.read(cx).active_entry_directory(cx);
            assert_eq!(res, Some(Path::new("/root/").to_path_buf()));
        });
    }

    #[gpui::test]
    async fn terminal_tabs_are_drawn_like_editor_tabs(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, _terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        window_handle
            .update(cx, |_, window, cx| {
                assert!(
                    terminal_view.read(cx).tab_icon(window, cx).is_some(),
                    "the pane draws the terminal icon in the same slot and size as a file icon"
                );
            })
            .unwrap();

        let cx = &mut gpui::VisualTestContext::from_window(window_handle.into(), cx);
        ui::standard_conformance::assert_follows_the_ui_standard(cx, "a terminal tab");
        assert_eq!(
            cx.debug_bounds_with_prefix("CLOSE_BUTTON-close tab").len(),
            1,
            "the active terminal tab closes with the standard close button"
        );
    }

    /// Creates a worktree with 1 file: /root.txt
    pub async fn init_test(cx: &mut TestAppContext) -> (Entity<Project>, Entity<Workspace>) {
        let (project, workspace, _) = init_test_with_window(cx).await;
        (project, workspace)
    }

    fn load_default_keymap(cx: &mut App) {
        cx.bind_keys(
            settings::KeymapFile::load_asset_allow_partial_failure(
                settings::DEFAULT_KEYMAP_PATH,
                cx,
            )
            .unwrap(),
        );
    }

    pub(super) fn add_display_only_terminal(
        project: &Entity<Project>,
        window_handle: gpui::WindowHandle<MultiWorkspace>,
        focus: bool,
        read_only: bool,
        cx: &mut TestAppContext,
    ) -> (Entity<Pane>, Entity<Terminal>, Entity<TerminalView>) {
        let project = project.clone();
        window_handle
            .update(cx, |multi_workspace, window, cx| {
                let workspace = multi_workspace.workspace().clone();
                let active_pane = workspace.read(cx).active_pane().clone();

                let terminal = cx.new(|cx| {
                    terminal::TerminalBuilder::new_display_only(
                        CursorShape::default(),
                        terminal::terminal_settings::AlternateScroll::On,
                        None,
                        0,
                        cx.background_executor(),
                        PathStyle::local(),
                    )
                    .subscribe(cx)
                });
                let terminal_view = cx.new(|cx| {
                    TerminalView::new(
                        terminal.clone(),
                        workspace.downgrade(),
                        None,
                        project.downgrade(),
                        window,
                        cx,
                    )
                    .with_read_only(read_only)
                });

                active_pane.update(cx, |pane, cx| {
                    pane.add_item(
                        Box::new(terminal_view.clone()),
                        true,
                        false,
                        None,
                        window,
                        cx,
                    );
                });

                if focus {
                    let focus_handle = terminal_view.read(cx).focus_handle.clone();
                    focus_handle.focus(window, cx);
                }

                (active_pane, terminal, terminal_view)
            })
            .unwrap()
    }

    /// Creates a worktree with 1 file /root.txt and returns the project, workspace, and window handle.
    pub(super) async fn init_test_with_window(
        cx: &mut TestAppContext,
    ) -> (
        Entity<Project>,
        Entity<Workspace>,
        gpui::WindowHandle<MultiWorkspace>,
    ) {
        let params = cx.update(AppState::test);
        cx.update(|cx| {
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });

        let project = Project::test(params.fs.clone(), [], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window_handle
            .read_with(cx, |mw, _| mw.workspace().clone())
            .unwrap();

        (project, workspace, window_handle)
    }

    /// Creates a file in the given worktree and returns its entry.
    async fn create_file_in_worktree(
        worktree: Entity<Worktree>,
        relative_path: impl AsRef<Path>,
        cx: &mut TestAppContext,
    ) -> Entry {
        cx.update(|cx| {
            worktree.update(cx, |worktree, cx| {
                worktree.create_entry(
                    RelPath::new(relative_path.as_ref(), PathStyle::local())
                        .unwrap()
                        .as_ref()
                        .into(),
                    false,
                    None,
                    cx,
                )
            })
        })
        .await
        .unwrap()
        .into_included()
        .unwrap()
    }

    /// Creates a worktree with 1 folder: /root{suffix}/
    async fn create_folder_wt(
        project: Entity<Project>,
        path: impl AsRef<Path>,
        cx: &mut TestAppContext,
    ) -> (Entity<Worktree>, Entry) {
        create_wt(project, true, path, cx).await
    }

    /// Creates a worktree with 1 file: /root{suffix}.txt
    async fn create_file_wt(
        project: Entity<Project>,
        path: impl AsRef<Path>,
        cx: &mut TestAppContext,
    ) -> (Entity<Worktree>, Entry) {
        create_wt(project, false, path, cx).await
    }

    async fn create_wt(
        project: Entity<Project>,
        is_dir: bool,
        path: impl AsRef<Path>,
        cx: &mut TestAppContext,
    ) -> (Entity<Worktree>, Entry) {
        let (wt, _) = project
            .update(cx, |project, cx| {
                project.find_or_create_worktree(path, true, cx)
            })
            .await
            .unwrap();

        let entry = cx
            .update(|cx| {
                wt.update(cx, |wt, cx| {
                    wt.create_entry(RelPath::empty_arc(), is_dir, None, cx)
                })
            })
            .await
            .unwrap()
            .into_included()
            .unwrap();

        (wt, entry)
    }

    pub fn insert_active_entry_for(
        wt: Entity<Worktree>,
        entry: Entry,
        project: Entity<Project>,
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            let p = ProjectPath {
                worktree_id: wt.read(cx).id(),
                path: entry.path,
            };
            project.update(cx, |project, cx| project.set_active_path(Some(p), cx));
        });
    }

    fn run_in_foreground(
        terminal: &Entity<Terminal>,
        command: &str,
        title: &str,
        cx: &mut TestAppContext,
    ) {
        terminal.update(cx, |terminal, cx| {
            terminal.simulate_foreground_command(command, title, cx)
        });
        cx.run_until_parked();
    }

    fn project_activity(
        workspace: &Entity<Workspace>,
        cx: &mut TestAppContext,
    ) -> Option<ActivityIndicatorKind> {
        cx.read(|cx| {
            cx.try_global::<AgentActivity>()
                .and_then(|activity| activity.workspace_activity(workspace.read(cx), cx))
        })
    }

    fn tab_activity(
        terminal_view: &Entity<TerminalView>,
        cx: &mut TestAppContext,
    ) -> Option<ActivityIndicatorKind> {
        terminal_view.read_with(cx, |terminal_view, cx| terminal_view.tab_activity(cx))
    }

    fn activate_window(window_handle: gpui::WindowHandle<MultiWorkspace>, cx: &mut TestAppContext) {
        window_handle
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        window_handle
            .update(cx, |_, window, _| assert!(window.is_window_active()))
            .unwrap();
    }

    fn open_tab(
        window_handle: gpui::WindowHandle<MultiWorkspace>,
        pane: &Entity<Pane>,
        terminal_view: &Entity<TerminalView>,
        cx: &mut TestAppContext,
    ) {
        window_handle
            .update(cx, |_, window, cx| {
                pane.update(cx, |pane, cx| {
                    let index = pane.index_for_item(terminal_view).unwrap();
                    pane.activate_item(index, true, true, window, cx);
                });
            })
            .unwrap();
        cx.run_until_parked();
    }

    fn tab_is_drawn_with(
        window_handle: gpui::WindowHandle<MultiWorkspace>,
        selector: &'static str,
        cx: &mut TestAppContext,
    ) -> bool {
        VisualTestContext::from_window(window_handle.into(), cx)
            .debug_bounds(selector)
            .is_some()
    }

    fn count_tab_updates(
        terminal_view: &Entity<TerminalView>,
        cx: &mut TestAppContext,
    ) -> (Rc<std::cell::Cell<usize>>, Subscription) {
        let updates = Rc::new(std::cell::Cell::new(0));
        let subscription = cx.update(|cx| {
            let updates = updates.clone();
            cx.subscribe(terminal_view, move |_, event: &ItemEvent, _| {
                if matches!(event, ItemEvent::UpdateTab) {
                    updates.set(updates.get() + 1);
                }
            })
        });
        (updates, subscription)
    }

    fn write_terminal_output(terminal: &Entity<Terminal>, output: &[u8], cx: &mut TestAppContext) {
        terminal.update(cx, |terminal, cx| terminal.write_output(output, cx));
        cx.run_until_parked();
    }

    fn drawn_text(terminal: &Entity<Terminal>, cx: &mut TestAppContext) -> String {
        terminal.read_with(cx, |terminal, _| {
            terminal
                .last_content()
                .cells
                .iter()
                .map(|cell| cell.character())
                .collect()
        })
    }

    #[gpui::test]
    async fn output_in_a_background_tab_notifies_once_and_is_drawn_when_the_tab_opens(
        cx: &mut TestAppContext,
    ) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();

        let notifications = Rc::new(std::cell::Cell::new(0));
        let _observation = cx.update(|cx| {
            let notifications = notifications.clone();
            cx.observe(&terminal_view, move |_, _| {
                notifications.set(notifications.get() + 1)
            })
        });
        let (tab_updates, _subscription) = count_tab_updates(&terminal_view, cx);

        for batch in 0..50 {
            write_terminal_output(&terminal, format!("batch {batch}\n").as_bytes(), cx);
        }

        assert!(
            notifications.get() <= 1,
            "a hidden terminal notified {} times",
            notifications.get()
        );
        assert_eq!(tab_updates.get(), 0);
        assert!(!drawn_text(&terminal, cx).contains("batch 49"));

        open_tab(window_handle, &pane, &terminal_view, cx);

        assert!(drawn_text(&terminal, cx).contains("batch 49"));
    }

    #[gpui::test]
    async fn a_visible_terminal_redraws_for_output_after_each_draw(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();

        for batch in 0..3 {
            write_terminal_output(&terminal, format!("batch {batch}\n").as_bytes(), cx);

            assert!(drawn_text(&terminal, cx).contains(&format!("batch {batch}")));
        }
    }

    #[gpui::test]
    async fn a_changed_title_updates_the_tab_once(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        run_in_foreground(&terminal, "omp", "π > Fix login", cx);
        let (tab_updates, _subscription) = count_tab_updates(&terminal_view, cx);

        run_in_foreground(&terminal, "omp", "π > Review diff", cx);

        assert_eq!(tab_updates.get(), 1);
    }

    #[gpui::test]
    async fn a_command_starting_and_finishing_updates_the_tab_once_each(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        run_in_foreground(&terminal, "zsh", "", cx);
        let (tab_updates, _subscription) = count_tab_updates(&terminal_view, cx);

        run_in_foreground(&terminal, "cargo", "", cx);
        assert_eq!(tab_updates.get(), 1);

        run_in_foreground(&terminal, "zsh", "", cx);
        assert_eq!(tab_updates.get(), 2);
    }

    #[gpui::test]
    async fn ringing_and_clearing_the_bell_update_the_tab_once_each(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        cx.run_until_parked();
        let (tab_updates, _subscription) = count_tab_updates(&terminal_view, cx);

        write_terminal_output(&terminal, b"\x07", cx);
        assert!(terminal_view.read_with(cx, |view, _| view.has_bell()));
        assert_eq!(tab_updates.get(), 1);

        terminal_view.update(cx, |view, cx| view.clear_bell(cx));
        cx.run_until_parked();
        assert_eq!(tab_updates.get(), 2);
    }

    #[gpui::test]
    async fn an_agent_working_in_a_terminal_tab_marks_its_project_and_tab_as_running(
        cx: &mut TestAppContext,
    ) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();
        assert_eq!(project_activity(&workspace, cx), None);
        assert_eq!(tab_activity(&terminal_view, cx), None);
        assert!(!tab_is_drawn_with(
            window_handle,
            "TAB_ACTIVITY-Running",
            cx
        ));

        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);

        assert_eq!(
            project_activity(&workspace, cx),
            Some(ActivityIndicatorKind::Running)
        );
        assert_eq!(
            tab_activity(&terminal_view, cx),
            Some(ActivityIndicatorKind::Running)
        );
        assert!(tab_is_drawn_with(window_handle, "TAB_ACTIVITY-Running", cx));
    }

    #[gpui::test]
    async fn spinner_frames_do_not_touch_agent_activity_again(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        let changes = Rc::new(std::cell::Cell::new(0));
        let _subscription = cx.update(|cx| {
            let changes = changes.clone();
            cx.observe_global::<AgentActivity>(move |_| changes.set(changes.get() + 1))
        });

        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);
        assert_eq!(changes.get(), 1);

        run_in_foreground(&terminal, "omp", "π ⠹ Fix login", cx);
        run_in_foreground(&terminal, "omp", "π ⠸ Fix login", cx);
        assert_eq!(changes.get(), 1);

        run_in_foreground(&terminal, "omp", "π ! Fix login", cx);
        assert_eq!(changes.get(), 2);
    }

    #[gpui::test]
    async fn an_agent_asking_for_the_user_needs_attention_until_it_works_again(
        cx: &mut TestAppContext,
    ) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);

        run_in_foreground(&terminal, "omp", "π ! Fix login", cx);
        assert_eq!(
            project_activity(&workspace, cx),
            Some(ActivityIndicatorKind::NeedsAttention)
        );
        assert_eq!(
            tab_activity(&terminal_view, cx),
            Some(ActivityIndicatorKind::NeedsAttention)
        );

        run_in_foreground(&terminal, "omp", "π ⠹ Fix login", cx);
        assert_eq!(
            project_activity(&workspace, cx),
            Some(ActivityIndicatorKind::Running)
        );
        assert_eq!(
            tab_activity(&terminal_view, cx),
            Some(ActivityIndicatorKind::Running)
        );
    }

    #[gpui::test]
    async fn a_turn_finished_out_of_focus_is_marked_until_the_terminal_is_opened(
        cx: &mut TestAppContext,
    ) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        activate_window(window_handle, cx);
        let (pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();

        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);
        run_in_foreground(&terminal, "omp", "π > Fix login", cx);
        assert_eq!(
            project_activity(&workspace, cx),
            Some(ActivityIndicatorKind::Completed)
        );
        assert_eq!(
            tab_activity(&terminal_view, cx),
            Some(ActivityIndicatorKind::Completed)
        );
        assert!(tab_is_drawn_with(
            window_handle,
            "TAB_ACTIVITY-Completed",
            cx
        ));

        open_tab(window_handle, &pane, &terminal_view, cx);
        assert_eq!(project_activity(&workspace, cx), None);
        assert_eq!(tab_activity(&terminal_view, cx), None);
        assert!(!tab_is_drawn_with(
            window_handle,
            "TAB_ACTIVITY-Completed",
            cx
        ));
    }

    #[gpui::test]
    async fn a_turn_finished_in_the_watched_terminal_leaves_no_indicator(cx: &mut TestAppContext) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        activate_window(window_handle, cx);
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();

        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);
        run_in_foreground(&terminal, "omp", "π > Fix login", cx);

        assert_eq!(project_activity(&workspace, cx), None);
        assert_eq!(tab_activity(&terminal_view, cx), None);
    }

    #[gpui::test]
    async fn a_turn_finished_in_an_inactive_window_is_marked_until_the_user_returns(
        cx: &mut TestAppContext,
    ) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        VisualTestContext::from_window(window_handle.into(), cx).deactivate_window();
        cx.run_until_parked();

        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);
        run_in_foreground(&terminal, "omp", "π > Fix login", cx);
        assert_eq!(
            tab_activity(&terminal_view, cx),
            Some(ActivityIndicatorKind::Completed)
        );

        activate_window(window_handle, cx);
        assert_eq!(project_activity(&workspace, cx), None);
        assert_eq!(tab_activity(&terminal_view, cx), None);
    }

    #[gpui::test]
    async fn an_agent_that_starts_idle_shows_nothing(cx: &mut TestAppContext) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);

        run_in_foreground(&terminal, "omp", "π > Fix login", cx);

        assert_eq!(project_activity(&workspace, cx), None);
        assert_eq!(tab_activity(&terminal_view, cx), None);
    }

    #[gpui::test]
    async fn an_agent_exiting_while_working_clears_the_indicator(cx: &mut TestAppContext) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);

        run_in_foreground(&terminal, "zsh", "", cx);

        assert_eq!(project_activity(&workspace, cx), None);
        assert_eq!(tab_activity(&terminal_view, cx), None);
    }

    #[gpui::test]
    async fn closing_a_terminal_tab_with_a_working_agent_clears_its_project(
        cx: &mut TestAppContext,
    ) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        run_in_foreground(&terminal, "omp", "π ⠙ Fix login", cx);
        assert_eq!(
            project_activity(&workspace, cx),
            Some(ActivityIndicatorKind::Running)
        );

        let terminal_view_id = terminal_view.entity_id();
        drop(terminal_view);
        window_handle
            .update(cx, |_, window, cx| {
                pane.update(cx, |pane, cx| {
                    pane.close_item_by_id(
                        terminal_view_id,
                        workspace::SaveIntent::Close,
                        window,
                        cx,
                    )
                })
            })
            .unwrap()
            .await
            .unwrap();
        cx.run_until_parked();

        assert_eq!(project_activity(&workspace, cx), None);
    }

    #[gpui::test]
    async fn a_project_shows_the_most_urgent_of_its_terminals(cx: &mut TestAppContext) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, finished_terminal, _finished_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);
        let (_pane, working_terminal, _working_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        cx.run_until_parked();

        run_in_foreground(&finished_terminal, "omp", "π ⠙ Fix login", cx);
        run_in_foreground(&finished_terminal, "omp", "π > Fix login", cx);
        run_in_foreground(&working_terminal, "omp", "π ⠙ Fix logout", cx);
        assert_eq!(
            project_activity(&workspace, cx),
            Some(ActivityIndicatorKind::Running)
        );

        run_in_foreground(&working_terminal, "zsh", "", cx);
        assert_eq!(
            project_activity(&workspace, cx),
            Some(ActivityIndicatorKind::Completed)
        );
    }

    #[gpui::test]
    async fn a_terminal_without_a_readable_agent_state_shows_nothing(cx: &mut TestAppContext) {
        let (project, workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);

        for (command, title) in [("aider", "aider"), ("cargo", "π ⠙ Fix login")] {
            run_in_foreground(&terminal, command, title, cx);

            assert_eq!(project_activity(&workspace, cx), None, "{command}");
            assert_eq!(tab_activity(&terminal_view, cx), None, "{command}");
        }
    }

    // Terminal drag/drop test

    #[gpui::test]
    async fn test_handle_drop_writes_paths_for_all_drop_types(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;

        let (worktree, _) = create_folder_wt(project.clone(), "/root/", cx).await;
        let first_entry = create_file_in_worktree(worktree.clone(), "first.txt", cx).await;
        let second_entry = create_file_in_worktree(worktree.clone(), "second.txt", cx).await;

        let worktree_id = worktree.read_with(cx, |worktree, _| worktree.id());
        let first_path = project
            .read_with(cx, |project, cx| {
                project.absolute_path(
                    &ProjectPath {
                        worktree_id,
                        path: first_entry.path.clone(),
                    },
                    cx,
                )
            })
            .unwrap();
        let second_path = project
            .read_with(cx, |project, cx| {
                project.absolute_path(
                    &ProjectPath {
                        worktree_id,
                        path: second_entry.path.clone(),
                    },
                    cx,
                )
            })
            .unwrap();

        let (active_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, false, false, cx);

        let tab_item = window_handle
            .update(cx, |_, window, cx| {
                let tab_project_item = cx.new(|_| TestProjectItem {
                    entry_id: Some(second_entry.id),
                    project_path: Some(ProjectPath {
                        worktree_id,
                        path: second_entry.path.clone(),
                    }),
                    is_dirty: false,
                    needs_format_after_autosave: false,
                });
                let tab_item =
                    cx.new(|cx| TestItem::new(cx).with_project_items(&[tab_project_item]));
                active_pane.update(cx, |pane, cx| {
                    pane.add_item(Box::new(tab_item.clone()), true, false, None, window, cx);
                });
                tab_item
            })
            .unwrap();

        cx.run_until_parked();

        window_handle
            .update(cx, |multi_workspace, window, cx| {
                let workspace = multi_workspace.workspace().clone();
                let terminal_view_index =
                    active_pane.read(cx).index_for_item(&terminal_view).unwrap();
                let dragged_tab_index = active_pane.read(cx).index_for_item(&tab_item).unwrap();

                assert!(
                    workspace.read(cx).pane_for(&terminal_view).is_some(),
                    "terminal view not registered with workspace after run_until_parked"
                );

                // Dragging an external file should write its path to the terminal
                let external_paths = ExternalPaths(vec![first_path.clone()].into());
                assert_drop_writes_to_terminal(
                    &active_pane,
                    terminal_view_index,
                    &terminal,
                    &external_paths,
                    &expected_drop_text(std::slice::from_ref(&first_path)),
                    window,
                    cx,
                );

                // Dragging a tab should write the path of the tab's item to the terminal
                let dragged_tab = DraggedTab {
                    pane: active_pane.clone(),
                    item: Box::new(tab_item.clone()),
                    ix: dragged_tab_index,
                    detail: 0,
                    is_active: false,
                };
                assert_drop_writes_to_terminal(
                    &active_pane,
                    terminal_view_index,
                    &terminal,
                    &dragged_tab,
                    &expected_drop_text(std::slice::from_ref(&second_path)),
                    window,
                    cx,
                );

                // Dragging multiple selections should write both paths to the terminal
                let dragged_selection = DraggedSelection {
                    active_selection: SelectedEntry {
                        worktree_id,
                        entry_id: first_entry.id,
                    },
                    marked_selections: Arc::from([
                        SelectedEntry {
                            worktree_id,
                            entry_id: first_entry.id,
                        },
                        SelectedEntry {
                            worktree_id,
                            entry_id: second_entry.id,
                        },
                    ]),
                };
                assert_drop_writes_to_terminal(
                    &active_pane,
                    terminal_view_index,
                    &terminal,
                    &dragged_selection,
                    &expected_drop_text(&[first_path.clone(), second_path.clone()]),
                    window,
                    cx,
                );

                // Dropping a project entry should write the entry's path to the terminal
                let dropped_entry_id = first_entry.id;
                assert_drop_writes_to_terminal(
                    &active_pane,
                    terminal_view_index,
                    &terminal,
                    &dropped_entry_id,
                    &expected_drop_text(&[first_path]),
                    window,
                    cx,
                );
            })
            .unwrap();
    }

    #[gpui::test]
    async fn search_keeps_up_with_output_without_restarting_on_every_chunk(
        cx: &mut TestAppContext,
    ) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);

        // Searches the way the search bar does: a new search replaces the one that is running.
        let searches = Rc::new(std::cell::Cell::new(0));
        let match_count = Rc::new(std::cell::Cell::new(0));
        let running_search = Rc::new(std::cell::RefCell::new(None));
        cx.update(|window, cx| {
            let query = Arc::new(
                SearchQuery::text(
                    "needle",
                    false,
                    false,
                    false,
                    Default::default(),
                    Default::default(),
                    false,
                    None,
                )
                .unwrap(),
            );
            let searches = searches.clone();
            let match_count = match_count.clone();
            window
                .subscribe(&terminal_view, cx, move |view, event, window, cx| {
                    if let SearchEvent::MatchesInvalidated = event {
                        searches.set(searches.get() + 1);
                        let matches = view
                            .update(cx, |view, cx| view.find_matches(query.clone(), window, cx));
                        let match_count = match_count.clone();
                        running_search.replace(Some(cx.spawn(async move |_| {
                            match_count.set(matches.await.len());
                        })));
                    }
                })
                .detach();
        });

        for _ in 0..100 {
            terminal.update(&mut cx, |terminal, cx| {
                terminal.write_output(b"needle\n", cx)
            });
            cx.executor().advance_clock(Duration::from_millis(5));
            cx.run_until_parked();
        }
        assert!(
            (2..=6).contains(&searches.get()),
            "half a second of output started {} searches",
            searches.get()
        );
        assert!(match_count.get() > 1, "no result while output arrives");

        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(match_count.get(), 100);
    }

    #[cfg(unix)]
    async fn assert_opens_in(terminal: &Entity<Terminal>, directory: &Path, cx: &TestAppContext) {
        let working_directory =
            || terminal.read_with(cx, |terminal, _| terminal.working_directory());
        for _ in 0..500 {
            if working_directory().is_some() {
                break;
            }
            cx.background_executor
                .timer(Duration::from_millis(10))
                .await;
        }
        assert_eq!(working_directory().as_deref(), Some(directory));
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn terminals_of_a_deleted_folder_open_in_its_closest_existing_parent(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (_, workspace) = init_test(cx).await;
        let project = Project::test(project::RealFs::new(None, cx.executor()), [], cx).await;
        let messages = Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let messages = messages.clone();
            cx.subscribe(&project, move |_, event, _| {
                if let project::Event::Toast { message, .. } = event {
                    messages.borrow_mut().push(message.clone());
                }
            })
        })
        .detach();

        let tree = util::test::TempTree::new(serde_json::json!({ "worktrees": { "feature": {} } }));
        let parent = tree.path().canonicalize().unwrap().join("worktrees");
        let folder = parent.join("feature");
        let terminal = project
            .update(cx, |project, cx| {
                project.create_terminal_shell(Some(folder.clone()), cx)
            })
            .await
            .unwrap();
        assert_opens_in(&terminal, &folder, cx).await;
        assert!(messages.borrow().is_empty());
        std::fs::remove_dir(&folder).unwrap();

        let restored = project
            .update(cx, |project, cx| {
                project.create_terminal_shell(Some(folder.clone()), cx)
            })
            .await
            .unwrap();
        assert_opens_in(&restored, &parent, cx).await;
        let message = messages.borrow().last().cloned().expect("the user is told");
        assert!(message.contains(folder.to_str().unwrap()), "{message}");
        assert!(message.contains(parent.to_str().unwrap()), "{message}");

        let window = cx.add_window(|window, cx| {
            TerminalView::new(
                terminal,
                workspace.downgrade(),
                None,
                project.downgrade(),
                window,
                cx,
            )
        });
        let split = window
            .update(cx, |view, window, cx| view.clone_on_split(None, window, cx))
            .unwrap()
            .await
            .expect("the terminal is split");
        let split = split.read_with(cx, |view, _| view.terminal().clone());
        assert_opens_in(&split, &parent, cx).await;
    }

    // Terminal rename tests

    #[gpui::test]
    async fn test_custom_title_initially_none(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (project, workspace) = init_test(cx).await;

        let terminal = project
            .update(cx, |project, cx| project.create_terminal_shell(None, cx))
            .await
            .unwrap();

        let terminal_view = cx
            .add_window(|window, cx| {
                TerminalView::new(
                    terminal,
                    workspace.downgrade(),
                    None,
                    project.downgrade(),
                    window,
                    cx,
                )
            })
            .root(cx)
            .unwrap();

        terminal_view.update(cx, |view, _cx| {
            assert!(view.custom_title().is_none());
        });
    }

    #[gpui::test]
    async fn test_set_custom_title(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (project, workspace) = init_test(cx).await;

        let terminal = project
            .update(cx, |project, cx| project.create_terminal_shell(None, cx))
            .await
            .unwrap();

        let terminal_view = cx
            .add_window(|window, cx| {
                TerminalView::new(
                    terminal,
                    workspace.downgrade(),
                    None,
                    project.downgrade(),
                    window,
                    cx,
                )
            })
            .root(cx)
            .unwrap();

        terminal_view.update(cx, |view, cx| {
            view.set_custom_title(Some("frontend".to_string()), cx);
            assert_eq!(view.custom_title(), Some("frontend"));
        });
    }

    #[gpui::test]
    async fn test_set_custom_title_empty_becomes_none(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (project, workspace) = init_test(cx).await;

        let terminal = project
            .update(cx, |project, cx| project.create_terminal_shell(None, cx))
            .await
            .unwrap();

        let terminal_view = cx
            .add_window(|window, cx| {
                TerminalView::new(
                    terminal,
                    workspace.downgrade(),
                    None,
                    project.downgrade(),
                    window,
                    cx,
                )
            })
            .root(cx)
            .unwrap();

        terminal_view.update(cx, |view, cx| {
            view.set_custom_title(Some("test".to_string()), cx);
            assert_eq!(view.custom_title(), Some("test"));

            view.set_custom_title(Some("".to_string()), cx);
            assert!(view.custom_title().is_none());

            view.set_custom_title(Some("  ".to_string()), cx);
            assert!(view.custom_title().is_none());
        });
    }

    #[gpui::test]
    async fn test_custom_title_marks_needs_serialize(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (project, workspace) = init_test(cx).await;

        let terminal = project
            .update(cx, |project, cx| project.create_terminal_shell(None, cx))
            .await
            .unwrap();

        let terminal_view = cx
            .add_window(|window, cx| {
                TerminalView::new(
                    terminal,
                    workspace.downgrade(),
                    None,
                    project.downgrade(),
                    window,
                    cx,
                )
            })
            .root(cx)
            .unwrap();

        terminal_view.update(cx, |view, cx| {
            view.needs_serialize = false;
            view.set_custom_title(Some("new_label".to_string()), cx);
            assert!(view.needs_serialize);
        });
    }

    #[gpui::test]
    async fn test_tab_content_uses_custom_title(cx: &mut TestAppContext) {
        cx.executor().allow_parking();

        let (project, workspace) = init_test(cx).await;

        let terminal = project
            .update(cx, |project, cx| project.create_terminal_shell(None, cx))
            .await
            .unwrap();

        let terminal_view = cx
            .add_window(|window, cx| {
                TerminalView::new(
                    terminal,
                    workspace.downgrade(),
                    None,
                    project.downgrade(),
                    window,
                    cx,
                )
            })
            .root(cx)
            .unwrap();

        terminal_view.update(cx, |view, cx| {
            view.set_custom_title(Some("my-server".to_string()), cx);
            let text = view.tab_content_text(0, cx);
            assert_eq!(text.as_ref(), "my-server");
        });

        terminal_view.update(cx, |view, cx| {
            view.set_custom_title(None, cx);
            let text = view.tab_content_text(0, cx);
            assert_ne!(text.as_ref(), "my-server");
        });
    }

    async fn draw_standalone_terminal(
        output: &[u8],
        cx: &mut TestAppContext,
    ) -> (gpui::Bounds<Pixels>, gpui::Size<Pixels>) {
        let (project, workspace) = init_test(cx).await;
        let terminal = cx.new(|cx| {
            terminal::TerminalBuilder::new_display_only(
                CursorShape::default(),
                terminal::terminal_settings::AlternateScroll::On,
                None,
                0,
                cx.background_executor(),
                PathStyle::local(),
            )
            .subscribe(cx)
        });
        terminal.update(cx, |terminal, cx| {
            terminal.write_output(output, cx);
        });

        let (terminal_view, cx) = cx.add_window_view(|window, cx| {
            TerminalView::new(
                terminal.clone(),
                workspace.downgrade(),
                None,
                project.downgrade(),
                window,
                cx,
            )
        });

        let draw_size = gpui::size(px(400.), px(201.));
        cx.simulate_resize(draw_size);
        cx.draw(gpui::Point::default(), draw_size, |_, _| {
            terminal_view.clone().into_any_element()
        });
        cx.run_until_parked();
        cx.draw(gpui::Point::default(), draw_size, |_, _| {
            terminal_view.clone().into_any_element()
        });

        let bounds = terminal.read_with(cx, |terminal, _| {
            terminal.last_content().terminal_bounds.bounds
        });
        (bounds, draw_size)
    }

    #[gpui::test]
    async fn test_short_standalone_terminal_stays_top_anchored_on_resize(cx: &mut TestAppContext) {
        let (bounds, _) = draw_standalone_terminal(b"$ ", cx).await;
        assert_eq!(bounds.origin.y, px(4.));
    }

    #[gpui::test]
    async fn test_full_standalone_terminal_stays_bottom_anchored_on_resize(
        cx: &mut TestAppContext,
    ) {
        let (bounds, draw_size) = draw_standalone_terminal(
            b"one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n",
            cx,
        )
        .await;
        assert!(bounds.origin.y > px(0.));
        assert_eq!(bounds.bottom(), draw_size.height - px(4.));
    }

    #[gpui::test]
    async fn test_short_alt_screen_stays_bottom_anchored_on_resize(cx: &mut TestAppContext) {
        let (bounds, draw_size) = draw_standalone_terminal(b"\x1b[?1049h$ ", cx).await;
        assert!(bounds.origin.y > px(0.));
        assert_eq!(bounds.bottom(), draw_size.height - px(4.));
    }

    #[gpui::test]
    async fn context_menu_copy_link_copies_osc8_link_without_opening_it(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = init_test_with_window(cx).await;
        let (_pane, terminal, _terminal_view) =
            add_display_only_terminal(&project, window_handle, true, false, cx);
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        terminal.update(&mut cx, |terminal, cx| {
            terminal.write_output(
                b"\x1b]8;;https://example.com/pull/12\x1b\\PR 12\x1b]8;;\x1b\\ plain",
                cx,
            );
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        let bounds = terminal.read_with(&cx, |terminal, _| terminal.last_content.terminal_bounds);
        let link_position =
            bounds.bounds.origin + gpui::point(bounds.cell_width * 0.5, bounds.line_height * 0.5);
        cx.simulate_mouse_down(
            link_position,
            MouseButton::Right,
            gpui::Modifiers::default(),
        );
        cx.simulate_mouse_up(
            link_position,
            MouseButton::Right,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        let item = cx
            .debug_bounds("MENU_ITEM-Copy Link")
            .expect("the context menu offers Copy Link on an OSC 8 link");
        cx.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("untouched".to_string()));
        });
        cx.simulate_click(item.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
            Some("https://example.com/pull/12".to_string()),
        );
        assert_eq!(cx.opened_url(), None);

        let plain_position =
            bounds.bounds.origin + gpui::point(bounds.cell_width * 7.5, bounds.line_height * 0.5);
        cx.simulate_mouse_down(
            plain_position,
            MouseButton::Right,
            gpui::Modifiers::default(),
        );
        cx.simulate_mouse_up(
            plain_position,
            MouseButton::Right,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        cx.update(|window, cx| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = window.draw(cx);
        });
        assert!(
            cx.debug_bounds("MENU_ITEM-Copy Link").is_none(),
            "the context menu must not offer Copy Link on a plain word"
        );
    }

    #[gpui::test]
    async fn test_tab_content_shows_terminal_title_when_custom_title_directly_set_empty(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();

        let (project, workspace) = init_test(cx).await;

        let terminal = project
            .update(cx, |project, cx| project.create_terminal_shell(None, cx))
            .await
            .unwrap();

        let terminal_view = cx
            .add_window(|window, cx| {
                TerminalView::new(
                    terminal,
                    workspace.downgrade(),
                    None,
                    project.downgrade(),
                    window,
                    cx,
                )
            })
            .root(cx)
            .unwrap();

        terminal_view.update(cx, |view, cx| {
            view.custom_title = Some("".to_string());
            let text = view.tab_content_text(0, cx);
            assert!(
                !text.is_empty(),
                "Tab should show terminal title, not empty string; got: '{}'",
                text
            );
        });

        terminal_view.update(cx, |view, cx| {
            view.custom_title = Some("   ".to_string());
            let text = view.tab_content_text(0, cx);
            assert!(
                !text.is_empty() && text.as_ref() != "   ",
                "Tab should show terminal title, not whitespace; got: '{}'",
                text
            );
        });
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use gpui::{TestAppContext, point, px};

    #[test]
    fn viewport_line_for_point_returns_line_at_top() {
        assert_eq!(viewport_line_for_point(Point::new(0, 0), 0), Some(0));
    }

    #[test]
    fn viewport_line_for_point_adds_display_offset() {
        assert_eq!(viewport_line_for_point(Point::new(2, 5), 3), Some(5));
        assert_eq!(viewport_line_for_point(Point::new(-2, 0), 5), Some(3));
    }

    #[test]
    fn viewport_line_for_point_returns_none_above_history() {
        assert_eq!(viewport_line_for_point(Point::new(-1, 0), 0), None);
        assert_eq!(viewport_line_for_point(Point::new(-5, 0), 4), None);
    }

    #[test]
    fn viewport_line_for_point_handles_negative_line_plus_offset() {
        assert_eq!(viewport_line_for_point(Point::new(-1, 0), 10), Some(9));
        assert_eq!(viewport_line_for_point(Point::new(-1, 0), 1), Some(0));
    }

    #[test]
    fn viewport_line_for_point_saturates_large_line() {
        assert_eq!(
            viewport_line_for_point(Point::new(i32::MAX, 0), 0),
            Some(i32::MAX as usize)
        );
        assert_eq!(
            viewport_line_for_point(Point::new(i32::MAX, 0), 10),
            Some(i32::MAX as usize)
        );
    }

    #[test]
    fn viewport_line_for_point_handles_large_display_offset() {
        assert_eq!(
            viewport_line_for_point(Point::new(0, 0), usize::MAX),
            Some(i32::MAX as usize)
        );
        assert_eq!(
            viewport_line_for_point(Point::new(1, 0), usize::MAX),
            Some(i32::MAX as usize)
        );
    }

    #[test]
    fn scroll_terminal_action_carries_delta() {
        assert_eq!(ScrollTerminal(0), ScrollTerminal(0));
        assert_ne!(ScrollTerminal(1), ScrollTerminal(-1));
    }

    #[test]
    fn terminal_actions_round_trip_through_debug_and_equality() {
        assert_eq!(SendText("echo hi".into()), SendText("echo hi".into()));
        assert_ne!(SendText("a".into()), SendText("b".into()));
        assert_eq!(
            SendKeystroke("ctrl-c".into()),
            SendKeystroke("ctrl-c".into())
        );
        assert_eq!(RenameTerminal, RenameTerminal);
    }

    #[test]
    fn cursor_blink_interval_is_positive() {
        assert!(CURSOR_BLINK_INTERVAL > Duration::ZERO);
        assert_eq!(CURSOR_BLINK_INTERVAL, Duration::from_millis(500));
    }

    #[gpui::test]
    async fn read_only_view_reports_local_selection_input_mode(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
        let (_pane, _terminal, read_only_view) =
            super::tests::add_display_only_terminal(&project, window_handle, false, true, cx);
        let view =
            super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
        read_only_view.update(cx, |view, _| {
            assert_eq!(view.mouse_input_mode(), MouseInputMode::LocalSelection);
            assert!(view.is_read_only());
        });
        view.2.update(cx, |view, _| {
            assert_eq!(view.mouse_input_mode(), MouseInputMode::ReportToTerminal);
            assert!(!view.is_read_only());
        });
    }

    #[gpui::test]
    async fn terminal_view_has_bell_flag_can_be_cleared(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
        let (_pane, _terminal, terminal_view) =
            super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
        terminal_view.update(cx, |view, cx| {
            assert!(!view.has_bell());
            view.has_bell = true;
            assert!(view.has_bell());
            view.clear_bell(cx);
            assert!(!view.has_bell());
        });
    }

    #[gpui::test]
    async fn terminal_view_mark_needs_serialize_sets_flag(cx: &mut TestAppContext) {
        let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
        let (_pane, _terminal, terminal_view) =
            super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
        terminal_view.update(cx, |view, cx| {
            view.needs_serialize = false;
            view.mark_needs_serialize(cx);
            assert!(view.needs_serialize);
        });
    }

    #[gpui::test]
    async fn terminal_view_default_title_text_is_terminal_for_display_only(
        cx: &mut TestAppContext,
    ) {
        let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
        let (_pane, _terminal, terminal_view) =
            super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
        cx.read(|cx| {
            let text = terminal_view.read(cx).tab_content_text(0, cx);
            assert_eq!(text.as_ref(), "Terminal");
            let text = terminal_view.read(cx).tab_content_text(1, cx);
            assert_eq!(text.as_ref(), "Terminal");
        });
    }

    async fn seeded_terminal_view(
        cx: &mut TestAppContext,
    ) -> (
        Entity<Project>,
        gpui::WindowHandle<workspace::MultiWorkspace>,
        Entity<terminal::Terminal>,
        Entity<TerminalView>,
    ) {
        let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
        let (_pane, terminal, terminal_view) =
            super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
        let output = "line\n".repeat(100);
        cx.update(|cx| {
            terminal.update(cx, |terminal, cx| {
                terminal.write_output(output.as_bytes(), cx);
            });
        });
        (project, window_handle, terminal, terminal_view)
    }

    #[gpui::test]
    async fn scroll_handle_starts_with_no_future_display_offset(cx: &mut TestAppContext) {
        let (project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let handle = TerminalScrollHandle::new(terminal.read(cx));
            assert_eq!(handle.future_display_offset.get(), None);
        });
        let _ = project;
    }

    #[gpui::test]
    async fn scroll_handle_max_offset_matches_total_minus_viewport(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (_project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            let line_height = terminal.last_content().terminal_bounds.line_height;
            let expected = terminal
                .total_lines()
                .saturating_sub(terminal.viewport_lines());
            assert_eq!(
                handle.max_offset(),
                point(px(0.), expected as f32 * line_height)
            );
        });
    }

    #[gpui::test]
    async fn scroll_handle_offset_reflects_display_offset(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (_project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            let line_height = terminal.last_content().terminal_bounds.line_height;
            let max_lines = terminal
                .total_lines()
                .saturating_sub(terminal.viewport_lines());
            let remaining = max_lines.saturating_sub(terminal.last_content().display_offset);
            assert_eq!(
                handle.offset(),
                point(px(0.), -(remaining as f32 * line_height))
            );
        });
    }

    #[gpui::test]
    async fn scroll_handle_viewport_height_covers_visible_lines(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (_project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            let line_height = terminal.last_content().terminal_bounds.line_height;
            let viewport = handle.viewport();
            assert_eq!(viewport.origin, point(px(0.), px(0.)));
            assert_eq!(viewport.size.width, px(0.));
            assert_eq!(
                viewport.size.height,
                terminal.viewport_lines() as f32 * line_height
            );
        });
    }

    #[gpui::test]
    async fn scroll_handle_set_offset_zero_jumps_to_bottom(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (_project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            let max_lines = terminal
                .total_lines()
                .saturating_sub(terminal.viewport_lines());
            handle.set_offset(point(px(0.), px(0.)));
            assert_eq!(handle.future_display_offset.get(), Some(max_lines));
        });
    }

    #[gpui::test]
    async fn scroll_handle_set_offset_steps_back_by_line(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (_project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            let line_height = terminal.last_content().terminal_bounds.line_height;
            let max_lines = terminal
                .total_lines()
                .saturating_sub(terminal.viewport_lines());
            handle.set_offset(point(px(0.), -line_height));
            assert_eq!(
                handle.future_display_offset.get(),
                Some(max_lines.saturating_sub(1))
            );
        });
    }

    #[gpui::test]
    async fn scroll_handle_set_offset_clamps_to_bounds(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (_project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            let max_lines = terminal
                .total_lines()
                .saturating_sub(terminal.viewport_lines());
            handle.set_offset(point(px(0.), px(1_000_000.)));
            assert_eq!(handle.future_display_offset.get(), Some(max_lines));
            handle.set_offset(point(px(0.), px(-1_000_000.)));
            assert_eq!(handle.future_display_offset.get(), Some(0));
        });
    }

    #[gpui::test]
    async fn scroll_handle_update_preserves_geometry(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (_project, _window, terminal, _view) = seeded_terminal_view(cx).await;
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            let before = handle.max_offset();
            handle.update(terminal);
            assert_eq!(handle.max_offset(), before);
            assert_eq!(handle.future_display_offset.get(), None);
        });
    }

    #[gpui::test]
    async fn scroll_handle_has_zero_max_offset_for_short_terminal(cx: &mut TestAppContext) {
        use ui::ScrollableHandle as _;
        let (project, _workspace, window_handle) = super::tests::init_test_with_window(cx).await;
        let (_pane, terminal, _view) =
            super::tests::add_display_only_terminal(&project, window_handle, false, false, cx);
        cx.read(|cx| {
            let terminal = terminal.read(cx);
            let handle = TerminalScrollHandle::new(terminal);
            assert_eq!(handle.max_offset(), point(px(0.), px(0.)));
        });
    }

    #[test]
    fn recognized_ai_harness_commands_map_to_expected_icons() {
        let cases = [
            ("claude", IconName::AiClaude),
            ("gemini", IconName::AiGemini),
            ("codex", IconName::AiOpenAi),
            ("opencode", IconName::AiOpenCode),
            ("copilot", IconName::Copilot),
            ("cursor-agent", IconName::Sparkle),
            ("amp", IconName::Sparkle),
            ("aider", IconName::Sparkle),
            ("qwen", IconName::Sparkle),
            ("crush", IconName::Sparkle),
            ("goose", IconName::Sparkle),
            ("droid", IconName::Sparkle),
            ("kiro-cli", IconName::AiKiro),
            ("kiro-cli-chat", IconName::AiKiro),
            ("omp", IconName::Sparkle),
        ];

        for (command, expected_icon) in cases {
            let harness = terminal::AiHarness {
                command,
                name: command,
            };
            let icon = super::icon_for_ai_harness(Some(&harness));
            assert_eq!(icon, expected_icon, "unexpected icon for harness {command}");
            assert_ne!(
                icon,
                IconName::Terminal,
                "recognized harness {command} must not fall back to terminal icon"
            );
        }

        assert_eq!(super::icon_for_ai_harness(None), IconName::Terminal);
    }

    #[test]
    fn preferred_split_cwd_prefers_terminal_working_directory() {
        let terminal_cwd = Some(PathBuf::from("/terminal/cwd"));
        let project_cwd = Some(PathBuf::from("/project/cwd"));
        assert_eq!(
            super::preferred_split_cwd(terminal_cwd.clone(), project_cwd.clone()),
            terminal_cwd
        );

        assert_eq!(
            super::preferred_split_cwd(terminal_cwd.clone(), None),
            terminal_cwd
        );

        assert_eq!(
            super::preferred_split_cwd(None, project_cwd.clone()),
            project_cwd
        );

        assert_eq!(super::preferred_split_cwd(None, None), None);
    }

    #[test]
    fn icon_for_ai_harness_maps_each_known_command_to_expected_icon() {
        let cases = [
            ("claude", IconName::AiClaude),
            ("gemini", IconName::AiGemini),
            ("codex", IconName::AiOpenAi),
            ("opencode", IconName::AiOpenCode),
            ("copilot", IconName::Copilot),
            ("cursor-agent", IconName::Sparkle),
            ("amp", IconName::Sparkle),
            ("aider", IconName::Sparkle),
            ("qwen", IconName::Sparkle),
            ("crush", IconName::Sparkle),
            ("goose", IconName::Sparkle),
            ("droid", IconName::Sparkle),
            ("kiro-cli", IconName::AiKiro),
            ("kiro-cli-chat", IconName::AiKiro),
            ("omp", IconName::Sparkle),
        ];

        for (command, expected_icon) in cases {
            let harness = terminal::AiHarness {
                command,
                name: "display name",
            };
            let icon = super::icon_for_ai_harness(Some(&harness));
            assert_eq!(icon, expected_icon, "unexpected icon for command {command}");
            assert_ne!(
                icon,
                IconName::Terminal,
                "known harness command {command} must not use terminal icon"
            );
        }
    }

    #[test]
    fn icon_for_ai_harness_command_matching_is_case_sensitive() {
        let cases = [
            "Claude",
            "CLAUDE",
            "Gemini",
            "GEMINI",
            "Codex",
            "CODEX",
            "OpenCode",
            "OPENCODE",
            "Copilot",
            "COPILOT",
            "Cursor-Agent",
            "AIDER",
            "Omp",
            "OMP",
        ];

        for command in cases {
            let harness = terminal::AiHarness {
                command,
                name: command,
            };
            assert_eq!(
                super::icon_for_ai_harness(Some(&harness)),
                IconName::Sparkle,
                "case variant {command} should not match a branded icon"
            );
        }
    }

    #[test]
    fn icon_for_ai_harness_treats_path_prefixed_commands_as_unknown() {
        let cases = [
            "/usr/local/bin/claude",
            "/opt/homebrew/bin/gemini",
            "./codex",
            "../bin/opencode",
            "C:\\Tools\\copilot.exe",
            "/usr/bin/cursor-agent",
        ];

        for command in cases {
            let harness = terminal::AiHarness {
                command,
                name: command,
            };
            assert_eq!(
                super::icon_for_ai_harness(Some(&harness)),
                IconName::Sparkle,
                "path-prefixed command {command} should be unknown to icon_for_ai_harness"
            );
        }
    }

    #[test]
    fn icon_for_ai_harness_treats_commands_with_args_as_unknown() {
        let cases = [
            "claude --resume",
            "codex exec",
            "gemini --help",
            "opencode run",
            "copilot --version",
            "aider --model gpt-4o",
            "claude\t--resume",
            "codex  exec",
            "env NAME=1 gemini",
        ];

        for command in cases {
            let harness = terminal::AiHarness {
                command,
                name: command,
            };
            assert_eq!(
                super::icon_for_ai_harness(Some(&harness)),
                IconName::Sparkle,
                "command with args {command} should be unknown to icon_for_ai_harness"
            );
        }
    }

    #[test]
    fn icon_for_ai_harness_treats_empty_and_whitespace_commands_as_unknown() {
        let cases = ["", " ", "   ", "\t", "\n", " claude", "claude ", " claude "];

        for command in cases {
            let harness = terminal::AiHarness {
                command,
                name: command,
            };
            assert_eq!(
                super::icon_for_ai_harness(Some(&harness)),
                IconName::Sparkle,
                "empty or whitespace-padded command {command:?} should be unknown"
            );
        }
    }

    #[test]
    fn icon_for_ai_harness_returns_sparkle_for_unknown_commands() {
        let cases = [
            "bash",
            "zsh",
            "fish",
            "python",
            "node",
            "vim",
            "nvim",
            "unknown-agent",
            "claude-code",
            "open-code",
            "wrapper-claude",
            ".claude",
            "claude2",
            "!codex",
        ];

        for command in cases {
            let harness = terminal::AiHarness {
                command,
                name: command,
            };
            let icon = super::icon_for_ai_harness(Some(&harness));
            assert_eq!(icon, IconName::Sparkle, "unknown command {command}");
            assert_ne!(
                icon,
                IconName::Terminal,
                "unknown harness command {command} should use sparkle, not terminal"
            );
        }
    }

    #[test]
    fn icon_for_ai_harness_uses_command_not_name() {
        let branded_by_command = terminal::AiHarness {
            command: "claude",
            name: "some other name",
        };
        assert_eq!(
            super::icon_for_ai_harness(Some(&branded_by_command)),
            IconName::AiClaude
        );

        let branded_name_only = terminal::AiHarness {
            command: "unknown",
            name: "Claude Code",
        };
        assert_eq!(
            super::icon_for_ai_harness(Some(&branded_name_only)),
            IconName::Sparkle
        );
    }

    #[test]
    fn icon_for_ai_harness_distinguishes_missing_harness_from_unknown_command() {
        let unknown = terminal::AiHarness {
            command: "",
            name: "",
        };
        assert_eq!(super::icon_for_ai_harness(None), IconName::Terminal);
        assert_eq!(
            super::icon_for_ai_harness(Some(&unknown)),
            IconName::Sparkle
        );
    }

    #[test]
    fn preferred_split_cwd_returns_terminal_path_even_when_not_a_directory() {
        let terminal_cwd = Some(PathBuf::from("/tmp/some-file.txt"));
        let project_cwd = Some(PathBuf::from("/project/cwd"));
        assert_eq!(
            super::preferred_split_cwd(terminal_cwd.clone(), project_cwd),
            terminal_cwd
        );
    }

    #[test]
    fn preferred_split_cwd_falls_back_to_project_path_when_terminal_missing() {
        let project_cwd = Some(PathBuf::from("/tmp/not-a-directory.txt"));
        assert_eq!(
            super::preferred_split_cwd(None, project_cwd.clone()),
            project_cwd
        );
    }

    #[test]
    fn preferred_split_cwd_preserves_relative_paths() {
        let terminal_cwd = Some(PathBuf::from("relative/terminal"));
        let project_cwd = Some(PathBuf::from("relative/project"));
        assert_eq!(
            super::preferred_split_cwd(terminal_cwd.clone(), project_cwd.clone()),
            terminal_cwd
        );
        assert_eq!(
            super::preferred_split_cwd(None, project_cwd.clone()),
            project_cwd
        );
    }

    #[test]
    fn preferred_split_cwd_treats_empty_path_as_present_value() {
        let terminal_cwd = Some(PathBuf::from(""));
        let project_cwd = Some(PathBuf::from("/project/cwd"));
        assert_eq!(
            super::preferred_split_cwd(terminal_cwd.clone(), project_cwd),
            terminal_cwd
        );
    }
}
