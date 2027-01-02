#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
use std::path::PathBuf;

use anyhow::anyhow;
use git_ui_core::commit_window::{CommitWindowOutcome, open_commit_window};
use gpui::{
    AnyElement, App, Context, FocusHandle, Focusable, KeyDownEvent, Render, SharedString, Window,
    prelude::*, px,
};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;
use workspace::notifications::DetachAndPromptErr as _;

const COMMIT_CHANGES_SELECTOR: &str = "inspector-commit-changes";
const COMMIT_LABEL: &str = "Commit…";
const COMMIT_ENABLED_TOOLTIP: &str = "Commit the uncommitted changes";
const WORKING_NOTE: &str =
    "The agent is still working, so files may still change. You can commit all the same.";

pub struct CommitButton {
    pub focus_handle: FocusHandle,
}

impl Focusable for CommitButton {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl CommitButton {
    pub fn new(cx: &App) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_index(0isize).tab_stop(true),
        }
    }

    pub fn working_note(&self, working: bool) -> Option<AnyElement> {
        if !working {
            return None;
        }
        Some(
            h_flex()
                .debug_selector(|| "inspector-agent-working".into())
                .w_full()
                .flex_none()
                .px(px(8.))
                .pb(px(4.))
                .gap(px(6.))
                .items_center()
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
                .child(
                    Label::new(WORKING_NOTE)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        )
    }

    pub fn render<F>(&self, blocker: Option<SharedString>, working: bool, activate: F) -> AnyElement
    where
        F: Fn(&mut Window, &mut App) + Clone + 'static,
    {
        let tooltip: SharedString = match &blocker {
            Some(blocker) => blocker.clone(),
            None if working => format!("{COMMIT_ENABLED_TOOLTIP}\n{WORKING_NOTE}").into(),
            None => SharedString::new_static(COMMIT_ENABLED_TOOLTIP),
        };
        let disabled = blocker.is_some();
        let focus = self
            .focus_handle
            .clone()
            .tab_index(0isize)
            .tab_stop(!disabled);
        let clicked = activate.clone();
        let action = activate.clone();
        let key = activate;
        div()
            .flex_none()
            .debug_selector(|| COMMIT_CHANGES_SELECTOR.to_string())
            .child(
                h_flex()
                    .flex_none()
                    .on_action(move |_: &menu::Confirm, window, cx| {
                        cx.stop_propagation();
                        action(window, cx);
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.is_held || event.keystroke.modifiers.modified() {
                            return;
                        }
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            key(window, cx);
                        }
                    })
                    .child(
                        Button::new(COMMIT_CHANGES_SELECTOR, COMMIT_LABEL)
                            .style(ButtonStyle::Secondary)
                            .disabled(disabled)
                            .track_focus(&focus)
                            .tab_index(0isize)
                            .tooltip(Tooltip::text(tooltip))
                            .on_click(move |_, window, cx| clicked(window, cx)),
                    ),
            )
            .into_any_element()
    }
}

pub fn open_window<T, F>(folder: PathBuf, window: &mut Window, cx: &mut App, after_close: F)
where
    T: Render + 'static,
    F: FnOnce(&mut T, &mut Context<T>, CommitWindowOutcome) + 'static,
{
    let message = format!("Could not open the commit window for {}", folder.display());
    let previous_focus = window.focused(cx);
    let owner = window.window_handle().downcast::<T>();
    let outcome = open_commit_window(folder, window, cx);
    cx.spawn(async move |cx| -> anyhow::Result<()> {
        let outcome = outcome
            .await
            .map_err(|_| anyhow!("the commit window closed before it opened"))?;
        let Some(owner) = owner else {
            return Ok(());
        };
        cx.update(|cx| {
            owner
                .update(cx, |this, window, cx| {
                    after_close(this, cx, outcome);
                    if outcome.closed {
                        window.activate_window();
                        cx.activate(true);
                        restore_focus(previous_focus, window, cx);
                    }
                })
                .log_err();
        });
        Ok(())
    })
    .detach_and_prompt_err(&message, window, cx, |_, _, _| None);
}

fn restore_focus<T: Render>(focus: Option<FocusHandle>, window: &mut Window, cx: &mut Context<T>) {
    if let Some(focus) = focus {
        window.focus(&focus, cx);
    }
}
