use gpui::ClickEvent;

use crate::prelude::*;

/// What a view shows when there is nothing to list: an icon, a sentence, a second one in muted
/// text and one action, in the middle of the view.
#[derive(IntoElement)]
pub struct EmptyState {}

impl EmptyState {
    pub fn new(_icon: IconName, _message: impl Into<SharedString>) -> Self {
        Self {}
    }

    pub fn detail(self, _detail: impl Into<SharedString>) -> Self {
        self
    }

    pub fn action(self, _action: Button) -> Self {
        self
    }

    pub fn error(self, _on_retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext};

    use super::*;

    struct Probe {
        retries: Rc<Cell<usize>>,
        failed: bool,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let retries = self.retries.clone();
            let state = EmptyState::new(IconName::Blocks, "Nothing here");
            let state = if self.failed {
                state.error(move |_, _, _| retries.set(retries.get() + 1))
            } else {
                state.detail("Add something to see it")
            };
            div().size(px(400.)).child(state)
        }
    }

    fn open(failed: bool, cx: &mut TestAppContext) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
        cx.update(|cx| {
            let settings = settings::SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let retries = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let retries = retries.clone();
            move |_, _| Probe { retries, failed }
        });
        cx.run_until_parked();
        (retries, cx)
    }

    #[gpui::test]
    fn the_icon_and_the_sentences_stand_in_the_middle(cx: &mut TestAppContext) {
        let (_, cx) = open(false, cx);

        let icon = cx.debug_bounds("EMPTY_STATE-icon").expect("an icon");
        let message = cx.debug_bounds("EMPTY_STATE-message").expect("a sentence");
        let detail = cx.debug_bounds("EMPTY_STATE-detail").expect("a second one");
        assert_eq!(icon.size.width, px(24.));
        for part in [icon, message, detail] {
            assert!((part.center().x - px(200.)).abs() < px(1.), "{part:?}");
        }
        assert!(icon.bottom() < message.top() && message.bottom() <= detail.top());
        assert!(cx.debug_bounds("EMPTY_STATE-action").is_none());
    }

    #[gpui::test]
    fn a_failure_can_be_tried_again(cx: &mut TestAppContext) {
        let (retries, cx) = open(true, cx);

        let action = cx.debug_bounds("EMPTY_STATE-action").expect("Try again");
        cx.simulate_click(action.center(), Modifiers::none());

        assert_eq!(retries.get(), 1);
    }
}
