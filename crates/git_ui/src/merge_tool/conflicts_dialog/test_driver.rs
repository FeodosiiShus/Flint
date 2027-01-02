use gpui::{
    Action, Bounds, Context, Entity, Global, Modifiers, Pixels, VisualTestContext, Window,
    WindowHandle,
};
use merge_diff::Side;

use super::overlay::Overlay;
use super::{ConflictsDialog, RESOLVE_ALL_DEBUG_SELECTOR};
use crate::merge_tool::dialog_window::DialogWindowShell;

pub(super) struct OpenedDialog {
    pub(super) window: WindowHandle<DialogWindowShell>,
    pub(super) content: Entity<ConflictsDialog>,
}

impl Global for OpenedDialog {}

pub(crate) struct OpenConflictsDialog {
    pub(crate) window: WindowHandle<DialogWindowShell>,
    dialog: Entity<ConflictsDialog>,
    cx: VisualTestContext,
}

pub(crate) fn find_open_dialog(cx: &mut VisualTestContext) -> Option<OpenConflictsDialog> {
    let (window, dialog) = cx.update(|_, cx| {
        cx.try_global::<OpenedDialog>()
            .map(|opened| (opened.window, opened.content.clone()))
    })?;
    let dialog_cx = VisualTestContext::from_window(window.into(), cx);
    Some(OpenConflictsDialog {
        window,
        dialog,
        cx: dialog_cx,
    })
}

pub(crate) fn close_without_settling(dialog: &mut OpenConflictsDialog) {
    dialog
        .dialog
        .update_in(&mut dialog.cx, |dialog, window, cx| {
            dialog.close_button_pressed(window, cx);
        });
}

impl OpenConflictsDialog {
    pub(super) fn read<R>(&self, reader: impl FnOnce(&ConflictsDialog) -> R) -> R {
        self.dialog.read_with(&self.cx, |dialog, _| reader(dialog))
    }

    pub(super) fn update_in<R>(
        &mut self,
        update: impl FnOnce(&mut ConflictsDialog, &mut Window, &mut Context<ConflictsDialog>) -> R,
    ) -> R {
        let result = self.dialog.update_in(&mut self.cx, update);
        self.cx.run_until_parked();
        result
    }

    pub(super) fn debug_bounds(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.cx.debug_bounds(selector)
    }

    pub(super) fn dispatch(&mut self, action: impl Action) {
        self.cx.dispatch_action(action);
        self.cx.run_until_parked();
    }

    pub(crate) fn escape(&mut self) {
        self.dispatch(menu::Cancel);
    }

    pub(crate) fn press_red_button(&mut self) {
        self.cx.update(|window, cx| window.simulate_next_frame(cx));
        self.cx.run_until_parked();
        let button = self
            .debug_bounds("conflicts-confirm-yes")
            .expect("the red button is drawn");
        self.cx.simulate_click(button.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    pub(crate) fn confirm(&mut self) {
        self.dispatch(menu::Confirm);
    }

    /// Closes the window as its title bar button does.
    pub(crate) fn close_window(&mut self) {
        self.cx.simulate_close();
        self.cx.run_until_parked();
    }

    pub(crate) fn accept(&mut self, side: Side) {
        self.update_in(|dialog, window, cx| dialog.accept_for_resolution(side, window, cx));
    }

    pub(crate) fn close(&mut self) {
        self.update_in(|dialog, window, cx| dialog.close_button_pressed(window, cx));
    }

    pub(crate) fn accept_and_finish(&mut self) {
        self.update_in(|dialog, window, cx| dialog.accept_and_finish(window, cx));
    }

    pub(crate) fn resolve_all_simple_conflicts(&mut self) {
        self.update_in(|dialog, window, cx| dialog.resolve_all_simple_conflicts(window, cx));
    }

    pub(crate) fn click_resolve_all(&mut self) {
        self.cx.update(|window, cx| window.simulate_next_frame(cx));
        self.cx.run_until_parked();
        let button = self
            .debug_bounds(RESOLVE_ALL_DEBUG_SELECTOR)
            .expect("the button is drawn");
        self.cx.simulate_click(button.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    /// The text of the question that the dialog waits for an answer to.
    pub(crate) fn question(&self) -> Option<String> {
        self.read(|dialog| match dialog.overlay.as_ref() {
            Some(Overlay::Confirm(confirmation)) => Some(confirmation.message.to_string()),
            Some(Overlay::Progress(_) | Overlay::Check { .. }) | None => None,
        })
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.read(|dialog| dialog.overlay.is_none())
    }

    pub(crate) fn review(&mut self) {
        self.update_in(|dialog, window, cx| dialog.review_button_pressed(window, cx));
    }

    pub(crate) fn unresolved_files(&self) -> Vec<String> {
        self.read(|dialog| {
            dialog
                .state
                .unresolved_group_files()
                .iter()
                .map(|file| file.as_unix_str().to_string())
                .collect()
        })
    }

    pub(crate) fn resolved_files(&self) -> Vec<String> {
        self.read(|dialog| {
            dialog
                .state
                .resolved_file_paths()
                .iter()
                .map(|file| file.as_unix_str().to_string())
                .collect()
        })
    }

    pub(crate) fn column_titles(&self) -> (String, String) {
        self.read(|dialog| {
            (
                dialog.texts.yours_column.to_string(),
                dialog.texts.theirs_column.to_string(),
            )
        })
    }

    pub(crate) fn auto_resolve_status(&self) -> Option<String> {
        self.read(|dialog| dialog.auto_resolve_status.clone())
    }
}
