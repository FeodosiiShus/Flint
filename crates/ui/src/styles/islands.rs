use background_image::PictureFrame;
use gpui::{Bounds, Corners, Hsla, canvas};
use theme::UiDensity;

use crate::prelude::*;
use crate::{
    BAR_TINT, BackgroundImageArea, BackgroundImageLayers, BackgroundImageTarget,
    COMPONENT_CORNER_RADII, GLASS_RADIUS_MEDIUM, ToolbarWidgetColors, background_image_layer,
    frame_image_opacity, separator_color, window_background_image_area,
};

pub const INACTIVE_FRAME_CONTENT_OPACITY: f32 = 0.56;

pub fn frame_content_opacity(window_active: bool) -> f32 {
    if window_active {
        1.
    } else {
        INACTIVE_FRAME_CONTENT_OPACITY
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandMetrics {
    pub gap: Pixels,
    pub column_gap: Pixels,
    pub corner_radius: Pixels,
}

impl IslandMetrics {
    pub fn for_density(density: UiDensity) -> Self {
        match density {
            UiDensity::Compact => Self {
                gap: px(4.),
                column_gap: px(2.),
                corner_radius: px(8.),
            },
            UiDensity::Default | UiDensity::Comfortable => Self {
                gap: px(6.),
                column_gap: px(4.),
                corner_radius: px(10.),
            },
        }
    }

    pub fn current(cx: &App) -> Self {
        Self::for_density(theme::theme_settings(cx).ui_density(cx))
    }

    pub fn half_gap(&self) -> Pixels {
        self.gap / 2.
    }

    pub fn half_column_gap(&self) -> Pixels {
        self.column_gap / 2.
    }
}

pub fn frame_glass_layer(fill: Hsla, corner_radius: Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            window.with_kept_glass_fills(|window| {
                paint_frame_glass(bounds, fill, corner_radius, window, cx)
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

const DARK_CARD_SHADE: f32 = 0.3;
const LIGHT_CARD_SHADE: f32 = 0.05;

pub fn flat_card_fill(cx: &App) -> Hsla {
    let shade = if cx.theme().appearance().is_light() {
        LIGHT_CARD_SHADE
    } else {
        DARK_CARD_SHADE
    };
    gpui::black().opacity(shade)
}

pub fn flat_card(corner_radius: Pixels, cx: &App) -> Div {
    div()
        .relative()
        .rounded(corner_radius)
        .border_1()
        .border_color(gpui::transparent_black())
        .bg(flat_card_fill(cx))
}

fn paint_frame_glass(
    bounds: Bounds<Pixels>,
    tint: Hsla,
    corner_radius: Pixels,
    window: &mut Window,
    cx: &App,
) {
    let corner_radii = Corners::all(corner_radius).clamp_radii_for_quad_size(bounds.size);
    if !bar_is_glass(cx) {
        window.paint_quad(gpui::fill(bounds, tint.alpha(1.)).corner_radii(corner_radii));
        return;
    }
    let background = cx.theme().colors().background.alpha(1.);
    window.paint_quad(gpui::fill(bounds, background).corner_radii(corner_radii));
    let window_id = window.window_handle().window_id();
    if let Some(layer) =
        BackgroundImageLayers::layer(window_id, BackgroundImageTarget::EditorAndTools, cx)
    {
        let area = window_background_image_area(window);
        layer.paint_picture(
            &layer.blurred,
            frame_image_opacity(layer.opacity),
            PictureFrame {
                bounds,
                area,
                corner_radii,
            },
            window,
        );
    }
    window.paint_quad(gpui::fill(bounds, tint.opacity(BAR_TINT)).corner_radii(corner_radii));
}

pub fn frame_control_layer(
    group: SharedString,
    toggled: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let glass = bar_is_glass(cx);
    let (colors, corner_radius) = if glass {
        (ToolbarWidgetColors::on_frame(cx), GLASS_RADIUS_MEDIUM)
    } else {
        (
            ToolbarWidgetColors::current(cx),
            COMPONENT_CORNER_RADII.toolbar_widget,
        )
    };
    let rest_fill = if toggled {
        Some(colors.hover)
    } else {
        (!glass).then_some(colors.rest)
    };
    let surface_fill = cx.theme().colors().elevated_surface_background;
    div()
        .absolute()
        .inset_0()
        .when(glass, |this| {
            this.child(frame_glass_layer(surface_fill, corner_radius))
        })
        .child(
            div()
                .id(group.clone())
                .absolute()
                .inset_0()
                .rounded(corner_radius)
                .border_1()
                .border_color(colors.border)
                .when_some(rest_fill, |this, fill| this.bg(fill))
                .group_hover(group.clone(), move |style| style.bg(colors.hover))
                .group_active(group, move |style| style.bg(colors.open))
                .keep_glass_fill(),
        )
}

pub fn island(content: impl IntoElement, cx: &App) -> Div {
    edged_island(content, ToolbarWidgetColors::on_frame(cx).hairline, cx)
}

/// An [`island`] with an edge that also shows on the frame of a light theme and over a
/// background picture, for content that has to end clearly below a title row.
pub fn outlined_island(content: impl IntoElement, cx: &App) -> Div {
    edged_island(content, separator_color(cx), cx)
}

fn edged_island(content: impl IntoElement, edge: Hsla, cx: &App) -> Div {
    let corner_radius = IslandMetrics::current(cx).corner_radius;
    let background = cx.theme().colors().editor_background;
    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .rounded(corner_radius)
        .overflow_hidden()
        .bg(background)
        .child(background_image_layer(
            BackgroundImageTarget::EditorAndTools,
            BackgroundImageArea::Window,
            background,
            true,
            Corners::all(corner_radius),
        ))
        .child(content)
        .child(edge_of_color(corner_radius, edge))
}

pub fn island_edge(corner_radius: Pixels, cx: &App) -> impl IntoElement + use<> {
    edge_of_color(corner_radius, ToolbarWidgetColors::on_frame(cx).hairline)
}

fn edge_of_color(corner_radius: Pixels, color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .rounded(corner_radius)
        .border_1()
        .border_color(color)
}

pub fn island_cover_layer() -> impl IntoElement {
    fading_island_cover_layer(1.)
}

pub fn fading_island_cover_layer(strength: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| paint_fading_island_cover(bounds, strength, window, cx),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub fn paint_island_cover(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    paint_fading_island_cover(bounds, 1., window, cx);
}

fn paint_fading_island_cover(
    bounds: Bounds<Pixels>,
    strength: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let background = cx.theme().colors().editor_background;
    window.with_kept_glass_fills(|window| {
        window.paint_quad(gpui::fill(bounds, background.opacity(strength)))
    });
    if !background.is_opaque() {
        return;
    }
    let window_id = window.window_handle().window_id();
    if let Some(layer) =
        BackgroundImageLayers::layer(window_id, BackgroundImageTarget::EditorAndTools, cx)
    {
        let area = window_background_image_area(window);
        let picture_left_under_cover = layer.opacity * (1. - strength);
        let opacity = layer.opacity * strength / (1. - picture_left_under_cover);
        layer.paint_picture(
            &layer.image,
            opacity,
            PictureFrame {
                bounds,
                area,
                corner_radii: Corners::default(),
            },
            window,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn islands_sit_closer_with_tighter_corners_in_compact_density() {
        for (density, gap, column_gap, corner_radius) in [
            (UiDensity::Compact, 4., 2., 8.),
            (UiDensity::Default, 6., 4., 10.),
            (UiDensity::Comfortable, 6., 4., 10.),
        ] {
            let metrics = IslandMetrics::for_density(density);
            assert_eq!(
                (metrics.gap, metrics.column_gap, metrics.corner_radius),
                (px(gap), px(column_gap), px(corner_radius)),
                "{density:?}"
            );
        }
    }
}
