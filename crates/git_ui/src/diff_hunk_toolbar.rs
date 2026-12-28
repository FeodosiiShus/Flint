use std::rc::Rc;

use crate::project_diff::ProjectDiffToolbar;
use editor::actions::{GoToHunk, GoToPreviousHunk};
use git::Commit;
use gpui::{Action, Anchor, Context, FocusHandle, Focusable as _, Pixels, WeakEntity, Window, px};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

const NARROW_TOOLBAR_WIDTH: Pixels = px(560.);
/// Below this the buttons on the left of the row have no room left beside all of ours.
const TIGHT_TOOLBAR_WIDTH: Pixels = px(420.);

pub(crate) struct ToolbarWidth {
    width: Pixels,
}

impl ToolbarWidth {
    pub(crate) fn new() -> Self {
        Self {
            width: Pixels::ZERO,
        }
    }

    pub(crate) fn is_narrow(&self) -> bool {
        self.width > Pixels::ZERO && self.width < NARROW_TOOLBAR_WIDTH
    }

    pub(crate) fn is_tight(&self) -> bool {
        self.width > Pixels::ZERO && self.width < TIGHT_TOOLBAR_WIDTH
    }

    pub(crate) fn update(&mut self, width: Pixels) -> bool {
        let before = (self.is_narrow(), self.is_tight());
        self.width = width;
        before != (self.is_narrow(), self.is_tight())
    }
}

pub(crate) fn more_actions_popover(
    id: &'static str,
    build: impl Fn(ContextMenu) -> ContextMenu + 'static,
) -> impl IntoElement {
    let build = Rc::new(build);
    div().debug_selector(move || format!("{id}-trigger")).child(
        PopoverMenu::new(id)
            .anchor(Anchor::TopRight)
            .menu(move |window, cx| {
                let build = build.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    build(menu)
                }))
            })
            .trigger_with_tooltip(
                IconButton::new(id, IconName::Ellipsis).icon_size(IconSize::Medium),
                Tooltip::text("More Actions"),
            ),
    )
}

impl ProjectDiffToolbar {
    pub(crate) fn dispatch_action(
        &self,
        action: &dyn Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(project_diff) = self.project_diff.as_ref().and_then(|weak| weak.upgrade()) {
            project_diff.focus_handle(cx).focus(window, cx);
        }
        let action = action.boxed_clone();
        cx.defer(move |cx| {
            cx.dispatch_action(action.as_ref());
        })
    }
}

// n.b. the only reason these arrows are here is because we don't
// support "undo" for staging so we need a way to go back.
pub(crate) fn hunk_arrows(
    enabled: bool,
    focus_handle: &FocusHandle,
    cx: &mut Context<ProjectDiffToolbar>,
) -> impl IntoElement + use<> {
    h_group_sm()
        .child(
            IconButton::new("up", IconName::ArrowUp)
                .icon_size(IconSize::Small)
                .disabled(!enabled)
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
                .disabled(!enabled)
                .tooltip(Tooltip::for_action_title_in(
                    "Go to Next Hunk",
                    &GoToHunk,
                    focus_handle,
                ))
                .on_click(
                    cx.listener(|this, _, window, cx| this.dispatch_action(&GoToHunk, window, cx)),
                ),
        )
}

pub(crate) fn hunk_navigation_entries<T: 'static>(
    menu: ContextMenu,
    toolbar: WeakEntity<T>,
    dispatch: fn(&T, &dyn Action, &mut Window, &mut Context<T>),
) -> ContextMenu {
    let next_toolbar = toolbar.clone();
    menu.entry("Previous Hunk", None, move |window, cx| {
        toolbar
            .update(cx, |this, cx| dispatch(this, &GoToPreviousHunk, window, cx))
            .log_err();
    })
    .entry("Next Hunk", None, move |window, cx| {
        next_toolbar
            .update(cx, |this, cx| dispatch(this, &GoToHunk, window, cx))
            .log_err();
    })
}

pub(crate) fn project_diff_more_actions(
    toolbar: WeakEntity<ProjectDiffToolbar>,
    unstage_all: bool,
    with_hunk_navigation: bool,
) -> impl IntoElement {
    more_actions_popover("project-diff-more-actions", move |mut menu| {
        if with_hunk_navigation {
            menu =
                hunk_navigation_entries(menu, toolbar.clone(), ProjectDiffToolbar::dispatch_action);
        }
        let stage = !unstage_all;
        let stage_toolbar = toolbar.clone();
        menu = menu.entry(
            if unstage_all {
                "Unstage All"
            } else {
                "Stage All"
            },
            None,
            move |_, cx| {
                stage_toolbar
                    .update(cx, |this, cx| this.change_all_files_stage(stage, cx))
                    .log_err();
            },
        );
        let commit_toolbar = toolbar.clone();
        menu.entry("Commit", None, move |window, cx| {
            commit_toolbar
                .update(cx, |this, cx| this.dispatch_action(&Commit, window, cx))
                .log_err();
        })
    })
}
