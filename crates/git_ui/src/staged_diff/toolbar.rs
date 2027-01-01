use super::StagedDiff;
use crate::diff_hunk_toolbar::{ToolbarWidth, hunk_navigation_entries, more_actions_popover};
use editor::actions::{GoToHunk, GoToPreviousHunk};
use git::{Commit, UnstageAll, UnstageAndNext};
use gpui::{
    Action, App, Context, Entity, EventEmitter, Focusable as _, IntoElement, Render, WeakEntity,
    Window,
};
use ui::{DiffStat, KeyBinding, Tooltip, prelude::*};
use util::ResultExt as _;
use workspace::{ItemHandle, ToolbarItemEvent, ToolbarItemLocation, ToolbarItemView};

pub struct StagedDiffToolbar {
    staged_diff: Option<WeakEntity<StagedDiff>>,
    width: ToolbarWidth,
}

impl StagedDiffToolbar {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self {
            staged_diff: None,
            width: ToolbarWidth::new(),
        }
    }

    fn staged_diff(&self, _: &App) -> Option<Entity<StagedDiff>> {
        self.staged_diff.as_ref()?.upgrade()
    }

    fn dispatch_action(&self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(staged_diff) = self.staged_diff(cx) {
            staged_diff.focus_handle(cx).focus(window, cx);
        }
        let action = action.boxed_clone();
        cx.defer(move |cx| {
            cx.dispatch_action(action.as_ref());
        })
    }

    fn unstage_selected_staged_hunks(
        &mut self,
        move_to_next: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(staged_diff) = self.staged_diff(cx) else {
            return;
        };
        staged_diff.update(cx, |staged_diff, cx| {
            staged_diff.unstage_selected_staged_hunks(move_to_next, window, cx);
        });
    }

    fn unstage_all(&mut self, cx: &mut Context<Self>) {
        if let Some(staged_diff) = self.staged_diff(cx) {
            let diff = staged_diff.read(cx).diff.clone();
            diff.update(cx, |diff, cx| {
                crate::diff_multibuffer::staging::change_all_files_stage(diff, false, cx)
            });
        }
    }
}

impl EventEmitter<ToolbarItemEvent> for StagedDiffToolbar {}

impl ToolbarItemView for StagedDiffToolbar {
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn ItemHandle>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> ToolbarItemLocation {
        self.staged_diff = active_pane_item
            .and_then(|item| item.act_as::<StagedDiff>(cx))
            .map(|entity| entity.downgrade());
        if self.staged_diff.is_some() {
            ToolbarItemLocation::PrimaryRight
        } else {
            ToolbarItemLocation::Hidden
        }
    }

    fn pane_focus_update(
        &mut self,
        _pane_focused: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn toolbar_width_changed(
        &mut self,
        width: gpui::Pixels,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.width.update(width) {
            cx.notify();
        }
    }
}

impl Render for StagedDiffToolbar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(staged_diff) = self.staged_diff(cx) else {
            return div();
        };
        let focus_handle = staged_diff.focus_handle(cx);
        let button_states = staged_diff.read(cx).button_states(cx);

        let diff = staged_diff.read(cx).diff.read(cx);
        let (additions, deletions) = diff.calculate_changed_lines(cx);
        let is_multibuffer_empty = diff.multibuffer().read(cx).is_empty();
        let is_narrow = self.width.is_narrow();
        let is_tight = self.width.is_tight();
        let menu_toolbar = cx.entity().downgrade();
        let menu_unstage_all = button_states.unstage_all;
        let navigation_toolbar = cx.entity().downgrade();
        let more_actions = more_actions_popover("staged-diff-more-actions", move |mut menu| {
            if is_tight {
                menu = hunk_navigation_entries(
                    menu,
                    navigation_toolbar.clone(),
                    StagedDiffToolbar::dispatch_action,
                );
            }
            if menu_unstage_all {
                let menu_toolbar = menu_toolbar.clone();
                menu = menu.entry("Unstage All", None, move |_, cx| {
                    menu_toolbar
                        .update(cx, |this, cx| this.unstage_all(cx))
                        .log_err();
                });
            }
            let menu_toolbar = menu_toolbar.clone();
            menu.entry("Commit", None, move |window, cx| {
                menu_toolbar
                    .update(cx, |this, cx| this.dispatch_action(&Commit, window, cx))
                    .log_err();
            })
        });

        h_flex()
            .gap(px(if is_tight { 4. } else { 16. }))
            .justify_between()
            .when(!is_multibuffer_empty && !is_tight, |this| {
                this.child(DiffStat::new(
                    "staged-diff-stat",
                    additions as usize,
                    deletions as usize,
                ))
            })
            // n.b. the only reason these arrows are here is because we don't
            // support "undo" for staging so we need a way to go back.
            .when(!is_tight, |this| {
                this.child(
                    h_group_sm()
                        .debug_selector(|| "staged-diff-navigation".into())
                        .child(
                            IconButton::new("up", IconName::ArrowUp)
                                .icon_size(IconSize::Small)
                                .disabled(!button_states.prev_next)
                                .tooltip(Tooltip::for_action_title_in(
                                    "Go to Previous Hunk",
                                    &GoToPreviousHunk,
                                    &focus_handle,
                                ))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.dispatch_action(&GoToPreviousHunk, window, cx)
                                })),
                        )
                        .child(
                            IconButton::new("down", IconName::ArrowDown)
                                .icon_size(IconSize::Small)
                                .disabled(!button_states.prev_next)
                                .tooltip(Tooltip::for_action_title_in(
                                    "Go to Next Hunk",
                                    &GoToHunk,
                                    &focus_handle,
                                ))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.dispatch_action(&GoToHunk, window, cx)
                                })),
                        ),
                )
            })
            .child(
                h_group_sm()
                    .when(button_states.selection, |this| {
                        this.child(
                            Button::new("unstage", "Unstage")
                                .disabled(!button_states.unstage)
                                .tooltip(Tooltip::text("Unstage Selected Hunks"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.unstage_selected_staged_hunks(false, window, cx)
                                })),
                        )
                    })
                    .when(!button_states.selection, |this| {
                        this.child(
                            Button::new("unstage", "Unstage")
                                .disabled(!button_states.unstage)
                                .tooltip(Tooltip::for_action_title_in(
                                    "Unstage and Go to Next Hunk",
                                    &UnstageAndNext,
                                    &focus_handle,
                                ))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.unstage_selected_staged_hunks(true, window, cx)
                                })),
                        )
                    }),
            )
            .when(!is_narrow, |this| {
                this.debug_selector(|| "staged-diff-wide-actions".into())
                    .child(
                        Button::new("unstage-all", "Unstage All")
                            .width(px(84.))
                            .disabled(!button_states.unstage_all)
                            .tooltip(Tooltip::for_action_title_in(
                                "Unstage All Changes",
                                &UnstageAll,
                                &focus_handle,
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.unstage_all(cx))),
                    )
                    .child(
                        Button::new("commit", "Commit")
                            .key_binding(KeyBinding::for_action_in(&Commit, &focus_handle, cx))
                            .tooltip(Tooltip::for_action_title_in(
                                "Commit",
                                &Commit,
                                &focus_handle,
                            ))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dispatch_action(&Commit, window, cx);
                            })),
                    )
            })
            .when(is_narrow, |this| this.child(more_actions))
    }
}
