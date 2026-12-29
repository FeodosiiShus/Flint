#![allow(missing_docs)]

use gpui::Hsla;
use palette::FromColor;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The appearance of a theme in serialized content.
#[derive(Debug, PartialEq, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceContent {
    Light,
    Dark,
}

/// Parses a color string into an [`Hsla`] value.
pub fn try_parse_color(color: &str) -> anyhow::Result<Hsla> {
    let rgba = gpui::Rgba::try_from(color)?;
    let rgba = palette::rgb::Srgba::from_components((rgba.r, rgba.g, rgba.b, rgba.a));
    let hsla = palette::Hsla::from_color(rgba);

    let hsla = gpui::hsla(
        hsla.hue.into_positive_degrees() / 360.,
        hsla.saturation,
        hsla.lightness,
        hsla.alpha,
    );

    Ok(hsla)
}

#[cfg(test)]
mod tests {
    use gpui::Rgba;

    use super::*;

    #[test]
    fn hex_colors_are_parsed() {
        for (input, expected) in [
            ("#f00", 0xff0000ff_u32),
            ("#f008", 0xff000088),
            ("#336699", 0x336699ff),
            ("#33669980", 0x33669980),
            ("#AbCdEf", 0xabcdefff),
            (" \t#00ff00\n", 0x00ff00ff),
        ] {
            let parsed = try_parse_color(input).expect(input);
            // The way through HSLA may lose one step of a channel.
            let channels = u32::from(Rgba::from(parsed)).to_be_bytes();
            for (actual, expected) in channels.into_iter().zip(expected.to_be_bytes()) {
                assert!(actual.abs_diff(expected) <= 1, "{input:?}: {channels:?}");
            }
        }
    }

    #[test]
    fn other_color_notations_are_rejected() {
        for input in [
            "",
            "#",
            "336699",
            "#12",
            "#12345",
            "#1234567",
            "#gggggg",
            "#１２３４５６",
            "red",
            "rgb(255, 0, 0)",
        ] {
            assert!(try_parse_color(input).is_err(), "{input:?}");
        }
    }
}
