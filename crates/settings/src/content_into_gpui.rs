use gpui::{
    FontFeatures, FontStyle, FontWeight, Modifiers, Pixels, SharedString,
    WindowBackgroundAppearance, px,
};
use settings_content::{
    FontFamilyName, FontFeaturesContent, FontSize, FontStyleContent, FontWeightContent,
    ModifiersContent, PixelSetting, WindowBackgroundContent,
};
use std::sync::Arc;

/// A trait for converting settings content types into their GPUI equivalents.
pub trait IntoGpui {
    type Output;
    fn into_gpui(self) -> Self::Output;
}

impl IntoGpui for FontStyleContent {
    type Output = FontStyle;

    fn into_gpui(self) -> Self::Output {
        match self {
            FontStyleContent::Normal => FontStyle::Normal,
            FontStyleContent::Italic => FontStyle::Italic,
            FontStyleContent::Oblique => FontStyle::Oblique,
        }
    }
}

impl IntoGpui for FontWeightContent {
    type Output = FontWeight;

    fn into_gpui(self) -> Self::Output {
        FontWeight(self.0.clamp(100., 900.))
    }
}

impl IntoGpui for FontFeaturesContent {
    type Output = FontFeatures;

    fn into_gpui(self) -> Self::Output {
        FontFeatures(Arc::new(self.0.into_iter().collect()))
    }
}

impl IntoGpui for WindowBackgroundContent {
    type Output = WindowBackgroundAppearance;

    fn into_gpui(self) -> Self::Output {
        match self {
            WindowBackgroundContent::Opaque => WindowBackgroundAppearance::Opaque,
            WindowBackgroundContent::Transparent => WindowBackgroundAppearance::Transparent,
            WindowBackgroundContent::Blurred => WindowBackgroundAppearance::Blurred,
            WindowBackgroundContent::MicaBackdrop => WindowBackgroundAppearance::MicaBackdrop,
            WindowBackgroundContent::MicaAltBackdrop => WindowBackgroundAppearance::MicaAltBackdrop,
        }
    }
}

impl IntoGpui for ModifiersContent {
    type Output = Modifiers;

    fn into_gpui(self) -> Self::Output {
        Modifiers {
            control: self.control,
            alt: self.alt,
            shift: self.shift,
            platform: self.platform,
            function: self.function,
        }
    }
}

impl IntoGpui for FontSize {
    type Output = Pixels;

    fn into_gpui(self) -> Self::Output {
        px(self.0)
    }
}

impl IntoGpui for PixelSetting {
    type Output = Pixels;

    fn into_gpui(self) -> Self::Output {
        px(self.0)
    }
}

impl IntoGpui for FontFamilyName {
    type Output = SharedString;

    fn into_gpui(self) -> Self::Output {
        SharedString::from(self.0)
    }
}

#[cfg(test)]
mod tests {
    use collections::IndexMap;
    use gpui::FontWeight;
    use gpui::px;
    use settings_content::*;

    use crate::IntoGpui;

    #[test]
    fn test_font_weight_content_constants_match_gpui() {
        assert_eq!(FontWeightContent::THIN.0, FontWeight::THIN.0);
        assert_eq!(FontWeightContent::EXTRA_LIGHT.0, FontWeight::EXTRA_LIGHT.0);
        assert_eq!(FontWeightContent::LIGHT.0, FontWeight::LIGHT.0);
        assert_eq!(FontWeightContent::NORMAL.0, FontWeight::NORMAL.0);
        assert_eq!(FontWeightContent::MEDIUM.0, FontWeight::MEDIUM.0);
        assert_eq!(FontWeightContent::SEMIBOLD.0, FontWeight::SEMIBOLD.0);
        assert_eq!(FontWeightContent::BOLD.0, FontWeight::BOLD.0);
        assert_eq!(FontWeightContent::EXTRA_BOLD.0, FontWeight::EXTRA_BOLD.0);
        assert_eq!(FontWeightContent::BLACK.0, FontWeight::BLACK.0);
    }

    #[test]
    fn font_weight_content_into_gpui_clamps_to_supported_range() {
        for (input, expected) in [
            (-100.0, 100.0),
            (0.0, 100.0),
            (99.0, 100.0),
            (100.0, 100.0),
            (500.0, 500.0),
            (900.0, 900.0),
            (950.0, 900.0),
            (1000.0, 900.0),
        ] {
            let converted = FontWeightContent(input).into_gpui();
            assert_eq!(converted.0, expected, "input {input}");
        }
    }

    #[test]
    fn font_size_and_pixel_setting_into_gpui_preserve_fractional_pixels() {
        assert_eq!(FontSize(12.5).into_gpui(), px(12.5));
        assert_eq!(PixelSetting(1.25).into_gpui(), px(1.25));
        assert_eq!(FontSize(-2.0).into_gpui(), px(-2.0));
        assert_eq!(PixelSetting(0.0).into_gpui(), px(0.0));
    }

    #[test]
    fn font_style_content_into_gpui_maps_every_variant() {
        assert_eq!(
            FontStyleContent::Normal.into_gpui(),
            gpui::FontStyle::Normal
        );
        assert_eq!(
            FontStyleContent::Italic.into_gpui(),
            gpui::FontStyle::Italic
        );
        assert_eq!(
            FontStyleContent::Oblique.into_gpui(),
            gpui::FontStyle::Oblique
        );
    }

    #[test]
    fn modifiers_content_into_gpui_preserves_flag_combinations() {
        let modifiers = ModifiersContent {
            control: true,
            alt: false,
            shift: true,
            platform: false,
            function: true,
        };
        assert_eq!(
            modifiers.into_gpui(),
            gpui::Modifiers {
                control: true,
                alt: false,
                shift: true,
                platform: false,
                function: true
            }
        );
    }

    #[test]
    fn content_font_features_converts_entries() {
        let mut features = IndexMap::default();
        features.insert("liga".to_string(), 1);
        features.insert("calt".to_string(), 0);
        let converted = FontFeaturesContent(features).into_gpui();
        assert_eq!(converted.0.len(), 2);
        assert_eq!(
            converted
                .0
                .iter()
                .find(|(name, _)| name == "liga")
                .map(|(_, value)| *value),
            Some(1)
        );
        assert_eq!(
            converted
                .0
                .iter()
                .find(|(name, _)| name == "calt")
                .map(|(_, value)| *value),
            Some(0)
        );
    }

    #[test]
    fn window_backgrounds_map_to_their_gpui_appearance() {
        use gpui::WindowBackgroundAppearance as Gpui;
        for (content, expected) in [
            (WindowBackgroundContent::Opaque, Gpui::Opaque),
            (WindowBackgroundContent::Transparent, Gpui::Transparent),
            (WindowBackgroundContent::Blurred, Gpui::Blurred),
            (WindowBackgroundContent::MicaBackdrop, Gpui::MicaBackdrop),
            (
                WindowBackgroundContent::MicaAltBackdrop,
                Gpui::MicaAltBackdrop,
            ),
        ] {
            assert_eq!(content.into_gpui(), expected);
        }
    }
}
