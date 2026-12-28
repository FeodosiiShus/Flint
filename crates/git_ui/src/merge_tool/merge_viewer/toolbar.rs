use gpui::{Action as _, App, Context, Entity, WeakEntity, Window, px};
use merge_diff::{ComparisonPolicy, ThreeSide};
use ui::{ContextMenu, PopoverMenu, Spinner, Tooltip, prelude::*};
use util::ResultExt as _;

use super::{
    Appearance, MergeViewer,
    actions::{
        ApplyNonConflictingAll, ApplyNonConflictingLeft, ApplyNonConflictingRight, NextDifference,
        PreviousDifference, ResolveSimpleConflicts, RevertConflictResolution,
        ToggleCollapseUnchangedFragments, ToggleSynchronizeScrolling,
    },
};
use crate::merge_tool::merge_model::messages::MergeStatus;

const ISLAND_HEIGHT: f32 = 40.0;
const TOOLBAR_GAP: f32 = 16.0;
const NON_CONFLICTING_TITLE: &str = "Apply non-conflicting changes:";
const SPINNER_TOOLTIP: &str = "Computing differences";

const IGNORE_POLICIES: [(ComparisonPolicy, &str); 3] = [
    (ComparisonPolicy::Default, "None"),
    (ComparisonPolicy::TrimWhitespaces, "Trim whitespaces"),
    (ComparisonPolicy::IgnoreWhitespaces, "Ignore whitespaces"),
];

impl MergeViewer {
    pub(super) fn render_header(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .w_full()
            .flex_none()
            .h(px(ISLAND_HEIGHT))
            .px(px(8.))
            .gap(px(TOOLBAR_GAP))
            .items_center()
            .child(self.render_toolbar(cx))
            .child(self.render_status(cx))
            .child(self.render_settings_button(cx))
    }

