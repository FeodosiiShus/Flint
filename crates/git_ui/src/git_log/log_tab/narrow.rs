use ui::prelude::*;
use util::ResultExt as _;

use super::{COMMITS_MINIMUM_SIZE, GitLogTab, splitter::DIVIDER_WIDTH};

const BRANCHES_MINIMUM_TAB_WIDTH: Pixels = px(640.);
/// Room for the search field and for scrolling the filters beside it.
const NARROW_COMMITS_MINIMUM_SIZE: Pixels = px(320.);
/// Room for the branch names of a tree the user opened over a narrow log.
pub(super) const NARROW_BRANCHES_SIZE: Pixels = px(160.);
/// The commits keep their subjects beside that tree.
const BESIDE_TREE_COMMITS_MINIMUM_SIZE: Pixels = px(240.);

impl GitLogTab {
    pub(super) fn tree_is_over_narrow_log(&self, cx: &App) -> bool {
        self.branches_pane.read(cx).is_shown_while_squeezed()
    }

    /// In a narrow tab the changes give way to the commits as well, but the commits never ask for
    /// more than the tab has.
    pub(super) fn commits_minimum(&self, changes_minimum: Pixels, cx: &App) -> Pixels {
        let pane = self.branches_pane.read(cx);
        let wanted = if pane.is_shown_while_squeezed() {
            BESIDE_TREE_COMMITS_MINIMUM_SIZE
        } else if pane.is_squeezed() {
            NARROW_COMMITS_MINIMUM_SIZE
        } else {
            return COMMITS_MINIMUM_SIZE;
        };
        wanted.min((self.width - changes_minimum - DIVIDER_WIDTH).max(Pixels::ZERO))
    }

    /// Whether the open tree leaves no room for the changes beside readable commits.
    pub(super) fn tree_displaces_changes(&self, changes_minimum: Pixels, cx: &App) -> bool {
        self.tree_is_over_narrow_log(cx)
            && self.width
                < NARROW_BRANCHES_SIZE
                    + BESIDE_TREE_COMMITS_MINIMUM_SIZE
                    + changes_minimum
                    + DIVIDER_WIDTH * 2.
    }

    /// Lets the branch tree give its room to the commits while the tab is narrow.
    pub(super) fn watch_width(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let branches_pane = self.branches_pane.clone();
        let tab = cx.weak_entity();
        gpui::canvas(
            move |bounds, _, cx| {
                let width = bounds.size.width;
                let tab = tab.clone();
                cx.defer(move |cx| {
                    let was_expanded = branches_pane.read(cx).is_expanded();
                    let squeezed = width < BRANCHES_MINIMUM_TAB_WIDTH;
                    branches_pane.update(cx, |pane, cx| pane.set_squeezed(squeezed, cx));
                    let is_expanded = branches_pane.read(cx).is_expanded();
                    tab.update(cx, |this, cx| {
                        if this.width != width || was_expanded != is_expanded {
                            this.width = width;
                            cx.notify();
                        }
                    })
                    .log_err();
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}
