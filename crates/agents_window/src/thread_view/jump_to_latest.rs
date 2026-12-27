use gpui::{AnyElement, App, WeakEntity};
use ui::prelude::*;

use super::ThreadView;

const JUMP_TO_LATEST_HEIGHT: f32 = 28.;

pub(super) fn render_jump_to_latest(view: WeakEntity<ThreadView>, cx: &App) -> AnyElement {
    h_flex()
        .id("thread-jump-to-latest")
        .group("jump-to-latest")
        .debug_selector(|| "thread-jump-to-latest".into())
        .flex_none()
        .h(px(JUMP_TO_LATEST_HEIGHT))
        .px(px(12.))
        .gap(px(6.))
        .items_center()
        .text_ui(cx)
        .cursor_pointer()
        .rounded(px(JUMP_TO_LATEST_HEIGHT / 2.))
        .popup_surface(cx)
        .text_color(cx.theme().colors().text)
        .hover(|style| style.text_color(ui::strong_text(cx)))
        .on_click(move |_, _, cx| {
            view.update(cx, |view, cx| view.jump_to_latest(cx)).ok();
        })
        .child(
            div()
                .relative()
                .flex_none()
                .size(px(16.))
                .child(
                    Icon::new(IconName::ArrowDown)
                        .size(IconSize::Medium)
                        .color(Color::Muted),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .invisible()
                        .group_hover("jump-to-latest", |style| style.visible())
                        .child(
                            Icon::new(IconName::ArrowDown)
                                .size(IconSize::Medium)
                                .color(Color::Custom(ui::strong_text(cx))),
                        ),
                ),
        )
        .child("Jump to latest")
        .into_any_element()
}
