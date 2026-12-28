use gpui::{App, Context, Div, DragMoveEvent, Pixels, Styled, div, px};
use ui::ActiveTheme as _;

use super::{DraggedTab, Pane};

const DROP_LINE_WIDTH: Pixels = px(2.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DropLine {
    tab_index: usize,
    before_tab: bool,
}

impl Pane {
    pub(super) fn track_drop_line(
        &mut self,
        tab_index: usize,
        event: &DragMoveEvent<DraggedTab>,
        cx: &mut Context<Self>,
    ) {
        let dragged_index = event.drag(cx).ix;
        let is_target = dragged_index != tab_index && event.bounds.contains(&event.event.position);
        let line = is_target.then_some(DropLine {
            tab_index,
            before_tab: tab_index < dragged_index,
        });
        let belongs_to_tab = self
            .drop_line
            .is_some_and(|line| line.tab_index == tab_index);
        if self.drop_line != line && (is_target || belongs_to_tab) {
            self.drop_line = line;
            cx.notify();
        }
    }

    pub(super) fn render_drop_line(&self, tab_index: usize, cx: &App) -> Option<Div> {
        let line = self
            .drop_line
            .filter(|line| line.tab_index == tab_index && cx.has_active_drag())?;
        let element = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(DROP_LINE_WIDTH)
            .rounded_full()
            .bg(cx.theme().colors().text_accent);
        Some(if line.before_tab {
            element.left(-DROP_LINE_WIDTH)
        } else {
            element.right(-DROP_LINE_WIDTH)
        })
    }
}
