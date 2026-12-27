use gpui::{App, BoxShadow, Hsla, Styled, Window, hsla, px};
use std::sync::Arc;

use crate::prelude::*;
use crate::{
    BAR_BLUR_RADIUS, BAR_TINT, DIALOG_TINT_DARK, DIALOG_TINT_LIGHT, DialogWidth, GLASS_BLUR_RADIUS,
    POPUP_TINT_DARK, POPUP_TINT_LIGHT, SurfaceKind, SurfaceMaterial, glass_highlight,
    tooltip_shadow,
};

/// How far below the window top the modal layer places a centred dialog (`top_20`).
pub const DIALOG_TOP_OFFSET: Pixels = px(80.);

/// Whether a surface of `kind` is drawn as Liquid Glass right now: the user can ask macOS for
/// opaque surfaces with Reduce Transparency.
pub fn surface_is_glass(kind: SurfaceKind, cx: &App) -> bool {
    kind.standard().material == SurfaceMaterial::Glass && !cx.should_reduce_transparency()
}

/// Whether the glass of the window frame — the tool window bars and the title bar controls — is
/// drawn right now: the user can ask macOS for opaque surfaces with Reduce Transparency.
pub fn bar_is_glass(cx: &App) -> bool {
    !cx.should_reduce_transparency()
}

fn tinted_material<E: Styled>(this: E, fill: Hsla) -> E {
    this.bg(fill).backdrop_blur(GLASS_BLUR_RADIUS)
}

fn bar_material<E: Styled>(this: E, fill: Hsla) -> E {
    this.bg(fill.opacity(BAR_TINT))
        .backdrop_blur(BAR_BLUR_RADIUS)
}

/// The colours content fills its areas with: a component is written to paint its panel, its
/// editor or its tab strip with one of the theme's surface colours, which on glass would cover
/// what the glass blurs with a flat panel.
fn surface_fills(cx: &App) -> Arc<[Hsla]> {
    let colors = cx.theme().colors();
    Arc::from([
        colors.background,
        colors.surface_background,
        colors.elevated_surface_background,
        colors.panel_background,
        colors.editor_background,
        colors.editor_gutter_background,
        colors.editor_subheader_background,
        colors.tab_bar_background,
        colors.toolbar_background,
        colors.terminal_background,
        colors.terminal_ansi_background,
        colors.title_bar_background,
        colors.status_bar_background,
    ])
}

/// The glass every glass surface shares: the translucent surface over its blurred backdrop, the
/// shadows of the surface and the specular rim along the top edge of Liquid Glass.
///
/// On a dark theme the surface is dense enough that text behind it can't be read. It keeps the
/// blur, which is what shows while the surface fades in.
///
/// Everything painted inside leaves the theme's surface colours transparent
/// ([`Styled::glass_fills`]), so no panel, placeholder or editor has to know it lies on glass; a
/// fill that has to hide what lies behind it says so with [`Styled::keep_glass_fill`].
fn glass_surface<E: Styled>(
    this: E,
    fill: Hsla,
    kind: SurfaceKind,
    mut shadows: Vec<BoxShadow>,
    cx: &App,
) -> E {
    shadows.push(BoxShadow::new(px(0.), px(1.), glass_highlight(cx)).inset());
    let is_light = cx.theme().appearance().is_light();
    let tinted = tinted_material(this, fill.opacity(glass_tint(kind, is_light)));
    tinted.shadow(shadows).glass_fills(surface_fills(cx))
}

fn glass_tint(kind: SurfaceKind, is_light: bool) -> f32 {
    match kind {
        SurfaceKind::Dialog if is_light => DIALOG_TINT_LIGHT,
        SurfaceKind::Dialog => DARK_DIALOG_TINT,
        SurfaceKind::Popup | SurfaceKind::Balloon if is_light => POPUP_TINT_LIGHT,
        SurfaceKind::Popup | SurfaceKind::Balloon => DARK_SURFACE_TINT,
        SurfaceKind::Tooltip => 1.,
    }
}

/// The fill of a window with buttons, which on a dark theme is a shade darker than a menu.
pub fn dialog_fill(cx: &App) -> Hsla {
    let colors = cx.theme().colors();
    if cx.theme().appearance().is_light() {
        colors.elevated_surface_background
    } else {
        colors.background
    }
}

/// How much of a popup or a balloon of a dark theme is its own colour. The rest is the blurred
/// backdrop, on the one platform that draws it in a window.
pub const DARK_SURFACE_TINT: f32 = if cfg!(target_os = "macos") {
    POPUP_TINT_DARK
} else {
    1.
};

const DARK_DIALOG_TINT: f32 = if cfg!(target_os = "macos") {
    DIALOG_TINT_DARK
} else {
    1.
};

/// The outline of glass and of a card: light over a dark theme, dark over a light one.
pub fn surface_border(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::black().opacity(LIGHT_SURFACE_BORDER)
    } else {
        gpui::white().opacity(DARK_SURFACE_BORDER)
    }
}

const DARK_SURFACE_BORDER: f32 = 0.13;
const LIGHT_SURFACE_BORDER: f32 = 0.12;

