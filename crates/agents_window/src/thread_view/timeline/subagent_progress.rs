use gpui::{AnyElement, SharedString};
use ui::prelude::*;

use crate::thread::Subagent;

pub(in crate::thread_view) fn render_progress(
    id: &SharedString,
    subagent: &Subagent,
) -> Option<AnyElement> {
    let activity = subagent
        .activity
        .clone()
        .filter(|activity| !activity.trim().is_empty());
    if activity.is_none() && subagent.recent_tools.is_empty() {
        return None;
    }
    let selector = format!("subagent-progress-{id}");
    Some(
        v_flex()
            .debug_selector(move || selector)
            .w_full()
            .min_w_0()
            .gap(px(2.))
            .children(activity.map(|activity| {
                let selector = format!("subagent-progress-activity-{id}");
                div().debug_selector(move || selector).min_w_0().child(
                    Label::new(activity)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            }))
            .children(
                subagent
                    .recent_tools
                    .iter()
                    .enumerate()
                    .map(|(place, tool)| {
                        let selector = format!("subagent-progress-tool-{id}-{place}");
                        h_flex()
                            .debug_selector(move || selector)
                            .w_full()
                            .min_w_0()
                            .gap(px(8.))
                            .child(
                                Icon::new(IconName::ToolHammer)
                                    .size(IconSize::Small)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                Label::new(tool.clone())
                                    .flex_1()
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            )
                    }),
            )
            .into_any_element(),
    )
}
