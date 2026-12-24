pub(crate) mod branches_pane;
pub(crate) mod changes_browser;
pub(crate) mod commit_details;
pub(crate) mod commit_table;
pub(crate) mod filter_toolbar;
pub(crate) mod graph;
pub(crate) mod log_colors;
pub(crate) mod log_dates;
pub(crate) mod log_tab;
pub(crate) mod properties;
pub(crate) mod ref_labels;

use gpui::AnyElement;
use ui::{CommonAnimationExt as _, LoadingGate, prelude::*};

/// Drawn over the content that is being replaced.
fn render_loading(gate: &LoadingGate) -> Option<AnyElement> {
    gate.placeholder_visible().then(|| {
        h_flex()
            .absolute()
            .size_full()
            .justify_center()
            .items_center()
            .gap_1()
            .child(
                Icon::new(IconName::ArrowCircle)
                    .size(IconSize::Medium)
                    .color(Color::Muted)
                    .with_rotate_animation(2),
            )
            .child(Label::new("Loading…").color(Color::Muted))
            .into_any_element()
    })
}

#[cfg(test)]
mod scenario_tests;
