use std::rc::Rc;

use crate::project_diff::ProjectDiffToolbar;
use git::Commit;
use gpui::{Action, Anchor, Context, Focusable as _, Pixels, WeakEntity, Window, px};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

const NARROW_TOOLBAR_WIDTH: Pixels = px(560.);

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

    pub(crate) fn update(&mut self, width: Pixels) -> bool {
        let was_narrow = self.is_narrow();
        self.width = width;
        was_narrow != self.is_narrow()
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

pub(crate) fn project_diff_more_actions(
    toolbar: WeakEntity<ProjectDiffToolbar>,
    unstage_all: bool,
) -> impl IntoElement {
    more_actions_popover("project-diff-more-actions", move |mut menu| {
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
