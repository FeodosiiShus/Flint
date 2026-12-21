use gpui::{Animation, AnimationExt as _, ElementId, RenderOnce, SharedString, Window, px};

use crate::Indicator;
use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityIndicatorKind {
    Running,
    Completed,
    NeedsAttention,
    Failed,
    Closed,
}

#[derive(IntoElement)]
pub struct ActivityIndicator {
    id: ElementId,
    kind: ActivityIndicatorKind,
    size: IconSize,
}

impl ActivityIndicator {
    pub fn new(id: impl Into<ElementId>, kind: ActivityIndicatorKind) -> Self {
        Self {
            id: id.into(),
            kind,
            size: IconSize::XSmall,
        }
    }

    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for ActivityIndicator {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.kind {
            ActivityIndicatorKind::Running => {
                let side = self.size.rems().to_pixels(window.rem_size()).round();
                let side_f32 = side.as_f32();
                let color = Color::Muted.color(cx);
                let dot_count = 5usize;
                let min_diameter = side_f32 * 0.14;
                let max_diameter = side_f32 * 0.26;
                let amplitude_x = side_f32 * 0.04;
                let amplitude_y = side_f32 * 0.16;
                let left_margin = max_diameter / 2.0 + amplitude_x;
                let right_margin = side_f32 - max_diameter / 2.0 - amplitude_x;
                let spacing = (right_margin - left_margin) / (dot_count - 1) as f32;

                let mut container = div().relative().flex_none().size(side);

                for index in 0..dot_count {
                    let progress = index as f32 / (dot_count - 1) as f32;
                    let diameter = min_diameter + (max_diameter - min_diameter) * progress;
                    let center_x = left_margin + spacing * index as f32;
                    let base_left = center_x - diameter / 2.0;
                    let phase = index as f32 * 0.7;
                    let animation_id = ElementId::from((
                        self.id.clone(),
                        SharedString::from(format!("snake-{index}")),
                    ));

                    let dot = div()
                        .absolute()
                        .size(px(diameter))
                        .rounded_full()
                        .bg(color)
                        .with_animation(
                            animation_id,
                            Animation::new(std::time::Duration::from_millis(900))
                                .repeat_synced()
                                .with_max_fps(30.),
                            move |dot, delta| {
                                let angle = delta * std::f32::consts::TAU + phase;
                                let left = base_left + angle.cos() * amplitude_x;
                                let top = (side_f32 - diameter) / 2.0 + angle.sin() * amplitude_y;
                                dot.left(px(left)).top(px(top))
                            },
                        );

                    container = container.child(dot);
                }

                container.into_any_element()
            }
            ActivityIndicatorKind::Completed => Icon::new(IconName::Check)
                .size(self.size)
                .color(Color::Success)
                .into_any_element(),
            ActivityIndicatorKind::NeedsAttention => Icon::new(IconName::Warning)
                .size(self.size)
                .color(Color::Warning)
                .into_any_element(),
            ActivityIndicatorKind::Failed => Icon::new(IconName::XCircle)
                .size(self.size)
                .color(Color::Error)
                .into_any_element(),
            ActivityIndicatorKind::Closed => {
                Indicator::dot().color(Color::Disabled).into_any_element()
            }
        }
    }
}
