use std::path::Path;

use file_icons::FileIcons;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, Pixels, Role, SharedString, Window, px,
};
use picker::Picker;
use picker::highlighted_match_with_paths::search_match_style;
use ui::{
    Checkbox, CloseButton, CloseButtonSize, Color, HighlightedLabel, Icon, IconSize, KeyBinding,
    Label, LabelLike, LabelSize, SIDE_TAB_GAP, SideTab, Switch, ToggleState, Tooltip,
};
use util::rel_path::RelPath;
use workspace::item::ItemSettings;
use zed_actions::search_everywhere::{Tab, ToggleNonProjectItems};

use super::*;
use super::{labels, toggles};

const NARROW_HEADER_WIDTH: Pixels = px(600.);
const SIDE_PANEL_FIRST_TABS: usize = 5;

impl SearchEverywhereDelegate {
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
        let scan = picker::parts::project_scan_indicator(!self.query.is_empty(), &self.project, cx)
            .map(|indicator| {
                h_flex()
                    .ml(ROW_GAP)
                    .flex_none()
                    .child(indicator)
                    .into_any_element()
            });
        if self.panel_side {
            return self.render_side_panel_header(scope, checkbox, scan, cx);
        }
        if window.viewport_size().width < NARROW_HEADER_WIDTH {
            return v_flex()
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
                        .h(CHECKBOX_ROW_HEIGHT)
                        .px(TEXT_INSET)
                        .child(
                            h_flex()
                                .flex_none()
                                .gap(SIDE_TAB_GAP)
                                .children(self.render_tabs(&TABS, cx)),
                        )
                        .child(h_flex().flex_1().min_w(TABS_FREE_MIN_WIDTH))
                        .children(scope),
                )
                .child(
                    h_flex()
                        .id("search-everywhere-options")
                        .w_full()
                        .flex_none()
                        .min_h(TABS_HEIGHT)
                        .px(TEXT_INSET)
                        .pb(TABS_PADDING_BOTTOM)
                        .gap(ROW_GAP)
                        .child(checkbox)
                        .children(scan),
                )
                .into_any_element();
        }
        h_flex()
            .id("search-everywhere-tabs")
            .debug_selector(|| "search_everywhere_tabs".into())
            .role(Role::TabList)
            .w_full()
            .flex_none()
            .min_h(TABS_HEIGHT)
            .px(TEXT_INSET)
            .pb(TABS_PADDING_BOTTOM)
            .child(
                h_flex()
                    .flex_none()
                    .gap(SIDE_TAB_GAP)
                    .children(self.render_tabs(&TABS, cx)),
            )
            .child(h_flex().flex_1().min_w(TABS_FREE_MIN_WIDTH))
            .children(scope)
            .child(checkbox)
            .children(scan)
            .into_any_element()
    }

    fn render_side_panel_header(
        &self,
        scope: Option<AnyElement>,
        checkbox: AnyElement,
        scan: Option<AnyElement>,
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
                    .h(CHECKBOX_ROW_HEIGHT)
                    .px(TEXT_INSET)
                    .child(
                        h_flex()
                            .flex_none()
                            .gap(SIDE_TAB_GAP)
                            .children(self.render_tabs(first_tabs, cx)),
                    )
                    .child(h_flex().flex_1().min_w(TABS_FREE_MIN_WIDTH))
                    .children(scope),
            )
            .child(
                h_flex()
                    .id("search-everywhere-options")
                    .w_full()
                    .flex_none()
                    .min_h(TABS_HEIGHT)
                    .px(TEXT_INSET)
                    .pb(TABS_PADDING_BOTTOM)
                    .gap(SIDE_TAB_GAP)
                    .children(self.render_tabs(rest_tabs, cx))
                    .child(checkbox)
                    .children(scan),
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
                        .color(Color::Custom(labels::link_color(cx)))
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
        h_flex()
            .id("search-everywhere-non-project-items-row")
            .debug_selector(|| "search_everywhere_non_project_items".into())
            .h(CHECKBOX_ROW_HEIGHT)
            .flex_none()
            .items_center()
            .role(Role::CheckBox)
            .aria_toggled(if checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .tab_index(0isize)
            .cursor_pointer()
            .tooltip(move |_window, cx| {
                Tooltip::for_action_in(
                    "Include Non-Project Items",
                    &ToggleNonProjectItems,
                    &focus_handle,
                    cx,
                )
            })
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
        file_name: String,
        file_name_positions: Vec<usize>,
        directory: String,
        directory_positions: Vec<usize>,
        icon: Option<SharedString>,
        cx: &App,
    ) -> Div {
        let highlight_style = search_match_style(cx);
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
                div().min_w_0().max_w_full().child(
                    HighlightedLabel::new(file_name, file_name_positions)
                        .single_line()
                        .truncate()
                        .highlight_style(highlight_style),
                ),
            )
            .child(
                HighlightedLabel::new(directory, directory_positions)
                    .single_line()
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .flex_1()
                    .truncate_start()
                    .highlight_style(highlight_style),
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
        cx: &mut Context<Picker<Self>>,
    ) -> Option<AnyElement> {
        let show_file_icons = ItemSettings::get_global(cx).file_icons;
        match section {
            Section::RecentFiles => {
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
                let icon = show_file_icons
                    .then(|| FileIcons::get_icon(&found_path.absolute, cx))
                    .flatten();
                Some(
                    self.render_file_row(file_name, Vec::new(), directory, Vec::new(), icon, cx)
                        .into_any_element(),
                )
            }
            Section::Files => {
                let path_match = self.results.files.get(index)?;
                let full_path = path_match.path_prefix.join(&path_match.path);
                let file_name = full_path.file_name().unwrap_or_default().to_string();
                let directory = self.folder_label(&path_match.path_prefix, &path_match.path, cx);
                let path_style = self.project.read(cx).path_style(cx);
                let (file_positions, directory_positions) =
                    labels::path_match_positions(path_match, &file_name, &directory, path_style);
                let icon_path = Path::new(&file_name);
                let icon = if path_match.is_dir {
                    FileIcons::get_folder_icon(false, icon_path, cx)
                } else if show_file_icons {
                    FileIcons::get_icon(icon_path, cx)
                } else {
                    None
                };
                Some(
                    self.render_file_row(
                        file_name,
                        file_positions,
                        directory,
                        directory_positions,
                        icon,
                        cx,
                    )
                    .into_any_element(),
                )
            }
            Section::Classes | Section::Symbols => {
                let string_match = match section {
                    Section::Classes => self.results.classes.get(index),
                    _ => self.results.other_symbols.get(index),
                }?;
                let symbol = self.results.symbols.get(string_match.candidate_id)?;
                let show_worktree_root_name =
                    self.project.read(cx).visible_worktrees(cx).count() > 1;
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
                                    project_symbols::symbol_label(
                                        symbol,
                                        &string_match.positions,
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
            Section::Actions => {
                let action_match = self.results.actions.get(index)?;
                let command = self.commands.get(action_match.candidate_id)?;
                let toggle = toggles::toggle_state(self, &*command.action, cx);
                let end = if let Some(on) = toggle {
                    let picker = cx.weak_entity();
                    let action = command.action.boxed_clone();
                    let previous_focus_handle = self.previous_focus_handle.clone();
                    Switch::new(
                        ("search-everywhere-action-switch", index),
                        if on {
                            ToggleState::Selected
                        } else {
                            ToggleState::Unselected
                        },
                    )
                    .on_click(move |_, window, cx| {
                        toggles::dispatch_toggle(&*action, &previous_focus_handle, window, cx);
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
                            HighlightedLabel::new(
                                command.name.clone(),
                                action_match.positions.clone(),
                            )
                            .highlight_style(search_match_style(cx))
                            .single_line()
                            .truncate()
                            .flex_1(),
                        )
                        .child(h_flex().flex_none().child(end))
                        .into_any_element(),
                )
            }
            Section::Text => {
                let search_match = self.results.text.get(index)?;
                let location = crate::text::location(self.project.read(cx), search_match, cx);
                Some(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap(ROW_GAP)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(search::text_finder::render_matched_line(search_match, cx)),
                        )
                        .child(crate::text::render_location(location))
                        .into_any_element(),
                )
            }
        }
    }
}
