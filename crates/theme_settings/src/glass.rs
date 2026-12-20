use gpui::{App, Pixels, px};
use settings::{RegisterSetting, Settings, SettingsContent, SettingsStore};

/// How much of the theme's surface colour covers the system's own glass when nothing is set, in
/// percent. The system's blur already keeps the text behind a surface from showing through, so a
/// light tint is enough and the backdrop's colours still reach the surface.
pub const DEFAULT_NATIVE_GLASS_TINT_PERCENT: u32 = 30;
/// How much of the theme's surface colour covers the glass Flint draws when nothing is set, in
/// percent. Its blur is a plain one that leaves bright code recognisable, so the tint has to be
/// heavy enough to keep popup text readable over it.
pub const DEFAULT_EMULATED_GLASS_TINT_PERCENT: u32 = 50;
/// How far the blur Flint draws spreads when nothing is set, as a Gaussian's extent: its standard
/// deviation is half of it.
pub const DEFAULT_GLASS_BLUR_RADIUS: Pixels = px(20.);
/// How far the rim of the glass Flint draws bends the backdrop when nothing is set.
pub const DEFAULT_GLASS_REFRACTION: Pixels = px(0.);
const MAX_BLUR_RADIUS: f32 = 64.;
const MAX_REFRACTION: f32 = 40.;

/// The Liquid Glass material shared by popups, dialogs, balloons and tool windows: the theme's
/// surface colour laid over a blurred backdrop. On macOS 26 the system draws the blur and only the
/// tint reaches it, unless [`Self::native`] is off; elsewhere Flint's renderer draws both.
#[derive(Clone, Copy, Debug, PartialEq, RegisterSetting)]
pub struct GlassSettings {
    /// How much of the theme's surface colour covers the system's glass, from 0 to 1.
    pub native_tint: f32,
    /// How much of the theme's surface colour covers the glass Flint draws, from 0 to 1.
    pub emulated_tint: f32,
    /// How far the blur Flint draws spreads; the system's glass blurs with its own.
    pub blur_radius: Pixels,
    /// How far the rim of the glass Flint draws bends the backdrop, like the lensing of Liquid
    /// Glass; the system's glass bends light itself.
    pub refraction: Pixels,
    /// Whether the system draws the glass where it can (macOS 26 and later).
    pub native: bool,
}

impl GlassSettings {
    /// How much of the theme's surface colour covers the glass, where `native` says whether the
    /// system draws it.
    pub fn tint(&self, native: bool) -> f32 {
        if native {
            self.native_tint
        } else {
            self.emulated_tint
        }
    }
}

impl Default for GlassSettings {
    fn default() -> Self {
        Self {
            native_tint: DEFAULT_NATIVE_GLASS_TINT_PERCENT as f32 / 100.,
            emulated_tint: DEFAULT_EMULATED_GLASS_TINT_PERCENT as f32 / 100.,
            blur_radius: DEFAULT_GLASS_BLUR_RADIUS,
            refraction: DEFAULT_GLASS_REFRACTION,
            native: false,
        }
    }
}

impl Settings for GlassSettings {
    fn from_settings(content: &SettingsContent) -> Self {
        let content = content.glass.as_ref();
        let defaults = Self::default();
        let tint = content
            .and_then(|glass| glass.tint)
            .map(|percent| percent.min(100) as f32 / 100.);
        Self {
            native_tint: tint.unwrap_or(defaults.native_tint),
            emulated_tint: tint.unwrap_or(defaults.emulated_tint),
            blur_radius: content
                .and_then(|glass| glass.blur_radius)
                .map_or(defaults.blur_radius, |radius| {
                    px(radius.clamp(0., MAX_BLUR_RADIUS))
                }),
            refraction: content
                .and_then(|glass| glass.refraction)
                .map_or(defaults.refraction, |depth| {
                    px(depth.clamp(0., MAX_REFRACTION))
                }),
            native: content
                .and_then(|glass| glass.native)
                .unwrap_or(defaults.native),
        }
    }
}

