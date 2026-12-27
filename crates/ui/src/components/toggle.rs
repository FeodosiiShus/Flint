mod checkbox;
mod radio;
mod switch;
mod switch_field;

pub use checkbox::*;
pub use radio::*;
pub use switch::*;
pub use switch_field::*;

use gpui::{Hsla, Rgba};

/// The color `position` of the way from `off` to `on`.
fn mix(off: Hsla, on: Hsla, position: f32) -> Hsla {
    if position <= 0. {
        return off;
    }
    if position >= 1. {
        return on;
    }
    let (from, to) = (Rgba::from(off), Rgba::from(on));
    let alpha = from.a + (to.a - from.a) * position;
    let channel = |from_channel: f32, to_channel: f32| {
        if alpha <= 0. {
            return to_channel;
        }
        (from_channel * from.a * (1. - position) + to_channel * to.a * position) / alpha
    };
    Hsla::from(Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a: alpha,
    })
}
