use super::{SoloDiffButtonStates, SoloDiffView};
use crate::diff_hunk_toolbar::{ToolbarWidth, more_actions_popover};
use diff_tabs::{multi_diff_view::MultiDiffView, text_diff_view::TextDiffView};
use editor::{
    SplittableEditor,
    actions::{GoToHunk, GoToPreviousHunk},
};
use git::{Commit, Restore, StageAndNext, StageFile, ToggleStaged, UnstageAndNext, UnstageFile};
use git_ui_core::file_diff_view::FileDiffView;
use gpui::{
    Action, AnyElement, Context, Entity, EventEmitter, FocusHandle, Focusable as _, IntoElement,
    Render, WeakEntity, Window,
};
use std::any::TypeId;
use ui::{DiffStat, KeyBinding, Tooltip, prelude::*};
use util::ResultExt as _;
use workspace::{ItemHandle, ToolbarItemEvent, ToolbarItemLocation, ToolbarItemView};

pub struct SoloDiffGitToolbar {
    solo_diff: Option<WeakEntity<SoloDiffView>>,
    hunk_editor: Option<WeakEntity<SplittableEditor>>,
    width: ToolbarWidth,
}

impl SoloDiffGitToolbar {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self {
            solo_diff: None,
            hunk_editor: None,
            width: ToolbarWidth::new(),
        }
    }

    fn solo_diff(&self) -> Option<Entity<SoloDiffView>> {
        self.solo_diff.as_ref()?.upgrade()
    }

    fn hunk_editor(&self) -> Option<Entity<SplittableEditor>> {
        self.hunk_editor.as_ref()?.upgrade()
    }

    fn dispatch_hunk_action(
        &mut self,
        action: &dyn Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.hunk_editor() {
            editor.focus_handle(cx).focus(window, cx);
        }
        let action = action.boxed_clone();
        cx.defer(move |cx| {
            cx.dispatch_action(action.as_ref());
        })
    }

    fn render_hunk_arrows(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.hunk_editor() else {
            return gpui::Empty.into_any_element();
        };
        let focus_handle = editor.focus_handle(cx);
        let has_hunks = editor
            .read(cx)
            .rhs_editor()
            .read(cx)
            .buffer()
            .read(cx)
            .snapshot(cx)
            .diff_hunks()
            .next()
            .is_some();
        h_flex()
            .gap(px(2.))
            .child(
                IconButton::new("diff-prev-hunk", IconName::ArrowUp)
                    .icon_size(IconSize::Small)
                    .disabled(!has_hunks)
                    .tooltip(Tooltip::for_action_title_in(
                        "Go to Previous Hunk",
                        &GoToPreviousHunk,
                        &focus_handle,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch_hunk_action(&GoToPreviousHunk, window, cx)
                    })),
            )
            .child(
                IconButton::new("diff-next-hunk", IconName::ArrowDown)
                    .icon_size(IconSize::Small)
                    .disabled(!has_hunks)
                    .tooltip(Tooltip::for_action_title_in(
                        "Go to Next Hunk",
                        &GoToHunk,
                        &focus_handle,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch_hunk_action(&GoToHunk, window, cx)
                    })),
            )
            .into_any_element()
    }

    fn dispatch_action(&self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(solo_diff) = self.solo_diff() {
            solo_diff.update(cx, |solo_diff, cx| {
                solo_diff.dispatch_action(action, window, cx);
            });
        }
    }

    fn stage_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(solo_diff) = self.solo_diff() {
            solo_diff.update(cx, |solo_diff, cx| {
                solo_diff.change_file_stage(true, window, cx);
            });
        }
    }

    fn unstage_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(solo_diff) = self.solo_diff() {
            solo_diff.update(cx, |solo_diff, cx| {
                solo_diff.change_file_stage(false, window, cx);
            });
        }
    }

    fn render_more_actions(
        &self,
        stage_file: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let menu_toolbar = cx.entity().downgrade();
        more_actions_popover("solo-diff-more-actions", move |mut menu| {
            if stage_file {
                let menu_toolbar = menu_toolbar.clone();
                menu = menu.entry("Stage All", None, move |window, cx| {
                    menu_toolbar
                        .update(cx, |this, cx| this.stage_file(window, cx))
                        .log_err();
                });
            } else {
                let menu_toolbar = menu_toolbar.clone();
                menu = menu.entry("Unstage All", None, move |window, cx| {
                    menu_toolbar
                        .update(cx, |this, cx| this.unstage_file(window, cx))
                        .log_err();
                });
            }
            let menu_toolbar = menu_toolbar.clone();
            menu.entry("Commit", None, move |window, cx| {
                menu_toolbar
                    .update(cx, |this, cx| this.dispatch_action(&Commit, window, cx))
                    .log_err();
            })
        })
    }

    fn render_hunk_navigation(
        &self,
        focus_handle: &FocusHandle,
        has_hunks: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_group_sm()
            .child(
                IconButton::new("up", IconName::ArrowUp)
                    .icon_size(IconSize::Small)
                    .disabled(!has_hunks)
                    .tooltip(Tooltip::for_action_title_in(
                        "Go to Previous Hunk",
                        &GoToPreviousHunk,
                        focus_handle,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch_action(&GoToPreviousHunk, window, cx)
                    })),
            )
            .child(
                IconButton::new("down", IconName::ArrowDown)
                    .icon_size(IconSize::Small)
                    .disabled(!has_hunks)
                    .tooltip(Tooltip::for_action_title_in(
                        "Go to Next Hunk",
                        &GoToHunk,
                        focus_handle,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch_action(&GoToHunk, window, cx)
                    })),
            )
    }

    fn render_staging_controls(
        &self,
        focus_handle: &FocusHandle,
        states: &SoloDiffButtonStates,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_group_sm()
            .when(states.selection, |el| {
                el.child(
                    Button::new("stage", "Toggle Staged")
                        .disabled(!states.stage && !states.unstage)
                        .tooltip(Tooltip::for_action_title_in(
                            "Toggle Staged",
                            &ToggleStaged,
                            focus_handle,
                        ))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dispatch_action(&ToggleStaged, window, cx)
                        })),
                )
            })
            .when(!states.selection, |el| {
                el.child(
                    Button::new("stage", "Stage")
                        .disabled(!states.stage)
                        .tooltip(Tooltip::for_action_title_in(
                            "Stage and Go to Next Hunk",
                            &StageAndNext,
                            focus_handle,
                        ))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dispatch_action(&StageAndNext, window, cx)
                        })),
                )
                .child(
                    Button::new("unstage", "Unstage")
                        .disabled(!states.unstage)
                        .tooltip(Tooltip::for_action_title_in(
                            "Unstage and Go to Next Hunk",
                            &UnstageAndNext,
                            focus_handle,
                        ))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dispatch_action(&UnstageAndNext, window, cx)
                        })),
                )
            })
            .child(
                Button::new("restore", "Restore")
                    .tooltip(Tooltip::for_action_title_in(
                        "Restore selected hunk",
                        &Restore,
                        focus_handle,
                    ))
                    .disabled(!states.restore)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch_action(&Restore, window, cx)
                    })),
            )
    }

    fn render_wide_actions(
        &self,
        focus_handle: &FocusHandle,
        states: &SoloDiffButtonStates,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_group_sm()
            .child(if states.stage_file {
                Button::new("stage-file", "Stage All")
                    .width(px(84.))
                    .disabled(!states.stage_file)
                    .tooltip(Tooltip::for_action_title_in(
                        "Stage All",
                        &StageFile,
                        focus_handle,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.stage_file(window, cx)))
            } else {
                Button::new("unstage-file", "Unstage All")
                    .width(px(84.))
                    .disabled(!states.unstage_file)
                    .tooltip(Tooltip::for_action_title_in(
                        "Unstage All",
                        &UnstageFile,
                        focus_handle,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.unstage_file(window, cx)))
            })
            .child(
                Button::new("commit", "Commit")
                    .key_binding(KeyBinding::for_action_in(&Commit, focus_handle, cx))
                    .tooltip(Tooltip::for_action_title_in(
                        "Commit",
                        &Commit,
                        focus_handle,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch_action(&Commit, window, cx);
                    })),
            )
    }
}

