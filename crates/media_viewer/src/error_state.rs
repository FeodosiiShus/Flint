use std::path::PathBuf;

use gpui::AnyElement;
use ui::prelude::*;

pub(crate) fn media_error_state(
    title: SharedString,
    reason: SharedString,
    path: Option<PathBuf>,
    warning_color: Color,
    action_id: &'static str,
) -> AnyElement {
    let state = v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(16.))
        .child(
            div().debug_selector(|| "EMPTY_STATE-icon".into()).child(
                Icon::new(IconName::XCircle)
                    .size(IconSize::Custom(rems_from_px(24_f32)))
                    .color(warning_color),
            ),
        )
        .child(
            div()
                .debug_selector(|| "EMPTY_STATE-message".into())
                .max_w_full()
                .text_center()
                .child(Label::new(title)),
        )
        .child(
            div()
                .debug_selector(|| "EMPTY_STATE-detail".into())
                .max_w_full()
                .text_center()
                .child(
                    Label::new(reason)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                ),
        );
    let state = state.when_some(path, |state, path| {
        state.child(
            div()
                .debug_selector(|| "EMPTY_STATE-action".into())
                .mt(px(4.))
                .child(
                    Button::new(action_id, "Open in Default App")
                        .size(ButtonSize::Medium)
                        .style(ButtonStyle::Secondary)
                        .on_click(move |_, _, cx| {
                            workspace::system_open::open_with_system(&path, cx)
                        }),
                ),
        )
    });
    state.into_any_element()
}