/// Hands the `glass.native` setting to the platform now and whenever the settings change, so
/// windows switch between the system's glass and Flint's own without restarting.
pub(crate) fn follow_native_glass_setting(cx: &mut App) {
    let mut native = GlassSettings::get_global(cx).native;
    cx.set_native_glass_enabled(native);
    cx.observe_global::<SettingsStore>(move |cx| {
        let wanted = GlassSettings::get_global(cx).native;
        if wanted != native {
            native = wanted;
            cx.set_native_glass_enabled(wanted);
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::SettingsContent;

    fn from_json(json: &str) -> GlassSettings {
        let content: SettingsContent = settings::parse_json_with_comments(json).unwrap();
        GlassSettings::from_settings(&content)
    }

    #[test]
    fn each_material_defaults_to_the_tint_that_keeps_its_text_readable() {
        let glass = GlassSettings::default();
        assert_eq!(glass.tint(true), 0.3);
        assert_eq!(glass.tint(false), 0.5);
        assert_eq!(glass.blur_radius, px(20.));
        assert!(
            glass.tint(false) > glass.tint(true),
            "the emulated blur diffuses less than the system's, so it needs the heavier tint"
        );
    }

    #[test]
    fn a_tint_that_is_set_applies_to_both_materials_and_the_blur_is_clamped() {
        let glass = from_json(r#"{"glass": {"tint": 55, "blur_radius": 500}}"#);
        for native in [true, false] {
            assert!((glass.tint(native) - 0.55).abs() < f32::EPSILON);
        }
        assert_eq!(
            glass.blur_radius,
            px(MAX_BLUR_RADIUS),
            "a larger blur than the renderer supports is clamped"
        );

        let glass = from_json(r#"{"glass": {"tint": 250, "blur_radius": -3}}"#);
        for native in [true, false] {
            assert_eq!(
                glass.tint(native),
                1.,
                "the tint never exceeds the surface colour"
            );
        }
        assert_eq!(glass.blur_radius, px(0.));
    }

    #[test]
    fn the_rim_bends_nothing_until_asked_to_and_the_bend_is_clamped() {
        assert_eq!(GlassSettings::default().refraction, px(0.));
        assert_eq!(
            from_json(r#"{"glass": {"refraction": 12}}"#).refraction,
            px(12.)
        );
        assert_eq!(
            from_json(r#"{"glass": {"refraction": 900}}"#).refraction,
            px(MAX_REFRACTION),
            "a bend wider than the glass can show is clamped"
        );
        assert_eq!(
            from_json(r#"{"glass": {"refraction": -3}}"#).refraction,
            px(0.)
        );
        assert_eq!(
            from_json(r#"{"glass": {"tint": 40}}"#).refraction,
            px(0.),
            "setting another key leaves the rim flat"
        );
    }

    #[test]
    fn the_system_glass_is_opt_in_and_kept_when_requested() {
        assert!(!GlassSettings::default().native);
        assert!(!from_json(r#"{"glass": {"tint": 40}}"#).native);
        assert!(!from_json(r#"{"glass": {"native": false}}"#).native);
        assert!(from_json(r#"{"glass": {"native": true}}"#).native);
    }

    #[test]
    fn the_default_settings_file_chooses_the_renderer_glass() {
        let content = settings::parse_json_with_comments(&settings::default_settings()).unwrap();
        assert!(!GlassSettings::from_settings(&content).native);
    }

    #[gpui::test]
    fn windows_follow_the_native_glass_setting(cx: &mut gpui::TestAppContext) {
        use gpui::BorrowAppContext as _;

        cx.set_native_glass(true);
        cx.update(|cx| {
            let store = SettingsStore::test(cx);
            cx.set_global(store);
            follow_native_glass_setting(cx);
        });
        cx.update(|cx| {
            assert!(
                !cx.supports_native_glass(),
                "Flint's own glass is the default on macOS 26"
            );
            cx.update_global(|store: &mut SettingsStore, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.glass.get_or_insert_default().native = Some(true);
                });
            });
        });
        cx.update(|cx| {
            assert!(
                cx.supports_native_glass(),
                "an explicit native setting turns the system's glass on"
            );
            cx.update_global(|store: &mut SettingsStore, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.glass.get_or_insert_default().native = Some(false);
                });
            });
        });
        cx.update(|cx| {
            assert!(
                !cx.supports_native_glass(),
                "turning the setting off switches to Flint's own glass"
            );
        });
    }

    #[test]
    fn an_empty_setting_keeps_the_material_defaults() {
        assert_eq!(from_json("{}"), GlassSettings::default());
        assert_eq!(from_json(r#"{"glass": {}}"#), GlassSettings::default());
    }

    #[test]
    fn setting_only_the_blur_keeps_each_materials_tint() {
        let glass = from_json(r#"{"glass": {"blur_radius": 8}}"#);
        assert!(!glass.native);
        assert_eq!(glass.blur_radius, px(8.));
        assert_eq!(
            (glass.native_tint, glass.emulated_tint),
            (
                GlassSettings::default().native_tint,
                GlassSettings::default().emulated_tint
            )
        );
    }
}
