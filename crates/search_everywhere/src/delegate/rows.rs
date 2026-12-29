use std::{cell::RefCell, collections::HashMap, path::Path};

use file_icons::FileIcons;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, FontWeight, MouseButton, Pixels, Role,
    SharedString, Window, canvas, px,
};
use picker::Picker;
use picker::highlighted_match_with_paths::search_match_style;
use ui::{
    Checkbox, CloseButton, CloseButtonSize, Color, HighlightedLabel, Icon, IconSize, KeyBinding,
    Label, LabelLike, LabelSize, SIDE_TAB_GAP, SideTab, Switch, ToggleState, Tooltip,
    keyboard_focus_ring,
};
use util::rel_path::RelPath;
use workspace::item::ItemSettings;
use zed_actions::search_everywhere::{Tab, ToggleNonProjectItems};

use super::*;
use super::{labels, toggles};

// Under the 599 px of the results beside a preview, where tabs and box share one row.
const NARROW_HEADER_WIDTH: Pixels = px(560.);
const SIDE_PANEL_FIRST_TABS: usize = 5;
const DIRECTORY_MIN_WIDTH: Pixels = px(80.);
const FILE_LINE_HEIGHT: Pixels = px(20.);
const TEXT_ROW_WIDTH_MARGIN: Pixels = px(160.);
const MIN_TEXT_ROW_WIDTH: Pixels = px(120.);
const MODAL_TEXT_ROW_WIDTH_REMS: f32 = (638. - 160.) / 15.;

#[derive(Default)]
pub(super) struct TextRowWidths {
    widths: RefCell<HashMap<usize, (Pixels, Pixels, Pixels)>>,
}

impl TextRowWidths {
    fn get(&self, index: usize, window: &Window) -> Option<Pixels> {
        let (width, rem_size, viewport) = *self.widths.borrow().get(&index)?;
        (rem_size == window.rem_size() && viewport == window.viewport_size().width).then_some(width)
    }

    fn set(&self, index: usize, width: Pixels, window: &Window) {
        self.widths.borrow_mut().insert(
            index,
            (width, window.rem_size(), window.viewport_size().width),
        );
    }
}

impl SearchEverywhereDelegate {
    fn header_is_narrow(&self, window: &Window) -> bool {
        let viewport = window.viewport_size().width;
        let rem_size = window.rem_size();
        let guessed_narrow = match self.presentation {
            Presentation::Modal => viewport < NARROW_HEADER_WIDTH,
            Presentation::Panel => viewport < NARROW_HEADER_WIDTH * 2.,
        };
        match self.header_measurement.get() {
            Some((width, measured_rem, measured_viewport))
                if measured_rem == rem_size && measured_viewport == viewport =>
            {
                width < NARROW_HEADER_WIDTH
            }
            _ => guessed_narrow,
        }
    }

