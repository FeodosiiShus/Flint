use gpui::{Action, App};
use ui::{Color, KeyBinding, Label, prelude::*, v_flex};

use crate::{NewFile, ToggleFileFinder};

fn hint(
    selector: &'static str,
    label: &'static str,
    action: &dyn Action,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .debug_selector(move || selector.into())
        .h(px(28.))
        .flex_none()
        .min_w_0()
        .gap(px(24.))
        .child(
            h_flex()
                .w(px(160.))
                .min_w_0()
                .justify_end()
                .child(Label::new(label).color(Color::Placeholder).truncate()),
        )
        .child(
            // A minimum, so that the block is centred with a long key too.
            h_flex()
                .debug_selector(move || format!("{selector}_key"))
                .min_w(px(40.))
                .flex_none()
                .child(KeyBinding::for_action(action, cx)),
        )
}

pub(super) fn empty_pane_hints(cx: &App) -> impl IntoElement {
    v_flex()
        .min_w_0()
        .max_w_full()
        .px(px(8.))
        .child(hint(
            "empty_pane_hint_search",
            "Search everywhere",
            &zed_actions::search_everywhere::Toggle { tab: None },
            cx,
        ))
        .child(hint(
            "empty_pane_hint_recent",
            "Recent Files",
            &ToggleFileFinder::default(),
            cx,
        ))
        .child(hint(
            "empty_pane_hint_palette",
            "Open Command Palette",
            &zed_actions::command_palette::Toggle,
            cx,
        ))
        .child(hint("empty_pane_hint_new", "New File", &NewFile, cx))
}

#[cfg(test)]
mod tests;
