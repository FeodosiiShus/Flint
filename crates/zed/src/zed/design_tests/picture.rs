pub(super) fn limited_picture([red, green, blue]: [u8; 3], is_light: bool) -> [f32; 3] {
    let channels = [f32::from(red), f32::from(green), f32::from(blue)];
    let luminance = (channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722) / 255.;
    let factor = if is_light {
        ((1. - 0.66) / (1. - luminance)).min(1.)
    } else {
        (0.36 / luminance).min(1.)
    };
    std::array::from_fn(|index| {
        let channel = channels[index];
        let limited = if is_light {
            255. - (255. - channel) * factor
        } else {
            channel * factor
        };
        limited.round().clamp(0., 255.)
    })
}
