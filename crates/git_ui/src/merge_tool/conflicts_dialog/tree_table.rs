use std::ops::Range;
use std::path::Path;

use file_icons::FileIcons;
use gpui::{ClickEvent, FontWeight, MouseButton, MouseDownEvent, uniform_list};
use merge_diff::Side;
use ui::{
    Chip, GLASS_RADIUS_SMALL, Tooltip, WithScrollbar, prelude::*, separator_color, window_fills,
};

use super::ConflictsDialog;
use super::messages;
use super::state::{BadgeView, GroupKind, RowView, RowViewKind};

pub(super) const ROW_HEIGHT: f32 = 28.;
pub(super) const HEADER_HEIGHT: f32 = 28.;
pub(super) const HEADER_DEBUG_SELECTOR: &str = "conflicts-table-header";
const STATUS_COLUMN_WIDTH: f32 = 136.;
const STATUS_BUTTON_GAP: f32 = 8.;
const TREE_LEFT_PADDING: f32 = 8.;
const INDENT_WIDTH: f32 = 16.;
const DISCLOSURE_WIDTH: f32 = 16.;
const TABLE_DISABLED_OPACITY: f32 = 0.5;
const TABLE_HEADER_GAP: f32 = 4.;
const BADGE_MODIFIED_FILL_OPACITY: f32 = 0.14;

fn group_icon_color(group: GroupKind) -> Color {
    match group {
        GroupKind::Resolved => Color::Success,
        GroupKind::Unresolved => Color::Error,
    }
}

fn table_disabled_opacity() -> f32 {
    TABLE_DISABLED_OPACITY
}

fn badge_foreground(modified: bool) -> Color {
    if modified {
        Color::Accent
    } else {
        Color::Default
    }
}

fn indentation_width(depth: usize) -> f32 {
    depth as f32 * INDENT_WIDTH
}

fn badge_chip(badge: &BadgeView, cx: &App) -> AnyElement {
    let chip = Chip::new(badge.value.clone()).label_color(badge_foreground(badge.modified));
    let chip = if badge.modified {
        chip.bg_color(
            cx.theme()
                .colors()
                .text_accent
                .opacity(BADGE_MODIFIED_FILL_OPACITY),
        )
    } else {
        chip
    };
    chip.into_any_element()
}

fn header_cell(text: SharedString) -> AnyElement {
    h_flex()
        .w(px(STATUS_COLUMN_WIDTH))
        .flex_none()
        .h_full()
        .overflow_hidden()
        .child(
            Label::new(text)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .truncate(),
        )
        .into_any_element()
}

