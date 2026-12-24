use gpui::{Bounds, BoxShadow, Corners, Hsla, canvas};
use theme::UiDensity;

use super::background_image::paint_layer_picture;
use crate::prelude::*;
use crate::{
    BackgroundImageArea, BackgroundImageLayers, BackgroundImageTarget, COMPONENT_CORNER_RADII,
    GLASS_RADIUS_MEDIUM, GLASS_TINT, ToolbarWidgetColors, background_image_layer,
    frame_image_opacity, glass_card_shadow, glass_highlight, window_background_image_area,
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

const GLASS_CARD_LIFT: f32 = 0.6;

pub fn glass_card(corner_radius: Pixels, cx: &App) -> Div {
    let colors = cx.theme().colors();
    let fill = colors.elevated_surface_background;
    let card = div().relative().rounded(corner_radius).border_1();
    if !bar_is_glass(cx) {
        return card.bg(fill).border_color(colors.border_variant);
    }
    let control = ToolbarWidgetColors::glass(cx.theme().appearance().is_light());
    let inner_radius = corner_radius - px(1.);
    card.border_color(control.hairline)
        .shadow(glass_card_shadow())
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    window.with_kept_glass_fills(|window| {
                        paint_island_glass(bounds, fill, inner_radius, window, cx)
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(inner_radius)
                .bg(control.rest.opacity(GLASS_CARD_LIFT))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(1.), glass_highlight()).inset(),
                ]),
        )
}

fn paint_frame_glass(
    bounds: Bounds<Pixels>,
    tint: Hsla,
    corner_radius: Pixels,
    window: &mut Window,
    cx: &App,
) {
    let background = cx.theme().colors().background;
    paint_glass(
        bounds,
        background,
        frame_image_opacity,
        tint,
        corner_radius,
        window,
        cx,
    );
}

fn paint_island_glass(
    bounds: Bounds<Pixels>,
    tint: Hsla,
    corner_radius: Pixels,
    window: &mut Window,
    cx: &App,
) {
    let background = cx.theme().colors().editor_background;
    paint_glass(
        bounds,
        background,
        |opacity| opacity,
        tint,
        corner_radius,
        window,
        cx,
    );
}

fn paint_glass(
    bounds: Bounds<Pixels>,
    background: Hsla,
    picture_opacity: impl Fn(f32) -> f32,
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
    window.paint_quad(gpui::fill(bounds, background.alpha(1.)).corner_radii(corner_radii));
    let window_id = window.window_handle().window_id();
    if let Some(layer) =
        BackgroundImageLayers::layer(window_id, BackgroundImageTarget::EditorAndTools, cx)
    {
        let area = window_background_image_area(window);
        paint_layer_picture(
            layer,
            &layer.blurred,
            picture_opacity(layer.opacity),
            bounds,
            area,
            corner_radii,
            window,
        );
    }
    window.paint_quad(gpui::fill(bounds, tint.opacity(GLASS_TINT)).corner_radii(corner_radii));
}

pub fn frame_capsule(cx: &App) -> Div {
    let fill = cx.theme().colors().elevated_surface_background;
    div()
        .relative()
        .rounded(GLASS_RADIUS_MEDIUM)
        .child(frame_glass_layer(fill, GLASS_RADIUS_MEDIUM))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(GLASS_RADIUS_MEDIUM)
                .border_1()
                .border_color(ToolbarWidgetColors::on_frame(cx).border),
        )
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
        .child(island_edge(corner_radius, cx))
}

pub fn island_edge(corner_radius: Pixels, cx: &App) -> impl IntoElement + use<> {
    div()
        .absolute()
        .inset_0()
        .rounded(corner_radius)
        .border_1()
        .border_color(ToolbarWidgetColors::on_frame(cx).hairline)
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
        paint_layer_picture(
            layer,
            &layer.image,
            opacity,
            bounds,
            area,
            Corners::default(),
            window,
        );
    }
}
