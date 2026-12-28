use ui::prelude::*;
use util::ResultExt as _;

use super::super::branches_pane::CLOSED_PANE_WIDTH;
use super::{
    COMMITS_MINIMUM_SIZE, GitLogTab, PropertiesSource,
    splitter::{DIVIDER_WIDTH, Splitter, SplitterKind, SplitterSize},
};

const BRANCHES_MINIMUM_TAB_WIDTH: Pixels = px(640.);
/// Room for the search field and for scrolling the filters beside it.
const NARROW_COMMITS_MINIMUM_SIZE: Pixels = px(320.);
/// Room for the branch names of a tree the user opened over a narrow log.
const NARROW_BRANCHES_SIZE: Pixels = px(160.);
/// The commits keep their subjects beside that tree.
const BESIDE_TREE_COMMITS_MINIMUM_SIZE: Pixels = px(240.);

impl GitLogTab {
    pub(super) fn tree_is_over_narrow_log(&self, cx: &App) -> bool {
        self.branches_pane.read(cx).is_shown_while_squeezed()
    }

    pub(super) fn set_splitter_size(
        &mut self,
        kind: SplitterKind,
        size: SplitterSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Dragging the tree of a narrow log must not change the width saved for a wide one.
        if kind == SplitterKind::Branches && self.tree_is_over_narrow_log(cx) {
            return;
        }
        let properties = kind.with_size(&self.app_properties, size);
        self.set_app_properties(properties, PropertiesSource::Frame, window, cx);
    }

    pub(super) fn branches_splitter(&self, cx: &App) -> Splitter {
        let kind = SplitterKind::Branches;
        if self.tree_is_over_narrow_log(cx) {
            Splitter {
                kind,
                size: SplitterSize::Pixels(NARROW_BRANCHES_SIZE),
                first_minimum: NARROW_BRANCHES_SIZE,
                second_minimum: Pixels::ZERO,
            }
        } else {
            Splitter {
                kind,
                size: kind.size(&self.app_properties),
                first_minimum: Pixels::ZERO,
                second_minimum: COMMITS_MINIMUM_SIZE,
            }
        }
    }

    /// In a narrow tab the changes give way to the commits as well, but the commits never ask for
    /// more than the tab has.
    pub(super) fn commits_minimum(&self, changes_minimum: Pixels, cx: &App) -> Pixels {
        let pane = self.branches_pane.read(cx);
        let (wanted, beside) = if pane.is_shown_while_squeezed() {
            (BESIDE_TREE_COMMITS_MINIMUM_SIZE, Pixels::ZERO)
        } else if pane.is_squeezed() {
            // The closed tree still takes its stripe.
            (NARROW_COMMITS_MINIMUM_SIZE, CLOSED_PANE_WIDTH)
        } else {
            return COMMITS_MINIMUM_SIZE;
        };
        wanted.min((self.width - beside - changes_minimum - DIVIDER_WIDTH).max(Pixels::ZERO))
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
