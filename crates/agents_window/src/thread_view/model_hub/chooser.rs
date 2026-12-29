use gpui::{Context, Window};

use super::super::composer::ComposerArea;
use crate::thread::omp::parse_command;

impl ComposerArea {
    pub(super) fn show_chooser_menu(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if parse_command(text) == Some(("effort", "")) {
            self.effort_menu.show(window, cx);
        } else {
            self.model_menu.show(window, cx);
        }
        true
    }
}