impl EventEmitter<ToolbarItemEvent> for SoloDiffGitToolbar {}

impl ToolbarItemView for SoloDiffGitToolbar {
    fn set_active_pane_item(
        &mut self,
        active_pane_item: Option<&dyn ItemHandle>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> ToolbarItemLocation {
        self.solo_diff = active_pane_item
            .and_then(|item| item.act_as::<SoloDiffView>(cx))
            .map(|entity| entity.downgrade());
        self.hunk_editor = if self.solo_diff.is_none() {
            active_pane_item
                .filter(|item| {
                    item.act_as::<FileDiffView>(cx).is_some()
                        || item.act_as::<MultiDiffView>(cx).is_some()
                        || item.act_as::<TextDiffView>(cx).is_some()
                })
                .and_then(|item| item.act_as_type(TypeId::of::<SplittableEditor>(), cx))
                .and_then(|entity| entity.downcast::<SplittableEditor>().ok())
                .map(|editor| editor.downgrade())
        } else {
            None
        };
        if self.solo_diff.is_some() || self.hunk_editor.is_some() {
            ToolbarItemLocation::PrimaryRight
        } else {
            ToolbarItemLocation::Hidden
        }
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

impl Render for SoloDiffGitToolbar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(solo_diff) = self.solo_diff() else {
            return self.render_hunk_arrows(cx);
        };

        let focus_handle = solo_diff.focus_handle(cx);
        let (button_states, diff_stat) = {
            let solo_diff = solo_diff.read(cx);
            let diff_stat = solo_diff
                .repository
                .read(cx)
                .status_for_path(&solo_diff.repo_path)
                .and_then(|entry| entry.diff_stat);
            (solo_diff.button_states(cx), diff_stat)
        };
        let is_narrow = self.width.is_narrow();
        let more_actions = self.render_more_actions(button_states.stage_file, cx);
        let navigation = self.render_hunk_navigation(&focus_handle, button_states.prev_next, cx);
        let staging = self.render_staging_controls(&focus_handle, &button_states, cx);
        let wide_actions = self.render_wide_actions(&focus_handle, &button_states, cx);

        h_flex()
            .gap(px(16.))
            .justify_between()
            .children(diff_stat.map(|stat| {
                DiffStat::new("solo-diff-stat", stat.added as usize, stat.deleted as usize)
            }))
            .child(navigation)
            .child(staging)
            .when(!is_narrow, |this| this.child(wide_actions))
            .when(is_narrow, |this| this.child(more_actions))
            .into_any_element()
    }
}