impl ConflictsDialog {
    pub(super) fn render_tree_table(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scroll_handle = self.table_scroll.clone();
        let item_count = self.state.visible_indices().len();
        let enabled = self.table_enabled();
        let header = self.render_tree_header(cx);
        let rows = uniform_list(
            "conflicts-tree-rows",
            item_count,
            cx.processor(move |this, range: Range<usize>, _window, cx| {
                let row_views = this.state.row_views();
                range
                    .filter_map(|index| {
                        row_views
                            .get(index)
                            .map(|row| this.render_tree_row(index, row, cx))
                    })
                    .collect::<Vec<AnyElement>>()
            }),
        )
        .size_full()
        .track_scroll(&scroll_handle);
        let body = v_flex()
            .size_full()
            .when(!enabled, |this| this.opacity(table_disabled_opacity()))
            .child(rows)
            .vertical_scrollbar_for(&scroll_handle, window, cx);
        v_flex()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(div().h(px(TABLE_HEADER_GAP)).flex_none())
            .child(div().relative().w_full().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    fn render_tree_header(&self, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .debug_selector(|| HEADER_DEBUG_SELECTOR.into())
            .w_full()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .px(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(separator_color(cx))
            .child(div().flex_1().min_w_0().h_full())
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(16.))
                    .child(header_cell(self.texts.yours_column.clone()))
                    .child(header_cell(self.texts.theirs_column.clone())),
            )
            .into_any_element()
    }

    fn render_tree_row(&self, index: usize, row: &RowView, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.table_enabled();
        let hovered = enabled && self.hovered_row.as_ref() == Some(&row.id);
        let fills = window_fills(cx);
        let background = if row.selected {
            Some(fills.open)
        } else if hovered {
            Some(fills.hover)
        } else {
            None
        };
        let (yours_status, theirs_status, tooltip) = match &row.kind {
            RowViewKind::File {
                yours_status,
                theirs_status,
                tooltip,
                ..
            } => (Some(*yours_status), Some(*theirs_status), tooltip.clone()),
            RowViewKind::Group { .. } | RowViewKind::Directory { .. } => (None, None, None),
        };
        let show_accept = self
            .state
            .accept_button_visible(&row.id, self.hovered_row.as_ref());
        let left_click_id = row.id.clone();
        let context_id = row.id.clone();
        let hover_id = row.id.clone();
        h_flex()
            .id(("conflicts-row", index))
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex_none()
            .gap(px(8.))
            .pr(px(8.))
            .rounded(GLASS_RADIUS_SMALL)
            .when_some(background, |this, color| this.bg(color))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.handle_row_mouse_down(
                        left_click_id.clone(),
                        event.modifiers,
                        event.click_count,
                        window,
                        cx,
                    );
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.handle_row_context_menu(context_id.clone(), event.position, window, cx);
                }),
            )
            .on_hover(cx.listener(move |this, is_hovered: &bool, _window, cx| {
                if *is_hovered {
                    this.set_hovered_row(Some(hover_id.clone()), cx);
                } else if this.hovered_row.as_ref() == Some(&hover_id) {
                    this.set_hovered_row(None, cx);
                }
            }))
            .when_some(tooltip, |this, text| this.tooltip(Tooltip::text(text)))
            .child(self.render_tree_cell(row, cx))
            .child(
                h_flex()
                    .h_full()
                    .flex_none()
                    .gap(px(16.))
                    .child(self.render_status_cell(
                        index,
                        yours_status,
                        Side::Left,
                        show_accept,
                        cx,
                    ))
                    .child(self.render_status_cell(
                        index,
                        theirs_status,
                        Side::Right,
                        show_accept,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_tree_cell(&self, row: &RowView, cx: &mut Context<Self>) -> AnyElement {
        let content = match &row.kind {
            RowViewKind::Group {
                group,
                title,
                count_text,
            } => {
                let icon_name = match group {
                    GroupKind::Resolved => IconName::Check,
                    GroupKind::Unresolved => IconName::VcsRemove,
                };
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .gap(px(8.))
                    .child(
                        Icon::new(icon_name)
                            .size(IconSize::Medium)
                            .color(group_icon_color(*group)),
                    )
                    .child(
                        Label::new(*title)
                            .weight(FontWeight::SEMIBOLD)
                            .single_line(),
                    )
                    .child(
                        Label::new(count_text.clone())
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .single_line(),
                    )
                    .into_any_element()
            }
            RowViewKind::Directory { label, count_text } => {
                let icon =
                    FileIcons::get_folder_icon(row.expanded.unwrap_or(true), Path::new(label), cx)
                        .map(Icon::from_path)
                        .unwrap_or_else(|| Icon::new(IconName::Folder))
                        .size(IconSize::Medium)
                        .color(Color::Muted);
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .gap(px(8.))
                    .child(icon)
                    .child(Label::new(label.clone()).truncate())
                    .child(
                        Label::new(count_text.clone())
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .single_line(),
                    )
                    .into_any_element()
            }
            RowViewKind::File {
                path,
                file_name,
                parent_path,
                badge,
                ..
            } => {
                let icon = FileIcons::get_icon(path.as_std_path(), cx)
                    .map(Icon::from_path)
                    .unwrap_or_else(|| Icon::new(IconName::File))
                    .size(IconSize::Medium);
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .gap(px(8.))
                    .child(icon)
                    .child(
                        div()
                            .debug_selector(|| "merge-conflict-file-name".into())
                            .min_w_0()
                            .child(Label::new(file_name.clone()).single_line().truncate()),
                    )
                    .when_some(badge.as_ref(), |this, badge| {
                        this.child(badge_chip(badge, cx))
                    })
                    .when_some(parent_path.as_ref(), |this, parent| {
                        // Takes only what the name leaves, so the path gives way first.
                        this.child(
                            div().flex_1().min_w_0().child(
                                Label::new(parent.clone())
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder)
                                    .truncate(),
                            ),
                        )
                    })
                    .into_any_element()
            }
        };
        h_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .gap(px(8.))
            .pl(px(TREE_LEFT_PADDING + indentation_width(row.depth)))
            .child(self.render_disclosure(row, cx))
            .child(content)
            .into_any_element()
    }

    fn render_disclosure(&self, row: &RowView, cx: &mut Context<Self>) -> AnyElement {
        let slot = h_flex()
            .flex_none()
            .w(px(DISCLOSURE_WIDTH))
            .h_full()
            .justify_center();
        let Some(expanded) = row.expanded else {
            return slot.into_any_element();
        };
        let icon_name = if expanded {
            IconName::GeneralChevronDown
        } else {
            IconName::GeneralChevronRight
        };
        let toggle_id = row.id.clone();
        slot.cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    this.toggle_row_expanded(toggle_id.clone(), cx);
                }),
            )
            .child(
                Icon::new(icon_name)
                    .size(IconSize::Medium)
                    .color(Color::Muted),
            )
            .into_any_element()
    }

    fn render_status_cell(
        &self,
        index: usize,
        status: Option<&'static str>,
        side: Side,
        show_accept: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let accept_id = match side {
            Side::Left => ("conflicts-accept-yours", index),
            Side::Right => ("conflicts-accept-theirs", index),
        };
        let enabled = self.table_enabled();
        h_flex()
            .w(px(STATUS_COLUMN_WIDTH))
            .flex_none()
            .h_full()
            .gap(px(STATUS_BUTTON_GAP))
            .overflow_hidden()
            .when_some(status, |this, status| {
                this.child(Label::new(status).color(Color::Muted).single_line())
            })
            .child(div().flex_1().min_w_0())
            .when(show_accept, |this| {
                this.child(
                    Button::new(accept_id, messages::ACCEPT)
                        .style(ButtonStyle::Ghost)
                        .disabled(!enabled)
                        .on_click(cx.listener(move |this, _event: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.handle_inline_accept(side, window, cx);
                        })),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_tool_badge_foreground_marks_modified_badges_as_accent() {
        assert_eq!(badge_foreground(true), Color::Accent);
        assert_eq!(badge_foreground(false), Color::Default);
    }

    #[test]
    fn merge_tool_badge_modified_fill_uses_accent_soft_opacity() {
        assert_eq!(BADGE_MODIFIED_FILL_OPACITY, 0.14);
    }

    #[test]
    fn merge_tool_group_icon_color_uses_success_and_error_tokens() {
        assert_eq!(group_icon_color(GroupKind::Resolved), Color::Success);
        assert_eq!(group_icon_color(GroupKind::Unresolved), Color::Error);
    }

    #[test]
    fn merge_tool_disabled_table_fades_rows_to_half() {
        assert_eq!(table_disabled_opacity(), 0.5);
    }
}