fn surface<E: Styled + InteractiveElement>(this: E, kind: SurfaceKind, cx: &App) -> E {
    let standard = kind.standard();
    let colors = cx.theme().colors();
    let shadows = if kind == SurfaceKind::Tooltip {
        tooltip_shadow(cx)
    } else {
        standard.elevation.shadow(cx)
    };
    let this = this
        .debug_selector(|| kind.debug_selector().to_string())
        .rounded(standard.corner_radius)
        .border(standard.border_width)
        .border_color(surface_border(cx));
    let fill = match kind {
        SurfaceKind::Dialog => dialog_fill(cx),
        SurfaceKind::Popup | SurfaceKind::Balloon | SurfaceKind::Tooltip => {
            colors.elevated_surface_background
        }
    };
    if surface_is_glass(kind, cx) {
        glass_surface(this, fill, kind, shadows, cx)
    } else {
        this.bg(fill).shadow(shadows)
    }
}

/// The standard chrome of every floating surface. Each method also tags the element with
/// [`SurfaceKind::debug_selector`], so tests can find every surface a window paints.
pub trait StyledSurface: Styled + InteractiveElement + Sized {
    /// [`SurfaceKind::Popup`]: menus, pickers, popovers and the branches popup.
    fn popup_surface(self, cx: &App) -> Self {
        surface(self, SurfaceKind::Popup, cx)
    }

    /// [`SurfaceKind::Dialog`] at one of the standard widths, shrunk to keep its margin from the
    /// window edges.
    fn dialog_surface(self, width: DialogWidth, window: &Window, cx: &App) -> Self {
        let viewport = window.viewport_size();
        let margin = SurfaceKind::Dialog.standard().viewport_margin;
        let fitted = SurfaceKind::Dialog.fit_to_viewport(
            gpui::size(
                width.pixels(window.rem_size()),
                (viewport.height - DIALOG_TOP_OFFSET - margin).max(px(0.)),
            ),
            viewport,
        );
        surface(self, SurfaceKind::Dialog, cx)
            .w(fitted.width)
            .max_h(fitted.height)
            .overflow_hidden()
    }

    /// [`SurfaceKind::Balloon`]: notifications.
    fn balloon_surface(self, cx: &App) -> Self {
        surface(self, SurfaceKind::Balloon, cx)
    }

    /// [`SurfaceKind::Tooltip`].
    fn tooltip_surface(self, cx: &App) -> Self {
        surface(self, SurfaceKind::Tooltip, cx)
    }

    fn uncovered_surface(self, cx: &App) -> Self {
        self.glass_fills(surface_fills(cx))
    }

    /// A header floating over scrolling content that `fill` would paint opaque. The glass is
    /// tinted with `fill` and blurs what scrolls under it. A header holds controls rather than
    /// panels, and a control's fill is its state, so its content keeps every fill. Without glass
    /// the header paints `fill`.
    fn bar_surface(self, fill: Hsla, cx: &App) -> Self {
        if !bar_is_glass(cx) {
            return self.bg(fill);
        }
        bar_material(self, fill)
    }
}

#[cfg(test)]
#[path = "styled_ext_deep_tests.rs"]
mod styled_ext_deep_tests;

impl<E: Styled + InteractiveElement> StyledSurface for E {}

/// Extends [`gpui::Styled`] with Zed-specific styling methods.
// gate on rust-analyzer so rust-analyzer never needs to expand this macro, it takes up to 10 seconds to expand due to inefficiencies in rust-analyzers proc-macro srv
#[cfg_attr(
    all(debug_assertions, not(rust_analyzer)),
    gpui_macros::derive_inspector_reflection
)]
pub trait StyledExt: Styled + Sized {
    /// Horizontally stacks elements.
    ///
    /// Sets `flex()`, `flex_row()`, `items_center()`
    fn h_flex(self) -> Self {
        self.flex().flex_row().items_center()
    }

    /// Vertically stacks elements.
    ///
    /// Sets `flex()`, `flex_col()`
    fn v_flex(self) -> Self {
        self.flex().flex_col()
    }

    /// The theme's primary border color.
    fn border_primary(self, cx: &mut App) -> Self {
        self.border_color(cx.theme().colors().border)
    }

    /// The theme's secondary or muted border color.
    fn border_muted(self, cx: &mut App) -> Self {
        self.border_color(cx.theme().colors().border_variant)
    }

    /// Sets the background color to red for debugging when building UI.
    fn debug_bg_red(self) -> Self {
        self.bg(hsla(0. / 360., 1., 0.5, 1.))
    }

    /// Sets the background color to green for debugging when building UI.
    fn debug_bg_green(self) -> Self {
        self.bg(hsla(120. / 360., 1., 0.5, 1.))
    }

    /// Sets the background color to blue for debugging when building UI.
    fn debug_bg_blue(self) -> Self {
        self.bg(hsla(240. / 360., 1., 0.5, 1.))
    }

    /// Sets the background color to yellow for debugging when building UI.
    fn debug_bg_yellow(self) -> Self {
        self.bg(hsla(60. / 360., 1., 0.5, 1.))
    }

    /// Sets the background color to cyan for debugging when building UI.
    fn debug_bg_cyan(self) -> Self {
        self.bg(hsla(160. / 360., 1., 0.5, 1.))
    }

    /// Sets the background color to magenta for debugging when building UI.
    fn debug_bg_magenta(self) -> Self {
        self.bg(hsla(300. / 360., 1., 0.5, 1.))
    }
}

impl<E: Styled> StyledExt for E {}
