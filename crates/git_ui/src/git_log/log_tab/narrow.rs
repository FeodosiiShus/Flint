use ui::prelude::*;
use util::ResultExt as _;

use super::GitLogTab;

const BRANCHES_MINIMUM_TAB_WIDTH: Pixels = px(640.);

impl GitLogTab {
    /// Lets the branch tree give its room to the commits while the tab is narrow.
    pub(super) fn watch_width(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let branches_pane = self.branches_pane.clone();
        let tab = cx.weak_entity();
        gpui::canvas(
            move |bounds, _, cx| {
                let squeezed = bounds.size.width < BRANCHES_MINIMUM_TAB_WIDTH;
                cx.defer(move |cx| {
                    let was_expanded = branches_pane.read(cx).is_expanded();
                    branches_pane.update(cx, |pane, cx| pane.set_squeezed(squeezed, cx));
                    if was_expanded != branches_pane.read(cx).is_expanded() {
                        tab.update(cx, |_, cx| cx.notify()).log_err();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}
