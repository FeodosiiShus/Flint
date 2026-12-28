use gpui::{App, IsZero as _, ScrollHandle, ScrollWheelEvent, Window, px};

pub(super) fn stop_at_end(
    handle: ScrollHandle,
) -> impl Fn(&ScrollWheelEvent, &mut Window, &mut App) + 'static {
    move |event, _, cx| {
        if can_scroll(&handle, event) {
            cx.stop_propagation();
        }
    }
}

fn can_scroll(handle: &ScrollHandle, event: &ScrollWheelEvent) -> bool {
    let delta = event.delta.pixel_delta(px(20.));
    let delta = if delta.y.is_zero() { delta.x } else { delta.y };
    let offset = handle.offset().y;
    let max = handle.max_offset().y;
    match delta {
        delta if delta < px(0.) => offset > -max,
        delta if delta > px(0.) => offset < px(0.),
        _ => false,
    }
}
