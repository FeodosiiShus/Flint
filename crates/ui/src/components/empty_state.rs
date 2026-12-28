use gpui::ClickEvent;

use crate::prelude::*;

/// What a view shows when there is nothing to list: an icon, a sentence, a second one in muted
/// text and one action, in the middle of the view.
#[derive(IntoElement, RegisterComponent)]
pub struct EmptyState {
    icon: IconName,
    icon_color: Option<Color>,
    uses_waiting_color: bool,
    message: SharedString,
    detail: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl EmptyState {
    pub fn new(icon: IconName, message: impl Into<SharedString>) -> Self {
        Self {
            icon,
            icon_color: None,
            uses_waiting_color: false,
            message: message.into(),
            detail: None,
            actions: Vec::new(),
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    pub fn icon_color(mut self, color: Color) -> Self {
        self.icon_color = Some(color);
        self.uses_waiting_color = false;
        self
    }

    /// Something failed to load: the warning icon, and "Try Again" as the action.
    pub fn error(
        mut self,
        on_retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.icon = IconName::Warning;
        self.icon_color = None;
        self.uses_waiting_color = true;
        self.action(
            Button::new("empty-state-retry", "Try Again")
                .style(ButtonStyle::Secondary)
                .size(ButtonSize::Medium)
                .start_icon(Icon::new(IconName::GeneralRefresh))
                .on_click(on_retry),
        )
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let sentence = |selector: &'static str, label: Label| {
            div()
                .debug_selector(move || selector.into())
                .max_w_full()
                .text_center()
                .child(label)
        };
        let icon_color = if self.uses_waiting_color {
            crate::waiting_color(cx)
        } else {
            self.icon_color.unwrap_or(Color::Placeholder)
        };

        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .p_4()
            .child(
                v_flex()
                    .max_w(px(360.))
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .debug_selector(|| "EMPTY_STATE-icon".into())
                            .pb(px(8.))
                            .child(
                                Icon::new(self.icon)
                                    .size(IconSize::Custom(rems_from_px(24_f32)))
                                    .color(icon_color),
                            ),
                    )
                    .child(sentence("EMPTY_STATE-message", Label::new(self.message)))
                    .when_some(self.detail, |this, detail| {
                        this.child(sentence(
                            "EMPTY_STATE-detail",
                            Label::new(detail)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        ))
                    })
                    .when(!self.actions.is_empty(), |this| {
                        this.child(
                            h_flex()
                                .debug_selector(|| "EMPTY_STATE-action".into())
                                .pt(px(12.))
                                .gap(px(8.))
                                .children(self.actions),
                        )
                    }),
            )
    }
}

impl Component for EmptyState {
    fn scope() -> ComponentScope {
        ComponentScope::DataDisplay
    }

    fn description() -> &'static str {
        "What a view shows when there is nothing to list, or when loading failed."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let framed = |state: EmptyState| div().w_96().h_48().child(state).into_any_element();

        example_group(vec![
            single_example(
                "Nothing yet",
                framed(
                    EmptyState::new(IconName::GitCommit, "No changes")
                        .detail("Files you change show up here."),
                ),
            ),
            single_example(
                "With an action",
                framed(
                    EmptyState::new(IconName::Folder, "No project is open")
                        .detail("Open a folder to see its files here.")
                        .action(
                            Button::new("open-folder", "Open Folder…")
                                .size(ButtonSize::Medium)
                                .style(ButtonStyle::Secondary),
                        ),
                ),
            ),
            single_example(
                "Nothing found",
                framed(
                    EmptyState::new(IconName::MagnifyingGlass, "Nothing found for “zzz”")
                        .detail("Check the spelling or search the whole project.")
                        .action(crate::ButtonLink::new(
                            "Search in the project",
                            "https://zed.dev",
                        )),
                ),
            ),
            single_example(
                "Failed",
                framed(
                    EmptyState::new(IconName::Warning, "Couldn’t load the commits")
                        .detail("git log ended with an error.")
                        .error(|_, _, _| {}),
                ),
            ),
        ])
        .vertical()
        .into_any_element()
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
