use std::rc::Rc;

use editor::actions::{Redo, Undo};
use gpui::{
    AnyElement, App, Context, FontWeight, Hsla, IntoElement, MouseButton, Pixels, ScrollWheelEvent,
    Stateful, Window, point, px,
};
use merge_diff::{Side, ThreeSide};
use ui::{Balloon, Banner, Button, ButtonStyle, Tooltip, prelude::*, strong_text};
use util::ResultExt as _;

use super::{
    MergeViewer,
    actions::{
        AcceptLeftSide, AcceptRightSide, ApplyNonConflictingAll, ApplyNonConflictingLeft,
        ApplyNonConflictingRight, FocusOppositePane, FocusOppositePaneAndScroll, IgnoreLeftSide,
        IgnoreRightSide, IgnoreSelectedChanges, NextConflict, NextDifference, PreviousConflict,
        PreviousDifference, ResolveSimpleConflict, ResolveSimpleConflicts, ResolveUsingLeft,
        ResolveUsingRight, RevertConflictResolution, ToggleCollapseUnchangedFragments,
        ToggleSynchronizeScrolling,
    },
    operations::PopupAction,
    scroll::PaneRows,
};
use crate::merge_tool::{
    conflict_resolution::rich_text::{RichSegment, RichStyle},
    merge_gutter::{
        MergeGutter,
        borders::{FoldInteraction, MergeEditorOverlay},
        geometry::FOLDING_AREA_WIDTH,
        gutter_width, max_icons_per_line,
    },
    merge_model::line_separator::separators_to_display,
    merge_ribbons::{DIVIDER_WIDTH, DividerInteraction, MergeRibbons},
    merge_window::{
        ISLAND_INSET, MergePaneTitle,
        layout::{ComponentWidths, calc_component_widths},
    },
    palette::editor_background,
};

const TITLE_INSET: f32 = 12.0;
const TITLE_HEIGHT: f32 = 40.0;
const TITLE_DETAIL_GAP: f32 = 8.0;
const TITLE_STATUS_GAP: f32 = 4.0;
pub(crate) const CONFLICT_INVALID_TEXT: &str =
    "Conflict is not valid and no longer can be resolved.";
pub(crate) const ABORT_RESOLVE_LABEL: &str = "Abort Resolve";
const BALLOON_TOP_OFFSET: f32 = 8.0;
const BALLOON_TITLE: &str = "All changes have been processed";
const BALLOON_LINK: &str = "Apply Changes";
const SHOW_DETAILS_LABEL: &str = "Show Details";
const HIDE_NOTIFICATION_LABEL: &str = "Hide";
const HIDE_NOTIFICATION_TOOLTIP: &str = "Hide this notification";
const ERROR_MESSAGE: &str = "Error";
const MESSAGE_PANEL_INSET: f32 = 8.0;
const COMMENT_CAPTURE: &str = "comment";

pub(crate) fn invalid_conflict_severity() -> Severity {
    Severity::Error
}

fn message_panel_foreground(cx: &App) -> Hsla {
    let theme = cx.theme();
    theme
        .syntax()
        .style_for_name(COMMENT_CAPTURE)
        .filter(|style| style.background_color.is_none())
        .and_then(|style| style.color)
        .unwrap_or(theme.colors().editor_foreground)
}

fn icon_namespace(side: ThreeSide) -> &'static str {
    match side {
        ThreeSide::Left => "merge-gutter-icon-left",
        ThreeSide::Base => "merge-gutter-icon-result",
        ThreeSide::Right => "merge-gutter-icon-right",
    }
}

// Not a `ButtonLink`: here it takes no width of its own and ends up outside its row.
fn link_button(id: impl Into<gpui::ElementId>, label: &'static str) -> Button {
    Button::new(id, label)
        .style(ButtonStyle::Ghost)
        .color(Color::Accent)
}

impl MergeViewer {
    pub(super) fn window_width(window: &Window) -> i32 {
        (f32::from(window.viewport_size().width) - 2.0 * ISLAND_INSET)
            .max(0.0)
            .floor() as i32
    }

    fn drag_divider(
        &mut self,
        side: Side,
        pointer_x: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let total_width = (f32::from(window.viewport_size().width) - 2.0 * ISLAND_INSET).max(0.0);
        let pointer_x = f32::from(pointer_x) - ISLAND_INSET;
        self.proportions = self.proportions.dragged_to(side, pointer_x, total_width);
        cx.notify();
    }

