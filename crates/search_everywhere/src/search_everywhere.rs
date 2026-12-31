#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
mod actions;
mod delegate;
mod files;
mod panel;
mod results;
mod symbols;
mod text;

#[cfg(test)]
mod search_everywhere_tests;
#[cfg(test)]
mod search_panel_tests;
#[cfg(test)]
mod text_results_after_edit_tests;

use file_finder::FoundPath;
use gpui::{
    Action, App, AppContext, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, ParentElement, Render, SharedString, Styled, Task, WeakEntity, Window,
};
use picker::{Direction, PanelPreviewPosition, Picker, RelativeHeight};
use project::Project;
use ui::{DIALOG_TOP_OFFSET, FluentBuilder, IntoElement, rems, v_flex};
use workspace::{ModalView, Workspace};
use zed_actions::search_everywhere::{
    NextSection, NextTab, PreviousSection, PreviousTab, Tab, Toggle, ToggleNonProjectItems,
};

use delegate::{Presentation, SearchEverywhereDelegate, TextScope, activate_tab, adjacent_tab};

pub use panel::{SearchPanel, SearchPanelSettings};

/// With its border the window is 640 px wide at the default UI font size.
const MODAL_WIDTH_REMS: f32 = 638. / 15.;

pub fn init(cx: &mut App) {
    cx.observe_new(SearchEverywhere::register).detach();
    panel::init(cx);
}

pub struct SearchEverywhere {
    picker: Entity<Picker<SearchEverywhereDelegate>>,
    presentation: Presentation,
}

impl SearchEverywhere {
    fn register(
        workspace: &mut Workspace,
        _window: Option<&mut Window>,
        _: &mut Context<Workspace>,
    ) {
        workspace.register_action(|workspace, action: &Toggle, window, cx| {
            if let Some(search_everywhere) = workspace.active_modal::<Self>(cx) {
                search_everywhere.update(cx, |search_everywhere, cx| {
                    search_everywhere.picker.update(cx, |picker, cx| {
                        match action.tab.unwrap_or_default() {
                            tab if tab != picker.delegate.tab() => {
                                activate_tab(picker, tab, window, cx);
                            }
                            _ => {
                                picker.delegate.toggle_non_project_items();
                                picker.refresh(window, cx);
                            }
                        }
                    });
                });
                return;
            }
            Self::open(workspace, action.tab.unwrap_or_default(), window, cx).detach();
        });
    }

    fn open(
        workspace: &mut Workspace,
        tab: Tab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Task<()> {
        let recent_files = file_finder::history_items(workspace, cx);
        cx.spawn_in(window, async move |workspace, cx| {
            let recent_files = recent_files.await;
            workspace
                .update_in(cx, |workspace, window, cx| {
                    let previous_focus_handle = window
                        .focused(cx)
                        .unwrap_or_else(|| workspace.focus_handle(cx));
                    let project = workspace.project().clone();
                    let weak_workspace = cx.entity().downgrade();
                    workspace.toggle_modal(window, cx, |window, cx| {
                        SearchEverywhere::new(
                            weak_workspace,
                            project,
                            previous_focus_handle,
                            recent_files,
                            tab,
                            Presentation::Modal,
                            window,
                            cx,
                        )
                    });
                })
                .ok();
        })
    }

    fn new(
        workspace: WeakEntity<Workspace>,
        project: Entity<Project>,
        previous_focus_handle: FocusHandle,
        recent_files: Vec<FoundPath>,
        tab: Tab,
        presentation: Presentation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let commands = command_palette::palette_actions(window, cx);
        let delegate = SearchEverywhereDelegate::new(
            cx.entity().downgrade(),
            workspace,
            project.clone(),
            previous_focus_handle,
            recent_files,
            commands,
            tab,
            presentation,
            cx.focus_handle(),
        );
        let preview = picker_preview::editor_preview(project, window, cx);
        let picker = cx.new(|cx| {
            let picker = Picker::uniform_list_with_preview(delegate, preview, window, cx)
                .shell_style()
                .initial_width(rems(MODAL_WIDTH_REMS))
                .head_height(delegate::query_field::head_height(true))
                .max_height(RelativeHeight::viewport(0.6))
                .max_total_height(
                    RelativeHeight::FULL
                        - RelativeHeight::pixels(DIALOG_TOP_OFFSET)
                        - RelativeHeight::pixels(ui::SurfaceKind::Popup.standard().viewport_margin),
                );
            match presentation {
                Presentation::Modal => picker,
                Presentation::Panel => picker.fill_container().reopenable(false, cx),
            }
        });
        let picker_focus_handle = picker.focus_handle(cx);
        picker.update(cx, |picker, _| {
            picker.delegate.set_focus_handle(picker_focus_handle);
        });
        Self {
            picker,
            presentation,
        }
    }

    fn set_context(
        &mut self,
        previous_focus_handle: FocusHandle,
        actions: Option<Vec<(SharedString, Box<dyn Action>)>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            picker
                .delegate
                .set_previous_focus_handle(previous_focus_handle);
            if let Some(actions) = actions
                && picker.delegate.set_actions(actions)
            {
                picker.refresh(window, cx);
            }
        });
    }

    fn set_recent_files(
        &mut self,
        recent_files: Vec<FoundPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            if picker.delegate.set_recent_files(recent_files) && picker.query(cx).is_empty() {
                picker.refresh(window, cx);
            }
        });
    }

    fn show_text_search(
        &mut self,
        query: Option<String>,
        scope: Option<TextScope>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            picker.delegate.set_text_scope(scope);
            picker.delegate.set_tab(Tab::Text);
            if let Some(query) = query {
                picker.set_query(&query, window, cx);
                picker.select_query(window, cx);
            }
            picker.refresh_placeholder(window, cx);
            picker.refresh(window, cx);
        });
    }

    fn set_panel_preview_position(
        &mut self,
        position: PanelPreviewPosition,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            if picker
                .delegate
                .set_panel_side(position == PanelPreviewPosition::Below)
            {
                cx.notify();
            }
            picker.set_panel_preview_position(position, cx);
        });
    }

    fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(true, window, cx);
    }

    fn previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(false, window, cx);
    }

    fn cycle_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.picker.update(cx, |picker, cx| {
            let tab = adjacent_tab(picker.delegate.tab(), forward);
            activate_tab(picker, tab, window, cx);
        });
    }

    fn next_section(&mut self, _: &NextSection, window: &mut Window, cx: &mut Context<Self>) {
        self.jump_to_section(Direction::Down, window, cx);
    }

    fn previous_section(
        &mut self,
        _: &PreviousSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.jump_to_section(Direction::Up, window, cx);
    }

    fn jump_to_section(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            if let Some(index) = picker.delegate.section_start(direction) {
                picker.set_selected_index(index, Some(Direction::Down), true, window, cx);
                cx.notify();
            }
        });
    }

    fn toggle_non_project_items(
        &mut self,
        _: &ToggleNonProjectItems,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker.update(cx, |picker, cx| {
            picker.delegate.toggle_non_project_items();
            picker.refresh(window, cx);
        });
    }
}

impl ModalView for SearchEverywhere {}

impl EventEmitter<DismissEvent> for SearchEverywhere {}

impl Focusable for SearchEverywhere {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.picker.focus_handle(cx)
    }
}

impl Render for SearchEverywhere {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("SearchEverywhere")
            .when(self.presentation == Presentation::Panel, |this| {
                this.size_full()
            })
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::next_section))
            .on_action(cx.listener(Self::previous_section))
            .on_action(cx.listener(Self::toggle_non_project_items))
            .child(self.picker.clone())
    }
}
