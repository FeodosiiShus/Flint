use documented::Documented;
use gpui::{Animation, AnimationExt as _, Hsla};

use crate::{
    INDETERMINATE_CYCLE, INDETERMINATE_SEGMENT, PROGRESS_BAR_HEIGHT, SPINNER_MAX_FPS,
    STILL_BAR_OPACITY, danger_color, prelude::*,
};

/// So that the first bit of work can be seen.
const SHORTEST_PIECE: f32 = 0.02;

/// How much of some work is done. Without a known end a piece runs through the bar.
#[derive(IntoElement, RegisterComponent, Documented)]
pub struct ProgressBar {
    id: ElementId,
    progress: Progress,
    track_color: Hsla,
    done_color: Hsla,
    over_color: Hsla,
}

enum Progress {
    Known { value: f32, max_value: f32 },
    Indeterminate,
}

impl ProgressBar {
    pub fn new(id: impl Into<ElementId>, value: f32, max_value: f32, cx: &App) -> Self {
        Self::with_progress(id, Progress::Known { value, max_value }, cx)
    }

    /// A bar for work that is under way with no end in sight.
    pub fn indeterminate(id: impl Into<ElementId>, cx: &App) -> Self {
        Self::with_progress(id, Progress::Indeterminate, cx)
    }

    fn with_progress(id: impl Into<ElementId>, progress: Progress, cx: &App) -> Self {
        Self {
            id: id.into(),
            progress,
            track_color: crate::light_fill(0.18, cx),
            done_color: cx.theme().colors().text_accent,
            over_color: danger_color(cx),
        }
    }

    pub fn fill_color(mut self, color: Hsla) -> Self {
        self.done_color = color;
        self
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let piece = || div().h_full().rounded_full();
        let piece = match self.progress {
            Progress::Known { value, .. } if value <= 0. => None,
            Progress::Known { value, max_value } => Some(
                piece()
                    .w(relative((value / max_value).clamp(SHORTEST_PIECE, 1.0)))
                    .bg(if value > max_value {
                        self.over_color
                    } else {
                        self.done_color
                    })
                    .into_any_element(),
            ),
            Progress::Indeterminate if cx.reduce_motion() => Some(
                piece()
                    .w_full()
                    .bg(self.done_color.opacity(STILL_BAR_OPACITY))
                    .into_any_element(),
            ),
            Progress::Indeterminate => Some(
                piece()
                    .absolute()
                    .top_0()
                    .w(relative(INDETERMINATE_SEGMENT))
                    .bg(self.done_color)
                    .with_animation(
                        "piece",
                        Animation::new(INDETERMINATE_CYCLE)
                            .repeat_synced()
                            .with_max_fps(SPINNER_MAX_FPS),
                        |piece, delta| piece.left(relative(indeterminate_start(delta))),
                    )
                    .into_any_element(),
            ),
        };

        div()
            .id(self.id)
            .relative()
            .w_full()
            .h(PROGRESS_BAR_HEIGHT)
            .rounded_full()
            .overflow_hidden()
            .bg(self.track_color)
            .children(piece)
    }
}

/// Where the piece starts, so that it comes in at the left edge and leaves at the right one.
fn indeterminate_start(delta: f32) -> f32 {
    delta * (1. + INDETERMINATE_SEGMENT) - INDETERMINATE_SEGMENT
}

impl Component for ProgressBar {
    fn scope() -> ComponentScope {
        ComponentScope::Status
    }

    fn description() -> &'static str {
        Self::DOCS
    }

    fn preview(_window: &mut Window, cx: &mut App) -> AnyElement {
        let example = |name: &'static str, bar: ProgressBar| {
            single_example(name, bar.into_any_element()).width(px(200.))
        };
        v_flex()
            .child(example_group_with_title(
                "The end is known",
                vec![
                    example("Nothing yet", ProgressBar::new("nothing", 0., 100., cx)),
                    example("A part", ProgressBar::new("part", 35., 100., cx)),
                    example("All", ProgressBar::new("all", 100., 100., cx)),
                    example("Over its limit", ProgressBar::new("over", 120., 100., cx)),
                ],
            ))
            .child(
                example_group_with_title(
                    "No end in sight",
                    vec![example(
                        "Works",
                        ProgressBar::indeterminate("indeterminate", cx),
                    )],
                )
                .description(
                    "The piece runs from left to right. With Reduce Motion the whole bar is muted.",
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "progress_bar_tests.rs"]
mod tests;