    fn toggle_dividers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.proportions = self.proportions.toggled(Self::window_width(window));
        cx.notify();
    }

    fn divider_interaction(&self, side: Side, cx: &mut Context<Self>) -> DividerInteraction {
        let drag_viewer = cx.weak_entity();
        let toggle_viewer = cx.weak_entity();
        DividerInteraction {
            on_drag: Rc::new(
                move |pointer_x: Pixels, window: &mut Window, cx: &mut App| {
                    drag_viewer
                        .update(cx, |viewer, cx| {
                            viewer.drag_divider(side, pointer_x, window, cx)
                        })
                        .log_err();
                },
            ),
            on_double_click: Rc::new(move |window: &mut Window, cx: &mut App| {
                toggle_viewer
                    .update(cx, |viewer, cx| viewer.toggle_dividers(window, cx))
                    .log_err();
            }),
        }
    }

    fn fold_interaction(&self, side: ThreeSide, cx: &mut Context<Self>) -> FoldInteraction {
        let hover_viewer = cx.weak_entity();
        let expand_viewer = cx.weak_entity();
        FoldInteraction {
            on_hover: Rc::new(
                move |group: Option<usize>, _window: &mut Window, cx: &mut App| {
                    hover_viewer
                        .update(cx, |viewer, cx| match group {
                            Some(group) => viewer.hover_fold(group, side, cx),
                            None => viewer.unhover_fold(side, cx),
                        })
                        .log_err();
                },
            ),
            on_expand: Rc::new(
                move |group: usize, block: usize, window: &mut Window, cx: &mut App| {
                    expand_viewer
                        .update(cx, |viewer, cx| {
                            viewer.expand_fold_block(group, block, window, cx)
                        })
                        .log_err();
                },
            ),
        }
    }

    fn undo_in_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.result_editor()
            .clone()
            .update(cx, |editor, cx| editor.undo(&Undo, window, cx));
    }

    fn redo_in_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.result_editor()
            .clone()
            .update(cx, |editor, cx| editor.redo(&Redo, window, cx));
    }

    fn render_title(&self, index: usize, width: i32, cx: &mut Context<Self>) -> AnyElement {
        let title: &MergePaneTitle = &self.titles[index];
        let read_only = index != ThreeSide::Base.index();
        let show_details = title.show_details.clone();
        let segments = h_flex().min_w_0().overflow_hidden().children(
            title
                .label
                .segments()
                .iter()
                .filter_map(|segment| match segment {
                    RichSegment::Text { text, style } => {
                        let label = Label::new(text.clone());
                        // The words stay whole; a long branch name or revision gives way.
                        let name = match style {
                            RichStyle::Plain => {
                                return Some(div().flex_none().child(label).into_any_element());
                            }
                            RichStyle::Bold => label
                                .weight(FontWeight::SEMIBOLD)
                                .color(Color::Custom(strong_text(cx))),
                            RichStyle::Code => label.buffer_font(cx),
                        };
                        Some(
                            div()
                                .min_w_0()
                                .debug_selector(move || format!("merge-title-name-{index}"))
                                .child(name.truncate())
                                .into_any_element(),
                        )
                    }
                    RichSegment::LineBreak => None,
                })
                .collect::<Vec<_>>(),
        );
        let secondary = title.detail.clone().map(|detail| {
            let tooltip = title.detail_tooltip.clone();
            div()
                .id(("merge-title-path", index))
                // Takes only what the title leaves, so the path gives way first.
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .when_some(tooltip, |element, tooltip| {
                    element.tooltip(Tooltip::text(tooltip))
                })
                .child(
                    Label::new(detail)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .truncate(),
                )
        });
        let read_only_icon = read_only.then(|| {
            Icon::new(IconName::FileLock)
                .size(IconSize::Medium)
                .color(Color::Placeholder)
        });
        let separators = separators_to_display(self.model.read(cx).line_separators());
        let separator_label = separators[index].map(|separator| {
            Label::new(separator.label())
                .size(LabelSize::Small)
                .color(Color::Warning)
        });
        let center = h_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .gap(px(TITLE_DETAIL_GAP))
            .when_some(read_only_icon, |row, icon| row.child(icon))
            .child(segments)
            .when_some(secondary, |row, secondary| row.child(secondary))
            .when_some(show_details, |row, show_details| {
                row.child(
                    div()
                        .debug_selector(move || format!("merge-title-show-details-{index}"))
                        .ml_auto()
                        .flex_none()
                        .child(
                            link_button(("merge-title-show-details", index), SHOW_DETAILS_LABEL)
                                .on_click(move |_, window, cx| show_details(window, cx)),
                        ),
                )
            });
        h_flex()
            .w(px(width as f32))
            .flex_none()
            .h(px(TITLE_HEIGHT))
            .overflow_hidden()
            .px(px(TITLE_INSET))
            .items_center()
            .bg(editor_background(cx))
            .child(center)
            .when_some(separator_label, |row, label| {
                row.child(div().flex_none().ml(px(TITLE_STATUS_GAP)).child(label))
            })
            .into_any_element()
    }

    fn render_title_row(&self, widths: &ComponentWidths, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .w_full()
            .flex_none()
            .bg(editor_background(cx))
            .child(self.render_title(0, widths.left, cx))
            .child(div().w(px(widths.left_divider as f32)).flex_none())
            .child(self.render_title(1, widths.middle, cx))
            .child(div().w(px(widths.right_divider as f32)).flex_none())
            .child(self.render_title(2, widths.right, cx))
            .into_any_element()
    }

    fn render_pane(
        &mut self,
        side: ThreeSide,
        width: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let index = side.index();
        let editor = self.editor(side).clone();
        let mirrored = side == ThreeSide::Left;
        let line_count = PaneRows::capture(&editor, cx).line_count().max(1) as u32;
        let icons = self.gutter_icons(side, cx);
        let changes = self.pane_changes(side, cx);
        let folded_lines = self.folded_lines(side, cx);
        let show_line_numbers = self.appearance.line_numbers;
        let icon_columns = max_icons_per_line(&icons).max(self.retained_icon_columns[index]);
        self.retained_icon_columns[index] = icon_columns;
        let reserve_wand = side == ThreeSide::Base;
        let gutter_pixels = gutter_width(
            window,
            cx,
            line_count,
            icon_columns,
            show_line_numbers,
            mirrored,
            reserve_wand,
        );
        let fold_interaction = self.fold_interaction(side, cx);
        let gutter = MergeGutter::new(
            ("merge-gutter", index),
            icon_namespace(side),
            editor.clone(),
            mirrored,
            line_count,
            changes.clone(),
            icons,
        )
        .icon_columns(icon_columns)
        .line_numbers_visible(show_line_numbers)
        .reserve_wand(reserve_wand)
        .folded_lines(folded_lines.clone());
        let overlay = MergeEditorOverlay::new(
            ("merge-overlay", index),
            editor.clone(),
            mirrored,
            gutter_pixels + FOLDING_AREA_WIDTH,
            changes,
        )
        .folded_lines(folded_lines)
        .fold_interaction(fold_interaction);
        let balloon =
            (side == ThreeSide::Base && self.balloon_visible).then(|| self.render_balloon(cx));
        let editor_area = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(div().size_full().pl(px(FOLDING_AREA_WIDTH)).child(editor))
            .child(overlay);
        let pane = h_flex()
            .relative()
            .w(px(width as f32))
            .flex_none()
            .h_full()
            .overflow_hidden()
            .bg(editor_background(cx));
        let pane = if mirrored {
            pane.child(editor_area).child(gutter)
        } else {
            pane.child(gutter).child(editor_area)
        };
        let pane = pane.when_some(balloon, |pane, balloon| pane.child(balloon));
        if side == ThreeSide::Base {
            return pane.into_any_element();
        }
        pane.capture_action(cx.listener(|viewer, _: &Undo, window, cx| {
            viewer.undo_in_result(window, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|viewer, _: &Redo, window, cx| {
            viewer.redo_in_result(window, cx);
            cx.stop_propagation();
        }))
        .into_any_element()
    }

    fn render_balloon(&self, cx: &mut Context<Self>) -> AnyElement {
        let balloon = Balloon::new("merge-balloon", Severity::Success)
            .title(BALLOON_TITLE)
            .action(
                BALLOON_LINK,
                cx.listener(|viewer, _, _, cx| {
                    viewer.request_finish_from_balloon(cx);
                }),
            )
            .on_close(cx.listener(|viewer, _, _, cx| viewer.dismiss_balloon(cx)));
        div()
            .absolute()
            .top(px(BALLOON_TOP_OFFSET))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(balloon),
            )
            .into_any_element()
    }

    fn render_banner_place(
        &self,
        severity: Severity,
        message: &'static str,
        action: impl IntoElement,
    ) -> AnyElement {
        h_flex()
            .w_full()
            .flex_none()
            .px(px(8.))
            .pb(px(4.))
            .child(
                Banner::new()
                    .severity(severity)
                    .child(Label::new(message).truncate())
                    .action_slot(action),
            )
            .into_any_element()
    }

    fn render_notification(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notification = self.visible_notification()?;
        let action = link_button("merge-notification-hide", HIDE_NOTIFICATION_LABEL)
            .on_click(cx.listener(|viewer, _, _, cx| viewer.hide_notification(cx)))
            .tooltip(Tooltip::text(HIDE_NOTIFICATION_TOOLTIP));
        Some(self.render_banner_place(notification.severity(), notification.text(), action))
    }

    fn render_invalid_conflict_notification(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.conflict_invalid {
            return None;
        }
        let action = link_button("merge-notification-abort-resolve", ABORT_RESOLVE_LABEL)
            .on_click(cx.listener(|viewer, _, _, cx| viewer.abort_resolve(cx)));
        Some(self.render_banner_place(invalid_conflict_severity(), CONFLICT_INVALID_TEXT, action))
    }

    fn render_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let total_width = Self::window_width(window);
        let widths = calc_component_widths(total_width, self.proportions);
        let left_ribbons = self.render_ribbons(Side::Left, cx);
        let right_ribbons = self.render_ribbons(Side::Right, cx);
        let title_row = self.render_title_row(&widths, cx);
        let left_pane = self.render_pane(ThreeSide::Left, widths.left, window, cx);
        let middle_pane = self.render_pane(ThreeSide::Base, widths.middle, window, cx);
        let right_pane = self.render_pane(ThreeSide::Right, widths.right, window, cx);
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(title_row)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(left_pane)
                    .child(left_ribbons)
                    .child(middle_pane)
                    .child(right_ribbons)
                    .child(right_pane),
            )
            .into_any_element()
    }

    fn render_ribbons(&mut self, divider: Side, cx: &mut Context<Self>) -> AnyElement {
        let (left_side, right_side, element_id) = match divider {
            Side::Left => (ThreeSide::Left, ThreeSide::Base, "merge-ribbons-left"),
            Side::Right => (ThreeSide::Base, ThreeSide::Right, "merge-ribbons-right"),
        };
        let changes = self.ribbon_changes(divider, cx);
        let connectors = self.fold_connectors(divider, cx);
        let interaction = self.divider_interaction(divider, cx);
        let ribbons = MergeRibbons::new(
            element_id,
            self.editor(left_side).clone(),
            self.editor(right_side).clone(),
            changes,
        )
        .connectors(connectors)
        .interaction(interaction);
        div()
            .flex()
            .flex_row()
            .h_full()
            .w(px(DIVIDER_WIDTH))
            .flex_none()
            .on_scroll_wheel(cx.listener(|viewer, event: &ScrollWheelEvent, window, cx| {
                viewer.scroll_result_from_divider(event, window, cx);
                cx.stop_propagation();
            }))
            .child(ribbons)
            .into_any_element()
    }

    fn scroll_result_from_divider(
        &mut self,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result_editor = self.result_editor().clone();
        result_editor.update(cx, |editor, cx| {
            let Some(metrics) = editor.last_text_metrics() else {
                return;
            };
            let line_height = metrics.line_height;
            if f32::from(line_height) <= 0.0 {
                return;
            }
            let pixels = event.delta.pixel_delta(line_height);
            editor.apply_scroll_delta(point(0.0, -(pixels.y / line_height)), window, cx);
        });
    }

    fn registered_viewer_actions(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_action(cx.listener(|viewer, _: &NextDifference, window, cx| {
            viewer.navigate(false, true, window, cx);
        }))
        .on_action(cx.listener(|viewer, _: &PreviousDifference, window, cx| {
            viewer.navigate(false, false, window, cx);
        }))
        .on_action(cx.listener(|viewer, _: &NextConflict, window, cx| {
            viewer.navigate(true, true, window, cx);
        }))
        .on_action(cx.listener(|viewer, _: &PreviousConflict, window, cx| {
            viewer.navigate(true, false, window, cx);
        }))
        .on_action(cx.listener(|viewer, _: &AcceptLeftSide, _, cx| {
            viewer.perform_popup_action(PopupAction::Accept(Side::Left), viewer.current_side, cx);
        }))
        .on_action(cx.listener(|viewer, _: &AcceptRightSide, _, cx| {
            viewer.perform_popup_action(PopupAction::Accept(Side::Right), viewer.current_side, cx);
        }))
        .on_action(cx.listener(|viewer, _: &IgnoreLeftSide, _, cx| {
            viewer.perform_popup_action(
                PopupAction::IgnoreSide(Side::Left),
                viewer.current_side,
                cx,
            );
        }))
        .on_action(cx.listener(|viewer, _: &IgnoreRightSide, _, cx| {
            viewer.perform_popup_action(
                PopupAction::IgnoreSide(Side::Right),
                viewer.current_side,
                cx,
            );
        }))
        .on_action(cx.listener(|viewer, _: &ResolveUsingLeft, _, cx| {
            viewer.perform_popup_action(
                PopupAction::ResolveUsing(Side::Left),
                viewer.current_side,
                cx,
            );
        }))
        .on_action(cx.listener(|viewer, _: &ResolveUsingRight, _, cx| {
            viewer.perform_popup_action(
                PopupAction::ResolveUsing(Side::Right),
                viewer.current_side,
                cx,
            );
        }))
        .on_action(cx.listener(|viewer, _: &ResolveSimpleConflict, _, cx| {
            viewer.perform_popup_action(PopupAction::ResolveAutomatically, viewer.current_side, cx);
        }))
        .on_action(cx.listener(|viewer, _: &IgnoreSelectedChanges, _, cx| {
            viewer.perform_popup_action(PopupAction::IgnoreAll, viewer.current_side, cx);
        }))
        .on_action(
            cx.listener(|viewer, _: &ApplyNonConflictingLeft, window, cx| {
                viewer.apply_non_conflicting(ThreeSide::Left, window, cx);
            }),
        )
        .on_action(
            cx.listener(|viewer, _: &ApplyNonConflictingRight, window, cx| {
                viewer.apply_non_conflicting(ThreeSide::Right, window, cx);
            }),
        )
        .on_action(
            cx.listener(|viewer, _: &ApplyNonConflictingAll, window, cx| {
                viewer.apply_non_conflicting(ThreeSide::Base, window, cx);
            }),
        )
        .on_action(
            cx.listener(|viewer, _: &ResolveSimpleConflicts, window, cx| {
                viewer.resolve_simple_conflicts(window, cx);
            }),
        )
        .on_action(cx.listener(|viewer, _: &RevertConflictResolution, _, cx| {
            viewer.request_revert_conflict_resolution(cx);
        }))
        .on_action(
            cx.listener(|viewer, _: &ToggleSynchronizeScrolling, _, cx| {
                viewer.toggle_synchronize_scrolling(cx);
            }),
        )
        .on_action(
            cx.listener(|viewer, _: &ToggleCollapseUnchangedFragments, window, cx| {
                let collapsed = viewer.collapse_unchanged_selected();
                viewer.set_collapse_unchanged(!collapsed, window, cx);
            }),
        )
        .on_action(cx.listener(|viewer, _: &FocusOppositePane, window, cx| {
            viewer.focus_opposite_pane(false, window, cx);
        }))
        .on_action(
            cx.listener(|viewer, _: &FocusOppositePaneAndScroll, window, cx| {
                viewer.focus_opposite_pane(true, window, cx);
            }),
        )
    }
}

impl Render for MergeViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = self.render_header(window, cx).into_any_element();
        let invalid_conflict = self.render_invalid_conflict_notification(cx);
        let error_content = self.has_error_content();
        let notification = if error_content {
            None
        } else {
            self.render_notification(cx)
        };
        let body = if error_content {
            let foreground = message_panel_foreground(cx);
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p(px(MESSAGE_PANEL_INSET))
                .child(Label::new(ERROR_MESSAGE).color(Color::Custom(foreground)))
                .into_any_element()
        } else {
            self.render_panes(window, cx)
        };
        let root = v_flex()
            .id("merge-viewer")
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(editor_background(cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|viewer, _, _, cx| viewer.dismiss_balloon(cx)),
            );
        self.registered_viewer_actions(root, cx)
            .child(header)
            .when_some(invalid_conflict, |root, banner| root.child(banner))
            .when_some(notification, |root, notification| root.child(notification))
            .child(body)
    }
}