    fn header_width_probe(
        &self,
        rendered_narrow: bool,
        cx: &mut Context<Picker<Self>>,
    ) -> AnyElement {
        let measurement = self.header_measurement.clone();
        let picker = cx.weak_entity();
        canvas(
            move |bounds, window, _| {
                let measured = bounds.size.width;
                measurement.set(Some((
                    measured,
                    window.rem_size(),
                    window.viewport_size().width,
                )));
                if (measured < NARROW_HEADER_WIDTH) != rendered_narrow {
                    window.on_next_frame(move |_, cx| {
                        picker.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    fn render_tabs(&self, tabs: &[Tab], cx: &mut Context<Picker<Self>>) -> Vec<AnyElement> {
        tabs.iter()
            .map(|&tab| {
                let index = TABS
                    .iter()
                    .position(|candidate| *candidate == tab)
                    .unwrap_or_default();
                SideTab::new(("search-everywhere-tab", index), tab_label(tab))
                    .toggle_state(tab == self.tab)
                    .debug_selector(move || format!("search_everywhere_tab-{index}"))
                    .on_click(cx.listener(move |picker, _, window, cx| {
                        activate_tab(picker, tab, window, cx)
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// Takes all the free room, or the wrapping row shrinks to one tab per line.
    fn render_wrapping_tabs(&self, tabs: &[Tab], cx: &mut Context<Picker<Self>>) -> Div {
        h_flex()
            .flex_1()
            .min_w_0()
            .mr(TABS_FREE_MIN_WIDTH)
            .flex_wrap()
            .gap_x(SIDE_TAB_GAP)
            .children(self.render_tabs(tabs, cx))
    }

    pub(super) fn render_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> AnyElement {
        let focus_handle = self.focus_handle.clone();
        let checkbox = self
            .render_non_project_checkbox(focus_handle, cx)
            .into_any_element();
        let scope = self.render_text_scope(cx);
        let inset = self.text_inset();
        if self.panel_side {
            return self.render_side_panel_header(scope, checkbox, inset, cx);
        }
        let narrow_header = self.header_is_narrow(window);
        if narrow_header {
            return v_flex()
                .id("search-everywhere-header")
                .debug_selector(|| "search_everywhere_tabs".into())
                .role(Role::TabList)
                .relative()
                .w_full()
                .flex_none()
                .child(self.header_width_probe(true, cx))
                .child(
                    h_flex()
                        .id("search-everywhere-tabs")
                        .w_full()
                        .flex_none()
                        .min_h(CHECKBOX_ROW_HEIGHT)
                        .px(inset)
                        .child(self.render_wrapping_tabs(&TABS, cx))
                        .children(scope),
                )
                .child(
                    h_flex()
                        .id("search-everywhere-options")
                        .w_full()
                        .flex_none()
                        .min_h(TABS_HEIGHT)
                        .px(inset)
                        .pb(TABS_PADDING_BOTTOM)
                        .gap(ROW_GAP)
                        .child(checkbox),
                )
                .into_any_element();
        }
        h_flex()
            .id("search-everywhere-tabs")
            .debug_selector(|| "search_everywhere_tabs".into())
            .role(Role::TabList)
            .relative()
            .w_full()
            .flex_none()
            .min_h(TABS_HEIGHT)
            .px(inset)
            .pb(TABS_PADDING_BOTTOM)
            .child(self.header_width_probe(false, cx))
            .child(
                h_flex()
                    .flex_none()
                    .gap(SIDE_TAB_GAP)
                    .children(self.render_tabs(&TABS, cx)),
            )
            .child(h_flex().flex_1().min_w(TABS_FREE_MIN_WIDTH))
            .children(scope)
            .child(checkbox)
            .into_any_element()
    }

    fn render_side_panel_header(
        &self,
        scope: Option<AnyElement>,
        checkbox: AnyElement,
        inset: Pixels,
        cx: &mut Context<Picker<Self>>,
    ) -> AnyElement {
        let split = SIDE_PANEL_FIRST_TABS.min(TABS.len());
        let (first_tabs, rest_tabs) = TABS.split_at(split);
        v_flex()
            .id("search-everywhere-header")
            .debug_selector(|| "search_everywhere_tabs".into())
            .role(Role::TabList)
            .w_full()
            .flex_none()
            .child(
                h_flex()
                    .id("search-everywhere-tabs")
                    .w_full()
                    .flex_none()
                    .min_h(CHECKBOX_ROW_HEIGHT)
                    .px(inset)
                    .child(self.render_wrapping_tabs(first_tabs, cx))
                    .children(scope),
            )
            .child(
                h_flex()
                    .id("search-everywhere-options")
                    .w_full()
                    .flex_none()
                    .min_h(TABS_HEIGHT)
                    .px(inset)
                    .pb(TABS_PADDING_BOTTOM)
                    .gap(SIDE_TAB_GAP)
                    .children(self.render_tabs(rest_tabs, cx))
                    .child(checkbox),
            )
            .into_any_element()
    }

    fn render_text_scope(&self, cx: &mut Context<Picker<Self>>) -> Option<AnyElement> {
        let scope = self.text_scope.as_ref()?;
        Some(
            h_flex()
                .min_w_0()
                .gap(px(4.))
                .child(
                    Label::new(format!("Text in {}", scope.directory))
                        .size(LabelSize::Small)
                        .color(Color::Custom(ui::link_color(cx)))
                        .single_line()
                        .truncate(),
                )
                .child(
                    CloseButton::new(
                        "search-everywhere-clear-text-scope",
                        CloseButtonSize::Inline,
                    )
                    .tooltip(Tooltip::text("Clear Text Scope"))
                    .on_click(cx.listener(|picker, _, window, cx| {
                        picker.delegate.set_text_scope(None);
                        picker.refresh(window, cx);
                    })),
                )
                .child(h_flex().w(px(8.)).flex_none())
                .into_any_element(),
        )
    }

    fn render_non_project_checkbox(
        &self,
        focus_handle: FocusHandle,
        cx: &mut Context<Picker<Self>>,
    ) -> impl IntoElement {
        let checked = self.include_non_project_items;
        let focus_color = cx.theme().colors().border_focused;
        h_flex()
            .id("search-everywhere-non-project-items-row")
            .debug_selector(|| "search_everywhere_non_project_items".into())
            .h(CHECKBOX_ROW_HEIGHT)
            .flex_none()
            .items_center()
            .rounded(px(6.))
            .role(Role::CheckBox)
            .aria_label("Include non-project items")
            .aria_toggled(if checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .tab_index(0isize)
            .cursor_pointer()
            .focus_visible(move |style| style.shadow(vec![keyboard_focus_ring(focus_color)]))
            .tooltip(move |_window, cx| {
                Tooltip::for_action_in(
                    "Include Non-Project Items",
                    &ToggleNonProjectItems,
                    &focus_handle,
                    cx,
                )
            })
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|picker, _: &ClickEvent, window, cx| {
                picker.delegate.toggle_non_project_items();
                picker.refresh(window, cx);
            }))
            .child(
                Checkbox::new(
                    "search-everywhere-include-non-project-items",
                    checked.into(),
                )
                .label("Include non-project items")
                .label_size(LabelSize::Small)
                .label_color(Color::Muted),
            )
    }

    fn render_file_row(
        &self,
        file_name: SharedString,
        file_name_positions: Vec<usize>,
        directory: SharedString,
        directory_positions: Vec<usize>,
        icon: Option<SharedString>,
        selected: bool,
        cx: &App,
    ) -> Div {
        let highlight_style = search_match_style(cx);
        let name_color = if selected {
            Color::Custom(ui::strong_text(cx))
        } else {
            Color::Default
        };
        h_flex()
            .w_full()
            .min_w_0()
            .gap(ROW_GAP)
            .children(icon.map(|icon| {
                Icon::from_path(icon)
                    .color(Color::Muted)
                    .size(IconSize::Medium)
            }))
            .child(
                // The name takes its room first. A folder that is left less than its minimum
                // moves to a second line, which this one line high box does not show.
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h(FILE_LINE_HEIGHT)
                    .flex_wrap()
                    .content_start()
                    .gap_x(ROW_GAP)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .debug_selector(|| "search_everywhere_file_name".into())
                            .h(FILE_LINE_HEIGHT)
                            .flex_none()
                            .max_w_full()
                            .child(
                                HighlightedLabel::new(file_name, file_name_positions)
                                    .color(name_color)
                                    .single_line()
                                    .truncate()
                                    .highlight_style(highlight_style),
                            ),
                    )
                    .child(
                        h_flex()
                            .debug_selector(|| "search_everywhere_directory".into())
                            .h(FILE_LINE_HEIGHT)
                            .flex_1()
                            .min_w(DIRECTORY_MIN_WIDTH)
                            .child(
                                HighlightedLabel::new(directory, directory_positions)
                                    .single_line()
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder)
                                    .flex_1()
                                    .truncate_start()
                                    .highlight_style(highlight_style),
                            ),
                    ),
            )
    }

    fn folder_label(&self, root_name: &RelPath, path: &RelPath, cx: &App) -> String {
        let project = self.project.read(cx);
        let parent = path.parent().unwrap_or(RelPath::empty());
        if project.visible_worktrees(cx).count() > 1 {
            root_name
                .join(parent)
                .display(project.path_style(cx))
                .into_owned()
        } else {
            parent.display(project.path_style(cx)).into_owned()
        }
    }

    pub(super) fn render_item(
        &self,
        section: Section,
        index: usize,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        match section {
            Section::RecentFiles => self.render_recent_file_row(index, selected, cx),
            Section::Files => self.render_file_match_row(index, selected, cx),
            Section::Classes | Section::Symbols => {
                self.render_symbol_row(section, index, selected, cx)
            }
            Section::Actions => self.render_action_row(index, selected, cx),
            Section::Text => self.render_text_row(index, window, cx),
        }
    }

    fn render_recent_file_row(&self, index: usize, selected: bool, cx: &App) -> Option<AnyElement> {
        let found_path = self.recent_files.get(index)?;
        let file_name = found_path
            .absolute
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let directory = self
            .project
            .read(cx)
            .worktree_for_id(found_path.project.worktree_id, cx)
            .map(|worktree| {
                let root_name = worktree.read(cx).root_name();
                self.folder_label(root_name, &found_path.project.path, cx)
            })
            .unwrap_or_default();
        let icon = ItemSettings::get_global(cx)
            .file_icons
            .then(|| FileIcons::get_icon(&found_path.absolute, cx))
            .flatten();
        Some(
            self.render_file_row(
                file_name.into(),
                Vec::new(),
                directory.into(),
                Vec::new(),
                icon,
                selected,
                cx,
            )
            .into_any_element(),
        )
    }

    pub(super) fn rebuild_file_rows(&mut self, cx: &App) {
        let path_style = self.project.read(cx).path_style(cx);
        let file_icons = ItemSettings::get_global(cx).file_icons;
        let rows = self
            .results
            .files
            .iter()
            .map(|path_match| {
                let full_path = path_match.path_prefix.join(&path_match.path);
                let file_name = full_path.file_name().unwrap_or_default().to_string();
                let directory = self.folder_label(&path_match.path_prefix, &path_match.path, cx);
                let (file_name_positions, directory_positions) =
                    labels::path_match_positions(path_match, &file_name, &directory, path_style);
                let icon_path = Path::new(&file_name);
                let icon = if path_match.is_dir {
                    FileIcons::get_folder_icon(false, icon_path, cx)
                } else if file_icons {
                    FileIcons::get_icon(icon_path, cx)
                } else {
                    None
                };
                FileRow {
                    file_name: file_name.into(),
                    file_name_positions,
                    directory: directory.into(),
                    directory_positions,
                    icon,
                }
            })
            .collect();
        self.results.file_rows = rows;
    }

    fn render_file_match_row(&self, index: usize, selected: bool, cx: &App) -> Option<AnyElement> {
        let row = self.results.file_rows.get(index)?;
        Some(
            self.render_file_row(
                row.file_name.clone(),
                row.file_name_positions.clone(),
                row.directory.clone(),
                row.directory_positions.clone(),
                row.icon.clone(),
                selected,
                cx,
            )
            .into_any_element(),
        )
    }

    fn render_symbol_row(
        &self,
        section: Section,
        index: usize,
        selected: bool,
        cx: &App,
    ) -> Option<AnyElement> {
        let string_match = match section {
            Section::Classes => self.results.classes.get(index),
            Section::Symbols => self.results.other_symbols.get(index),
            Section::RecentFiles | Section::Files | Section::Actions | Section::Text => {
                return None;
            }
        }?;
        let symbol = self.results.symbols.get(string_match.candidate_id)?;
        let show_worktree_root_name = self.project.read(cx).visible_worktrees(cx).count() > 1;
        let location = format!(
            "{}:{}",
            project_symbols::symbol_path_label(
                symbol,
                self.project.read(cx),
                show_worktree_root_name,
                cx,
            ),
            symbol.range.start.0.row + 1
        );
        Some(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(ROW_GAP)
                .child(
                    div()
                        .min_w_0()
                        .max_w_full()
                        .child(LabelLike::new().truncate().child(
                            project_symbols::symbol_label_with_color(
                                symbol,
                                &string_match.positions,
                                if selected {
                                    ui::strong_text(cx)
                                } else {
                                    cx.theme().colors().text
                                },
                                cx,
                            ),
                        )),
                )
                .child(
                    Label::new(location)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .single_line()
                        .flex_1()
                        .truncate_start(),
                )
                .into_any_element(),
        )
    }

    fn render_action_row(
        &self,
        index: usize,
        selected: bool,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        let action_match = self.results.actions.get(index)?;
        let command = self.commands.get(action_match.candidate_id)?;
        let toggle = toggles::toggle_state(self, &*command.action, cx);
        let end = if let Some(on) = toggle {
            let picker = cx.weak_entity();
            let action = command.action.boxed_clone();
            let previous_focus_handle = self.previous_focus_handle.clone();
            let query_focus_handle = self.focus_handle.clone();
            Switch::new(
                ("search-everywhere-action-switch", index),
                if on {
                    ToggleState::Selected
                } else {
                    ToggleState::Unselected
                },
            )
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                toggles::dispatch_toggle(
                    &*action,
                    &previous_focus_handle,
                    &query_focus_handle,
                    window,
                    cx,
                );
                picker.update(cx, |_, cx| cx.notify()).ok();
            })
            .into_any_element()
        } else {
            KeyBinding::for_action_in(&*command.action, &self.previous_focus_handle, cx)
                .into_any_element()
        };
        Some(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(ROW_GAP)
                .child(
                    HighlightedLabel::new(command.name.clone(), action_match.positions.clone())
                        .color(if selected {
                            Color::Custom(ui::strong_text(cx))
                        } else {
                            Color::Default
                        })
                        .highlight_style(search_match_style(cx))
                        .single_line()
                        .truncate()
                        .flex_1(),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .when(toggle.is_some(), |this| {
                            this.debug_selector(move || {
                                format!("search_everywhere_action_switch-{index}")
                            })
                        })
                        .child(end),
                )
                .into_any_element(),
        )
    }

    fn estimated_text_row_width(&self, window: &Window) -> Pixels {
        let row_width = match self.presentation {
            Presentation::Modal => window.rem_size() * MODAL_TEXT_ROW_WIDTH_REMS,
            Presentation::Panel => window.viewport_size().width - TEXT_ROW_WIDTH_MARGIN,
        };
        row_width.max(MIN_TEXT_ROW_WIDTH)
    }

    fn render_text_row(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        let search_match = self.results.text.get(index)?;
        let location = crate::text::location(self.project.read(cx), search_match, cx);
        let available_width = self
            .text_row_measurement
            .get(index, window)
            .unwrap_or_else(|| self.estimated_text_row_width(window));
        let measurement = self.text_row_measurement.clone();
        let picker = cx.weak_entity();
        Some(
            h_flex()
                .text_ui(cx)
                .w_full()
                .min_w_0()
                .gap(ROW_GAP)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        // The room for the ellipsis is measured in the font of this box.
                        .font_buffer(cx)
                        .text_buffer(cx)
                        .font_weight(FontWeight::BOLD)
                        .child(
                            canvas(
                                move |bounds, window, _| {
                                    let measured = bounds.size.width;
                                    measurement.set(index, measured, window);
                                    if (measured - available_width).abs() > px(0.5) {
                                        window.on_next_frame(move |_, cx| {
                                            picker.update(cx, |_, cx| cx.notify()).ok();
                                        });
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        )
                        .child(search::text_finder::render_matched_line_from_match(
                            search_match,
                            available_width,
                            window,
                            cx,
                        )),
                )
                .child(crate::text::render_location(location))
                .into_any_element(),
        )
    }
}
