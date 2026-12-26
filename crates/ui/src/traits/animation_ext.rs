use std::time::Duration;

use gpui::{Animation, AnimationElement, AnimationExt, Transformation, percentage};

use crate::{SPINNER_MAX_FPS, prelude::*, traits::transformable::Transformable};

/// An extension trait for adding common animations to animatable components.
pub trait CommonAnimationExt: AnimationExt {
    /// Render this component as rotating over the given duration.
    ///
    /// NOTE: This method uses the location of the caller to generate an ID for this state.
    ///       If this is not sufficient to identify your state (e.g. you're rendering a list item),
    ///       you can provide a custom ElementID using the `use_keyed_rotate_animation` method.
    #[track_caller]
    fn with_rotate_animation(self, duration: u64) -> AnimationElement<Self>
    where
        Self: Transformable + Sized,
    {
        self.with_keyed_rotate_animation(
            ElementId::CodeLocation(*std::panic::Location::caller()),
            duration,
        )
    }

    /// Render this component as rotating with the given element ID over the given duration.
    ///
    /// It turns in [`SPINNER_MAX_FPS`] steps a second, in the same frame as every other spinner:
    /// each step renders the whole view around it, which matters for a spinner that stays on
    /// screen for minutes.
    fn with_keyed_rotate_animation(
        self,
        id: impl Into<ElementId>,
        duration: u64,
    ) -> AnimationElement<Self>
    where
        Self: Transformable + Sized,
    {
        self.with_animation(
            id,
            Animation::new(Duration::from_secs(duration))
                .repeat_synced()
                .with_max_fps(SPINNER_MAX_FPS),
            |component, delta| component.transform(Transformation::rotate(percentage(delta))),
        )
    }
}

impl<T: AnimationExt> CommonAnimationExt for T {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActivityIndicator, ActivityIndicatorKind, LoadingLabel};
    use gpui::TestAppContext;
    use std::cell::Cell;
    use std::rc::Rc;

    struct Spinners {
        shown: usize,
        renders: Rc<Cell<usize>>,
    }

    impl Render for Spinners {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            let spinners = [
                Icon::new(IconName::LoadCircle)
                    .with_rotate_animation(2)
                    .into_any_element(),
                ActivityIndicator::new(ActivityIndicatorKind::Running).into_any_element(),
                ActivityIndicator::new(ActivityIndicatorKind::Running).into_any_element(),
                Icon::new(IconName::LoadCircle)
                    .with_rotate_animation(3)
                    .into_any_element(),
                LoadingLabel::new("Loading").into_any_element(),
            ];
            h_flex()
                .size_full()
                .children(spinners.into_iter().take(self.shown))
        }
    }

    #[gpui::test]
    fn any_number_of_spinners_cost_one_redraw_per_tick(cx: &mut TestAppContext) {
        cx.update(|cx| {
            settings::init(cx);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let renders = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view(|_, _| Spinners {
            shown: 0,
            renders: renders.clone(),
        });
        // Each spinner appears at a moment of its own.
        for _ in 0..5 {
            view.update(cx, |view, cx| {
                view.shown += 1;
                cx.notify();
            });
            cx.executor().advance_clock(Duration::from_millis(11));
            cx.run_until_parked();
        }
        assert_eq!(
            cx.update(|window, cx| window.simulate_next_frame(cx)),
            1,
            "only the tick the snakes share, which moves their dots without a redraw"
        );
        renders.set(0);
        for _ in 0..200 {
            cx.executor().advance_clock(Duration::from_millis(5));
            cx.run_until_parked();
        }
        let limit = SPINNER_MAX_FPS as usize;
        assert!(
            (limit - 1..=limit + 1).contains(&renders.get()),
            "expected {limit} redraws in a second, got {}",
            renders.get()
        );
    }
}
