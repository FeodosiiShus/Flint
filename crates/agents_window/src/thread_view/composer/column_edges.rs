//! What stands above and below the card of the message field.

use super::*;

/// The fade behind the composer: the timeline's last lines dissolve into the island as they
/// scroll under it, so the cards, the gaps between them and the footer stay readable, as
/// macOS 26 fades content under a bottom bar.
pub(super) fn transcript_edge() -> impl IntoElement {
    let step_height = TRANSCRIPT_FADE_HEIGHT / TRANSCRIPT_FADE_STEPS as f32;
    div()
        .absolute()
        .inset_0()
        .children((0..TRANSCRIPT_FADE_STEPS).map(move |step| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(step_height * step as f32)
                .h(step_height)
                .child(ui::fading_island_cover_layer(
                    (step + 1) as f32 / (TRANSCRIPT_FADE_STEPS + 1) as f32,
                ))
        }))
        .child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(TRANSCRIPT_FADE_HEIGHT)
                .bottom_0()
                .child(ui::island_cover_layer()),
        )
}

/// The line under the card, which stands closer to it than the line is high.
pub(super) fn footer_room(footer: AnyElement) -> Div {
    h_flex()
        .flex_none()
        .h(design::FOOTER_ROOM)
        .items_center()
        .child(footer)
}