    fn render_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let can_previous = self.can_navigate(false, false, cx);
        let can_next = self.can_navigate(false, true, cx);
        let has_left = self
            .model
            .read(cx)
            .has_non_conflicted_changes(ThreeSide::Left);
        let has_all = self
            .model
            .read(cx)
            .has_non_conflicted_changes(ThreeSide::Base);
        let has_right = self
            .model
            .read(cx)
            .has_non_conflicted_changes(ThreeSide::Right);
        let can_resolve = self.model.read(cx).has_auto_resolvable_conflicted_changes();
        let can_revert = self.can_revert_conflict_resolution(cx);
        let collapse_selected = self.collapse_unchanged_selected();
        h_flex()
            .flex_1()
            .min_w_0()
            // In a narrow window the words give way, and nothing is drawn under the status.
            .overflow_hidden()
            .gap(px(TOOLBAR_GAP))
            .items_center()
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(2.))
                    .child(
                        IconButton::new("merge-previous-difference", IconName::GeneralUp)
                            .disabled(!can_previous)
                            .tooltip(Tooltip::for_action_title(
                                "Previous Difference",
                                &PreviousDifference,
                            ))
                            .on_click(cx.listener(|viewer, _, window, cx| {
                                viewer.navigate(false, false, window, cx);
                            })),
                    )
                    .child(
                        IconButton::new("merge-next-difference", IconName::GeneralDown)
                            .disabled(!can_next)
                            .tooltip(Tooltip::for_action_title(
                                "Next Difference",
                                &NextDifference,
                            ))
                            .on_click(cx.listener(|viewer, _, window, cx| {
                                viewer.navigate(false, true, window, cx);
                            })),
                    ),
            )
            .child(
                IconButton::new("merge-collapse-unchanged", IconName::CollapseAll)
                    .toggle_state(collapse_selected)
                    .tooltip(Tooltip::for_action_title(
                        "Collapse Unchanged Fragments",
                        &ToggleCollapseUnchangedFragments,
                    ))
                    .on_click(cx.listener(move |viewer, _, window, cx| {
                        viewer.set_collapse_unchanged(!collapse_selected, window, cx);
                    })),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .gap(px(4.))
                    .child(
                        div().min_w_0().child(
                            Label::new(NON_CONFLICTING_TITLE)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    )
                    .child(
                        Button::new("merge-apply-non-conflicting-left", "Left")
                            .style(ButtonStyle::Ghost)
                            .start_icon(Icon::new(IconName::DiffApplyNotConflictsLeft))
                            .disabled(!has_left)
                            .tooltip(Tooltip::for_action_title(
                                "Apply Non-Conflicting Changes from the Left Side",
                                &ApplyNonConflictingLeft,
                            ))
                            .on_click(cx.listener(|viewer, _, window, cx| {
                                viewer.apply_non_conflicting(ThreeSide::Left, window, cx);
                            })),
                    )
                    .child(
                        Button::new("merge-apply-non-conflicting-all", "All")
                            .style(ButtonStyle::Ghost)
                            .start_icon(Icon::new(IconName::DiffApplyNotConflicts))
                            .disabled(!has_all)
                            .tooltip(Tooltip::for_action_title(
                                "Apply All Non-Conflicting Changes",
                                &ApplyNonConflictingAll,
                            ))
                            .on_click(cx.listener(|viewer, _, window, cx| {
                                viewer.apply_non_conflicting(ThreeSide::Base, window, cx);
                            })),
                    )
                    .child(
                        Button::new("merge-apply-non-conflicting-right", "Right")
                            .style(ButtonStyle::Ghost)
                            .start_icon(Icon::new(IconName::DiffApplyNotConflictsRight))
                            .disabled(!has_right)
                            .tooltip(Tooltip::for_action_title(
                                "Apply Non-Conflicting Changes from the Right Side",
                                &ApplyNonConflictingRight,
                            ))
                            .on_click(cx.listener(|viewer, _, window, cx| {
                                viewer.apply_non_conflicting(ThreeSide::Right, window, cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .debug_selector(|| "merge-resolve-buttons".into())
                    .flex_none()
                    .gap(px(2.))
                    .child(
                        IconButton::new(
                            "merge-resolve-simple-conflicts",
                            IconName::DiffMagicResolveToolbar,
                        )
                        .disabled(!can_resolve)
                        .tooltip(Tooltip::for_action_title(
                            "Resolve Simple Conflicts",
                            &ResolveSimpleConflicts,
                        ))
                        .on_click(cx.listener(|viewer, _, window, cx| {
                            viewer.resolve_simple_conflicts(window, cx);
                        })),
                    )
                    .child(
                        IconButton::new("merge-revert-conflict-resolution", IconName::DiffRevert)
                            .disabled(!can_revert)
                            .tooltip(Tooltip::for_action_title(
                                "Revert Conflict Resolution",
                                &RevertConflictResolution,
                            ))
                            .on_click(cx.listener(|viewer, _, _, cx| {
                                viewer.request_revert_conflict_resolution(cx);
                            })),
                    ),
            )
    }

    fn render_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.model.read(cx).status();
        let busy = self.is_busy();
        let resolved = !busy && status == MergeStatus::AllConflictsResolved;
        let text = if busy {
            Some(SPINNER_TOOLTIP.to_string())
        } else {
            status.text().map(|text| text.to_string())
        };
        h_flex()
            .debug_selector(|| "merge-status".into())
            .flex_none()
            .gap(px(6.))
            .items_center()
            .when(busy, |status_row| {
                status_row.child(
                    div()
                        .id("merge-status-spinner")
                        .tooltip(Tooltip::text(SPINNER_TOOLTIP))
                        .child(Spinner::new("merge-status-spinner-ring").color(Color::Muted)),
                )
            })
            .when(resolved, |status_row| {
                status_row.child(
                    Icon::new(IconName::Check)
                        .size(IconSize::Medium)
                        .color(Color::Success),
                )
            })
            .when_some(text, |status_row, text| {
                status_row.child(if resolved {
                    Label::new(text).color(Color::Success)
                } else {
                    Label::new(text).color(Color::Muted)
                })
            })
    }

    fn render_settings_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let viewer = cx.entity();
        PopoverMenu::new("merge-viewer-settings")
            .trigger_with_tooltip(
                IconButton::new("merge-viewer-settings-trigger", IconName::GeneralSettings),
                Tooltip::text("Settings"),
            )
            .anchor(gpui::Anchor::TopRight)
            .with_handle(self.settings_menu.clone())
            .menu(move |window, cx| Some(build_settings_menu(viewer.clone(), window, cx)))
    }
}

fn build_settings_menu(
    viewer: Entity<MergeViewer>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let (sync_scroll, ignore_policy, by_word, appearance) = {
        let viewer = viewer.read(cx);
        (
            viewer.sync_scroll_enabled(),
            viewer.ignore_policy(),
            viewer.highlight_by_word(),
            viewer.appearance(),
        )
    };
    let weak_viewer = viewer.downgrade();
    ContextMenu::build(window, cx, move |menu, _, _| {
        let menu = menu.fixed_width(px(264.).into());
        let sync_viewer = weak_viewer.clone();
        let mut menu = menu.toggleable_entry(
            "Synchronize Scrolling",
            sync_scroll,
            IconPosition::Start,
            Some(ToggleSynchronizeScrolling.boxed_clone()),
            move |_, cx| {
                sync_viewer
                    .update(cx, |viewer, cx| viewer.toggle_synchronize_scrolling(cx))
                    .log_err();
            },
        );
        menu = menu.separator().header("Ignore Differences");
        for (policy, label) in IGNORE_POLICIES {
            let policy_viewer = weak_viewer.clone();
            menu = menu.toggleable_entry(
                label,
                policy == ignore_policy,
                IconPosition::Start,
                None,
                move |window, cx| {
                    policy_viewer
                        .update(cx, |viewer, cx| {
                            viewer.request_ignore_policy(policy, window, cx);
                        })
                        .log_err();
                },
            );
        }
        menu = menu.separator().header("Highlighting Differences");
        for (highlight_by_word, label) in [(false, "Lines"), (true, "Words")] {
            let highlight_viewer = weak_viewer.clone();
            menu = menu.toggleable_entry(
                label,
                highlight_by_word == by_word,
                IconPosition::Start,
                None,
                move |_, cx| {
                    highlight_viewer
                        .update(cx, |viewer, cx| {
                            viewer.set_highlight_by_word(highlight_by_word, cx);
                        })
                        .log_err();
                },
            );
        }
        let appearance_viewer = weak_viewer;
        menu.separator()
            .submenu("Appearance", move |submenu, _, _| {
                let submenu = submenu.fixed_width(px(220.).into());
                let submenu = appearance_entry(
                    submenu,
                    "Show Whitespaces",
                    appearance.show_whitespaces,
                    &appearance_viewer,
                    |current| Appearance {
                        show_whitespaces: !current.show_whitespaces,
                        ..current
                    },
                    appearance,
                );
                let submenu = appearance_entry(
                    submenu,
                    "Show Line Numbers",
                    appearance.line_numbers,
                    &appearance_viewer,
                    |current| Appearance {
                        line_numbers: !current.line_numbers,
                        ..current
                    },
                    appearance,
                );
                let submenu = appearance_entry(
                    submenu,
                    "Show Indent Guides",
                    appearance.indent_guides,
                    &appearance_viewer,
                    |current| Appearance {
                        indent_guides: !current.indent_guides,
                        ..current
                    },
                    appearance,
                );
                appearance_entry(
                    submenu,
                    "Soft-Wrap",
                    appearance.soft_wrap,
                    &appearance_viewer,
                    |current| Appearance {
                        soft_wrap: !current.soft_wrap,
                        ..current
                    },
                    appearance,
                )
            })
    })
}

fn appearance_entry(
    menu: ContextMenu,
    label: &'static str,
    selected: bool,
    viewer: &WeakEntity<MergeViewer>,
    toggled: fn(Appearance) -> Appearance,
    appearance: Appearance,
) -> ContextMenu {
    let viewer = viewer.clone();
    menu.toggleable_entry(label, selected, IconPosition::Start, None, move |_, cx| {
        viewer
            .update(cx, |viewer, cx| {
                viewer.apply_appearance(toggled(appearance), cx);
            })
            .log_err();
    })
}
